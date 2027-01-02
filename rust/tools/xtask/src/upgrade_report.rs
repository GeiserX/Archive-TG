// SPDX-License-Identifier: GPL-3.0-or-later
//! Shared validator for a `ta-parity compare` report, used by both `ta-parity images` and `ta-xtask`.

use std::collections::BTreeSet;

use serde_json::{Map, Value, json};

use crate::py;

pub const EXPECTED_VERSION: &str = "9.14.2";
pub const BACKENDS: [&str; 2] = ["postgres", "sqlite"];
/// Every section that `ta-parity compare` writes with `--viewer`. The viewer sections prove the
/// native viewer really ran; a report without them is not a pass.
pub const SECTIONS: [&str; 7] = [
    "media-unchanged",
    "migrations",
    "python-opens-rust",
    "python-vs-rust",
    "rust-repeat",
    "viewer-after-migrations",
    "viewer-after-reopen",
];
/// The published 9.14.2 image also starts on a Rust-upgraded archive and must
/// refuse or change nothing (`ta-parity compare --published-9`).
pub const PUBLISHED_9_TAG: &str = "v9.14.2";
pub const PUBLISHED_9_SECTION: &str = "published-9-start";
const VIEWER_STAGES: [(&str, &str); 2] = [
    ("viewer-after-migrations", "migrated"),
    ("viewer-after-reopen", "reopened"),
];
const VIEWER_PAIRS: [&str; 4] = [
    "python/python",
    "python/native",
    "rust/python",
    "rust/native",
];

fn has_viewer_answers(part: &Value, stage: &str) -> bool {
    let notes = part["notes"].as_array().into_iter().flatten();
    let matches: Vec<_> = notes
        .filter(|note| {
            note["kind"] == "note" && note["note"] == "viewer-answers" && note["stage"] == stage
        })
        .collect();
    let [note] = matches.as_slice() else {
        return false;
    };
    let Some(answers) = note["answers"].as_object() else {
        return false;
    };
    VIEWER_PAIRS.iter().all(|pair| {
        answers
            .get(*pair)
            .and_then(Value::as_u64)
            .is_some_and(|n| n > 0)
    })
}

/// Every reason a `ta-parity compare` report is not a complete pass of `rust` on `tag`.
/// `expect_version` pins `telegram_archive` when set (`Some(EXPECTED_VERSION)` by default, or
/// an explicit `--expect-version` passed to `ta-parity images`).
pub fn check_report(
    report: &Value,
    rust: &str,
    tag: &str,
    expect_version: Option<&str>,
) -> Vec<String> {
    let mut problems = Vec::new();
    let mut add = |problem: String| problems.push(problem);
    let mut required = BTreeSet::from(SECTIONS);
    if tag == PUBLISHED_9_TAG {
        required.insert(PUBLISHED_9_SECTION);
    }
    if let Some(version) = expect_version
        && report["telegram_archive"] != version
    {
        add(format!(
            "migration and rollback must run on Python {version}"
        ));
    }
    if report["passed"] != true {
        add("report.passed is not true".into());
    }
    if report.get("error").is_some() {
        add("report has an error".into());
    }
    if report["rust"]["sha256"] != rust {
        add("report names a different Rust binary".into());
    }
    let empty = Map::new();
    let backends = report["backends"].as_object().unwrap_or(&empty);
    let mut names: Vec<_> = backends.keys().collect();
    names.sort();
    if names != BACKENDS {
        let (names, expected) = (py::list(names), py::list(BACKENDS));
        add(format!("report covers {names}, expected {expected}"));
        return problems;
    }
    for (backend, outcome) in backends {
        let Some(sections) = outcome["sections"].as_object() else {
            add(format!("{backend}: no sections"));
            continue;
        };
        if outcome["failed"] != false {
            add(format!("{backend}: failed is not false"));
        }
        let missing: Vec<_> = required
            .iter()
            .filter(|s| !sections.contains_key(**s))
            .collect();
        if !missing.is_empty() {
            add(format!("{backend}: missing sections {}", py::list(missing)));
        }
        for (name, part) in sections {
            if part["passed"] != true || part["findings"] != json!([]) {
                add(format!("{backend} {name}: not a clean pass"));
            }
        }
        for (section, stage) in VIEWER_STAGES {
            if let Some(part) = sections.get(section)
                && !has_viewer_answers(part, stage)
            {
                add(format!(
                    "{backend} {section}: missing or zero viewer answer counts"
                ));
            }
        }
    }
    problems
}
