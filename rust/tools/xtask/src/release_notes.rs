// SPDX-License-Identifier: GPL-3.0-or-later
//! Extract exactly one release entry, check its opening upgrade link and make every link absolute.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::sync::LazyLock;

use anyhow::{Context, Result, bail};
use regex::Regex;
use serde_json::Value;

use crate::files::{self, read_text, repo_root};

const SITE: &str = "https://geiserx.github.io/Archive-TG/";
const REPOSITORY: &str = "https://github.com/GeiserX/Archive-TG";

/// Code comes first, so that a link inside it stays as it is.
static LINK: LazyLock<fancy_regex::Regex> = LazyLock::new(|| {
    let fence = r"^[ ]{0,3}(?P<fence>`{3,}|~{3,})[^`\n]*\n.*?^[ ]{0,3}(?P=fence)[ \t]*$";
    let ticks = r"(?<!`)(?P<ticks>`+)(?!`)(?:(?!\n\s*(?:\n|[-*][ ])).)+?(?<!`)(?P=ticks)(?!`)";
    let start = r"(?P<start>\]\(\s*|^[ ]{0,3}\[[^\]\n]+\]:\s*)";
    let link = r"(?!<?[a-zA-Z][a-zA-Z0-9+.-]*:)(?P<link>[^)\s]+)";
    fancy_regex::RegexBuilder::new(&format!("(?ms){fence}|{ticks}|{start}{link}"))
        .backtrack_limit(100_000_000)
        .build()
        .expect("a valid pattern")
});

/// Every page in the site's navigation, which nests lists and tables.
fn site_pages(nav: &Value, pages: &mut BTreeSet<String>) {
    match nav {
        Value::String(page) => {
            pages.insert(page.clone());
        }
        Value::Array(items) => items.iter().for_each(|item| site_pages(item, pages)),
        Value::Object(table) => table.values().for_each(|item| site_pages(item, pages)),
        _ => {}
    }
}

/// `path` below `folder` without "." and ".." parts. An absolute path replaces `folder`.
fn normal(folder: &str, path: &str) -> String {
    let (top, joined) = match path.strip_prefix('/') {
        Some(path) => ("/", path.to_owned()),
        None => ("", format!("{folder}/{path}")),
    };
    let mut parts: Vec<&str> = Vec::new();
    for part in joined.split('/') {
        match part {
            "" | "." => {}
            ".." if parts.last().is_some_and(|last| *last != "..") => {
                parts.pop();
            }
            ".." if !top.is_empty() => {}
            part => parts.push(part),
        }
    }
    format!("{top}{}", parts.join("/"))
}

/// The changelog links are relative to docs/, and a release page resolves none of them.
///
/// A page of the documentation site links there, because many of its anchors exist only
/// there. Any other file links to its copy at the release tag.
fn absolute_links(text: &str, tag: &str, root: &Path) -> Result<String> {
    let mut pages = BTreeSet::new();
    let site = files::read_toml(&root.join("zensical.toml"))?;
    site_pages(&site["project"]["nav"], &mut pages);

    let mut out = String::new();
    let mut end = 0;
    for found in LINK.captures_iter(text) {
        let found = found?;
        let (Some(start), Some(given)) = (found.name("start"), found.name("link")) else {
            continue; // Code: copied with the text before the next link.
        };
        let link = given.as_str();
        let link = link.strip_prefix('<').unwrap_or(link);
        let link = link.strip_suffix('>').unwrap_or(link);
        let (path, rest) = link.split_at(link.find(['?', '#']).unwrap_or(link.len()));
        let path = normal(
            "docs",
            if path.is_empty() {
                "CHANGELOG.md"
            } else {
                path
            },
        );
        if path.starts_with("../") || path.starts_with('/') || !root.join(&path).is_file() {
            bail!(
                "the release notes link to {}, which is not in the repository",
                given.as_str()
            );
        }
        let page = path
            .strip_prefix("docs/")
            .filter(|page| pages.contains(*page));
        let url = match page {
            Some(page) => {
                let page = page.strip_suffix(".md").unwrap_or(page);
                // Only a page named index loses its name.
                let folder = page.strip_suffix("index").unwrap_or(page);
                if folder.is_empty() || (folder != page && folder.ends_with('/')) {
                    format!("{SITE}{folder}")
                } else {
                    format!("{SITE}{page}/")
                }
            }
            None => format!("{REPOSITORY}/blob/{tag}/{path}"),
        };
        out.push_str(&text[end..start.end()]);
        out.push_str(&url);
        out.push_str(rest);
        end = given.end();
    }
    out.push_str(&text[end..]);
    Ok(out)
}

/// The package version, if the tag names it or one of its release candidates.
pub fn check_tag(tag: &str, root: &Path) -> Result<String> {
    let data = files::read_toml(&root.join("pyproject.toml"))?;
    let version = data["project"]["version"]
        .as_str()
        .context("pyproject.toml has no project.version")?;
    let allowed = format!(r"^v{}(?:-rc\.[1-9][0-9]*)?$", regex::escape(version));
    if !Regex::new(&allowed)?.is_match(tag) {
        bail!("release tag must match the package version or its numbered release candidate");
    }
    Ok(version.to_owned())
}

fn notes(tag: &str, root: &Path) -> Result<String> {
    let version = check_tag(tag, root)?;
    let log = format!("\n{}", read_text(&root.join("docs/CHANGELOG.md"))?);
    let mut entries = log.split("\n## ").skip(1).filter_map(|section| {
        let (title, body) = section.split_once('\n').unwrap_or((section, ""));
        (title.split(' ').next() == Some(&format!("[{version}]"))).then_some(body)
    });
    let (Some(body), None) = (entries.next(), entries.next()) else {
        bail!("expected one changelog entry for {version}");
    };
    let body = body.trim();
    if version == "10.0.0" {
        let link = "[Upgrade to 10.0](operations/upgrading.md#upgrading-to-100)";
        let guide = read_text(&root.join("docs/operations/upgrading.md"))?;
        if !body.starts_with(link) || !guide.contains("## Upgrading to 10.0\n") {
            bail!("the first line must link to the v10 upgrade section");
        }
    }
    if body.is_empty() {
        bail!("release notes cannot be empty");
    }
    Ok(absolute_links(body, tag, root)? + "\n")
}

pub fn main(tag: &str, out: &Path) -> Result<()> {
    let notes = notes(tag, &repo_root())?;
    fs::write(out, notes).with_context(|| format!("cannot write {}", out.display()))
}

#[cfg(test)]
mod tests;
