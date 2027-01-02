// SPDX-License-Identifier: GPL-3.0-or-later
//! The differences between two schemas as the released Python reflects them.
//!
//! The rules and the keys are those of `tests/test_schema_parity.py` of 9.14.2. Its two
//! sides are called `orm` (left) and `alembic` (right).

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Result, bail};
use serde_json::{Value, json};

use crate::archive::Backend;
use crate::dump::V10;

/// What differs, by a key that names the place.
pub type Differences = BTreeMap<String, String>;

/// The names that only `left` has, that only `right` has, and that both have.
fn split<'a>(left: &'a Value, right: &'a Value) -> [Vec<&'a String>; 3] {
    fn names(value: &Value) -> BTreeSet<&String> {
        value
            .as_object()
            .map(|map| map.keys().collect())
            .unwrap_or_default()
    }
    let (left, right) = (names(left), names(right));
    [&left - &right, &right - &left, &left & &right].map(|names| names.into_iter().collect())
}

pub fn diff(left: &Value, right: &Value) -> Differences {
    let mut found = Differences::new();
    let mut add = |key: String, left: &Value, right: &Value| {
        found.insert(key, format!("ORM={left} Alembic={right}"));
    };
    let [ours, theirs, both] = split(left, right);
    for table in ours {
        add(
            format!("table-only-in-orm:{table}"),
            &true.into(),
            &false.into(),
        );
    }
    for table in theirs {
        add(
            format!("table-only-in-alembic:{table}"),
            &false.into(),
            &true.into(),
        );
    }
    for table in both {
        let (left, right) = (&left[table], &right[table]);
        let parts = [
            ("columns", "column", "."),
            ("indexes", "index", "."),
            ("unique_constraints", "unique", "."),
            ("foreign_keys", "fk", ":"),
        ];
        for (part, label, mark) in parts {
            let (left, right) = (&left[part], &right[part]);
            let [ours, theirs, both] = split(left, right);
            for name in ours {
                add(
                    format!("{label}-only-in-orm:{table}{mark}{name}"),
                    &left[name],
                    &Value::Null,
                );
            }
            for name in theirs {
                add(
                    format!("{label}-only-in-alembic:{table}{mark}{name}"),
                    &Value::Null,
                    &right[name],
                );
            }
            for name in both.into_iter().filter(|name| left[*name] != right[*name]) {
                let (left, right) = (&left[name], &right[name]);
                match part {
                    "columns" => {
                        let facts = [
                            ("nullable", "nullable"),
                            ("type", "type"),
                            ("server_default", "server-default"),
                        ];
                        for (fact, label) in facts
                            .into_iter()
                            .filter(|(fact, _)| left[fact] != right[fact])
                        {
                            add(format!("{label}:{table}.{name}"), &left[fact], &right[fact]);
                        }
                    }
                    "foreign_keys" => add(format!("fk-name:{table}:{name}"), left, right),
                    _ => add(format!("{label}-differs:{table}.{name}"), left, right),
                }
            }
        }
        if left["primary_key"] != right["primary_key"] {
            add(
                format!("primary-key:{table}"),
                &left["primary_key"],
                &right["primary_key"],
            );
        }
    }
    found
}

/// The index that v10 adds and that reflection sees: its table, its name and its exact form.
fn v10_index(backend: Backend) -> (&'static str, &'static str, Value) {
    let (table, name, columns) = match backend {
        Backend::Postgres => (
            "media_transcripts",
            "ix_media_transcripts_event_at",
            json!(["completed_at", "id"]),
        ),
        Backend::Sqlite => (
            "messages",
            "idx_messages_account_chat_date_desc",
            json!(["account_id", "chat_id", "date"]),
        ),
    };
    (table, name, json!({"columns": columns, "unique": false}))
}

/// The differences between a Python and a Rust archive that are not the additions of v10.
pub fn python_to_rust(python: &Value, rust: &Value, backend: Backend) -> Differences {
    let mut found = diff(python, rust);
    for table in &V10.tables {
        found.remove(&format!("table-only-in-alembic:{table}"));
    }
    let (table, name, form) = v10_index(backend);
    if rust[table]["indexes"][name] == form {
        found.remove(&format!("index-only-in-alembic:{table}.{name}"));
    }
    found
}

/// Take the additions of v10 out of `found`, and fail if one of them is not there. Then one
/// side is a v10 archive, `orm` or `alembic`, and the other is not.
pub fn without_additions(found: &mut Differences, side: &str, backend: Backend) -> Result<()> {
    let tables = V10
        .tables
        .iter()
        .map(|table| format!("table-only-in-{side}:{table}"));
    let columns = V10
        .columns
        .iter()
        .map(|(table, column)| format!("column-only-in-{side}:{table}.{column}"));
    let (table, name, _) = v10_index(backend);
    let index = [format!("index-only-in-{side}:{table}.{name}")];
    for key in tables.chain(columns).chain(index) {
        if found.remove(&key).is_none() {
            bail!(
                "the v10 archive has no {}",
                key.split_once(':').expect("a key").1
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> Value {
        json!({"t": {
            "columns": {"c": {"type": "INTEGER", "nullable": false, "server_default": null}},
            "indexes": {"ix_c": {"columns": ["c"], "unique": false}},
            "unique_constraints": {"uq_c": ["c"]},
            "primary_key": ["c"],
            "foreign_keys": {"c->other(id)": "fk_c"},
        }})
    }

    #[test]
    fn every_kind_of_difference_has_its_key() {
        assert!(diff(&base(), &base()).is_empty());
        for (place, value, key) in [
            ("/t/columns", json!({}), "column-only-in-orm:t.c"),
            ("/t/columns/c/nullable", json!(true), "nullable:t.c"),
            ("/t/columns/c/type", json!("BIGINT"), "type:t.c"),
            (
                "/t/columns/c/server_default",
                json!("0"),
                "server-default:t.c",
            ),
            ("/t/indexes", json!({}), "index-only-in-orm:t.ix_c"),
            (
                "/t/indexes/ix_c/unique",
                json!(true),
                "index-differs:t.ix_c",
            ),
            (
                "/t/indexes/ix_c/columns",
                json!(["c", "d"]),
                "index-differs:t.ix_c",
            ),
            (
                "/t/unique_constraints",
                json!({}),
                "unique-only-in-orm:t.uq_c",
            ),
            (
                "/t/unique_constraints/uq_c",
                json!(["d"]),
                "unique-differs:t.uq_c",
            ),
            ("/t/primary_key", json!([]), "primary-key:t"),
            (
                "/t/foreign_keys",
                json!({}),
                "fk-only-in-orm:t:c->other(id)",
            ),
            (
                "/t/foreign_keys/c->other(id)",
                json!(null),
                "fk-name:t:c->other(id)",
            ),
            ("", json!({}), "table-only-in-orm:t"),
        ] {
            let mut other = base();
            *other.pointer_mut(place).expect(place) = value;
            assert_eq!(diff(&base(), &other).into_keys().collect::<Vec<_>>(), [key]);
            if key.contains("only-in-orm") {
                let mirror = key.replace("orm", "alembic");
                assert_eq!(
                    diff(&other, &base()).into_keys().collect::<Vec<_>>(),
                    [mirror]
                );
            }
        }
    }

    #[test]
    fn only_the_exact_new_index_is_accepted() {
        let table = || json!({"columns": {}, "indexes": {}, "primary_key": [], "foreign_keys": {}, "unique_constraints": {}});
        for backend in [Backend::Sqlite, Backend::Postgres] {
            let (name, index, form) = v10_index(backend);
            let python = json!({name: table(), "chat_folders": table()});
            let mut rust = python.clone();
            rust[name]["indexes"][index] = form;
            rust["drafts"] = table();
            assert!(python_to_rust(&python, &rust, backend).is_empty());
            rust[name]["indexes"][index]["unique"] = true.into();
            assert_eq!(python_to_rust(&python, &rust, backend).len(), 1);
            rust["more"] = table();
            assert_eq!(python_to_rust(&python, &rust, backend).len(), 2);
            // An index that 9.x has and v10 lost is never an addition.
            assert_eq!(python_to_rust(&rust, &python, backend).len(), 3);
        }
    }

    #[test]
    fn a_missing_addition_is_an_error() {
        let all = |side: &str| -> Differences {
            [
                format!("table-only-in-{side}:drafts"),
                format!("table-only-in-{side}:draft_versions"),
                format!("table-only-in-{side}:draft_consumptions"),
                format!("column-only-in-{side}:chat_folders.ref"),
                format!("index-only-in-{side}:messages.idx_messages_account_chat_date_desc"),
            ]
            .map(|key| (key, String::new()))
            .into()
        };
        let mut found = all("orm");
        without_additions(&mut found, "orm", Backend::Sqlite).unwrap();
        assert!(found.is_empty());
        for key in all("alembic").into_keys() {
            let mut found = all("alembic");
            found.remove(&key);
            assert!(
                without_additions(&mut found, "alembic", Backend::Sqlite).is_err(),
                "{key}"
            );
        }
        assert!(without_additions(&mut all("orm"), "alembic", Backend::Sqlite).is_err());
    }
}
