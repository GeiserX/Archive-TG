// SPDX-License-Identifier: GPL-3.0-or-later
use std::collections::BTreeSet;
use ta_repo_tests::*;

const UP: &str = "docs/operations/upgrading.md";
const TS: &str = "docs/operations/troubleshooting.md";
const CLI: &str = "docs/reference/cli.md";
const SCHEDULE: &str = "docs/configuration/schedule.md";
const REPORT: &str = "ta-cli/src/runtime/report.rs";
const ACCOUNT: &str = "ta-telegram/src/account.rs";
const RECONCILE: &str = "ta-reconcile/src/lib.rs";
fn source(path: &str) -> String {
    read(format!("rust/crates/{path}"))
}

fn literals(text: &str, place: &str, count: usize) -> Vec<String> {
    assert_eq!(text.matches(place).count(), 1, "{place}");
    let mut body = after(text, place);
    if place.ends_with('{') {
        let mut depth = 1;
        let end = body
            .find(|ch| {
                match ch {
                    '{' => depth += 1,
                    '}' => depth -= 1,
                    _ => {}
                }
                depth == 0
            })
            .unwrap();
        body = &body[..end];
    }
    re(r#""([^"\\]*)""#)
        .captures_iter(body)
        .take(count)
        .map(|c| c[1].to_string())
        .collect()
}

fn message(path: &str, place: &str) -> String {
    literals(&source(path), place, 1).pop().unwrap()
}

fn step_one() -> String {
    one(
        r"(?s)#### 1\. Stop 9\.x.*?\{ #record-100 \}(.*?)#### 2\.",
        &read(UP),
    )
}

#[test]
fn upgrading_does_not_target_9_14_2_alone() {
    let text = read(UP);
    excludes(
        &text,
        &[
            "Stay on 9.14.2",
            "Restore the 9.14.2",
            "extra 9.14.2 viewers",
        ],
    );
    contains(
        &text,
        &[
            "drumsergio/telegram-archive:9.16.3",
            "drumsergio/telegram-archive-viewer:9.16.3",
        ],
    );
}

#[test]
fn upgrading_step1_uses_run_no_deps() {
    let s = step_one();
    for cmd in [
        "alembic current",
        "python -m telegram_archive status --json",
        "python -m telegram_archive stats",
    ] {
        assert!(s.contains(&format!(
            "docker compose run --rm --no-deps telegram-backup {cmd}"
        )));
    }
}

#[test]
fn troubleshooting_bash_blocks_use_archive_tg_not_legacy_python() {
    for block in matches("(?s)```bash\n(.*?)```", &read(TS)) {
        excludes(&block, &["python -m telegram_archive"]);
    }
}

#[test]
fn troubleshooting_and_choosing_chats_mark_9x_and_quote_v10() {
    for path in [TS, "docs/configuration/choosing-chats.md"] {
        let doc = read(path);
        assert!(doc.contains("error: <VAR>: expected an integer."));
        for line in doc.lines() {
            if [
                "invalid literal for int()",
                "Could not write heartbeat",
                "unrecognised database configuration",
            ]
            .iter()
            .any(|s| line.contains(s))
            {
                assert!(line.contains("9.x"), "{path}: {line}");
            }
        }
    }
    assert!(source(REPORT).contains(r#"warn!("Could not write heartbeat")"#));
    assert!(read(TS).contains("the backup logs `Could not write heartbeat`"));
}

#[test]
fn troubleshooting_splits_db_type_and_database_url_errors() {
    let ts = read(TS);
    let scheme = "postgresql+psycopg2://";
    excludes(row(&ts, "| `error: DB_TYPE: unsupported value`"), &[scheme]);
    let invalid = message("ta-db/src/lib.rs", "pub enum Error {");
    let backup = message("ta-cli/src/storage.rs", "pub fn db_error(").replace("{e}", &invalid);
    let viewer = message("ta-viewer/src/health.rs", "pub fn from_url(");
    let check = message(
        "ta-cli/src/main.rs",
        "ta_db::Database::check_config(config)",
    )
    .replace("{error}", &invalid);
    let symptoms: Vec<_> = ts
        .lines()
        .filter(|l| l.contains(scheme))
        .map(|l| l.split(" | ").next().unwrap())
        .collect();
    assert_eq!(
        symptoms,
        [format!(
            "| `{backup}` from the backup or `{viewer}` from the viewer at start (9.x: `ERROR: unrecognised database configuration`)"
        )]
    );
    assert!(ts.contains(&format!("`config check` prints `error: {check}`")));
}

fn index_matches(up: &str, migrate: &str) -> bool {
    let quotes: BTreeSet<_> = re("`(Building index [^`]*)`")
        .captures_iter(up)
        .map(|c| c[1].to_string())
        .collect();
    let table = re(r" on (\{table\}|media_transcripts)\.");
    let printed: BTreeSet<_> = re(r#""(Building index [^"]*)""#)
        .captures_iter(migrate)
        .map(|c| {
            table
                .replace_all(&c[1], " on <table>.")
                .replace("{name}", "<name>")
        })
        .collect();
    if quotes.len() != 1 || quotes != printed {
        return false;
    }
    let quoted = quotes.first().unwrap().replace("<name>", "{name}");
    let emits = |name: &str| migrate.contains(&format!("\"{}\"", quoted.replace("<table>", name)));
    emits("{table}")
        && (!migrate.contains("CREATE INDEX CONCURRENTLY") || emits("media_transcripts"))
}

#[test]
fn upgrading_quotes_the_whole_index_message() {
    let up = read(UP);
    let mut migrate = source("ta-db/src/migrate.rs");
    assert!(index_matches(&up, &migrate));
    assert!(!index_matches(
        &up.replace("Do not stop it.`", "Do not stop.`"),
        &migrate
    ));
    if !migrate.contains("CREATE INDEX CONCURRENTLY") {
        migrate.push_str(r#""Building index {name} on media_transcripts. This can take several minutes on large archives. Do not stop it."
 "CREATE INDEX CONCURRENTLY IF NOT EXISTS ix_media_transcripts_event_at""#);
    }
    assert!(index_matches(&up, &migrate));
    let extra = r#""Building index {name} on {table}. This takes a few seconds. Stop it whenever you like.""#;
    assert!(!index_matches(&up, &format!("{migrate}{extra}")));
    for table in ["{table}", "media_transcripts"] {
        let line = format!(
            "Building index {{name}} on {table}. This can take several minutes on large archives. Do not stop it."
        );
        for changed in [
            line.replace("Building", "Creating"),
            line.replace(" Do not stop it.", ""),
        ] {
            assert!(!index_matches(&up, &migrate.replace(&line, &changed)));
        }
    }
}

fn webhook_warning_matches_its_branch(key: &str, branch: &str) {
    let text = source("ta-config/src/services.rs");
    let end = one(
        "logs one warning that names the variable and ends with `([^`]+)`",
        &read("docs/configuration/event-webhook.md"),
    );
    let valid = |code: &str| {
        literals(code, branch, 1).first().is_some_and(|s| {
            s.starts_with(&format!("EVENT_WEBHOOK_{key} ")) && s.ends_with(&format!(" {end}"))
        })
    };
    assert!(valid(&text));
    let (head, tail) = text.split_at(text.find(branch).unwrap());
    assert!(!valid(&format!(
        "{head}{}",
        tail.replacen("webhook disabled", "webhook off", 1)
    )));
}

cases!(
    webhook_warning_matches_its_branch,
    url("URL", "if !valid_url {"),
    method(
        "METHOD",
        r#"if !matches!(self.method.as_str(), "POST" | "PUT") {"#
    ),
    headers("HEADERS", "serde_json::from_str(headers)"),
    events("EVENTS", "if requested.is_empty()"),
    chat_ids("CHAT_IDS", r#".ids("EVENT_WEBHOOK_CHAT_IDS")"#)
);

fn check_media_line_matches_its_branch(label: &str, branch: &str) {
    let text = source("ta-media/src/integrity.rs");
    let cli = read(CLI);
    let valid = |code: &str| {
        let strings = literals(code, branch, 2);
        let [printed, note] = strings.as_slice() else {
            return false;
        };
        let expected = format!("{label} <n> {}", note.trim());
        printed == label
            && cli
                .lines()
                .any(|l| l.split_whitespace().collect::<Vec<_>>().join(" ") == expected)
    };
    assert!(valid(&text));
    let (head, tail) = text.split_at(text.find(branch).unwrap() + branch.len());
    assert!(!valid(&format!(
        "{head}{}",
        tail.replacen(")\",", ", changed)\",", 1)
    )));
    assert!(!valid(&format!(
        "{head}{}",
        &tail[tail.find("\n    }\n").unwrap()..]
    )));
}

cases!(
    check_media_line_matches_its_branch,
    kept("Left alone:", "if r.kept > 0 {"),
    placeholders("Placeholders:", "if r.placeholders > 0 {")
);

fn check_line() -> String {
    matches(
        r#""(Message reconciliation checked [^"]*)""#,
        &source(RECONCILE),
    )
    .remove(0)
}

#[test]
fn the_check_summary_is_the_line_of_the_code() {
    let shown = one(
        r"(?m)^(Message reconciliation checked .*)$",
        &read(SCHEDULE),
    );
    let pattern = check_line()
        .split("{}")
        .map(regex::escape)
        .collect::<Vec<_>>()
        .join(r"(?:\d+|true|false)");
    assert!(re(&format!("^{pattern}$")).is_match(&shown));
}

#[test]
fn the_table_quotes_the_causes_that_the_check_writes() {
    let code = source(RECONCILE) + &source("ta-reconcile/src/cycle.rs");
    let code = code.split_once("mod log_tests {").unwrap().0.to_owned()
        + after(&code, "impl<'a> Cycle<'a> {");
    let text = read(SCHEDULE);
    let table = between(&text, "| Line in the log | What it means |", "\n\n");
    let causes = matches(r"(?m)^\| `([^`]+):`", table);
    assert_eq!(causes.len(), 6);
    for cause in causes {
        assert!(code.contains(&cause), "{cause}");
    }
}

#[test]
fn the_table_explains_only_counts_of_the_line() {
    let text = read(SCHEDULE);
    let table = between(&text, "| Count | Meaning |", "\n\n");
    let counts = matches(r"(?m)^\| `([^`]+)`", table);
    assert_eq!(counts.len(), 6);
    for count in counts {
        assert!(check_line().contains(&format!("{count} {{}}")));
    }
}

fn each_quoted_line_is_in_the_code(page: &str, line: &str, path: &str) {
    assert!(read(format!("docs/configuration/{page}.md")).contains(line));
    assert!(source(path).contains(line));
}

cases!(
    each_quoted_line_is_in_the_code,
    starting("listener", "Starting real-time listener...", REPORT),
    started(
        "listener",
        "Real-time listener started successfully",
        REPORT
    ),
    failed("listener", "Failed to start listener:", REPORT),
    cannot_start("listener", "Cannot start listener:", REPORT),
    state("listener", "with its update state", ACCOUNT),
    no_state("listener", "without saved update state", ACCOUNT),
    reconcile(
        "schedule",
        "Error checking for deleted and edited messages:",
        RECONCILE
    )
);

fn the_pages_quote_no_line_that_only_9x_wrote(line: &str) {
    excludes(
        &(read("docs/configuration/listener.md") + &read(SCHEDULE)),
        &[line],
    );
}

cases!(
    the_pages_quote_no_line_that_only_9x_wrote,
    resume("Catch-up: resuming"),
    no_state("No saved update state"),
    rotation("Older-message rotation: re-checked")
);

#[test]
fn no_command_page_promises_a_python_traceback() {
    excludes(&read(CLI).to_lowercase(), &["traceback"]);
}

#[test]
fn upgrading_step1_backs_up_before_recording_9x_state() {
    let s = step_one();
    before(&s, "Take a backup", "alembic current");
    contains(
        &s,
        &[
            "9.x",
            "live database",
            "snapshot keeps its original revision",
        ],
    );
    assert!(s.to_lowercase().contains("migrat"));
    contains(
        between(&read(UP), "#### Revoke viewer logins", "--revoke-all"),
        &["restored copy", "revision 044", "untouched backup"],
    );
}

#[test]
fn backup_and_restore_names_database_identity_marker() {
    let text = read("docs/operations/backup-and-restore.md");
    for heading in ["## Where everything lives", "## What to copy"] {
        assert!(section(&text, heading).contains(".telegram-archive-database.json"));
    }
    assert!(
        section(&text, "## What to copy")
            .to_lowercase()
            .contains("compar")
    );
}

#[test]
fn cli_repository_scripts_names_generate_dummy_db_and_demo() {
    let text = read(CLI);
    contains(
        section(&text, row(&text, "## Repository scripts")),
        &["`generate-dummy-db`", "README.md#quick-start"],
    );
}
