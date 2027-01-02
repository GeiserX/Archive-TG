// SPDX-License-Identifier: GPL-3.0-or-later
use std::collections::BTreeSet;
use std::sync::LazyLock;
use ta_repo_tests::*;

fn page() -> String {
    read("docs/getting-started/first-backup.md")
}

static FORMS: LazyLock<BTreeSet<String>> = LazyLock::new(|| {
    let string = re(r#""((?:[^"\\]|\\.)*)""#);
    let slot = re(r"\{[^}]*\}");
    let mut forms = BTreeSet::new();
    for name in [
        "ta-backup",
        "ta-capture",
        "ta-cli",
        "ta-command",
        "ta-config",
        "ta-db",
        "ta-schedule",
        "ta-telegram",
    ] {
        let src = repo_root().join("rust/crates").join(name).join("src");
        let mut files_seen = 0;
        for file in files::walk(&src).unwrap() {
            if file.extension().is_none_or(|e| e != "rs")
                || file.iter().any(|p| p == "tests")
                || file.file_name().unwrap().to_string_lossy().contains("test")
            {
                continue;
            }
            files_seen += 1;
            for line in read(src.join(file)).lines() {
                for c in string.captures_iter(line) {
                    let literal = c[1].replace(r"\u{2192}", "→");
                    if slot.replace_all(&literal, "").trim().chars().count() >= 6 {
                        forms.insert(
                            slot.split(&literal)
                                .map(regex::escape)
                                .collect::<Vec<_>>()
                                .join(".*"),
                        );
                    }
                }
            }
        }
        assert!(files_seen > 0, "{name}");
    }
    assert!(!forms.is_empty());
    forms
});
#[test]
fn the_example_log_lines_are_in_the_code() {
    let blocks = matches("(?s)```text\n(.*?)```", &page());
    let lines: Vec<_> = blocks.iter().flat_map(|b| b.lines()).collect();
    assert!(lines.len() > 20);
    let log = re(
        r"^\d{4}-\d\d-\d\d \d\d:\d\d:\d\d - telegram_archive\.[a-z_.]+ - (?:INFO|WARNING|ERROR) - (.+)$",
    );
    let written = regex::RegexSet::new(FORMS.iter().map(|s| format!("^{s}$"))).unwrap();
    for line in lines {
        let message = log
            .captures(line)
            .map_or(line, |c| c.get(1).unwrap().as_str());
        assert!(written.is_match(message), "no crate writes {line:?}");
    }
    assert!(!written.is_match("Backing up 2 chats after a filter"));
}

#[test]
fn the_lines_that_need_a_look_are_in_the_code() {
    let text = page();
    let table = section(&text, "### Lines that need a look")
        .split("\n## ")
        .next()
        .unwrap();
    let quoted = matches(r"(?m)^\| `([^`]+)`", table);
    assert_eq!(quoted.len(), 5);
    let split = re(r"\.\.\.|3600");
    for line in quoted {
        for part in split.split(&line).map(str::trim).filter(|s| !s.is_empty()) {
            let part = regex::escape(part);
            assert!(FORMS.iter().any(|s| s.contains(&part)), "{line}");
        }
    }
}

#[test]
fn the_page_describes_10_0() {
    excludes(&page(), &["Python image", "python -m telegram_archive"]);
}
