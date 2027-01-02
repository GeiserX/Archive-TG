// SPDX-License-Identifier: GPL-3.0-or-later
use std::path::Path;
use ta_repo_tests::*;

fn audit(text: &str) -> Vec<String> {
    let doc = yaml(text);
    let jobs = doc["jobs"].as_object().unwrap();
    assert!(!jobs.is_empty());
    let sha = re(r"^[^@]+@[0-9a-f]{40}$");
    let mut issues = Vec::new();
    for (name, job) in jobs {
        let Some(steps) = job.get("steps") else {
            assert!(job["uses"].is_string(), "{name} has no steps or workflow");
            continue;
        };
        let steps = steps.as_array().unwrap();
        assert!(!steps.is_empty());
        if job["timeout-minutes"].is_null() {
            issues.push(format!("{name}: missing timeout-minutes"));
        }
        if doc["permissions"].is_null() && job["permissions"].is_null() {
            issues.push(format!("{name}: no workflow- or job-level permissions"));
        }
        for step in steps {
            let Some(action) = step.get("uses") else {
                continue;
            };
            let action = action.as_str().unwrap();
            if action.starts_with("./") || action.starts_with("docker://") {
                continue;
            }
            if !sha.is_match(action) {
                issues.push(format!("{name}: {action} needs a 40-char SHA"));
            }
            let persist = &step["with"]["persist-credentials"];
            if action.starts_with("actions/checkout@") && persist != false && persist != "false" {
                issues.push(format!("{name}: checkout needs persist-credentials: false"));
            }
        }
    }
    issues
}

#[test]
fn every_workflow_pins_actions_sets_timeouts_permissions_and_checkout_credentials() {
    for path in workflows(&repo_root().join(".github/workflows")) {
        let issues = audit(&read(&path));
        assert!(issues.is_empty(), "{}: {issues:?}", path.display());
    }
}

fn check_bad(issues: &[String]) {
    contains(
        &issues.join("\n"),
        &[
            "actions/checkout@v7 needs a 40-char SHA",
            "actions/setup-python@v7 needs a 40-char SHA",
            "persist-credentials: false",
        ],
    );
}

#[test]
fn parser_catches_violations() {
    let issues = audit(
        "name: Bad
on: push
jobs:
  check:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v7
      - uses: actions/setup-python@v7",
    );
    contains(
        &issues.join("\n"),
        &[
            "missing timeout-minutes",
            "no workflow- or job-level permissions",
        ],
    );
    check_bad(&issues);
}

#[test]
fn parser_catches_indentless_steps_and_accepts_clean_indentless_steps() {
    let bad = "name: Indentless
on: push
permissions:
  contents: read
jobs:
  check:
    runs-on: ubuntu-latest
    timeout-minutes: 10
    steps:
    - uses: actions/checkout@v7
    - name: Setup
      uses: actions/setup-python@v7";
    let issues = audit(bad);
    assert_eq!(issues.len(), 3);
    check_bad(&issues);
    let good=bad.replace("checkout@v7","checkout@3d3c42e5aac5ba805825da76410c181273ba90b1\n      with:\n        persist-credentials: false").replace("setup-python@v7","setup-python@6d4fd22b20465ccc0f7354476588e8df7c9ca0e0");
    assert!(audit(&good).is_empty());
}

#[test]
fn workflow_files_finds_both_yml_and_yaml() {
    let dir = tempfile::tempdir().unwrap();
    for path in ["a.yml", "b.yaml", "c.txt"] {
        std::fs::write(dir.path().join(path), "").unwrap();
    }
    assert_eq!(
        workflows(dir.path()),
        ["a.yml", "b.yaml"].map(|p| dir.path().join(Path::new(p)))
    );
}
