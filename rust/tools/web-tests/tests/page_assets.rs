// SPDX-License-Identifier: GPL-3.0-or-later
//! Viewer scripts and styles must work offline and stay on the archive's origin.
use html5gum::{Error, State, Token, Tokenizer};
use std::collections::BTreeMap;
use std::path::Path;
use ta_web_tests::*;

const MANIFEST: &str = "web/static/vendor/VENDOR-MANIFEST.txt";

fn asset_urls() -> Vec<String> {
    let mut urls = Vec::new();
    let mut tokens = Tokenizer::new(HTML.as_str());
    while let Some(token) = tokens.next() {
        match token.unwrap() {
            // The tokenizer keeps only the first value of a repeated attribute.
            Token::Error(e) if e.value == Error::DuplicateAttribute => {
                panic!("duplicate attribute")
            }
            Token::StartTag(tag) => {
                let name = std::str::from_utf8(&tag.name).unwrap();
                if matches!(name, "script" | "link") {
                    for (key, value) in &tag.attributes {
                        if matches!(&key[..], b"src" | b"href") && !value.is_empty() {
                            urls.push(std::str::from_utf8(value).unwrap().to_owned());
                        }
                    }
                }
                match name {
                    "script" => tokens.set_state(State::ScriptData),
                    "style" => tokens.set_state(State::RawText),
                    _ => {}
                }
            }
            _ => {}
        }
    }
    assert!(!urls.is_empty(), "no script or link URLs");
    urls
}

#[track_caller]
fn local(url: &str) {
    assert!(!url.contains("//"), "external asset: {url}");
}

#[track_caller]
fn static_file(path: &Path) {
    let full = path
        .canonicalize()
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    assert!(
        full.starts_with(repo_root().join(STATIC)) && full.is_file(),
        "{}",
        full.display()
    );
}

#[test]
fn index_html_references_no_external_origin() {
    for url in asset_urls() {
        if !url.starts_with("data:") {
            local(&url);
        }
    }
}

#[test]
fn every_referenced_static_asset_exists() {
    let mut count = 0;
    for url in asset_urls() {
        if let Some(path) = url.strip_prefix("/static/") {
            static_file(
                &repo_root()
                    .join(STATIC)
                    .join(path.split('?').next().unwrap()),
            );
            count += 1;
        }
    }
    assert!(count > 0);
}

#[test]
fn vendored_css_targets_exist_locally() {
    let vendor = repo_root().join(VENDOR);
    let pattern = re(r"url\(([^)]+)\)");
    let mut sheets = 0;
    for rel in files::walk(&vendor).unwrap() {
        if rel.extension().is_none_or(|ext| ext != "css") {
            continue;
        }
        sheets += 1;
        let css = vendor.join(rel);
        // A sheet can have no url() at all, as flatpickr does today.
        for cap in pattern.captures_iter(&read(&css)) {
            let target = cap[1].trim().trim_matches(['\'', '"']);
            if target.starts_with("data:") {
                continue;
            }
            local(target);
            let path = target.split(['?', '#']).next().unwrap();
            let file = if let Some(rel) = path.strip_prefix("/static/") {
                repo_root().join(STATIC).join(rel)
            } else {
                css.parent().unwrap().join(path)
            };
            static_file(&file);
        }
    }
    assert!(sheets > 0);
    assert!(!vendor.join("fontawesome").exists());
}

#[test]
fn service_worker_fetches_nothing_remote() {
    for literal in matches(r#"["'`]([^"'`\n]*)["'`]"#, &read("web/static/sw.js")) {
        if !literal.starts_with("data:") {
            local(&literal);
        }
    }
}

#[test]
fn vendor_manifest_records_every_file_with_matching_hash() {
    let record = re(r"^(\S+) -> ([0-9a-f]{64})\s+(\S+)(?:\s+\(.*\))?$");
    let mut recorded = BTreeMap::new();
    for line in read(MANIFEST).lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let [_, digest, rel] = record
            .captures(line)
            .unwrap_or_else(|| panic!("malformed manifest line: {line}"))
            .extract()
            .1;
        assert!(
            recorded.insert(rel.to_owned(), digest.to_owned()).is_none(),
            "duplicate entry: {rel}"
        );
    }
    assert!(!recorded.is_empty());
    let vendor = repo_root().join(VENDOR);
    let mut disk = BTreeMap::new();
    for rel in files::walk(&vendor).unwrap() {
        let path = vendor.join(&rel);
        if path.is_file() && path.file_name().unwrap() != "VENDOR-MANIFEST.txt" {
            disk.insert(
                files::slashed(&rel),
                files::sha256(&files::read(&path).unwrap()),
            );
        }
    }
    assert_eq!(recorded, disk);
}

#[test]
fn lottie_player_is_vendored_and_loaded_only_on_demand() {
    let url = one(r"const LOTTIE_SRC = '(/static/vendor/[^']+)'", &HTML);
    local(&url);
    let rel = url.strip_prefix("/static/vendor/").unwrap();
    assert!(repo_root().join(VENDOR).join(rel).is_file());
    assert!(
        re(&format!(
            r"(?m)^\S+ -> [0-9a-f]{{64}}\s+{}(?:\s|$)",
            regex::escape(rel)
        ))
        .is_match(&read(MANIFEST))
    );
    assert!(
        !asset_urls()
            .iter()
            .any(|url| url.to_lowercase().contains("lottie"))
    );
}
