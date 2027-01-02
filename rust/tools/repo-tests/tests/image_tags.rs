// SPDX-License-Identifier: GPL-3.0-or-later
//! Run the publishing workflows' shell with disposable registry and Git stubs.

use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::LazyLock;
use ta_repo_tests::*;
use tempfile::{TempDir, tempdir};

const IMAGE: &str = "drumsergio/telegram-archive";
const UI: &str = "drumsergio/telegram-archive-viewer";
const TOOL: &str = "rust/tools/target/debug/ta-xtask";
const NEVER: &str = "@@matches-no-argument@@";
const INSPECT: &str = "buildx imagetools inspect --format {{json .Manifest}}";
const PROMOTE: &str = "Promote the verified digest";
const VERIFY: &str = "Verify every pushed tag";
const JOIN: &str = "Join both architectures";
fn digest(c: char) -> String {
    format!("sha256:{}", c.to_string().repeat(64))
}

fn platforms() -> Vec<Value> {
    ["amd64","arm64","unknown"].map(|arch|json!({"platform":{"os":if arch=="unknown"{"unknown"}else{"linux"},"architecture":arch}})).to_vec()
}

// Ask Cargo for the actual executable even with an external CARGO_TARGET_DIR.
// Build before the first invocation so a stale local binary cannot satisfy a check.
static BINARY: LazyLock<PathBuf> = LazyLock::new(|| {
    let out = success(Command::new(env!("CARGO")).current_dir(repo_root()).args([
        "build",
        "--locked",
        "--manifest-path",
        "rust/tools/Cargo.toml",
        "-p",
        "ta-xtask",
        "--message-format=json",
    ]));
    String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .filter_map(|line| {
            let item: Value = serde_json::from_str(line).unwrap();
            (item["target"]["name"] == "ta-xtask")
                .then(|| item["executable"].as_str().map(PathBuf::from))
                .flatten()
        })
        .next()
        .expect("cargo did not build ta-xtask")
});

fn install(root: &Path) {
    let dest = root.join(TOOL);
    fs::create_dir_all(dest.parent().unwrap()).unwrap();
    // A copy across filesystems can leave a writable descriptor in a concurrent fork.
    #[cfg(unix)]
    std::os::unix::fs::symlink(&*BINARY, dest).unwrap();
    #[cfg(windows)]
    std::os::windows::fs::symlink_file(&*BINARY, dest).unwrap();
}

fn git(root: &Path, tags: &[&str]) {
    let mut script = String::from("set -eu\n[ \"$*\" = 'ls-remote --refs --tags origin' ]\n");
    for tag in tags {
        script.push_str(&format!("echo 'abc\trefs/tags/v{tag}'\n"));
    }
    stub(root, "git", &script);
}

fn block(text: &str, marker: &str) -> String {
    let doc = yaml(text);
    let mut found = Vec::new();
    for job in doc["jobs"].as_object().unwrap().values() {
        if job.get("uses").is_some() {
            continue;
        }
        for step in job["steps"].as_array().unwrap() {
            if step["name"].as_str().is_some_and(|s| s.starts_with(marker)) || step["id"] == marker
            {
                found.push(step["run"].as_str().unwrap().to_owned());
            }
        }
    }
    assert_eq!(found.len(), 1, "{marker}");
    let script = found.pop().unwrap();
    assert!(!script.trim().is_empty());
    script
}

struct Registry {
    dir: TempDir,
    cmd: Command,
}

impl Registry {
    fn new(text: &str, step: &str) -> Self {
        let dir = tempdir().unwrap();
        let root = dir.path();
        fs::write(root.join("calls"), "").unwrap();
        stub(
            root,
            "docker",
            r#"echo "$*" >> "$CALLS"
digest=$GOOD
case "$*" in *"$BAD"*) digest=$WRONG ;; esac
printf '{"digest":"%s","manifests":%s}\n' "$digest" "$PLATFORMS""#,
        );
        let mut cmd = isolated("/bin/bash", root);
        cmd.args(["-c", &block(text, step)])
            .env("CALLS", root.join("calls"))
            .env("GOOD", digest('a'))
            .env("WRONG", digest('b'))
            .env("BAD", NEVER)
            .env("DIGEST", digest('a'))
            .env("PLATFORMS", json!(platforms()).to_string());
        for (k, v) in yaml(text)["env"].as_object().unwrap() {
            cmd.env(k, v.as_str().unwrap());
        }
        Self { dir, cmd }
    }
    fn promote(text: &str, version: &str, tags: &[&str]) -> Self {
        let mut run = Self::new(text, PROMOTE);
        let root = run.dir.path();
        install(root);
        git(root, tags);
        run.cmd
            .env("GITHUB_EVENT_NAME", "push")
            .env("GITHUB_REF", format!("refs/tags/v{version}"));
        run
    }
    fn run(&mut self, ok: bool) -> Vec<String> {
        let result = self.cmd.output().unwrap();
        assert_eq!(result.status.success(), ok, "{result:?}");
        fs::read_to_string(self.dir.path().join("calls"))
            .unwrap()
            .lines()
            .map(str::to_owned)
            .collect()
    }
}

#[test]
fn the_workflows_name_only_the_two_image_repositories() {
    let mut names = BTreeSet::new();
    let pattern = re(r"\bdrumsergio/[\w.-]+");
    for file in workflows(&repo_root().join(".github/workflows")) {
        names.extend(
            pattern
                .find_iter(&read(file))
                .map(|m| m.as_str().to_owned()),
        );
    }
    assert_eq!(names, BTreeSet::from([IMAGE.into(), UI.into()]));
}

fn aliases(event: &str, reference: &str, script: Option<&str>) -> Output {
    let dir = tempdir().unwrap();
    if let Some(script) = script {
        stub(dir.path(), "git", script);
    } else {
        git(dir.path(), &["10.0.0"]);
    }
    isolated(BINARY.to_str().unwrap(), dir.path())
        .arg("release-aliases")
        .env("GITHUB_EVENT_NAME", event)
        .env("GITHUB_REF", reference)
        .output()
        .unwrap()
}

fn no_alias_outside_a_stable_tag_push(event: &str, reference: &str) {
    let out = aliases(event, reference, None);
    assert!(out.status.success() && out.stdout.is_empty(), "{out:?}");
}

cases!(
    no_alias_outside_a_stable_tag_push,
    main("push", "refs/heads/main"),
    candidate("push", "refs/tags/v10.0.0-rc.1"),
    manual_tag("workflow_dispatch", "refs/tags/v10.0.0"),
    manual_main("workflow_dispatch", "refs/heads/main")
);

fn cannot_promote_without_a_confirmed_release(script: &str) {
    let out = aliases("push", "refs/tags/v10.0.0", Some(script));
    assert!(!out.status.success() && out.stdout.is_empty(), "{out:?}");
}

cases!(
    cannot_promote_without_a_confirmed_release,
    git_error("exit 1"),
    absent("echo 'abc\trefs/tags/v9.10.0'")
);

fn manifest_check(
    got: Option<char>,
    expected: Option<String>,
    range: std::ops::Range<usize>,
    ok: bool,
) {
    let mut index = json!({"manifests":platforms()[range]});
    if let Some(c) = got {
        index["digest"] = json!(digest(c));
    }
    let mut cmd = Command::new(&*BINARY);
    cmd.args(["check-manifest-arches", "repo/image:tag"]);
    if let Some(arg) = expected {
        cmd.arg(arg);
    }
    let dir = tempdir().unwrap();
    let input = dir.path().join("index.json");
    fs::write(&input, index.to_string()).unwrap();
    let result = cmd.stdin(fs::File::open(input).unwrap()).output().unwrap();
    assert_eq!(result.status.success(), ok, "{result:?}");
}

cases!(
    manifest_check,
    no_digest(None, None, 0..3, true),
    matching(Some('a'), Some(digest('a')), 0..3, true),
    different(Some('b'), Some(digest('a')), 0..3, false),
    missing(None, Some(digest('a')), 0..3, false),
    empty(Some('a'), Some(String::new()), 0..3, false),
    no_arm(Some('a'), Some(digest('a')), 0..1, false),
    no_amd(None, None, 1..3, false)
);

fn join(
    text: &str,
    digests: &[(&str, String)],
    tags: &str,
    ok: bool,
) -> (Vec<String>, String, TempDir) {
    let mut run = Registry::new(text, JOIN);
    let root = run.dir.path();
    let runner = root.join("runner");
    let output = root.join("output");
    fs::create_dir_all(runner.join("digests")).unwrap();
    for (arch, value) in digests {
        fs::write(runner.join("digests").join(arch), format!("{value}\n")).unwrap();
    }
    fs::write(&output, "").unwrap();
    stub(
        root,
        "docker",
        r#"echo "$*" >> "$CALLS"
[ "$4" = --metadata-file ] || exit 1
printf '{"containerimage.descriptor":{"digest":"%s"}}' "$JOINED" > "$5""#,
    );
    run.cmd
        .env_remove("DIGEST")
        .env("RUNNER_TEMP", runner)
        .env("GITHUB_OUTPUT", &output)
        .env("TAGS", tags)
        .env("JOINED", digest('a'));
    (run.run(ok), fs::read_to_string(output).unwrap(), run.dir)
}

fn shape(text: &str, image: &str, role: &str) {
    let doc = yaml(text);
    assert_eq!(doc["env"], json!({"DOCKER_IMAGE":image}));
    let jobs = &doc["jobs"];
    let build = &jobs["build"];
    assert_eq!(
        build["if"],
        "github.event_name == 'workflow_dispatch' || startsWith(github.ref, 'refs/tags/') || github.ref == 'refs/heads/main'"
    );
    let metadata = &build["steps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|step| step["id"] == "meta")
        .unwrap()["with"];
    assert_eq!(metadata["images"], "${{ env.DOCKER_IMAGE }}");
    assert_eq!(metadata["flavor"], "latest=false");
    let rules: Vec<_> = metadata["tags"]
        .as_str()
        .unwrap()
        .lines()
        .map(str::trim)
        .collect();
    assert_eq!(rules.len(), 5);
    assert!(
        rules
            .iter()
            .all(|r| r.starts_with("type=") && !r.contains("latest") && !r.contains("{{major}}"))
    );
    assert!(rules.contains(&"type=raw,value=edge,enable=${{ github.event_name == 'push' && github.ref == 'refs/heads/main' }}"));
    assert!(rules.contains(&"type=raw,value=${{ inputs.tag }},enable=${{ github.event_name == 'workflow_dispatch' && inputs.tag != '' }}"));
    assert_eq!(
        doc["concurrency"],
        json!({"group":"${{ github.workflow }}-${{ github.event_name == 'push' && github.ref == 'refs/heads/main' && 'main' || github.run_id }}","cancel-in-progress":false})
    );
    let (build, promote) = text.split_once("  promote:\n").unwrap();
    excludes(after(build, "jobs:\n"), &["concurrency:"]);
    excludes(build, &["release-aliases)"]);
    assert!(build.contains("digest: ${{ steps.build.outputs.digest }}"));
    before(
        build,
        "ref: ${{ needs.resolve.outputs.resolved_sha }}",
        "id: meta",
    );
    contains(
        promote,
        &[
            "needs: build-and-push",
            "DIGEST: ${{ needs.build-and-push.outputs.digest }}",
            &format!("group: release-aliases-{role}\n      queue: max"),
        ],
    );
    before(promote, "\"$tool\" release-aliases)", "imagetools create");
    excludes(text, &["inspect --raw"]);
    if role == "viewer" {
        assert!(
            text.split_once("jobs:")
                .unwrap()
                .0
                .contains("      - 'web/**'\n")
        );
    }
    before(text, VERIFY, PROMOTE);
}

fn architectures(text: &str) {
    let build = between(text, "  build:\n", "  build-and-push:\n");
    let join = between(text, "  build-and-push:\n", "  promote:\n");
    let matrix = &yaml(text)["jobs"]["build"]["strategy"]["matrix"]["include"];
    assert_eq!(
        *matrix,
        json!([{"arch":"amd64","runner":"ubuntu-latest"},{"arch":"arm64","runner":"ubuntu-24.04-arm"}])
    );
    assert!(build.contains("runs-on: ${{ matrix.runner }}\n"));
    excludes(text, &["setup-qemu-action"]);
    assert_eq!(text.matches("uses: docker/build-push-action@").count(), 1);
    let push = between(build, "uses: docker/build-push-action@", "\n      - name:");
    contains(
        push,
        &[
            "platforms: linux/${{ matrix.arch }}\n",
            "outputs: type=image,name=${{ env.DOCKER_IMAGE }},push-by-digest=true,name-canonical=true,push=true\n",
            "labels: ${{ steps.meta.outputs.labels }}\n",
        ],
    );
    excludes(push, &["tags:"]);
    excludes(build, &["steps.meta.outputs.tags"]);
    assert_eq!(push.matches("scope=publish-${{ matrix.arch }}").count(), 2);
    assert!(build.contains("- &metadata\n"));
    contains(join, &["- *metadata\n", "needs: [resolve, build]\n"]);
}

fn dispatch(text: &str, tag: &str) {
    let script = block(text, "resolve")
        .replace("${{ github.repository }}", "owner/repo")
        .replace("${{ github.sha }}", "main");
    let dir = tempdir().unwrap();
    let root = dir.path();
    let output = root.join("output");
    stub(root, "git", "echo \"abc\trefs/tags/$DISPATCH_TAG^{}\"");
    let result = isolated("/bin/bash", root)
        .args(["-eu", "-c", &script])
        .env("DISPATCH_TAG", tag)
        .env("GITHUB_OUTPUT", &output)
        .output()
        .unwrap();
    if tag.starts_with("v10.") || tag.starts_with("v11.") {
        assert!(result.status.success(), "{result:?}");
        assert_eq!(read(output).trim(), "sha=abc");
    } else {
        assert_eq!(result.status.code(), Some(1));
        assert!(!output.exists());
        let reason = if matches!(tag, "v9.14.2" | "v9.99.0-rc.1" | "v08.0.0") {
            "from release/9.x"
        } else {
            "Choose a version tag"
        };
        assert!(String::from_utf8(result.stdout).unwrap().contains(reason));
    }
}

// Both image workflows must satisfy every publishing case independently.
mod backup {
    use super::*;
    const ROLE: &str = "backup";
    const NAME: &str = "docker-publish";
    const REPO: &str = IMAGE;
    include!("image_tags/publish.rs");
}
mod viewer {
    use super::*;
    const ROLE: &str = "viewer";
    const NAME: &str = "docker-publish-viewer";
    const REPO: &str = UI;
    include!("image_tags/publish.rs");
}

#[test]
fn both_publish_workflows_share_the_registry_steps() {
    for marker in [JOIN, VERIFY, PROMOTE] {
        assert_eq!(
            block(&workflow("docker-publish"), marker),
            block(&workflow("docker-publish-viewer"), marker)
        );
    }
}

#[test]
fn dev_images_push_each_target_once_to_its_repository() {
    let dev = workflow("docker-publish-dev");
    let doc = yaml(&dev);
    assert_eq!(
        doc["env"].as_object().unwrap().values().collect::<Vec<_>>(),
        [IMAGE, UI]
    );
    let builds: Vec<_> = dev
        .split("uses: docker/build-push-action@")
        .skip(1)
        .collect();
    assert_eq!(builds.len(), 2);
    for (build, (target, var)) in builds.into_iter().zip([
        ("backup", "DOCKER_IMAGE"),
        ("viewer", "DOCKER_IMAGE_VIEWER"),
    ]) {
        contains(
            build,
            &[
                &format!("target: {target}\n"),
                &format!("tags: ${{{{ env.{var} }}}}:dev\n"),
                "platforms: linux/amd64\n",
            ],
        );
    }
}

#[test]
fn docker_hub_pages_cover_the_two_repositories() {
    let text = workflow("dockerhub-description");
    let names: Vec<_> = re(r#"- repository: (\S+)\n\s+description: "([^"]*)""#)
        .captures_iter(&text)
        .map(|c| {
            assert!((1..=100).contains(&c[2].chars().count()));
            c[1].to_string()
        })
        .collect();
    assert_eq!(names, [IMAGE, UI]);
    excludes(&text, &["Old name"]);
}

fn candidate(version: &str, bad: &str, ok: bool) -> Vec<String> {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let work = root.join("work");
    fs::create_dir(&work).unwrap();
    stub(
        root,
        "podman",
        r#"echo "podman $*" >> "$CALLS"
[ "$1" != login ] || cat >/dev/null
if [ "$1 $2" = "manifest push" ]; then printf '%s' "$PUSHED" > "$5"; fi"#,
    );
    stub(
        root,
        "skopeo",
        r#"echo "skopeo $*" >> "$CALLS"
if [ "$1" = inspect ]; then
 case "$3" in *"$BAD"*) printf '%s ' "$MANIFEST" ;; *) printf '%s' "$MANIFEST" ;; esac
fi"#,
    );
    stub(root, "jq", "exit 0");
    let calls = root.join("calls");
    fs::write(&calls, "").unwrap();
    let manifest = r#"{"manifests":[{"platform":{"os":"linux","architecture":"amd64"}}]}"#;
    let result = isolated("/bin/bash", root)
        .current_dir(work)
        .args([
            "-c",
            &block(&workflow("rust-images"), "Publish only the candidate tags"),
        ])
        .env("VERSION", version)
        .env("DOCKERHUB_USERNAME", "user")
        .env("DOCKERHUB_TOKEN", "not-a-token")
        .env("RUNNER_TEMP", root)
        .env("CALLS", &calls)
        .env("MANIFEST", manifest)
        .env(
            "PUSHED",
            format!("sha256:{}", files::sha256(manifest.as_bytes())),
        )
        .env("BAD", bad)
        .output()
        .unwrap();
    assert_eq!(result.status.success(), ok, "{result:?}");
    fs::read_to_string(calls)
        .unwrap()
        .lines()
        .filter(|l| l.contains(" push ") || l.contains(" copy "))
        .map(str::to_owned)
        .collect()
}

fn candidate_images_are_pushed_once_to_their_repository(version: &str) {
    assert_eq!(candidate(version,NEVER,true),["telegram-archive","telegram-archive-viewer"].map(|image|format!("podman manifest push --all --digestfile {image}.digest localhost/{image}:{version} docker://docker.io/drumsergio/{image}:{version}")));
}

cases!(
    candidate_images_are_pushed_once_to_their_repository,
    nine("v9.15.0-rc.1"),
    ten("v10.0.0-rc.1"),
    eleven("v11.0.0-rc.2")
);

fn candidate_publish_stops_on_digest_drift_or_a_bad_version(version: &str, bad: &str) {
    candidate(version, bad, false);
}

cases!(
    candidate_publish_stops_on_digest_drift_or_a_bad_version,
    backup("v10.0.0-rc.1", "drumsergio/telegram-archive:"),
    viewer("v10.0.0-rc.1", "drumsergio/telegram-archive-viewer:"),
    stable("v10.0.0", NEVER),
    unprefixed("10.0.0-rc.1", NEVER)
);
