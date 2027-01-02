// SPDX-License-Identifier: GPL-3.0-or-later

use tempfile::TempDir;

use super::*;
use crate::wheel::tests::refused;

const PAGES: &str = "https://geiserx.github.io/Archive-TG/";
const ENTRY: &str = "## [10.0.0]\n\n[Upgrade to 10.0](operations/upgrading.md#upgrading-to-100)\n\n\
                     ### Changed\n\nNew feature.\n";

/// The links of `text` as the release of this checkout would show them.
fn links(text: &str) -> Result<String> {
    absolute_links(text, "v10.0.1", &repo_root())
}

#[test]
fn both_pypi_uploads_can_resume_and_the_real_package_goes_first() {
    let workflow = read_text(&repo_root().join(".github/workflows/release.yml")).unwrap();
    let uploads = workflow
        .split("\n      - ")
        .filter(|step| step.contains("uses: pypa/gh-action-pypi-publish@"));
    let uploads: Vec<Vec<_>> = uploads.map(|step| step.lines().collect()).collect();
    assert_eq!(uploads.len(), 2);
    for (step, project) in uploads.iter().zip(["telegram-archive", "archive-tg"]) {
        let folder = format!("          packages-dir: dist/{project}");
        assert!(step.contains(&&*folder), "{project}");
        assert!(step.contains(&"          skip-existing: true"), "{project}");
    }
}

/// A checkout with one release, its upgrade page and the navigation of the real site.
struct Checkout(TempDir);

impl Checkout {
    fn new() -> Self {
        let checkout = Self(tempfile::tempdir().unwrap());
        fs::create_dir_all(checkout.root().join("docs/operations")).unwrap();
        checkout.write("pyproject.toml", "[project]\nversion = \"10.0.0\"\n");
        checkout.write("docs/operations/upgrading.md", "## Upgrading to 10.0\n");
        let site = read_text(&repo_root().join("zensical.toml")).unwrap();
        checkout.write("zensical.toml", &site);
        checkout.write(
            "docs/CHANGELOG.md",
            &format!("## [Unreleased]\n\nFuture work.\n{ENTRY}## [9.14.2]\n\nOld release.\n"),
        );
        checkout
    }

    fn root(&self) -> &Path {
        self.0.path()
    }

    fn write(&self, name: &str, text: &str) {
        fs::write(self.root().join(name), text).unwrap();
    }
}

#[test]
fn only_one_release_and_the_correct_link() {
    let checkout = Checkout::new();
    let expected = format!(
        "[Upgrade to 10.0]({PAGES}operations/upgrading/#upgrading-to-100)\n\n\
         ### Changed\n\nNew feature.\n"
    );
    for tag in ["v10.0.0", "v10.0.0-rc.1"] {
        assert_eq!(notes(tag, checkout.root()).unwrap(), expected);
    }
    // A checkout with CRLF line ends gives the same notes.
    let log = checkout.root().join("docs/CHANGELOG.md");
    let text = fs::read_to_string(&log).unwrap().replace('\n', "\r\n");
    fs::write(&log, text).unwrap();
    assert_eq!(notes("v10.0.0", checkout.root()).unwrap(), expected);
}

#[test]
fn every_link_is_absolute() {
    let site = |page: &str| format!("{PAGES}{page}");
    let file = |path: &str| format!("https://github.com/GeiserX/Archive-TG/blob/v10.0.1/{path}");
    for (link, url) in [
        // Site pages, because "#unraid-100" is an anchor only there.
        (
            "operations/upgrading.md#unraid-100",
            site("operations/upgrading/#unraid-100"),
        ),
        ("viewer/themes.md", site("viewer/themes/")),
        ("roadmap/index.md", site("roadmap/")),
        ("index.md", site("")),
        // Files that the site does not publish.
        ("VIEWER-THEMES.md", file("docs/VIEWER-THEMES.md")),
        ("../docker-compose.yml", file("docker-compose.yml")),
        (
            "<operations/upgrading.md#x>",
            site("operations/upgrading/#x"),
        ),
        (
            "operations/upgrading.md?x=1#y",
            site("operations/upgrading/?x=1#y"),
        ),
        ("<https://example.org>", "<https://example.org>".into()),
        ("#9162", file("docs/CHANGELOG.md#9162")),
        (
            "https://example.org/a.md",
            "https://example.org/a.md".into(),
        ),
        ("mailto:a@example.org", "mailto:a@example.org".into()),
        ("HTTPS://example.org", "HTTPS://example.org".into()),
    ] {
        assert_eq!(
            links(&format!("One [a]({link}), two [b]({link}).")).unwrap(),
            format!("One [a]({url}), two [b]({url})."),
            "{link}"
        );
    }
}

#[test]
fn a_reference_link_is_absolute() {
    assert_eq!(
        links("See [it][up].\n\n[up]: operations/upgrading.md#x\n").unwrap(),
        format!("See [it][up].\n\n[up]: {PAGES}operations/upgrading/#x\n")
    );
}

#[test]
fn code_stays_as_it_is() {
    for code in [
        "`handlers[0](event)`",
        "``a ` [b](c.md)``",
        "```sh\n[a](b.md)\n```",
        "~~~\n[a]: b.md\n~~~",
        "```a```",
    ] {
        assert_eq!(
            links(&format!("{code}\n[a](viewer/themes.md)")).unwrap(),
            format!("{code}\n[a]({PAGES}viewer/themes/)")
        );
    }
    // A lone backtick does not hide the links of the next paragraph or list item.
    for gap in ["\n\n", "\n- "] {
        refused(
            links(&format!("- A ` here.{gap}[a](no.md) and ` there.")),
            "no.md",
        );
    }
    // Triple backticks inside a line do not open a block.
    refused(links("```a```\n[a](no.md)\n```sh\nb\n```"), "no.md");
}

#[test]
fn a_space_before_the_address_does_not_hide_a_link() {
    for text in ["[a]( no.md)", "[a](\nno.md)", "[a]:\n  no.md"] {
        refused(links(text), "no.md");
    }
}

#[test]
fn only_a_page_named_index_loses_its_name() {
    let checkout = Checkout::new();
    checkout.write(
        "zensical.toml",
        "[project]\nnav = [{ A = [\"search-index.md\"] }]\n",
    );
    checkout.write("docs/search-index.md", "x");
    assert_eq!(
        absolute_links("[a](search-index.md)", "v10.0.0", checkout.root()).unwrap(),
        format!("[a]({PAGES}search-index/)")
    );
}

#[test]
fn refuse_a_link_to_a_missing_file() {
    for link in [
        "operations/no-such-page.md",
        "../../outside.md",
        "/etc/hosts",
        "a>b>c",
    ] {
        refused(links(&format!("[a]({link})")), link);
    }
}

#[test]
fn the_committed_changelog_has_only_links_that_resolve() {
    let log = read_text(&repo_root().join("docs/CHANGELOG.md")).unwrap();
    assert!(log.contains("](operations/upgrading.md"));
    let resolved = links(&log).unwrap();
    let starts = resolved
        .match_indices("](")
        .map(|(at, _)| &resolved[at + 2..]);
    let relative = |rest: &&str| !rest.starts_with("http://") && !rest.starts_with("https://");
    let left: Vec<_> = starts
        .filter(relative)
        .map(|rest| rest.lines().next())
        .collect();
    assert_eq!(left, [None; 0]);
}

#[test]
fn refuse_mismatches() {
    let checkout = Checkout::new();
    let root = checkout.root();
    for tag in [
        "10.0.0",
        "v10.0.1",
        "v10.0.0-rc.0",
        "v10.0.0-rc",
        "v10.0.0\n",
    ] {
        refused(notes(tag, root), "must match the package version");
    }
    let preface = ENTRY.replace("[Upgrade", "Preface\n[Upgrade");
    for log in ["", &ENTRY.repeat(2), &preface] {
        checkout.write("docs/CHANGELOG.md", log);
        assert!(notes("v10.0.0", root).is_err(), "{log}");
    }
    checkout.write("docs/CHANGELOG.md", ENTRY);
    notes("v10.0.0", root).unwrap();
    checkout.write("docs/operations/upgrading.md", "## Upgrading to 9.0\n");
    assert!(notes("v10.0.0", root).is_err());
}
