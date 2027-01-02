// SPDX-License-Identifier: GPL-3.0-or-later
use serde_json::Value;
use std::collections::BTreeSet;
use ta_repo_tests::*;

const UP: &str = "docs/operations/upgrading.md";
const DB: &str = "docs/configuration/database.md";
const TS: &str = "docs/operations/troubleshooting.md";
const API: &str = "docs/reference/api.md";
fn paths() -> serde_json::Map<String, Value> {
    let spec: Value =
        serde_json::from_str(&read("rust/crates/ta-viewer/api/openapi.json")).unwrap();
    let paths = spec["paths"].as_object().unwrap();
    assert!(!paths.is_empty());
    paths.clone()
}

#[test]
fn item1_no_9_14_2_only_targets_in_upgrading_unraid_database_and_cli() {
    excludes(&read(UP), &["Finish an interrupted import with 9.14.2"]);
    let unraid = read("docs/getting-started/unraid.md");
    excludes(
        &unraid,
        &[
            "On 9.14.2,",
            "saved 9.14.2 templates",
            "telegram-archive-viewer:9.14.2",
            "start the 9.14.2 viewer",
        ],
    );
    let db = read(DB);
    excludes(
        &db,
        &[
            "Complete this move on 9.14.2",
            "from the 9.14.2 image",
            "telegram-archive:9.14.2",
        ],
    );
    assert!(unraid.contains("9.16.3") && db.contains("9.16.3"));
    excludes(
        &read("rust/crates/ta-config/src/v10/commands.rs"),
        &[
            "rollback to 9.14.2)",
            "settings that 9.14.2\nwould not read",
        ],
    );
}

#[test]
fn item2_troubleshooting_quotes_real_b1_db_type_error() {
    let ts = read(TS);
    assert!(ts.contains("error: DB_TYPE: unsupported value '<value>'. Set DB_TYPE to sqlite or postgresql, or set DATABASE_URL."));
    assert!(ts.to_lowercase().contains("precedence"));
}

#[test]
fn item3_troubleshooting_does_not_claim_9x_default_prints_help() {
    excludes(
        &read(TS),
        &["In 9.x the image's default command has no subcommand"],
    );
}

fn params(operation: &Value) -> &[Value] {
    operation
        .get("parameters")
        .map_or(&[], |p| p.as_array().unwrap())
}

fn missing(page: &str) -> Vec<String> {
    let page = re(r"(?ms)^```.*?^```").replace_all(page, "");
    let plain = re(r"\{[^{}]*\}");
    let sections: Vec<_> = re("(?m)^## ")
        .split(&page)
        .map(|s| (s, plain.replace_all(s, "{}")))
        .collect();
    let code = re("`([^`\\n]+)`");
    let word = re(r"\w+");
    let mut missing = Vec::new();
    for (path, operations) in paths() {
        let route = re(&format!(
            r"{}(?:[^\w/{{-]|$)",
            regex::escape(&plain.replace_all(&path, "{}"))
        ));
        let about: String = sections
            .iter()
            .filter(|(_, s)| route.is_match(s))
            .map(|(s, _)| *s)
            .collect();
        if about.is_empty() {
            missing.push(path);
            continue;
        }
        // A parameter in a neighbouring route's row says nothing about this one.
        let own =
            |line: &str| line.starts_with('|') && route.is_match(&plain.replace_all(line, "{}"));
        let has_row = about.lines().any(own);
        let words: BTreeSet<_> = about
            .lines()
            .filter(|l| !has_row || !l.starts_with('|') || own(l))
            .flat_map(|l| code.captures_iter(l))
            .flat_map(|c| word.find_iter(c.get(1).unwrap().as_str()))
            .map(|m| m.as_str())
            .collect();
        let methods = operations.as_object().unwrap();
        assert!(methods.keys().any(|k| k != "parameters"));
        for (method, op) in methods {
            if method == "parameters" {
                continue;
            }
            for parameter in params(&operations).iter().chain(params(op)) {
                if parameter["in"] == "query" {
                    let name = parameter["name"].as_str().unwrap();
                    if !words.contains(name) {
                        missing.push(format!("{method} {path} {name}"));
                    }
                }
            }
        }
    }
    missing
}

#[test]
fn api_page_names_every_path_and_query_parameter_of_the_openapi_document() {
    let text = read(API);
    assert_eq!(missing(&text), Vec::<String>::new());
    let line = text
        .lines()
        .find(|s| s.contains("/messages/{message_id}/versions` |"))
        .unwrap();
    assert!(
        missing(&text.replace(line, &line.replace("`limit`", "")))
            .iter()
            .any(|s| s.contains("versions limit"))
    );
}

#[test]
fn item5_openapi_has_request_bodies_and_api_doc_matches() {
    assert!(paths().values().any(|verbs| {
        verbs
            .as_object()
            .unwrap()
            .values()
            .any(|op| op.get("requestBody").is_some())
    }));
    let api = read(API).to_lowercase();
    excludes(&api, &["has no request bodies"]);
    either(&api, "request schemas", "request bodies");
    either(&api, "validation-error", "validation error");
}

#[test]
fn item6_oidc_public_routes_listed() {
    for doc in [API, "docs/viewer/exposing.md"] {
        contains(&read(doc), &["/api/oidc/login", "/api/oidc/callback"]);
    }
}

#[test]
fn item7_polling_uses_after_date_and_after_id() {
    let api = read(API);
    assert!(row(&api, "| `GET /api/chats/{chat_ref}/messages` |").contains("after_date"));
    contains(
        after(&api, "`/api/changes` lists")
            .split("\n## ")
            .next()
            .unwrap(),
        &["after_date", "after_id"],
    );
}

#[test]
fn item9_user_journeys_has_no_editorial_instructions() {
    excludes(
        &read("docs/user-journeys.md"),
        &[
            "The lead fills these rows",
            "The lead adds the scorer output",
            "the lead adds them",
            "before this page lands",
            "Every finding below is open with status `NEEDS-FIX`",
        ],
    );
}

#[test]
fn item10_oidc_secret_length_states_bytes() {
    for doc in ["docs/viewer/access.md", UP] {
        assert!(read(doc).contains("at least 32 bytes (32 ASCII characters)"));
    }
}

#[test]
fn mover_and_maintenance_docs_match_v9_16_3() {
    let db = read(DB);
    excludes(&db, &["Earlier profile photos do not move"]);
    contains(
        &db,
        &[
            "### Archives moved before 9.16.3 { #archives-moved-before-9163 }",
            "--only-avatar-history",
        ],
    );
    assert!(read("docs/reference/cli.md").contains("--only-avatar-history"));
    let maint = read("docs/operations/maintenance.md");
    excludes(&maint, &["Current releases detect and fix this themselves"]);
    assert!(maint.contains("../configuration/database.md#duplicate-key-errors-on-reactions"));
    assert!(read(UP).contains("| 9.16.3 |"));
}

#[test]
fn sequence_reset_uses_inclusive_boundary() {
    let db = read(DB);
    assert!(db.contains("WHERE id <= 2000000000"));
    excludes(&db, &["WHERE id < 2000000000"]);
}

#[test]
fn releases_table_distinguishes_9x_and_10x_upgrade_steps() {
    let up = read(UP);
    excludes(&up, &["Every release needs the routine upgrade."]);
    let s = after(&up, "## Releases that need action");
    let intro = s.split_once("| Release |").unwrap().0;
    contains(
        intro,
        &[
            "[the routine upgrade](#the-routine-upgrade)",
            "[Python releases before 10.0](#python-releases-before-100)",
        ],
    );
    assert!(
        row(s, "| 9.16.3 |")
            .contains("Follow [Python releases before 10.0](#python-releases-before-100).")
    );
}

#[test]
fn api_doc_covers_checklist_service_raw_data() {
    contains(
        read(API)
            .split_once("### Poll and link preview snapshots")
            .unwrap()
            .0,
        &[
            "todo_append_tasks",
            "raw_data.new_tasks",
            "todo_completions",
            "raw_data.completed_task_ids",
            "raw_data.incompleted_task_ids",
            "MessageEntityTextUrl",
        ],
    );
}
