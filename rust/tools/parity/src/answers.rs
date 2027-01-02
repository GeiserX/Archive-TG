// SPDX-License-Identifier: GPL-3.0-or-later
//! The questions to a viewer, and every check of its answers.
//!
//! An answer is `{"status", "body", "headers"}`. A finding names the check and a URL without
//! refs. It never carries a response body or the text of a message.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::Result;
use serde_json::{Map, Value, json};

use crate::archive::quote;
use crate::dump::{Baselines, is_ref, unbind};
use crate::json::first_diff;
use crate::peer::Peer;
use crate::run::clip;
use crate::shapes::{expect_added, expected_response, listed_accounts, message_list, with_body};
use crate::time::{self, Window};

pub const ADMIN: &str = "sample-admin";
pub const DISCOVERY: &str = "/api/chats?limit=1000";
pub const LOGIN: &str = "login";
pub const FOLDERS: &str = "/api/folders";
/// A word that no fixture holds.
pub const MISS: &str = "zqxjvw";
/// How many attachments of one archive are read.
pub const MEDIA_CAP: usize = 200;
/// Above the integers that a 64-bit float holds exactly.
pub const BIG_ID: i64 = 9_007_199_254_740_993;
const BASELINE: &str = "<037-baseline>";

pub type Answers = BTreeMap<String, Value>;
/// Account and chat.
pub type Key = (i64, i64);
pub type Refs = BTreeMap<String, String>;

/// What the answers must hold for a known synthetic archive.
#[derive(Debug, PartialEq)]
pub struct Fixture {
    pub name: &'static str,
    pub chat: Key,
    /// The messages of that chat and their text.
    pub messages: &'static [(i64, &'static str)],
    /// The chat has no other message.
    pub exact: bool,
    /// The search for this word finds exactly `hits` in that chat, and nothing elsewhere.
    pub word: &'static str,
    pub hits: &'static [i64],
    pub chats: Option<usize>,
    /// The media keys of that chat with their bytes.
    pub attachments: &'static [(&'static str, &'static [u8])],
    /// A media key of that chat without a row.
    pub absent: &'static str,
}

/// What `rust/parity/upgrade/seed.py` writes with the adapter of an old release.
pub const SEED: Fixture = Fixture {
    name: "seed",
    chat: (1, 7),
    messages: &[(1, "Sample orchard 1"), (2, "Sample orchard 2")],
    exact: true,
    word: "orchard",
    hits: &[1, 2],
    chats: Some(2),
    attachments: &[("1_document", b"sample archive\n")],
    absent: "2_document",
};

/// The private chat of [`crate::fixture`], with its big message id and the media row that has
/// a relative path. An absolute path depends on the place of the archive, so those rows are
/// compared between the viewers and not listed here.
pub const BUILTIN: Fixture = Fixture {
    name: "builtin",
    chat: (1, 1001),
    messages: &[(1, "orchard plain"), (BIG_ID, "big identifier")],
    exact: false,
    word: "orchard",
    hits: &[1],
    chats: None,
    attachments: &[("9007199254740993_document", b"synthetic photo one\n")],
    absent: "3_photo",
};

pub fn fixture(name: &str) -> Option<&'static Fixture> {
    [&SEED, &BUILTIN]
        .into_iter()
        .find(|fixture| fixture.name == name)
}

pub fn chat_url(r: &str) -> String {
    format!("/api/chats/{}", quote(r))
}

pub fn media_url(r: &str, key: &str) -> String {
    format!("/media/{}/{}", quote(r), quote(key))
}

/// The global search for a word, with the limit if it is given.
pub fn search_url(word: &str, limit: Option<u32>) -> String {
    let limit = limit.map_or(String::new(), |limit| format!("&limit={limit}"));
    format!("/api/search/messages?q={}{limit}", quote(word))
}

/// The ref, account and chat of every row of a chat list, in its order.
pub fn chats_of(answer: Option<&Value>) -> Vec<(Value, Option<Key>)> {
    let rows = answer
        .filter(|answer| answer["status"] == 200)
        .and_then(|answer| answer["body"]["chats"].as_array());
    let key = |row: &Value| Some((row["account_id"].as_i64()?, row["id"].as_i64()?));
    rows.into_iter()
        .flatten()
        .filter(|row| row.is_object())
        .map(|row| (row["ref"].clone(), key(row)))
        .collect()
}

/// A name for the account and chat behind each ref, and what is wrong with the refs.
pub fn bind(chats: &[(Value, Option<Key>)]) -> (Refs, Vec<String>) {
    let (mut refs, mut keys, mut errors) = (Refs::new(), BTreeSet::new(), Vec::new());
    for (r, key) in chats {
        match (r.as_str().filter(|r| is_ref(r)), key) {
            (None, _) => errors.push(format!("malformed ref for chat {key:?}")),
            (_, None) => errors.push("a chat without an account or an id".into()),
            (Some(r), _) if refs.contains_key(r) => {
                errors.push(format!("duplicate ref of chat {key:?}"))
            }
            (_, Some(key)) if !keys.insert(key) => errors.push(format!("duplicate chat {key:?}")),
            (Some(r), Some((account, chat))) => {
                refs.insert(r.to_owned(), format!("<ref:{account}:{chat}>"));
            }
        }
    }
    (refs, errors)
}

/// The value with the account and chat in place of every known ref in a text.
pub fn bound(value: &Value, refs: &Refs) -> Value {
    match value {
        Value::String(text) => unbind(text, refs).into(),
        Value::Array(items) => items.iter().map(|item| bound(item, refs)).collect(),
        Value::Object(map) => map
            .iter()
            .map(|(key, item)| (key.clone(), bound(item, refs)))
            .collect(),
        other => other.clone(),
    }
}

/// The form of a time that lies inside one of the windows.
pub fn migration_time(text: &str, windows: &[Window]) -> Option<String> {
    // No database and no viewer writes more than six digits, and viewer answers never omit offset minutes.
    let at = time::read(text)
        .filter(|time| {
            time.fraction <= 6
                && time
                    .offset
                    .as_deref()
                    .is_none_or(|offset| offset == "Z" || offset.len() > 3)
        })?
        .at;
    windows.iter().any(|window| window.contains(at)).then(|| {
        let digit = |c: char| if c.is_ascii_digit() { '9' } else { c };
        format!(
            "<migration-time {}>",
            text.chars().map(digit).collect::<String>()
        )
    })
}

/// Hide the times that differ because the two migrations ran at different times. Both must lie
/// in the window of their own migration. Equal times stay, and so does every text. Only
/// [`hide_baselines`] may hide a time of the reaction history.
pub fn align_times(left: &mut Value, right: &mut Value, windows: &[Vec<Window>; 2], key: &str) {
    match (&mut *left, &mut *right) {
        _ if key == "reaction_history" => {}
        (Value::Object(a), Value::Object(b)) => {
            for (name, a) in a {
                if let Some(b) = b.get_mut(name) {
                    align_times(a, b, windows, name);
                }
            }
        }
        (Value::Array(a), Value::Array(b)) => {
            a.iter_mut()
                .zip(b)
                .for_each(|(a, b)| align_times(a, b, windows, key));
        }
        (Value::String(a), Value::String(b))
            if a != b && (key.ends_with("_at") || key.ends_with("_date")) =>
        {
            if let (Some(a), Some(b)) = (
                migration_time(a, &windows[0]),
                migration_time(b, &windows[1]),
            ) {
                (*left, *right) = (a.into(), b.into());
            }
        }
        _ => {}
    }
}

fn global_urls(word: &str) -> Vec<String> {
    let mut urls = ["/api/accounts", FOLDERS, "/api/archived/count"]
        .map(str::to_owned)
        .to_vec();
    urls.extend([search_url(word, Some(100)), search_url(MISS, None)]);
    urls
}

pub fn messages_url(r: &str) -> String {
    chat_url(r) + "/messages?limit=500"
}

pub fn chat_search_url(r: &str, word: &str) -> String {
    format!("{}/messages?search={}&limit=500", chat_url(r), quote(word))
}

pub fn count_url(r: &str, word: &str) -> String {
    format!("{}/messages/search-count?q={}", chat_url(r), quote(word))
}

fn chat_urls(r: &str, word: &str) -> Vec<String> {
    let chat = chat_url(r);
    let mut urls = vec![
        chat.clone(),
        messages_url(r),
        chat_search_url(r, word),
        count_url(r, word),
    ];
    urls.extend(
        ["/pinned", "/topics", "/media?limit=200", "/media/counts"].map(|end| chat.clone() + end),
    );
    urls
}

/// The attachments that the answers and the fixture name, and how many the cap left out.
pub fn media_urls(
    answers: &Answers,
    chats: &[(Value, Option<Key>)],
    fixture: Option<&Fixture>,
) -> (Vec<String>, usize) {
    let mut found: Vec<String> = Vec::new();
    let mut add = |url: &str| {
        if url.starts_with("/media/") && !found.iter().any(|known| known == url) {
            found.push(url.to_owned());
        }
    };
    for (r, key) in chats {
        let Some(r) = r.as_str() else { continue };
        let body = |url: String| {
            answers
                .get(&url)
                .map_or(&Value::Null, |answer| &answer["body"])
        };
        for item in body(chat_url(r) + "/media?limit=200")["items"]
            .as_array()
            .into_iter()
            .flatten()
        {
            item["id"]
                .as_str()
                .into_iter()
                .for_each(|id| add(&media_url(r, id)));
            item["media_url"].as_str().into_iter().for_each(&mut add);
        }
        for message in body(messages_url(r)).as_array().into_iter().flatten() {
            message["media"]["url"]
                .as_str()
                .into_iter()
                .for_each(&mut add);
        }
        if let Some(fixture) = fixture.filter(|fixture| Some(fixture.chat) == *key) {
            for (name, _) in fixture.attachments {
                add(&media_url(r, name));
                add(&(media_url(r, name) + "?download=1"));
            }
            add(&media_url(r, fixture.absent));
        }
    }
    let dropped = found.len().saturating_sub(MEDIA_CAP);
    found.truncate(MEDIA_CAP);
    (found, dropped)
}

/// The answers of one viewer on one copy.
#[derive(Clone, Debug, Default)]
pub struct Set {
    pub plan: Vec<String>,
    pub answers: Answers,
    pub dropped: usize,
}

/// Sign in and ask everything in `plan`. Without one, find the questions in the answers.
pub fn ask(
    peer: &mut Peer,
    password: &str,
    plan: Option<&[String]>,
    fixture: Option<&Fixture>,
) -> Result<Set> {
    let mut answers = Answers::from([(LOGIN.to_owned(), peer.login(ADMIN, password)?)]);
    let mut run = |urls: &[String], answers: &mut Answers| -> Result<()> {
        for url in urls {
            if !answers.contains_key(url) {
                answers.insert(url.clone(), peer.get(url)?);
            }
        }
        Ok(())
    };
    if let Some(plan) = plan {
        run(plan, &mut answers)?;
        return Ok(Set {
            plan: plan.to_vec(),
            answers,
            dropped: 0,
        });
    }
    let mut plan = vec![DISCOVERY.to_owned()];
    run(&plan, &mut answers)?;
    let chats = chats_of(answers.get(DISCOVERY));
    let word = fixture.map_or("sample", |fixture| fixture.word);
    plan.extend(global_urls(word));
    plan.extend(
        chats
            .iter()
            .filter_map(|(r, _)| r.as_str())
            .flat_map(|r| chat_urls(r, word)),
    );
    run(&plan, &mut answers)?;
    let (media, dropped) = media_urls(&answers, &chats, fixture);
    run(&media, &mut answers)?;
    plan.extend(media);
    Ok(Set {
        plan,
        answers,
        dropped,
    })
}

/// The messages of an answer by id. `None` if it is no message list, or has an id twice.
fn messages(answer: Option<&Value>) -> Option<BTreeMap<i64, &Value>> {
    let answer = answer.filter(|answer| answer["status"] == 200)?;
    let rows = answer["body"]
        .as_array()
        .or_else(|| answer["body"]["messages"].as_array())?;
    let found: BTreeMap<_, _> = rows
        .iter()
        .map(|row| Some((row["id"].as_i64()?, row)))
        .collect::<Option<_>>()?;
    (found.len() == rows.len()).then_some(found)
}

/// What is wrong with the answers of one viewer. No answers at all are a problem too.
pub fn verify(fixture: Option<&Fixture>, answers: &Answers) -> Vec<Value> {
    let mut problems = Vec::new();
    let mut fail =
        |check: &str, detail: String| problems.push(json!({"check": check, "detail": detail}));
    let status =
        |answer: Option<&Value>| answer.map_or(Value::Null, |answer| answer["status"].clone());
    if status(answers.get(LOGIN)) != 200 {
        fail("login", String::new());
    }
    let listing = answers.get(DISCOVERY);
    let chats = chats_of(listing);
    if status(listing) != 200 || chats.is_empty() {
        fail("chat-list", format!("status {}, no chats", status(listing)));
        return problems;
    }
    for error in bind(&chats).1 {
        fail("chat-ref", error);
    }
    let body = &listing.expect("it has chats")["body"];
    if body["total"] != chats.len() || body["has_more"] != false {
        fail("chat-list", "the list is not complete in one page".into());
    }
    let Some(fixture) = fixture else {
        return problems;
    };
    if let Some(wanted) = fixture.chats.filter(|wanted| *wanted != chats.len()) {
        fail("chat-count", format!("{} != {wanted}", chats.len()));
    }
    let ref_of = |key: Key| {
        chats
            .iter()
            .find(|(_, found)| *found == Some(key))
            .and_then(|(r, _)| r.as_str())
    };
    let Some(r) = ref_of(fixture.chat) else {
        fail(
            "fixture-chat",
            format!("chat {:?} is not there", fixture.chat),
        );
        return problems;
    };
    let one = answers.get(&chat_url(r));
    if status(one) != 200 {
        fail("chat", format!("status {}", status(one)));
    } else if one.is_none_or(|one| {
        json!([one["body"]["account_id"], one["body"]["id"]]) != json!(fixture.chat)
    }) {
        fail("chat", "the answer names another chat".into());
    }

    let listed = messages(answers.get(&messages_url(r)));
    if *fixture == SEED {
        let group = ref_of((1, -42)).and_then(|group| messages(answers.get(&messages_url(group))));
        match group
            .as_ref()
            .and_then(|rows| rows.get(&1).filter(|_| rows.len() == 1))
        {
            Some(row) if row["text"] == "Mañana 雨" => {
                if !row["media"].is_null() {
                    fail("group-media", String::new());
                }
                let reactions = row["reactions"].as_array().into_iter().flatten();
                let reactions: Vec<_> =
                    reactions.map(|r| json!([r["emoji"], r["count"]])).collect();
                if reactions != [json!(["🎉", 3])] {
                    fail("group-reactions", String::new());
                }
            }
            _ => fail("group-message", String::new()),
        }
        let reactions = listed
            .as_ref()
            .and_then(|listed| listed.get(&1))
            .map_or(&Value::Null, |row| &row["reactions"]);
        if !reactions.is_null() && *reactions != json!([]) {
            fail("private-reactions", String::new());
        }
    }
    if let Some(listed) = &listed {
        for (id, text) in fixture.messages {
            match listed.get(id) {
                None => fail("message", format!("id {id} is missing")),
                Some(row) if row["text"] != *text => fail("message-text", format!("id {id}")),
                Some(_) => {}
            }
        }
        if fixture.exact && !listed.keys().eq(fixture.messages.iter().map(|(id, _)| id)) {
            fail(
                "message-set",
                format!(
                    "{} messages, expected {}",
                    listed.len(),
                    fixture.messages.len()
                ),
            );
        }
        for (key, _) in fixture.attachments {
            let id = key
                .split('_')
                .next()
                .and_then(|id| id.parse().ok())
                .expect("a key starts with its message");
            if listed.get(&id).is_none_or(|row| row["media"]["id"] != *key) {
                fail(
                    "message-media",
                    format!("message {id} does not carry {key}"),
                );
            }
        }
    } else {
        fail("messages", "no message list, or an id twice".into());
    }

    let hits: BTreeSet<_> = fixture.hits.iter().copied().collect();
    let searched = messages(answers.get(&chat_search_url(r, fixture.word)));
    if searched
        .as_ref()
        .is_none_or(|found| !found.keys().eq(&hits))
    {
        let found = searched.map_or(0, |found| found.len());
        fail(
            "chat-search",
            format!("{found} hits, expected {}", hits.len()),
        );
    }
    let count = answers.get(&count_url(r, fixture.word));
    if status(count) != 200
        || count.is_none_or(|count| count["body"] != json!({"count": hits.len()}))
    {
        fail("chat-search-count", String::new());
    }
    let search = answers.get(&search_url(fixture.word, Some(100)));
    let body = search.map_or(&Value::Null, |search| &search["body"]);
    if status(search) != 200 || body["indexed"] != true {
        fail("search", "not answered from the index".into());
    }
    let rows = body["results"].as_array().map_or(&[][..], Vec::as_slice);
    let found: BTreeSet<_> = rows
        .iter()
        .filter(|row| row["chat"]["ref"] == r)
        .filter_map(|row| row["id"].as_i64())
        .collect();
    if found != hits || rows.len() != hits.len() {
        fail(
            "search",
            format!("{} hits, expected {}", rows.len(), hits.len()),
        );
    }
    let miss = answers.get(&search_url(MISS, None));
    if status(miss) != 200 || miss.is_none_or(|miss| miss["body"]["results"] != json!([])) {
        fail(
            "search-miss",
            "a word that no message holds was found".into(),
        );
    }
    for (key, data) in fixture.attachments {
        let wanted = blob(data);
        for end in ["", "?download=1"] {
            let answer = answers.get(&(media_url(r, key) + end));
            if status(answer) != 200 || answer.is_none_or(|answer| answer["body"] != wanted) {
                fail(
                    "attachment",
                    format!("{key}{end} status {}", status(answer)),
                );
            }
        }
    }
    if status(answers.get(&media_url(r, fixture.absent))) != 404 {
        fail("attachment-absent", fixture.absent.into());
    }
    problems
}

/// How a body that is not JSON is written down.
pub fn blob(data: &[u8]) -> Value {
    use sha2::{Digest, Sha256};
    json!({"sha256": crate::files::hex(&Sha256::digest(data)), "size": data.len()})
}

/// Whether the native viewer gave the empty folder list that it has before `migrate` ran.
pub fn no_folders(answer: Option<&Value>) -> bool {
    answer.is_some_and(|answer| answer["status"] == 200 && answer["body"]["folders"] == json!([]))
}

/// Where the answers of the native viewer are not those of the Python viewer on the same copy.
/// `unmigrated` says that the folders of this copy have no ref yet.
pub fn native_differences(python: &Set, native: &Set, unmigrated: bool) -> Result<Vec<Value>> {
    let (refs, _) = bind(&chats_of(python.answers.get(DISCOVERY)));
    let accounts = listed_accounts(python.answers.get("/api/accounts").unwrap_or(&Value::Null));
    let mut found = Vec::new();
    for url in std::iter::once(LOGIN).chain(python.plan.iter().map(String::as_str)) {
        let empty = Value::Null;
        let theirs = native.answers.get(url).unwrap_or(&empty);
        let ours = &python.answers[url];
        let mut expected = if url == LOGIN {
            expect_added("/api/login", ours.clone(), theirs, &accounts)?
        } else {
            expect_added(url, expected_response(url, ours)?, theirs, &accounts)?
        };
        if unmigrated
            && url == FOLDERS
            && no_folders(Some(theirs))
            && expected["body"]["folders"].is_array()
        {
            let mut body = expected["body"].clone();
            body["folders"] = json!([]);
            expected = with_body(&expected, body)?;
        }
        if let Some(detail) = first_diff(&expected, theirs) {
            found.push(json!({"url": unbind(url, &refs), "detail": clip(&detail)}));
        }
    }
    Ok(found)
}

/// Hide the baseline times that the database check accepted, in the exact form of this viewer.
pub fn hide_baselines(url: &str, answer: &mut Value, native: bool, baselines: &Baselines) {
    let Some((account, chat)) = message_list(url) else {
        return;
    };
    let mut change = 0;
    for message in answer["body"].as_array_mut().into_iter().flatten() {
        let id = message["id"].to_string();
        for state in message["reaction_history"]
            .as_array_mut()
            .into_iter()
            .flatten()
        {
            let text = |key: &str| state[key].as_str().unwrap_or_default().to_owned();
            if text("source") != "baseline"
                || state["count"].as_i64().is_none_or(|count| count == 0)
            {
                continue;
            }
            let key = [account.clone(), chat.clone(), id.clone(), text("emoji")];
            let at = baselines
                .get(&key)
                .map(|at| format!("{at}{}", if native { "Z" } else { "" }));
            if at.as_ref().is_some_and(|at| *at == text("observed_at")) {
                change += i64::try_from(BASELINE.len()).unwrap_or(0)
                    - i64::try_from(text("observed_at").len()).unwrap_or(0);
                state["observed_at"] = BASELINE.into();
            }
        }
    }
    // A length that was wrong before stays wrong by as much.
    let length = answer["headers"]["content-length"][0]
        .as_str()
        .and_then(|length| length.parse::<i64>().ok());
    if let Some(length) = length.filter(|_| change != 0) {
        answer["headers"]["content-length"][0] = (length + change).to_string().into();
    }
}

/// Where one viewer answers differently on the Python copy and on the Rust copy.
pub fn copies_differ(
    native: bool,
    sets: [&Set; 2],
    windows: &[Vec<Window>; 2],
    unmigrated: bool,
    baselines: &[Baselines; 2],
) -> Vec<Value> {
    let side = |side: usize| -> Answers {
        let Set { plan, answers, .. } = sets[side];
        let (refs, _) = bind(&chats_of(answers.get(DISCOVERY)));
        let urls = std::iter::once(LOGIN).chain(plan.iter().map(String::as_str));
        let answer = |url: &str| {
            let (name, mut answer) = (unbind(url, &refs), bound(&answers[url], &refs));
            hide_baselines(&name, &mut answer, native, &baselines[side]);
            (name, answer)
        };
        urls.map(answer).collect()
    };
    let (left, mut right) = (side(0), side(1));
    let only = |a: &Answers, b: &Answers| -> Vec<_> {
        a.keys()
            .filter(|url| !b.contains_key(*url))
            .take(5)
            .cloned()
            .collect()
    };
    let (ours, theirs) = (only(&left, &right), only(&right, &left));
    let mut found = Vec::new();
    if !ours.is_empty() || !theirs.is_empty() {
        found.push(json!({"url": null, "detail": "different questions", "only_python": ours, "only_rust": theirs}));
    }
    for (url, mut left) in left {
        if unmigrated && native && url == FOLDERS && no_folders(Some(&left)) {
            continue;
        }
        if let Some(right) = right.get_mut(&url) {
            align_times(&mut left, right, windows, "");
            if let Some(detail) = first_diff(&left, right) {
                found.push(json!({"url": url, "detail": clip(&detail)}));
            }
        }
    }
    found
}

/// `item` with more fields in front.
pub fn finding(kind: &str, stage: &str, fields: Value, item: Value) -> Value {
    let mut out = Map::from_iter([
        ("kind".to_owned(), kind.into()),
        ("stage".to_owned(), stage.into()),
    ]);
    for part in [fields, item] {
        if let Value::Object(part) = part {
            out.extend(part);
        }
    }
    out.into()
}
