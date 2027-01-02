// SPDX-License-Identifier: GPL-3.0-or-later
use ta_web_tests::*;

const LAST: &str = "2026-01-15T03:00:05Z";

const FINISHED: &str = "2026-01-15T03:40:00Z";

const UNFINISHED: &str = "2026-01-14T03:40:00Z";

fn status_line(listener: bool, in_progress: bool, stats_at: &str, role: &str) -> Value {
    let helpers = ["backupHealthOf", "sidebarStatusNow"]
        .map(|name| extract_const_arrow_function(&HTML, name, false))
        .join("\n");
    let script = &r#"
"use strict";
const moment = { utc: iso => ({ isBefore: other => Date.parse(iso) < other.t, t: Date.parse(iso) }) };
const ref = value => ({ value });
const computed = getter => ({ get value() { return getter(); } });
const loadingStats = ref(false);
const lastBackupTime = ref(__LAST__);
const listenerActive = ref(__LISTENER__);
const userRole = ref(__ROLE__);
const statsData = ref({ backup_in_progress: __IN_PROGRESS__, stats_calculated_at: __STATS_AT__ });
const formatStamp = () => 'STAMP';
const formatAgo = () => 'AGO';
const t = (key, params) => key.replace(/\{(\w+)\}/g, (match, name) => params && params[name] != null ? String(params[name]) : match);
__HELPERS__
const backupHealth = computed(() => backupHealthOf(
    lastBackupTime.value, statsData.value?.backup_in_progress, statsData.value?.stats_calculated_at));
console.log(JSON.stringify(sidebarStatusNow()));
"#
        .replace("__LAST__", &dumps(&json!(LAST)))
        .replace("__LISTENER__", &dumps(&json!(listener)))
        .replace("__ROLE__", &dumps(&json!(role)))
        .replace("__IN_PROGRESS__", &dumps(&json!(in_progress)))
        .replace("__STATS_AT__", &dumps(&json!(stats_at)))
        .replace("__HELPERS__", &helpers);
    parse_json(&run_node_output(script))
}

#[test]
fn live_when_the_listener_is_up() {
    let line = status_line(true, false, FINISHED, "master");
    assert_eq!(
        line,
        json!({"kind":"live","text":"Live · full pass AGO","title":"New messages arrive as they are sent. Last full pass started on STAMP."})
    );
}

#[test]
fn live_outranks_a_running_full_pass() {
    let line = status_line(true, true, UNFINISHED, "master");
    assert_eq!(line["kind"], "live");
    assert_eq!(line["text"], "Live · full pass AGO");
    assert!(
        line["title"]
            .as_str()
            .unwrap()
            .contains("A full pass is running, started on STAMP.")
    );
}

#[test]
fn an_unfinished_backup_still_wins_for_the_owner() {
    let line = status_line(true, false, UNFINISHED, "master");
    assert_eq!(line["kind"], "unfinished");
    assert_eq!(line["text"], "Last backup did not finish");
}

#[test]
fn a_viewer_sees_live_over_an_unfinished_backup() {
    let line = status_line(true, false, UNFINISHED, "viewer");
    assert_eq!(line["kind"], "live");
}

#[test]
fn without_the_listener_a_running_pass_reads_backing_up() {
    let line = status_line(false, true, UNFINISHED, "master");
    assert_eq!(line["kind"], "running");
    assert_eq!(line["text"], "Backing up…");
}

#[test]
fn without_the_listener_an_idle_archive_reads_when_it_backed_up() {
    let line = status_line(false, false, FINISHED, "master");
    assert_eq!(
        line,
        json!({"kind":"idle","text":"Backed up AGO","title":"Last backup: STAMP"})
    );
}

fn status_problem(active: bool, since: Option<&str>, stats_at: &str) -> Value {
    let helper = extract_const_arrow_function(&HTML, "backupHealthOf", false);
    let start = HTML.find("const statusProblem = computed(() => {").unwrap();
    let end = "\n                })";
    let problem = &HTML[start..start + HTML[start..].find(end).unwrap() + end.len()];
    let data = json!({
    "backup":{"last_run":LAST,"in_progress":false},
    "stats_calculated_at":stats_at,
    "listeners":[{"account_id":1,"active":active,"active_since":since}]
    });
    let script = &r#"
"use strict";
const moment = { utc: iso => ({ isBefore: other => Date.parse(iso) < other.t, t: Date.parse(iso) }) };
const ref = value => ({ value });
const computed = getter => ({ get value() { return getter(); } });
const statusData = ref(__DATA__);
const t = (key, params) => key.replace(/\{(\w+)\}/g, (match, name) => params && params[name] != null ? String(params[name]) : match);
__HELPER__
__PROBLEM__
console.log(JSON.stringify(statusProblem.value));
"#
        .replace("__DATA__", &dumps(&data))
        .replace("__HELPER__", helper)
        .replace("__PROBLEM__", problem);
    parse_json(&run_node_output(script))
}

#[test]
fn archive_status_flags_a_listener_that_stopped_without_shutting_down() {
    assert_eq!(
        status_problem(false, Some(LAST), FINISHED),
        "A listener is not running"
    );
}

#[test]
fn archive_status_is_calm_for_a_running_or_cleanly_stopped_listener() {
    assert_eq!(status_problem(true, Some(LAST), FINISHED), "");
    assert_eq!(status_problem(false, None, FINISHED), "");
}

#[test]
fn an_unfinished_backup_is_named_before_the_listener() {
    assert_eq!(
        status_problem(false, Some(LAST), UNFINISHED),
        "The last backup did not finish"
    );
}
