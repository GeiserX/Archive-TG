// SPDX-License-Identifier: GPL-3.0-or-later
//! Build, check, smoke-test and release-gate the Archive-TG binary wheels.
//!
//! `build` writes the `telegram-archive` wheel, which holds the program and both
//! commands. `wrapper` writes the `archive-tg` wheel, which holds no files of its
//! own and depends on the same version of `telegram-archive`.
//!
//! The version has one source: `[project].version` in the repository's
//! `pyproject.toml`, the same file `ta-export/build.rs` compiles into
//! `archive-tg --version`. `build` refuses a binary that does not carry that
//! version, `smoke` runs the installed program and compares its output, and `gate`
//! refuses a tag that is not that exact stable version.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, BufWriter, Cursor, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, LazyLock, Mutex, mpsc};
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use clap::Subcommand;
use clap::builder::PossibleValuesParser;
use regex::Regex;
use serde_json::Value;
use sha2::{Digest, Sha256};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, DateTime, System, ZipArchive, ZipWriter};

use crate::files::{self, read_text, repo_root, slashed, walk};
use crate::process::{
    self, Env, ProcessTree, assert_none_running, clean_env, command, python, run,
};
use crate::py;

const NAME: &str = "telegram-archive";
const WRAPPER: &str = "archive-tg";
const WRAPPER_PACKAGE: &str = "archive_tg";
pub const PACKAGE: &str = "telegram_archive";
pub const COMMAND: &str = "archive-tg";
const PROGRAM: &str = "telegram-archive";
const ENTRY_POINTS: &str = "[console_scripts]\narchive-tg = telegram_archive._binary:main\ntelegram-archive = telegram_archive._binary:main\n";

const REQUIRES_PYTHON: &str = ">=3.10";
const EXTRA_CLASSIFIERS: [&str; 2] = ["Environment :: Console", "Programming Language :: Rust"];
const FIRST_BINARY_MAJOR: &str = "10";

/// What the program of a target must be, as its header says it.
pub enum Format {
    Elf {
        machine: u16,
    },
    /// `newest` is the newest macOS a program may need: the version in the wheel's tag.
    MachO {
        cpu: u32,
        newest: (u32, u32),
    },
    Pe {
        machine: u16,
    },
}

pub struct Target {
    pub triple: &'static str,
    pub platform: &'static str,
    pub format: Format,
}

/// The musl builds are static, so one wheel serves glibc and musl systems alike.
pub const TARGETS: [Target; 5] = [
    Target {
        triple: "x86_64-unknown-linux-musl",
        platform: "manylinux_2_17_x86_64.manylinux2014_x86_64.musllinux_1_2_x86_64",
        format: Format::Elf { machine: 62 },
    },
    Target {
        triple: "aarch64-unknown-linux-musl",
        platform: "manylinux_2_17_aarch64.manylinux2014_aarch64.musllinux_1_2_aarch64",
        format: Format::Elf { machine: 183 },
    },
    Target {
        triple: "x86_64-apple-darwin",
        platform: "macosx_10_12_x86_64",
        format: Format::MachO {
            cpu: 0x0100_0007,
            newest: (10, 12),
        },
    },
    Target {
        triple: "aarch64-apple-darwin",
        platform: "macosx_11_0_arm64",
        format: Format::MachO {
            cpu: 0x0100_000C,
            newest: (11, 0),
        },
    },
    Target {
        triple: "x86_64-pc-windows-msvc",
        platform: "win_amd64",
        format: Format::Pe { machine: 0x8664 },
    },
];

impl Target {
    pub fn find(triple: &str) -> Result<&'static Target> {
        TARGETS.iter().find(|t| t.triple == triple).ok_or_else(|| {
            let known: Vec<_> = TARGETS.iter().map(|t| t.triple).collect();
            anyhow!(
                "unknown target {}; known: {}",
                py::string(triple),
                known.join(", ")
            )
        })
    }

    /// The target of a `telegram-archive` wheel, or `None` for any other file name.
    pub fn of_wheel(name: &str) -> Option<&'static Target> {
        let platform = &WHEEL_FILE.captures(name)?["platform"];
        TARGETS.iter().find(|t| t.platform == platform)
    }

    fn is_windows(&self) -> bool {
        matches!(self.format, Format::Pe { .. })
    }

    fn program(&self) -> String {
        format!("{PROGRAM}{}", if self.is_windows() { ".exe" } else { "" })
    }
}

const SHIM_FILES: [&str; 7] = [
    "__init__.py",
    "__main__.py",
    "_binary.py",
    "_retired.py",
    "config.py",
    "telegram_backup.py",
    "web/main.py",
];
pub const WEB_SUBDIRS: [&str; 2] = ["templates", "static"];

fn pattern(text: &str) -> Regex {
    Regex::new(text).expect("a valid pattern")
}

static STABLE: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$"));
/// Canonical PEP 440 forms the builder accepts; only STABLE may be published.
static VERSION: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"^(0|[1-9][0-9]*)(\.(0|[1-9][0-9]*)){2}((a|b|rc)(0|[1-9][0-9]*))?(\.dev(0|[1-9][0-9]*))?$",
    )
});
static WHEEL_FILE: LazyLock<Regex> = LazyLock::new(|| {
    pattern(r"^telegram_archive-(?P<version>[^-]+)-py3-none-(?P<platform>[^-]+)\.whl$")
});

/// Where a wheel's files come from: the checkout, and the Python package beside this tool.
pub struct Source {
    pub repo: PathBuf,
    pub shim: PathBuf,
}

impl Source {
    pub fn new(repo: impl Into<PathBuf>) -> Self {
        Self {
            repo: repo.into(),
            shim: repo_root().join("rust/packaging/python/telegram_archive"),
        }
    }
}

// --- version -------------------------------------------------------------

/// `[project]` of the repository's pyproject.toml, and its version.
pub fn project(repo: &Path) -> Result<(Value, String)> {
    let path = repo.join("pyproject.toml");
    let shown = path.display();
    let mut data =
        files::read_toml(&path).with_context(|| format!("cannot read [project] from {shown}"))?;
    let data = data["project"].take();
    if data.is_null() {
        bail!("cannot read [project] from {shown}: there is no such table");
    }
    if data["name"] != NAME {
        bail!(
            "{shown}: project.name is {}, expected {}",
            py::value(&data["name"]),
            py::string(NAME)
        );
    }
    let version = data["version"].as_str().unwrap_or_default().to_owned();
    if !VERSION.is_match(&version) {
        bail!(
            "{shown}: project.version {} is not a canonical X.Y.Z[aN|bN|rcN][.devN] version",
            py::string(&version)
        );
    }
    Ok((data, version))
}

/// Require a stable vX.Y.Z tag equal to pyproject, 10 or later.
pub fn gate(tag: &str, repo: &Path) -> Result<String> {
    let (_, version) = project(repo)?;
    if tag.strip_prefix('v') != Some(&version) {
        bail!(
            "tag {} does not match pyproject.toml version {}",
            py::string(tag),
            py::string(&version)
        );
    }
    let Some(parts) = STABLE.captures(&version) else {
        bail!("{version} is a pre-release or development version; only X.Y.Z is published");
    };
    // No leading zeros, so the longer number is the greater one.
    let major = &parts[1];
    if (major.len(), major) < (FIRST_BINARY_MAJOR.len(), FIRST_BINARY_MAJOR) {
        bail!("{version} is below {FIRST_BINARY_MAJOR}.0.0; 9.x stays the pure Python package");
    }
    Ok(version)
}

// --- binary format -------------------------------------------------------

/// Little-endian fields of a program header. A field past the end is an error.
struct Header<'a>(&'a [u8]);

impl Header<'_> {
    fn bytes<const N: usize>(&self, offset: u64) -> Result<[u8; N]> {
        usize::try_from(offset)
            .ok()
            .and_then(|start| self.0.get(start..start.checked_add(N)?)?.try_into().ok())
            .context("the program is truncated")
    }

    fn u16(&self, offset: u64) -> Result<u16> {
        Ok(u16::from_le_bytes(self.bytes(offset)?))
    }

    fn u32(&self, offset: u64) -> Result<u32> {
        Ok(u32::from_le_bytes(self.bytes(offset)?))
    }

    fn u64(&self, offset: u64) -> Result<u64> {
        Ok(u64::from_le_bytes(self.bytes(offset)?))
    }

    /// Minimum macOS version from LC_BUILD_VERSION or LC_VERSION_MIN_MACOSX.
    fn macos_minimum(&self) -> Result<Option<(u32, u32)>> {
        let (commands, size_of_commands) = (self.u32(16)?, self.u32(20)?);
        let end = (32 + u64::from(size_of_commands)).min(self.0.len() as u64);
        let mut offset = 32;
        for _ in 0..commands {
            if offset + 8 > end {
                break;
            }
            let (command, size) = (self.u32(offset)?, self.u32(offset + 4)?);
            if size < 8 {
                break;
            }
            let field = match command {
                0x32 => 12, // LC_BUILD_VERSION: cmd, cmdsize, platform, minos
                0x24 => 8,  // LC_VERSION_MIN_MACOSX: cmd, cmdsize, version
                _ => {
                    offset += u64::from(size);
                    continue;
                }
            };
            let version = self.u32(offset + field)?;
            return Ok(Some((version >> 16, (version >> 8) & 0xFF)));
        }
        Ok(None)
    }
}

/// Refuse a program built for another platform, or a Linux one that is not static.
pub fn check_binary(data: &[u8], target: &Target) -> Result<()> {
    let header = Header(data);
    let triple = target.triple;
    match target.format {
        Format::Elf { machine } => {
            if !data.starts_with(b"\x7fELF") || header.bytes(4)? != [2, 1] {
                bail!("not a 64-bit little-endian ELF executable");
            }
            if header.u16(18)? != machine {
                bail!("ELF machine is not {machine} for {triple}");
            }
            let (offset, size, count) = (header.u64(32)?, header.u16(54)?, header.u16(56)?);
            for index in 0..u64::from(count) {
                let entry = offset.saturating_add(index * u64::from(size));
                if header.u32(entry)? == 3 {
                    // PT_INTERP
                    bail!(
                        "the Linux program is dynamically linked; build it static with the musl target"
                    );
                }
            }
        }
        Format::MachO { cpu, newest } => {
            if !data.starts_with(b"\xcf\xfa\xed\xfe") {
                bail!("not a thin 64-bit Mach-O executable");
            }
            if header.u32(4)? != cpu {
                bail!("Mach-O CPU type is not {cpu:#x} for {triple}");
            }
            let minimum = header.macos_minimum()?;
            if minimum.is_none_or(|minimum| minimum > newest) {
                let minimum =
                    minimum.map_or("an unknown version".into(), |(a, b)| format!("{a}.{b}"));
                let (major, minor) = newest;
                bail!(
                    "the program needs macOS {minimum}, newer than the wheel tag's {major}.{minor}; \
                     set MACOSX_DEPLOYMENT_TARGET={major}.{minor}"
                );
            }
        }
        Format::Pe { machine } => {
            if !data.starts_with(b"MZ") {
                bail!("not a Windows PE executable");
            }
            let pe = u64::from(header.u32(0x3C)?);
            if header.bytes(pe).ok() != Some(*b"PE\0\0") || header.u16(pe + 4)? != machine {
                bail!("PE machine is not {machine:#x} for {triple}");
            }
        }
    }
    Ok(())
}

fn contains(data: &[u8], text: &str) -> bool {
    regex::bytes::Regex::new(&regex::escape(text))
        .expect("an escaped text")
        .is_match(data)
}

// --- writing wheels ------------------------------------------------------

/// One file of an archive.
#[derive(Clone)]
pub struct Entry {
    pub name: String,
    pub data: Vec<u8>,
    pub executable: bool,
}

impl Entry {
    pub fn file(name: impl Into<String>, data: impl Into<Vec<u8>>) -> Self {
        Self {
            name: name.into(),
            data: data.into(),
            executable: false,
        }
    }

    pub fn program(name: impl Into<String>, data: impl Into<Vec<u8>>) -> Self {
        Self {
            executable: true,
            ..Self::file(name, data)
        }
    }
}

fn hash(data: &[u8]) -> String {
    format!("sha256={}", URL_SAFE_NO_PAD.encode(Sha256::digest(data)))
}

/// The bytes a wheel holds for a source file: text gets LF whatever the checkout has.
fn packed(path: &Path) -> Result<Vec<u8>> {
    let data = files::read(path)?;
    match String::from_utf8(data) {
        Ok(text) if !text.contains('\0') => Ok(text.replace("\r\n", "\n").into_bytes()),
        Ok(text) => Ok(text.into_bytes()),
        Err(binary) => Ok(binary.into_bytes()),
    }
}

fn files_under(root: &Path) -> Result<Vec<(String, PathBuf)>> {
    let mut out = Vec::new();
    for relative in walk(root)? {
        let hidden = relative.iter().any(|part| {
            part.to_string_lossy().starts_with('.') || part == OsStr::new("__pycache__")
        });
        if hidden || relative.extension() == Some(OsStr::new("pyc")) {
            continue;
        }
        let path = root.join(&relative);
        if path.is_symlink() {
            bail!(
                "{} is a symbolic link; the wheel ships regular files only",
                path.display()
            );
        }
        if path.is_file() {
            out.push((slashed(&relative), path));
        }
    }
    Ok(out)
}

fn strings(value: &Value) -> impl Iterator<Item = &str> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
}

fn text<'a>(data: &'a Value, key: &str) -> Result<&'a str> {
    data[key]
        .as_str()
        .with_context(|| format!("pyproject.toml has no project.{key}"))
}

/// What differs between the metadata of the two packages.
struct About<'a> {
    name: &'a str,
    version: &'a str,
    summary: &'a str,
    readme: &'a str,
    classifiers: &'a [&'a str],
    requires: &'a [String],
}

/// Core metadata 2.4 from the root pyproject's shared fields.
fn metadata(data: &Value, about: &About) -> Result<String> {
    let mut lines = vec![
        "Metadata-Version: 2.4".to_owned(),
        format!("Name: {}", about.name),
        format!("Version: {}", about.version),
        format!("Summary: {}", about.summary),
    ];
    for author in data["authors"].as_array().into_iter().flatten() {
        if let (Some(name), Some(email)) = (author["name"].as_str(), author["email"].as_str()) {
            lines.push(format!("Author-email: {name} <{email}>"));
        }
    }
    let keywords: Vec<_> = strings(&data["keywords"]).collect();
    if !keywords.is_empty() {
        lines.push(format!("Keywords: {}", keywords.join(",")));
    }
    lines.push(format!("License-Expression: {}", text(data, "license")?));
    lines.extend(strings(&data["license-files"]).map(|file| format!("License-File: {file}")));
    let classifiers: BTreeSet<_> = strings(&data["classifiers"])
        .filter(|c| !c.starts_with("Programming Language :: Python :: 3."))
        .chain(about.classifiers.iter().copied())
        .collect();
    lines.extend(classifiers.iter().map(|c| format!("Classifier: {c}")));
    lines.push(format!("Requires-Python: {REQUIRES_PYTHON}"));
    lines.extend(about.requires.iter().map(|r| format!("Requires-Dist: {r}")));
    for (label, url) in data["urls"].as_object().into_iter().flatten() {
        let url = url.as_str().context("project.urls must hold text")?;
        lines.push(format!("Project-URL: {label}, {url}"));
    }
    lines.push("Description-Content-Type: text/markdown".into());
    Ok(format!("{}\n\n{}", lines.join("\n"), about.readme))
}

fn wheel_file<'a>(tags: impl IntoIterator<Item = &'a str>, pure: bool) -> String {
    let mut out = format!(
        "Wheel-Version: 1.0\nGenerator: archive-tg rust/tools/xtask\nRoot-Is-Purelib: {pure}\n"
    );
    for tag in tags {
        out.push_str(&format!("Tag: py3-none-{tag}\n"));
    }
    out
}

fn license_entries(source: &Source, data: &Value, info: &str) -> Result<Vec<Entry>> {
    strings(&data["license-files"])
        .map(|name| {
            let data = packed(&source.repo.join(name))?;
            Ok(Entry::file(format!("{info}/licenses/{name}"), data))
        })
        .collect()
}

/// One RECORD field, quoted when it holds a character that CSV gives a meaning.
fn csv_field(field: &str) -> String {
    if field.contains([',', '"', '\r', '\n']) {
        format!("\"{}\"", field.replace('"', "\"\""))
    } else {
        field.to_owned()
    }
}

/// The rows of a CSV text. An empty line is a row without fields.
fn csv_rows(text: &str) -> Result<Vec<Vec<String>>> {
    let mut rows = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let mut row = Vec::new();
        loop {
            let mut field = String::new();
            let quoted = rest.starts_with('"');
            if quoted {
                rest = &rest[1..];
                loop {
                    let end = rest.find('"').context("a quoted field has no end")?;
                    field.push_str(&rest[..end]);
                    rest = &rest[end + 1..];
                    match rest.strip_prefix('"') {
                        Some(after) => rest = after,
                        None => break,
                    }
                    field.push('"');
                }
            }
            let end = rest.find([',', '\n', '\r']).unwrap_or(rest.len());
            field.push_str(&rest[..end]);
            rest = &rest[end..];
            let more = rest.strip_prefix(',');
            if !(row.is_empty() && field.is_empty() && !quoted && more.is_none()) {
                row.push(field);
            }
            match more {
                Some(after) => rest = after,
                None => break,
            }
        }
        if !rest.is_empty() {
            let after = rest.strip_prefix("\r\n").or(rest.strip_prefix('\n'));
            rest = after.context("a line ends with a lone carriage return")?;
        }
        rows.push(row);
    }
    Ok(rows)
}

/// Write a zip whose bytes depend only on its entries.
pub fn write_zip<'a>(path: &Path, entries: impl IntoIterator<Item = &'a Entry>) -> Result<()> {
    let file = File::create(path).with_context(|| format!("cannot write {}", path.display()))?;
    let mut zip = ZipWriter::new(BufWriter::new(file));
    for entry in entries {
        // A fixed timestamp keeps two builds of the same inputs byte-identical.
        let options = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated)
            .compression_level(Some(9))
            .last_modified_time(DateTime::default())
            // Otherwise a build on Windows drops the modes, and with them the program's.
            .system(System::Unix)
            .unix_permissions(if entry.executable { 0o755 } else { 0o644 });
        zip.start_file(entry.name.as_str(), options)?;
        zip.write_all(&entry.data)?;
    }
    zip.finish()?.flush()?;
    Ok(())
}

/// The name, files and metadata folder of a wheel, RECORD excluded.
pub struct Wheel {
    pub name: String,
    pub info: String,
    pub entries: Vec<Entry>,
}

impl Wheel {
    /// Write the wheel with RECORD last, deterministically, through a temporary file.
    pub fn write(&self, folder: &Path) -> Result<PathBuf> {
        let names: BTreeSet<_> = self.entries.iter().map(|entry| &entry.name).collect();
        if names.len() != self.entries.len() {
            bail!("duplicate paths in the wheel");
        }
        let mut record = String::new();
        for Entry { name, data, .. } in &self.entries {
            let name = csv_field(name);
            record.push_str(&format!("{name},{},{}\n", hash(data), data.len()));
        }
        let name = format!("{}/RECORD", self.info);
        record.push_str(&format!("{},,\n", csv_field(&name)));
        let record = Entry::file(name, record);
        fs::create_dir_all(folder)
            .with_context(|| format!("cannot create {}", folder.display()))?;
        let path = folder.join(&self.name);
        let partial = path.with_extension("tmp");
        write_zip(&partial, self.entries.iter().chain([&record]))?;
        fs::rename(&partial, &path)?;
        Ok(path)
    }
}

// --- telegram-archive wheel ----------------------------------------------

/// Every file of the `telegram-archive` wheel, in wheel order.
pub fn native(source: &Source, binary: &Path, target: &Target, unchecked: bool) -> Result<Wheel> {
    let (data, version) = project(&source.repo)?;
    let program = files::read(binary)?;
    if !unchecked {
        check_binary(&program, target)?;
    }
    // Reject stale binaries before running the installed version check.
    if !contains(&program, &version) {
        bail!(
            "{} does not contain version {version}; rebuild it from this checkout",
            binary.display()
        );
    }
    let generated = source.shim.join("_version.py");
    if generated.exists() {
        bail!(
            "{} must not exist; the build generates it",
            generated.display()
        );
    }

    let mut entries = Vec::new();
    for file in SHIM_FILES {
        let data = packed(&source.shim.join(file))?;
        entries.push(Entry::file(format!("{PACKAGE}/{file}"), data));
    }
    entries.push(Entry::file(
        format!("{PACKAGE}/_version.py"),
        version_module(&version),
    ));
    entries.push(Entry::program(
        format!("{PACKAGE}/_bin/{}", target.program()),
        program,
    ));
    let web = source.repo.join("web");
    if !web.join("templates/index.html").is_file() {
        bail!(
            "{}/templates/index.html is missing; the viewer cannot start without it",
            web.display()
        );
    }
    for sub in WEB_SUBDIRS {
        for (relative, path) in files_under(&web.join(sub))? {
            let name = format!("{PACKAGE}/web/{sub}/{relative}");
            entries.push(Entry::file(name, packed(&path)?));
        }
    }

    let info = format!("{PACKAGE}-{version}.dist-info");
    let readme = data["readme"].as_str().unwrap_or("README.md");
    let readme = read_text(&source.repo.join(readme))?;
    let about = About {
        name: NAME,
        version: &version,
        summary: text(&data, "description")?,
        readme: &readme,
        classifiers: &EXTRA_CLASSIFIERS,
        requires: &[],
    };
    let meta = metadata(&data, &about)?;
    entries.push(Entry::file(format!("{info}/METADATA"), meta));
    let tags = wheel_file(target.platform.split('.'), false);
    entries.push(Entry::file(format!("{info}/WHEEL"), tags));
    entries.push(Entry::file(
        format!("{info}/entry_points.txt"),
        ENTRY_POINTS,
    ));
    entries.extend(license_entries(source, &data, &info)?);
    Ok(Wheel {
        name: format!("{PACKAGE}-{version}-py3-none-{}.whl", target.platform),
        info,
        entries,
    })
}

fn version_module(version: &str) -> String {
    format!("__version__ = \"{version}\"\n")
}

// --- archive-tg wheel ----------------------------------------------------

const WRAPPER_README: &str = "\
# archive-tg

This package installs [telegram-archive](https://pypi.org/project/telegram-archive/),
which holds Archive-TG and the `archive-tg` command. It has no files of its own.

Install `telegram-archive` directly:

```bash
python -m pip install telegram-archive
```
";

/// The archive-tg wheel: metadata and the license, no module and no command.
pub fn wrapper(source: &Source) -> Result<Wheel> {
    let (data, version) = project(&source.repo)?;
    let info = format!("{WRAPPER_PACKAGE}-{version}.dist-info");
    let about = About {
        name: WRAPPER,
        version: &version,
        summary: "Installs Archive-TG, which is published as telegram-archive.",
        readme: WRAPPER_README,
        classifiers: &[],
        requires: &[format!("{NAME}=={version}")],
    };
    let mut entries = vec![
        Entry::file(format!("{info}/METADATA"), metadata(&data, &about)?),
        Entry::file(format!("{info}/WHEEL"), wheel_file(["any"], true)),
    ];
    entries.extend(license_entries(source, &data, &info)?);
    Ok(Wheel {
        name: format!("{WRAPPER_PACKAGE}-{version}-py3-none-any.whl"),
        info,
        entries,
    })
}

// --- check ---------------------------------------------------------------

fn file_name(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

/// The type and permission bits of a file in a wheel, for every platform: installers on
/// POSIX apply them, and our own writer sets them on Windows wheels too.
const FILE_TYPE: u32 = 0o170_000;
const REGULAR: u32 = 0o100_000;
const PROGRAM_MODE: u32 = 0o755;
const FILE_MODE: u32 = 0o644;

/// The files of a wheel by name.
struct Contents {
    names: Vec<String>,
    files: BTreeMap<String, Vec<u8>>,
}

impl Contents {
    /// Read a wheel whose RECORD lists every entry once, comes last and has every hash and
    /// size right. Every entry is a regular file, and only `program` is executable.
    fn read(path: &Path, info: &str, program: Option<&str>) -> Result<Self> {
        let label = file_name(path);
        let data = files::read(path)?;
        let mut zip = ZipArchive::new(Cursor::new(&data))?;
        let mut names = Vec::new();
        for index in 0..zip.len() {
            names.push(zip.by_index(index)?.name()?.into_owned());
        }
        // ZipArchive keeps one entry of each name, so only the count in the end record of the
        // file shows a duplicate. That record is 22 bytes when there is no archive comment.
        let end = data
            .len()
            .checked_sub(22)
            .map_or(&[][..], |start| &data[start..]);
        if !end.starts_with(b"PK\x05\x06") {
            bail!("{label}: has an archive comment");
        }
        if usize::from(u16::from_le_bytes([end[10], end[11]])) != names.len() {
            bail!("{label}: duplicate entries");
        }
        let record = format!("{info}/RECORD");
        if names.last() != Some(&record) {
            bail!("{label}: RECORD must be the last entry");
        }
        let mut files = BTreeMap::new();
        for name in &names {
            let mut entry = zip.by_name(name)?;
            // As an installer reads it: `unix_mode` hides the setuid bit, and makes up a mode for
            // an entry without one. No file type is no proof of a regular file.
            let mode = entry.external_attributes() >> 16;
            if mode & FILE_TYPE != REGULAR {
                bail!("{label}: {name} is not a regular file (mode {mode:06o})");
            }
            let expected = if program == Some(name) {
                PROGRAM_MODE
            } else {
                FILE_MODE
            };
            let permissions = mode & !FILE_TYPE;
            if permissions != expected {
                bail!("{label}: {name} has permissions {permissions:04o}, expected {expected:04o}");
            }
            let mut content = Vec::new();
            entry.read_to_end(&mut content)?;
            files.insert(name.clone(), content);
        }
        let contents = Self { names, files };
        let rows = csv_rows(contents.text(&record)?)
            .with_context(|| format!("{label}: RECORD is not valid CSV"))?;
        if let Some(row) = rows.iter().find(|row| row.len() != 3) {
            bail!("{label}: RECORD row must have 3 fields, got {}", row.len());
        }
        let recorded: BTreeMap<_, _> = rows.iter().map(|row| (&row[0], &row[1..])).collect();
        if !recorded.keys().copied().eq(contents.files.keys()) || rows.len() != contents.names.len()
        {
            bail!("{label}: RECORD does not list exactly the files in the wheel");
        }
        for (name, content) in &contents.files {
            if *name == record {
                if recorded[name] != ["", ""] {
                    bail!("{label}: RECORD must have an empty hash and size");
                }
            } else if recorded[name] != [hash(content), content.len().to_string()] {
                bail!("{label}: {name} does not match its RECORD hash or size");
            }
        }
        Ok(contents)
    }

    fn data(&self, name: &str) -> Option<&[u8]> {
        self.files.get(name).map(Vec::as_slice)
    }

    fn text(&self, name: &str) -> Result<&str> {
        let data = self
            .data(name)
            .with_context(|| format!("{name} is missing"))?;
        std::str::from_utf8(data).with_context(|| format!("{name} is not UTF-8 text"))
    }
}

/// The archive-tg wheel must hold exactly what this checkout builds.
pub fn check_wrapper(path: &Path, source: &Source) -> Result<()> {
    let label = file_name(path);
    let (_, version) = project(&source.repo)?;
    let expected = wrapper(source)?;
    if label != expected.name {
        bail!("{label}: not the {WRAPPER} wheel of {version}");
    }
    let found = Contents::read(path, &expected.info, None)?;
    let same = |entry: &Entry| found.data(&entry.name) == Some(&entry.data);
    if found.names.len() != expected.entries.len() + 1 || !expected.entries.iter().all(same) {
        bail!("{label}: must hold only its metadata and depend on {NAME}=={version}");
    }
    Ok(())
}

/// Inspect a native wheel the way an installer would, plus our own rules. Returns its target.
pub fn check(path: &Path, source: &Source, unchecked: bool) -> Result<&'static Target> {
    let label = file_name(path);
    let Some(name) = WHEEL_FILE.captures(&label) else {
        bail!("{label}: not a supported py3-none-<platform> wheel name");
    };
    let (data, version) = project(&source.repo)?;
    if name["version"] != version {
        bail!(
            "{label}: version {} differs from pyproject.toml {version}",
            &name["version"]
        );
    }
    let Some(target) = Target::of_wheel(&label) else {
        bail!(
            "{label}: platform {} is not one we build",
            &name["platform"]
        );
    };
    let info = format!("{PACKAGE}-{version}.dist-info");
    let program_name = format!("{PACKAGE}/_bin/{}", target.program());
    let wheel = Contents::read(path, &info, Some(&program_name))?;

    let mut sources = BTreeMap::new();
    for file in SHIM_FILES {
        sources.insert(format!("{PACKAGE}/{file}"), source.shim.join(file));
    }
    for file in strings(&data["license-files"]) {
        sources.insert(format!("{info}/licenses/{file}"), source.repo.join(file));
    }
    for sub in WEB_SUBDIRS {
        for (relative, path) in files_under(&source.repo.join("web").join(sub))? {
            sources.insert(format!("{PACKAGE}/web/{sub}/{relative}"), path);
        }
    }
    for (name, path) in &sources {
        if let Some(content) = wheel.data(name)
            && content != packed(path)?
        {
            bail!("{label}: {name} differs from the release source");
        }
    }
    let mut allowed: BTreeSet<String> = sources.into_keys().collect();
    allowed.extend([format!("{PACKAGE}/_version.py"), program_name.clone()]);
    allowed.extend(
        ["METADATA", "WHEEL", "entry_points.txt", "RECORD"].map(|file| format!("{info}/{file}")),
    );
    if let Some(name) = wheel.names.iter().find(|name| !allowed.contains(*name)) {
        bail!("{label}: unexpected file {name}");
    }
    allowed.insert(format!("{PACKAGE}/web/templates/index.html"));
    allowed.retain(|name| !wheel.files.contains_key(name));
    if !allowed.is_empty() {
        let missing: Vec<_> = allowed.into_iter().collect();
        bail!("{label}: missing {}", missing.join(", "));
    }

    if wheel.text(&format!("{PACKAGE}/_version.py"))? != version_module(&version) {
        bail!("{label}: _version.py does not say {version}");
    }
    let meta = wheel.text(&format!("{info}/METADATA"))?;
    let head = meta.split_once("\n\n").map_or(meta, |(head, _)| head);
    let has = |line: String| head.lines().any(|other| other == line);
    if !has(format!("Version: {version}")) || !has(format!("Name: {NAME}")) {
        bail!("{label}: METADATA name or version is wrong");
    }
    if head.lines().any(|line| line.starts_with("Requires-Dist:")) {
        bail!("{label}: the binary wheel must not depend on other packages");
    }
    if wheel.text(&format!("{info}/entry_points.txt"))? != ENTRY_POINTS {
        bail!("{label}: entry points must be exactly archive-tg and telegram-archive");
    }
    let tags = wheel.text(&format!("{info}/WHEEL"))?;
    let mut tags: Vec<_> = tags
        .lines()
        .filter_map(|l| l.strip_prefix("Tag: "))
        .collect();
    tags.sort_unstable();
    let mut expected: Vec<_> = target
        .platform
        .split('.')
        .map(|t| format!("py3-none-{t}"))
        .collect();
    expected.sort_unstable();
    if tags != expected {
        bail!("{label}: WHEEL tags do not match the file name");
    }
    let program = &wheel.files[&program_name];
    if !unchecked {
        check_binary(program, target)?;
    }
    if !contains(program, &version) {
        bail!("{label}: {program_name} does not contain version {version}");
    }
    Ok(target)
}

/// Check every wheel. A release needs one per target and the archive-tg wheel.
pub fn check_set(paths: &[PathBuf], source: &Source, unchecked: bool, all: bool) -> Result<()> {
    let mut seen = Vec::new();
    for path in paths {
        let name = file_name(path);
        if name.starts_with(&format!("{WRAPPER_PACKAGE}-")) {
            check_wrapper(path, source)?;
            seen.push(WRAPPER);
        } else {
            seen.push(check(path, source, unchecked)?.triple);
        }
        println!("{name}: ok ({})", seen[seen.len() - 1]);
    }
    seen.sort_unstable();
    let mut expected = seen.clone();
    expected.dedup();
    if all {
        expected = TARGETS.iter().map(|target| target.triple).collect();
        expected.push(WRAPPER);
        expected.sort_unstable();
    }
    if seen != expected {
        bail!(
            "expected one wheel for each of {}, got {}",
            py::list(&expected),
            py::list(&seen)
        );
    }
    Ok(())
}

// --- smoke ---------------------------------------------------------------

const API_CHECK: &str = r#"
import inspect, os, sys
import telegram_archive as ta
from telegram_archive import _binary
version = sys.argv[1]
assert ta.__version__ == version, (ta.__version__, version)
assert "site-packages" in ta.__file__, ta.__file__
assert inspect.iscoroutinefunction(ta.run_backup)
assert os.access(_binary.binary_path(), os.X_OK)
assert (_binary.web_dir() / "templates" / "index.html").is_file()
for statement in (
    "from telegram_archive import Config",
    "from telegram_archive import TelegramBackup",
    "import telegram_archive.config",
    "import telegram_archive.telegram_backup",
    "import telegram_archive.web.main",
):
    try:
        exec(statement)
    except ImportError as error:
        assert ta.UPGRADE_URL in str(error), (statement, error)
    else:
        sys.exit(f"{statement} must raise ImportError")
print("python api: ok")
"#;

/// A program inside a virtual environment.
pub fn venv_program(venv: &Path, name: &str) -> PathBuf {
    if cfg!(windows) {
        venv.join("Scripts").join(format!("{name}.exe"))
    } else {
        venv.join("bin").join(name)
    }
}

pub fn create_venv(venv: &Path) -> Result<()> {
    run(Command::new(python()?).args(["-m", "venv"]).arg(venv))?;
    Ok(())
}

/// Install the wheel in a new virtual environment without a network.
pub fn install(wheel: &Path, venv: &Path) -> Result<()> {
    create_venv(venv)?;
    let mut pip = Command::new(venv_program(venv, "python"));
    pip.args(["-m", "pip", "install", "--no-index", "--no-deps"]);
    pip.args(["--no-cache-dir", "--disable-pip-version-check", "--quiet"]);
    run(pip.arg(process::resolved(wheel)))?;
    Ok(())
}

/// The status and body of a page of the local viewer.
fn fetch(port: u16, path: &str) -> Result<(u16, String)> {
    let limit = Duration::from_secs(10);
    let mut stream = TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, port).into(), limit)?;
    stream.set_read_timeout(Some(limit))?;
    stream.set_write_timeout(Some(limit))?;
    // HTTP/1.0: the body ends with the connection, never in chunks.
    write!(
        stream,
        "GET {path} HTTP/1.0\r\nHost: 127.0.0.1:{port}\r\n\r\n"
    )?;
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer)?;
    let answer = String::from_utf8_lossy(&answer);
    let (head, body) = answer.split_once("\r\n\r\n").context("no HTTP answer")?;
    let status = head.split(' ').nth(1).and_then(|code| code.parse().ok());
    Ok((status.context("no HTTP status")?, body.to_owned()))
}

/// Wait for the viewer to name its address, then fetch the health check and the page.
fn probe(viewer: &mut ProcessTree, port: u16) -> Result<()> {
    let address = format!("Viewer listening on 127.0.0.1:{port}");
    let errors = viewer.process.stderr.take().context("no standard error")?;
    let (send, receive) = mpsc::channel();
    let printed = Arc::new(Mutex::new(String::new()));
    let lines = Arc::clone(&printed);
    // The thread reads to the end, so a full pipe cannot stop the viewer.
    thread::spawn(move || {
        let mut errors = BufReader::new(errors);
        let mut line = Vec::new();
        while errors
            .read_until(b'\n', &mut line)
            .is_ok_and(|size| size > 0)
        {
            let text = String::from_utf8_lossy(&line).into_owned();
            let found = text.contains(&address);
            lines.lock().expect("no panic here").push_str(&text);
            if found {
                let _ = send.send(());
            }
            line.clear();
        }
    });
    // The end of the output drops the sender: startup failed before binding.
    if receive.recv_timeout(Duration::from_secs(60)).is_err() {
        let printed = printed.lock().expect("no panic there");
        bail!("the viewer did not report its address:\n{printed}");
    }
    let (status, body) = fetch(port, "/api/health")?;
    let health: Value = serde_json::from_str(&body).unwrap_or_default();
    if status != 200 || health["status"] != "ok" {
        bail!("viewer /api/health is not ok");
    }
    let (status, body) = fetch(port, "/")?;
    if status != 200 || !body.to_lowercase().contains("<html") {
        bail!("viewer / did not serve the packaged page");
    }
    Ok(())
}

/// Start the installed viewer on a free port and fetch the page and the health check.
pub fn probe_viewer(program: &Path, cwd: &Path, env: &Env) -> Result<()> {
    let port = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?
        .local_addr()?
        .port();
    let mut env = env.clone();
    for (key, value) in [
        ("ALLOW_ANONYMOUS_VIEWER", "true"),
        ("VIEWER_HOST", "127.0.0.1"),
        ("VIEWER_PORT", &port.to_string()),
    ] {
        env.insert(key.into(), value.into());
    }
    let mut viewer = command(program, &["viewer"], cwd, &env);
    viewer.stdout(Stdio::null()).stderr(Stdio::piped());
    let mut viewer = ProcessTree::spawn(&mut viewer)?;
    let root = program.ancestors().nth(2).context("no program folder")?;
    let served = probe(&mut viewer, port);
    // These run when the probe failed too: a leftover viewer must fail the smoke, not the
    // cleanup, so the last failure is the one that is reported.
    let stopped = viewer.stop();
    let gone = assert_none_running(root, Duration::from_secs(10));
    viewer.close()?;
    gone.and(stopped).and(served)?;
    println!("viewer from packaged files: ok");
    Ok(())
}

/// Install the wheel in a fresh venv, offline, and use it from an empty directory.
pub fn smoke(wheel: &Path, repo: &Path, real: bool) -> Result<()> {
    process::clean_up_on_interrupt();
    let (_, version) = project(repo)?;
    let folder = tempfile::tempdir()?;
    let venv = folder.path().join("venv");
    install(wheel, &venv)?;
    let work = folder.path().join("work");
    fs::create_dir(&work)?;
    let env = clean_env(&[]);
    let program = |name: &str| venv_program(&venv, name);
    let output =
        |name: &str, args: &[&str], env: &Env| run(&mut command(&program(name), args, &work, env));

    let expected = format!("Archive-TG {version}");
    for (name, args) in [
        (COMMAND, &["--version"][..]),
        (PROGRAM, &["--version"]),
        ("python", &["-I", "-m", "telegram_archive", "--version"]),
    ] {
        let printed = output(name, args, &env)?;
        if printed.trim() != expected {
            bail!(
                "{} printed {}, expected {}",
                args.join(" "),
                py::string(printed.trim()),
                py::string(&expected)
            );
        }
    }
    println!("version {version}: ok");
    for name in [COMMAND, PROGRAM] {
        let help = output(name, &["--help"], &env)?;
        if !help.contains("Archive-TG") || !help.contains("usage: archive-tg ") {
            bail!("{name} --help did not identify Archive-TG");
        }
    }
    if !output(COMMAND, &["viewer", "--help"], &env)?.contains("archive-tg viewer") {
        bail!("archive-tg viewer --help did not print the viewer usage");
    }
    println!("command line: ok");
    output("python", &["-I", "-c", API_CHECK, &version], &env)?;
    println!("python api and retired names: ok");
    if real {
        let data = work.join("data/backups");
        fs::create_dir_all(&data)?;
        let mut archive = env;
        archive.insert("DB_TYPE".into(), "sqlite".into());
        archive.insert("BACKUP_PATH".into(), data.clone().into());
        output(COMMAND, &["migrate"], &archive)?;
        if !data.join("telegram_backup.db").is_file() {
            bail!("telegram-archive migrate did not create telegram_backup.db");
        }
        println!("migrate: ok");
        probe_viewer(&program(COMMAND), &work, &archive)?;
    }
    Ok(())
}

// --- command line --------------------------------------------------------

#[derive(Subcommand)]
pub enum Task {
    /// Write the telegram-archive wheel, which holds the program
    Build {
        #[arg(long)]
        binary: PathBuf,
        #[arg(long, value_parser = PossibleValuesParser::new(TARGETS.map(|t| t.triple)))]
        target: String,
        #[arg(long, default_value = "dist")]
        out: PathBuf,
        #[arg(long)]
        repo_root: Option<PathBuf>,
        // Tests only: lets a synthetic shell-script program stand in for the real one.
        #[arg(long, hide = true)]
        unchecked_binary: bool,
    },
    /// Write the archive-tg wheel, which only depends on telegram-archive
    Wrapper {
        #[arg(long, default_value = "dist")]
        out: PathBuf,
        #[arg(long)]
        repo_root: Option<PathBuf>,
    },
    /// Compare wheels with the release source
    Check {
        #[arg(required = true)]
        wheels: Vec<PathBuf>,
        /// Require every target and the archive-tg wheel
        #[arg(long)]
        all_targets: bool,
        #[arg(long)]
        repo_root: Option<PathBuf>,
        #[arg(long, hide = true)]
        unchecked_binary: bool,
    },
    /// Install a wheel in a clean virtual environment and use it
    Smoke {
        wheel: PathBuf,
        /// Also migrate a SQLite archive and start the viewer
        #[arg(long)]
        real: bool,
        #[arg(long)]
        repo_root: Option<PathBuf>,
    },
    /// Refuse a tag that is not the stable version in pyproject.toml
    Gate {
        #[arg(long)]
        tag: String,
        #[arg(long)]
        repo_root: Option<PathBuf>,
    },
}

pub fn main(task: Task) -> Result<()> {
    let root = |given: Option<PathBuf>| given.unwrap_or_else(repo_root);
    match task {
        Task::Build {
            binary,
            target,
            out,
            repo_root,
            unchecked_binary,
        } => {
            let source = Source::new(root(repo_root));
            let target = Target::find(&target)?;
            let wheel = native(&source, &binary, target, unchecked_binary)?;
            println!("{}", wheel.write(&out)?.display());
        }
        Task::Wrapper { out, repo_root } => {
            let wheel = wrapper(&Source::new(root(repo_root)))?;
            println!("{}", wheel.write(&out)?.display());
        }
        Task::Check {
            wheels,
            all_targets,
            repo_root,
            unchecked_binary,
        } => {
            let source = Source::new(root(repo_root));
            check_set(&wheels, &source, unchecked_binary, all_targets)?;
        }
        Task::Smoke {
            wheel,
            real,
            repo_root,
        } => smoke(&wheel, &root(repo_root), real)?,
        Task::Gate { tag, repo_root } => println!("{}", gate(&tag, &root(repo_root))?),
    }
    Ok(())
}

#[cfg(test)]
pub mod tests;
