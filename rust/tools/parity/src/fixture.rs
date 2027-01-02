// SPDX-License-Identifier: GPL-3.0-or-later
//! A synthetic archive at an old Alembic revision.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::os::unix::fs::symlink;
use std::path::Path;

use anyhow::{Context, Result, bail};
use serde_json::{Map, Value, json};

use crate::archive::{Backend, Target, ident, literal};

/// From the first revision with share tokens to the last one without chat refs. Only the
/// application can make those.
pub const REVISIONS: std::ops::RangeInclusive<u32> = 10..=21;

/// The media files, with their content.
pub fn media_files() -> [(&'static str, Vec<u8>); 5] {
    [
        ("1001/photo_1.jpg", b"synthetic photo one\n".to_vec()),
        ("-2002/report.bin", (0..=255).collect()),
        (
            "-1000000003003/a_sticker.webm",
            b"synthetic webm sticker".to_vec(),
        ),
        (
            "4004/123456789012_legacy.jpg",
            b"synthetic file in a stale positive folder".to_vec(),
        ),
        (
            "avatars/chats/-2002_55.jpg",
            b"synthetic avatar without a row".to_vec(),
        ),
    ]
}

const LINKS: [(&str, &str); 2] = [
    ("shared/photo_1.jpg", "../1001/photo_1.jpg"),
    ("shared/dangling.jpg", "../gone/none.jpg"),
];

fn write_media(media: &Path) -> Result<()> {
    let place = |name: &str| -> Result<_> {
        let path = media.join(name);
        fs::create_dir_all(path.parent().expect("a file in a folder"))?;
        Ok(path)
    };
    for (name, data) in media_files() {
        fs::write(place(name)?, data)?;
    }
    for (name, target) in LINKS {
        symlink(target, place(name)?)?;
    }
    Ok(())
}

/// The columns of a table, and if a row must give a value for them.
fn columns(target: &Target, table: &str) -> Result<BTreeMap<String, bool>> {
    let text = |cell: &Value| cell[1].as_str().unwrap_or_default().to_owned();
    if target.backend() == Backend::Postgres {
        let found = target.query(&format!(
            "SELECT column_name::text, is_nullable='NO' AND column_default IS NULL AND is_identity='NO'
                 AND is_generated='NEVER'
             FROM information_schema.columns WHERE table_schema='public' AND table_name={}",
            literal(table)
        ))?;
        return Ok(found
            .rows
            .iter()
            .map(|row| (text(&row[0]), row[1][1] == true))
            .collect());
    }
    let found = target.query(&format!("PRAGMA table_info({})", ident(table)))?;
    let set = |cell: &Value| text(cell) != "0";
    let keys = found.rows.iter().filter(|row| set(&row[5])).count();
    let column = |row: &Vec<Value>| {
        // A single integer key gets its value from SQLite.
        let own = set(&row[5]) && keys == 1 && text(&row[2]).eq_ignore_ascii_case("INTEGER");
        (text(&row[1]), set(&row[3]) && row[4].is_null() && !own)
    };
    Ok(found.rows.iter().map(column).collect())
}

fn sql_value(value: &Value, media: &str) -> Result<String> {
    Ok(match value {
        Value::Null => "NULL".into(),
        Value::Number(number) => number.to_string(),
        Value::String(text) => literal(&text.replacen("{media}", media, 1)),
        other => bail!("no SQL form for {other}"),
    })
}

type Row = (String, Map<String, Value>);

/// The synthetic rows. Python never enforced the keys of SQLite, so real SQLite archives also
/// have rows whose parent is gone.
pub fn rows(orphans: bool) -> Vec<Row> {
    let data: Value =
        serde_json::from_str(include_str!("../fixtures/fixture.json")).expect("valid JSON");
    let list = |name: &str| data[name].as_array().expect("a list").clone();
    let mut rows = list("rows");
    if orphans {
        rows.extend(list("orphans"));
    }
    let row = |row: Value| -> Row {
        let values = row[1].as_object().expect("a row").clone();
        (row[0].as_str().expect("a table").to_owned(), values)
    };
    rows.into_iter().map(row).collect()
}

/// Insert the rows with the columns that this revision has, and say what was left out.
pub fn seed(target: &Target, rows: &[Row]) -> Result<Value> {
    let (mut live, mut tables, mut left_out) = (BTreeMap::new(), BTreeSet::new(), BTreeSet::new());
    let mut statements = Vec::new();
    let media = target.media().display().to_string();
    for (table, row) in rows {
        if !live.contains_key(table) {
            live.insert(table, columns(target, table)?);
        }
        let live = &live[table];
        if live.is_empty() {
            tables.insert(table);
            continue;
        }
        let required = live
            .iter()
            .filter(|(name, required)| **required && !row.contains_key(*name));
        let missing: Vec<_> = required.map(|(name, _)| name).collect();
        if !missing.is_empty() {
            bail!(
                "the fixture row for {table} lacks the required columns {missing:?} of this revision"
            );
        }
        let (mut names, mut values) = (Vec::new(), Vec::new());
        for (name, value) in row {
            if live.contains_key(name) {
                names.push(ident(name));
                values.push(sql_value(value, &media)?);
            } else {
                left_out.insert((table, name));
            }
        }
        let (names, values) = (names.join(", "), values.join(", "));
        statements.push(format!(
            "INSERT INTO {} ({names}) VALUES ({values})",
            ident(table)
        ));
    }
    target
        .execute(&statements.join(";\n"))
        .context("cannot insert the fixture")?;
    Ok(json!({"tables": tables, "columns": left_out}))
}

/// Fill an archive that Alembic has already made.
pub fn fill(target: &Target) -> Result<Value> {
    write_media(&target.media())?;
    seed(target, &rows(target.backend() == Backend::Sqlite))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::Store;
    use crate::files;

    #[test]
    fn the_rows_match_the_files() {
        let rows = rows(true);
        assert_eq!(rows.len(), 58);
        let media: Vec<_> = rows.iter().filter(|(table, _)| table == "media").collect();
        let mut checked = 0;
        for (name, data) in media_files() {
            let path = format!("{{media}}/{name}");
            for (_, row) in media.iter().filter(|(_, row)| row["file_path"] == path) {
                let folder = tempfile::tempdir().unwrap();
                fs::write(folder.path().join("x"), &data).unwrap();
                let hash = files::sha256(&folder.path().join("x")).unwrap();
                assert_eq!(
                    (&row["content_hash"], &row["file_size"]),
                    (&json!(hash), &json!(data.len()))
                );
                checked += 1;
            }
        }
        assert_eq!(checked, 4);
    }

    #[test]
    fn a_row_keeps_to_the_columns_of_the_revision() {
        let folder = tempfile::tempdir().unwrap();
        let target = Target::sqlite(folder.path());
        fs::create_dir_all(target.backups()).unwrap();
        let Store::Sqlite(file) = &target.store else {
            unreachable!()
        };
        let db = rusqlite::Connection::open(file).unwrap();
        db.execute_batch("CREATE TABLE a (id INTEGER PRIMARY KEY, x TEXT NOT NULL, y REAL, z TEXT NOT NULL DEFAULT 'd')")
            .unwrap();
        let row =
            |table: &str, values: Value| (table.to_owned(), values.as_object().unwrap().clone());
        let good = [
            row(
                "a",
                json!({"x": "it's {media}", "y": 1577934245.25, "new": 1}),
            ),
            row("b", json!({"id": 1})),
        ];
        let skipped = seed(&target, &good).unwrap();
        assert_eq!(skipped, json!({"tables": ["b"], "columns": [["a", "new"]]}));
        let found = target.query("SELECT * FROM a").unwrap().rows;
        let text = format!("it's {}", target.media().display());
        assert_eq!(
            json!(found),
            json!([[
                ["int", "1"],
                ["text", text],
                ["float", "1577934245.25"],
                ["text", "d"]
            ]])
        );
        assert!(seed(&target, &[row("a", json!({"y": 1}))]).is_err());
    }
}
