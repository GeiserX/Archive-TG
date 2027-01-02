// SPDX-License-Identifier: GPL-3.0-or-later
use std::collections::BTreeSet;
use ta_repo_tests::*;

const PINNED: [&str; 2] = ["docker-compose.yml", "README.md"];
fn pins(name: &str) -> Vec<(String, String)> {
    let text = read(name);
    let found: Vec<_> = re(r"drumsergio/([\w.-]*archive[\w.-]*):(\S+)")
        .captures_iter(&text)
        .map(|c| (c[1].to_owned(), c[2].to_owned()))
        .collect();
    assert!(!found.is_empty(), "no image pins in {name}");
    found
}

#[test]
fn every_pinned_file_actually_contains_pins() {
    for name in PINNED {
        pins(name);
    }
}

#[test]
fn shipped_image_pins_match_the_released_version() {
    let package = files::read_toml(&repo_root().join("pyproject.toml")).unwrap();
    for name in PINNED {
        for (image, tag) in pins(name) {
            assert_eq!(package["project"]["version"], tag, "{name}: {image}");
        }
    }
}

#[test]
fn pins_name_only_the_two_image_repositories() {
    for name in PINNED {
        assert_eq!(
            pins(name).into_iter().map(|p| p.0).collect::<BTreeSet<_>>(),
            BTreeSet::from(["telegram-archive".into(), "telegram-archive-viewer".into()]),
            "{name}"
        );
    }
}
