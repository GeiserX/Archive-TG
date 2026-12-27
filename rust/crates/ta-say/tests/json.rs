// SPDX-License-Identifier: GPL-3.0-or-later
use std::process::Command;

#[test]
fn json_lines_keep_the_same_targets_and_level_filter() {
    const ROLE: &str = "TA_TEST_JSON_ROLE";
    if let Ok(role) = std::env::var(ROLE) {
        if role == "viewer" {
            // The installed snapshot also covers settings from --env-file.
            let settings = [("LOG_FORMAT".into(), "json".into())].into();
            ta_config::v10::Loaded::from_values(ta_config::v10::Role::Viewer, settings, false)
                .install()
                .unwrap();
            ta_say::log_viewer();
        } else {
            ta_say::log_archive("WARNING");
        }
        ta_say::say!(Debug, "listener", "hidden-canary");
        log::error!(target: "grammers_session", "private-canary");
        ta_say::say!(Info, "web.main", "viewer");
        ta_say::say!(
            Warn,
            "scheduler",
            "first\nsecond \"test\" \\ \t\u{0000} 中文"
        );
        ta_say::say!(Error, "listener", "stopped");
        ta_say::say!(Error, "telegram_backup", "failed");
        return;
    }
    for role in ["archive", "viewer"] {
        let output = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "json_lines_keep_the_same_targets_and_level_filter",
                "--nocapture",
            ])
            .env(ROLE, role)
            .env("LOG_FORMAT", if role == "viewer" { "text" } else { "json" })
            .env("TELEGRAM_API_HASH", "secret-canary")
            .output()
            .unwrap();
        assert!(output.status.success());
        let text = String::from_utf8(output.stderr).unwrap();
        assert!(!text.contains("canary"));
        let records: Vec<serde_json::Value> = text
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        let mut expected = vec![
            (
                "scheduler",
                "WARNING",
                "first\nsecond \"test\" \\ \t\u{0000} 中文",
            ),
            ("listener", "ERROR", "stopped"),
            ("telegram_backup", "ERROR", "failed"),
        ];
        if role == "viewer" {
            expected.insert(0, ("web.main", "INFO", "viewer"));
        }
        assert_eq!(records.len(), expected.len());
        for (record, (target, level, message)) in records.iter().zip(expected) {
            assert_eq!(record.as_object().unwrap().len(), 4);
            chrono::DateTime::parse_from_rfc3339(record["time"].as_str().unwrap()).unwrap();
            assert_eq!(record["logger"], format!("telegram_archive.{target}"));
            assert_eq!(record["level"], level);
            assert_eq!(record["message"], message);
        }
    }
}
