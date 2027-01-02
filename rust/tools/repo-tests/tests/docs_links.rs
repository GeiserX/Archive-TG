// SPDX-License-Identifier: GPL-3.0-or-later
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use ta_repo_tests::*;
use ta_xtask::url::unquote;

/// Both steps together fold cases that lowercase alone keeps apart, such as ß and SS.
fn normalize(label: &str) -> String {
    label
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_uppercase()
        .to_lowercase()
}

fn without_fences(text: &str) -> (String, bool) {
    let prefix = re(r"^(?:[ \t]*>[ \t]*|[ \t]*(?:[-*+]|\d+[.)])[ \t]+|[ \t])*");
    let mut fence = None;
    let mut kept = String::new();
    for line in text.lines() {
        let rest = &line[prefix.find(line).unwrap().end()..];
        if let Some((ch, len)) = fence {
            let marker = rest.trim_end_matches([' ', '\t']);
            if marker.len() >= len && marker.trim_matches(ch).is_empty() {
                fence = None;
            }
            continue;
        }
        if let Some(ch @ ('`' | '~')) = rest.chars().next() {
            let info = rest.trim_start_matches(ch);
            let len = rest.len() - info.len();
            if len >= 3 && (ch != '`' || !info.contains('`')) {
                fence = Some((ch, len));
                continue;
            }
        }
        kept.push_str(line);
        kept.push('\n');
    }
    (kept, fence.is_some())
}

fn without_code(text: &str) -> String {
    let runs: Vec<_> = re("`+").find_iter(text).collect();
    let mut body = String::new();
    let mut start = 0;
    for (i, open) in runs.iter().enumerate() {
        if open.start() < start {
            continue;
        }
        if let Some(close) = runs[i + 1..].iter().find(|r| r.len() == open.len()) {
            body.push_str(&text[start..open.start()]);
            body.push(' ');
            start = close.end();
        }
    }
    body.push_str(&text[start..]);
    body
}

fn issues(dir: &Path, text: &str) -> Vec<String> {
    let mut broken = Vec::new();
    let (prose, unclosed) = without_fences(text);
    if unclosed {
        broken.push("unclosed code fence".into());
    }
    let mut definitions = BTreeMap::new();
    let def = re(r"^[ \t]{0,3}\[([^\]]+)\]:[ \t]*(?:<([^>\n]+)>|([^\s]+))");
    let mut body = String::new();
    for line in prose.lines() {
        if let Some(c) = def.captures(line) {
            definitions
                .entry(normalize(&c[1]))
                .or_insert_with(|| c.get(2).or_else(|| c.get(3)).unwrap().as_str().to_owned());
        } else {
            body.push_str(line);
            body.push('\n');
        }
    }
    let scheme = re(r"^[A-Za-z][A-Za-z0-9+.-]*:");
    let mut check = |raw: &str| {
        let raw = raw.trim_matches(['<', '>']);
        let path = raw.split(['#', '?']).next().unwrap();
        if !path.is_empty()
            && !path.starts_with('/')
            && !scheme.is_match(path)
            && !dir.join(unquote(path)).exists()
        {
            broken.push(raw.to_string());
        }
    };
    let body = without_code(&body);
    let inline = re(r"\[[^\]]*\]\((?:<([^>\n]+)>|([^)\s]+))(?:\s+[^)]*)?\)");
    let rest = inline.replace_all(&body, |c: &regex::Captures| {
        check(c.get(1).or_else(|| c.get(2)).unwrap().as_str());
        " "
    });
    let mut used = BTreeSet::new();
    let full = re(r"\[([^\]]+)\]\[([^\]]*)\]");
    let rest = full.replace_all(&rest, |c: &regex::Captures| {
        used.insert(normalize(if c[2].is_empty() { &c[1] } else { &c[2] }));
        " "
    });
    for c in re(r"\[([^\]]+)\]").captures_iter(&rest) {
        used.insert(normalize(&c[1]));
    }
    for key in used {
        if let Some(target) = definitions.get(&key) {
            check(target);
        }
    }
    broken.sort();
    broken
}

#[test]
fn tracked_markdown_relative_links_exist() {
    for name in tracked("*.md") {
        let path = repo_root().join(&name);
        let expected = if name == "docs/rust-rewrite/tidy-repo-report.md" {
            // These two links record the wheel builders removed after the report.
            vec![
                "../../rust/packaging/tests/test_wheel.py",
                "../../rust/packaging/wheel.py",
            ]
        } else {
            vec![]
        };
        assert_eq!(
            issues(path.parent().unwrap(), &read(&path)),
            expected,
            "{name}"
        );
    }
}

fn sample(text: &str, expected: &[&str]) {
    let dir = tempfile::tempdir().unwrap();
    for name in ["exists.md", "my doc.md", "a#b.md"] {
        std::fs::write(dir.path().join(name), "ok").unwrap();
    }
    assert_eq!(issues(dir.path(), text), expected);
}

#[test]
fn broken_relative_link_is_caught() {
    sample(
        "See [missing](does/not/exist.md#section), [anchor](#local), [ext](https://example.com), [mail](mailto:a@example.com), and [phone](tel:+1234567890).",
        &["does/not/exist.md#section"],
    );
}

#[test]
fn four_backtick_fence_hides_inner_triple_backticks() {
    sample(
        "````markdown\n```\n[inside-four](missing-inside.md)\n```\n````\n[outside](missing-outside.md)\n",
        &["missing-outside.md"],
    );
}

#[test]
fn tilde_fence_hides_inner_backticks() {
    sample(
        "~~~~markdown\n```\n~~~\n[inside-tilde](missing-inside.md)\n```\n~~~~\n[outside](missing-outside.md)\n",
        &["missing-outside.md"],
    );
}

#[test]
fn used_and_unused_reference_links() {
    sample(
        "See [good][Good   Ref], [bad][Bad Ref], and [not a ref][undefined].\n\n[good ref]: exists.md\n[good ref]: ignored-duplicate.md\n[bad ref]: missing-ref.md\n[unused ref]: also-missing.md\n",
        &["missing-ref.md"],
    );
}

#[test]
fn short_and_collapsed_reference_links() {
    sample(
        "See [Short Ref] and [Collapsed Ref][].\n\n[short ref]: missing-short.md\n[collapsed ref]: missing-collapsed.md\n",
        &["missing-collapsed.md", "missing-short.md"],
    );
}

#[test]
fn reference_labels_match_in_any_case() {
    sample(
        "See [STRASSE] and [ΣΑΣ].\n\n[Straße]: missing-street.md\n[σας]: missing-greek.md\n",
        &["missing-greek.md", "missing-street.md"],
    );
}

#[test]
fn percent_encoded_relative_paths() {
    sample(
        "See [ok](my%20doc.md#sec), [hash](a%23b.md#top), and [bad](no%20such%20file.md).\n",
        &["no%20such%20file.md"],
    );
}

#[test]
fn unclosed_fence_is_reported() {
    sample("```python\nx = 1\n", &["unclosed code fence"]);
}

#[test]
fn double_backtick_inline_code_hides_link() {
    sample(
        "Ignore ``[inline `code`](missing-inline.md)`` and catch [real](missing-real.md).\n",
        &["missing-real.md"],
    );
}
