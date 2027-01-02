// SPDX-License-Identifier: GPL-3.0-or-later
//! CI glue for `ta-parity images`: shard plan, source trust, and verdict checks.
//!
//! The upgrade workflow runs the image driver once per shard of `images.json`. This
//! tool is the only place that decides what the workflow treats as success. It never
//! contacts a service, reads credentials or starts Docker.
//!
//! Exit status: 0 only when the check holds; 1 when it does not; 2 on bad usage.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::sync::LazyLock;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use clap::Subcommand;
use regex::Regex;
use serde_json::{Map, Value, json};

use crate::files::{self, read_text};
use crate::process::{capture, resolved};
use crate::py;

const SCHEMA: &str = "ta-upgrade-images/1";
const MATRIX: &str = "rust/parity/upgrade/images.json";
const BACKENDS: [&str; 2] = ["postgres", "sqlite"];
/// Every section that `ta-parity compare` writes with --viewer. The viewer sections prove the
/// native viewer really ran; a report without them is not a pass.
const SECTIONS: [&str; 7] = [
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
const PUBLISHED_9_TAG: &str = "v9.14.2";
const PUBLISHED_9_SECTION: &str = "published-9-start";
const SEED: &str = "rust/parity/upgrade/seed.py";

fn pattern(text: &str) -> Regex {
    Regex::new(text).expect("a valid pattern")
}

static TAG: LazyLock<Regex> = LazyLock::new(|| pattern(r"^v[0-9]+\.[0-9]+\.[0-9]+$"));
static DIGEST: LazyLock<Regex> = LazyLock::new(|| pattern("^sha256:[0-9a-f]{64}$"));
static OBJECT: LazyLock<Regex> = LazyLock::new(|| pattern("^(?:[0-9a-f]{40}|[0-9a-f]{64})$"));
static HEX64: LazyLock<Regex> = LazyLock::new(|| pattern("^[0-9a-f]{64}$"));
static ARTIFACT: LazyLock<Regex> =
    LazyLock::new(|| pattern("^upgrade-shard-([0-9]{2})-attempt-([0-9]+)$"));

fn read_json(path: &Path) -> Result<Value> {
    serde_json::from_str(&read_text(path)?)
        .with_context(|| format!("cannot read {}", path.display()))
}

fn sha256(path: &Path) -> Result<String> {
    Ok(files::sha256(&files::read(path)?))
}

/// Every released tag with the digest of its image, or `None` for a tag built from git.
type Matrix = Vec<(String, Option<String>)>;
type ByTag = BTreeMap<String, String>;

fn load_matrix(path: &Path) -> Result<Matrix> {
    let matrix = read_json(path)?;
    let matrix = matrix.as_object().filter(|matrix| !matrix.is_empty());
    let Some(matrix) = matrix else {
        bail!("{} must be a non-empty JSON object", path.display());
    };
    let mut out = Matrix::new();
    for (tag, digest) in matrix {
        let valid = digest.is_null() || digest.as_str().is_some_and(|d| DIGEST.is_match(d));
        if !TAG.is_match(tag) || !valid {
            bail!(
                "{}: bad entry {}: {}",
                path.display(),
                py::string(tag),
                py::value(digest)
            );
        }
        out.push((tag.clone(), digest.as_str().map(str::to_owned)));
    }
    Ok(out)
}

/// Pins for exactly the tags the matrix builds from git, no more and no fewer.
fn load_pins(path: &Path, matrix: &Matrix) -> Result<ByTag> {
    let shown = path.display();
    let data = read_json(path)?;
    let Some(data) = data.as_object() else {
        bail!("{shown} must be a JSON object");
    };
    let mut pins = ByTag::new();
    for (tag, sha) in data.iter().filter(|(tag, _)| !tag.starts_with('_')) {
        let Some(pin) = sha.as_str().filter(|sha| OBJECT.is_match(sha)) else {
            bail!("{shown}: bad pin {}: {}", py::string(tag), py::value(sha));
        };
        pins.insert(tag.clone(), pin.to_owned());
    }
    let built = matrix.iter().filter(|(_, digest)| digest.is_none());
    let built: BTreeSet<_> = built.map(|(tag, _)| tag).collect();
    if !pins.keys().eq(built.iter().copied()) {
        bail!(
            "{shown} pins {}, but the matrix builds {} from git",
            py::list(pins.keys()),
            py::list(built)
        );
    }
    Ok(pins)
}

fn split_tags(value: &str) -> Result<Vec<String>> {
    let tags: Vec<String> = value
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|tag| !tag.is_empty())
        .map(str::to_owned)
        .collect();
    if tags.is_empty() || tags.iter().collect::<BTreeSet<_>>().len() != tags.len() {
        bail!("bad tag list {}", py::string(value));
    }
    Ok(tags)
}

// --- plan ----------------------------------------------------------------

fn plan(matrix: &Matrix, size: i64, expect: i64) -> Result<Value> {
    if i64::try_from(matrix.len())? != expect {
        bail!(
            "the matrix has {} tags; the workflow expects {expect}",
            matrix.len()
        );
    }
    let size = usize::try_from(size).ok().filter(|size| *size > 0);
    let size = size.context("shard size must be positive")?;
    let tags: Vec<_> = matrix.iter().map(|(tag, _)| tag.as_str()).collect();
    let shards: Vec<_> = tags.chunks(size).collect();
    if shards.len() > 99 {
        bail!("more than 99 shards");
    }
    let include: Vec<_> = (1..)
        .zip(shards)
        .map(|(number, group)| json!({"shard": format!("{number:02}"), "tags": group.join(" ")}))
        .collect();
    Ok(json!({ "include": include }))
}

// --- trust ---------------------------------------------------------------

fn git(repo: &Path, name: &str) -> Result<Option<String>> {
    let mut command = Command::new("git");
    command.arg("-C").arg(repo);
    command.args(["rev-parse", "--verify", "--quiet", name]);
    let output = capture(&mut command, Duration::from_secs(60))?;
    let object = output.stdout.trim();
    Ok((output.code == 0 && OBJECT.is_match(object)).then(|| object.to_owned()))
}

/// Commit of each pinned tag, only when the local tag still names the pinned object.
fn trusted_commits(repo: &Path, pins: &ByTag, tags: &[String]) -> Result<Vec<(String, String)>> {
    let mut commits = Vec::new();
    for tag in tags {
        let Some(pin) = pins.get(tag) else {
            continue;
        };
        let name = format!("refs/tags/{tag}");
        let (object, commit) = (git(repo, &name)?, git(repo, &format!("{name}^{{commit}}"))?);
        let (Some(object), Some(commit)) = (object, commit) else {
            bail!("{name} is missing; the checkout needs the full tag history (fetch-depth: 0)");
        };
        // A pin may name the tag object or the commit; both fix the tree that gets built.
        if *pin != object && *pin != commit {
            bail!("{name} is {object} (commit {commit}); the pinned revision is {pin}");
        }
        commits.push((tag.clone(), commit));
    }
    Ok(commits)
}

// --- verify --------------------------------------------------------------

/// Everything a shard's evidence must agree with.
struct Trusted<'a> {
    repo: &'a Path,
    matrix: &'a Matrix,
    commits: ByTag,
    rust: &'a str,
    viewer: &'a str,
    /// The comparison itself. It has the 9.x programs in it, apart from the seed.
    parity: &'a str,
}

fn check_report(report: &Value, rust: &str, tag: &str) -> Vec<String> {
    let mut problems = Vec::new();
    let mut add = |problem: String| problems.push(problem);
    let mut required = BTreeSet::from(SECTIONS);
    if tag == PUBLISHED_9_TAG {
        required.insert(PUBLISHED_9_SECTION);
    }
    if report["telegram_archive"] != "9.14.2" {
        add("migration and rollback must run on Python 9.14.2".into());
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
    }
    problems
}

/// Every reason this shard's evidence is not a complete pass of exactly `tags`.
fn check_shard(shard: &Path, tags: &[String], trusted: &Trusted) -> Result<Vec<String>> {
    let mut problems = Vec::new();
    let code = fs::read_to_string(shard.join("driver-exit")).ok();
    let code = code.as_deref().map(str::trim);
    if code != Some("0") {
        let code = code.map_or("None".into(), py::string);
        problems.push(format!("driver exit status is {code}, not '0'"));
    }

    let out = shard.join("images");
    let summary = read_json(&out.join("summary.json"))?;
    let mut need = |ok: bool, problem: String| {
        if !ok {
            problems.push(problem);
        }
    };
    let show = |key: &str| py::value(&summary[key]);
    need(
        summary["schema"] == SCHEMA,
        format!("summary schema {}", show("schema")),
    );
    need(
        summary["selected"] == json!(tags),
        format!(
            "summary selected {}, expected {}",
            show("selected"),
            py::list(tags)
        ),
    );
    need(
        summary["complete"] == true && summary["passed"] == true,
        "summary is not complete and passed".into(),
    );
    need(
        summary["counts"] == json!({"pass": tags.len(), "fail": 0, "error": 0}),
        format!("summary counts {}", show("counts")),
    );
    need(
        summary["rust"]["sha256"] == trusted.rust,
        "summary names a different Rust binary".into(),
    );
    need(
        summary["viewer"]["sha256"] == trusted.viewer,
        "summary names a different viewer binary".into(),
    );
    let files = &summary["files"];
    need(
        files["matrix"] == sha256(&trusted.repo.join(MATRIX))?,
        "summary used a different images.json".into(),
    );
    need(
        files["seed"] == sha256(&trusted.repo.join(SEED))?,
        format!("summary used a different {SEED}"),
    );
    need(
        files["driver"] == trusted.parity,
        "summary names a different ta-parity binary".into(),
    );

    let results = summary["results"].as_array().filter(|results| {
        let found = results.iter().map(|result| result["tag"].as_str());
        found.eq(tags.iter().map(|tag| Some(tag.as_str())))
    });
    let Some(results) = results else {
        problems.push("summary results do not list exactly the shard's tags".into());
        return Ok(problems);
    };
    for (tag, result) in tags.iter().zip(results) {
        let found = check_tag(tag, result, &out, &summary["viewer"]["path"], trusted)?;
        problems.extend(found.iter().map(|problem| format!("{tag}: {problem}")));
    }
    Ok(problems)
}

/// Every reason the evidence of one tag is not a pass.
fn check_tag(
    tag: &str,
    result: &Value,
    out: &Path,
    viewer_path: &Value,
    trusted: &Trusted,
) -> Result<Vec<String>> {
    let mut problems = Vec::new();
    let mut add = |problem: &str| problems.push(problem.to_owned());
    if result["status"] != "pass" {
        add(&format!("status {}", py::value(&result["status"])));
    }
    if py::truthy(&result["error"]) || py::truthy(&result["problems"]) {
        add("error or problems recorded");
    }
    let image = &result["image"];
    let entry = trusted.matrix.iter().find(|(name, _)| name == tag);
    match entry.with_context(|| format!("{tag} is not in the matrix"))? {
        (_, Some(digest)) => {
            if image["source"] != "registry"
                || image["digest"] != *digest
                || image["verified_digest"] != true
            {
                add("image is not the verified pinned digest");
            }
        }
        (_, None) => {
            let commit = trusted.commits.get(tag);
            if image["source"] != "git" || commit.is_none_or(|commit| image["commit"] != *commit) {
                add("source build is not the trusted tag commit");
            }
        }
    }

    let compare = &result["compare"];
    if compare["returncode"] != 0 {
        add(&format!(
            "compare exit {}",
            py::value(&compare["returncode"])
        ));
    }
    let steps = result["steps"].as_array().into_iter().flatten();
    let steps: Vec<_> = steps.filter(|step| step["step"] == "compare").collect();
    let argv = match steps.as_slice() {
        [step] => step["argv"].as_array().map_or(&[][..], Vec::as_slice),
        _ => &[],
    };
    let viewer = argv.iter().position(|word| word == "--viewer");
    if viewer.and_then(|index| argv.get(index + 1)) != Some(viewer_path) {
        add("compare did not run with the shard's --viewer");
    }
    let red = |word: &str| word.split('=').next() == Some("--published-9-command");
    if argv.iter().filter_map(Value::as_str).any(red) {
        add("compare ran a red-control command for the 9.14.2 start");
    }
    let report_path = out.join(tag).join("compare.json");
    if !report_path.is_file() {
        add("no compare.json");
        return Ok(problems);
    }
    if compare["report_sha256"] != sha256(&report_path)? {
        add("compare.json differs from the recorded report");
    }
    let report = read_json(&report_path)?;
    for problem in check_report(&report, trusted.rust, tag) {
        add(&problem);
    }
    if report["viewer_sha256"] != trusted.viewer {
        add("report names a different viewer binary");
    }
    let seed = &result["seed"]["sqlite"]["sha256"];
    if !seed.as_str().is_some_and(|sha| HEX64.is_match(sha))
        || report["sqlite_source_sha256"] != *seed
    {
        add("report does not match the seeded SQLite fixture");
    }
    // The driver gives each tag a distinct working directory. The report records its
    // resolved path, so checking the suffix also works on macOS.
    let folder = Path::new(report["workdir"].as_str().unwrap_or_default());
    let mut parts = folder.components().rev();
    if [parts.next(), parts.next()]
        != ["compare", tag].map(|part| Some(Component::Normal(part.as_ref())))
    {
        add("report belongs to a different release directory");
    }
    let result_file = out.join(tag).join("result.json");
    if !result_file.is_file() || read_json(&result_file)? != *result {
        add("result.json is missing or differs from the summary");
    }
    Ok(problems)
}

// --- aggregate -----------------------------------------------------------

/// The evidence folder of the last attempt of each shard.
fn latest_attempts(root: &Path) -> Result<BTreeMap<String, PathBuf>> {
    let mut latest = BTreeMap::new();
    let entries = fs::read_dir(root).with_context(|| format!("cannot list {}", root.display()))?;
    for entry in entries {
        let path = entry?.path();
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        if let Some(found) = ARTIFACT.captures(&name).filter(|_| path.is_dir()) {
            let attempt: u64 = found[2].parse()?;
            let best = latest
                .entry(found[1].to_owned())
                .or_insert((attempt, path.clone()));
            if attempt > best.0 {
                *best = (attempt, path.clone());
            }
        }
    }
    Ok(latest
        .into_iter()
        .map(|(shard, (_, path))| (shard, path))
        .collect())
}

/// The problems of every shard, and one table row for each tag.
fn aggregate(
    planned: &str,
    expected: &Value,
    artifacts: &Path,
    check: impl Fn(&Path, &[String]) -> Result<Vec<String>>,
) -> Result<(Vec<String>, Vec<String>)> {
    let planned: Value = serde_json::from_str(planned).context("the shard plan is not JSON")?;
    // The expected plan covers every matrix tag exactly once, so an equal one does too.
    if planned["include"] != expected["include"] {
        bail!("the shard plan differs from the matrix");
    }
    let found = latest_attempts(artifacts)?;
    let (mut problems, mut rows) = (Vec::new(), Vec::new());
    for item in expected["include"].as_array().into_iter().flatten() {
        let shard = item["shard"].as_str().unwrap_or_default();
        let tags = split_tags(item["tags"].as_str().unwrap_or_default())?;
        let verdict = match found.get(shard) {
            None => {
                problems.push(format!("shard {shard}: no evidence artifact"));
                "missing"
            }
            Some(path) => {
                // Malformed evidence is a refusal, and every shard still gets checked.
                let issues = check(path, &tags).unwrap_or_else(|e| vec![format!("Refused: {e:#}")]);
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                problems.extend(
                    issues
                        .iter()
                        .map(|p| format!("shard {shard} ({name}): {p}")),
                );
                if issues.is_empty() {
                    "pass"
                } else {
                    "NOT PASSED"
                }
            }
        };
        rows.extend(
            tags.iter()
                .map(|tag| format!("| {tag} | {shard} | {verdict} |")),
        );
    }
    Ok((problems, rows))
}

// --- command line --------------------------------------------------------

fn hex64(text: &str) -> Result<String, String> {
    if HEX64.is_match(text) {
        Ok(text.into())
    } else {
        Err("must be a sha256 hex digest".into())
    }
}

#[derive(clap::Args)]
pub struct Args {
    #[arg(long, default_value = ".")]
    repo: PathBuf,
    #[arg(long, default_value = "rust/ci/upgrade-source-pins.json")]
    pins: PathBuf,
    /// Tags per shard
    #[arg(long, default_value_t = 4, allow_negative_numbers = true)]
    size: i64,
    /// Tags the matrix must hold
    #[arg(long, allow_negative_numbers = true)]
    expect: i64,
    #[command(subcommand)]
    task: Task,
}

#[derive(Subcommand)]
enum Task {
    /// Split the matrix into shards; refuse a matrix of the wrong size
    Plan,
    /// Before any source build, require the pinned revision of each tag built from git
    Trust {
        #[arg(long)]
        tags: String,
        #[arg(long)]
        write: PathBuf,
    },
    /// Check one shard's evidence, whatever the driver's exit status and verdict were
    Verify {
        #[arg(long)]
        tags: String,
        #[arg(long)]
        shard_dir: PathBuf,
        #[arg(long, value_parser = hex64)]
        rust_sha: String,
        #[arg(long, value_parser = hex64)]
        viewer_sha: String,
        #[arg(long, value_parser = hex64)]
        parity_sha: String,
    },
    /// Check all evidence again, and that it covers every tag of the matrix exactly once
    Aggregate {
        /// The plan job's JSON output
        #[arg(long)]
        plan: String,
        #[arg(long)]
        artifacts: PathBuf,
        #[arg(long, value_parser = hex64)]
        rust_sha: String,
        #[arg(long, value_parser = hex64)]
        viewer_sha: String,
        #[arg(long, value_parser = hex64)]
        parity_sha: String,
    },
}

/// Print the problems and the verdict. Returns whether there is no problem.
fn verdict(problems: &[String], verified: &str) -> bool {
    for problem in problems {
        println!("::error::{problem}");
    }
    if problems.is_empty() {
        println!("{verified}");
    } else {
        println!("NOT VERIFIED: {} problems", problems.len());
    }
    problems.is_empty()
}

fn write_json(path: &Path, value: &Value) -> Result<()> {
    let text = serde_json::to_string_pretty(value)? + "\n";
    fs::write(path, text).with_context(|| format!("cannot write {}", path.display()))
}

fn run(args: &Args) -> Result<bool> {
    let repo = &resolved(&args.repo);
    let matrix = &load_matrix(&repo.join(MATRIX))?;
    let pins = load_pins(&repo.join(&args.pins), matrix)?;
    match &args.task {
        Task::Plan => println!("{}", plan(matrix, args.size, args.expect)?),
        Task::Trust { tags, write } => {
            let tags = split_tags(tags)?;
            let known = |tag: &&String| !matrix.iter().any(|(name, _)| name == *tag);
            let unknown: BTreeSet<_> = tags.iter().filter(known).collect();
            if !unknown.is_empty() {
                bail!("tags not in the matrix: {}", py::list(unknown));
            }
            let commits = trusted_commits(repo, &pins, &tags)?;
            let pinned = match commits.as_slice() {
                [] => "none in this shard".into(),
                commits => py::list(commits.iter().map(|(tag, _)| tag)),
            };
            let commits: Map<_, _> = commits.into_iter().map(|(t, c)| (t, c.into())).collect();
            write_json(write, &commits.into())?;
            println!("trusted source builds: {pinned}");
        }
        Task::Verify {
            tags,
            shard_dir,
            rust_sha,
            viewer_sha,
            parity_sha,
        } => {
            let tags = split_tags(tags)?;
            let trusted = Trusted {
                repo,
                matrix,
                commits: trusted_commits(repo, &pins, &tags)?.into_iter().collect(),
                rust: rust_sha,
                viewer: viewer_sha,
                parity: parity_sha,
            };
            let problems = check_shard(shard_dir, &tags, &trusted)?;
            let passed = problems.is_empty();
            write_json(
                &shard_dir.join("verify.json"),
                &json!({"tags": tags, "passed": passed, "problems": problems}),
            )?;
            return Ok(verdict(&problems, "VERIFIED"));
        }
        Task::Aggregate {
            plan: planned,
            artifacts,
            rust_sha,
            viewer_sha,
            parity_sha,
        } => {
            let expected = plan(matrix, args.size, args.expect)?;
            let tags: Vec<_> = matrix.iter().map(|(tag, _)| tag.clone()).collect();
            let trusted = Trusted {
                repo,
                matrix,
                commits: trusted_commits(repo, &pins, &tags)?.into_iter().collect(),
                rust: rust_sha,
                viewer: viewer_sha,
                parity: parity_sha,
            };
            let check = |shard: &Path, tags: &[String]| check_shard(shard, tags, &trusted);
            let (problems, rows) = aggregate(planned, &expected, artifacts, check)?;
            if let Some(report) = std::env::var_os("GITHUB_STEP_SUMMARY").filter(|p| !p.is_empty())
            {
                let mut report = OpenOptions::new().append(true).create(true).open(report)?;
                writeln!(
                    report,
                    "## Upgrade from every released image\n\n| tag | shard | verdict |\n|---|---|---|\n{}",
                    rows.join("\n")
                )?;
            }
            return Ok(verdict(
                &problems,
                &format!("ALL {} TAGS VERIFIED", matrix.len()),
            ));
        }
    }
    Ok(true)
}

/// Returns whether the check holds. A refusal is printed as an error of the workflow.
pub fn main(args: &Args) -> bool {
    run(args).unwrap_or_else(|error| {
        println!("::error::{error:#}");
        false
    })
}

#[cfg(test)]
mod tests;
