// SPDX-License-Identifier: GPL-3.0-or-later
use serde_json::{Value, json};
use std::collections::BTreeSet;
use ta_repo_tests::*;

fn compose() -> String {
    read("docker-compose.yml")
}

fn services() -> Value {
    yaml(&compose())["services"].take()
}

const EXAMPLES: [&str; 2] = [".env.example", "telegram.env.example"];
const SECRETS: [&str; 8] = [
    ".env",
    "telegram.env",
    "telegram.env.bak",
    "prod.env",
    "secrets/tg_api_hash",
    "deploy/telegram.env",
    "deploy/secrets/pg_password",
    "data/session/telegram_backup.session",
];

fn assignments(file: &str) -> Vec<(bool, String, String)> {
    let rows: Vec<_> = re(r"(?m)^(# ?)?([A-Z][A-Z0-9_]*)=(.*)$")
        .captures_iter(&read(file))
        .map(|c| (c.get(1).is_none(), c[2].to_owned(), c[3].to_owned()))
        .collect();
    assert!(!rows.is_empty(), "{file}");
    rows
}

fn login() -> regex::Regex {
    re(r"^(TELEGRAM_\w+|TG_ACCOUNT_\d+_\w+|SESSION_DIR)$")
}

fn telegram_names(env: &Value) -> Vec<&str> {
    let login = login();
    env.as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .filter(|s| login.is_match(s))
        .collect()
}

#[test]
fn images_are_the_release() {
    let text = compose();
    let services = services();
    for (role, suffix) in [(BACKUP, ""), (VIEWER, "-viewer")] {
        let image = format!("drumsergio/telegram-archive{suffix}:10.4.0");
        assert_eq!(services[role]["image"], image);
        let body = after(&text, &format!("\n  {role}:\n"));
        assert_eq!(
            body.lines().nth(1).unwrap().trim(),
            format!("image: {image}")
        );
    }
    let pins = matches(r"drumsergio/telegram-archive(?:-viewer)?:(\S+)", &text);
    assert!(pins.len() >= 3 && pins.iter().all(|tag| tag == "10.4.0"));
}

#[test]
fn images_choose_their_own_command() {
    let services = services();
    let services = services.as_object().unwrap();
    assert!(!services.is_empty());
    for (name, service) in services {
        assert!(service.get("command").is_none(), "{name}");
    }
}

#[test]
fn both_services_share_the_hardening() {
    let text = compose();
    let anchor = between(&text, "x-hardening: &hardening", "\nservices:");
    contains(
        anchor,
        &[
            "read_only: true",
            "- ALL",
            "no-new-privileges:true",
            "stop_grace_period: 90s",
            "max-size: \"10m\"",
        ],
    );
    let services = services();
    for role in [BACKUP, VIEWER] {
        assert!(after(&text, &format!("\n  {role}:\n")).starts_with("    <<: *hardening\n"));
        let s = &services[role];
        assert_eq!(s["read_only"], true);
        assert_eq!(s["cap_drop"], json!(["ALL"]));
        assert_eq!(s["security_opt"], json!(["no-new-privileges:true"]));
        assert!(s["tmpfs"].as_array().unwrap().contains(&json!("/tmp")));
    }
}

#[test]
fn only_the_backup_reads_telegram_env() {
    let s = services();
    assert_eq!(
        s[BACKUP]["env_file"],
        json!([{"path":".env","required":false},{"path":"telegram.env","required":false}])
    );
    assert!(s[VIEWER].get("env_file").is_none());
    excludes(&s[VIEWER].to_string(), &["telegram.env"]);
}

#[test]
fn compose_restates_no_settings() {
    let s = services();
    let backup = &s[BACKUP]["environment"];
    let viewer = &s[VIEWER]["environment"];
    let fixed = |env: &Value| {
        let mut env = env.clone();
        env.as_object_mut().unwrap().retain(|_, v| {
            !v.is_null()
                && !v.as_str().unwrap().is_empty()
                && !v.as_str().unwrap().starts_with("${")
        });
        env
    };
    assert_eq!(fixed(backup), json!({"BACKUP_PATH":"/data/backups"}));
    assert_eq!(backup["VIEWER_HOST"], "${VIEWER_HOST:-telegram-viewer}");
    assert_eq!(backup["VIEWER_PORT"], "${VIEWER_PORT:-8000}");
    assert_eq!(
        fixed(viewer),
        json!({"BACKUP_PATH":"/data/backups","VIEWER_HOST":"0.0.0.0","VIEWER_PORT":"8000","SESSION_DIR":"/tmp/session"})
    );
    assert!(telegram_names(backup).is_empty());
    assert_eq!(telegram_names(viewer), ["SESSION_DIR"]);
    for env in [backup, viewer] {
        assert!(env.get("DB_PATH").is_some());
    }
}

#[test]
fn push_destination_is_independent_of_viewer_bind() {
    for (host, port) in [("custom-viewer", "9000"), ("", "")] {
        let env = Project {
            dotenv: &format!("VIEWER_HOST={host}\nVIEWER_PORT={port}\n"),
            ..Default::default()
        }
        .render();
        assert_eq!(
            env[BACKUP]["VIEWER_HOST"],
            if host.is_empty() { VIEWER } else { host }
        );
        assert_eq!(
            env[BACKUP]["VIEWER_PORT"],
            if port.is_empty() { "8000" } else { port }
        );
        assert_eq!(env[VIEWER]["VIEWER_HOST"], "0.0.0.0");
        assert_eq!(env[VIEWER]["VIEWER_PORT"], "8000");
    }
}

#[test]
fn viewer_mounts_the_archive_only() {
    let s = services();
    let viewer = &s[VIEWER];
    assert_eq!(
        viewer["volumes"],
        json!([{"type":"bind","source":"./data/backups","target":"/data/backups","bind":{"create_host_path":false}}])
    );
    assert!(
        viewer["tmpfs"]
            .as_array()
            .unwrap()
            .contains(&json!("/data:mode=0755,uid=0,gid=0"))
    );
    assert_eq!(viewer["ports"], json!(["127.0.0.1:8000:8000"]));
}

#[test]
fn backup_keeps_the_whole_data_folder() {
    assert_eq!(services()[BACKUP]["volumes"], json!(["./data:/data"]));
    assert!(compose().contains("postgres_data:/var/lib/postgresql"));
}

#[test]
fn examples_split_telegram_settings_out() {
    let login = login();
    for (_, key, _) in assignments(EXAMPLES[0]) {
        assert!(!login.is_match(&key), "{key}");
    }
    for (_, key, _) in assignments(EXAMPLES[1]) {
        assert!(
            matches!(
                key.as_str(),
                "TRANSCRIPTION_API_KEY" | "EVENT_WEBHOOK_URL" | "EVENT_WEBHOOK_HEADERS"
            ) || login.is_match(&key),
            "{key}"
        );
    }
}

#[test]
fn env_example_restates_nothing() {
    let rows = assignments(EXAMPLES[0]);
    assert!(rows.len() > 100);
    assert!(rows.iter().all(|r| !r.0));
}

#[test]
fn telegram_example_sets_only_the_login() {
    let active: Vec<_> = assignments(EXAMPLES[1])
        .into_iter()
        .filter(|r| r.0)
        .map(|r| r.1)
        .collect();
    assert_eq!(
        active,
        ["TELEGRAM_API_ID", "TELEGRAM_API_HASH", "TELEGRAM_PHONE"]
    );
}

#[test]
fn examples_use_v10_names_once() {
    let mut seen = BTreeSet::new();
    for (_, key, _) in EXAMPLES.into_iter().flat_map(assignments) {
        assert!(
            !matches!(
                key.as_str(),
                "INCLUDE_CHAT_IDS"
                    | "EXCLUDE_CHAT_IDS"
                    | "INCLUDE_FOLDER_IDS"
                    | "DATABASE_PATH"
                    | "DATABASE_DIR"
                    | "LISTEN_ALBUMS"
                    | "AVATAR_REFRESH_HOURS"
                    | "MASS_OPERATION_BUFFER_DELAY"
                    | "ALEMBIC_CONFIG"
                    | "PYTHON_DOTENV_DISABLED"
                    | "TELEGRAM_PHONE_CODE_HASH"
                    | "SESSION_PATH"
                    | "SQLITE_PATH"
                    | "MEDIA_PATH"
                    | "BACKUP_PATH"
                    | "VIEWER_HOST"
                    | "VIEWER_PORT"
            ),
            "{key}"
        );
        assert!(seen.insert(key.clone()), "duplicate {key}");
    }
}

#[test]
fn no_value_keeps_an_inline_comment() {
    let comment = re(r"\s#");
    for (_, key, value) in EXAMPLES.into_iter().flat_map(assignments) {
        assert!(!comment.is_match(&value), "{key}");
    }
}

#[test]
fn synthetic_install_keeps_secrets_out_of_the_viewer() {
    let [dotenv, telegram] = EXAMPLES.map(|file| {
        assignments(file)
            .into_iter()
            .map(|(_, k, v)| format!("{k}={}\n", if v.is_empty() { "synthetic" } else { &v }))
            .collect::<String>()
    });
    let env = Project {
        dotenv: &dotenv,
        telegram: &telegram,
        ..Default::default()
    }
    .render();
    assert_eq!(telegram_names(&env[VIEWER]), ["SESSION_DIR"]);
    assert_eq!(env[VIEWER]["SESSION_DIR"], "/tmp/session");
    for key in [
        "TELEGRAM_API_ID",
        "TELEGRAM_API_HASH",
        "TELEGRAM_PHONE",
        "TELEGRAM_PROXY_PASSWORD",
        "TG_ACCOUNT_2_API_HASH_FILE",
        "GLOBAL_INCLUDE_CHAT_IDS",
    ] {
        assert!(
            env[BACKUP][key].is_string() && env[VIEWER].get(key).is_none(),
            "{key}"
        );
    }
    for key in ["VIEWER_PASSWORD", "DB_PATH"] {
        assert!(
            env[BACKUP][key].is_string() && env[VIEWER][key].is_string(),
            "{key}"
        );
    }
}

#[test]
fn a_single_9x_env_file_still_wires_both_containers() {
    let dotenv = r#"TELEGRAM_API_ID=12345678
TELEGRAM_API_HASH=synthetic-only
TELEGRAM_PHONE=+15550100001
BACKUP_PATH=/data/backups
TRANSCRIPTION_API_KEY=synthetic
EVENT_WEBHOOK_HEADERS=synthetic
TG_ACCOUNT_1_API_HASH_FILE=/fake
VIEWER_HOST=telegram-viewer
VIEWER_PORT=8000
GROUPS_INCLUDE_CHAT_IDS="-1001234567890
-1009876543210"
"#;
    let env = Project {
        dotenv,
        ..Default::default()
    }
    .render();
    assert_eq!(env[VIEWER]["VIEWER_HOST"], "0.0.0.0");
    assert_eq!(env[BACKUP]["VIEWER_HOST"], VIEWER);
    assert_eq!(
        env[BACKUP]["GROUPS_INCLUDE_CHAT_IDS"],
        "-1001234567890\n-1009876543210"
    );
    for key in [
        "TELEGRAM_API_HASH",
        "TG_ACCOUNT_1_API_HASH_FILE",
        "TRANSCRIPTION_API_KEY",
        "EVENT_WEBHOOK_HEADERS",
        "GROUPS_INCLUDE_CHAT_IDS",
    ] {
        assert!(
            env[BACKUP][key].is_string() && env[VIEWER].get(key).is_none(),
            "{key}"
        );
    }
}

// Last matching rule wins. Rules without a directory match any component.
fn ignored(rules: &str, path: &str) -> bool {
    let mut ignored = false;
    for line in rules
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.starts_with('#'))
    {
        let rule = line.trim_start_matches('!').trim_end_matches('/');
        let pattern = glob::Pattern::new(rule.strip_prefix("**/").unwrap_or(rule)).unwrap();
        let hit = if rule.contains('/') && !rule.starts_with("**/") {
            pattern.matches(path)
                || path
                    .match_indices('/')
                    .any(|(i, _)| pattern.matches(&path[..i]))
        } else {
            path.split('/').any(|part| pattern.matches(part))
        };
        if hit {
            ignored = !line.starts_with('!');
        }
    }
    ignored
}

#[test]
fn git_never_tracks_real_env_files() {
    let rules = read(".gitignore");
    for path in SECRETS.into_iter().chain([".worktrees/ai-task/file.txt"]) {
        assert!(ignored(&rules, path), "{path}");
    }
    for path in EXAMPLES {
        assert!(!ignored(&rules, path), "{path}");
    }
}

fn check_context(rules: &str) {
    for path in SECRETS.into_iter().chain([
        ".beads/issues.jsonl",
        ".worktrees/ai-task/file.txt",
        ".omc/state.json",
        ".venv/bin/python",
        ".venv-docs/bin/python",
    ]) {
        assert!(ignored(rules, path), "{path}");
    }
    for path in [
        "rust/Cargo.toml",
        "rust/crates/ta-config/src/lib.rs",
        "web/static/app.js",
    ] {
        assert!(!ignored(rules, path), "{path}");
    }
}

#[test]
fn build_contexts_never_receive_env_files() {
    check_context(&read(".dockerignore"));
}

#[test]
fn per_dockerfile_ignores_mirror_the_root() {
    let root = read(".dockerignore");
    // Without a Dockerfile-specific override the builder uses the root rules.
    let dockerfiles = tracked("*Dockerfile*");
    assert!(dockerfiles.iter().any(|file| file == "Dockerfile"));
    for file in dockerfiles.iter().filter(|p| !p.ends_with(".dockerignore")) {
        assert!(repo_root().join(file).is_file(), "{file}");
        let rules = repo_root().join(format!("{file}.dockerignore"));
        let effective = if rules.try_exists().unwrap() {
            read(rules)
        } else {
            root.clone()
        };
        assert_eq!(effective, root, "{file}");
        check_context(&effective);
    }
    for entry in std::fs::read_dir(repo_root().join("rust/docker")).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|e| e == "dockerignore") {
            assert_eq!(read(path), root);
        }
    }
}

#[test]
fn matcher_can_fail() {
    assert!(!ignored(".env\n**/.env\n**/.env.*\n", "telegram.env"));
    assert!(ignored("*.env\n", "deploy/telegram.env"));
    assert!(!ignored("*.env\n!telegram.env\n", "telegram.env"));
}
