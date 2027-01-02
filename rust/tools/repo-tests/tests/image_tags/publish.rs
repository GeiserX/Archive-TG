// SPDX-License-Identifier: GPL-3.0-or-later
fn release_aliases(version: &str, extra: Option<&[&str]>, aliases: &[&str]) {
    let mut tags = vec!["9.9.1", "9.10.0", "10.0.0", "11.0.0-rc.1"];
    if let Some(extra) = extra {
        tags.extend(["9.14.2", "9.14.4", "9.15.0"]);
        tags.extend_from_slice(extra);
    }
    let calls = Registry::promote(&workflow(NAME), version, &tags).run(true);
    let source = format!("{REPO}@{}", digest('a'));
    let mut expected = vec![format!("{INSPECT} {source}")];
    for alias in aliases {
        expected.push(format!(
            "buildx imagetools create --tag {REPO}:{alias} {source}"
        ));
        expected.push(format!("{INSPECT} {REPO}:{alias}"));
    }
    assert_eq!(calls, expected);
}

cases!(
    release_aliases,
    nine_nine("9.9.1", Some(&[]), &["9.9"]),
    nine_ten("9.10.0", None, &["9", "9.10"]),
    older_line("9.14.4", Some(&[]), &["9.14"]),
    newest_nine("9.15.0", Some(&[]), &["9", "9.15"]),
    old_patch("9.14.2", Some(&[]), &[]),
    candidate("10.0.0-rc.1", Some(&[]), &[]),
    stable("10.0.0", Some(&[]), &["latest", "10", "10.0"]),
    later_minor("10.0.1", Some(&["10.0.1", "10.1.0"]), &["10.0"]),
    nine_fix("9.15.1", Some(&["9.15.1", "10.1.0"]), &["9", "9.15"]),
    older_nine_fix("9.14.5", Some(&["9.14.5", "10.1.0"]), &["9.14"]),
    next_major("11.0.0", Some(&["11.0.0"]), &["11", "11.0"]),
    latest_major(
        "10.1.1",
        Some(&["10.1.0", "10.1.1", "11.0.0"]),
        &["latest", "10", "10.1"]
    ),
    older_ten_fix("10.0.2", Some(&["10.0.2", "10.1.0", "11.0.0"]), &["10.0"])
);

fn promotion_stops_on_digest_or_architecture_drift(suffix: &str, count: usize, moved: usize) {
    let mut run = Registry::promote(&workflow(NAME), "10.0.0", &["9.15.0", "10.0.0"]);
    run.cmd
        .env("BAD", format!("{REPO}{suffix}"))
        .env("PLATFORMS", json!(platforms()[..count]).to_string());
    let calls = run.run(false);
    assert!(!calls.is_empty());
    assert_eq!(
        calls
            .iter()
            .filter(|s| s.contains("imagetools create"))
            .count(),
        moved
    );
}

cases!(
    promotion_stops_on_digest_or_architecture_drift,
    missing("@", 3, 0),
    latest(":latest", 3, 1),
    major(":10", 3, 2),
    single_arch(NEVER, 1, 0)
);

#[test]
fn promotion_needs_a_digest() {
    let mut run = Registry::promote(&workflow(NAME), "10.0.0", &["10.0.0"]);
    run.cmd.env("DIGEST", "");
    assert!(run.run(false).is_empty());
}

fn every_pushed_tag_must_be_the_built_digest(suffix: &str, ok: bool) {
    let tags = ["10.0.0", "v10.0.0"].map(|tag| format!("{REPO}:{tag}"));
    let mut run = Registry::new(&workflow(NAME), VERIFY);
    install(run.dir.path());
    run.cmd
        .env("TAGS", tags.join("\n"))
        .env("BAD", format!("{REPO}:{suffix}"));
    let calls = run.run(ok);
    assert!(!calls.is_empty());
    if ok {
        assert_eq!(calls, tags.map(|t| format!("{INSPECT} {t}")));
    }
}

cases!(
    every_pushed_tag_must_be_the_built_digest,
    both(NEVER, true),
    prefixed("v10.0.0", false),
    bare("10.0.0", false)
);

fn historical_rebuild_uses_workflows_digest_check(matches: bool) {
    let text = workflow(NAME);
    contains(
        &text,
        &["ref: ${{ github.workflow_sha }}", "path: manifest-tools"],
    );
    let mut run = Registry::new(&text, VERIFY);
    let root = run.dir.path();
    stub(root, TOOL, "exit 0");
    install(&root.join("manifest-tools"));
    let tag = "drumsergio/telegram-archive:v9.14.2";
    run.cmd
        .env("TAGS", tag)
        .env("DISPATCH_TAG", "v9.14.2")
        .env("BAD", if matches { NEVER } else { tag });
    assert_eq!(run.run(matches), [format!("{INSPECT} {tag}")]);
}

cases!(
    historical_rebuild_uses_workflows_digest_check,
    same(true),
    changed(false)
);

#[test]
fn the_tools_are_built_before_the_registry_login() {
    let text = workflow(NAME);
    let (build, promote) = after(&text, "  build-and-push:\n")
        .split_once("  promote:\n")
        .unwrap();
    for (job, step) in [
        (build, "Build the manifest checker"),
        (promote, "Build the release checks"),
    ] {
        let login = "uses: docker/login-action@";
        let cargo = "cargo +stable build --locked";
        before(job, &format!("- name: {step}\n"), cargo);
        before(job, cargo, login);
        excludes(after(job, login), &["cargo"]);
    }
    before(build, "path: manifest-tools", "Build the manifest checker");
}

fn the_manifest_checker_comes_from_the_workflow_for_a_historical_tag(tag: &str, folder: &str) {
    let dir = tempdir().unwrap();
    let root = dir.path();
    for name in ["cargo", "rustup"] {
        stub(root, name, &format!("echo \"{name} $*\" >> \"$CALLS\""));
    }
    let calls = root.join("calls");
    success(
        isolated("/bin/bash", root)
            .args(["-c", &block(&workflow(NAME), "Build the manifest checker")])
            .env("CALLS", &calls)
            .env("DISPATCH_TAG", tag),
    );
    assert_eq!(
        read(calls).lines().last().unwrap(),
        format!("cargo +stable build --locked --manifest-path {folder}/Cargo.toml")
    );
}

cases!(
    the_manifest_checker_comes_from_the_workflow_for_a_historical_tag,
    current("", "rust/tools"),
    old("v9.14.2", "manifest-tools/rust/tools")
);

#[test]
fn the_verify_gate_refuses_an_empty_digest() {
    let mut run = Registry::new(&workflow(NAME), VERIFY);
    install(run.dir.path());
    run.cmd
        .env("TAGS", "drumsergio/telegram-archive:10.0.0")
        .env("DIGEST", "");
    assert!(run.run(false).is_empty());
}

#[test]
fn publish_workflow_shape() {
    shape(&workflow(NAME), REPO, ROLE);
}

#[test]
fn each_architecture_builds_on_its_own_runner_without_a_tag() {
    architectures(&workflow(NAME));
}

#[test]
fn all_tags_get_one_list_of_the_two_built_digests() {
    let amd = digest('1');
    let arm = digest('2');
    let (calls, output, dir) = join(
        &workflow(NAME),
        &[("amd64", amd.clone()), ("arm64", arm.clone())],
        &format!("{REPO}:10.0.1\n{REPO}:v10.0.1"),
        true,
    );
    assert_eq!(
        calls,
        [format!(
            "buildx imagetools create --metadata-file {}/runner/index.json --tag {REPO}:10.0.1 --tag {REPO}:v10.0.1 {REPO}@{amd} {REPO}@{arm}",
            dir.path().display()
        )]
    );
    assert_eq!(output, format!("digest={}\n", digest('a')));
}

fn nothing_is_tagged_without_both_digests_and_a_tag(digests: &[(&str, String)], tags: &str) {
    let (calls, output, _) = join(&workflow(NAME), digests, tags, false);
    assert!(calls.is_empty() && output.is_empty());
}

cases!(
    nothing_is_tagged_without_both_digests_and_a_tag,
    only_amd(&[("amd64", digest('1'))], "repo/image:edge"),
    only_arm(&[("arm64", digest('2'))], "repo/image:edge"),
    blank(
        &[("amd64", digest('1')), ("arm64", String::new())],
        "repo/image:edge"
    ),
    malformed(
        &[("amd64", digest('1')), ("arm64", "edge".into())],
        "repo/image:edge"
    ),
    no_tags(&[("amd64", digest('1')), ("arm64", digest('2'))], "")
);

fn manual_dispatch_versions(tag: &str) {
    dispatch(&workflow(NAME), tag);
}

cases!(
    manual_dispatch_versions,
    latest("latest"),
    edge("edge"),
    major("9"),
    minor("9.14"),
    multiple("v9.14.2,latest"),
    short("v9.14"),
    bare("9.14.2"),
    nine("v9.14.2"),
    old_candidate("v9.99.0-rc.1"),
    leading_zero("v08.0.0"),
    ten("v10.0.0"),
    candidate("v10.0.0-rc.1"),
    build("v10.0.0-rc.1.build-7"),
    eleven("v11.2.3")
);
