// SPDX-License-Identifier: GPL-3.0-or-later
use ta_repo_tests::*;

const REFERENCE: &str = "docs/reference/environment-variables.md";
const DAILY: &str = "0 3 * * *";
const SIX_HOURLY: &str = "0 */6 * * *";
fn default(name: &str) -> Option<String> {
    let text = read("rust/crates/ta-config/src/v10/registry/table.rs");
    let pattern = re(&format!(r#""{name}",\s*(?:Some\("([^"]*)"\)|None),"#));
    let mut rows = pattern.captures_iter(&text);
    let entry = rows
        .next()
        .unwrap_or_else(|| panic!("no registry row for {name}"));
    assert!(rows.next().is_none());
    entry.get(1).map(|m| m.as_str().to_owned())
}

fn example(name: &str) -> String {
    one(
        &format!(r"(?m)^#\s*{name}=([^#\n]*?)\s*(?:#.*)?$"),
        &read(".env.example"),
    )
}

fn reference(name: &str) -> String {
    one(
        &format!(r"(?m)^\| `{name}` \| ([^|]*) \|"),
        &read(REFERENCE),
    )
}

fn compose(name: &str, value: &str) {
    let expected = format!("      {name}: ${{{name}:-{value}}}");
    assert!(
        read("docker-compose.yml").lines().any(|l| l == expected),
        "{expected}"
    );
}

fn check(name: &str, value: &str, override_default: bool) {
    assert_eq!(default(name).as_deref(), Some(value), "{name}");
    assert_eq!(example(name), value, "{name}");
    assert_eq!(reference(name), format!("`{value}`"), "{name}");
    if override_default {
        compose(name, value);
    } else {
        assert!(
            !re(&format!(r"(?m)^\s*{name}:")).is_match(&read("docker-compose.yml")),
            "{name}"
        );
    }
}

#[test]
fn the_listener_is_on_everywhere() {
    check("ENABLE_LISTENER", "true", true);
}

#[test]
fn listener_switches_match_the_code() {
    for (key, value) in [
        ("EDITS", true),
        ("DELETIONS", false),
        ("DRAFTS", false),
        ("NEW_MESSAGES", true),
        ("NEW_MESSAGES_MEDIA", true),
        ("CHAT_ACTIONS", true),
        ("REACTIONS", true),
    ] {
        check(&format!("LISTEN_{key}"), &value.to_string(), false);
    }
}

#[test]
fn compose_leaves_the_schedule_to_the_code() {
    compose("SCHEDULE", "");
    assert_eq!(default("SCHEDULE"), None);
    let text = read("rust/crates/ta-config/src/listener.rs");
    let choice = between(&text, r#"match env.raw("SCHEDULE") {"#, "}");
    contains(
        choice,
        &[
            &format!(r#""" if enable_listener => "{DAILY}","#),
            &format!(r#""" => "{SIX_HOURLY}","#),
        ],
    );
}

#[test]
fn env_example_sets_no_schedule() {
    assert!(
        !read(".env.example")
            .lines()
            .any(|l| l.starts_with("SCHEDULE="))
    );
    assert_eq!(example("SCHEDULE"), DAILY);
}

#[test]
fn the_reference_names_both_schedule_defaults() {
    assert_eq!(reference("SCHEDULE"), "unset");
    contains(
        &one(r"(?m)^(\| `SCHEDULE` \|.*)$", &read(REFERENCE)),
        &[
            &format!("{DAILY} with the listener on"),
            &format!("{SIX_HOURLY} with it off"),
        ],
    );
}

#[test]
fn the_drain_interval_matches_the_code() {
    check("TRANSCRIPTION_DRAIN_INTERVAL_MINUTES", "15", false);
}

#[test]
fn the_sync_window_matches_the_code() {
    check("SYNC_DELETIONS_EDITS_DAYS", "0", true);
}

#[test]
fn the_draft_retention_matches_the_code() {
    check("DRAFT_RETENTION_DAYS", "7", false);
}

#[test]
fn the_full_pass_budget_matches_the_code() {
    check("SYNC_DELETIONS_EDITS_OLDER_PER_RUN", "0", true);
}

#[test]
fn compose_sets_no_non_empty_oidc_defaults() {
    let text = read("docker-compose.yml");
    let keys = matches(r"(?m)^\s*(OIDC_[A-Z0-9_]+):", &text);
    assert!(!re(r"(?m)^\s*OIDC_[A-Z0-9_]+:[ \t]*\S").is_match(&text));
    let compose = yaml(&text);
    let viewer = compose["services"]["telegram-viewer"]["environment"]
        .as_object()
        .unwrap();
    for key in keys {
        assert_eq!(viewer.get(&key), Some(&serde_json::Value::Null), "{key}");
    }
}
