// SPDX-License-Identifier: GPL-3.0-or-later
use serde_json::{Value, json};
use ta_repo_tests::*;

#[test]
fn compose_has_grace_period_and_log_rotation_on_both_services() {
    let text = read("docker-compose.yml");
    let (defaults, services) = text.split_once("services:\n").unwrap();
    contains(
        defaults,
        &[
            "x-hardening: &hardening",
            "max-size: \"10m\"",
            "max-file: \"3\"",
            "stop_grace_period: 90s",
        ],
    );
    let config = yaml(&text);
    for service in ["telegram-backup", "telegram-viewer"] {
        let block = after(services, &format!("  {service}:\n"))
            .split("  telegram-viewer:\n")
            .next()
            .unwrap();
        assert!(block.starts_with("    <<: *hardening\n"));
        excludes(block, &["    stop_grace_period:", "    logging:"]);
        let s = &config["services"][service];
        assert_eq!(s["stop_grace_period"], "90s");
        assert_eq!(s["logging"]["options"]["max-size"], "10m");
        assert_eq!(s["logging"]["options"]["max-file"], "3");
    }
}

#[test]
fn compose_loads_dotenv_into_both_containers() {
    let text = read("docker-compose.yml");
    let (backup, viewer) = text.split_once("  telegram-viewer:\n").unwrap();
    for (key, count) in [
        ("env_file:", 1),
        ("- path: .env", 1),
        ("- path: telegram.env", 1),
        ("required: false", 2),
    ] {
        assert_eq!(backup.matches(key).count(), count);
    }
    assert!(viewer.lines().any(|l| l == "      <<: *viewer-defaults"));
    assert!(
        !viewer
            .lines()
            .any(|l| !l.trim_start().starts_with('#') && l.contains("env_file:"))
    );
    let config = yaml(&text);
    let viewer = &config["services"]["telegram-viewer"];
    assert!(viewer.get("env_file").is_none());
    for var in [
        "DISPLAY_CHAT_IDS",
        "CORS_ORIGINS",
        "SECURE_COOKIES",
        "PUSH_NOTIFICATIONS",
        "VAPID_PRIVATE_KEY",
        "VAPID_PUBLIC_KEY",
        "VAPID_CONTACT",
        "AUTH_PROXY_HEADER",
        "AUTH_PROXY_ADMIN_USERS",
        "AUTH_PROXY_DEFAULT_ACCESS",
    ] {
        assert!(viewer["environment"].get(var).is_some(), "{var}");
    }
}

#[test]
fn compose_points_realtime_pushes_at_the_viewer_service() {
    let text = read("docker-compose.yml");
    let (backup, viewer) = text.split_once("  telegram-viewer:\n").unwrap();
    contains(
        backup,
        &[
            "VIEWER_HOST: ${VIEWER_HOST:-telegram-viewer}",
            "VIEWER_PORT: ${VIEWER_PORT:-8000}",
        ],
    );
    contains(viewer, &["VIEWER_HOST: 0.0.0.0", "VIEWER_PORT: \"8000\""]);
}

#[test]
fn each_target_has_its_own_healthcheck() {
    let text = read("Dockerfile");
    for (stage, cmd) in [
        ("backup", r#"CMD ["archive-tg", "check-health"]"#),
        ("viewer", r#"CMD ["/usr/local/bin/check-viewer"]"#),
    ] {
        let target = after(&text, &format!(" AS {stage}\n"))
            .split("\nFROM ")
            .next()
            .unwrap();
        assert_eq!(target.matches("HEALTHCHECK ").count(), 1);
        assert!(target.contains(cmd));
        if stage == "viewer" {
            assert!(target.contains(r#"CMD ["archive-tg", "viewer"]"#));
        }
    }
}

fn native_viewer_check_reads_the_port_as_the_viewer_does(
    port: Option<&str>,
    url: Option<&str>,
    expected: &str,
) {
    let text = read("Dockerfile");
    let script = between(&text, "/usr/local/bin/check-viewer\n", "\nEOF\n");
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    stub(root, "curl", r#"for url; do :; done; echo "$url" >"$SEEN""#);
    stub(root, "jq", "cat >/dev/null");
    let mut cmd = isolated("sh", root);
    cmd.args(["-c", script]).env("SEEN", root.join("seen"));
    if let Some(port) = port {
        cmd.env("VIEWER_PORT", port);
    }
    if let Some(url) = url {
        cmd.env("HEALTHCHECK_URL", url);
    }
    success(&mut cmd);
    assert_eq!(read(root.join("seen")), format!("{expected}\n"));
}

const DEFAULT: &str = "http://127.0.0.1:8000/api/health";
cases!(
    native_viewer_check_reads_the_port_as_the_viewer_does,
    unset(None, None, DEFAULT),
    empty(Some(""), None, DEFAULT),
    blank(Some("  "), None, DEFAULT),
    custom(Some(" 9000 "), None, "http://127.0.0.1:9000/api/health"),
    url(
        Some("  "),
        Some("http://viewer:1/health"),
        "http://viewer:1/health"
    )
);

#[test]
fn default_command_runs_the_scheduler() {
    let text = read("Dockerfile");
    let target = after(&text, " AS backup\n");
    excludes(target, &["\nFROM "]);
    assert!(target.contains(r#"ENTRYPOINT ["/usr/local/bin/start-archive"]"#));
    let cmd = one(r"(?m)^CMD (.*)$", target);
    assert_eq!(
        serde_json::from_str::<Value>(&cmd).unwrap(),
        json!(["archive-tg", "schedule"])
    );
}
