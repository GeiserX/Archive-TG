// SPDX-License-Identifier: GPL-3.0-or-later
//! Migrate archives of every old revision with Python 9.14.2 and with `ta-db`, and compare.
//!
//! Python makes the archives: one from each Alembic revision, the same without a stamp, a few
//! special ones, and the reference that Alembic itself upgrades. The ignored tests of `ta-db`
//! upgrade them with Rust. Then the schemas, the rows and the kept orphans must agree, and
//! Python must be able to open every result again. All databases are new and disposable.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::LazyLock;
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use clap::Args as Arguments;
use regex::Regex;
use serde_json::{Value, json};
use ta_xtask::process::canonical;

use crate::archive::{Backend, Cell, Cluster, Store, Target};
use crate::compare::work_folder;
use crate::dump::{V10, is_ref, restamp};
use crate::images::server_programs;
use crate::oracle::{Oracle, Reference};
use crate::run::run;
use crate::schema::{diff, without_additions};

#[derive(Arguments)]
pub struct Args {
    /// Checkout of this repository
    #[arg(long, default_value = ".")]
    repo: PathBuf,
    #[command(flatten)]
    reference: Reference,
    /// Leave PostgreSQL out
    #[arg(long)]
    sqlite_only: bool,
    /// PostgreSQL server programs [default: pg_config --bindir]
    #[arg(long)]
    pg_bindir: Option<PathBuf>,
}

/// The special archives: made by the ORM, by Alembic, by Rust alone, from 022 and 030 with
/// rows, with a half-finished 041, and the one that only Python upgrades.
const NAMES: [&str; 7] = [
    "orm",
    "alembic",
    "fresh",
    "early",
    "avatar",
    "partial",
    "reference",
];
const V9_REVISION: &str = "044";
const V10_REVISION: &str = "045";

/// The archives of old revisions: every one with its stamp, every one that can be recognised
/// without a stamp, and 021 without a stamp, which falls back to 018 and runs again from there.
pub fn legacy() -> Vec<(String, u32)> {
    let stamped = (1..=21).map(|revision| (format!("legacy{revision:03}"), revision));
    let unstamped = (2..=18)
        .chain([21])
        .map(|revision| (format!("unstamped{revision:03}"), revision));
    stamped.chain(unstamped).collect()
}

/// The archive that Alembic alone upgraded from the same start.
fn reference_of(name: &str, revision: u32) -> String {
    if name == "unstamped021" {
        "replay".into()
    } else {
        format!("oracle{revision:03}")
    }
}

type Archives = BTreeMap<String, Target>;

struct Test {
    oracle: Oracle,
    folder: PathBuf,
    package: PathBuf,
}

const SEED: &str = "
INSERT INTO accounts (label) VALUES ('other');
INSERT INTO chats (account_id,id,ref,type,last_synced_message_id)
    VALUES (1,-5000000000,'first','group',1),(2,-5000000000,'second','group',1);
INSERT INTO messages (account_id,chat_id,id,date,text,is_outgoing,is_pinned)
    VALUES (1,-5000000000,1,'2020-01-01 00:00:00','orchard',0,0),
           (2,-5000000000,1,'2020-01-01 00:00:00','garden',0,0);
INSERT INTO reactions (account_id,chat_id,message_id,emoji,count,created_at,removed_at)
    VALUES (1,-5000000000,1,'custom_73',2,'2020-02-01 00:00:00.123456','2020-03-01 00:00:00'),
           (2,-5000000000,1,'custom_73',4,'2020-01-01 00:00:00.123456',NULL);
INSERT INTO media (account_id,id,message_id,chat_id,type,file_name,downloaded)
    VALUES (1,'m',1,-5000000000,'video','a_sticker.webm',1)";

/// The rows of an archive at an old revision.
fn legacy_rows(revision: u32, stamped: bool, backend: Backend) -> Vec<String> {
    let mut sql = vec![
        "INSERT INTO chats (id,type,last_synced_message_id) VALUES (-1000000000042,'group',7)"
            .to_owned(),
    ];
    let mut add = |statement: &str| sql.push(statement.to_owned());
    let (pinned, flag) = if revision >= 4 {
        (",is_pinned", ",1")
    } else {
        ("", "")
    };
    add(&format!(
        "INSERT INTO messages (id,chat_id,date,text,is_outgoing,raw_data{pinned})
         VALUES (7,-1000000000042,'2020-01-01 00:00:00','orchard',1,'broken'{flag}),
                (8,-1000000000042,'2020-01-01 00:00:00','phantom',0,'{{\"action_type\": \"user_left\"}}'{flag})"
    ));
    add(
        "INSERT INTO reactions (message_id,chat_id,emoji,count,created_at)
         VALUES (7,-1000000000042,'custom_73',2,'2020-01-01 00:00:00')",
    );
    add(
        "INSERT INTO metadata VALUES ('cached_stats','x'), ('stats_calculated_at','y'), ('keep','z')",
    );
    // 013 renames the folders, so an older archive still has the short id in its paths.
    let folder = if revision < 13 {
        "42"
    } else {
        "-1000000000042"
    };
    let media = |id: &str, message: u32, file: &str| {
        format!(
            "INSERT INTO media (id,message_id,chat_id,type,file_path,downloaded)
             VALUES ('{id}',{message},-1000000000042,'photo','files/{folder}/{file}',1)"
        )
    };
    if revision < 5 {
        add(
            "UPDATE messages SET media_id='m',media_type='photo',media_path='files/42/a' WHERE id=7",
        );
    } else {
        add(&media("m", 7, "a"));
    }
    if revision >= 7 {
        add(
            "INSERT INTO viewer_accounts (username,password_hash,salt,allowed_chat_ids)
             VALUES ('sample','a','b','[-1000000000042, 0]'),('bad','x','y','malformed')",
        );
    }
    if revision >= 10 {
        add(
            "INSERT INTO viewer_tokens (token_hash,token_salt,created_by,allowed_chat_ids)
             VALUES ('t','s','owner','[]')",
        );
        if revision < 21 {
            add("UPDATE viewer_tokens SET is_revoked=NULL");
        }
    }
    if revision >= 15 {
        add(
            "INSERT INTO message_versions (message_id,chat_id,date,change_hash,text)
             VALUES (7,-1000000000042,'2019-01-01 00:00:00','original','old')",
        );
    }
    // Python never enforced the keys of SQLite, and a bulk restore skips the triggers of
    // PostgreSQL, so archives hold rows whose parent is gone. 005 clears unknown users once,
    // 021 drops reactions only where it adds their key, and 022 and 037 keep the rest.
    if backend == Backend::Postgres {
        add("SET LOCAL session_replication_role = replica");
    }
    add("UPDATE reactions SET user_id=424242 WHERE message_id=7");
    if backend == Backend::Sqlite {
        add(
            "INSERT INTO reactions (message_id,chat_id,emoji,count,created_at)
             VALUES (99,-1000000000042,'x',1,'2020-01-01 00:00:00')",
        );
        if revision >= 5 {
            add(&media("o", 99, "o"));
        }
        if revision >= 6 {
            add("INSERT INTO chat_folder_members (folder_id,chat_id) VALUES (3,-1000000000042)");
        }
    }
    if !stamped {
        add("DROP TABLE alembic_version");
    }
    sql
}

/// The only value of a query.
fn one(target: &Target, sql: &str) -> Result<Cell> {
    let rows = target.query(sql)?.rows;
    match rows.as_slice() {
        [row] if row.len() == 1 => Ok(row[0].clone()),
        _ => bail!("expected one value from {sql}"),
    }
}

fn expect(target: &Target, sql: &str, wanted: &Value) -> Result<()> {
    let found = target.query(sql)?.rows;
    ensure!(
        json!(found) == *wanted,
        "{sql}: expected {wanted}, found {}",
        json!(found)
    );
    Ok(())
}

fn expect_count(target: &Target, sql: &str, wanted: u32) -> Result<()> {
    expect(target, sql, &json!([[["int", wanted.to_string()]]]))
}

/// The broken keys of SQLite, as pairs of table and parent.
fn violations(target: &Target) -> Result<Vec<[String; 2]>> {
    if target.backend() == Backend::Postgres {
        return Ok(Vec::new());
    }
    let rows = target.query("PRAGMA foreign_key_check")?.rows;
    let text = |cell: &Cell| cell[1].as_str().unwrap_or_default().to_owned();
    let mut found: Vec<_> = rows
        .iter()
        .map(|row| [text(&row[0]), text(&row[2])])
        .collect();
    found.sort();
    Ok(found)
}

/// What an upgraded archive must hold, whoever upgraded it.
fn verify(
    target: &Target,
    seeded: bool,
    avatar: bool,
    carried: &[[String; 2]],
    revision: &str,
) -> Result<()> {
    expect(
        target,
        "SELECT version_num FROM alembic_version",
        &json!([[["text", revision]]]),
    )?;
    expect(
        target,
        "SELECT label FROM accounts WHERE id=1",
        &json!([[["text", "default"]]]),
    )?;
    let sqlite = target.backend() == Backend::Sqlite;
    if seeded {
        let history = "SELECT account_id,count,previous_count FROM reaction_history ORDER BY account_id,count";
        let int = |n: u32| json!(["int", n.to_string()]);
        let wanted = json!([
            [int(1), int(0), int(2)],
            [int(1), int(2), null],
            [int(2), int(4), null]
        ]);
        expect(target, history, &wanted)?;
        expect(
            target,
            "SELECT type FROM media",
            &json!([[["text", "sticker"]]]),
        )?;
        let seen = one(
            target,
            "SELECT first_seen FROM custom_emoji WHERE document_id=73",
        )?;
        // SQLite keeps the text that was written, so its form counts too.
        let wanted = if sqlite {
            json!(["text", "2020-01-01 00:00:00.123456"])
        } else {
            json!(["datetime", "2020-01-01T00:00:00.123456"])
        };
        ensure!(seen == wanted, "first_seen of the emoji is {seen}");
        expect_count(
            target,
            "SELECT count(*) FROM avatar_history",
            u32::from(avatar),
        )?;
        let search = if sqlite {
            "SELECT count(*) FROM messages_fts WHERE messages_fts MATCH 'orch*'"
        } else {
            "SELECT count(*) FROM messages WHERE text_search @@ to_tsquery('simple','orch:*')"
        };
        expect_count(target, search, 1)?;
    } else {
        target.execute("INSERT INTO accounts (label) VALUES ('next')")?;
        expect_count(target, "SELECT id FROM accounts WHERE label='next'", 2)?;
    }
    if sqlite {
        let found = violations(target)?;
        ensure!(
            found == carried,
            "broken keys: expected {carried:?}, found {found:?}"
        );
        let triggers =
            "SELECT count(*) FROM sqlite_schema WHERE type='trigger' AND name LIKE '%_fts_%'";
        expect_count(target, triggers, 6)
    } else {
        let index = one(
            target,
            "SELECT indexdef FROM pg_indexes WHERE indexname='idx_messages_text_trgm'",
        )?;
        ensure!(
            index[1]
                .as_str()
                .unwrap_or_default()
                .contains("gin_trgm_ops"),
            "no trigram index"
        );
        let indexes =
            "SELECT count(*) FROM pg_indexes WHERE indexdef LIKE '%USING gin (text_search)%'";
        expect_count(target, indexes, 2)
    }
}

/// The chats that a viewer may open, by id. Each ref is generated, and must be one of `chats`.
fn granted(grants: &Cell, chats: &BTreeMap<String, Cell>) -> Result<Vec<Cell>> {
    let refs: Vec<String> = serde_json::from_str(grants[1].as_str().unwrap_or_default())
        .with_context(|| format!("the chats of a viewer are not a list of refs: {grants}"))?;
    let chat = |r: &String| chats.get(r).cloned();
    let chat = |r| chat(r).with_context(|| format!("a viewer may open the unknown chat {r:?}"));
    refs.iter().map(chat).collect()
}

/// The rows of an upgraded old archive, with the chat in place of a viewer's generated ref.
fn kept_rows(target: &Target) -> Result<Vec<Vec<String>>> {
    const TABLES: [(&str, &str); 9] = [
        ("accounts", "id,label"),
        (
            "messages",
            "id,account_id,chat_id,date,text,is_outgoing,is_pinned,raw_data",
        ),
        (
            "media",
            "id,account_id,message_id,chat_id,type,file_path,downloaded",
        ),
        (
            "message_versions",
            "id,account_id,message_id,chat_id,date,text,change_hash",
        ),
        (
            "reactions",
            "id,account_id,message_id,chat_id,emoji,count,user_id",
        ),
        ("chat_folder_members", "folder_id,account_id,chat_id"),
        (
            "reaction_history",
            "message_id,account_id,chat_id,emoji,count",
        ),
        ("metadata", "key,value"),
        (
            "viewer_tokens",
            "id,is_revoked,allowed_accounts,allowed_chat_refs",
        ),
    ];
    let chats = target
        .query("SELECT ref,id FROM chats WHERE account_id=1")?
        .rows;
    let text = |cell: &Cell| {
        (cell[0] == "text")
            .then(|| cell[1].as_str())
            .flatten()
            .unwrap_or_default()
            .to_owned()
    };
    let refs: BTreeMap<_, _> = chats
        .iter()
        .map(|row| (text(&row[0]), row[1].clone()))
        .collect();
    ensure!(
        chats.len() == 1 && refs.keys().all(|r| is_ref(r)),
        "expected one chat with a good ref"
    );
    let read = |sql: &str| -> Result<Vec<String>> {
        let rows = target.query(sql)?.rows;
        let mut rows: Vec<_> = rows.iter().map(|row| json!(row).to_string()).collect();
        rows.sort();
        Ok(rows)
    };
    let mut found = Vec::new();
    for (table, columns) in TABLES {
        found.push(read(&format!("SELECT {columns} FROM {table}"))?);
    }
    ensure!(!found[1].is_empty(), "the upgraded archive has no message");
    let viewers = target
        .query("SELECT username,allowed_accounts,allowed_chat_refs FROM viewer_accounts")?
        .rows;
    let viewer = |row: &Vec<Cell>| -> Result<String> {
        Ok(json!([row[0], row[1], granted(&row[2], &refs)?]).to_string())
    };
    let mut viewers = viewers.iter().map(viewer).collect::<Result<Vec<_>>>()?;
    viewers.sort();
    found.push(viewers);
    let tables = match target.backend() {
        Backend::Sqlite => "SELECT name FROM sqlite_schema WHERE type='table'",
        Backend::Postgres => "SELECT tablename::text FROM pg_tables WHERE schemaname='public'",
    };
    if target
        .query(tables)?
        .rows
        .iter()
        .any(|row| row[0][1] == "_messages_media_backup")
    {
        found.push(read("SELECT * FROM _messages_media_backup")?);
    }
    Ok(found)
}

/// The names of the SQLite indexes. Reflection leaves out an index on an expression.
fn sqlite_indexes(target: &Target) -> Result<BTreeSet<String>> {
    let rows = target
        .query("SELECT name, tbl_name FROM sqlite_schema WHERE type='index'")?
        .rows;
    let text = |cell: &Cell| cell[1].as_str().unwrap_or_default().to_owned();
    let own = rows
        .iter()
        .filter(|row| !V10.tables.contains(&text(&row[1])));
    Ok(own.map(|row| text(&row[0])).collect())
}

/// Fail on an index that 9.x does not have and v10 may not add.
fn only_known_indexes(target: &Target, reference: &Target) -> Result<()> {
    if target.backend() == Backend::Postgres {
        return Ok(());
    }
    let (ours, theirs) = (sqlite_indexes(target)?, sqlite_indexes(reference)?);
    let extra: Vec<_> = ours
        .difference(&theirs)
        .filter(|name| !V10.sqlite_indexes.contains(name))
        .collect();
    ensure!(extra.is_empty(), "unknown indexes {extra:?}");
    Ok(())
}

/// The number of tests that passed in the output of `cargo test`.
pub fn passed(output: &str) -> Option<u32> {
    static RESULT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?m)^test result: ok\. ([0-9]+) passed; 0 failed;").expect("a valid pattern")
    });
    let mut results = RESULT.captures_iter(output);
    let count = results.next()?[1].parse().ok()?;
    results.next().is_none().then_some(count)
}

impl Test {
    /// Run the ignored tests of one test file of ta-db on the archives in the folder.
    fn cargo(&self, name: &str) -> Result<()> {
        let mut command = Command::new("cargo");
        command
            .args(["test", "--locked", "--test", name, "--", "--ignored"])
            .current_dir(&self.package);
        command
            .env_remove("DATABASE_URL")
            .env_remove("PGPORT")
            .env("BACKUP_PATH", &self.folder);
        command
            .env("TA_DB_FIXTURES", &self.folder)
            .env("PGPASSFILE", self.folder.join("unused"));
        let ran = run(&mut command, Stdio::null(), Duration::from_secs(3600))?;
        print!("{}", ran.stdout);
        let count = passed(&ran.stdout).unwrap_or(0);
        if ran.code != Some(0) || count == 0 {
            eprintln!("{}", ran.stderr);
            bail!("the ta-db test {name} failed, or ran no test");
        }
        Ok(())
    }

    fn snapshot(&mut self, target: &Target) -> Result<Value> {
        let schema = self.oracle.ask(&json!(["snapshot", target.url()]))?;
        ensure!(
            schema.as_object().is_some_and(|tables| !tables.is_empty()),
            "the reference saw no table"
        );
        Ok(schema)
    }

    fn upgrade(&mut self, target: &Target, revision: &str) -> Result<()> {
        self.oracle.upgrade(&target.url(), revision)
    }

    /// Alembic must open a Rust archive once its stamp is back at 044.
    fn reopen(&mut self, target: &Target) -> Result<()> {
        restamp(target)?;
        self.upgrade(target, "head")
    }

    /// Make an archive at an old revision.
    fn prepare(&mut self, target: &Target, revision: u32, stamped: bool) -> Result<()> {
        self.upgrade(target, &format!("{revision:03}"))?;
        target.execute(&legacy_rows(revision, stamped, target.backend()).join(";\n"))
    }

    /// Everything that Python makes before Rust runs.
    fn build(&mut self, archives: &Archives) -> Result<()> {
        self.oracle
            .ask(&json!(["create_all", archives["orm"].url()]))?;
        self.upgrade(&archives["alembic"], "head")?;
        for (name, revision) in [("early", "022"), ("avatar", "030"), ("reference", "022")] {
            self.upgrade(&archives[name], revision)?;
            archives[name].execute(SEED)?;
        }
        archives["avatar"].execute("UPDATE chats SET avatar_photo_id=55 WHERE account_id=1")?;
        self.upgrade(&archives["reference"], "head")?;
        self.upgrade(&archives["partial"], "040")?;
        for column in ["diarize", "job_stored_at", "copied_from_id"] {
            archives["partial"].execute(&format!(
                "ALTER TABLE media_transcripts DROP COLUMN {column}"
            ))?;
        }
        for (name, revision) in legacy() {
            self.prepare(&archives[&name], revision, name.starts_with("legacy"))?;
        }
        for revision in 1..=21 {
            let target = &archives[&format!("oracle{revision:03}")];
            self.prepare(target, revision, true)?;
            self.upgrade(target, "head")?;
        }
        let replay = &archives["replay"];
        self.prepare(replay, 21, true)?;
        replay.execute("UPDATE alembic_version SET version_num='018'")?;
        self.upgrade(replay, "head")
    }

    /// Compare the Rust results on one backend.
    fn compare(&mut self, archives: &Archives) -> Result<()> {
        let backend = archives["orm"].backend();
        // Read before any archive is opened again.
        let expected = self.snapshot(&archives["alembic"])?;
        for (name, revision) in legacy() {
            let (target, reference) = (&archives[&name], &archives[&reference_of(&name, revision)]);
            self.compare_legacy(target, reference, revision)
                .with_context(|| format!("{} {name}", backend.name()))?;
        }
        for name in NAMES {
            self.compare_named(name, archives, &expected)
                .with_context(|| format!("{} {name}", backend.name()))?;
        }
        println!(
            "{} ORM, Alembic and Rust schemas and fixture rows agree",
            backend.name()
        );
        Ok(())
    }

    fn compare_legacy(&mut self, target: &Target, reference: &Target, revision: u32) -> Result<()> {
        let mut found = diff(&self.snapshot(reference)?, &self.snapshot(target)?);
        without_additions(&mut found, "alembic", target.backend())?;
        ensure!(found.is_empty(), "the schemas differ: {found:?}");
        let (ours, theirs) = (kept_rows(target)?, kept_rows(reference)?);
        for (ours, theirs) in ours.iter().zip(&theirs) {
            ensure!(
                ours == theirs,
                "the rows differ: Python {theirs:?}, Rust {ours:?}"
            );
        }
        ensure!(
            ours.len() == theirs.len(),
            "only one side has _messages_media_backup"
        );
        let carried = violations(reference)?;
        if target.backend() == Backend::Sqlite && revision >= 6 {
            let folder = ["chat_folder_members", "chat_folders"].map(str::to_owned);
            ensure!(
                carried.contains(&folder),
                "the reference lost the orphan of the folder"
            );
        }
        verify(target, false, false, &carried, V10_REVISION)?;
        only_known_indexes(target, reference)?;
        self.reopen(target)
    }

    fn compare_named(&mut self, name: &str, archives: &Archives, expected: &Value) -> Result<()> {
        let target = &archives[name];
        // Rust upgraded the Alembic archive too, so the expected schema has the additions of
        // v10. Only the reference is still a Python archive.
        let mut found = diff(expected, &self.snapshot(target)?);
        if name == "reference" {
            without_additions(&mut found, "orm", target.backend())?;
        }
        ensure!(found.is_empty(), "the schemas differ: {found:?}");
        if name == "orm" {
            expect_count(target, "SELECT count(*) FROM accounts", 0)?;
        } else {
            let seeded = ["early", "avatar", "reference"].contains(&name);
            let revision = if name == "reference" {
                V9_REVISION
            } else {
                V10_REVISION
            };
            verify(target, seeded, name == "avatar", &[], revision)?;
        }
        only_known_indexes(target, &archives["reference"])?;
        self.reopen(target)
    }

    /// 9.x writes to every table that v10 indexes and to chat_folders, then v10 opens it again.
    fn rollback(&mut self, fresh: &Target) -> Result<()> {
        let indexes = sqlite_indexes(fresh)?;
        let missing: Vec<_> = V10
            .sqlite_indexes
            .iter()
            .filter(|name| !indexes.contains(*name))
            .collect();
        ensure!(
            missing.is_empty(),
            "the v10 archive has no index {missing:?}"
        );
        self.oracle.ask(&json!(["write", fresh.url()]))?;
        self.cargo("rollback")?;
        println!("sqlite 9.x wrote to a v10 archive and v10 reopened it");
        Ok(())
    }
}

/// Starts PostgreSQL on a socket in `folder`, and stops it when this goes.
struct Server {
    bin: PathBuf,
    data: PathBuf,
}

impl Server {
    fn start(bin: &Path, folder: &Path) -> Result<Self> {
        let server = Self {
            bin: bin.to_owned(),
            data: folder.join("cluster"),
        };
        let log = folder.join("pg.log");
        server.tool(
            "initdb",
            &["-U", "fixture", "-A", "trust", "--no-locale", "-E", "UTF8"],
        )?;
        let options = format!("-h '' -p 5432 -k {}", folder.display());
        server.tool(
            "pg_ctl",
            &[
                "-l",
                &log.display().to_string(),
                "-o",
                &options,
                "-w",
                "start",
            ],
        )?;
        Ok(server)
    }

    fn tool(&self, name: &str, args: &[&str]) -> Result<()> {
        let mut command = Command::new(self.bin.join(name));
        command.arg("-D").arg(&self.data).args(args);
        let ran = run(&mut command, Stdio::null(), Duration::from_secs(300))?;
        ensure!(ran.code == Some(0), "{name} failed: {}", ran.stderr);
        Ok(())
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        if let Err(error) = self.tool("pg_ctl", &["-m", "fast", "-w", "stop"]) {
            eprintln!("error: {error:#}");
        }
    }
}

fn exercise(args: &Args, folder: &Path) -> Result<()> {
    let repo = canonical(&args.repo).context("--repo must be a checkout")?;
    let reference = args.reference.checked()?;
    let server = if args.sqlite_only {
        None
    } else {
        Some(Server::start(
            &server_programs(args.pg_bindir.as_deref())?,
            folder,
        )?)
    };
    let oracle = Oracle::start(
        &reference,
        &[
            ("BACKUP_PATH", folder),
            ("PGPASSFILE", &folder.join("unused")),
        ],
    )?;
    let mut test = Test {
        oracle,
        folder: folder.to_owned(),
        package: repo.join("rust/crates/ta-db"),
    };
    let mut names: Vec<String> = NAMES.map(str::to_owned).into();
    names.extend(legacy().into_iter().map(|(name, _)| name));
    names.push("replay".into());
    names.extend((1..=21).map(|revision| format!("oracle{revision:03}")));
    let sqlite = |name: &String| {
        let store = Store::Sqlite(folder.join(format!("{name}.db")));
        (
            name.clone(),
            Target {
                root: folder.to_owned(),
                store,
            },
        )
    };
    let mut backends: Vec<Archives> = vec![names.iter().map(sqlite).collect()];
    if server.is_some() {
        let cluster = Cluster {
            socket: folder.to_owned(),
            user: "fixture".into(),
            port: 5432,
        };
        for name in &names {
            cluster.create(name, None)?;
        }
        let postgres = |name: &String| (name.clone(), Target::postgres(folder, &cluster, name));
        backends.push(names.iter().map(postgres).collect());
    }
    for archives in &backends {
        test.build(archives)?;
    }
    // The tests of ta-db upgrade every archive that this file names.
    let mut upgraded: Vec<_> = NAMES[..6].iter().map(|name| (*name).to_owned()).collect();
    upgraded.extend(legacy().into_iter().map(|(name, _)| name));
    fs::write(folder.join("fixture-marker"), upgraded.join("\n"))?;
    if server.is_some() {
        test.cargo("pg_keys")?;
        test.cargo("paths")?;
    }
    test.cargo("differential")?;
    for archives in &backends {
        test.compare(archives)?;
    }
    test.rollback(&backends[0]["fresh"])?;
    test.oracle.finish()
}

pub fn main(args: &Args) -> Result<()> {
    let folder = work_folder("ta-db-")?;
    let result = exercise(args, &folder);
    fs::remove_dir_all(&folder)?;
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_grant_must_name_a_known_chat() {
        let chats = BTreeMap::from([("r".repeat(22), json!(["int", "-42"]))]);
        let read = |grants: &str| granted(&json!(["text", grants]), &chats);
        let known = format!("[\"{}\"]", "r".repeat(22));
        assert_eq!(read(&known).unwrap(), [json!(["int", "-42"])]);
        assert!(read("[]").unwrap().is_empty());
        for bad in [r#"["<chat -42>"]"#, r#"["-42"]"#, "[-42]", "", "null"] {
            assert!(read(bad).is_err(), "{bad}");
        }
        assert!(granted(&Value::Null, &chats).is_err());
    }

    #[test]
    fn every_old_revision_is_an_archive() {
        let all = legacy();
        assert_eq!(all.len(), 39);
        let count = |prefix: &str| {
            all.iter()
                .filter(|(name, _)| name.starts_with(prefix))
                .count()
        };
        assert_eq!((count("legacy"), count("unstamped")), (21, 18));
        assert_eq!(reference_of("unstamped021", 21), "replay");
        assert_eq!(reference_of("legacy021", 21), "oracle021");
    }

    #[test]
    fn only_a_run_with_passed_tests_counts() {
        let line = |passed: u32, failed: u32| {
            let word = if failed == 0 { "ok" } else { "FAILED" };
            format!(
                "\ntest result: {word}. {passed} passed; {failed} failed; 0 ignored; 0 measured\n"
            )
        };
        assert_eq!(passed(&line(3, 0)), Some(3));
        assert_eq!(passed(&line(0, 0)), Some(0));
        assert_eq!(passed(&line(3, 1)), None);
        assert_eq!(passed(""), None);
        assert_eq!(passed(&(line(3, 0) + &line(1, 0))), None);
    }

    #[test]
    fn chats_ref_must_be_a_text_cell() {
        let folder = tempfile::tempdir().unwrap();
        let target = Target::sqlite(folder.path());
        fs::create_dir_all(target.backups()).unwrap();
        let db = rusqlite::Connection::open(target.backups().join("telegram_backup.db")).unwrap();
        db.execute_batch(
            "CREATE TABLE chats (account_id, id, ref);
             CREATE TABLE accounts (id, label);
             CREATE TABLE messages (id, account_id, chat_id, date, text, is_outgoing, is_pinned, raw_data);
             CREATE TABLE media (id, account_id, message_id, chat_id, type, file_path, downloaded);
             CREATE TABLE message_versions (id, account_id, message_id, chat_id, date, text, change_hash);
             CREATE TABLE reactions (id, account_id, message_id, chat_id, emoji, count, user_id);
             CREATE TABLE chat_folder_members (folder_id, account_id, chat_id);
             CREATE TABLE reaction_history (message_id, account_id, chat_id, emoji, count);
             CREATE TABLE metadata (key, value);
             CREATE TABLE viewer_tokens (id, is_revoked, allowed_accounts, allowed_chat_refs);
             CREATE TABLE viewer_accounts (username, allowed_accounts, allowed_chat_refs);
             INSERT INTO messages VALUES (1, 1, 7, '2026-01-01 00:00:00', 'hi', 0, 0, NULL);
             INSERT INTO chats VALUES (1, 7, '0102030405060708090a0b');",
        )
        .unwrap();
        assert!(kept_rows(&target).is_ok());

        // An 11-byte BLOB hex-encodes to 22 base64url chars, so it must be rejected as non-text.
        db.execute(
            "UPDATE chats SET ref = X'0102030405060708090a0b' WHERE account_id = 1",
            [],
        )
        .unwrap();
        let err = kept_rows(&target).unwrap_err().to_string();
        assert!(err.contains("expected one chat with a good ref"), "{err}");
    }
}
