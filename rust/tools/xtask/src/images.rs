// SPDX-License-Identifier: GPL-3.0-or-later
//! Checks around the published Docker images: both architectures, one digest, and the
//! floating tags that a release may move.

use std::collections::BTreeSet;
use std::io::{self, Read};
use std::process::Command;
use std::sync::LazyLock;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use regex::Regex;
use serde_json::Value;

use crate::process::capture;
use crate::py;

const REQUIRED: [&str; 2] = ["linux/amd64", "linux/arm64"];

/// What a pushed manifest list shows, and every reason to refuse it.
///
/// 8.1.0 and everything before it shipped amd64-only while the workflows stayed green -
/// QEMU was set up, `platforms:` was not (#337). Green must mean "both architectures are
/// actually in the registry", so the publish workflows read the manifest back and gate
/// on it.
///
/// With an expected digest, the index must also be that digest, so every tag of a release
/// serves the build that was tested. The digest comes from
/// `docker buildx imagetools inspect --format '{{json .Manifest}}'`, which adds it to the
/// index; raw manifest bytes carry no digest, so an expected digest with raw input fails
/// instead of passing unchecked.
fn inspect(index: &Value, tag: &str, expected: Option<&str>) -> (String, Vec<String>) {
    let mut platforms = BTreeSet::new();
    for manifest in index["manifests"].as_array().into_iter().flatten() {
        let platform = &manifest["platform"];
        // Provenance/SBOM attestations ride along as unknown/unknown.
        if let Some(os) = platform["os"].as_str().filter(|os| *os != "unknown") {
            let architecture = platform["architecture"].as_str().unwrap_or_default();
            platforms.insert(format!("{os}/{architecture}"));
        }
    }
    let found: Vec<_> = platforms.iter().map(String::as_str).collect();
    let found = match found.as_slice() {
        [] => "no platform manifests".into(),
        found => found.join(", "),
    };
    let mut problems = Vec::new();
    let missing: Vec<_> = REQUIRED
        .into_iter()
        .filter(|p| !platforms.contains(*p))
        .collect();
    if !missing.is_empty() {
        problems.push(format!("{tag} is missing {}", missing.join(", ")));
    }
    if let Some(expected) = expected {
        let actual = index["digest"].as_str().unwrap_or_default();
        if !expected.starts_with("sha256:") || actual != expected {
            let or =
                |text: &str, other: &str| if text.is_empty() { other } else { text }.to_owned();
            problems.push(format!(
                "{tag} is {}, expected {}",
                or(actual, "an index without a digest"),
                or(expected, "a digest")
            ));
        }
    }
    (format!("{tag}: {found}"), problems)
}

/// Check the index JSON on standard input.
pub fn check_manifest_arches(tag: &str, expected: Option<&str>) -> Result<bool> {
    let mut text = String::new();
    io::stdin().read_to_string(&mut text)?;
    let index = serde_json::from_str(&text).context("the standard input is not a JSON index")?;
    let (found, problems) = inspect(&index, tag, expected);
    println!("{found}");
    for problem in &problems {
        println!("::error::{problem}");
    }
    Ok(problems.is_empty())
}

/// The major that owns `latest`. The 9.x branch holds the same constant.
/// docs/rust-rewrite/RENAME-CHECKLIST.md lists the steps for moving it.
const LATEST_MAJOR: u64 = 10;

static STABLE: LazyLock<Regex> = LazyLock::new(|| {
    let number = "(0|[1-9][0-9]*)";
    Regex::new(&format!(r"^refs/tags/v{number}\.{number}\.{number}$")).expect("a valid pattern")
});

/// The version of a stable release tag.
fn stable(reference: &str) -> Result<Option<[u64; 3]>> {
    let Some(found) = STABLE.captures(reference) else {
        return Ok(None);
    };
    let (_, numbers) = found.extract();
    let [major, minor, patch] = numbers.map(str::parse);
    Ok(Some([major?, minor?, patch?]))
}

/// Query after the multi-platform build, since a newer release may have appeared while the
/// runners were busy.
fn origin_tags() -> Result<String> {
    let mut git = Command::new("git");
    git.args(["ls-remote", "--refs", "--tags", "origin"]);
    let output = capture(&mut git, Duration::from_secs(120))?;
    if output.code != 0 {
        bail!(
            "git ls-remote exited {}: {}",
            output.code,
            output.stderr.trim()
        );
    }
    Ok(output.stdout)
}

/// The floating tags that the release `reference` moves, when `latest` follows `latest_major`.
fn aliases(
    event: &str,
    reference: &str,
    latest_major: u64,
    remote: impl FnOnce() -> Result<String>,
) -> Result<Vec<String>> {
    let version = stable(reference)?;
    let (Some(version), "push") = (version, event) else {
        return Ok(Vec::new());
    };
    let mut releases = BTreeSet::new();
    for line in remote()?.lines() {
        // Release candidates do not match.
        if let Some((_, tag)) = line.split_once('\t') {
            releases.extend(stable(tag)?);
        }
    }
    if !releases.contains(&version) {
        bail!("The release tag is missing from origin. No floating tag was changed.");
    }
    let [major, minor, _] = version;
    // How much of the version must match, and the alias.
    let mut names = vec![(1, major.to_string()), (2, format!("{major}.{minor}"))];
    if major == latest_major {
        names.insert(0, (1, "latest".into()));
    }
    names.retain(|(depth, _)| {
        let same = |other: &&[u64; 3]| other[..*depth] == version[..*depth];
        releases.iter().filter(same).max() == Some(&version)
    });
    Ok(names.into_iter().map(|(_, name)| name).collect())
}

/// Print the floating tags that the release in the environment moves, one a line.
pub fn release_aliases() -> Result<()> {
    let var =
        |name| std::env::var(name).with_context(|| format!("{} is not set", py::string(name)));
    let (event, reference) = (var("GITHUB_EVENT_NAME")?, var("GITHUB_REF")?);
    for alias in aliases(&event, &reference, LATEST_MAJOR, origin_tags)? {
        println!("{alias}");
    }
    Ok(())
}

#[cfg(test)]
mod tests;
