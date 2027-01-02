// SPDX-License-Identifier: GPL-3.0-or-later
use serde_json::{Value, json};
use std::collections::BTreeSet;
use ta_repo_tests::*;

const DOCS: [&str; 2] = ["README.md", "docs/operations/upgrading.md"];
#[test]
fn upgrade_guide_and_readme_name_the_previous_product_once() {
    for path in DOCS {
        assert_eq!(
            read(path)
                .matches("Archive-TG (formerly Telegram Archive)")
                .count(),
            1,
            "{path}"
        );
    }
}

#[test]
fn documentation_publishing_and_package_links_agree() {
    let root = repo_root();
    let docs = &files::read_toml(&root.join("zensical.toml")).unwrap()["project"];
    let site = "https://geiserx.github.io/Archive-TG/";
    assert_eq!(docs["site_name"], "Archive-TG");
    assert_eq!(docs["site_url"], site);
    assert_eq!(docs["repo_url"], "https://github.com/GeiserX/Archive-TG");
    for path in ["CITATION.cff", ".github/ISSUE_TEMPLATE/config.yml"] {
        assert!(read(path).contains(site));
    }
    let package = &files::read_toml(&root.join("pyproject.toml")).unwrap()["project"];
    assert_eq!(package["name"], "telegram-archive");
    assert_eq!(package["urls"]["Repository"], docs["repo_url"]);
    let wheel = read("rust/tools/xtask/src/wheel.rs");
    let names: BTreeSet<_> = re(r"(archive-tg|telegram-archive) = ([\w.:]+)")
        .captures_iter(&wheel)
        .map(|c| {
            assert_eq!(&c[2], "telegram_archive._binary:main");
            c[1].to_string()
        })
        .collect();
    assert_eq!(
        names,
        BTreeSet::from(["archive-tg".into(), "telegram-archive".into()])
    );
}

#[test]
fn installed_viewer_keeps_identity_and_uses_new_label_in_every_locale() {
    let manifest: Value = serde_json::from_str(&read("web/static/manifest.json")).unwrap();
    for key in ["id", "scope", "start_url"] {
        assert_eq!(manifest[key], "/");
    }
    for key in ["name", "short_name"] {
        assert_eq!(manifest[key], "Archive-TG");
    }
    assert!(read("web/templates/index.html").contains("<title>Archive-TG</title>"));
    assert!(read("web/static/sw.js").contains("title: 'Archive-TG'"));
    for locale in ["en", "es", "zh-hans", "zh-hant"] {
        let translations: Value =
            serde_json::from_str(&read(format!("web/static/i18n/{locale}.json"))).unwrap();
        assert_eq!(translations["Archive-TG"], "Archive-TG");
    }
}

#[test]
fn pypi_release_ships_the_program_and_the_archive_tg_wrapper() {
    let release = workflow("release");
    let wheels = workflow("wheels");
    contains(
        &release,
        &["pattern: wheel-*", "check --all-targets dist/*.whl"],
    );
    contains(
        &wheels,
        &[
            "ta-xtask wheel wrapper --out dist",
            "name: wheel-archive-tg",
            "pip install telegram-archive==9.14.2",
            "pip install -U --find-links dist telegram-archive",
            "pip install --find-links dist archive-tg",
        ],
    );
    let packages = matches("packages-dir: dist/([a-z-]+)", &release);
    assert_eq!(
        packages.into_iter().collect::<BTreeSet<_>>(),
        BTreeSet::from(["archive-tg".into(), "telegram-archive".into()])
    );
    for name in ["archive-tg", "telegram-archive"] {
        let dist = name.replace('-', "_");
        assert!(release.contains(&format!("mv dist/{dist}-*.whl dist/{name}/")));
    }
    excludes(&release, &["startsWith(github.ref_name"]);
}

#[test]
fn jobs_that_publish_a_release_run_no_code_of_ours() {
    let release = workflow("release");
    let doc = yaml(&release);
    let jobs = doc["jobs"].as_object().unwrap();
    assert_eq!(
        jobs.keys().map(String::as_str).collect::<BTreeSet<_>>(),
        BTreeSet::from(["native", "wheels", "prepare-release", "release", "pypi"])
    );
    assert_eq!(doc["permissions"], json!({"contents":"read"}));
    for (name, job) in jobs {
        let write = job["permissions"] == "write-all"
            || job["permissions"]
                .as_object()
                .is_some_and(|m| m.values().any(|v| v == "write"));
        assert_eq!(write, matches!(name.as_str(), "release" | "pypi"));
        if write {
            excludes(
                &job.to_string(),
                &[
                    "actions/checkout@",
                    "cargo",
                    "rustup",
                    "ta-xtask",
                    "ta-repo-tests",
                    "python",
                    "chmod",
                ],
            );
        }
    }
    let prepare = jobs["prepare-release"].to_string();
    for check in [
        "release-notes",
        "wheel gate",
        "wheel check --all-targets",
        "release-archives build",
        "release-archives smoke",
    ] {
        assert!(prepare.contains(&format!("ta-xtask {check}")));
    }
    for (name, first) in [
        ("prepare-release", "native"),
        ("release", "prepare-release"),
        ("pypi", "release"),
    ] {
        assert_eq!(jobs[name]["needs"], json!([first, "wheels"]));
    }
    assert!(
        jobs["release"]
            .to_string()
            .contains("sha256sum --check checksums.txt")
    );
}

#[test]
fn dependabot_updates_every_cargo_workspace() {
    let config = yaml(&read(".github/dependabot.yml"));
    let cargo = config["updates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["package-ecosystem"] == "cargo")
        .unwrap();
    let dirs: BTreeSet<_> = cargo["directories"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_owned())
        .collect();
    let locks: BTreeSet<_> = files::walk(&repo_root().join("rust"))
        .unwrap()
        .into_iter()
        .filter(|p| p.ends_with("Cargo.lock"))
        .map(|p| {
            format!("/rust/{}", files::slashed(p.parent().unwrap()))
                .trim_end_matches('/')
                .to_owned()
        })
        .collect();
    assert!(!locks.is_empty());
    assert_eq!(dirs, locks);
}

#[test]
fn readme_and_upgrading_use_current_repository_links() {
    for path in DOCS {
        excludes(&read(path), &["GeiserX/Telegram-Archive"]);
    }
}
