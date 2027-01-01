// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeMap;

use super::*;
use crate::wheel::tests::{Fixture, refused};

const NAMES: [&str; 5] = [
    "linux-amd64.tar.gz",
    "linux-arm64.tar.gz",
    "macos-amd64.tar.gz",
    "macos-arm64.tar.gz",
    "windows-amd64.zip",
];

fn pack(fixture: &Fixture, tag: &str, out: &str) -> Result<PathBuf> {
    let out = fixture.path(out);
    build(tag, &fixture.release(), &fixture.source, &out, true)?;
    Ok(out)
}

/// The mode and the data of every file in an archive.
fn read(path: &Path) -> BTreeMap<String, (u32, Vec<u8>)> {
    let data = fs::read(path).unwrap();
    let mut files = BTreeMap::new();
    if path.extension().unwrap() == "zip" {
        let mut zip = ZipArchive::new(std::io::Cursor::new(data)).unwrap();
        for index in 0..zip.len() {
            let mut file = zip.by_index(index).unwrap();
            let mut data = Vec::new();
            file.read_to_end(&mut data).unwrap();
            let name = file.name().unwrap().into_owned();
            files.insert(name, (file.unix_mode().unwrap(), data));
        }
    } else {
        let mut tar = tar::Archive::new(GzDecoder::new(data.as_slice()));
        for file in tar.entries().unwrap() {
            let mut file = file.unwrap();
            assert_eq!(file.header().entry_type(), EntryType::Regular);
            assert_eq!(file.header().mtime().unwrap(), 0);
            let mut data = Vec::new();
            file.read_to_end(&mut data).unwrap();
            let name = file.path().unwrap().to_str().unwrap().to_owned();
            files.insert(name, (0o100_000 | file.header().mode().unwrap(), data));
        }
    }
    files
}

#[test]
fn one_archive_for_each_platform_and_matching_checksums() {
    let fixture = Fixture::new();
    let out = pack(&fixture, "v10.0.0", "out").unwrap();
    let archives = NAMES.map(|name| format!("archive-tg-10.0.0-{name}"));
    let found = files::walk(&out).unwrap();
    let mut expected = archives.to_vec();
    expected.push("checksums.txt".into());
    assert_eq!(
        found.iter().map(|p| files::slashed(p)).collect::<Vec<_>>(),
        expected
    );
    let sums = archives.map(|name| {
        let sum = files::sha256(&fs::read(out.join(&name)).unwrap());
        format!("{sum}  {name}\n")
    });
    assert_eq!(
        fs::read_to_string(out.join("checksums.txt")).unwrap(),
        sums.concat()
    );
}

#[test]
fn the_archives_hold_the_program_beside_its_web_files() {
    let fixture = Fixture::new();
    let out = pack(&fixture, "v10.0.0", "out").unwrap();
    for name in NAMES {
        let windows = name.ends_with(".zip");
        let root = format!("archive-tg-10.0.0-{}/", name.split('.').next().unwrap());
        let program = format!("{root}_bin/archive-tg{}", if windows { ".exe" } else { "" });
        let found = read(&out.join(format!("archive-tg-10.0.0-{name}")));
        let mut expected: Vec<_> = [
            "LICENSE",
            "README.txt",
            "web/static/app.js",
            "web/static/i18n/en.json",
            "web/templates/index.html",
        ]
        .map(|file| format!("{root}{file}"))
        .into();
        expected.push(program.clone());
        expected.sort();
        assert!(found.keys().eq(&expected), "{:?}", found.keys());
        for (file, (mode, _)) in &found {
            let expected = if *file == program {
                0o100_755
            } else {
                0o100_644
            };
            assert_eq!(*mode, expected, "{file}");
        }
        assert_eq!(found[&program].1, fs::read(&fixture.program).unwrap());
        let readme = std::str::from_utf8(&found[&format!("{root}README.txt")].1).unwrap();
        assert_eq!(readme.contains("xattr"), name.starts_with("macos"));
        let shown = if windows {
            "_bin\\archive-tg.exe"
        } else {
            "./_bin/archive-tg"
        };
        assert!(readme.contains(shown), "{readme}");
    }
}

#[test]
fn the_same_wheels_give_the_same_bytes() {
    let fixture = Fixture::new();
    let first = pack(&fixture, "v10.0.0", "one").unwrap();
    let second = pack(&fixture, "v10.0.0", "two").unwrap();
    for name in files::walk(&first).unwrap() {
        let same = fs::read(first.join(&name)).unwrap() == fs::read(second.join(&name)).unwrap();
        assert!(same, "{}", name.display());
    }
}

#[test]
fn a_release_candidate_has_its_own_names() {
    let fixture = Fixture::new();
    let out = pack(&fixture, "v10.0.0-rc.1", "out").unwrap();
    // The folder inside is checked through `program` too, which needs exactly one.
    let archive = out.join("archive-tg-10.0.0-rc.1-linux-amd64.tar.gz");
    let app = out.join("app");
    fs::create_dir(&app).unwrap();
    unpack_tar(&archive, &app).unwrap();
    let root = app.join("archive-tg-10.0.0-rc.1-linux-amd64");
    assert_eq!(program(&app).unwrap(), root.join("_bin/archive-tg"));
    fs::create_dir_all(app.join("other/_bin")).unwrap();
    fs::write(app.join("other/_bin/archive-tg"), "").unwrap();
    refused(program(&app), "expected one _bin/archive-tg, found 2");
}

#[test]
fn refuse_a_tag_of_another_version() {
    let fixture = Fixture::new();
    for tag in [
        "v9.9.9",
        "10.0.0",
        "v10.0.0/../../escaped",
        "v10.0.0-rc.1/x",
    ] {
        refused(pack(&fixture, tag, "out"), "must match the package version");
    }
    assert!(!fixture.path("out").exists());
}

#[test]
fn refuse_an_incomplete_set() {
    let fixture = Fixture::new();
    let wheels = fixture.release();
    for part in [&wheels[1..], &wheels[..5]] {
        let out = fixture.path("out");
        let built = build("v10.0.0", part, &fixture.source, &out, true);
        refused(built, "expected one wheel for each of");
        assert!(!out.exists());
    }
}

/// Positive controls: an archive that reaches outside its folder is not unpacked.
#[test]
fn refuse_to_unpack_links_and_outside_paths() {
    let folder = tempfile::tempdir().unwrap();
    let app = folder.path().join("app");
    fs::create_dir(&app).unwrap();
    for (name, kind) in [
        ("../escaped", EntryType::Regular),
        ("link", EntryType::Symlink),
        ("link", EntryType::Link),
    ] {
        let mut header = Header::new_ustar();
        header.as_mut_bytes()[..name.len()].copy_from_slice(name.as_bytes());
        header.set_entry_type(kind);
        header.set_size(0);
        header.set_mode(0o644);
        header.set_cksum();
        let packed = flate2::write::GzEncoder::new(Vec::new(), Compression::fast());
        let mut tar = tar::Builder::new(packed);
        tar.append(&header, &[][..]).unwrap();
        let archive = folder.path().join("bad.tar.gz");
        fs::write(&archive, tar.into_inner().unwrap().finish().unwrap()).unwrap();
        refused(unpack_tar(&archive, &app), "refused to unpack");
        assert!(!folder.path().join("escaped").exists());
    }
}
