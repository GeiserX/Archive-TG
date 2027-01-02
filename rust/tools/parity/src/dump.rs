// SPDX-License-Identifier: GPL-3.0-or-later
//! Every row, file and media path of one archive, and the differences between two of them.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;
use std::sync::LazyLock;

use anyhow::{Context, Result};
use regex::Regex;
use serde_json::{Map, Value, json};

use crate::archive::{Cell, Target};
use crate::files::{self, Manifest};
use crate::run::clip;
use crate::time::{self, Stamp, Window};

/// How many examples a finding shows.
pub const SAMPLES: usize = 5;
/// The record that `migrate` of v10 writes at the top of the backup folder
/// (`MARKER` in `ta-db/src/identity.rs`).
pub const V10_MARKER: &str = ".telegram-archive-database.json";
const V9_REVISION: &str = "044";
const V10_REVISION: &str = "045";

/// What v10 adds to a 9.14.2 archive. The ta-db tests read the same file.
pub struct Additions {
    pub columns: Vec<(String, String)>,
    pub tables: Vec<String>,
    pub sqlite_indexes: Vec<String>,
}

pub static V10: LazyLock<Additions> = LazyLock::new(|| {
    let data = include_str!("../../../crates/ta-db/tests/v10_additions.json");
    let data: Value = serde_json::from_str(data).expect("valid JSON");
    let list = |value: &Value| -> Vec<String> {
        let items = value
            .as_array()
            .filter(|items| !items.is_empty())
            .expect("a list with items");
        items
            .iter()
            .map(|item| item.as_str().expect("a name").to_owned())
            .collect()
    };
    let columns = data["columns"]
        .as_array()
        .expect("a list")
        .iter()
        .map(|pair| {
            let [table, column] = list(pair).try_into().expect("a table and a column");
            (table, column)
        });
    Additions {
        columns: columns.collect(),
        tables: list(&data["tables"]),
        sqlite_indexes: list(&data["sqlite_indexes"]),
    }
});

pub type Counts = BTreeMap<String, u64>;
pub type Record = Map<String, Cell>;
/// Account, chat, message and emoji of one reaction.
pub type ReactionKey = [String; 4];
pub type Baselines = BTreeMap<ReactionKey, String>;

#[derive(Clone, Debug, Default)]
pub struct Dump {
    pub tables: BTreeMap<String, Vec<String>>,
    /// Each different row of a table as JSON, and how often it is there.
    pub rows: BTreeMap<String, Counts>,
    pub paths: Counts,
    pub files: Manifest,
    /// Facts that must be equal.
    pub checks: Map<String, Value>,
    /// Facts that are only reported when they differ.
    pub notes: Map<String, Value>,
    /// The checked times that migration 037 gave to reactions without a date.
    pub baselines: Baselines,
}

/// Findings fail the comparison. Notes do not.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    pub findings: Vec<Value>,
    pub notes: Vec<Value>,
}

impl Found {
    pub fn add(&mut self, other: Self) {
        self.findings.extend(other.findings);
        self.notes.extend(other.notes);
    }
}

pub fn total(counts: &Counts) -> u64 {
    counts.values().sum()
}

/// What `left` has more of than `right`.
pub fn more(left: &Counts, right: &Counts) -> Counts {
    let extra = |(key, n): (&String, &u64)| {
        let n = n.saturating_sub(right.get(key).copied().unwrap_or(0));
        (n > 0).then(|| (key.clone(), n))
    };
    left.iter().filter_map(extra).collect()
}

fn record(text: &str) -> Record {
    serde_json::from_str(text).expect("a row that this program wrote")
}

fn row_text(mut row: Record) -> String {
    row.sort_keys();
    Value::from(row).to_string()
}

fn cell_text(cell: &Cell) -> &str {
    cell[1].as_str().unwrap_or_default()
}

/// The time in a cell that holds a timestamp of this archive.
fn cell_time(cell: &Cell) -> Option<Stamp> {
    let found = time::read(cell_text(cell))?;
    match cell[0].as_str()? {
        "text" if found.offset.is_none() && found.fraction <= 6 => Some(found.at),
        "datetime" => Some(found.at),
        _ => None,
    }
}

/// Hide a time that the migration itself wrote. Its form stays visible.
pub fn mask_time(cell: Cell, windows: &[Window]) -> Cell {
    match cell_time(&cell) {
        Some(at) if windows.iter().any(|window| window.contains(at)) => {
            let text = cell_text(&cell);
            let digit = |c: char| if c.is_ascii_digit() { '9' } else { c };
            let form = if cell[0] == "text" {
                text.chars().map(digit).collect()
            } else {
                "datetime".to_owned()
            };
            json!(["migration-time", form])
        }
        _ => cell,
    }
}

pub fn is_ref(text: &str) -> bool {
    text.len() == 22
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

pub type Refs = BTreeMap<String, String>;

/// The account and chat behind each generated `chats.ref`, and what is wrong with them.
pub fn bind_refs(chats: &[Record]) -> (Refs, Vec<String>) {
    let (mut refs, mut keys, mut errors) = (Refs::new(), BTreeSet::new(), Vec::new());
    let text = |cell: Option<&Cell>| {
        cell.map_or("null", |cell| cell[1].as_str().unwrap_or("null"))
            .to_owned()
    };
    for row in chats {
        let key = (text(row.get("account_id")), text(row.get("id")));
        let cell = row.get("ref").cloned().unwrap_or_default();
        let (kind, value) = (cell[0].as_str(), cell_text(&cell));
        if kind != Some("text") || !is_ref(value) {
            errors.push(format!("malformed chats.ref for {key:?}"));
        } else if refs.contains_key(value) || !keys.insert(key.clone()) {
            errors.push(format!("duplicate chats.ref or chat key {key:?}"));
        } else {
            refs.insert(value.to_owned(), format!("<ref:{}:{}>", key.0, key.1));
        }
    }
    errors.sort();
    (refs, errors)
}

/// Put the account and chat in place of each ref inside a text.
pub fn unbind(text: &str, refs: &Refs) -> String {
    static WORDS: LazyLock<Regex> =
        LazyLock::new(|| Regex::new("[A-Za-z0-9_-]+").expect("a valid pattern"));
    let bound = |found: &regex::Captures| {
        refs.get(&found[0])
            .cloned()
            .unwrap_or_else(|| found[0].to_owned())
    };
    WORDS.replace_all(text, bound).into_owned()
}

const GRANT_TABLES: [&str; 4] = [
    "viewer_accounts",
    "viewer_sessions",
    "viewer_tokens",
    "push_subscriptions",
];

// `json-raw` is left alone: rewriting 22-digit integers could hide a change, while a real ref fails safely.
fn unbind_cell(cell: Cell, refs: &Refs) -> Cell {
    match cell[0].as_str() {
        Some(kind @ ("text" | "json")) => json!([kind, unbind(cell_text(&cell), refs)]),
        _ => cell,
    }
}

/// Where a stored media path ends inside one archive copy, and what is there.
pub fn resolve_path(value: &str, media: &Path, prefixes: &[String]) -> Result<Value> {
    let below = |prefix: &String| {
        let rest = value.strip_prefix(prefix.trim_end_matches('/'))?;
        (rest.is_empty() || rest.starts_with('/')).then(|| rest.trim_start_matches('/'))
    };
    let relative = match prefixes.iter().find_map(below) {
        Some(relative) => relative,
        None if value.starts_with('/') => return Ok(json!(["external"])),
        None => value,
    };
    if relative.split('/').any(|part| part == "..") {
        return Ok(json!(["escapes"]));
    }
    // Without the slash at the end that an empty value would leave.
    let path: std::path::PathBuf = media.join(relative).components().collect();
    let link = if files::is_link(&path) {
        Some(files::shown(fs::read_link(&path)?.as_os_str()))
    } else {
        None
    };
    let real = files::resolve(&path);
    Ok(if !real.starts_with(files::resolve(media)) {
        json!(["escapes", link])
    } else if real.is_file() {
        json!(["file", files::sha256(&real)?, link])
    } else if real.is_dir() {
        json!(["dir", link])
    } else if link.is_some() {
        json!(["dangling", link])
    } else {
        json!(["missing"])
    })
}

/// Which reaction a row is about. The migration to many accounts gives old rows account 1.
fn reaction_key(row: &Record) -> ReactionKey {
    let part = |name: &str| row.get(name).map(|cell| cell_text(cell).to_owned());
    let named = |name| part(name).unwrap_or_default();
    [
        part("account_id").unwrap_or("1".into()),
        named("chat_id"),
        named("message_id"),
        named("emoji"),
    ]
}

/// The reactions without any date, which 037 gives the time of the migration.
fn undated_baselines(original: &Dump) -> BTreeSet<ReactionKey> {
    let (mut undated, mut dated) = (BTreeSet::new(), BTreeSet::new());
    for row in original
        .rows
        .get("reactions")
        .into_iter()
        .flat_map(Counts::keys)
    {
        let row = record(row);
        let empty = |name| row.get(name).is_none_or(Value::is_null);
        let set = if empty("created_at") && empty("removed_at") {
            &mut undated
        } else {
            &mut dated
        };
        set.insert(reaction_key(&row));
    }
    for row in original
        .rows
        .get("reaction_history")
        .into_iter()
        .flat_map(Counts::keys)
    {
        dated.insert(reaction_key(&record(row)));
    }
    undated.difference(&dated).cloned().collect()
}

fn custom_emoji_id(emoji: &str) -> Option<i64> {
    let digits = emoji.strip_prefix("custom_")?;
    if digits.is_empty() || digits.len() > 19 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

/// Check newly migrated `custom_emoji.first_seen` values against the database's own `MIN` over
/// `reactions.created_at` and `reaction_history.observed_at` (matching migration 040).
fn check_emoji_first_seen(
    target: &Target,
    tables: &BTreeMap<String, crate::archive::Table>,
    original: Option<&Dump>,
    windows: &[Window],
) -> Result<Vec<String>> {
    let Some(emoji_table) = tables.get("custom_emoji").filter(|t| !t.rows.is_empty()) else {
        return Ok(Vec::new());
    };
    let existing: BTreeSet<i64> = original
        .and_then(|dump| dump.rows.get("custom_emoji"))
        .into_iter()
        .flat_map(Counts::keys)
        .filter_map(|row| {
            record(row)
                .get("document_id")
                .and_then(|cell| cell_text(cell).parse().ok())
        })
        .collect();
    let mut expected = BTreeMap::<i64, Stamp>::new();
    for (table, column) in [
        ("reactions", "created_at"),
        ("reaction_history", "observed_at"),
    ] {
        if !tables.contains_key(table) {
            continue;
        }
        let sql = format!(
            "SELECT emoji, MIN({column}) FROM {table} WHERE emoji LIKE 'custom_%' GROUP BY emoji"
        );
        for row in target.query(&sql)?.rows {
            if let (Some(id), Some(seen)) =
                (custom_emoji_id(cell_text(&row[0])), cell_time(&row[1]))
            {
                expected
                    .entry(id)
                    .and_modify(|cur| *cur = (*cur).min(seen))
                    .or_insert(seen);
            }
        }
    }
    let (Some(doc_idx), Some(seen_idx)) = (
        emoji_table.columns.iter().position(|c| c == "document_id"),
        emoji_table.columns.iter().position(|c| c == "first_seen"),
    ) else {
        return Ok(Vec::new());
    };
    let mut errors = Vec::new();
    for row in &emoji_table.rows {
        let Ok(id) = cell_text(&row[doc_idx]).parse::<i64>() else {
            continue;
        };
        if existing.contains(&id) {
            continue;
        }
        let actual = cell_time(&row[seen_idx]);
        match expected.get(&id) {
            Some(want) if actual == Some(*want) => {}
            Some(_) => {
                errors.push("custom_emoji.first_seen does not match earliest source time".into())
            }
            None if actual.is_some_and(|at| windows.iter().any(|w| w.contains(at))) => {}
            None => errors
                .push("custom_emoji.first_seen without dated source lies outside window".into()),
        }
    }
    errors.sort();
    Ok(errors)
}

/// The time of a 037 baseline, if it lies strictly inside the migration.
fn baseline_clock(cell: &Cell, windows: &[Window]) -> Option<String> {
    let at = cell_time(cell)?;
    // Only CURRENT_TIMESTAMP of SQLite drops the fraction of the start.
    let whole = cell[0] == "text" && cell_text(cell).len() == 19;
    let start = |window: &Window| {
        if whole {
            window.start.floor_second()
        } else {
            window.start
        }
    };
    windows
        .iter()
        .any(|window| start(window) <= at && at <= window.end)
        .then(|| at.iso())
}

/// Read one archive copy completely. With `windows`, hide what the migration wrote as its own
/// time. A value that `original` already had is never hidden.
pub fn dump(
    target: &Target,
    prefixes: &[String],
    windows: &[Window],
    original: Option<&Dump>,
) -> Result<Dump> {
    let found = target
        .contents()
        .with_context(|| format!("cannot read {}", target.url()))?;
    let mut out = Dump {
        checks: found.checks,
        notes: found.notes,
        ..Dump::default()
    };
    let record_of = |columns: &[String], row: &[Cell]| -> Record {
        columns.iter().cloned().zip(row.iter().cloned()).collect()
    };
    let (mut refs, mut errors) = (Refs::new(), Vec::new());
    if let Some(chats) = found
        .tables
        .get("chats")
        .filter(|chats| chats.columns.iter().any(|c| c == "ref"))
    {
        let rows: Vec<_> = chats
            .rows
            .iter()
            .map(|row| record_of(&chats.columns, row))
            .collect();
        (refs, errors) = bind_refs(&rows);
    }
    out.checks.insert("chat_ref_errors".into(), json!(errors));
    let original = original.filter(|_| !windows.is_empty());
    let emoji_errors = if windows.is_empty() {
        Vec::new()
    } else {
        check_emoji_first_seen(target, &found.tables, original, windows)?
    };
    out.checks
        .insert("emoji_first_seen_errors".into(), json!(emoji_errors));
    let mut grant_ref_errors = Vec::new();
    let undated = original.map(undated_baselines).unwrap_or_default();
    for (name, table) in &found.tables {
        let mut columns = table.columns.clone();
        columns.sort();
        out.tables.insert(name.clone(), columns);
        let mut existing = BTreeSet::new();
        for row in original
            .and_then(|dump| dump.rows.get(name))
            .into_iter()
            .flat_map(Counts::keys)
        {
            let times = record(row)
                .into_iter()
                .filter(|(_, cell)| cell_time(cell).is_some());
            existing.extend(times.map(|(column, cell)| (column, cell_text(&cell).to_owned())));
        }
        let mut rows = Counts::new();
        for row in &table.rows {
            let mut row = record_of(&table.columns, row);
            for (column, cell) in &mut row {
                if column.ends_with("_path") && cell[0] == "text" {
                    let value = cell_text(cell);
                    let place = resolve_path(value, &target.media(), prefixes)?;
                    let path = json!([name, column, value, place]).to_string();
                    *out.paths.entry(path).or_default() += 1;
                }
                if column == "allowed_chat_refs"
                    && GRANT_TABLES.contains(&name.as_str())
                    && cell_text(cell).contains("<ref:")
                {
                    grant_ref_errors.push(format!("{name}.allowed_chat_refs contains <ref:"));
                }
                *cell = unbind_cell(cell.take(), &refs);
                let old = (column.clone(), cell_text(cell).to_owned());
                let own_rule = name == "reaction_history" && column == "observed_at";
                if !windows.is_empty() && !own_rule && !existing.contains(&old) {
                    *cell = mask_time(cell.take(), windows);
                }
            }
            // A copied date can lie inside the window of one migration only. It is compared
            // as it is, so only a baseline of an undated reaction is replaced.
            if name == "reaction_history"
                && !undated.is_empty()
                && row["source"] == json!(["text", "baseline"])
                && row["count"] != json!(["int", "0"])
                && undated.contains(&reaction_key(&row))
            {
                if let Some(at) = baseline_clock(&row["observed_at"], windows) {
                    out.baselines.insert(reaction_key(&row), at);
                    row["observed_at"] = json!(["migration-time", "037-baseline"]);
                } else {
                    out.checks
                        .insert("invalid_baseline_time".into(), true.into());
                }
            }
            *rows.entry(row_text(row)).or_default() += 1;
        }
        out.rows.insert(name.clone(), rows);
    }
    grant_ref_errors.sort();
    out.checks
        .insert("grant_ref_errors".into(), json!(grant_ref_errors));
    out.files = files::manifest(&target.backups(), &target.database_files())?;
    Ok(out)
}

fn samples(counts: &Counts) -> Value {
    counts.keys().take(SAMPLES).map(|row| clip(row)).collect()
}

/// Every difference between two dumps.
pub fn diff(left: &Dump, right: &Dump, [a, b]: [&str; 2]) -> Found {
    let mut out = Found::default();
    let tables: BTreeSet<_> = left.tables.keys().chain(right.tables.keys()).collect();
    for table in tables {
        let (ours, theirs) = match (left.tables.get(table), right.tables.get(table)) {
            (Some(ours), Some(theirs)) => (ours, theirs),
            (ours, _) => {
                let side = if ours.is_some() { a } else { b };
                out.findings
                    .push(json!({"kind": "table-only-in", "table": table, "side": side}));
                continue;
            }
        };
        if ours != theirs {
            let only = |x: &Vec<String>, y: &Vec<String>| -> Value {
                x.iter().filter(|name| !y.contains(name)).cloned().collect()
            };
            out.findings.push(json!({
                "kind": "columns", "table": table,
                format!("only_{a}"): only(ours, theirs), format!("only_{b}"): only(theirs, ours),
            }));
            continue;
        }
        let (ours, theirs) = (&left.rows[table], &right.rows[table]);
        let (extra, missing) = (more(ours, theirs), more(theirs, ours));
        if !extra.is_empty() || !missing.is_empty() {
            out.findings.push(json!({
                "kind": "rows", "table": table,
                format!("count_{a}"): total(ours), format!("count_{b}"): total(theirs),
                format!("only_{a}"): total(&extra), format!("only_{b}"): total(&missing),
                format!("sample_{a}"): samples(&extra), format!("sample_{b}"): samples(&missing),
            }));
        }
    }
    let (extra, missing) = (
        more(&left.paths, &right.paths),
        more(&right.paths, &left.paths),
    );
    if !extra.is_empty() || !missing.is_empty() {
        out.findings.push(json!({
            "kind": "media-paths",
            format!("sample_{a}"): samples(&extra), format!("sample_{b}"): samples(&missing),
        }));
    }
    let names: BTreeSet<_> = left.files.keys().chain(right.files.keys()).collect();
    for name in names {
        let (ours, theirs) = (left.files.get(name), right.files.get(name));
        if ours != theirs {
            out.findings
                .push(json!({"kind": "file", "path": name, a: ours, b: theirs}));
        }
    }
    let differ =
        |left: &Map<String, Value>, right: &Map<String, Value>, kind: &str, field: &str| {
            let keys: BTreeSet<_> = left.keys().chain(right.keys()).collect();
            let keys = keys
                .into_iter()
                .filter(|key| left.get(*key) != right.get(*key));
            keys.map(|key| json!({"kind": kind, field: key, a: left.get(key), b: right.get(key)}))
                .collect::<Vec<_>>()
        };
    out.findings
        .extend(differ(&left.checks, &right.checks, "check", "check"));
    out.notes
        .extend(differ(&left.notes, &right.notes, "note", "note"));
    out
}

/// Accept the identity record that only v10 writes: a regular file at the top of the backup
/// folder that Python does not have. Any other extra file stays a finding.
pub fn expect_v10_marker(found: Found) -> Found {
    let marker = |item: &Value| {
        item["kind"] == "file"
            && item["path"] == V10_MARKER
            && item["python"].is_null()
            && item["rust"][0] == "file"
    };
    let (accepted, findings): (Vec<_>, Vec<_>) = found.findings.into_iter().partition(marker);
    let note = |_| json!({"kind": "note", "note": "v10-identity-record", "path": V10_MARKER});
    let notes = found
        .notes
        .into_iter()
        .chain(accepted.into_iter().map(note))
        .collect();
    Found { findings, notes }
}

/// Take the columns that only v10 has out of the Rust dump. Each value must be a ref of 22
/// characters that no other row has. A finding counts bad values and shows none.
pub fn expect_v10_columns(python: &Dump, rust: &mut Dump) -> Found {
    let mut out = Found::default();
    for (table, column) in &V10.columns {
        let has = |dump: &Dump| {
            dump.tables
                .get(table)
                .is_some_and(|names| names.contains(column))
        };
        if !has(rust) || has(python) {
            continue;
        }
        let (mut kept, mut seen) = (Counts::new(), Counts::new());
        let (mut null, mut malformed) = (0, 0);
        for (row, n) in &rust.rows[table] {
            let mut row = record(row);
            let cell = row.shift_remove(column).unwrap_or_default();
            if cell.is_null() {
                null += n;
            } else if cell[0] != "text" || !is_ref(cell_text(&cell)) {
                malformed += n;
            } else {
                *seen.entry(cell_text(&cell).to_owned()).or_default() += n;
            }
            *kept.entry(row_text(row)).or_default() += n;
        }
        let repeated = seen.values().filter(|n| **n > 1).sum();
        let bad = [
            ("null", null),
            ("malformed", malformed),
            ("repeated", repeated),
        ];
        if bad.iter().any(|(_, n)| *n > 0) {
            let mut finding = json!({"kind": "v10-column", "table": table, "column": column});
            for (name, n) in bad.into_iter().filter(|(_, n)| *n > 0) {
                finding[name] = n.into();
            }
            out.findings.push(finding);
        }
        out.notes
            .push(json!({"kind": "note", "note": "v10-column", "table": table, "column": column}));
        rust.rows.insert(table.clone(), kept);
        rust.tables
            .get_mut(table)
            .expect("checked above")
            .retain(|name| name != column);
    }
    out
}

/// Turn the Rust dump into what 9.x would hold: revision 045 only adds empty draft tables.
pub fn expect_v10_revision(rust: &mut Dump) -> Found {
    let mut out = Found::default();
    for table in &V10.tables {
        let rows = rust.rows.remove(table);
        if rust.tables.remove(table).is_none() || rows.is_none_or(|rows| !rows.is_empty()) {
            out.findings
                .push(json!({"kind": "v10-table", "table": table}));
        }
    }
    let only = |revision: &str| {
        Counts::from([(json!({"version_num": ["text", revision]}).to_string(), 1)])
    };
    if rust.rows.get("alembic_version") == Some(&only(V10_REVISION)) {
        rust.rows
            .insert("alembic_version".into(), only(V9_REVISION));
    } else {
        out.findings.push(json!({"kind": "v10-revision"}));
    }
    out.notes
        .push(json!({"kind": "note", "note": "v10-revision"}));
    out
}

/// Set 045 back to 044, as the rollback script does. The draft tables stay.
pub fn restamp(target: &Target) -> Result<()> {
    target.execute(&format!(
        "UPDATE alembic_version SET version_num='{V9_REVISION}' WHERE version_num='{V10_REVISION}'"
    ))
}

/// What must hold for one archive, whatever the other side says.
pub fn own_checks(dump: &Dump, side: &str) -> Vec<Value> {
    let mut out = Vec::new();
    let first = |value: &Value| -> Value {
        value
            .as_array()
            .into_iter()
            .flatten()
            .take(SAMPLES)
            .cloned()
            .collect()
    };
    let mut fail =
        |kind: &str, detail: Value| out.push(json!({"kind": kind, "side": side, "detail": detail}));
    if let Some(found) = dump
        .checks
        .get("integrity")
        .filter(|found| **found != json!(["ok"]))
    {
        fail("integrity", first(found));
    }
    if let Some(found) = dump.checks.get("invalid_baseline_time") {
        fail("invalid-baseline-time", found.clone());
    }
    for (check, kind) in [
        ("chat_ref_errors", "chat-refs"),
        ("emoji_first_seen_errors", "emoji-first-seen"),
        ("grant_ref_errors", "grant-refs"),
        ("sequences_behind_rows", "sequence-behind-rows"),
    ] {
        if let Some(found) = dump.checks.get(check).filter(|found| **found != json!([])) {
            fail(kind, first(found));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    fn at(text: &str) -> Stamp {
        time::read(text).expect(text).at
    }

    fn window() -> Window {
        Window {
            start: at("2026-12-12 10:00:00.5"),
            end: at("2026-12-12 10:00:03"),
        }
    }

    #[test]
    fn a_migration_time_is_hidden_but_its_form_is_not() {
        let mask = |cell: Value| mask_time(cell, &[window()]);
        assert_eq!(
            mask(json!(["text", "2026-12-12 10:00:01"])),
            json!(["migration-time", "9999-99-99 99:99:99"])
        );
        let fraction = mask(json!(["text", "2026-12-12 10:00:01.250000"]));
        assert_eq!(
            fraction,
            json!(["migration-time", "9999-99-99 99:99:99.999999"])
        );
        assert_eq!(
            mask(json!(["datetime", "2026-12-12T10:00:01"])),
            json!(["migration-time", "datetime"])
        );
        for cell in [
            json!(null),
            json!(["text", "2026-12-12 09:59:59"]),
            json!(["text", "2026-12-12 10:00:05"]),
            json!(["text", "2026-12-12 10:00:01Z"]),
            json!(["text", "at 2026-12-12 10:00:01"]),
            json!(["bytes", "2026-12-12 10:00:01"]),
            json!(["int", "20261212"]),
        ] {
            assert_eq!(mask(cell.clone()), cell);
        }
    }

    #[test]
    fn refs_are_bound_to_their_chat_and_bad_ones_are_named() {
        let (one, two) = ("a".repeat(22), "b".repeat(22));
        let chat = |account: &str, id: &str, r: Value| -> Record {
            [
                ("account_id", json!(["int", account])),
                ("id", json!(["int", id])),
                ("ref", r),
            ]
            .map(|(key, cell)| (key.to_owned(), cell))
            .into_iter()
            .collect()
        };
        let good = [
            chat("1", "-5", json!(["text", one])),
            chat("2", "-5", json!(["text", two])),
        ];
        let (refs, errors) = bind_refs(&good);
        assert_eq!(
            (refs[&one].as_str(), refs[&two].as_str(), errors.len()),
            ("<ref:1:-5>", "<ref:2:-5>", 0)
        );
        let text = format!("[\"{one}\", \"x{two}\"] /c/{two}?a");
        assert_eq!(
            unbind(&text, &refs),
            format!("[\"<ref:1:-5>\", \"x{two}\"] /c/<ref:2:-5>?a")
        );
        for bad in [
            vec![chat("1", "1", json!(null))],
            vec![chat("1", "1", json!(["text", "short"]))],
            vec![chat("1", "1", json!(["bytes", one]))],
            vec![
                chat("1", "1", json!(["text", one])),
                chat("1", "2", json!(["text", one])),
            ],
            vec![
                chat("1", "1", json!(["text", one])),
                chat("1", "1", json!(["text", two])),
            ],
        ] {
            assert_eq!(bind_refs(&bad).1.len(), 1, "{bad:?}");
        }
    }

    #[test]
    fn a_media_path_is_followed_inside_its_own_copy() {
        let folder = tempfile::tempdir().unwrap();
        let media = folder.path().join("media");
        fs::create_dir_all(media.join("7")).unwrap();
        fs::write(media.join("7/a.jpg"), b"a").unwrap();
        fs::write(folder.path().join("secret"), b"s").unwrap();
        for (name, target) in [
            ("link", "a.jpg"),
            ("gone", "../none"),
            ("out", "../../secret"),
        ] {
            symlink(target, media.join("7").join(name)).unwrap();
        }
        let prefixes = ["/data/backups/media".to_owned(), "/old/".to_owned()];
        let place = |value: &str| resolve_path(value, &media, &prefixes).unwrap();
        let hash = files::sha256(&media.join("7/a.jpg")).unwrap();
        for (value, expected) in [
            ("7/a.jpg", json!(["file", hash, null])),
            ("/data/backups/media/7/a.jpg", json!(["file", hash, null])),
            ("/old/7/link", json!(["file", hash, "a.jpg"])),
            ("/data/backups/media", json!(["dir", null])),
            ("", json!(["dir", null])),
            ("7/none.jpg", json!(["missing"])),
            ("7/gone", json!(["dangling", "../none"])),
            ("7/out", json!(["escapes", "../../secret"])),
            ("7/../../secret", json!(["escapes"])),
            ("/data/backups/media2/7/a.jpg", json!(["external"])),
            ("/etc/passwd", json!(["external"])),
        ] {
            assert_eq!(place(value), expected, "{value}");
        }
    }

    fn base() -> Dump {
        let row = json!({"id": ["int", "1"], "text": ["text", "a"]}).to_string();
        Dump {
            tables: BTreeMap::from([("t".into(), vec!["id".into(), "text".into()])]),
            rows: BTreeMap::from([("t".into(), Counts::from([(row, 2)]))]),
            paths: Counts::from([("p".into(), 1)]),
            files: Manifest::from([("media/a".into(), json!(["file", "0o644", 1, "x"]))]),
            checks: json!({"integrity": ["ok"]}).as_object().unwrap().clone(),
            notes: json!({"zone": "UTC"}).as_object().unwrap().clone(),
            baselines: Baselines::new(),
        }
    }

    #[test]
    fn every_kind_of_difference_is_a_finding() {
        let kinds = |change: fn(&mut Dump)| {
            let (left, mut right) = (base(), base());
            change(&mut right);
            let ab = diff(&left, &right, ["a", "b"]);
            let ba = diff(&right, &left, ["a", "b"]);
            assert_eq!(ab.findings.len(), ba.findings.len());
            let kinds: Vec<_> = ab
                .findings
                .iter()
                .map(|item| item["kind"].as_str().unwrap().to_owned())
                .collect();
            (kinds.join(" "), ab.notes.len())
        };
        let swap = |dump: &mut Dump, from: &str, to: &str| {
            let rows = dump.rows.remove("t").unwrap();
            let rows = rows
                .into_iter()
                .map(|(row, n)| (row.replacen(from, to, 1), n))
                .collect();
            dump.rows.insert("t".into(), rows);
        };
        assert_eq!(kinds(|_| {}), (String::new(), 0));
        for (change, expected) in [
            (
                (|dump| drop(dump.tables.remove("t"))) as fn(&mut Dump),
                "table-only-in",
            ),
            (
                |dump| dump.tables.get_mut("t").unwrap().push("x".into()),
                "columns",
            ),
            (
                |dump| *dump.rows.get_mut("t").unwrap().values_mut().next().unwrap() = 1,
                "rows",
            ),
            (|dump| dump.rows.get_mut("t").unwrap().clear(), "rows"),
            (|dump| dump.paths.clear(), "media-paths"),
            (|dump| dump.files.clear(), "file"),
            (
                |dump| dump.files.get_mut("media/a").unwrap()[1] = "0o600".into(),
                "file",
            ),
            (|dump| dump.checks["integrity"] = json!(["bad"]), "check"),
        ] {
            assert_eq!(kinds(change).0, expected);
        }
        assert_eq!(
            kinds(|dump| dump.notes["zone"] = "CET".into()),
            (String::new(), 1)
        );
        for (from, to) in [
            ("\"a\"", "\"b\""),
            ("\"a\"", "\"\""),
            ("\"int\"", "\"text\""),
            ("[\"text\",\"a\"]", "null"),
        ] {
            let (left, mut right) = (base(), base());
            swap(&mut right, from, to);
            let found = diff(&left, &right, ["a", "b"]).findings;
            assert_eq!(
                (found.len(), &found[0]["only_a"], &found[0]["only_b"]),
                (1, &json!(2), &json!(2)),
                "{from} {to}"
            );
        }
    }

    #[test]
    fn only_the_identity_record_of_v10_is_accepted() {
        let file = json!(["file", "0o644", 5, "x"]);
        let verdict = |path: &str, python: Value, rust: Value| {
            let item = json!({"kind": "file", "path": path, "python": python, "rust": rust});
            let found = expect_v10_marker(Found {
                findings: vec![item],
                notes: vec![],
            });
            (found.findings.len(), found.notes.len())
        };
        assert_eq!(verdict(V10_MARKER, json!(null), file.clone()), (0, 1));
        assert_eq!(verdict(V10_MARKER, file.clone(), json!(null)), (1, 0));
        assert_eq!(
            verdict(V10_MARKER, file.clone(), json!(["file", "0o644", 6, "y"])),
            (1, 0)
        );
        assert_eq!(
            verdict(V10_MARKER, json!(null), json!(["symlink", "x"])),
            (1, 0)
        );
        assert_eq!(
            verdict(&format!("media/{V10_MARKER}"), json!(null), file.clone()),
            (1, 0)
        );
        assert_eq!(verdict("other.json", json!(null), file), (1, 0));
    }

    /// A v10 archive with these refs in `chat_folders`, and the same archive as 9.x has it.
    fn folders(refs: &[Value]) -> (Dump, Dump) {
        let (mut python, mut rust) = (Dump::default(), Dump::default());
        let (mut ours, mut theirs) = (Counts::new(), Counts::new());
        for (id, r) in refs.iter().enumerate() {
            let id = json!(["int", id.to_string()]);
            ours.insert(json!({"id": id}).to_string(), 1);
            theirs.insert(json!({"id": id, "ref": r}).to_string(), 1);
        }
        python
            .tables
            .insert("chat_folders".into(), vec!["id".into()]);
        python.rows.insert("chat_folders".into(), ours);
        rust.tables
            .insert("chat_folders".into(), vec!["id".into(), "ref".into()]);
        rust.rows.insert("chat_folders".into(), theirs);
        for table in &V10.tables {
            rust.tables.insert(table.clone(), vec!["id".into()]);
            rust.rows.insert(table.clone(), Counts::new());
        }
        for (dump, revision) in [(&mut python, "044"), (&mut rust, "045")] {
            dump.tables
                .insert("alembic_version".into(), vec!["version_num".into()]);
            let row = json!({"version_num": ["text", revision]}).to_string();
            dump.rows
                .insert("alembic_version".into(), Counts::from([(row, 1)]));
        }
        (python, rust)
    }

    #[test]
    fn the_new_column_needs_a_good_ref_in_every_row() {
        let (one, two) = (
            json!(["text", "a".repeat(22)]),
            json!(["text", "b".repeat(22)]),
        );
        for (refs, bad) in [
            (vec![one.clone(), two.clone()], json!(null)),
            (vec![one.clone(), one.clone()], json!({"repeated": 2})),
            (vec![one.clone(), json!(null)], json!({"null": 1})),
            (
                vec![one.clone(), json!(["text", ""])],
                json!({"malformed": 1}),
            ),
            (
                vec![one.clone(), json!(["bytes", "b".repeat(22)])],
                json!({"malformed": 1}),
            ),
        ] {
            let (python, mut rust) = folders(&refs);
            let mut found = expect_v10_revision(&mut rust);
            found.add(expect_v10_columns(&python, &mut rust));
            assert_eq!(diff(&python, &rust, ["python", "rust"]), Found::default());
            assert_eq!(found.notes.len(), 2);
            if bad.is_null() {
                assert_eq!(found.findings, [json!(null); 0]);
            } else {
                let (key, n) = bad.as_object().unwrap().iter().next().unwrap();
                assert_eq!((found.findings.len(), &found.findings[0][key]), (1, n));
            }
        }
    }

    #[test]
    fn a_used_draft_table_or_another_revision_is_a_finding() {
        let found = |change: fn(&mut Dump)| {
            let (_, mut rust) = folders(&[json!(["text", "a".repeat(22)])]);
            change(&mut rust);
            expect_v10_revision(&mut rust).findings
        };
        assert!(found(|_| {}).is_empty());
        let used = found(|dump| {
            dump.rows.get_mut("drafts").unwrap().insert("{}".into(), 1);
        });
        assert_eq!(used, [json!({"kind": "v10-table", "table": "drafts"})]);
        let gone = found(|dump| drop(dump.tables.remove("draft_versions")));
        assert_eq!(
            gone,
            [json!({"kind": "v10-table", "table": "draft_versions"})]
        );
        for change in [
            (|dump| drop(dump.rows.remove("alembic_version"))) as fn(&mut Dump),
            |dump| dump.rows.get_mut("alembic_version").unwrap().clear(),
            |dump| {
                let revisions = dump.rows.get_mut("alembic_version").unwrap();
                revisions.insert("{}".into(), 1);
            },
        ] {
            assert_eq!(found(change), [json!({"kind": "v10-revision"})]);
        }
    }

    #[test]
    fn one_archive_alone_can_be_wrong() {
        let kinds = |checks: Value| {
            let dump = Dump {
                checks: checks.as_object().unwrap().clone(),
                ..Dump::default()
            };
            let found = own_checks(&dump, "rust");
            found
                .iter()
                .map(|item| item["kind"].as_str().unwrap().to_owned())
                .collect::<Vec<_>>()
                .join(" ")
        };
        assert_eq!(
            kinds(json!({"integrity": ["ok"], "chat_ref_errors": [], "sequences_behind_rows": []})),
            ""
        );
        assert_eq!(kinds(json!({"integrity": ["row 1 missing"]})), "integrity");
        assert_eq!(kinds(json!({"integrity": []})), "integrity");
        assert_eq!(
            kinds(json!({"invalid_baseline_time": true})),
            "invalid-baseline-time"
        );
        assert_eq!(kinds(json!({"chat_ref_errors": ["x"]})), "chat-refs");
        assert_eq!(
            kinds(json!({"sequences_behind_rows": [["s", "t", "id", 1, 2]]})),
            "sequence-behind-rows"
        );
    }

    #[test]
    fn an_undated_reaction_gets_the_time_of_its_own_migration() {
        let folder = tempfile::tempdir().unwrap();
        let target = Target::sqlite(folder.path());
        fs::create_dir_all(target.media()).unwrap();
        let crate::archive::Store::Sqlite(file) = &target.store else {
            unreachable!()
        };
        rusqlite::Connection::open(file)
            .unwrap()
            .execute_batch(
                "CREATE TABLE reaction_history (account_id, chat_id, message_id, emoji, count, source, observed_at);
                 INSERT INTO reaction_history VALUES (1, 7, 1, 'x', 2, 'baseline', '2026-12-12 10:00:01'),
                     (1, 7, 2, 'x', 2, 'baseline', '2026-12-12 10:00:01')",
            )
            .unwrap();
        let reaction = |message: &str, created: Value| {
            let cell = |kind: &str, text: &str| json!([kind, text]);
            json!({"chat_id": cell("int", "7"), "created_at": created, "emoji": cell("text", "x"),
                   "message_id": cell("int", message), "removed_at": null})
            .to_string()
        };
        // Only the first reaction has no date, so only its baseline may move.
        let rows = Counts::from([
            (reaction("1", json!(null)), 1),
            (reaction("2", json!(["text", "2026-12-12 10:00:01"])), 1),
        ]);
        let original = Dump {
            rows: BTreeMap::from([("reactions".into(), rows)]),
            ..Dump::default()
        };
        let found = dump(&target, &[], &[window()], Some(&original)).unwrap();
        let text = found.rows["reaction_history"]
            .keys()
            .cloned()
            .collect::<String>();
        assert_eq!(
            (
                text.matches("037-baseline").count(),
                text.matches("2026-12-12 10:00:01").count()
            ),
            (1, 1)
        );
        let key = ["1", "7", "1", "x"].map(str::to_owned);
        assert_eq!(
            found.baselines,
            Baselines::from([(key, "2026-12-12T10:00:01".into())])
        );
        assert!(!found.checks.contains_key("invalid_baseline_time"));
        // Outside the window the baseline is wrong, and nothing is hidden.
        let late = Window {
            start: at("2026-12-12 10:00:02"),
            end: at("2026-12-12 10:00:03"),
        };
        let found = dump(&target, &[], &[late], Some(&original)).unwrap();
        assert_eq!(found.checks["invalid_baseline_time"], true);
        assert!(found.baselines.is_empty());
    }

    #[test]
    fn postgres_two_digit_offsets_are_parsed_as_datetime_cells() {
        let utc = at("2026-12-12 10:00:01");
        assert_eq!(
            cell_time(&json!(["datetime", "2026-12-12T10:00:01+00"])),
            Some(utc)
        );
        assert_eq!(
            cell_time(&json!(["datetime", "2026-12-12T12:00:01+02"])),
            Some(utc)
        );
        assert_eq!(cell_time(&json!(["text", "2026-12-12T12:00:01+02"])), None);
    }

    #[test]
    fn json_raw_cells_do_not_substitute_chat_refs() {
        let refs = Refs::from([
            ("1111111111111111111111".to_owned(), "<chat 1:7>".to_owned()),
            ("2222222222222222222222".to_owned(), "<chat 1:7>".to_owned()),
        ]);
        let a = json!(["json-raw", r#"{"n":1111111111111111111111}"#]);
        let b = json!(["json-raw", r#"{"n":2222222222222222222222}"#]);
        assert_eq!(unbind_cell(a.clone(), &refs), a);
        assert_eq!(unbind_cell(b.clone(), &refs), b);
        assert_ne!(unbind_cell(a, &refs), unbind_cell(b, &refs));
    }

    #[test]
    fn custom_emoji_first_seen_matches_source_min_or_window() {
        let make = |sql: &str| {
            let folder = tempfile::tempdir().unwrap();
            let target = Target::sqlite(folder.path());
            fs::create_dir_all(target.media()).unwrap();
            let crate::archive::Store::Sqlite(file) = &target.store else {
                unreachable!()
            };
            rusqlite::Connection::open(file)
                .unwrap()
                .execute_batch(sql)
                .unwrap();
            (folder, target)
        };
        let schema = "CREATE TABLE reactions (account_id, chat_id, message_id, emoji, count, created_at, removed_at);
            CREATE TABLE reaction_history (account_id, chat_id, message_id, emoji, count, source, observed_at);
            CREATE TABLE custom_emoji (document_id, first_seen);";

        // Matching DB MIN passes (including SQLite text MIN order T vs space).
        let (_f1, good) = make(&format!(
            "{schema}
             INSERT INTO reactions VALUES
               (1, 7, 1, 'custom_73', 1, '2020-01-01T00:00:00.123456', NULL),
               (1, 7, 1, 'custom_73', 1, '2020-01-01 01:00:00.123456', NULL);
             INSERT INTO custom_emoji VALUES (73, '2020-01-01 01:00:00.123456');"
        ));
        let d = dump(&good, &[], &[window()], None).unwrap();
        assert!(
            own_checks(&d, "rust").is_empty(),
            "{:?}",
            own_checks(&d, "rust")
        );

        // Migration-clock time in first_seen where a real one exists fails own_checks even if masked.
        let (_f2, wrong) = make(&format!(
            "{schema}
             INSERT INTO reactions VALUES (1, 7, 1, 'custom_73', 1, '2020-01-01 00:00:00', NULL);
             INSERT INTO custom_emoji VALUES (73, '2026-12-12 10:00:01.000000');"
        ));
        let d = dump(&wrong, &[], &[window()], None).unwrap();
        assert!(
            own_checks(&d, "rust")
                .iter()
                .any(|f| f["kind"] == "emoji-first-seen"),
            "{:?}",
            own_checks(&d, "rust")
        );

        // No source row: inside window passes, outside window fails.
        let (_f3, in_win) = make(&format!(
            "{schema}
             INSERT INTO custom_emoji VALUES (73, '2026-12-12 10:00:01.000000');"
        ));
        assert!(own_checks(&dump(&in_win, &[], &[window()], None).unwrap(), "rust").is_empty());
        let (_f4, out_win) = make(&format!(
            "{schema}
             INSERT INTO custom_emoji VALUES (73, '2020-01-01 00:00:00.000000');"
        ));
        assert!(
            own_checks(&dump(&out_win, &[], &[window()], None).unwrap(), "rust")
                .iter()
                .any(|f| f["kind"] == "emoji-first-seen")
        );
    }

    #[test]
    fn literal_ref_placeholder_in_any_grant_table_fails() {
        let one = "a".repeat(22);
        let make = |sql: &str| {
            let folder = tempfile::tempdir().unwrap();
            let target = Target::sqlite(folder.path());
            fs::create_dir_all(target.media()).unwrap();
            let crate::archive::Store::Sqlite(file) = &target.store else {
                unreachable!()
            };
            rusqlite::Connection::open(file)
                .unwrap()
                .execute_batch(sql)
                .unwrap();
            (folder, target)
        };
        let schema = "CREATE TABLE chats (account_id, id, ref);
            CREATE TABLE viewer_accounts (id, allowed_chat_refs);
            CREATE TABLE viewer_sessions (token, allowed_chat_refs);
            CREATE TABLE viewer_tokens (id, allowed_chat_refs);
            CREATE TABLE push_subscriptions (id, allowed_chat_refs);";

        for (table, row) in [
            ("viewer_accounts", "(1, '[\"<ref:1:1001>\"]')"),
            ("viewer_sessions", "('s1', '[\"<ref:1:1001>\"]')"),
            ("viewer_tokens", "(1, '[\"<ref:1:1001>\"]')"),
            ("push_subscriptions", "(1, '[\"<ref:1:1001>\"]')"),
        ] {
            let (_f, bad) = make(&format!(
                "{schema}
                 INSERT INTO chats VALUES (1, 1001, '{one}');
                 INSERT INTO {table} VALUES {row};"
            ));
            let d = dump(&bad, &[], &[], None).unwrap();
            let oc = own_checks(&d, "rust");
            assert!(
                oc.iter().any(|f| f["kind"] == "grant-refs"),
                "{table}: {oc:?}"
            );
        }

        // Valid refs and NULL pass without grant-refs findings.
        let (_f, ok) = make(&format!(
            "{schema}
             INSERT INTO chats VALUES (1, 1001, '{one}');
             INSERT INTO viewer_accounts VALUES (1, '[\"{one}\"]'), (2, NULL);"
        ));
        assert!(own_checks(&dump(&ok, &[], &[], None).unwrap(), "rust").is_empty());
    }
}
