// SPDX-License-Identifier: GPL-3.0-or-later
//! Render 9.x and 10.x settings with Docker Compose. No services are started.

use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use ta_repo_tests::*;

type Settings = BTreeMap<String, String>;
type Services = Map<String, Value>;
const DB: &[(&str, &str)] = &[
    ("DB_TYPE", "sqlite"),
    ("DB_PATH", "/data/backups/telegram_backup.db"),
    ("POSTGRES_HOST", "postgres"),
    ("POSTGRES_PORT", "5432"),
    ("POSTGRES_DB", "telegram_backup"),
    ("POSTGRES_USER", "telegram"),
];

const DEFAULTS: &[(&str, &str)] = &[
    ("ALLOW_ANONYMOUS_VIEWER", "false"),
    ("AUTH_PROXY_DEFAULT_ACCESS", "none"),
    ("AUTH_SESSION_DAYS", "30"),
    ("CORS_ORIGINS", "*"),
    ("LOG_LEVEL", "INFO"),
    ("PUSH_NOTIFICATIONS", "basic"),
    ("SHOW_STATS", "true"),
    ("TRANSCRIPTION_ASK_MAX_OPEN", "50"),
    ("TRANSCRIPTION_ASK_RATE_LIMIT", "30"),
    ("TRANSCRIPTION_ENABLED", "true"),
    ("TRUST_PROXY_HEADERS", "false"),
    ("VAPID_CONTACT", "mailto:admin@example.com"),
    ("VIEWER_TIMEZONE", "Europe/Madrid"),
];

const SHARED_9X: &[&str] = &[
    "DATABASE_URL",
    "DB_PATH",
    "DB_TYPE",
    "INTERNAL_PUSH_SECRET",
    "LOG_LEVEL",
    "POSTGRES_DB",
    "POSTGRES_HOST",
    "POSTGRES_PASSWORD",
    "POSTGRES_PORT",
    "POSTGRES_USER",
    "TRANSCRIPTION_ENABLED",
    "TRANSCRIPTION_URL",
];

const BACKUP_9X: &[&str] = &[
    "BATCH_SIZE",
    "CHANNELS_EXCLUDE_CHAT_IDS",
    "CHANNELS_INCLUDE_CHAT_IDS",
    "CHAT_IDS",
    "CHAT_TYPES",
    "CHECKPOINT_INTERVAL",
    "DELETION_MODE",
    "DOWNLOAD_CHAT_DESCRIPTION",
    "DOWNLOAD_MEDIA",
    "ENABLE_LISTENER",
    "EVENT_WEBHOOK_ENABLED",
    "GLOBAL_EXCLUDE_CHAT_IDS",
    "GLOBAL_INCLUDE_CHAT_IDS",
    "GROUPS_EXCLUDE_CHAT_IDS",
    "GROUPS_INCLUDE_CHAT_IDS",
    "LOG_CHAT_TITLES",
    "MAX_MEDIA_SIZE_MB",
    "PRIVATE_EXCLUDE_CHAT_IDS",
    "PRIVATE_INCLUDE_CHAT_IDS",
    "SCHEDULE",
    "SESSION_NAME",
    "SKIP_TOPIC_IDS",
    "SYNC_DELETIONS_EDITS",
    "SYNC_DELETIONS_EDITS_DAYS",
    "SYNC_DELETIONS_EDITS_OLDER_PER_RUN",
    "TELEGRAM_API_HASH",
    "TELEGRAM_API_ID",
    "TELEGRAM_PHONE",
    "TELEGRAM_PROXY_ADDR",
    "TELEGRAM_PROXY_PASSWORD",
    "TELEGRAM_PROXY_PORT",
    "TELEGRAM_PROXY_RDNS",
    "TELEGRAM_PROXY_SECRET",
    "TELEGRAM_PROXY_TYPE",
    "TELEGRAM_PROXY_USERNAME",
    "VERIFY_MEDIA",
    "VIEWER_HOST",
    "VIEWER_PORT",
];

const VIEWER_9X: &[&str] = &[
    "ALLOW_ANONYMOUS_VIEWER",
    "AUTH_PROXY_ADMIN_USERS",
    "AUTH_PROXY_DEFAULT_ACCESS",
    "AUTH_PROXY_HEADER",
    "AUTH_SESSION_DAYS",
    "CORS_ORIGINS",
    "DISPLAY_CHAT_IDS",
    "OIDC_ADMIN_USERS",
    "OIDC_CLIENT_ID",
    "OIDC_CLIENT_SECRET",
    "OIDC_DEFAULT_ACCESS",
    "OIDC_ISSUER",
    "OIDC_REDIRECT_URI",
    "OIDC_SCOPES",
    "OIDC_USERNAME_CLAIM",
    "OIDC_USER_MAP",
    "PUSH_NOTIFICATIONS",
    "SECURE_COOKIES",
    "SHOW_STATS",
    "TRANSCRIPTION_ASK_MAX_OPEN",
    "TRANSCRIPTION_ASK_RATE_LIMIT",
    "TRUST_PROXY_HEADERS",
    "VAPID_CONTACT",
    "VAPID_PRIVATE_KEY",
    "VAPID_PUBLIC_KEY",
    "VIEWER_CHAT_BACKGROUND",
    "VIEWER_DEFAULT_THEME",
    "VIEWER_PASSWORD",
    "VIEWER_TIMEZONE",
    "VIEWER_USERNAME",
];

const NEW_SHARED: &[&str] = &[
    "DATABASE_URL_FILE",
    "INTERNAL_PUSH_SECRET_FILE",
    "LOG_FORMAT",
    "POSTGRES_PASSWORD_FILE",
];

const NEW_BACKUP: &[&str] = &["HEALTHCHECK_REQUIRE_AUTH"];
const NEW_VIEWER: &[&str] = &[
    "DISPLAY_CHAT_IDS_FILE",
    "OIDC_CLIENT_SECRET_FILE",
    "TZ",
    "VAPID_PRIVATE_KEY_FILE",
    "VIEWER_PASSWORD_FILE",
];

fn settings(values: &[(&str, &str)]) -> Settings {
    values.iter().map(|&(k, v)| (k.into(), v.into())).collect()
}

fn lines(values: &Settings) -> String {
    values.iter().map(|(k, v)| format!("{k}={v}\n")).collect()
}

fn db(changes: &[(&str, &str)]) -> Settings {
    let mut db = settings(DB);
    db.extend(settings(changes));
    db
}

fn database(services: &Services, expected: Settings) {
    let backup = &services[BACKUP];
    let viewer = &services[VIEWER];
    let mut keys: BTreeSet<_> = db(&[])
        .into_keys()
        .chain(expected.keys().cloned())
        .collect();
    for env in [backup, viewer] {
        keys.extend(
            env.as_object()
                .unwrap()
                .keys()
                .filter(|k| {
                    ["DATABASE_", "DB_", "POSTGRES_"]
                        .iter()
                        .any(|prefix| k.starts_with(prefix))
                })
                .cloned(),
        );
    }
    for key in keys {
        assert_eq!(backup[&key], viewer[&key], "{key}");
        if let Some(value) = expected.get(&key) {
            assert_eq!(backup[&key], *value, "{key}");
        }
    }
}

fn render(dotenv: &str) -> Services {
    Project {
        dotenv,
        ..Default::default()
    }
    .render()
}

#[test]
fn unsplit_legacy_file() {
    let expected = db(&[
        ("DB_TYPE", "postgresql"),
        ("POSTGRES_HOST", "db"),
        ("POSTGRES_PORT", "5433"),
        ("POSTGRES_PASSWORD", "example"),
    ]);
    let env = render(&format!("TELEGRAM_API_HASH=legacy\n{}", lines(&expected)));
    database(&env, expected);
    assert_eq!(env[BACKUP]["TELEGRAM_API_HASH"], "legacy");
    assert!(env[VIEWER].get("TELEGRAM_API_HASH").is_none());
}

#[test]
fn shell_overrides() {
    let shell = settings(&[
        ("DB_PATH", "/data/backups/alternate.db"),
        ("DATABASE_URL", "sqlite:////data/backups/other.db"),
    ]);
    let env = Project {
        dotenv: "DB_PATH=/data/backups/original.db\nDATABASE_URL=sqlite:////data/backups/old.db\n",
        shell: shell.clone(),
        ..Default::default()
    }
    .render();
    database(&env, shell);
}

#[test]
fn alternate_env_file() {
    let expected = db(&[
        ("DB_TYPE", "postgresql"),
        ("POSTGRES_HOST", "other"),
        ("POSTGRES_PASSWORD_FILE", "/run/secrets/db"),
    ]);
    let env = Project {
        dotenv: "DATABASE_URL=sqlite:////data/backups/old.db\nPOSTGRES_HOST=old\n",
        alternate: Some(&format!("CHAT_IDS=17\n{}", lines(&expected))),
        ..Default::default()
    }
    .render();
    database(&env, expected);
    assert_eq!(env[BACKUP]["DATABASE_URL"], "");
    assert_eq!(env[BACKUP]["CHAT_IDS"], "17");
}

#[test]
fn a_shell_value_cannot_move_the_archive_with_an_older_name() {
    let other = settings(&[
        ("DATABASE_PATH", "/data/backups/shadow.db"),
        ("DATABASE_DIR", "/data/shadow"),
    ]);
    let own = "DB_PATH=/data/a.db\n";
    let alternate = format!("{own}{}", lines(&other));
    for project in [
        Project {
            dotenv: own,
            shell: other.clone(),
            ..Default::default()
        },
        Project {
            dotenv: own,
            alternate: Some(&alternate),
            ..Default::default()
        },
    ] {
        let env = project.render();
        database(&env, settings(&[("DB_PATH", "/data/a.db")]));
        for service in env.values() {
            for key in other.keys() {
                assert!(service[key].is_null(), "{key}");
            }
        }
    }
    let env = Project {
        dotenv: "DATABASE_PATH=/data/backups/old.db\n",
        shell: other,
        ..Default::default()
    }
    .render();
    assert_eq!(env[BACKUP]["DATABASE_PATH"], "/data/backups/old.db");
    assert!(env[VIEWER]["DATABASE_PATH"].is_null());
}

#[test]
fn alternate_file_replaces_file_secrets() {
    let env=Project{dotenv:"DATABASE_URL_FILE=/run/secrets/url\nPOSTGRES_PASSWORD_FILE=/run/secrets/db\nINTERNAL_PUSH_SECRET_FILE=/run/secrets/push\n",alternate:Some("DB_PATH=/data/backups/new.db\nPOSTGRES_PASSWORD=example\nINTERNAL_PUSH_SECRET=example\n"),..Default::default()}.render();
    database(
        &env,
        settings(&[
            ("DB_PATH", "/data/backups/new.db"),
            ("POSTGRES_PASSWORD", "example"),
        ]),
    );
    for service in env.values() {
        assert_eq!(service["INTERNAL_PUSH_SECRET"], "example");
        for key in [
            "DATABASE_URL_FILE",
            "POSTGRES_PASSWORD_FILE",
            "INTERNAL_PUSH_SECRET_FILE",
        ] {
            assert_eq!(service[key], "", "{key}");
        }
    }
}

#[test]
fn session_name_example_uses_the_project_environment() {
    for (file, count) in [(".env.example", 1), ("telegram.env.example", 0)] {
        assert_eq!(
            read(file)
                .lines()
                .filter(|s| *s == "# SESSION_NAME=telegram_backup")
                .count(),
            count
        );
    }
    let env = Project {
        dotenv: "SESSION_NAME=archive",
        telegram: "TELEGRAM_API_ID=123",
        ..Default::default()
    }
    .render();
    assert_eq!(env[BACKUP]["SESSION_NAME"], "archive");
    assert!(env[VIEWER].get("SESSION_NAME").is_none());
}

#[test]
fn shell_whitelist_survives_exclusion_cleanup_settings() {
    let env = Project {
        dotenv: "GLOBAL_EXCLUDE_CHAT_IDS=42\nEXCLUDE_DELETE_EXISTING=true\n",
        shell: settings(&[("CHAT_IDS", "42")]),
        ..Default::default()
    }
    .render();
    for (key, value) in [
        ("CHAT_IDS", "42"),
        ("GLOBAL_EXCLUDE_CHAT_IDS", "42"),
        ("EXCLUDE_DELETE_EXISTING", "true"),
    ] {
        assert_eq!(env[BACKUP][key], value);
    }
}

#[test]
fn only_dotenv_turns_on_a_switch_that_deletes() {
    let switches = [
        "EXCLUDE_DELETE_EXISTING",
        "SKIP_MEDIA_DELETE_EXISTING",
        "YOUTUBE_VIDEOS_DELETE_EXISTING",
    ];
    let values = |v| settings(&switches.map(|k| (k, v)));
    for (own, other) in [("false", "true"), ("true", "false")] {
        let dotenv = &lines(&values(own));
        let alternate = lines(&values(other));
        for project in [
            Project {
                dotenv,
                shell: values(other),
                ..Default::default()
            },
            Project {
                dotenv,
                alternate: Some(&alternate),
                ..Default::default()
            },
        ] {
            let env = project.render();
            for key in switches {
                assert_eq!(env[BACKUP][key], own, "{key}");
            }
        }
    }
    let env = Project {
        shell: values("true"),
        ..Default::default()
    }
    .render();
    for key in switches {
        assert!(env[BACKUP][key].is_null());
    }
}

fn container_key(name: &str) -> String {
    if BACKUP_9X.contains(&name) && name.starts_with("TELEGRAM_") {
        format!("COMPOSE_{name}")
    } else {
        name.to_owned()
    }
}

#[test]
fn a_shell_value_changes_no_other_setting_than_in_9x() {
    let text = ["docker-compose.yml", ".env.example", "telegram.env.example"]
        .map(read)
        .join("\n");
    let shell: Settings = re(r"\b[A-Z][A-Z0-9_]+\b")
        .find_iter(&text)
        .map(|m| m.as_str())
        .filter(|&s| s != "PATH" && s != "HOME" && !s.starts_with("COMPOSE_"))
        .map(|s| (s.to_owned(), format!("shell-{s}")))
        .collect();
    assert!(shell.len() > 100);
    let base = render("");
    let env = Project {
        shell,
        ..Default::default()
    }
    .render();
    for (role, old, new) in [
        (BACKUP, BACKUP_9X, NEW_BACKUP),
        (VIEWER, VIEWER_9X, NEW_VIEWER),
    ] {
        let expected: BTreeSet<_> = SHARED_9X
            .iter()
            .chain(old)
            .chain(NEW_SHARED)
            .chain(new)
            .map(|s| container_key(s))
            .collect();
        let changed: BTreeSet<_> = env[role]
            .as_object()
            .unwrap()
            .iter()
            .filter(|(k, v)| base[role][k] != **v)
            .map(|(k, _)| k.clone())
            .collect();
        assert_eq!(changed, expected, "{role}");
    }
}

#[test]
fn capture_overrides() {
    let shell = settings(&[
        ("SESSION_NAME", "alt"),
        ("GLOBAL_EXCLUDE_CHAT_IDS", "7"),
        ("ENABLE_LISTENER", "false"),
        ("BATCH_SIZE", "32"),
    ]);
    let env = Project {
        dotenv: "GLOBAL_EXCLUDE_CHAT_IDS=12\n",
        shell: shell.clone(),
        ..Default::default()
    }
    .render();
    for (k, v) in shell {
        assert_eq!(env[BACKUP][&k], v, "{k}");
    }
}

#[test]
fn blank_values() {
    let dots: String = DB
        .iter()
        .chain(DEFAULTS)
        .map(|(k, _)| format!("{k}=\n"))
        .collect();
    let env = render(&format!("SESSION_NAME=\n{dots}"));
    database(&env, db(&[]));
    for &(k, v) in DEFAULTS {
        assert_eq!(env[VIEWER][k], v, "{k}");
    }
    assert_eq!(env[BACKUP]["SESSION_NAME"], "telegram_backup");
}

#[test]
fn postgres_service() {
    let mut expected = db(&[("DB_TYPE", "postgresql")]);
    expected.remove("DB_PATH");
    database(&render("DB_TYPE=postgresql\n"), expected);
}

fn uncomment(text: &str, comment: &str) -> String {
    let code = re(r"^( *)# ((?: *- | +|[a-z][\w-]*:(?: |$)).*)$");
    let mut inside = false;
    let mut out = String::new();
    for line in text.lines() {
        if inside && let Some(c) = code.captures(line) {
            out.push_str(&c[1]);
            out.push_str(&c[2]);
        } else {
            inside = line.trim() == comment || (inside && line.trim() == "#");
            out.push_str(line);
        }
        out.push('\n');
    }
    out
}

#[test]
fn the_postgres_comments_are_enough() {
    let mut text = read("docker-compose.yml");
    for (comment, places) in [
        ("# Uncomment to use PostgreSQL", 2),
        (
            "# Reuse the 9.x postgres_data volume by keeping the same project directory or -p name.",
            1,
        ),
        ("# Uncomment for PostgreSQL persistent storage", 1),
    ] {
        assert_eq!(text.matches(&format!("{comment}\n")).count(), places);
        text = uncomment(&text, comment);
    }
    let project = Project {
        shell: settings(&[("DB_TYPE", "postgresql"), ("POSTGRES_PASSWORD", "example")]),
        ..Default::default()
    };
    let env = Project {
        compose: Some(&text),
        ..project
    }
    .render();
    assert_eq!(
        env.keys().map(String::as_str).collect::<BTreeSet<_>>(),
        BTreeSet::from(["postgres", BACKUP, VIEWER])
    );
    assert_eq!(
        text.matches("\n    depends_on:\n      postgres:\n").count(),
        2
    );
    let comment = "# Only with the secrets block at the end of this file";
    assert_eq!(text.matches(&format!("{comment}\n")).count(), 2);
    let secrets = uncomment(&text, comment);
    let mut project = Project {
        shell: settings(&[("DB_TYPE", "postgresql"), ("POSTGRES_PASSWORD", "example")]),
        compose: Some(&secrets),
        ..Default::default()
    };
    assert!(!project.config().status.success());
    let complete = uncomment(&secrets, "# readable by UID 1000.");
    project.compose = Some(&complete);
    project.render();
}

#[test]
fn split_login_wins_only_in_backup() {
    let env = Project {
        dotenv: "TELEGRAM_API_HASH=legacy\nSESSION_NAME=archive\n",
        telegram: "TELEGRAM_API_HASH=split\nTELEGRAM_API_ID=123\nTELEGRAM_PHONE=example\n",
        ..Default::default()
    }
    .render();
    assert_eq!(env[BACKUP]["SESSION_NAME"], "archive");
    assert_eq!(env[BACKUP]["TELEGRAM_API_HASH"], "split");
    for k in ["TELEGRAM_API_ID", "TELEGRAM_API_HASH", "TELEGRAM_PHONE"] {
        assert!(!env[BACKUP][k].as_str().unwrap().is_empty());
        assert!(env[VIEWER].get(k).is_none());
    }
}

fn restricted() -> String {
    let text = read("docker-compose.yml");
    let start = text.find("  # telegram-channel-viewer:").unwrap();
    let block = text[start..].split_once("\n\n").unwrap().0;
    text.replace(block, &block.replace("  # ", "  "))
        .replace("\n# secrets:\n", "\nsecrets:\n")
        .replace("#   channel_viewer_password:", "  channel_viewer_password:")
}

const RESTRICTED: &str = "telegram-channel-viewer";
#[test]
fn legacy_settings_cannot_enable_viewer_commands_or_callback() {
    let other = settings(&[
        ("MEDIA_OPEN_CMD", "x"),
        ("MEDIA_OPEN_PATH_CMD", "y"),
        ("TRANSCRIPTION_WEBHOOK_SECRET", "whsec_example"),
        ("TRANSCRIPTION_WEBHOOK_SECRET_FILE", "/run/secrets/callback"),
    ]);
    let env = Project {
        dotenv: &format!("TRANSCRIPTION_ENABLED=true\n{}", lines(&other)),
        compose: Some(&restricted()),
        ..Default::default()
    }
    .render();
    assert_eq!(env[VIEWER]["TRANSCRIPTION_ENABLED"], "true");
    for role in [VIEWER, RESTRICTED] {
        for k in other.keys() {
            assert!(env[role][k].is_null(), "{role} {k}");
        }
    }
}

#[test]
fn restricted_viewer_has_its_own_login() {
    let env=Project{dotenv:"TELEGRAM_API_HASH=example\nTELEGRAM_PROXY_PASSWORD=example\nTG_ACCOUNT_1_API_HASH=example\nTRANSCRIPTION_API_KEY=example\nVIEWER_USERNAME=main\nVIEWER_PASSWORD=main-password\nCORS_ORIGINS=\nVIEWER_TIMEZONE=\nLOG_LEVEL=\nPUSH_NOTIFICATIONS=\nVAPID_CONTACT=\nALLOW_ANONYMOUS_VIEWER=true\nDISPLAY_CHAT_IDS_FILE=/run/secrets/main_chats\n",
 shell:settings(&[("DB_PATH","/data/backups/alternate.db")]),compose:Some(&restricted()),..Default::default()}.render();
    let main = &env[VIEWER];
    let other = &env[RESTRICTED];
    let defaults = settings(DEFAULTS);
    for k in [
        "CORS_ORIGINS",
        "VIEWER_TIMEZONE",
        "LOG_LEVEL",
        "PUSH_NOTIFICATIONS",
        "VAPID_CONTACT",
    ] {
        assert_eq!(main[k], defaults[k]);
        assert_eq!(other[k], defaults[k]);
    }
    assert_eq!(main["VIEWER_PASSWORD"], "main-password");
    assert!(main["VIEWER_PASSWORD_FILE"].is_null());
    assert_eq!(
        other["VIEWER_PASSWORD_FILE"],
        "/run/secrets/channel_viewer_password"
    );
    assert_eq!(other["VIEWER_USERNAME"], "public_viewer");
    assert_eq!(other["DISPLAY_CHAT_IDS"], "-1001234567890,-1009876543210");
    for k in [
        "VIEWER_PASSWORD",
        "ALLOW_ANONYMOUS_VIEWER",
        "DISPLAY_CHAT_IDS_FILE",
        "TELEGRAM_API_HASH",
        "TELEGRAM_PROXY_PASSWORD",
        "TG_ACCOUNT_1_API_HASH",
        "TRANSCRIPTION_API_KEY",
    ] {
        assert!(other[k].is_null(), "{k}");
    }
    assert_eq!(main["DB_PATH"], "/data/backups/alternate.db");
    assert_eq!(other["DB_PATH"], main["DB_PATH"]);
}

#[test]
fn every_shell_value_of_9x_still_arrives() {
    let values: Settings = SHARED_9X
        .iter()
        .chain(BACKUP_9X)
        .chain(VIEWER_9X)
        .map(|&s| (s.to_owned(), format!("shell-{s}")))
        .collect();
    let blank: String = values.keys().map(|k| format!("{k}=\n")).collect();
    for dotenv in ["", blank.as_str()] {
        let env = Project {
            dotenv,
            shell: values.clone(),
            ..Default::default()
        }
        .render();
        assert_eq!(env.len(), 2);
        for (role, names) in [(BACKUP, BACKUP_9X), (VIEWER, VIEWER_9X)] {
            for &name in SHARED_9X.iter().chain(names) {
                assert_eq!(
                    env[role][container_key(name)],
                    values[name],
                    "{role} {name}"
                );
            }
        }
    }
}

#[test]
fn no_second_name_hides_telegram_env_or_reaches_the_viewer() {
    let login: Settings = BACKUP_9X
        .iter()
        .filter(|s| s.starts_with("TELEGRAM_"))
        .map(|&s| (s.to_owned(), format!("file-{s}")))
        .collect();
    assert_eq!(login.len(), 10);
    let env = Project {
        telegram: &lines(&login),
        shell: login.keys().map(|k| (k.clone(), "shell".into())).collect(),
        ..Default::default()
    }
    .render();
    for (k, v) in login {
        assert_eq!(env[BACKUP][&k], v);
        assert_eq!(env[BACKUP][container_key(&k)], "shell");
        assert!(env[VIEWER].get(&k).is_none());
    }
    assert!(
        !env[VIEWER]
            .as_object()
            .unwrap()
            .keys()
            .any(|s| s.starts_with("COMPOSE_"))
    );
}

#[test]
fn chat_types_follow_the_9x_file() {
    let default = "private,groups,channels";
    for (dotenv, shell, wanted) in [
        ("", Settings::new(), default),
        ("CHAT_TYPES=\n", Settings::new(), default),
        ("CHAT_TYPES=groups\n", Settings::new(), "groups"),
        (
            "CHAT_TYPES=groups\n",
            settings(&[("CHAT_TYPES", "private")]),
            "private",
        ),
    ] {
        assert_eq!(
            Project {
                dotenv,
                shell,
                ..Default::default()
            }
            .render()[BACKUP]["CHAT_TYPES"],
            wanted
        );
    }
}
