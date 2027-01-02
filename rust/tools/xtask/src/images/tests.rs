// SPDX-License-Identifier: GPL-3.0-or-later

use serde_json::json;

use super::*;
use crate::wheel::tests::refused;

const DIGEST: &str = "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

fn index(architectures: &[&str], digest: Option<&str>) -> Value {
    let platforms = architectures.iter().map(|name| ("linux", *name));
    // An attestation of the build is not a platform.
    let platforms = platforms.chain([("unknown", "unknown")]);
    let manifests: Vec<_> = platforms
        .map(|(os, name)| json!({"platform": {"os": os, "architecture": name}}))
        .collect();
    let mut index = json!({ "manifests": manifests });
    if let Some(digest) = digest {
        index["digest"] = digest.into();
    }
    index
}

#[test]
fn both_architectures_are_required() {
    let (found, problems) = inspect(&index(&["arm64", "amd64"], None), "v1", None);
    assert_eq!(found, "v1: linux/amd64, linux/arm64");
    assert_eq!(problems, [""; 0]);
    let (_, problems) = inspect(&index(&["amd64"], None), "v1", None);
    assert_eq!(problems, ["v1 is missing linux/arm64"]);
    for empty in [index(&[], None), json!({}), json!({"manifests": null})] {
        let (found, problems) = inspect(&empty, "v1", None);
        assert_eq!(found, "v1: no platform manifests");
        assert_eq!(problems, ["v1 is missing linux/amd64, linux/arm64"]);
    }
}

#[test]
fn the_index_must_be_the_expected_digest() {
    let both = &["amd64", "arm64"];
    let problems = |digest, expected| inspect(&index(both, digest), "v1", Some(expected)).1;
    assert_eq!(problems(Some(DIGEST), DIGEST), [""; 0]);
    let other = DIGEST.replace('a', "b");
    let expected = format!("v1 is {other}, expected {DIGEST}");
    assert_eq!(problems(Some(&other), DIGEST), [expected]);
    // Raw manifest bytes carry no digest: they must fail, not pass unchecked.
    let expected = format!("v1 is an index without a digest, expected {DIGEST}");
    assert_eq!(problems(None, DIGEST), [expected]);
    // So must an empty output of an earlier step, also against an index without a digest.
    assert_eq!(
        problems(None, ""),
        ["v1 is an index without a digest, expected a digest"]
    );
    assert_eq!(problems(Some("x"), "x"), ["v1 is x, expected x"]);
}

/// What `git ls-remote` prints for these tags.
fn remote(tags: &[&str]) -> String {
    let lines = tags
        .iter()
        .map(|tag| format!("{DIGEST}\trefs/tags/{tag}\n"));
    lines.collect()
}

fn moved(tag: &str, latest_major: u64, others: &[&str]) -> Vec<String> {
    let all = [&[tag], others].concat();
    aliases("push", &format!("refs/tags/{tag}"), latest_major, || {
        Ok(remote(&all))
    })
    .unwrap()
}

#[test]
fn a_release_moves_only_the_tags_it_is_the_newest_of() {
    assert_eq!(
        moved("v10.1.0", 10, &["v10.0.9", "v9.14.2"]),
        ["latest", "10", "10.1"]
    );
    // 10.10 is newer than 10.9, and a candidate of the next release does not count.
    assert_eq!(
        moved("v10.10.0", 10, &["v10.9.9", "v10.11.0-rc.1"]),
        ["latest", "10", "10.10"]
    );
    // A patch of an older minor moves only its own minor.
    assert_eq!(moved("v10.0.9", 10, &["v10.1.0"]), ["10.0"]);
    assert_eq!(moved("v10.0.1", 10, &["v10.0.2", "v10.1.0"]), [""; 0]);
    // Another major never moves latest, whichever is newer.
    assert_eq!(moved("v9.15.0", 10, &["v9.14.2"]), ["9", "9.15"]);
    assert_eq!(moved("v11.0.0", 10, &["v10.5.0"]), ["11", "11.0"]);
}

#[test]
fn changing_one_constant_moves_latest() {
    let all = ["v9.16.3", "v10.0.0", "v10.0.1", "v11.0.0"];
    assert_eq!(moved("v11.0.0", 11, &all), ["latest", "11", "11.0"]);
    assert_eq!(moved("v10.0.1", 11, &all), ["10", "10.0"]);
    assert_eq!(moved("v10.0.0", 11, &all), [""; 0]);
    assert_eq!(moved("v9.16.3", 11, &all), ["9", "9.16"]);
}

#[test]
fn only_a_pushed_stable_tag_asks_origin() {
    let never = || panic!("origin was asked");
    for (event, reference) in [
        ("workflow_dispatch", "refs/tags/v10.0.0"),
        ("push", "refs/heads/main"),
        ("push", "refs/tags/v10.0.0-rc.1"),
        ("push", "refs/tags/v10.00.0"),
        ("push", "refs/tags/v10.0"),
        ("push", "v10.0.0"),
    ] {
        assert_eq!(aliases(event, reference, 10, never).unwrap(), [""; 0]);
    }
}

#[test]
fn a_release_that_origin_does_not_have_changes_nothing() {
    for tags in [&[][..], &["v10.0.0-rc.1", "v10.0.1"]] {
        let result = aliases("push", "refs/tags/v10.0.0", 10, || Ok(remote(tags)));
        refused(result, "missing from origin. No floating tag was changed.");
    }
    let result = aliases("push", "refs/tags/v10.0.0", 10, || {
        bail!("git ls-remote exited 128")
    });
    refused(result, "exited 128");
}
