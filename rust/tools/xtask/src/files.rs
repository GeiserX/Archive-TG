// SPDX-License-Identifier: GPL-3.0-or-later
//! Reading files the same way on every checkout and system.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde_json::Value;
use sha2::{Digest, Sha256};

fn is_repo_root(path: &Path) -> bool {
    path.join("rust/tools/Cargo.toml").is_file() && path.join("rust/Cargo.toml").is_file()
}

/// The checkout this program is running in, or the one it was built from.
pub fn repo_root() -> PathBuf {
    if let Some(manifest) = std::env::var_os("CARGO_MANIFEST_DIR")
        && let Some(found) = Path::new(&manifest)
            .ancestors()
            .find(|path| is_repo_root(path))
    {
        return found.to_path_buf();
    }
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR")); // rust/tools/xtask
    manifest
        .ancestors()
        .nth(3)
        .expect("three folders up")
        .into()
}

pub fn read(path: &Path) -> Result<Vec<u8>> {
    fs::read(path).with_context(|| format!("cannot read {}", path.display()))
}

/// The UTF-8 text of a file, with LF line ends whatever the checkout has.
pub fn read_text(path: &Path) -> Result<String> {
    let text = String::from_utf8(read(path)?)
        .with_context(|| format!("{} is not UTF-8 text", path.display()))?;
    Ok(lf(&text))
}

pub fn lf(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

/// A TOML file as JSON values, tables in file order.
pub fn read_toml(path: &Path) -> Result<Value> {
    let text = read_text(path)?;
    toml::from_str(&text).with_context(|| format!("{} is not valid TOML", path.display()))
}

pub fn sha256(data: &[u8]) -> String {
    Sha256::digest(data)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// A relative path with forward slashes on every system.
pub fn slashed(path: &Path) -> String {
    let parts: Vec<_> = path
        .components()
        .map(|part| part.as_os_str().to_string_lossy())
        .collect();
    parts.join("/")
}

/// Every file, folder and link below `root`, relative to it, in the order of the path parts.
/// A link to a folder is listed but not entered. A missing `root` has no entries.
pub fn walk(root: &Path) -> Result<Vec<PathBuf>> {
    fn enter(root: &Path, folder: &Path, found: &mut Vec<PathBuf>) -> Result<()> {
        let full = root.join(folder);
        let entries =
            fs::read_dir(&full).with_context(|| format!("cannot list {}", full.display()));
        for entry in entries? {
            let entry = entry?;
            let path = folder.join(entry.file_name());
            if entry.file_type()?.is_dir() {
                enter(root, &path, found)?;
            }
            found.push(path);
        }
        Ok(())
    }
    let mut found = Vec::new();
    if root.is_dir() {
        enter(root, Path::new(""), &mut found)?;
    }
    found.sort();
    Ok(found)
}
