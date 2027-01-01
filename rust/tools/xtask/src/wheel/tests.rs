// SPDX-License-Identifier: GPL-3.0-or-later
//! A shell script stands in for the native program, so no build of Archive-TG, network or
//! Telegram account is needed.

use std::collections::HashMap;

use tempfile::TempDir;

use super::*;

const VERSION: &str = "10.0.0";
const LINUX: &str = "x86_64-unknown-linux-musl";

fn write(path: &Path, text: impl AsRef<[u8]>) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn fake_repo(root: PathBuf, version: &str) -> PathBuf {
    let pyproject = format!(
        r#"[project]
name = "telegram-archive"
version = "{version}"
description = "Synthetic description."
readme = "README.md"
requires-python = ">=3.14"
license = "GPL-3.0-or-later"
license-files = ["LICENSE"]
authors = [{{name = "Example Author", email = "author@example.org"}}]
classifiers = ["Programming Language :: Python :: 3.14", "Topic :: System :: Archiving :: Backup"]
dependencies = ["telethon>=1.44.0"]

[project.urls]
Homepage = "https://example.org/telegram-archive"
"#
    );
    for (name, text) in [
        (
            "web/templates/index.html",
            "<html><body>viewer</body></html>\n",
        ),
        ("web/static/app.js", "console.log('synthetic');\n"),
        ("web/static/i18n/en.json", "{}\n"),
        ("web/static/.hidden", "skip me\n"),
        ("web/main.py", "# reference viewer, never shipped\n"),
        ("README.md", "# Synthetic\n\nA synthetic readme.\n"),
        ("LICENSE", "GNU GENERAL PUBLIC LICENSE (synthetic copy)\n"),
        ("pyproject.toml", &pyproject),
    ] {
        write(&root.join(name), text);
    }
    root
}

/// A POSIX shell script that answers like telegram-archive and records backup runs.
fn fake_program(path: PathBuf, version: &str) -> PathBuf {
    let script = r#"#!/bin/sh
case "$1" in
  --version) echo "Archive-TG @version@"; exit 0 ;;
  --help) echo "usage: archive-tg [COMMAND] - Archive-TG"; exit 0 ;;
  viewer) echo "Usage: archive-tg viewer [config <check|show|migrate|docs>]"; exit 0 ;;
esac
printf '%s\n' "$@" > "$TA_SYNTH_LOG"
printf 'web=%s\nmark=%s\n' "${VIEWER_WEB_DIR-}" "${SYNTH_MARK-}" >> "$TA_SYNTH_LOG"
exit "${TA_SYNTH_EXIT:-0}"
"#;
    write(&path, script.replace("@version@", version));
    path
}

/// A synthetic release source with its program.
pub struct Fixture {
    folder: TempDir,
    pub source: Source,
    pub program: PathBuf,
}

impl Fixture {
    pub fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let program = fake_program(folder.path().join("telegram-archive"), VERSION);
        let source = Source::new(fake_repo(folder.path().join("repo"), VERSION));
        Self {
            folder,
            source,
            program,
        }
    }

    pub fn path(&self, name: impl AsRef<Path>) -> PathBuf {
        self.folder.path().join(name)
    }

    fn native(&self, target: &str) -> Wheel {
        let target = Target::find(target).unwrap();
        native(&self.source, &self.program, target, true).unwrap()
    }

    pub fn build(&self, target: &str, out: &str) -> PathBuf {
        self.native(target).write(&self.path(out)).unwrap()
    }

    pub fn wrapper(&self, out: &str) -> PathBuf {
        wrapper(&self.source)
            .unwrap()
            .write(&self.path(out))
            .unwrap()
    }

    /// The five wheels with the program, in the order of [`TARGETS`], and archive-tg.
    pub fn release(&self) -> Vec<PathBuf> {
        let natives = TARGETS
            .iter()
            .map(|target| self.build(target.triple, "dist"));
        natives.chain([self.wrapper("dist")]).collect()
    }

    fn check(&self, wheel: &Path) -> Result<&'static Target> {
        check(wheel, &self.source, true)
    }

    fn refuses(&self, wheel: &Path, message: &str) {
        refused(self.check(wheel), message);
    }
}

pub fn refused<T>(result: Result<T>, message: &str) {
    let error = match result {
        Ok(_) => panic!("accepted, expected: {message}"),
        Err(error) => format!("{error:#}"),
    };
    assert!(
        error.contains(message),
        "{error:?} does not say {message:?}"
    );
}

/// Every file of a wheel in order, and the mode of its program.
fn entries(wheel: &Path) -> Vec<Entry> {
    let mut zip = ZipArchive::new(Cursor::new(fs::read(wheel).unwrap())).unwrap();
    (0..zip.len())
        .map(|index| {
            let mut file = zip.by_index(index).unwrap();
            let mut data = Vec::new();
            file.read_to_end(&mut data).unwrap();
            let name = file.name().unwrap().into_owned();
            match file.unix_mode() {
                Some(0o100_755) => Entry::program(name, data),
                mode => {
                    assert_eq!(mode, Some(0o100_644), "{name}");
                    Entry::file(name, data)
                }
            }
        })
        .collect()
}

fn texts(wheel: &Path) -> HashMap<String, String> {
    let entries = entries(wheel).into_iter();
    entries
        .map(|e| (e.name, String::from_utf8_lossy(&e.data).into_owned()))
        .collect()
}

mod version_and_gate {
    use super::*;

    #[test]
    fn gate_accepts_only_the_matching_stable_tag() {
        let fixture = Fixture::new();
        let repo = &fixture.source.repo;
        assert_eq!(gate("v10.0.0", repo).unwrap(), "10.0.0");
        for tag in [
            "10.0.0",
            "v10.0.1",
            "v10.0",
            "V10.0.0",
            "vv10.0.0",
            "v10.0.0\n",
            "",
        ] {
            refused(gate(tag, repo), "does not match pyproject.toml");
        }
    }

    #[test]
    fn gate_refuses_prereleases_and_9x() {
        let folder = tempfile::tempdir().unwrap();
        for (version, message) in [
            ("10.0.0rc1", "pre-release"),
            ("10.1.0.dev3", "pre-release"),
            ("9.15.0", "below 10.0.0"),
        ] {
            let repo = fake_repo(folder.path().join(version), version);
            refused(gate(&format!("v{version}"), &repo), message);
        }
        for version in ["10.0.0", "11.0.0", "100.2.3"] {
            let repo = fake_repo(folder.path().join(version), version);
            assert_eq!(gate(&format!("v{version}"), &repo).unwrap(), version);
        }
    }

    #[test]
    fn a_non_canonical_version_is_refused() {
        let folder = tempfile::tempdir().unwrap();
        let versions = [
            "10.0",
            "v10.0.0",
            "10.0.0-rc1",
            "010.0.0",
            "10.0.0+local",
            "",
        ];
        for (index, version) in versions.into_iter().enumerate() {
            let repo = fake_repo(folder.path().join(index.to_string()), version);
            refused(project(&repo), "is not a canonical");
        }
    }

    #[test]
    fn a_pyproject_without_this_project_is_refused() {
        let folder = tempfile::tempdir().unwrap();
        let repo = folder.path();
        refused(project(repo), "cannot read [project]");
        for (text, message) in [
            ("[project\n", "cannot read [project]"),
            ("[tool.x]\na = 1\n", "cannot read [project]"),
            ("[project]\nversion = \"10.0.0\"\n", "project.name is None"),
            (
                "[project]\nname = \"other\"\nversion = \"10.0.0\"\n",
                "project.name is 'other'",
            ),
        ] {
            write(&repo.join("pyproject.toml"), text);
            refused(project(repo), message);
        }
    }

    #[test]
    fn a_program_without_the_version_is_refused() {
        // ta-export/build.rs silently bundles 9.14.2 when pyproject.toml is absent.
        let fixture = Fixture::new();
        fake_program(fixture.program.clone(), "9.14.2");
        let target = Target::find(LINUX).unwrap();
        let wheel = native(&fixture.source, &fixture.program, target, true);
        refused(wheel, "does not contain version 10.0.0");
    }
}

mod binary_format {
    use super::*;

    /// A minimal 64-bit little-endian ELF header with one program header.
    fn elf(machine: u16, interpreter: bool) -> Vec<u8> {
        let mut data = vec![0; 64 + 56];
        data[..6].copy_from_slice(b"\x7fELF\x02\x01");
        data[18..20].copy_from_slice(&machine.to_le_bytes());
        data[32..40].copy_from_slice(&64_u64.to_le_bytes()); // e_phoff
        data[54..56].copy_from_slice(&56_u16.to_le_bytes()); // e_phentsize
        data[56..58].copy_from_slice(&1_u16.to_le_bytes()); // e_phnum
        data[64] = if interpreter { 3 } else { 1 }; // PT_INTERP or PT_LOAD
        data
    }

    /// A thin 64-bit Mach-O header with one LC_BUILD_VERSION command.
    fn macho(cpu: u32, major: u32, minor: u32) -> Vec<u8> {
        let header = [0xFEED_FACF, cpu, 0, 2, 1, 24, 0, 0];
        let command = [0x32, 24, 1, (major << 16) | (minor << 8), 0, 0];
        header
            .iter()
            .chain(&command)
            .flat_map(|word: &u32| word.to_le_bytes())
            .collect()
    }

    fn pe(machine: u16) -> Vec<u8> {
        let mut data = vec![0; 0x80];
        data[..2].copy_from_slice(b"MZ");
        data[0x3C] = 0x40;
        data[0x40..0x44].copy_from_slice(b"PE\0\0");
        data[0x44..0x46].copy_from_slice(&machine.to_le_bytes());
        data
    }

    const ARM: u32 = 0x0100_000C;
    const INTEL: u32 = 0x0100_0007;

    #[test]
    fn accepts_matching_formats() {
        for (data, target) in [
            (elf(62, false), LINUX),
            (elf(183, false), "aarch64-unknown-linux-musl"),
            (macho(ARM, 11, 0), "aarch64-apple-darwin"),
            (macho(INTEL, 10, 12), "x86_64-apple-darwin"),
            (pe(0x8664), "x86_64-pc-windows-msvc"),
        ] {
            check_binary(&data, Target::find(target).unwrap()).unwrap();
        }
    }

    #[test]
    fn refuses_wrong_or_dynamic_programs() {
        for (data, target, message) in [
            (elf(62, true), LINUX, "dynamically linked"),
            (elf(183, false), LINUX, "ELF machine"),
            (macho(INTEL, 11, 0), "aarch64-apple-darwin", "CPU type"),
            (
                macho(ARM, 14, 0),
                "aarch64-apple-darwin",
                "MACOSX_DEPLOYMENT_TARGET",
            ),
            (
                macho(INTEL, 11, 0),
                "x86_64-apple-darwin",
                "MACOSX_DEPLOYMENT_TARGET",
            ),
            (pe(0xAA64), "x86_64-pc-windows-msvc", "PE machine"),
            (b"#!/bin/sh\n".into(), LINUX, "ELF"),
            (b"#!/bin/sh\n".into(), "aarch64-apple-darwin", "Mach-O"),
            (b"#!/bin/sh\n".into(), "x86_64-pc-windows-msvc", "PE"),
            (b"\x7fELF\x02\x01".into(), LINUX, "truncated"),
        ] {
            refused(check_binary(&data, Target::find(target).unwrap()), message);
        }
    }

    #[test]
    fn build_checks_the_format_unless_told_not_to() {
        let fixture = Fixture::new();
        let target = Target::find(LINUX).unwrap();
        refused(
            native(&fixture.source, &fixture.program, target, false),
            "ELF",
        );
    }

    #[test]
    fn check_reads_the_format_of_the_program_in_the_wheel() {
        let fixture = Fixture::new();
        let wheel = fixture.build(LINUX, "dist");
        refused(check(&wheel, &fixture.source, false), "ELF");
    }
}

mod build_and_check {
    use super::*;

    fn info() -> String {
        format!("telegram_archive-{VERSION}.dist-info")
    }

    /// Write the files of a wheel again, each changed or left out, RECORD as it was.
    fn rewrite(
        fixture: &Fixture,
        wheel: &Path,
        change: impl Fn(&str, Vec<u8>) -> Option<Vec<u8>>,
    ) -> PathBuf {
        let mut files = entries(wheel);
        files.retain_mut(|entry| match change(&entry.name, entry.data.clone()) {
            Some(data) => {
                entry.data = data;
                true
            }
            None => false,
        });
        let out = fixture.path("changed");
        fs::create_dir_all(&out).unwrap();
        let out = out.join(wheel.file_name().unwrap());
        write_zip(&out, &files).unwrap();
        out
    }

    fn rewrite_record(fixture: &Fixture, wheel: &Path, old: &str, new: &str) -> PathBuf {
        rewrite(fixture, wheel, |name, data| {
            if name != format!("{}/RECORD", info()) {
                return Some(data);
            }
            let text = String::from_utf8(data).unwrap();
            let changed = text.replace(old, new);
            assert_ne!(changed, text);
            Some(changed.into_bytes())
        })
    }

    fn bytes(path: &Path) -> Vec<u8> {
        fs::read(path).unwrap()
    }

    #[test]
    fn two_builds_are_byte_identical() {
        let fixture = Fixture::new();
        let first = fixture.build(LINUX, "a");
        // File times must not leak in.
        let readme = File::options()
            .write(true)
            .open(fixture.source.repo.join("README.md"));
        let old = std::time::SystemTime::UNIX_EPOCH + Duration::from_secs(1);
        readme.unwrap().set_modified(old).unwrap();
        let second = fixture.build(LINUX, "b");
        assert_eq!(first.file_name(), second.file_name());
        assert_eq!(bytes(&first), bytes(&second));
    }

    #[test]
    fn every_target_gets_its_tag_and_passes_check() {
        let fixture = Fixture::new();
        for target in &TARGETS {
            let wheel = fixture.build(target.triple, target.triple);
            let name = format!(
                "telegram_archive-{VERSION}-py3-none-{}.whl",
                target.platform
            );
            assert_eq!(wheel.file_name().unwrap(), &*name);
            assert_eq!(fixture.check(&wheel).unwrap().triple, target.triple);
            let windows = target.triple.contains("windows");
            let program = if windows {
                "telegram-archive.exe"
            } else {
                "telegram-archive"
            };
            assert!(texts(&wheel).contains_key(&format!("telegram_archive/_bin/{program}")));
        }
    }

    #[test]
    fn assets_must_match_the_release_source() {
        let fixture = Fixture::new();
        let wheel = fixture.build(LINUX, "dist");
        write(&fixture.source.repo.join("web/static/app.js"), "different");
        fixture.refuses(&wheel, "differs from the release source");
    }

    #[test]
    fn a_crlf_checkout_builds_and_checks_the_same_wheels() {
        let mut fixture = Fixture::new();
        let shim = fixture.path("shim");
        for name in SHIM_FILES {
            write(&shim.join(name), bytes(&fixture.source.shim.join(name)));
        }
        fixture.source.shim = shim;
        let (wheel, wrapper) = (fixture.build(LINUX, "dist"), fixture.wrapper("dist"));
        for root in [&fixture.source.repo, &fixture.source.shim] {
            for path in walk(root).unwrap() {
                let path = root.join(path);
                if path.is_file() {
                    let text = files::read_text(&path).unwrap();
                    write(&path, text.replace('\n', "\r\n"));
                }
            }
        }
        assert!(bytes(&fixture.source.repo.join("LICENSE")).ends_with(b"\r\n"));
        assert_eq!(bytes(&fixture.build(LINUX, "crlf")), bytes(&wheel));
        assert_eq!(bytes(&fixture.wrapper("crlf")), bytes(&wrapper));
        fixture.check(&wheel).unwrap();
        check_wrapper(&wrapper, &fixture.source).unwrap();
    }

    #[test]
    fn binary_assets_keep_their_bytes() {
        let fixture = Fixture::new();
        let assets = [
            ("icon.png", &b"\x89PNG\r\n\x1a\n"[..]),
            ("zero.bin", b"a\r\n\0"),
        ];
        for (name, data) in assets {
            write(&fixture.source.repo.join("web/static").join(name), data);
        }
        let wheel = fixture.build(LINUX, "dist");
        fixture.check(&wheel).unwrap();
        let entries = entries(&wheel);
        for (name, data) in assets {
            let name = format!("telegram_archive/web/static/{name}");
            let entry = entries.iter().find(|entry| entry.name == name).unwrap();
            assert_eq!(entry.data, data);
        }
    }

    #[test]
    fn check_rejects_a_record_self_entry_with_hash_or_size() {
        let fixture = Fixture::new();
        let wheel = fixture.build(LINUX, "dist");
        let entry = format!("{}/RECORD,", info());
        let changed = rewrite_record(
            &fixture,
            &wheel,
            &format!("{entry},"),
            &format!("{entry}bad,5"),
        );
        fixture.refuses(&changed, "RECORD must have an empty hash and size");
    }

    #[test]
    fn check_rejects_malformed_record_rows() {
        let fixture = Fixture::new();
        let wheel = fixture.build(LINUX, "dist");
        let entry = format!("{}/RECORD", info());
        for (new, message) in [
            (
                format!("{entry},,\n\n"),
                "RECORD row must have 3 fields, got 0",
            ),
            (
                format!("{entry},\n"),
                "RECORD row must have 3 fields, got 2",
            ),
            (
                format!("{entry},,,extra\n"),
                "RECORD row must have 3 fields, got 4",
            ),
            (format!("\"{entry},,\n"), "RECORD is not valid CSV"),
            (
                format!("{entry},,\n{entry},,\n"),
                "exactly the files in the wheel",
            ),
            (
                format!("{entry},,\nother.py,,\n"),
                "exactly the files in the wheel",
            ),
        ] {
            let changed = rewrite_record(&fixture, &wheel, &format!("{entry},,\n"), &new);
            fixture.refuses(&changed, message);
        }
    }

    #[test]
    fn a_name_with_a_comma_or_a_quote_survives_the_record() {
        let fixture = Fixture::new();
        // No Windows file name can hold a quote.
        let name = if cfg!(windows) {
            "a,b.js"
        } else {
            "a,\"b\".js"
        };
        write(&fixture.source.repo.join("web/static").join(name), "x\n");
        fixture.check(&fixture.build(LINUX, "dist")).unwrap();
        for field in ["plain", "a,b", "a\"b\"", "two\nlines"] {
            let row = format!("{},,\n", csv_field(field));
            assert_eq!(csv_rows(&row).unwrap(), [[field, "", ""]]);
        }
    }

    #[test]
    fn a_wheel_with_crlf_text_is_refused() {
        let fixture = Fixture::new();
        for name in [
            "telegram_archive/web/templates/index.html",
            "telegram_archive/_binary.py",
            &format!("{}/licenses/LICENSE", info()),
        ] {
            let mut wheel = fixture.native(LINUX);
            let entry = wheel
                .entries
                .iter_mut()
                .find(|entry| entry.name == name)
                .unwrap();
            let text = std::str::from_utf8(&entry.data)
                .unwrap()
                .replace('\n', "\r\n");
            entry.data = text.into_bytes();
            // RECORD is right, so only the comparison with the source can refuse it.
            let wheel = wheel.write(&fixture.path("crlf")).unwrap();
            fixture.refuses(&wheel, &format!("{name} differs from the release source"));
        }
    }

    #[test]
    fn the_wrapper_holds_only_metadata_and_one_exact_dependency() {
        let fixture = Fixture::new();
        let wheel = fixture.wrapper("dist");
        let name = format!("archive_tg-{VERSION}-py3-none-any.whl");
        assert_eq!(wheel.file_name().unwrap(), &*name);
        check_wrapper(&wheel, &fixture.source).unwrap();
        let info = format!("archive_tg-{VERSION}.dist-info");
        let files = texts(&wheel);
        let mut names: Vec<_> = files.keys().cloned().collect();
        names.sort();
        let expected = ["METADATA", "RECORD", "WHEEL", "licenses/LICENSE"];
        assert_eq!(names, expected.map(|name| format!("{info}/{name}")));
        let meta = &files[&format!("{info}/METADATA")];
        assert!(meta.contains("Name: archive-tg\n"));
        let requires = meta
            .lines()
            .filter(|line| line.starts_with("Requires-Dist: "));
        let expected = format!("Requires-Dist: telegram-archive=={VERSION}");
        assert!(requires.eq([expected]));
        let tags = &files[&format!("{info}/WHEEL")];
        assert!(tags.contains("Root-Is-Purelib: true\nTag: py3-none-any\n"));
    }

    #[test]
    fn check_refuses_a_wrapper_with_files_or_another_dependency() {
        let fixture = Fixture::new();
        let commands = format!("archive_tg-{VERSION}.dist-info/entry_points.txt");
        for extra in [Some("telegram_archive/__init__.py"), Some(&*commands), None] {
            let mut wheel = wrapper(&fixture.source).unwrap();
            if let Some(name) = extra {
                wheel.entries.push(Entry::file(name, ""));
            } else {
                let named = |entry: &&mut Entry| entry.name.ends_with("/METADATA");
                let entry = wheel.entries.iter_mut().find(named).unwrap();
                let text = std::str::from_utf8(&entry.data).unwrap();
                let loose = text.replace("telegram-archive==", "telegram-archive>=");
                assert_ne!(loose, text);
                entry.data = loose.into_bytes();
            }
            // RECORD is right, so only the contents rule can refuse it.
            let wheel = wheel.write(&fixture.path("loose")).unwrap();
            refused(
                check_wrapper(&wheel, &fixture.source),
                "must hold only its metadata",
            );
        }
    }

    #[test]
    fn contents() {
        let fixture = Fixture::new();
        let wheel = fixture.build(LINUX, "dist");
        let info = info();
        let entries = entries(&wheel);
        assert_eq!(entries.last().unwrap().name, format!("{info}/RECORD"));
        let files = texts(&wheel);
        let has = |name: &str| files.contains_key(name);
        assert!(has("telegram_archive/web/templates/index.html"));
        assert!(has("telegram_archive/web/static/i18n/en.json"));
        assert!(!has("telegram_archive/web/static/.hidden"));
        assert!(has(&format!("{info}/licenses/LICENSE")));
        let version = &files["telegram_archive/_version.py"];
        assert_eq!(version, &format!("__version__ = \"{VERSION}\"\n"));
        // The reference viewer module never ships; the shim's retired stub does.
        assert!(files["telegram_archive/web/main.py"].contains("retired"));
        let meta = &files[&format!("{info}/METADATA")];
        for line in [
            "Name: telegram-archive\n",
            "Version: 10.0.0\n",
            "Requires-Python: >=3.10\n",
            "License-Expression: GPL-3.0-or-later\n",
        ] {
            assert!(meta.contains(line), "{line}");
        }
        assert!(!meta.contains("Requires-Dist"));
        assert!(!meta.contains("Python :: 3.14"));
        assert_eq!(
            files[&format!("{info}/entry_points.txt")],
            "[console_scripts]\n\
             archive-tg = telegram_archive._binary:main\n\
             telegram-archive = telegram_archive._binary:main\n"
        );
        assert!(files[&format!("{info}/WHEEL")].contains("Root-Is-Purelib: false"));
        let programs = entries.iter().filter(|entry| entry.executable);
        assert!(
            programs
                .map(|e| &e.name)
                .eq(["telegram_archive/_bin/telegram-archive"])
        );
    }

    #[test]
    fn check_fails_on_tampering() {
        // Positive controls: each change must turn the check red.
        let fixture = Fixture::new();
        let wheel = fixture.build(LINUX, "dist");
        fixture
            .check(&rewrite(&fixture, &wheel, |_, data| Some(data)))
            .unwrap();

        let changed = rewrite(&fixture, &wheel, |name, mut data| {
            if name.ends_with("__init__.py") {
                data.push(b'#');
            }
            Some(data)
        });
        fixture.refuses(&changed, "does not match its RECORD hash or size");

        let missing = rewrite(&fixture, &wheel, |name, data| {
            (!name.ends_with("templates/index.html")).then_some(data)
        });
        fixture.refuses(&missing, "exactly the files in the wheel");

        let other = b"__version__ = \"9.14.2\"\n";
        let older = rewrite(&fixture, &wheel, |name, data| {
            Some(if name.ends_with("_version.py") {
                other.into()
            } else {
                data
            })
        });
        fixture.refuses(&older, "does not match its RECORD hash or size");

        let mut files = entries(&wheel);
        files.push(Entry::file("telegram_archive/scheduler.py", ""));
        write_zip(&older, &files).unwrap();
        fixture.refuses(&older, "RECORD must be the last entry");
    }

    /// Each rule after RECORD needs a wheel whose RECORD is right.
    #[test]
    fn check_reads_more_than_the_record() {
        let info = info();
        let (meta, tags) = (format!("{info}/METADATA"), format!("{info}/WHEEL"));
        let commands = format!("{info}/entry_points.txt");
        let replaced = |name: &str, old: &str, new: &str, message: &str| {
            let fixture = Fixture::new();
            let mut wheel = fixture.native(LINUX);
            let entry = wheel
                .entries
                .iter_mut()
                .find(|entry| entry.name == name)
                .unwrap();
            let text = std::str::from_utf8(&entry.data).unwrap();
            let changed = text.replace(old, new);
            assert_ne!(changed, text);
            entry.data = changed.into_bytes();
            fixture.refuses(&wheel.write(&fixture.path("dist")).unwrap(), message);
        };
        let version = "telegram_archive/_version.py";
        replaced(
            version,
            VERSION,
            "9.14.2",
            "_version.py does not say 10.0.0",
        );
        replaced(
            &meta,
            "Version: 10.0.0",
            "Version: 10.0.1",
            "METADATA name or version",
        );
        replaced(
            &meta,
            "Name: telegram-archive",
            "Name: other",
            "METADATA name or version",
        );
        let needs = "Version: 10.0.0\nRequires-Dist: telethon";
        replaced(
            &meta,
            "Version: 10.0.0",
            needs,
            "must not depend on other packages",
        );
        replaced(
            &commands,
            "archive-tg =",
            "other =",
            "entry points must be exactly",
        );
        replaced(&tags, "Tag: py3", "Tag: py2", "WHEEL tags do not match");
        let program = "telegram_archive/_bin/telegram-archive";
        replaced(
            program,
            VERSION,
            "9.14.2",
            "does not contain version 10.0.0",
        );

        let fixture = Fixture::new();
        let mut wheel = fixture.native(LINUX);
        for entry in &mut wheel.entries {
            entry.executable = false;
        }
        fixture.refuses(
            &wheel.write(&fixture.path("a")).unwrap(),
            "_bin/telegram-archive has permissions 0644, expected 0755",
        );
        let mut wheel = fixture.native(LINUX);
        wheel
            .entries
            .push(Entry::file("telegram_archive/scheduler.py", ""));
        fixture.refuses(&wheel.write(&fixture.path("b")).unwrap(), "unexpected file");
        let mut wheel = fixture.native(LINUX);
        wheel
            .entries
            .retain(|entry| !entry.name.ends_with("templates/index.html"));
        let missing = "missing telegram_archive/web/templates/index.html";
        fixture.refuses(&wheel.write(&fixture.path("c")).unwrap(), missing);
    }

    /// Give one entry of a wheel another mode: the upper half of its external attributes in
    /// the directory of the ZIP file. RECORD holds no modes, so it stays right.
    fn set_mode(wheel: &Path, name: &str, mode: u32) {
        let mut data = bytes(wheel);
        let at = (0..data.len() - 46)
            .filter(|at| data[*at..].starts_with(b"PK\x01\x02"))
            .find(|at| {
                let size = usize::from(u16::from_le_bytes([data[at + 28], data[at + 29]]));
                data.get(at + 46..at + 46 + size) == Some(name.as_bytes())
            })
            .unwrap();
        data[at + 38..at + 42].copy_from_slice(&(mode << 16).to_le_bytes());
        fs::write(wheel, data).unwrap();
    }

    #[test]
    fn check_reads_the_type_and_permissions_of_every_entry() {
        let fixture = Fixture::new();
        let (page, record) = (
            "telegram_archive/web/templates/index.html",
            format!("{}/RECORD", info()),
        );
        let commands = format!("{}/entry_points.txt", info());
        for (triple, program) in [
            (LINUX, "telegram_archive/_bin/telegram-archive"),
            (
                "x86_64-pc-windows-msvc",
                "telegram_archive/_bin/telegram-archive.exe",
            ),
        ] {
            let wheel = fixture.build(triple, triple);
            let original = bytes(&wheel);
            let refuses = |name: &str, mode: u32, message: &str| {
                fs::write(&wheel, &original).unwrap();
                set_mode(&wheel, name, mode);
                fixture.refuses(&wheel, &format!("{name} {message}"));
            };
            for name in [program, page, &commands, &record] {
                // A link, a folder, a pipe, a device, no file type, and no mode at all.
                for mode in [0o120_777, 0o040_755, 0o010_644, 0o020_644, 0o755, 0o644, 0] {
                    let message = format!("is not a regular file (mode {mode:06o})");
                    refuses(name, mode, &message);
                }
            }
            for mode in [0o644, 0o744, 0o777, 0o4755] {
                let message = format!("has permissions {mode:04o}, expected 0755");
                refuses(program, 0o100_000 | mode, &message);
            }
            for name in [page, &commands, &record] {
                for mode in [0o755, 0o600, 0o666, 0o2644] {
                    let message = format!("has permissions {mode:04o}, expected 0644");
                    refuses(name, 0o100_000 | mode, &message);
                }
            }
            // Positive control: the modes that the writer sets, set again by this test.
            fs::write(&wheel, &original).unwrap();
            set_mode(&wheel, program, 0o100_755);
            set_mode(&wheel, page, 0o100_644);
            assert_eq!(bytes(&wheel), original);
            fixture.check(&wheel).unwrap();
        }
    }

    #[test]
    fn check_reads_the_modes_of_the_wrapper() {
        let fixture = Fixture::new();
        let name = format!("archive_tg-{VERSION}.dist-info/METADATA");
        for (mode, message) in [
            (0o120_777, "is not a regular file"),
            (0o100_755, "has permissions 0755, expected 0644"),
        ] {
            let wheel = fixture.wrapper("dist");
            set_mode(&wheel, &name, mode);
            let message = format!("{name} {message}");
            refused(check_wrapper(&wheel, &fixture.source), &message);
        }
    }

    #[test]
    fn two_entries_of_one_name_are_refused() {
        let fixture = Fixture::new();
        let mut wheel = fixture.native(LINUX);
        // A ZIP writer refuses this, so give one entry the name of another afterwards.
        wheel
            .entries
            .push(Entry::file("telegram_archive/_version.pq", "other"));
        let path = wheel.write(&fixture.path("dist")).unwrap();
        let mut data = bytes(&path);
        let (old, new) = (b"_version.pq", b"_version.py");
        let places: Vec<_> = (0..data.len() - old.len())
            .filter(|at| data[*at..].starts_with(old) && data[at - 17..*at].ends_with(b"archive/"))
            .collect();
        assert_eq!(places.len(), 2, "the local header and the directory");
        for at in places {
            data[at..at + new.len()].copy_from_slice(new);
        }
        fs::write(&path, data).unwrap();
        fixture.refuses(&path, "duplicate entries");
    }

    #[test]
    fn a_file_that_is_no_wheel_of_ours_is_refused() {
        let fixture = Fixture::new();
        let wheel = fixture.build(LINUX, "dist");
        let platform = wheel.file_name().unwrap().to_str().unwrap();
        let (name, _) = platform.split_once("py3").unwrap();
        for (name, message) in [
            ("other-10.0.0-py3-none-any.whl".into(), "not a supported"),
            (
                format!("{name}cp314-cp314-win_amd64.whl"),
                "not a supported",
            ),
            (format!("{name}py3-none-any.whl"), "is not one we build"),
            (format!("{name}py3-none-win32.whl"), "is not one we build"),
        ] {
            let path = fixture.path(name);
            fs::copy(&wheel, &path).unwrap();
            fixture.refuses(&path, message);
        }
        fs::write(&wheel, "no zip").unwrap();
        assert!(fixture.check(&wheel).is_err());
    }

    #[test]
    fn check_refuses_another_version() {
        let mut fixture = Fixture::new();
        let wheel = fixture.build(LINUX, "dist");
        let wrapper = fixture.wrapper("dist");
        fixture.source.repo = fake_repo(fixture.path("other"), "10.0.1");
        fixture.refuses(&wheel, "differs from pyproject");
        let message = "not the archive-tg wheel of 10.0.1";
        refused(check_wrapper(&wrapper, &fixture.source), message);
    }

    #[test]
    fn a_release_needs_one_wheel_for_each_target_and_the_wrapper() {
        let fixture = Fixture::new();
        let wheels = fixture.release();
        let set = |wheels: &[PathBuf], all| check_set(wheels, &fixture.source, true, all);
        let one = [wheels[0].clone()];
        set(&one, false).unwrap();
        refused(set(&one, true), "expected one wheel for each of");
        refused(
            set(&[one[0].clone(), one[0].clone()], false),
            "expected one wheel",
        );
        set(&wheels, true).unwrap();
        refused(set(&wheels[..5], true), "expected one wheel");
        refused(set(&wheels[1..], true), "expected one wheel");
    }
}

/// Install the wheel offline into a fresh virtual environment and use it like a pip user.
/// The synthetic program is a POSIX shell script.
#[cfg(unix)]
mod installed {
    use super::*;
    use crate::process::{Output, capture};

    fn host() -> String {
        let system = if cfg!(target_os = "macos") {
            "apple-darwin"
        } else {
            "unknown-linux-musl"
        };
        format!("{}-{system}", std::env::consts::ARCH)
    }

    struct Installed {
        fixture: Fixture,
        wheel: PathBuf,
        venv: PathBuf,
        work: PathBuf,
        log: PathBuf,
    }

    impl Installed {
        fn new() -> Self {
            let fixture = Fixture::new();
            let wheel = fixture.build(&host(), "dist");
            let (venv, work) = (fixture.path("venv"), fixture.path("work"));
            install(&wheel, &venv).unwrap();
            fs::create_dir(&work).unwrap();
            let log = fixture.path("run.log");
            Self {
                fixture,
                wheel,
                venv,
                work,
                log,
            }
        }

        fn run(&self, program: &str, args: &[&str], extra: &[(&str, &str)]) -> Output {
            let mut env = clean_env(&[("TA_SYNTH_LOG", self.log.as_os_str())]);
            env.extend(extra.iter().map(|(key, value)| (key.into(), value.into())));
            let program = venv_program(&self.venv, program);
            let mut command = command(&program, args, &self.work, &env);
            capture(&mut command, Duration::from_secs(60)).unwrap()
        }

        /// What the program recorded while the Python code ran to its end, if it started.
        fn run_backup(&self, body: &str, extra: &[(&str, &str)]) -> Option<Vec<String>> {
            let script = format!("import asyncio, telegram_archive as ta\n{body}");
            let output = self.run("python", &["-I", "-c", &script], extra);
            assert_eq!(output.code, 0, "{}", output.stderr);
            let log = fs::read_to_string(&self.log).ok()?;
            Some(log.lines().map(str::to_owned).collect())
        }
    }

    #[test]
    fn smoke_passes_and_fails_on_a_wrong_version() {
        let fixture = Fixture::new();
        let wheel = fixture.build(&host(), "dist");
        smoke(&wheel, &fixture.source.repo, false).unwrap();
        let newer = fake_repo(fixture.path("newer"), "10.0.1");
        refused(smoke(&wheel, &newer, false), "expected 'Archive-TG 10.0.1'");
    }

    #[test]
    fn installing_the_wrapper_gives_both_working_commands() {
        let fixture = Fixture::new();
        fixture.build(&host(), "dist");
        fixture.wrapper("dist");
        let venv = fixture.path("venv");
        create_venv(&venv).unwrap();
        let env = clean_env(&[]);
        let here = fixture.path("");
        let run = |name: &str, args: &[&str]| {
            run(&mut command(&venv_program(&venv, name), args, &here, &env)).unwrap()
        };
        let pip = ["-m", "pip", "--disable-pip-version-check"];
        let wheels = [
            "install",
            "-q",
            "--no-index",
            "--find-links",
            "dist",
            "archive-tg",
        ];
        run("python", &[&pip[..], &wheels].concat());
        run("python", &[&pip[..], &["check"]].concat());
        for name in [COMMAND, PROGRAM] {
            assert_eq!(run(name, &["--version"]), format!("Archive-TG {VERSION}\n"));
        }
    }

    #[test]
    fn run_backup_runs_the_program_once() {
        let log = Installed::new().run_backup(
            "asyncio.run(ta.run_backup({'SYNTH_MARK': 'from-mapping'}, env_file='custom.env'))",
            &[],
        );
        // An empty "web" does not override a path from --env-file.
        let expected = [
            "--env-file",
            "custom.env",
            "backup",
            "web=",
            "mark=from-mapping",
        ];
        assert_eq!(log.unwrap(), expected);
    }

    #[test]
    fn a_failed_run_backup_raises() {
        let body = r#"
try:
    asyncio.run(ta.run_backup())
except RuntimeError as e:
    assert "status 3" in str(e), e
else:
    raise SystemExit("no error")
"#;
        assert!(
            Installed::new()
                .run_backup(body, &[("TA_SYNTH_EXIT", "3")])
                .is_some()
        );
    }

    #[test]
    fn run_backup_refuses_a_client_or_config_object() {
        let body = r#"
for call in (lambda: ta.run_backup(None, object()), lambda: ta.run_backup(account_id=1),
             lambda: ta.run_backup(object())):
    try:
        asyncio.run(call())
    except TypeError as e:
        assert ta.UPGRADE_URL in str(e), e
    else:
        raise SystemExit("accepted")
"#;
        assert_eq!(Installed::new().run_backup(body, &[]), None);
    }

    #[test]
    fn an_explicit_viewer_web_dir_wins() {
        let extra = [("VIEWER_WEB_DIR", "/srv/custom-web")];
        let log = Installed::new().run_backup("asyncio.run(ta.run_backup())", &extra);
        assert_eq!(log.unwrap()[1], "web=/srv/custom-web");
    }

    #[test]
    fn the_console_script_passes_arguments_and_the_exit_code() {
        let installed = Installed::new();
        assert!(installed.wheel.is_file() && installed.fixture.program.is_file());
        for name in [COMMAND, PROGRAM] {
            let args = ["export", "--chat", "a b"];
            assert_eq!(
                installed.run(name, &args, &[("TA_SYNTH_EXIT", "5")]).code,
                5
            );
            let log = fs::read_to_string(&installed.log).unwrap();
            assert!(log.starts_with("export\n--chat\na b\n"), "{log}");
        }
    }
}
