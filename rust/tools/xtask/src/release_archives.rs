// SPDX-License-Identifier: GPL-3.0-or-later
//! Turn the checked wheels into the downloads on the GitHub Release page.
//!
//! `build` writes one archive for each platform and `checksums.txt`. The programs
//! are the ones in the wheels, byte for byte; nothing is compiled again. `smoke`
//! unpacks an archive and uses it the way a person would.
//!
//! The program finds the viewer page only from a folder named `_bin` beside `web`,
//! so the archives keep those two folders.

use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result, bail};
use clap::Subcommand;
use flate2::read::GzDecoder;
use flate2::{Compression, GzBuilder};
use tar::{EntryType, Header};
use zip::ZipArchive;

use crate::files::{self, repo_root};
use crate::process::{clean_env, clean_up_on_interrupt, command, resolved, run};
use crate::wheel::{self, COMMAND, Entry, Format, PACKAGE, Source, Target, WEB_SUBDIRS};
use crate::{py, release_notes};

const MACOS_NOTE: &str = "
The program is not notarized by Apple. If macOS blocks a copy that you
downloaded with a browser, check it against checksums.txt, then run this in
the unpacked folder:

    xattr -dr com.apple.quarantine .
";

fn readme(version: &str, program: &str, note: &str) -> String {
    format!(
        "\
Archive-TG {version}

Run the program from a terminal:

    {program} --version
    {program} --help

Keep the _bin and web folders together. The viewer page is in web, and the
program looks for it beside _bin. You can start it from any folder.

The backup and the viewer use ffmpeg and ffprobe if they are on your PATH.
{note}
Documentation: https://geiserx.github.io/Archive-TG/
"
    )
}

/// The end of an archive's name: the platform and the file type.
fn suffix(target: &Target) -> Result<&'static str> {
    Ok(match target.triple {
        "x86_64-unknown-linux-musl" => "linux-amd64.tar.gz",
        "aarch64-unknown-linux-musl" => "linux-arm64.tar.gz",
        "x86_64-apple-darwin" => "macos-amd64.tar.gz",
        "aarch64-apple-darwin" => "macos-arm64.tar.gz",
        "x86_64-pc-windows-msvc" => "windows-amd64.zip",
        other => bail!("{other} has no release archive"),
    })
}

/// Every file of the archive, from a wheel that passed the check.
fn contents(path: &Path, target: &Target, version: &str) -> Result<Vec<Entry>> {
    let (program, shown, note) = match target.format {
        Format::Pe { .. } => (format!("{COMMAND}.exe"), format!("_bin\\{COMMAND}.exe"), ""),
        Format::MachO { .. } => (COMMAND.into(), format!("./_bin/{COMMAND}"), MACOS_NOTE),
        Format::Elf { .. } => (COMMAND.into(), format!("./_bin/{COMMAND}"), ""),
    };
    let mut entries = vec![Entry::file("README.txt", readme(version, &shown, note))];
    let mut zip = ZipArchive::new(BufReader::new(File::open(path)?))?;
    for index in 0..zip.len() {
        let mut file = zip.by_index(index)?;
        let name = file.name()?.into_owned();
        let (package, rest) = name.split_once('/').unwrap_or((&name, ""));
        let web = WEB_SUBDIRS
            .iter()
            .any(|sub| rest.starts_with(&format!("web/{sub}/")));
        let mut data = Vec::new();
        file.read_to_end(&mut data)?;
        if let Some(license) = rest.strip_prefix("licenses/") {
            entries.push(Entry::file(license, data));
        } else if package == PACKAGE && rest.starts_with("_bin/") {
            entries.push(Entry::program(format!("_bin/{program}"), data));
        } else if package == PACKAGE && web {
            entries.push(Entry::file(rest, data));
        }
    }
    entries.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(entries)
}

/// Write the archive under one top folder. The same inputs give the same bytes.
fn write(path: &Path, root: &str, mut entries: Vec<Entry>) -> Result<()> {
    for entry in &mut entries {
        entry.name = format!("{root}/{}", entry.name);
    }
    if path.extension().is_some_and(|extension| extension == "zip") {
        return wheel::write_zip(path, &entries);
    }
    let file = File::create(path).with_context(|| format!("cannot write {}", path.display()))?;
    let packed = GzBuilder::new()
        .mtime(0)
        .write(BufWriter::new(file), Compression::best());
    let mut tar = tar::Builder::new(packed);
    for entry in &entries {
        let mut header = Header::new_ustar();
        header.set_entry_type(EntryType::Regular);
        header.set_size(entry.data.len() as u64);
        header.set_mode(if entry.executable { 0o755 } else { 0o644 });
        header.set_mtime(0);
        header.set_uid(0);
        header.set_gid(0);
        header
            .set_path(&entry.name)
            .with_context(|| format!("{} does not fit a tar header", entry.name))?;
        header.set_cksum();
        tar.append(&header, entry.data.as_slice())?;
    }
    tar.into_inner()?.finish()?.flush()?;
    Ok(())
}

pub fn build(
    tag: &str,
    wheels: &[PathBuf],
    source: &Source,
    out: &Path,
    unchecked: bool,
) -> Result<()> {
    release_notes::check_tag(tag, &source.repo)?;
    wheel::check_set(wheels, source, unchecked, true)?;
    let version = tag.strip_prefix('v').unwrap_or(tag);
    fs::create_dir_all(out).with_context(|| format!("cannot create {}", out.display()))?;
    let mut sums = Vec::new();
    for path in wheels {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let Some(target) = Target::of_wheel(&name) else {
            continue; // The archive-tg wheel holds no program.
        };
        let suffix = suffix(target)?;
        let platform = suffix.split('.').next().unwrap_or(suffix);
        let root = format!("{COMMAND}-{version}-{platform}");
        let name = format!("{COMMAND}-{version}-{suffix}");
        let archive = out.join(&name);
        write(&archive, &root, contents(path, target, version)?)?;
        sums.push((name, files::sha256(&files::read(&archive)?)));
    }
    sums.sort();
    // The format of `sha256sum -c` and `shasum -a 256 -c`.
    let sums: String = sums
        .iter()
        .map(|(name, sum)| format!("{sum}  {name}\n"))
        .collect();
    fs::write(out.join("checksums.txt"), sums)?;
    Ok(())
}

/// Unpack regular files and folders only, and nothing outside `folder`.
fn unpack_tar(archive: &Path, folder: &Path) -> Result<()> {
    let file = BufReader::new(File::open(archive)?);
    for entry in tar::Archive::new(GzDecoder::new(file)).entries()? {
        let mut entry = entry?;
        let path = entry.path()?.into_owned();
        let kind = entry.header().entry_type();
        let inside = path
            .components()
            .all(|part| matches!(part, Component::Normal(_)));
        if !inside || !(kind.is_file() || kind.is_dir()) {
            bail!(
                "{}: refused to unpack {}",
                archive.display(),
                path.display()
            );
        }
        entry.unpack_in(folder)?;
    }
    Ok(())
}

/// The one program of an unpacked archive.
fn program(app: &Path) -> Result<PathBuf> {
    let mut found = Vec::new();
    for root in fs::read_dir(app)? {
        let Ok(files) = fs::read_dir(root?.path().join("_bin")) else {
            continue;
        };
        for file in files {
            let file = file?;
            if file.file_name().to_string_lossy().starts_with(COMMAND) {
                found.push(file.path());
            }
        }
    }
    match found.as_slice() {
        [program] => Ok(program.clone()),
        _ => bail!("expected one _bin/{COMMAND}, found {}", found.len()),
    }
}

/// Unpack the archive, then migrate an archive and open the viewer from another folder.
pub fn smoke(archive: &Path, repo: &Path) -> Result<()> {
    clean_up_on_interrupt();
    let folder = tempfile::tempdir()?;
    let root = resolved(folder.path());
    let app = root.join("app");
    fs::create_dir(&app)?;
    if archive
        .extension()
        .is_some_and(|extension| extension == "zip")
    {
        ZipArchive::new(BufReader::new(File::open(archive)?))?.extract(&app)?;
    } else {
        unpack_tar(archive, &app)?;
    }
    let program = program(&app)?;
    let work = root.join("work");
    let data = work.join("backups");
    fs::create_dir_all(&data)?;
    let mut env = clean_env(&[]);
    let expected = format!("Archive-TG {}", wheel::project(repo)?.1);
    let printed = run(&mut command(&program, &["--version"], &work, &env))?;
    if printed.trim() != expected {
        bail!(
            "--version printed {}, expected {}",
            py::string(printed.trim()),
            py::string(&expected)
        );
    }
    env.insert("DB_TYPE".into(), "sqlite".into());
    env.insert("BACKUP_PATH".into(), data.into());
    run(&mut command(&program, &["migrate"], &work, &env))?;
    wheel::probe_viewer(&program, &work, &env)?;
    let name = archive.file_name().unwrap_or_default();
    println!("{}: ok", name.to_string_lossy());
    Ok(())
}

#[derive(Subcommand)]
pub enum Task {
    /// Pack the programs of the wheels with their checksums
    Build {
        tag: String,
        #[arg(required = true)]
        wheels: Vec<PathBuf>,
        #[arg(long)]
        out: PathBuf,
    },
    /// Unpack an archive and use its program
    Smoke { archive: PathBuf },
}

pub fn main(task: Task) -> Result<()> {
    match task {
        Task::Build { tag, wheels, out } => {
            build(&tag, &wheels, &Source::new(repo_root()), &out, false)
        }
        Task::Smoke { archive } => smoke(&archive, &repo_root()),
    }
}

#[cfg(test)]
mod tests;
