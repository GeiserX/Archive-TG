// SPDX-License-Identifier: GPL-3.0-or-later
use ta_repo_tests::*;

const DOCKER: &str = "docs/getting-started/docker.md";
#[test]
fn readme_links_use_docs_site_not_relative_docs_paths() {
    let text = read("README.md");
    assert!(!re(r"\]\((docs/[^)]+)\)").is_match(&text));
    assert!(text.contains("https://geiserx.github.io/Archive-TG/"));
}

#[test]
fn readme_and_upgrading_link_the_last_9x_files() {
    for path in ["README.md", "docs/operations/upgrading.md"] {
        contains(
            &read(path),
            &["blob/v9.16.3/README.md", "blob/v9.16.3/docker-compose.yml"],
        );
    }
}

fn image(suffix: &str) -> String {
    let compose = read("docker-compose.yml");
    let name = format!("drumsergio/telegram-archive{suffix}:");
    let tag = one(&format!(r"(?m)^\s*image:\s*({name}\S+)"), &compose);
    assert_eq!(
        yaml(&compose)["services"][if suffix.is_empty() {
            "telegram-backup"
        } else {
            "telegram-viewer"
        }]["image"],
        tag
    );
    tag
}

#[test]
fn docker_removal_section_covers_data_env_and_images() {
    contains(
        section(&read(DOCKER), "## Removing the install"),
        &[
            "rm -rf data",
            ".env",
            "telegram.env",
            "docker image rm",
            &image(""),
            &image("-viewer"),
        ],
    );
}

#[test]
fn readme_demo_shows_cli_before_removing_volume() {
    let text = read("README.md");
    let s = section(&text, "## Quick start");
    let cli = "--entrypoint archive-tg";
    let rm = "docker volume rm \"$demo\"";
    before(s, cli, rm);
    contains(between(s, cli, rm), &[&image(""), "stats", "list-chats"]);
    either(
        &s.to_lowercase(),
        "same terminal",
        "terminal that created it",
    );
}

#[test]
fn docker_removal_removes_every_env_file_used_on_page() {
    let text = read(DOCKER);
    let rm = section(&text, "## Removing the install")
        .lines()
        .find(|l| l.trim().starts_with("rm -f "))
        .unwrap();
    for file in matches(r"--env-file\s+([^\s\\]+)", &text) {
        assert!(rm.contains(&file), "{file}");
    }
}

#[test]
fn no_text_names_an_image_that_does_not_exist() {
    let wrong = re(r"(?i)drumsergio/archive-tg|archive-tg(?:-viewer)?`? image|archive-tg-viewer");
    for name in tracked("*") {
        if name == "rust/tools/repo-tests/tests/docs_readme_docker.rs" {
            continue;
        }
        let path = repo_root().join(&name);
        if path.is_file() {
            let bytes = files::read(&path).unwrap();
            assert!(!wrong.is_match(&String::from_utf8_lossy(&bytes)), "{name}");
        }
    }
}
