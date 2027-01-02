// SPDX-License-Identifier: GPL-3.0-or-later
use serde_json::Value;
use ta_repo_tests::*;

fn api() -> String {
    read("docs/reference/api.md")
}

fn errors(text: &str) -> &str {
    after(text, "## Errors and headers\n")
}

fn chats(text: &str) -> &str {
    row(text, "| `GET /api/chats` |")
}

#[test]
fn api_errors_table_documents_422_list_detail() {
    let text = api();
    let s = errors(&text);
    contains(s, &["| 422 |", "`loc`"]);
    assert!(s.to_lowercase().contains("list"));
}

#[test]
fn api_chats_order_and_changes_new_messages_recipe() {
    let text = api();
    assert!(chats(&text).contains("last_message_date"));
    let changes = after(&text, "`/api/changes` lists")
        .split("\n## ")
        .next()
        .unwrap();
    either(
        &changes.to_lowercase(),
        "does not list new messages",
        "no new messages",
    );
}

#[test]
fn edit_hide_stays_integer_on_message_routes() {
    let up = read("docs/operations/upgrading.md");
    excludes(&up, &["`edit_hide` is now `true`, `false` or `null`"]);
    contains(&up, &["stays `0`, `1` or `null`"]);
    contains(
        api()
            .lines()
            .find(|s| s.contains("Flags are JSON booleans"))
            .unwrap(),
        &["edit_hide", "`0`, `1` or `null`"],
    );
}

#[test]
fn push_subscribe_invalid_keys_in_api_and_changelog() {
    for text in [api(), read("docs/CHANGELOG.md")] {
        assert!(text.contains("Invalid subscription keys"));
    }
}

fn first_page(row: &str) -> bool {
    row.contains(
        "`total` and `total_capped` appear on the first page, `offset=0`, and are `null` after it",
    )
}

#[test]
fn api_documents_total_capped_and_oidc_enabled() {
    let text = api();
    for prefix in [
        "| `GET /api/search/messages` |",
        "| `GET /api/tags/{tag}` |",
    ] {
        assert!(first_page(row(&text, prefix)), "{prefix}");
    }
    assert!(between(&text, "### Check the session", "### ").contains("oidc_enabled"));
}

#[test]
fn negative_control_reversed_total_rule_fails() {
    assert!(!first_page(
        "| `GET /api/search/messages` | `q` | `{query, total, total_capped}` (`total` and `total_capped` are `null` on `offset=0` and appear after it) |"
    ));
}

fn check_json(value: &Value, naive: &regex::Regex) {
    match value {
        Value::Object(map) => {
            for (key, v) in map {
                if matches!(
                    key.as_str(),
                    "active"
                        | "in_progress"
                        | "is_active"
                        | "is_deleted"
                        | "is_outgoing"
                        | "is_revoked"
                        | "no_download"
                        | "outgoing"
                ) {
                    assert!(!matches!(v.as_i64(), Some(0 | 1)), "integer flag {key}");
                }
                check_json(v, naive);
            }
        }
        Value::Array(items) => {
            for v in items {
                check_json(v, naive)
            }
        }
        Value::String(s) => assert!(!naive.is_match(s), "naive timestamp {s}"),
        _ => {}
    }
}

#[test]
fn api_json_examples_use_utc_z_and_booleans() {
    let text = api();
    excludes(&text, &["`is_deleted` set to 1"]);
    let naive = re(r"^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(\.\d+)?$");
    for block in matches("(?s)```json\n(.*?)```", &text) {
        let s = block.trim();
        assert!(!s.is_empty());
        let chunk = if s.starts_with(['{', '[']) {
            s.to_owned()
        } else {
            format!("{{{s}}}")
        };
        if let Ok(value) = serde_json::from_str(&chunk) {
            check_json(&value, &naive)
        } else {
            for line in chunk.lines().filter(|l| !l.trim().is_empty()) {
                check_json(&serde_json::from_str(line).unwrap(), &naive);
            }
        }
    }
}

#[test]
fn api_by_date_fallback_and_notifications_settings_shapes() {
    let text = api();
    let by_date = row(&text, "| `GET /api/chats/{chat_ref}/messages/by-date`");
    assert!(!by_date.trim_end().ends_with(", or 404 |"));
    assert!(by_date.contains("before that day"));
    assert!(row(&text, "| `GET /api/notifications/settings` |").contains("reason"));
}

#[test]
fn api_authentication_lists_four_modes_including_sso() {
    let text = api();
    let intro = between(&text, "\n## Authentication\n", "\n### ");
    contains(intro, &["/api/oidc/login", "/api/oidc/callback"]);
    assert!(intro.to_lowercase().contains("four login modes"));
    either(&intro.to_lowercase(), "sso", "single sign-on");
}

#[test]
fn api_login_examples_fail_on_http_error() {
    let text = api();
    let plain = re(r"\bcurl\s+-s\b");
    for heading in [
        "### Log in with a password",
        "### Log in with a share token",
    ] {
        let s = section(&text, heading);
        assert!(s.contains("curl -fsS") && !plain.is_match(s), "{heading}");
    }
}

#[test]
fn api_chats_row_states_archived_default() {
    contains(
        &chats(&api()).to_lowercase(),
        &[
            "archived=true",
            "archived=false",
            "includes both archived and unarchived chats by default",
        ],
    );
}

#[test]
fn api_stats_routes_specify_downloaded_media() {
    let text = api();
    let s = between(&text, "`GET /api/stats` answers", "`GET /api/status`");
    contains(&s.to_lowercase(), &["downloaded", "on disk"]);
    contains(
        s,
        &[
            "five minutes",
            "256",
            "caps the reported size at the archive total",
            "SQLite",
        ],
    );
    assert!(
        row(&text, "| `GET /api/chats/{chat_ref}/stats` |")
            .to_lowercase()
            .contains("downloaded")
    );
}

#[test]
fn api_admin_name_and_label_max_length_255() {
    let text = api();
    assert!(row(&text, "| `username` |").contains("3 to 255 characters"));
    assert!(section(&text, "### Share tokens").contains("255"));
}

#[test]
fn api_errors_table_covers_invalid_dates_and_retry_guidance() {
    let text = api();
    let s = errors(&text);
    assert!(row(s, "| 400 |").to_lowercase().contains("date"));
    let login = row(s, "| 401 |").to_lowercase();
    assert!(login.contains("sign in again"));
    either(&login, "do not repeat", "do not retry");
    let retry = row(s, "| 503 |").to_lowercase();
    assert!(retry.contains("retry"));
    either(&retry, "pause", "backoff");
}
