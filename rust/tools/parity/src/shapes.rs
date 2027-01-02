// SPDX-License-Identifier: GPL-3.0-or-later
//! The intended differences between an answer of 9.14.2 and the same answer of v10.
//!
//! v10 writes every time in UTC with a `Z`, every flag as a boolean, and a 64-bit Telegram id
//! as text. `docs/rust-rewrite/API-10.md` lists each such field, and a test of `ta-viewer`
//! keeps that table equal to what the viewer does. These functions turn an answer of 9.14.2
//! into the one v10 must give. A listed field with any other value is an error with its path.
//! Everything else stays as it is, and is then compared exactly.

use std::collections::BTreeSet;
use std::sync::LazyLock;

use anyhow::{Result, bail};
use regex::Regex;
use serde_json::{Value, json};

use crate::json::{kind, size};
use crate::{dump, time};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Time,
    Boolean,
    Id,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Step {
    Key(String),
    /// Every item of a list: `[]`.
    Items,
    /// Every value of an object whose keys are data: `{}`.
    Values,
}

#[derive(Debug)]
pub struct Field {
    method: String,
    route: String,
    steps: Vec<Step>,
    kind: Kind,
}

/// The number of fields in the table. A row that this cannot read must not go unnoticed.
pub const FIELDS: usize = 238;

static TABLE: LazyLock<Vec<Field>> = LazyLock::new(|| {
    let fields =
        read_table(include_str!("../../../../docs/rust-rewrite/API-10.md")).expect("a valid table");
    assert_eq!(
        fields.len(),
        FIELDS,
        "the table of API-10.md has another number of fields"
    );
    fields
});

fn steps(name: &str) -> Result<Vec<Step>> {
    let mut steps = Vec::new();
    for part in name.split('.') {
        let end = part.find(['[', '{']).unwrap_or(part.len());
        let (key, mut marks) = part.split_at(end);
        if part.is_empty() {
            bail!("bad field name {name:?}");
        }
        if !key.is_empty() {
            steps.push(Step::Key(key.to_owned()));
        }
        while !marks.is_empty() {
            let (step, rest) = match (marks.strip_prefix("[]"), marks.strip_prefix("{}")) {
                (Some(rest), _) => (Step::Items, rest),
                (_, Some(rest)) => (Step::Values, rest),
                _ => bail!("bad field name {name:?}"),
            };
            steps.push(step);
            marks = rest;
        }
    }
    Ok(steps)
}

/// The rows `| method | route | field | kind | 9.14.2 |`.
pub fn read_table(text: &str) -> Result<Vec<Field>> {
    let mut fields = Vec::new();
    for line in text.lines().filter(|line| line.starts_with("| `")) {
        let cells: Vec<_> = line
            .trim_matches('|')
            .split('|')
            .map(|cell| cell.trim().trim_matches('`'))
            .collect();
        let [method, route, field, kind, _] = cells[..] else {
            continue;
        };
        let kind = match kind {
            // The comparison runs in UTC, so a local time is one in UTC.
            "utc-time" | "local-time" => Kind::Time,
            "boolean" => Kind::Boolean,
            "id-string" => Kind::Id,
            other => bail!("unknown kind {other:?} of {route} {field}"),
        };
        fields.push(Field {
            method: method.to_owned(),
            route: route.to_owned(),
            steps: steps(field)?,
            kind,
        });
    }
    Ok(fields)
}

fn convert(value: &mut Value, rule: Kind, place: &str) -> Result<()> {
    let wrong =
        |wanted: &str, value: &Value| bail!("{place}: expected {wanted}, found {}", kind(value));
    *value = match (rule, &*value) {
        (_, Value::Null) | (Kind::Boolean, Value::Bool(_)) => return Ok(()),
        (Kind::Time, Value::String(text)) => match time::read(text) {
            Some(found)
                if found
                    .offset
                    .as_ref()
                    .is_none_or(|offset| offset == "Z" || offset.contains(':')) =>
            {
                (found.at.iso() + "Z").into()
            }
            _ => bail!("{place}: not a timestamp"),
        },
        (Kind::Time, other) => return wrong("a timestamp", other),
        (Kind::Boolean, other) => match other.as_i64() {
            Some(0) => false.into(),
            Some(1) => true.into(),
            _ => return wrong("0, 1 or a boolean", other),
        },
        (Kind::Id, Value::String(text)) => {
            let digits = text.strip_prefix('-').unwrap_or(text);
            if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
                bail!("{place}: text that is not an id");
            }
            return Ok(());
        }
        (Kind::Id, other) if other.is_i64() || other.is_u64() => other.to_string().into(),
        (Kind::Id, other) => return wrong("an id", other),
    };
    Ok(())
}

fn apply(node: &mut Value, steps: &[Step], rule: Kind, place: &str) -> Result<()> {
    let Some((step, rest)) = steps.split_first() else {
        return convert(node, rule, place);
    };
    if node.is_null() {
        return Ok(());
    }
    match step {
        Step::Items => {
            let Value::Array(items) = node else {
                bail!("{place}: expected a list, found {}", kind(node));
            };
            for (index, item) in items.iter_mut().enumerate() {
                apply(item, rest, rule, &format!("{place}[{index}]"))?;
            }
        }
        Step::Values => {
            let Value::Object(map) = node else {
                bail!("{place}: expected an object, found {}", kind(node));
            };
            for (key, item) in map {
                apply(item, rest, rule, &format!("{place}.{key}"))?;
            }
        }
        Step::Key(key) => {
            let Value::Object(map) = node else {
                bail!("{place}: expected an object, found {}", kind(node));
            };
            if let Some(item) = map.get_mut(key) {
                apply(item, rest, rule, &format!("{place}.{key}"))?;
            }
        }
    }
    Ok(())
}

fn segments(route: &str) -> impl Iterator<Item = (bool, &str)> {
    route
        .split('/')
        .map(|part| (part.starts_with('{') && part.ends_with('}'), part))
}

fn matches(route: &str, path: &str) -> bool {
    route.split('/').count() == path.split('/').count()
        && segments(route)
            .zip(path.split('/'))
            .all(|((open, part), given)| {
                if open {
                    !given.is_empty()
                } else {
                    part == given
                }
            })
}

/// The listed fields of a path, without its query. A literal route wins over an open one.
fn fields_of(method: &str, path: &str) -> Vec<&'static Field> {
    let open = |route: &str| segments(route).filter(|(open, _)| *open).count();
    let routes = TABLE
        .iter()
        .filter(|field| field.method == method && matches(&field.route, path));
    let Some(best) = routes
        .map(|field| field.route.as_str())
        .min_by_key(|route| open(route))
    else {
        return Vec::new();
    };
    TABLE
        .iter()
        .filter(|field| field.method == method && field.route == best)
        .collect()
}

fn path_of(url: &str) -> &str {
    url.split('?').next().unwrap_or(url)
}

/// Put `body` into an answer, and change its Content-Length by the same number of bytes. So a
/// wrong length of the old or the new answer still shows.
pub fn with_body(answer: &Value, body: Value) -> Result<Value> {
    let mut out = answer.clone();
    if let Some(values) = answer["headers"].get("content-length") {
        let Some([length]) = values.as_array().map(Vec::as_slice) else {
            bail!("an answer needs one Content-Length");
        };
        let length: i64 = length.as_str().unwrap_or_default().parse()?;
        out["headers"]["content-length"] =
            json!([(length + size(&body) - size(&answer["body"])).to_string()]);
    }
    out["body"] = body;
    Ok(out)
}

/// What v10 must answer where 9.14.2 gave `answer` to a GET of `url`.
pub fn expected_response(url: &str, answer: &Value) -> Result<Value> {
    let fine = answer["status"]
        .as_u64()
        .is_some_and(|status| (200..300).contains(&status));
    let mut body = answer["body"].clone();
    if !fine || !(body.is_array() || body.is_object()) {
        return Ok(answer.clone());
    }
    for field in fields_of("GET", path_of(url)) {
        if let Err(error) = apply(&mut body, &field.steps, field.kind, "$") {
            bail!("{}: {error}", field.route);
        }
    }
    with_body(answer, body)
}

type Accounts = BTreeSet<i64>;
type Check = fn(&Value, &Accounts) -> bool;

/// A route, its list, the object inside each row, and the new keys with the check of the value.
type Added = (
    &'static str,
    Option<&'static str>,
    Option<&'static str>,
    &'static [(&'static str, Check)],
);

fn listed_account(value: &Value, accounts: &Accounts) -> bool {
    value.as_i64().is_some_and(|id| accounts.contains(&id))
}

/// The keys that v10 adds to an answer of 9.14.2, which cannot say their value. So the value of
/// v10 is taken if its check accepts it. The two upgraded copies are still compared exactly.
///
/// Folders and search hits name their account, so that two accounts stay apart. The sign-in
/// says if downloads are off, and the master account that signs in here can always download.
const ADDED: [Added; 3] = [
    (
        "/api/login",
        None,
        None,
        &[("no_download", |value, _| *value == false)],
    ),
    (
        "/api/folders",
        Some("folders"),
        None,
        &[
            ("account_id", listed_account),
            ("ref", |value, _| value.as_str().is_some_and(dump::is_ref)),
        ],
    ),
    (
        SEARCH,
        Some("results"),
        Some("chat"),
        &[("account_id", listed_account)],
    ),
];
const SEARCH: &str = "/api/search/messages";

/// The accounts that the answer of `/api/accounts` lists.
pub fn listed_accounts(answer: &Value) -> Accounts {
    let body = &answer["body"];
    let rows = body.get("accounts").unwrap_or(body);
    rows.as_array()
        .into_iter()
        .flatten()
        .filter_map(|row| row["id"].as_i64())
        .collect()
}

/// `expected` with each key that v10 adds, where the value of `candidate` passes its check.
pub fn expect_added(
    url: &str,
    expected: Value,
    candidate: &Value,
    accounts: &Accounts,
) -> Result<Value> {
    let path = path_of(url);
    let Some((_, list, inner, keys)) = ADDED.iter().find(|(route, ..)| *route == path) else {
        return Ok(expected);
    };
    if expected["status"] != 200 || candidate["status"] != 200 {
        return Ok(expected);
    }
    let mut body = expected["body"].clone();
    let theirs = &candidate["body"];
    let (rows, their_rows) = match list {
        None => (
            std::slice::from_mut(&mut body),
            std::slice::from_ref(theirs),
        ),
        Some(list) => match (
            body.get_mut(list).and_then(Value::as_array_mut),
            theirs[*list].as_array(),
        ) {
            (Some(rows), Some(their_rows)) if rows.len() == their_rows.len() => {
                (&mut rows[..], &their_rows[..])
            }
            _ => return Ok(expected),
        },
    };
    for (row, mut their_row) in rows.iter_mut().zip(their_rows) {
        // A search hit also names its topic. 9.x gives a title exactly when there is a topic.
        if path == SEARCH && row.get("topic_title").is_some() && row.get("topic_id").is_none() {
            let topic = &their_row["topic_id"];
            if row["topic_title"].is_null() {
                row["topic_id"] = Value::Null;
            } else if topic.as_i64().is_some_and(|topic| topic > 0) {
                row["topic_id"] = topic.clone();
            }
        }
        let row = match inner {
            Some(inner) => {
                their_row = &their_row[*inner];
                row.get_mut(inner)
            }
            None => Some(row),
        };
        let Some(Value::Object(row)) = row else {
            continue;
        };
        for (key, valid) in *keys {
            if let Some(value) = their_row
                .get(key)
                .filter(|value| !row.contains_key(*key) && valid(value, accounts))
            {
                row.insert((*key).to_owned(), value.clone());
            }
        }
    }
    with_body(&expected, body)
}

/// The account and chat that a URL with bound refs names, if it lists messages.
pub fn message_list(url: &str) -> Option<(String, String)> {
    static URL: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^/api/chats/<ref:(-?[0-9]+):(-?[0-9]+)>/(?:messages|pinned)(?:\?.*)?$")
            .expect("a valid pattern")
    });
    URL.captures(url)
        .map(|found| (found[1].to_owned(), found[2].to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(body: Value) -> Value {
        let length = size(&body).to_string();
        json!({"status": 200, "body": body, "headers": {"content-length": [length]}})
    }

    /// The expected body, after a check that its length is right.
    fn body(url: &str, old: Value) -> Result<Value> {
        let found = expected_response(url, &answer(old))?;
        assert_eq!(
            found["headers"]["content-length"][0],
            size(&found["body"]).to_string()
        );
        Ok(found["body"].clone())
    }

    #[test]
    fn a_listed_field_gets_its_v10_form() {
        let old = json!({"chats": [{
            "id": 5, "avatar_photo_id": 5_123_456_789_012_345_678_i64, "is_forum": 0, "is_archived": null,
            "updated_at": "2026-09-28T00:00:05", "created_at": "2026-09-28T02:00:05.1+02:00", "title": "0",
            "preview": {"date": "2026-09-28T03:00:12Z", "outgoing": 1},
        }, {"preview": null}], "has_more": false, "total": 1});
        let new = json!({"chats": [{
            "id": 5, "avatar_photo_id": "5123456789012345678", "is_forum": false, "is_archived": null,
            "updated_at": "2026-09-28T00:00:05Z", "created_at": "2026-09-28T00:00:05.100000Z", "title": "0",
            "preview": {"date": "2026-09-28T03:00:12Z", "outgoing": true},
        }, {"preview": null}], "has_more": false, "total": 1});
        assert_eq!(body("/api/chats?limit=1", old).unwrap(), new);
        let messages = body(
            "/api/chats/ab/messages?limit=5",
            json!([{"is_pinned": 1, "edit_hide": 1}]),
        );
        assert_eq!(
            messages.unwrap(),
            json!([{"is_pinned": true, "edit_hide": 1}])
        );
        let emoji = body("/api/custom-emoji?ids=8", json!({"8": {"ready": 1}}));
        assert_eq!(emoji.unwrap(), json!({"8": {"ready": true}}));
        let status = body(
            "/api/status",
            json!({"listeners": [{"active_since": "2026-01-01 00:00:00"}]}),
        );
        assert_eq!(
            status.unwrap(),
            json!({"listeners": [{"active_since": "2026-01-01T00:00:00Z"}]})
        );
    }

    #[test]
    fn a_literal_route_wins_and_an_unlisted_one_is_left_alone() {
        let route = |path: &str| {
            fields_of("GET", path)
                .first()
                .map(|field| field.route.clone())
        };
        let chat = "/api/chats/{chat_ref}";
        assert_eq!(route("/api/chats/ab").as_deref(), Some(chat));
        assert_eq!(
            route("/api/chats/ab/messages/by-date"),
            Some(format!("{chat}/messages/by-date"))
        );
        assert_eq!(route("/api/chats/ab/export"), None);
        assert_eq!(route("/api/chats//messages"), None);
        assert!(fields_of("POST", "/api/chats").is_empty());
        let old = json!({"is_forum": 1, "date": "2026-01-01T00:00:00"});
        assert_eq!(body("/api/chats/ab/export", old.clone()).unwrap(), old);
        let failed = json!({"status": 404, "body": {"is_forum": 1}, "headers": {}});
        assert_eq!(expected_response("/api/chats/ab", &failed).unwrap(), failed);
    }

    #[test]
    fn an_unexpected_value_is_an_error_with_its_place() {
        for (old, place) in [
            (json!({"is_forum": 2}), "$.is_forum"),
            (json!({"is_forum": "1"}), "$.is_forum"),
            (json!({"is_forum": 1.0}), "$.is_forum"),
            (json!({"updated_at": 5}), "$.updated_at"),
            (json!({"updated_at": "yesterday"}), "$.updated_at"),
            (json!({"updated_at": "2026-02-30T00:00:00"}), "$.updated_at"),
            (
                json!({"updated_at": "2026-01-01T00:00:00+0200"}),
                "$.updated_at",
            ),
            (
                json!({"updated_at": "2026-01-01T00:00:00+02"}),
                "$.updated_at",
            ),
            (
                json!({"updated_at": "2026-01-01T00:00:00+00"}),
                "$.updated_at",
            ),
            (json!({"avatar_photo_id": 1.5}), "$.avatar_photo_id"),
            (json!({"avatar_photo_id": "1x"}), "$.avatar_photo_id"),
            (json!({"avatar_photo_id": true}), "$.avatar_photo_id"),
            (json!([]), "$"),
        ] {
            let error = body("/api/chats/ab", old.clone()).unwrap_err().to_string();
            assert!(error.contains(&format!(" {place}: ")), "{old}: {error}");
        }
    }

    #[test]
    fn a_wrong_length_is_not_repaired() {
        let mut old = answer(json!({"is_forum": 1}));
        old["headers"]["content-length"] = json!(["99"]);
        let new = expected_response("/api/chats/ab", &old).unwrap();
        assert_eq!(new["headers"]["content-length"], json!(["102"]));
    }

    #[test]
    fn a_table_row_that_makes_no_sense_is_an_error() {
        assert!(read_table("| `GET` | `/a` | `b` | number | x |").is_err());
        assert!(read_table("| `GET` | `/a` | `b[` | boolean | x |").is_err());
        assert!(read_table("| `GET` | `/a` | `b..c` | boolean | x |").is_err());
        assert!(read_table("| `a` | `b` |\ntext").unwrap().is_empty());
        assert_eq!(TABLE.len(), FIELDS);
    }

    #[test]
    fn only_account_numbers_count_as_accounts() {
        let accounts = listed_accounts(
            &json!({"body": {"accounts": [{"id": 1}, {"id": "2"}, {"id": true}, {}, 5]}}),
        );
        assert_eq!(accounts, BTreeSet::from([1]));
        assert_eq!(
            listed_accounts(&json!({"body": [{"id": 3}]})),
            BTreeSet::from([3])
        );
        assert_eq!(listed_accounts(&json!({"body": "x"})), BTreeSet::new());
    }
}
