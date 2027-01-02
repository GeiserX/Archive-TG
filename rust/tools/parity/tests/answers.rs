// SPDX-License-Identifier: GPL-3.0-or-later
//! The checks of the viewer answers can fail: every planted change of a ref, a value, the
//! fixture, a byte or the copied archive is reported, and nothing else is.
#![cfg(unix)]

use std::collections::BTreeSet;
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::Path;
use std::process::Command;
use std::time::Duration;

use rusqlite::Connection;
use serde_json::{Value, json};
use ta_parity::answers::{
    self, Answers, BIG_ID, BUILTIN, DISCOVERY, FOLDERS, LOGIN, MEDIA_CAP, MISS, SEED, Set,
    align_times, bind, blob as hashed, bound, chat_search_url, chat_url, chats_of, copies_differ,
    count_url, media_url, media_urls, messages_url, migration_time, search_url, verify,
};
use ta_parity::archive::Target;
use ta_parity::dump::{Baselines, Found};
use ta_parity::files::manifest;
use ta_parity::json::{first_diff, size};
use ta_parity::shapes::{expect_added, listed_accounts};
use ta_parity::time::{Window, read};
use ta_parity::viewers::{
    ENGINES, Running, SIDES, check_with, clone, database, every_clone, fingerprint,
};

const REF_A: &str = "AAAAAAAAAAAAAAAAAAAAAa";
const REF_B: &str = "bbbbbbbbbbbbbbbbbbbbbb";
const REF_C: &str = "C-_C-_C-_C-_C-_C-_C-_c";
const GROUP: &str = "gggggggggggggggggggggg";
const SAMPLE: &[u8] = b"sample archive\n";

fn window(start: &str, end: &str) -> Window {
    let at = |text: &str| read(text).expect(text).at;
    Window {
        start: at(start),
        end: at(end),
    }
}

/// The migration of each copy.
fn windows() -> [Vec<Window>; 2] {
    [
        vec![window("2026-12-12 10:00:00", "2026-12-12 10:00:02")],
        vec![window("2026-12-12 11:00:00", "2026-12-12 11:00:02")],
    ]
}

fn answer(status: u16, body: Value, kind: &str) -> Value {
    json!({"status": status, "body": body, "headers": {"content-type": [kind]}})
}

fn ok(body: Value) -> Value {
    answer(200, body, "application/json")
}

fn gone() -> Value {
    answer(404, json!({"detail": "File not found"}), "application/json")
}

fn blob(data: &[u8]) -> Value {
    answer(200, hashed(data), "text/plain")
}

/// What a correct viewer answers on an upgraded archive of seed.py.
fn seed_answers(r: &str, native: bool) -> Answers {
    let row = json!({"id": 7, "account_id": 1, "ref": r, "type": "private", "title": "Sample"});
    let file = media_url(r, "1_document");
    let media = json!({"id": "1_document", "url": file, "type": "document"});
    let at = if native {
        "2024-01-02T12:00:00Z"
    } else {
        "2024-01-02T12:00:00"
    };
    let messages = json!([
        {"id": 2, "text": "Sample orchard 2", "media": null, "created_at": at},
        {"id": 1, "text": "Sample orchard 1", "media": media, "created_at": at},
    ]);
    let group = json!({"id": -42, "account_id": 1, "ref": GROUP});
    let list =
        json!({"chats": [row, group], "total": 2, "limit": 1000, "offset": 0, "has_more": false});
    let party = json!([{"id": 1, "text": "Mañana 雨", "media": null,
                        "reactions": [{"emoji": "🎉", "count": 3}]}]);
    let hits = json!([{"id": 2, "chat": {"ref": r}}, {"id": 1, "chat": {"ref": r}}]);
    Answers::from([
        (LOGIN.into(), ok(json!({"success": true}))),
        (DISCOVERY.into(), ok(list)),
        (messages_url(GROUP), ok(party)),
        (
            "/api/accounts".into(),
            ok(json!([{"id": 1, "created_at": "2026-12-12 10:00:01"}])),
        ),
        (chat_url(r), ok(row)),
        (messages_url(r), ok(messages.clone())),
        (chat_search_url(r, "orchard"), ok(messages)),
        (count_url(r, "orchard"), ok(json!({"count": 2}))),
        (
            search_url("orchard", Some(100)),
            ok(json!({"indexed": true, "results": hits})),
        ),
        (
            search_url(MISS, None),
            ok(json!({"indexed": true, "results": []})),
        ),
        (file.clone(), blob(SAMPLE)),
        (file + "?download=1", blob(SAMPLE)),
        (media_url(r, "2_document"), gone()),
    ])
}

/// The place in a body, for a change.
fn body<'a>(answers: &'a mut Answers, url: &str) -> &'a mut Value {
    &mut answers.get_mut(url).expect(url)["body"]
}

fn list(value: &mut Value) -> &mut Vec<Value> {
    value.as_array_mut().expect("a list")
}

fn named(found: &[Value], key: &str) -> BTreeSet<String> {
    found
        .iter()
        .map(|item| item[key].as_str().unwrap_or("null").to_owned())
        .collect()
}

fn names(all: &[&str]) -> BTreeSet<String> {
    all.iter().map(|name| (*name).to_owned()).collect()
}

// Refs and times.

#[test]
fn a_ref_belongs_to_one_chat() {
    let text = |r: &str| Value::from(r);
    let (refs, errors) = bind(&[(text(REF_A), Some((1, 7))), (text(REF_B), Some((2, 7)))]);
    assert_eq!(json!(refs), json!({REF_A: "<ref:1:7>", REF_B: "<ref:2:7>"}));
    assert!(errors.is_empty());
    for bad in [
        vec![(text("short"), Some((1, 7)))],
        vec![(Value::Null, Some((1, 7)))],
        vec![(text(REF_A), None)],
        vec![(text(REF_A), Some((1, 7))), (text(REF_A), Some((1, 8)))],
        vec![(text(REF_A), Some((1, 7))), (text(REF_B), Some((1, 7)))],
    ] {
        assert_eq!(bind(&bad).1.len(), 1, "{bad:?}");
    }
    let chats = json!({"chats": [{"ref": REF_A, "account_id": 1, "id": 7}]});
    assert_eq!(
        chats_of(Some(&ok(chats.clone()))),
        [(text(REF_A), Some((1, 7)))]
    );
    assert_eq!(chats_of(Some(&answer(500, chats, "application/json"))), []);
    assert_eq!(chats_of(None), []);
}

#[test]
fn only_known_refs_are_replaced() {
    let refs = answers::Refs::from([(REF_A.to_owned(), "<ref:1:7>".to_owned())]);
    let value = json!({"ref": REF_A, "url": format!("/media/{REF_A}/1_document"), "unknown": REF_B,
                       "longer": format!("{REF_A}x"), "list": [REF_A, 5, null, true]});
    let wanted = json!({"ref": "<ref:1:7>", "url": "/media/<ref:1:7>/1_document", "unknown": REF_B,
                        "longer": format!("{REF_A}x"), "list": ["<ref:1:7>", 5, null, true]});
    assert_eq!(bound(&value, &refs), wanted);
}

#[test]
fn only_a_time_of_the_migration_is_hidden() {
    let short = [window("2026-12-12 10:00:00", "2026-12-12 10:00:03")];
    for (text, wanted) in [
        (
            "2026-12-12 10:00:01",
            Some("<migration-time 9999-99-99 99:99:99>"),
        ),
        (
            "2026-12-12T10:00:01",
            Some("<migration-time 9999-99-99T99:99:99>"),
        ),
        (
            "2026-12-12T10:00:02.5+00:00",
            Some("<migration-time 9999-99-99T99:99:99.9+99:99>"),
        ),
        (
            "2026-12-12T10:00:02Z",
            Some("<migration-time 9999-99-99T99:99:99Z>"),
        ),
        ("2026-12-12T10:00:01+00", None),
        ("2026-12-12 10:00:09", None),
        ("2024-01-02T12:00:00", None),
        ("at 2026-12-12 10:00:01 it ran", None),
    ] {
        assert_eq!(migration_time(text, &short).as_deref(), wanted, "{text}");
    }
    assert_eq!(migration_time("2026-12-12 10:00:01", &[]), None);
    // Digits below a microsecond are never hidden.
    for digits in 1..=9 {
        let text = format!("2026-12-12T10:00:01.{}", "1".repeat(digits));
        assert_eq!(
            migration_time(&text, &short).is_some(),
            digits <= 6,
            "{text}"
        );
    }
    // A stored time may have no fraction, so the window covers whole seconds.
    let broken = [window("2026-12-12 10:00:00.500000", "2026-12-12 10:00:03")];
    for (text, inside) in [
        ("2026-12-12 10:00:00", true),
        ("2026-12-12T10:00:04", true),
        ("2026-12-12 10:00:05", false),
        ("2026-12-12 09:59:59", false),
    ] {
        assert_eq!(migration_time(text, &broken).is_some(), inside, "{text}");
    }
}

// What the fixtures must show.

#[test]
fn correct_answers_of_both_fixtures_pass() {
    assert_eq!(
        verify(Some(&SEED), &seed_answers(REF_A, false)),
        [] as [Value; 0]
    );
    let (r, key) = (REF_C, format!("{BIG_ID}_document"));
    let row = json!({"id": 1001, "account_id": 1, "ref": r});
    let other = json!({"id": -2002, "account_id": 1, "ref": REF_B});
    let plain = json!({"id": 1, "text": "orchard plain"});
    let messages = json!([plain, {"id": 3, "text": "deleted later"},
                          {"id": BIG_ID, "text": "big identifier", "media": {"id": key}}]);
    let hits = json!([{"id": 1, "chat": {"ref": r}}]);
    let photo = blob(b"synthetic photo one\n");
    let found = Answers::from([
        (LOGIN.into(), ok(json!({}))),
        (
            DISCOVERY.into(),
            ok(json!({"chats": [row, other], "total": 2, "has_more": false})),
        ),
        (chat_url(r), ok(row)),
        (messages_url(r), ok(messages)),
        (chat_search_url(r, "orchard"), ok(json!([plain]))),
        (count_url(r, "orchard"), ok(json!({"count": 1}))),
        (
            search_url("orchard", Some(100)),
            ok(json!({"indexed": true, "results": hits})),
        ),
        (
            search_url(MISS, None),
            ok(json!({"indexed": true, "results": []})),
        ),
        (media_url(r, &key), photo.clone()),
        (media_url(r, &key) + "?download=1", photo),
        (media_url(r, "3_photo"), gone()),
    ]);
    assert_eq!(verify(Some(&BUILTIN), &found), [] as [Value; 0]);
}

/// A change of correct answers, and the check that must report it.
type Plant = (&'static str, fn(&mut Answers));

#[test]
fn every_planted_change_of_the_fixture_is_reported() {
    let plants: [Plant; 23] = [
        ("chat-list", |a| {
            *body(a, DISCOVERY) = json!({"chats": [], "total": 0, "has_more": false})
        }),
        ("chat-ref", |a| {
            body(a, DISCOVERY)["chats"][0]["ref"] = "sample-room".into()
        }),
        ("chat-count", |a| {
            list(&mut body(a, DISCOVERY)["chats"])
                .push(json!({"id": 8, "account_id": 1, "ref": REF_B}));
            body(a, DISCOVERY)["total"] = 3.into();
        }),
        ("group-media", |a| {
            body(a, &messages_url(GROUP))[0]["media"] = json!({"id": "1_document"})
        }),
        ("group-reactions", |a| {
            body(a, &messages_url(GROUP))[0]["reactions"][0]["count"] = 1.into()
        }),
        ("private-reactions", |a| {
            body(a, &messages_url(REF_A))[1]["reactions"] = json!([{"emoji": "🎉", "count": 3}]);
        }),
        ("fixture-chat", |a| {
            body(a, DISCOVERY)["chats"][0]["account_id"] = 2.into()
        }),
        ("message", |a| {
            drop(list(body(a, &messages_url(REF_A))).pop())
        }),
        ("message-text", |a| {
            body(a, &messages_url(REF_A))[0]["text"] = "Sample orchard".into()
        }),
        ("message-set", |a| {
            list(body(a, &messages_url(REF_A))).push(json!({"id": 3, "text": "x"}))
        }),
        ("message-media", |a| {
            body(a, &messages_url(REF_A))[1]["media"] = Value::Null
        }),
        ("message", |a| *body(a, &messages_url(REF_A)) = json!([])),
        ("chat-search", |a| {
            *body(a, &chat_search_url(REF_A, "orchard")) = json!([])
        }),
        ("chat-search-count", |a| {
            *body(a, &count_url(REF_A, "orchard")) = json!({"count": 0})
        }),
        ("search", |a| {
            body(a, &search_url("orchard", Some(100)))["indexed"] = false.into()
        }),
        ("search", |a| {
            drop(list(&mut body(a, &search_url("orchard", Some(100)))["results"]).pop())
        }),
        ("search", |a| {
            body(a, &search_url("orchard", Some(100)))["results"][0]["chat"]["ref"] = REF_B.into();
        }),
        ("search-miss", |a| {
            body(a, &search_url(MISS, None))["results"] = json!([{"id": 1}])
        }),
        ("attachment", |a| {
            drop(a.insert(media_url(REF_A, "1_document"), blob(b"sample archivE\n")))
        }),
        ("attachment", |a| {
            drop(a.insert(media_url(REF_A, "1_document") + "?download=1", gone()))
        }),
        ("attachment-absent", |a| {
            drop(a.insert(media_url(REF_A, "2_document"), blob(b"")))
        }),
        ("login", |a| {
            a.get_mut(LOGIN).unwrap()["status"] = 401.into()
        }),
        ("chat-list", Answers::clear),
    ];
    for (number, (check, change)) in plants.into_iter().enumerate() {
        let mut found = seed_answers(REF_A, false);
        change(&mut found);
        let problems = verify(Some(&SEED), &found);
        assert!(
            named(&problems, "check").contains(check),
            "{number} {check}: {problems:?}"
        );
        assert!(
            !json!(problems).to_string().contains("orchard"),
            "a finding shows a message"
        );
    }
}

// The copy of Python against the copy of Rust.

fn set(answers: Answers) -> Set {
    let plan = answers
        .keys()
        .filter(|url| *url != LOGIN)
        .cloned()
        .collect();
    Set {
        plan,
        answers,
        dropped: 0,
    }
}

fn across(rust: Answers, windows: &[Vec<Window>; 2]) -> Vec<Value> {
    let sets = [&set(seed_answers(REF_A, false)), &set(rust)];
    copies_differ(false, sets, windows, false, &Default::default())
}

const NO_WINDOWS: [Vec<Window>; 2] = [Vec::new(), Vec::new()];

#[test]
fn copies_may_differ_only_in_their_refs() {
    assert!(across(seed_answers(REF_B, false), &NO_WINDOWS).is_empty());
    let changes: [fn(&mut Answers); 4] = [
        |a| drop(a.insert(media_url(REF_B, "1_document"), blob(b"other"))),
        |a| body(a, &messages_url(REF_B))[0]["id"] = "2".into(),
        |a| body(a, &messages_url(REF_B))[0]["created_at"] = "2024-01-02 12:00:00".into(),
        |a| a.get_mut(DISCOVERY).unwrap()["headers"]["x-extra"] = json!(["1"]),
    ];
    for (number, change) in changes.into_iter().enumerate() {
        let mut rust = seed_answers(REF_B, false);
        change(&mut rust);
        assert_eq!(across(rust, &NO_WINDOWS).len(), 1, "{number}");
    }
}

#[test]
fn a_ref_of_another_chat_is_reported() {
    let mut rust = seed_answers(REF_B, false);
    body(&mut rust, DISCOVERY)["chats"][0]["id"] = 8.into();
    let found = across(rust, &NO_WINDOWS);
    assert!(named(&found, "url").contains(DISCOVERY), "{found:?}");
    assert!(
        named(&found, "detail").contains("different questions"),
        "{found:?}"
    );
}

#[test]
fn a_migration_time_must_lie_in_the_window_of_its_own_copy() {
    let mut rust = seed_answers(REF_B, false);
    // Both migrations in the same second leave equal times, which need no window.
    assert!(across(rust.clone(), &windows()).is_empty());
    body(&mut rust, "/api/accounts")[0]["created_at"] = "2026-12-12 11:00:01".into();
    assert!(across(rust.clone(), &windows()).is_empty());
    let [python, other] = windows();
    assert_eq!(
        named(&across(rust, &[other, python]), "url"),
        names(&["/api/accounts"])
    );

    // Offsets without minutes (+00) are not masked in viewer answers.
    let mut left = seed_answers(REF_A, false);
    let mut right = seed_answers(REF_B, false);
    body(&mut left, "/api/accounts")[0]["created_at"] = "2026-12-12T10:00:01+00".into();
    body(&mut right, "/api/accounts")[0]["created_at"] = "2026-12-12T11:00:01+00".into();
    let found = copies_differ(
        false,
        [&set(left), &set(right)],
        &windows(),
        false,
        &Default::default(),
    );
    assert_eq!(named(&found, "url"), names(&["/api/accounts"]));
}

#[test]
fn a_time_in_a_text_or_in_the_history_is_never_hidden() {
    let aligned = |left: Value, right: Value, key: &str| {
        let (mut a, mut b) = (left.clone(), right.clone());
        align_times(&mut a, &mut b, &windows(), key);
        (a == left && b == right, first_diff(&a, &b).is_some())
    };
    let (left, right) = ("2026-12-12 10:00:01", "2026-12-12 11:00:01");
    assert_eq!(aligned(left.into(), right.into(), "text"), (true, true));
    assert_eq!(
        aligned(left.into(), right.into(), "created_at"),
        (false, false)
    );
    let history =
        |at: &str| json!({"reaction_history": [{"source": "baseline", "observed_at": at}]});
    assert_eq!(aligned(history(left), history(right), ""), (true, true));
}

#[test]
fn every_named_attachment_is_asked_for() {
    let mut found = seed_answers(REF_A, false);
    let items = json!([{"id": "1_document", "media_url": "/media/x/1_document?v=1"}]);
    found.insert(
        chat_url(REF_A) + "/media?limit=200",
        ok(json!({"items": items})),
    );
    let chats = [(Value::from(REF_A), Some((1, 7)))];
    let (urls, dropped) = media_urls(&found, &chats, Some(&SEED));
    let file = media_url(REF_A, "1_document");
    let wanted = [
        file.clone(),
        "/media/x/1_document?v=1".into(),
        file + "?download=1",
        media_url(REF_A, "2_document"),
    ];
    assert_eq!((urls.as_slice(), dropped), (&wanted[..], 0));
    let items: Vec<_> = (0..MEDIA_CAP + 5)
        .map(|i| json!({"id": format!("{i}_photo")}))
        .collect();
    let many = Answers::from([(
        chat_url(REF_A) + "/media?limit=200",
        ok(json!({"items": items})),
    )]);
    let (urls, dropped) = media_urls(&many, &chats, None);
    assert_eq!((urls.len(), dropped), (MEDIA_CAP, 5));
}

// The clones, and the archive they come from.

fn archive(root: &Path) -> Target {
    let target = Target::sqlite(root);
    fs::create_dir_all(target.media().join("7")).unwrap();
    fs::write(target.media().join("7/orchard.txt"), SAMPLE).unwrap();
    symlink("7/orchard.txt", target.media().join("link.txt")).unwrap();
    symlink("missing/none.txt", target.media().join("gone.txt")).unwrap();
    let db = Connection::open(target.backups().join("telegram_backup.db")).unwrap();
    db.execute_batch("CREATE TABLE t (x); INSERT INTO t VALUES (1)")
        .unwrap();
    target
}

#[test]
fn a_clone_keeps_links_and_never_touches_the_copy() {
    let folder = tempfile::tempdir().unwrap();
    let target = archive(&folder.path().join("copy"));
    let before = fingerprint(&target).unwrap();
    let data = folder.path().join("clone");
    let (setting, file) = clone(&target, &data, "unused").unwrap();
    assert_eq!(
        (setting, Path::new(&file)),
        ("DATABASE_PATH", &*data.join("telegram_backup.db"))
    );
    assert_eq!(
        fs::read_link(data.join("media/gone.txt")).unwrap(),
        Path::new("missing/none.txt")
    );
    assert_eq!(json!(manifest(&data, &[]).unwrap()), before["files"]);
    Connection::open(&file)
        .unwrap()
        .execute_batch("INSERT INTO t VALUES (2)")
        .unwrap();
    fs::write(data.join("media/7/orchard.txt"), "changed").unwrap();
    assert_eq!(fingerprint(&target).unwrap(), before);
}

#[test]
fn every_write_to_the_copy_is_seen() {
    let changes: [fn(&Target); 5] = [
        |t| {
            let file = t.backups().join("telegram_backup.db");
            fs::write(&file, [fs::read(&file).unwrap(), vec![0]].concat()).unwrap();
        },
        |t| fs::write(t.media().join("7/orchard.txt"), "sample archivE\n").unwrap(),
        |t| fs::write(t.backups().join("telegram_backup.db-wal"), "x").unwrap(),
        |t| {
            fs::remove_file(t.media().join("link.txt")).unwrap();
            symlink("x", t.media().join("link.txt")).unwrap();
        },
        |t| {
            let file = t.media().join("7/orchard.txt");
            let mode = fs::metadata(&file).unwrap().permissions().mode() & 0o777;
            let other = if mode == 0o600 { 0o640 } else { 0o600 };
            fs::set_permissions(&file, fs::Permissions::from_mode(other)).unwrap();
        },
    ];
    for (number, change) in changes.into_iter().enumerate() {
        let folder = tempfile::tempdir().unwrap();
        let target = archive(folder.path());
        let before = fingerprint(&target).unwrap();
        change(&target);
        assert_ne!(fingerprint(&target).unwrap(), before, "{number}");
    }
}

#[test]
fn every_clone_has_its_own_database() {
    let all: BTreeSet<_> = every_clone()
        .map(|(stage, side, engine)| database("upgrade_cmp", stage, side, engine))
        .collect();
    assert_eq!(all.len(), 8);
}

// One whole stage with planted answers in place of two viewers.

/// Side, viewer, archive and answers of one round.
type Change<'a> = &'a dyn Fn(&str, &str, &Target, &mut Answers) -> anyhow::Result<()>;

fn stage(change: Change, baselines: &[Baselines; 2]) -> (Found, Vec<(usize, usize, bool)>) {
    let folder = tempfile::tempdir().unwrap();
    let copies = SIDES.map(|side| archive(&folder.path().join(side)));
    let mut calls = Vec::new();
    let found = check_with(
        "migrated",
        &copies,
        &NO_WINDOWS,
        Some(&SEED),
        baselines,
        |round| {
            calls.push((round.side, round.engine, round.plan.is_none()));
            let (side, engine) = (SIDES[round.side], ENGINES[round.engine]);
            let mut answers = seed_answers(ref_of(side), engine == "native");
            change(side, engine, &copies[round.side], &mut answers)?;
            let plan = round.plan.map(<[String]>::to_vec);
            Ok(Set {
                plan: plan.unwrap_or_else(|| set(answers.clone()).plan),
                answers,
                dropped: 0,
            })
        },
    );
    (found.unwrap(), calls)
}

fn ref_of(side: &str) -> &'static str {
    if side == "python" { REF_A } else { REF_B }
}

fn findings(change: Change) -> Vec<Value> {
    stage(change, &Default::default()).0.findings
}

fn of_kind(found: &[Value], kind: &str) -> Vec<Value> {
    found
        .iter()
        .filter(|item| item["kind"] == kind)
        .cloned()
        .collect()
}

/// The URLs where the native viewer differs, with no other kind of finding beside them.
fn native_urls(change: Change) -> BTreeSet<String> {
    let found = findings(change);
    assert_eq!(
        of_kind(&found, "viewer-differs").len(),
        found.len(),
        "{found:?}"
    );
    named(&found, "url")
}

#[test]
fn a_clean_stage_passes_and_counts_its_answers() {
    let (found, calls) = stage(&|_, _, _, _| Ok(()), &Default::default());
    assert!(found.findings.is_empty(), "{:?}", found.findings);
    assert_eq!(
        calls,
        [(0, 0, true), (0, 1, false), (1, 0, true), (1, 1, false)]
    );
    let note = found
        .notes
        .iter()
        .find(|note| note["note"] == "viewer-answers")
        .unwrap();
    let count =
        json!({"python/python": 13, "python/native": 13, "rust/python": 13, "rust/native": 13});
    assert_eq!(
        (&note["fixture"], &note["answers"]),
        (&json!("seed"), &count)
    );
}

#[test]
fn a_native_difference_is_reported_on_each_copy() {
    let found = findings(&|side, viewer, _, answers| {
        if viewer == "native" {
            body(answers, &chat_url(ref_of(side)))["title"] = "Other".into();
        }
        Ok(())
    });
    let differs = of_kind(&found, "viewer-differs");
    assert_eq!(named(&differs, "side"), names(&SIDES));
    let text = json!(differs).to_string();
    assert!(!text.contains(REF_A) && !text.contains(REF_B), "{text}");
}

#[test]
fn a_difference_of_the_rust_copy_is_reported_for_both_viewers() {
    let found = findings(&|side, _, _, answers| {
        if side == "rust" {
            body(answers, &messages_url(REF_B))[0]["text"] = "Sample orchard 9".into();
        }
        Ok(())
    });
    assert_eq!(
        named(&of_kind(&found, "viewer-copies-differ"), "viewer"),
        names(&ENGINES)
    );
    assert!(!of_kind(&found, "viewer-expectation").is_empty());
}

#[test]
fn a_write_to_the_copy_is_reported() {
    let found = findings(&|side, viewer, target, _| {
        if (side, viewer) == ("rust", "native") {
            fs::write(target.media().join("7/orchard.txt"), "touched")?;
        }
        Ok(())
    });
    assert_eq!(found.len(), 1);
    assert_eq!(
        (&found[0]["kind"], &found[0]["side"]),
        (&json!("viewer-wrote-source"), &json!("rust"))
    );
}

#[test]
fn a_viewer_that_fails_is_a_finding_without_its_error_text() {
    const CANARY: &str = "canary-failed-viewer-message-do-not-leak";
    let (found, _) = stage(
        &|_, viewer, _, _| {
            anyhow::ensure!(viewer == "native", CANARY);
            Ok(())
        },
        &Default::default(),
    );
    assert_eq!(of_kind(&found.findings, "viewer-failed").len(), 2);
    assert_eq!(of_kind(&found.findings, "viewer-skipped").len(), 2);
    assert!(
        !json!([found.findings, found.notes])
            .to_string()
            .contains(CANARY)
    );
    let note = found
        .notes
        .iter()
        .find(|note| note["note"] == "viewer-answers")
        .unwrap();
    assert_eq!(note["answers"], json!({}));
}

#[test]
fn answers_without_the_rows_of_the_fixture_fail() {
    let found = findings(&|_, _, _, answers| {
        answers.retain(|url, _| [LOGIN, DISCOVERY].contains(&url.as_str()));
        *body(answers, DISCOVERY) = json!({"chats": [], "total": 0, "has_more": false});
        Ok(())
    });
    assert_eq!(of_kind(&found, "viewer-expectation").len(), 4, "{found:?}");
}

#[test]
fn a_native_answer_with_an_old_timestamp_fails() {
    let found = findings(&|side, viewer, _, answers| {
        if viewer == "native" {
            *answers = seed_answers(ref_of(side), false);
        }
        Ok(())
    });
    assert_eq!(
        named(&of_kind(&found, "viewer-differs"), "side"),
        names(&SIDES)
    );
}

#[test]
fn findings_never_hold_an_answered_value() {
    const CANARIES: [&str; 2] = [
        "canary-native-message-do-not-leak",
        "canary-rust-copy-do-not-leak",
    ];
    let found = findings(&|side, viewer, _, answers| {
        let text = &mut body(answers, &messages_url(ref_of(side)))[0]["text"];
        match (side, viewer) {
            ("python", "native") => *text = CANARIES[0].into(),
            ("rust", _) => *text = CANARIES[1].into(),
            _ => {}
        }
        Ok(())
    });
    for kind in ["viewer-differs", "viewer-copies-differ"] {
        let detail = named(&of_kind(&found, kind), "detail");
        let place = detail
            .iter()
            .any(|detail| detail.contains("$.body[0].text") && detail.contains("different"));
        assert!(place, "{detail:?}");
    }
    let text = json!(found).to_string();
    assert!(
        CANARIES.iter().all(|canary| !text.contains(canary)),
        "{text}"
    );
}

#[test]
fn only_the_checked_baseline_times_are_hidden() {
    let times = ["2026-12-12T10:00:01.123456", "2026-12-12T11:00:01"];
    let key = ["1", "7", "2", "x"].map(str::to_owned);
    let baselines = times.map(|at| Baselines::from([(key.clone(), at.to_owned())]));
    let found = |rust: &'static str, extra: i64| {
        let change = move |side: &str, viewer: &str, _: &Target, answers: &mut Answers| {
            let (at, extra) = if side == "python" {
                (times[0], 0)
            } else {
                (rust, extra)
            };
            let at = format!("{at}{}", if viewer == "native" { "Z" } else { "" });
            let answer = answers.get_mut(&messages_url(ref_of(side))).unwrap();
            answer["body"][0]["reaction_history"] =
                json!([{"source": "baseline", "emoji": "x", "count": 1, "observed_at": at}]);
            let length = size(&answer["body"]) + extra;
            answer["headers"]["content-length"] = json!([length.to_string()]);
            Ok(())
        };
        named(&stage(&change, &baselines).0.findings, "kind")
    };
    assert_eq!(found(times[1], 0), names(&[]));
    assert!(found(times[1], 1).contains("viewer-copies-differ"));
    assert_eq!(
        found("2026-12-12T11:00:02", 0),
        names(&["viewer-copies-differ"])
    );
}

// What v10 adds to an answer.

/// `/api/folders` of 9.14.2 without an account, and of v10 with one more field.
fn folders(added: Option<(&str, Value)>) -> Value {
    let mut row = json!({"id": 3, "title": "Synthetic folder", "emoticon": null, "sort_order": 1, "chat_count": 2});
    if let Some((key, value)) = added {
        row[key] = value;
    }
    let mut answer = ok(json!({"folders": [row]}));
    answer["headers"]["content-length"] = json!([size(&answer["body"]).to_string()]);
    answer
}

#[test]
fn a_folder_may_get_a_listed_account_and_a_ref() {
    for (key, value, good) in [
        ("account_id", json!(1), true),
        ("account_id", json!(2), false),
        ("account_id", json!(true), false),
        ("ref", json!(REF_C), true),
        ("ref", json!("short"), false),
        ("label", json!("x"), false),
    ] {
        let urls = native_urls(&|_, viewer, _, answers| {
            answers.insert(
                "/api/accounts".into(),
                ok(json!({"accounts": [{"id": 1, "label": "account 1"}]})),
            );
            let added = (viewer == "native").then(|| (key, value.clone()));
            answers.insert(FOLDERS.into(), folders(added));
            Ok(())
        });
        assert_eq!(
            urls,
            names(if good { &[] } else { &[FOLDERS] }),
            "{key} {value}"
        );
    }
}

#[test]
fn another_folder_account_on_the_other_copy_is_reported() {
    let found = findings(&|side, viewer, _, answers| {
        let mut accounts = vec![json!({"id": 1, "label": "account 1"})];
        let mut account = 1;
        if (side, viewer) == ("rust", "native") {
            accounts.push(json!({"id": 2, "label": "account 2"}));
            account = 2;
        }
        answers.insert("/api/accounts".into(), ok(json!({"accounts": accounts})));
        let added = (viewer == "native").then(|| ("account_id", json!(account)));
        answers.insert(FOLDERS.into(), folders(added));
        Ok(())
    });
    let copies = of_kind(&found, "viewer-copies-differ");
    assert!(
        copies
            .iter()
            .any(|item| item["url"] == FOLDERS && item["viewer"] == "native"),
        "{found:?}"
    );
}

#[test]
fn a_search_hit_may_get_a_listed_account() {
    let url = search_url("error", Some(100));
    let chat = json!({"ref": REF_C, "title": "Team chat", "type": "group", "avatar_url": null});
    let hit = json!({"id": 1001, "date": "2026-01-02T03:04:05Z", "text": "build error on step 3", "chat": chat});
    let python = ok(json!({"query": "error", "results": [hit], "has_more": false}));
    let accounts = listed_accounts(&ok(json!({"accounts": [{"id": 1}]})));
    for (account, good) in [
        (json!(1), true),
        (json!(2), false),
        (json!(true), false),
        (json!("1"), false),
    ] {
        let mut native = python.clone();
        native["body"]["results"][0]["chat"]["account_id"] = account.clone();
        let expected = expect_added(&url, python.clone(), &native, &accounts).unwrap();
        assert_eq!(
            first_diff(&expected["body"], &native["body"]).is_none(),
            good,
            "{account}"
        );
    }
}

#[test]
fn a_search_hit_has_a_topic_id_only_with_a_title() {
    let url = search_url("orchard", Some(100));
    for (title, topic, good) in [
        (json!(null), json!(null), true),
        (json!("General"), json!(1), true),
        (json!("Shared title"), json!(5_000_000_000_i64), true),
        (json!("Named"), json!(null), false),
        (json!(null), json!(1), false),
        (json!("Named"), json!(true), false),
        (json!("Named"), json!(0), false),
        (json!("Named"), json!("2"), false),
    ] {
        let urls = native_urls(&|_, viewer, _, answers| {
            for hit in list(&mut body(answers, &url)["results"]) {
                hit["topic_title"] = title.clone();
                if viewer == "native" {
                    hit["topic_id"] = topic.clone();
                    hit["chat"]["account_id"] = 1.into();
                }
            }
            Ok(())
        });
        assert_eq!(
            urls,
            names(&[url.as_str()][usize::from(good)..]),
            "{title} {topic}"
        );
    }
}

#[test]
fn a_login_may_say_that_downloads_are_allowed() {
    for (added, good) in [
        (json!({"success": true, "no_download": false}), true),
        (json!({"success": true, "no_download": true}), false),
        (json!({"success": true, "no_download": 0}), false),
        (json!({"success": true, "role": "master"}), false),
    ] {
        let urls = native_urls(&|_, viewer, _, answers| {
            if viewer == "native" {
                answers.insert(LOGIN.into(), ok(added.clone()));
            }
            Ok(())
        });
        assert_eq!(urls, names(if good { &[] } else { &[LOGIN] }), "{added}");
    }
}

// The viewer programs.

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

#[test]
fn a_viewer_that_never_listens_is_stopped() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("pid");
    let mut command = Command::new("sh");
    command
        .args(["-c", "echo $$ > \"$0\"; exec sleep 60"])
        .arg(&file);
    let error = Running::start(&mut command, free_port(), Duration::from_secs(1))
        .err()
        .unwrap();
    assert!(error.to_string().contains("did not listen"), "{error}");
    let pid = fs::read_to_string(&file).unwrap();
    let alive = Command::new("kill")
        .args(["-0", pid.trim()])
        .output()
        .unwrap()
        .status
        .success();
    assert!(!alive, "the viewer outlived its comparison");
}

#[test]
fn a_viewer_that_stops_too_early_fails() {
    let limit = Duration::from_secs(30);
    let run = |script: &str, port: u16| {
        Running::start(Command::new("sh").args(["-c", script]), port, limit)
    };
    let error = run("exit 3", free_port()).err().unwrap().to_string();
    assert!(error.contains("stopped while it started (3)"), "{error}");
    // This one is ready, because something listens, and then it is gone before the end.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let viewer = run("sleep 1; exit 3", listener.local_addr().unwrap().port()).unwrap();
    std::thread::sleep(Duration::from_secs(3));
    let error = viewer.stop().unwrap_err().to_string();
    assert!(error.contains("before the end (3)"), "{error}");
}
