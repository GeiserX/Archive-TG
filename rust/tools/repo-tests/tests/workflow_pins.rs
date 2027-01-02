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

fn strip_shell_comments(script: &str) -> String {
    script
        .lines()
        .filter(|line| !line.trim_start().starts_with('#'))
        .collect::<Vec<_>>()
        .join("\n")
}

fn forbidden_patterns() -> [(&'static str, regex::Regex); 5] {
    [
        ("cargo", re(r"\bcargo\b")),
        ("rustup", re(r"\brustup\b")),
        ("ta-xtask", re(r"\bta-xtask\b")),
        ("rust/tools", re(r"rust/tools")),
        ("python", re(r"(?i)\bpython[0-9.]*\b")),
    ]
}

fn audit_script_isolation(script: &str) -> Vec<String> {
    let cleaned = strip_shell_comments(script);
    let mut issues = Vec::new();
    for (label, pattern) in forbidden_patterns() {
        if pattern.is_match(&cleaned) {
            issues.push(format!("script references {label}"));
        }
    }
    issues
}

fn audit_dockerhub_isolation(text: &str) -> Vec<String> {
    let doc = yaml(text);
    let jobs = doc["jobs"].as_object().unwrap();
    let dockerhub_secret = re(r#"(?i)secrets(?:\s*\.\s*|\s*\[\s*['"])DOCKERHUB_"#);
    let forbidden = forbidden_patterns();
    let workflow_has_secret =
        !doc["env"].is_null() && dockerhub_secret.is_match(&doc["env"].to_string());
    let mut issues = Vec::new();
    for (name, job) in jobs {
        if job.get("secrets").and_then(|v| v.as_str()) == Some("inherit") {
            issues.push(format!("{name}: uses secrets: inherit"));
        }
        let Some(steps) = job.get("steps").and_then(|s| s.as_array()) else {
            continue;
        };
        let job_has_secret = workflow_has_secret || dockerhub_secret.is_match(&job.to_string());
        if !job_has_secret {
            continue;
        }
        let mut texts = Vec::new();
        for scope in [&doc, job] {
            for key in ["defaults", "env"] {
                if let Some(val) = scope.get(key) {
                    texts.push(val.to_string());
                }
            }
        }
        for step in steps {
            if let Some(action) = step.get("uses").and_then(|v| v.as_str())
                && action.starts_with("./")
            {
                issues.push(format!(
                    "{name}: uses Docker Hub secrets and runs local action {action}"
                ));
            }
            if let Some(run) = step.get("run").and_then(|v| v.as_str()) {
                texts.push(strip_shell_comments(run));
            }
            for key in ["shell", "with", "env", "working-directory", "uses"] {
                if let Some(val) = step.get(key) {
                    texts.push(val.to_string());
                }
            }
        }
        // JSON writes a line break as `\n`, and its `n` would join the next word.
        let combined = texts.join("\n").replace("\\n", "\n");
        for (label, pattern) in &forbidden {
            if pattern.is_match(&combined) {
                issues.push(format!(
                    "{name}: uses Docker Hub secrets and references {label}"
                ));
            }
        }
    }
    issues
}

fn audit_publish_scripts(text: &str) -> Vec<String> {
    const ALLOWED: &str = ".github/scripts/image-tags.sh";
    let doc = yaml(text);
    let jobs = doc["jobs"].as_object().unwrap();
    let repo_script = re(
        r#"(?:\.github/[^\s"'`]+|\bscripts/[^\s"'`]+|\./[^\s"'`]+|\brust/[^\s"'`]+|[^\s"'`=]+\.(?:sh|py|cjs|js|mjs|ts|pl|rb)\b)"#,
    );
    let mut issues = Vec::new();
    for job_name in ["build-and-push", "promote"] {
        let Some(steps) = jobs
            .get(job_name)
            .and_then(|j| j.get("steps"))
            .and_then(|s| s.as_array())
        else {
            issues.push(format!("{job_name}: missing steps"));
            continue;
        };
        let mut checkouts = 0usize;
        for step in steps {
            if let Some(action) = step.get("uses").and_then(|v| v.as_str())
                && action.starts_with("actions/checkout@")
            {
                checkouts += 1;
                let with = &step["with"];
                if with["sparse-checkout"].as_str() != Some(ALLOWED) {
                    issues.push(format!(
                        "{job_name}: checkout sparse-checkout must be exactly {ALLOWED}"
                    ));
                }
                if with["sparse-checkout-cone-mode"] != false {
                    issues.push(format!(
                        "{job_name}: checkout needs sparse-checkout-cone-mode: false"
                    ));
                }
                if with["ref"].as_str() != Some("${{ github.workflow_sha }}") {
                    issues.push(format!(
                        "{job_name}: checkout ref must be github.workflow_sha"
                    ));
                }
            }
            if let Some(run) = step.get("run").and_then(|v| v.as_str()) {
                let cleaned = strip_shell_comments(run);
                for m in repo_script.find_iter(&cleaned) {
                    let found = m.as_str();
                    if found != ALLOWED {
                        issues.push(format!(
                            "{job_name}: runs repository script {found}, only {ALLOWED} is allowed"
                        ));
                    }
                }
            }
        }
        if checkouts != 1 {
            issues.push(format!(
                "{job_name}: expected 1 checkout of {ALLOWED}, found {checkouts}"
            ));
        }
    }
    issues
}

#[test]
fn no_job_with_dockerhub_secrets_compiles_or_runs_rust_tools() {
    let mut violations = Vec::new();
    for path in workflows(&repo_root().join(".github/workflows")) {
        let issues = audit_dockerhub_isolation(&read(&path));
        if !issues.is_empty() {
            violations.push(format!("{}: {issues:?}", path.display()));
        }
    }
    let script_issues = audit_script_isolation(&read(".github/scripts/image-tags.sh"));
    if !script_issues.is_empty() {
        violations.push(format!(".github/scripts/image-tags.sh: {script_issues:?}"));
    }
    for name in ["docker-publish", "docker-publish-viewer"] {
        let issues = audit_publish_scripts(&workflow(name));
        if !issues.is_empty() {
            violations.push(format!(".github/workflows/{name}.yml: {issues:?}"));
        }
    }
    assert!(violations.is_empty(), "{}", violations.join("\n"));
}

#[test]
fn dockerhub_isolation_check_catches_cargo_and_tools_beside_secrets() {
    let bad = "name: Bad Publish
on: push
permissions:
  contents: read
jobs:
  publish:
    runs-on: ubuntu-latest
    timeout-minutes: 10
    steps:
      - run: cargo build --locked --manifest-path rust/tools/Cargo.toml
      - uses: docker/login-action@8aa5831fb8d48d8f76594c7ddde61ae58019f550
        with:
          username: ${{ secrets.DOCKERHUB_USERNAME }}
          password: ${{ secrets.DOCKERHUB_TOKEN }}
      - run: rust/tools/target/debug/ta-xtask release-aliases
      - run: python3 -c 'print(1)'";
    let issues = audit_dockerhub_isolation(bad);
    contains(
        &issues.join("\n"),
        &[
            "publish: uses Docker Hub secrets and references cargo",
            "publish: uses Docker Hub secrets and references ta-xtask",
            "publish: uses Docker Hub secrets and references rust/tools",
            "publish: uses Docker Hub secrets and references python",
        ],
    );

    let wf_env_bad = "name: Bad Workflow Env
on: push
env:
  TOKEN: ${{ secrets.DOCKERHUB_TOKEN }}
jobs:
  build:
    runs-on: ubuntu-latest
    timeout-minutes: 10
    steps:
      - run: cargo test";
    contains(
        &audit_dockerhub_isolation(wf_env_bad).join("\n"),
        &["build: uses Docker Hub secrets and references cargo"],
    );

    let good = "name: Good Publish
on: push
permissions:
  contents: read
jobs:
  test:
    runs-on: ubuntu-latest
    timeout-minutes: 10
    steps:
      - run: cargo test --locked --manifest-path rust/tools/Cargo.toml
  publish:
    runs-on: ubuntu-latest
    timeout-minutes: 10
    steps:
      - name: Check Python recovery in step name only
        uses: docker/login-action@8aa5831fb8d48d8f76594c7ddde61ae58019f550
        with:
          username: ${{ secrets.DOCKERHUB_USERNAME }}
          password: ${{ secrets.DOCKERHUB_TOKEN }}
      - run: docker buildx imagetools create --tag repo:10 repo@sha256:aaa";
    assert!(audit_dockerhub_isolation(good).is_empty());
}

#[test]
fn dockerhub_isolation_catches_indirect_routes() {
    // 1. Forbidden words inside the helper script itself.
    let bad_script =
        "#!/usr/bin/env bash\n# python in comment is ignored\npython3 -c 'pass'\ncargo --version\n";
    contains(
        &audit_script_isolation(bad_script).join("\n"),
        &["script references python", "script references cargo"],
    );

    // 2. Local action step beside Docker Hub login.
    let local_action = "name: Bad Local Action
on: push
permissions:
  contents: read
jobs:
  publish:
    runs-on: ubuntu-latest
    timeout-minutes: 10
    steps:
      - uses: docker/login-action@8aa5831fb8d48d8f76594c7ddde61ae58019f550
        with:
          username: ${{ secrets.DOCKERHUB_USERNAME }}
          password: ${{ secrets.DOCKERHUB_TOKEN }}
      - uses: ./.github/actions/helper";
    contains(
        &audit_dockerhub_isolation(local_action).join("\n"),
        &["publish: uses Docker Hub secrets and runs local action ./.github/actions/helper"],
    );

    // 3. secrets: inherit on a reusable workflow job (without steps) and a normal job.
    let inherit_reusable = "name: Bad Inherit
on: push
jobs:
  called:
    uses: ./.github/workflows/native-release.yml
    secrets: inherit
  direct:
    runs-on: ubuntu-latest
    timeout-minutes: 10
    secrets: inherit
    steps:
      - run: echo ok";
    contains(
        &audit_dockerhub_isolation(inherit_reusable).join("\n"),
        &[
            "called: uses secrets: inherit",
            "direct: uses secrets: inherit",
        ],
    );

    // 4. Forbidden tool in job env, step shell, and workflow-level defaults.
    let job_env_bad = "name: Bad Job Env
on: push
jobs:
  publish:
    runs-on: ubuntu-latest
    timeout-minutes: 10
    env:
      HELPER: python3
    steps:
      - uses: docker/login-action@8aa5831fb8d48d8f76594c7ddde61ae58019f550
        with:
          username: ${{ secrets.DOCKERHUB_USERNAME }}
          password: ${{ secrets.DOCKERHUB_TOKEN }}";
    contains(
        &audit_dockerhub_isolation(job_env_bad).join("\n"),
        &["publish: uses Docker Hub secrets and references python"],
    );

    let inherited_env_bad = job_env_bad
        .replace("    env:\n      HELPER: python3\n", "")
        .replace("jobs:\n", "env:\n  HELPER: python3\njobs:\n");
    contains(
        &audit_dockerhub_isolation(&inherited_env_bad).join("\n"),
        &["publish: uses Docker Hub secrets and references python"],
    );

    let second_line_bad = job_env_bad.replace(
        "HELPER: python3",
        "HELPER: |\n        echo ok\n        cargo build",
    );
    contains(
        &audit_dockerhub_isolation(&second_line_bad).join("\n"),
        &["publish: uses Docker Hub secrets and references cargo"],
    );

    let step_shell_bad = "name: Bad Step Shell
on: push
jobs:
  publish:
    runs-on: ubuntu-latest
    timeout-minutes: 10
    steps:
      - uses: docker/login-action@8aa5831fb8d48d8f76594c7ddde61ae58019f550
        with:
          username: ${{ secrets.DOCKERHUB_USERNAME }}
          password: ${{ secrets.DOCKERHUB_TOKEN }}
      - shell: python
        run: print('hi')";
    contains(
        &audit_dockerhub_isolation(step_shell_bad).join("\n"),
        &["publish: uses Docker Hub secrets and references python"],
    );

    let wf_defaults_bad = "name: Bad Workflow Defaults
on: push
defaults:
  run:
    shell: python
    working-directory: rust/tools
jobs:
  publish:
    runs-on: ubuntu-latest
    timeout-minutes: 10
    steps:
      - uses: docker/login-action@8aa5831fb8d48d8f76594c7ddde61ae58019f550
        with:
          username: ${{ secrets.DOCKERHUB_USERNAME }}
          password: ${{ secrets.DOCKERHUB_TOKEN }}
      - run: echo ok";
    contains(
        &audit_dockerhub_isolation(wf_defaults_bad).join("\n"),
        &[
            "publish: uses Docker Hub secrets and references python",
            "publish: uses Docker Hub secrets and references rust/tools",
        ],
    );

    // 5. Publish jobs may run only .github/scripts/image-tags.sh and sparse-checkout only it.
    let bad_publish_script = "name: Bad Publish Script
on: push
jobs:
  build-and-push:
    runs-on: ubuntu-latest
    timeout-minutes: 10
    steps:
      - uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1
        with:
          ref: ${{ github.workflow_sha }}
          sparse-checkout: .github/scripts/image-tags.sh.gone
          sparse-checkout-cone-mode: false
          persist-credentials: false
      - run: bash scripts/other.sh
  promote:
    runs-on: ubuntu-latest
    timeout-minutes: 10
    steps:
      - uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1
        with:
          ref: ${{ github.workflow_sha }}
          sparse-checkout: .github/scripts/image-tags.sh
          sparse-checkout-cone-mode: false
          persist-credentials: false
      - run: .github/scripts/other.sh";
    contains(
        &audit_publish_scripts(bad_publish_script).join("\n"),
        &[
            "build-and-push: checkout sparse-checkout must be exactly .github/scripts/image-tags.sh",
            "build-and-push: runs repository script scripts/other.sh",
            "promote: runs repository script .github/scripts/other.sh",
        ],
    );
}
