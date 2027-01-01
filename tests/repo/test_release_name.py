"""Public names may change without moving an existing installation's data."""

import json
import re
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
PRODUCT = "Archive-TG"
REPOSITORY = "GeiserX/Archive-TG"
SITE = "https://geiserx.github.io/Archive-TG/"


def read(path):
    return (ROOT / path).read_text(encoding="utf-8")


def test_upgrade_guide_and_readme_name_the_previous_product_once():
    for path in ["README.md", "docs/operations/upgrading.md"]:
        assert read(path).count(PRODUCT + " (formerly Telegram Archive)") == 1


def test_documentation_publishing_and_package_links_agree():
    docs = tomllib.loads(read("zensical.toml"))["project"]
    assert docs["site_name"] == PRODUCT
    assert docs["site_url"] == SITE
    assert docs["repo_url"] == "https://github.com/" + REPOSITORY
    assert SITE in read("CITATION.cff")
    assert SITE in read(".github/ISSUE_TEMPLATE/config.yml")
    package = tomllib.loads(read("pyproject.toml"))["project"]
    assert package["name"] == "telegram-archive"
    assert package["urls"]["Repository"] == docs["repo_url"]
    # Both commands start the same program. The tests of ta-xtask check the built wheel.
    commands = re.findall(r"(archive-tg|telegram-archive) = ([\w.:]+)", read("rust/tools/xtask/src/wheel.rs"))
    assert dict(commands) == dict.fromkeys(["archive-tg", "telegram-archive"], "telegram_archive._binary:main")


def test_installed_viewer_keeps_identity_and_uses_new_label_in_every_locale():
    web = Path("web")
    manifest = json.loads(read(web / "static/manifest.json"))
    assert manifest["id"] == manifest["scope"] == manifest["start_url"] == "/"
    assert manifest["name"] == manifest["short_name"] == PRODUCT
    assert f"<title>{PRODUCT}</title>" in read(web / "templates/index.html")
    assert f"title: '{PRODUCT}'" in read(web / "static/sw.js")
    for locale in ("en", "es", "zh-hans", "zh-hant"):
        assert json.loads(read(web / f"static/i18n/{locale}.json"))[PRODUCT] == PRODUCT


def test_pypi_release_ships_the_program_and_the_archive_tg_wrapper():
    release = read(".github/workflows/release.yml")
    wheels = read(".github/workflows/wheels.yml")
    assert "pattern: wheel-*" in release and "check --all-targets dist/*.whl" in release
    assert "ta-xtask wheel wrapper --out dist" in wheels
    assert "name: wheel-archive-tg" in wheels
    assert "pip install telegram-archive==9.14.2" in wheels
    assert "pip install -U --find-links dist telegram-archive" in wheels
    assert "pip install --find-links dist archive-tg" in wheels
    assert set(re.findall(r"packages-dir: dist/([a-z-]+)", release)) == {"archive-tg", "telegram-archive"}
    for name in ("archive-tg", "telegram-archive"):
        dist = name.replace("-", "_")
        assert f"mv dist/{dist}-*.whl dist/{name}/" in release
    assert "startsWith(github.ref_name" not in release


def test_jobs_that_publish_a_release_run_no_code_of_ours():
    release = read(".github/workflows/release.yml")
    jobs = dict(re.findall(r"^  ([\w-]+):\n((?:(?:    .*)?\n)+)", release.split("\njobs:\n", 1)[1], re.M))
    assert set(jobs) == {"native", "wheels", "prepare-release", "release", "pypi"}
    assert {name for name, job in jobs.items() if ": write" in job} == {"release", "pypi"}
    for name in ("release", "pypi"):
        for tool in ("actions/checkout@", "cargo", "rustup", "ta-xtask", "python", "chmod"):
            assert tool not in jobs[name], f"{name} uses {tool}"
    for check in ("release-notes", "wheel gate", "wheel check --all-targets", "release-archives build"):
        assert f"ta-xtask {check}" in jobs["prepare-release"]
    assert "ta-xtask release-archives smoke" in jobs["prepare-release"]
    assert "needs: [native, wheels]" in jobs["prepare-release"]
    assert "needs: [prepare-release, wheels]" in jobs["release"]
    assert "needs: [release, wheels]" in jobs["pypi"]
    assert "sha256sum --check checksums.txt" in jobs["release"]


def test_dependabot_updates_every_cargo_workspace():
    cargo = read(".github/dependabot.yml").split("package-ecosystem: cargo\n", 1)[1].split("package-ecosystem:", 1)[0]
    locks = {f"/{path.parent.relative_to(ROOT).as_posix()}" for path in ROOT.glob("rust/**/Cargo.lock")}
    assert set(re.findall(r"^      - (/\S*)$", cargo, re.M)) == locks


def test_readme_and_upgrading_use_current_repository_links():
    for path in ("README.md", "docs/operations/upgrading.md"):
        assert "GeiserX/Telegram-Archive" not in read(path), f"{path} still links to GeiserX/Telegram-Archive"
