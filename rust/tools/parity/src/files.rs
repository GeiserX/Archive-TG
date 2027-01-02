// SPDX-License-Identifier: GPL-3.0-or-later
//! Copies and fingerprints of a folder. A link stays a link, also one without a target.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs::{self, File, FileTimes};
use std::io::Read;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

/// A name as text. One that is not UTF-8 shows its bytes, and so does one that already looks
/// like such bytes, so two names never look alike.
pub fn shown(name: &OsStr) -> String {
    const BYTES: &str = "bytes:";
    match name.to_str() {
        Some(text) if !text.starts_with(BYTES) => text.to_owned(),
        _ => format!("{BYTES}{}", hex(name.as_bytes())),
    }
}

pub fn hex(data: &[u8]) -> String {
    data.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The SHA-256 of a file of any size.
pub fn sha256(path: &Path) -> Result<String> {
    let open = || format!("cannot read {}", path.display());
    let mut file = File::open(path).with_context(open)?;
    let (mut hash, mut block) = (Sha256::new(), vec![0; 1 << 20]);
    loop {
        match file.read(&mut block).with_context(open)? {
            0 => return Ok(hex(&hash.finalize())),
            size => hash.update(&block[..size]),
        }
    }
}

pub fn is_link(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|info| info.is_symlink())
}

pub fn executable(path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|info| info.is_file() && info.permissions().mode() & 0o111 != 0)
}

pub fn mode(info: &fs::Metadata) -> String {
    format!("0o{:o}", info.mode() & 0o7777)
}

pub type Manifest = BTreeMap<String, Value>;

/// Every entry below `root`: its kind, and its mode, size and hash or its link target.
/// `skip` names entries directly in `root` to leave out. A missing `root` has no entries.
pub fn manifest(root: &Path, skip: &[String]) -> Result<Manifest> {
    fn enter(folder: &Path, prefix: &str, skip: &[String], found: &mut Manifest) -> Result<()> {
        let list = || format!("cannot list {}", folder.display());
        for entry in fs::read_dir(folder).with_context(list)? {
            let entry = entry.with_context(list)?;
            let name = shown(&entry.file_name());
            if skip.contains(&name) {
                continue;
            }
            let (path, name) = (entry.path(), format!("{prefix}{name}"));
            let info = fs::symlink_metadata(&path)?;
            let record = if info.is_symlink() {
                json!(["symlink", shown(fs::read_link(&path)?.as_os_str())])
            } else if info.is_dir() {
                enter(&path, &format!("{name}/"), &[], found)?;
                json!(["dir", mode(&info)])
            } else if info.is_file() {
                json!(["file", mode(&info), info.len(), sha256(&path)?])
            } else {
                json!(["other", format!("0o{:o}", info.mode())])
            };
            found.insert(name, record);
        }
        Ok(())
    }
    let mut found = Manifest::new();
    if root.exists() || is_link(root) {
        enter(root, "", skip, &mut found)?;
    }
    Ok(found)
}

/// Copy a folder with its modes and times. The new folder must not exist.
pub fn copy_tree(from: &Path, to: &Path) -> Result<()> {
    let failed = || format!("cannot copy {} to {}", from.display(), to.display());
    fs::create_dir(to).with_context(failed)?;
    for entry in fs::read_dir(from).with_context(failed)? {
        let source = entry.with_context(failed)?.path();
        let target = to.join(source.file_name().expect("an entry has a name"));
        let info = fs::symlink_metadata(&source).with_context(failed)?;
        if info.is_symlink() {
            symlink(fs::read_link(&source)?, &target).with_context(failed)?;
        } else if info.is_dir() {
            copy_tree(&source, &target)?;
        } else if info.is_file() {
            fs::copy(&source, &target).with_context(failed)?;
            keep_times(&info, &target).with_context(failed)?;
        } else {
            bail!("{} is not a file, a folder or a link", source.display());
        }
    }
    let info = fs::metadata(from).with_context(failed)?;
    keep_times(&info, to).with_context(failed)?;
    fs::set_permissions(to, info.permissions()).with_context(failed)
}

fn keep_times(info: &fs::Metadata, target: &Path) -> std::io::Result<()> {
    let times = FileTimes::new()
        .set_accessed(info.accessed()?)
        .set_modified(info.modified()?);
    File::open(target)?.set_times(times)
}

/// The path with every link on the way followed. Parts that do not exist are kept.
pub fn resolve(path: &Path) -> PathBuf {
    let mut links = 0;
    follow(path, &mut links).unwrap_or_else(|| path.to_owned())
}

fn follow(path: &Path, links: &mut usize) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            part => {
                let next = out.join(part);
                match fs::read_link(&next) {
                    Ok(target) => {
                        *links += 1;
                        if *links > 40 {
                            return None;
                        }
                        out = follow(&out.join(target), links)?;
                    }
                    Err(_) => out = next,
                }
            }
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_has_the_same_manifest_and_times() {
        let folder = tempfile::tempdir().unwrap();
        let (from, to) = (folder.path().join("a"), folder.path().join("b"));
        fs::create_dir_all(from.join("x/empty")).unwrap();
        fs::write(from.join("x/file"), b"data").unwrap();
        fs::set_permissions(from.join("x/file"), fs::Permissions::from_mode(0o640)).unwrap();
        fs::set_permissions(from.join("x"), fs::Permissions::from_mode(0o750)).unwrap();
        symlink("file", from.join("x/link")).unwrap();
        symlink("../gone", from.join("x/dangling")).unwrap();
        copy_tree(&from, &to).unwrap();
        let found = manifest(&to, &[]).unwrap();
        assert_eq!(found, manifest(&from, &[]).unwrap());
        assert_eq!(found["x"], json!(["dir", "0o750"]));
        assert_eq!(found["x/file"][1], "0o640");
        assert_eq!(found["x/dangling"], json!(["symlink", "../gone"]));
        assert_eq!(found.len(), 5);
        let time = |path: PathBuf| fs::metadata(path).unwrap().modified().unwrap();
        assert_eq!(time(from.join("x/file")), time(to.join("x/file")));
        // A second copy never merges into the first one.
        assert!(copy_tree(&from, &to).is_err());
        assert_eq!(manifest(&to, &["x".into()]).unwrap(), Manifest::new());
        assert_eq!(
            manifest(&folder.path().join("none"), &[]).unwrap(),
            Manifest::new()
        );
    }

    #[test]
    fn two_names_never_look_alike() {
        let names: [&[u8]; 7] = [
            b"\xff",
            b"\"\\xFF\"",
            b"\\xFF",
            b"bytes:ff",
            b"bytes:",
            b"ff",
            "\u{fffd}".as_bytes(),
        ];
        let seen: std::collections::BTreeSet<_> = names
            .iter()
            .map(|name| shown(OsStr::from_bytes(name)))
            .collect();
        assert_eq!(seen.len(), names.len(), "{seen:?}");
        assert_eq!(shown(OsStr::new("photo é.jpg")), "photo é.jpg");
    }

    #[test]
    fn links_are_followed_past_a_missing_target() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().canonicalize().unwrap();
        fs::create_dir(root.join("media")).unwrap();
        symlink("../gone/none.jpg", root.join("media/out")).unwrap();
        symlink("loop", root.join("media/loop")).unwrap();
        assert_eq!(resolve(&root.join("media/out")), root.join("gone/none.jpg"));
        assert_eq!(resolve(&root.join("media/a/../b")), root.join("media/b"));
        assert_eq!(resolve(&root.join("media/loop")), root.join("media/loop"));
    }
}
