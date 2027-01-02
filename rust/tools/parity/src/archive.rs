// SPDX-License-Identifier: GPL-3.0-or-later
//! One archive on one backend: its files, its database, and every row of it.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use postgres::{Client, NoTls, SimpleQueryMessage, Transaction};
use rusqlite::types::ValueRef;
use rusqlite::{Connection, OpenFlags};
use serde_json::{Map, Value, json};

use crate::files::{self, hex};
use crate::json::sorted;
use crate::time;

pub const DATABASE: &str = "telegram_backup.db";

#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum Backend {
    Sqlite,
    Postgres,
}

impl Backend {
    pub fn name(self) -> &'static str {
        match self {
            Self::Sqlite => "sqlite",
            Self::Postgres => "postgres",
        }
    }
}

/// A disposable PostgreSQL cluster that listens only on a Unix socket.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cluster {
    pub socket: PathBuf,
    pub user: String,
    pub port: u16,
}

/// Percent-encode everything except letters, digits and `-._~`.
pub fn quote(text: &str) -> String {
    let plain = |byte: &u8| byte.is_ascii_alphanumeric() || b"-._~".contains(byte);
    text.bytes()
        .map(|byte| {
            if plain(&byte) {
                char::from(byte).to_string()
            } else {
                format!("%{byte:02X}")
            }
        })
        .collect()
}

/// An SQL name in double quotes.
pub fn ident(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

/// An SQL text in single quotes.
pub fn literal(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

impl Cluster {
    pub fn url(&self, database: &str) -> String {
        let (user, database) = (quote(&self.user), quote(database));
        let host = quote(&files::shown(self.socket.as_os_str()));
        format!(
            "postgresql://{user}@/{database}?host={host}&port={}",
            self.port
        )
    }

    /// Connect with these settings only. The client reads no environment and no service file.
    pub fn connect(&self, database: &str) -> Result<Client> {
        postgres::Config::new()
            .host_path(&self.socket)
            .port(self.port)
            .user(&self.user)
            .dbname(database)
            .connect_timeout(Duration::from_secs(60))
            .connect(NoTls)
            .with_context(|| format!("cannot connect to {database}"))
    }

    /// Run statements that no transaction may hold, such as `CREATE DATABASE`.
    pub fn admin(&self, statements: &[String]) -> Result<()> {
        let mut client = self.connect("postgres")?;
        for statement in statements {
            client
                .batch_execute(statement)
                .with_context(|| statement.clone())?;
        }
        Ok(())
    }

    pub fn create(&self, name: &str, template: Option<&str>) -> Result<()> {
        let from = template.map_or(String::new(), |name| format!(" TEMPLATE {}", ident(name)));
        self.drop(&[name.to_owned()])?;
        self.admin(&[format!("CREATE DATABASE {}{from}", ident(name))])
    }

    pub fn drop(&self, names: &[String]) -> Result<()> {
        let drop = |name: &String| format!("DROP DATABASE IF EXISTS {}", ident(name));
        self.admin(&names.iter().map(drop).collect::<Vec<_>>())
    }
}

/// Where the rows of an archive are.
#[derive(Clone, Debug)]
pub enum Store {
    Sqlite(PathBuf),
    Postgres(Cluster, String),
}

/// One archive: a folder whose `backups` holds the media and, for SQLite, the database.
#[derive(Clone, Debug)]
pub struct Target {
    pub root: PathBuf,
    pub store: Store,
}

impl Target {
    pub fn sqlite(root: &Path) -> Self {
        let store = Store::Sqlite(root.join("backups").join(DATABASE));
        Self {
            root: root.to_owned(),
            store,
        }
    }

    pub fn postgres(root: &Path, cluster: &Cluster, database: &str) -> Self {
        let store = Store::Postgres(cluster.clone(), database.to_owned());
        Self {
            root: root.to_owned(),
            store,
        }
    }

    pub fn backend(&self) -> Backend {
        match self.store {
            Store::Sqlite(_) => Backend::Sqlite,
            Store::Postgres(..) => Backend::Postgres,
        }
    }

    pub fn backups(&self) -> PathBuf {
        self.root.join("backups")
    }

    pub fn media(&self) -> PathBuf {
        self.backups().join("media")
    }

    pub fn url(&self) -> String {
        match &self.store {
            Store::Sqlite(file) => format!("sqlite:///{}", file.display()),
            Store::Postgres(cluster, database) => cluster.url(database),
        }
    }

    /// The names in the backup folder that the rows stand for.
    pub fn database_files(&self) -> Vec<String> {
        match &self.store {
            Store::Sqlite(file) if file.parent() == Some(&self.backups()) => {
                let name = file.file_name().expect("a file name");
                ["", "-wal", "-shm", "-journal"]
                    .map(|suffix| {
                        let mut sidecar = name.to_os_string();
                        sidecar.push(suffix);
                        files::shown(&sidecar)
                    })
                    .into()
            }
            _ => Vec::new(),
        }
    }

    /// What both programs get to see of this archive, and nothing else.
    pub fn environment(&self) -> Vec<(String, OsString)> {
        let pairs: [(&str, OsString); 7] = [
            ("HOME", self.root.clone().into()),
            ("PATH", "/bin:/usr/bin".into()),
            ("TZ", "UTC".into()),
            ("LC_ALL", "C.UTF-8".into()),
            ("PYTHON_DOTENV_DISABLED", "1".into()),
            ("DATABASE_URL", self.url().into()),
            ("BACKUP_PATH", self.backups().into()),
        ];
        pairs.map(|(key, value)| (key.to_owned(), value)).into()
    }

    /// Run statements in one transaction.
    pub fn execute(&self, statements: &str) -> Result<()> {
        match &self.store {
            Store::Sqlite(file) => {
                let flags = OpenFlags::SQLITE_OPEN_READ_WRITE;
                let db = Connection::open_with_flags(file, flags)?;
                // As in Python, so an archive can get the orphans that old versions left.
                db.pragma_update(None, "foreign_keys", false)?;
                db.execute_batch(&format!("BEGIN; {statements}; COMMIT"))?;
                db.close().map_err(|(_, error)| error.into())
            }
            Store::Postgres(cluster, name) => {
                let mut client = cluster.connect(name)?;
                let mut db = client.transaction()?;
                db.batch_execute(statements)?;
                Ok(db.commit()?)
            }
        }
    }

    /// Every row of one query, without any write.
    pub fn query(&self, sql: &str) -> Result<Table> {
        match &self.store {
            Store::Sqlite(file) => query_sqlite(&open_sqlite(file)?, sql),
            Store::Postgres(cluster, name) => {
                read_only(cluster, name, |db| query_postgres(db, sql))
            }
        }
    }

    pub fn contents(&self) -> Result<Contents> {
        match &self.store {
            Store::Sqlite(file) => read_sqlite(file),
            Store::Postgres(cluster, name) => read_postgres(cluster, name),
        }
    }
}

/// Open a file that must exist, and never write to it.
pub fn open_sqlite(file: &Path) -> Result<Connection> {
    if !file.is_file() {
        bail!("SQLite archive not found: {}", file.display());
    }
    Ok(Connection::open_with_flags(
        file,
        OpenFlags::SQLITE_OPEN_READ_ONLY,
    )?)
}

/// A value with its type: `["int", "5"]`, `["text", ""]`, or null.
pub type Cell = Value;

#[derive(Debug, Default)]
pub struct Table {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Cell>>,
}

/// Everything a database holds.
#[derive(Debug, Default)]
pub struct Contents {
    pub tables: BTreeMap<String, Table>,
    /// Facts that must be equal on both sides.
    pub checks: Map<String, Value>,
    /// Facts that are only reported when they differ.
    pub notes: Map<String, Value>,
}

fn float(value: f64) -> Cell {
    json!(["float", format!("{value:?}")])
}

fn sqlite_cell(value: ValueRef) -> Result<Cell> {
    Ok(match value {
        ValueRef::Null => Value::Null,
        ValueRef::Integer(value) => json!(["int", value.to_string()]),
        ValueRef::Real(value) => float(value),
        ValueRef::Text(data) => json!([
            "text",
            std::str::from_utf8(data).context("a text is not UTF-8")?
        ]),
        ValueRef::Blob(data) => json!(["bytes", hex(data)]),
    })
}

/// Every row of an SQLite query.
pub fn query_sqlite(db: &Connection, sql: &str) -> Result<Table> {
    let mut statement = db.prepare(sql).with_context(|| sql.to_owned())?;
    let columns: Vec<_> = statement.column_names().map(str::to_owned).collect();
    let (count, mut found, mut rows) = (columns.len(), statement.query([])?, Vec::new());
    while let Some(row) = found.next().with_context(|| sql.to_owned())? {
        rows.push(
            (0..count)
                .map(|i| sqlite_cell(row.get_ref(i)?))
                .collect::<Result<_>>()?,
        );
    }
    Ok(Table { columns, rows })
}

/// A PostgreSQL value from its text form.
fn postgres_cell(kind: &str, text: Option<&str>) -> Result<Cell> {
    let Some(text) = text else {
        return Ok(Value::Null);
    };
    let moment = || match time::read(text) {
        // The same form for every precision, with the offset that the server gave.
        Some(found) if found.offset.is_none() => found.at.iso(),
        _ => text.replacen(' ', "T", 1),
    };
    Ok(match kind {
        "bool" => json!(["bool", text == "t"]),
        "int2" | "int4" | "int8" | "oid" => json!(["int", text]),
        "float4" | "float8" => float(text.parse().context("a bad float")?),
        "numeric" => json!(["decimal", text]),
        "text" | "varchar" | "bpchar" | "name" | "tsvector" => json!(["text", text]),
        "bytea" => json!([
            "bytes",
            text.strip_prefix("\\x").context("bytea is not in hex")?
        ]),
        "timestamp" | "timestamptz" => json!(["datetime", moment()]),
        "date" | "time" | "timetz" | "interval" | "uuid" => json!([kind, text]),
        "json" | "jsonb" => match crate::json::exact(text.as_bytes()) {
            Ok(value) => json!(["json", sorted(&value).to_string()]),
            Err(error) if error.is::<crate::json::BigInteger>() => json!(["json-raw", text]),
            Err(error) => return Err(error),
        },
        other => bail!("no rule to compare the PostgreSQL type {other}"),
    })
}

/// Every row of a PostgreSQL query.
pub fn query_postgres(db: &mut Transaction, sql: &str) -> Result<Table> {
    let prepared = db.prepare(sql).with_context(|| sql.to_owned())?;
    let columns = prepared.columns();
    let mut rows = Vec::new();
    for message in db.simple_query(sql).with_context(|| sql.to_owned())? {
        if let SimpleQueryMessage::Row(row) = message {
            let cells = columns.iter().enumerate();
            let cells = cells.map(|(i, column)| {
                let cell = postgres_cell(column.type_().name(), row.get(i));
                cell.with_context(|| format!("column {}", column.name()))
            });
            rows.push(cells.collect::<Result<_>>()?);
        }
    }
    Ok(Table {
        columns: columns.iter().map(|c| c.name().to_owned()).collect(),
        rows,
    })
}

fn read_only<T>(
    cluster: &Cluster,
    name: &str,
    read: impl FnOnce(&mut Transaction) -> Result<T>,
) -> Result<T> {
    let mut client = cluster.connect(name)?;
    let mut db = client.build_transaction().read_only(true).start()?;
    db.batch_execute(
        "SET LOCAL DateStyle = 'ISO, MDY'; SET LOCAL IntervalStyle = 'postgres';
         SET LOCAL bytea_output = 'hex'; SET LOCAL extra_float_digits = 1",
    )?;
    read(&mut db)
}

fn text(cell: &Cell) -> &str {
    cell[1].as_str().unwrap_or_default()
}

/// A statement without the differences that carry no meaning.
fn plain_sql(text: &str) -> String {
    let text = text.replace('"', "");
    let words: Vec<_> = text.split_whitespace().collect();
    words.join(" ").trim_end_matches(';').to_lowercase()
}

/// Triggers, views and functions: what they are goes to the checks, their code to the notes.
fn objects(mut found: Vec<[String; 4]>, out: &mut Contents) {
    found.sort();
    let names: Vec<_> = found.iter().map(|entry| &entry[..3]).collect();
    out.checks.insert("objects".into(), json!(names));
    out.notes.insert("object_sql".into(), json!(found));
}

pub fn count(items: impl IntoIterator<Item = String>) -> BTreeMap<String, u64> {
    let mut counts = BTreeMap::new();
    for item in items {
        *counts.entry(item).or_default() += 1;
    }
    counts
}

fn read_sqlite(file: &Path) -> Result<Contents> {
    let db = open_sqlite(file)?;
    let schema = query_sqlite(&db, "SELECT type, name, tbl_name, sql FROM sqlite_schema")?.rows;
    let schema: Vec<[&str; 4]> = schema
        .iter()
        .map(|row| [0, 1, 2, 3].map(|i| text(&row[i])))
        .collect();
    let is_virtual = |sql: &str| sql.starts_with("CREATE VIRTUAL");
    let mut hidden: Vec<String> = Vec::new();
    for [_, name, _, _] in schema
        .iter()
        .filter(|[kind, _, _, sql]| *kind == "table" && is_virtual(sql))
    {
        hidden.push((*name).to_owned());
        hidden.extend(
            ["data", "idx", "content", "docsize", "config"].map(|part| format!("{name}_{part}")),
        );
    }
    let mut out = Contents::default();
    for [kind, name, _, _] in &schema {
        if *kind == "table" && !name.starts_with("sqlite_") && !hidden.iter().any(|h| h == name) {
            let table = query_sqlite(&db, &format!("SELECT * FROM {}", ident(name)))?;
            out.tables.insert((*name).to_owned(), table);
        }
    }
    let kept = schema.iter().filter(|[kind, _, _, sql]| {
        matches!(*kind, "trigger" | "view") || (*kind == "table" && is_virtual(sql))
    });
    let kept = kept.map(|[kind, name, table, sql]| {
        [
            (*kind).to_owned(),
            (*name).to_owned(),
            (*table).to_owned(),
            plain_sql(sql),
        ]
    });
    objects(kept.collect(), &mut out);
    let orphans = query_sqlite(&db, "PRAGMA foreign_key_check")?.rows;
    let orphans = count(
        orphans
            .iter()
            .map(|row| json!([row[0], row[2], row[3]]).to_string()),
    );
    out.checks
        .insert("foreign_key_violations".into(), json!(orphans));
    let integrity = query_sqlite(&db, "PRAGMA integrity_check")?.rows;
    let integrity: Vec<_> = integrity.iter().map(|row| text(&row[0])).collect();
    out.checks.insert("integrity".into(), json!(integrity));
    let names = [
        "journal_mode",
        "user_version",
        "application_id",
        "auto_vacuum",
        "page_size",
        "encoding",
    ];
    let pragma = |name: &str| {
        let found = query_sqlite(&db, &format!("PRAGMA {name}"))?;
        Ok((name.to_owned(), found.rows[0][0].clone()))
    };
    let pragmas: Map<_, _> = names.into_iter().map(pragma).collect::<Result<_>>()?;
    out.notes.insert("pragmas".into(), pragmas.into());
    let mut sequence = Vec::new();
    if schema
        .iter()
        .any(|[_, name, _, _]| *name == "sqlite_sequence")
    {
        sequence = query_sqlite(&db, "SELECT name, seq FROM sqlite_sequence ORDER BY 1, 2")?.rows;
    }
    out.notes.insert("sqlite_sequence".into(), json!(sequence));
    Ok(out)
}

const TRIGGERS: &str = "SELECT 'trigger', t.tgname::text, c.relname::text, pg_get_triggerdef(t.oid)
    FROM pg_trigger t JOIN pg_class c ON c.oid=t.tgrelid JOIN pg_namespace n ON n.oid=c.relnamespace
    WHERE n.nspname='public' AND NOT t.tgisinternal";
const VIEWS: &str = "SELECT 'view', viewname::text, viewname::text, definition FROM pg_views
    WHERE schemaname='public'";
const FUNCTIONS: &str = "SELECT 'function',
    p.proname || '(' || pg_get_function_identity_arguments(p.oid) || ')', '', p.prosrc
    FROM pg_proc p JOIN pg_namespace n ON n.oid=p.pronamespace WHERE n.nspname='public' AND p.prokind='f'";
const SEQUENCES: &str = "SELECT s.relname, t.relname, a.attname FROM pg_class s
    JOIN pg_namespace n ON n.oid=s.relnamespace AND n.nspname='public'
    LEFT JOIN pg_depend d ON d.objid=s.oid AND d.classid='pg_class'::regclass
        AND d.refclassid='pg_class'::regclass AND d.deptype IN ('a','i')
    LEFT JOIN pg_class t ON t.oid=d.refobjid
    LEFT JOIN pg_attribute a ON a.attrelid=t.oid AND a.attnum=d.refobjsubid
    WHERE s.relkind='S' ORDER BY 1";

fn number(cell: &Cell) -> Result<Option<i64>> {
    Ok(if cell.is_null() {
        None
    } else {
        Some(text(cell).parse()?)
    })
}

fn read_postgres(cluster: &Cluster, name: &str) -> Result<Contents> {
    read_only(cluster, name, |db| {
        let mut out = Contents::default();
        let names = query_postgres(
            db,
            "SELECT tablename FROM pg_tables WHERE schemaname='public'",
        )?;
        for row in &names.rows {
            let name = text(&row[0]);
            let table = query_postgres(db, &format!("SELECT * FROM public.{}", ident(name)))?;
            out.tables.insert(name.to_owned(), table);
        }
        let mut found = Vec::new();
        for sql in [TRIGGERS, VIEWS, FUNCTIONS] {
            let rows = query_postgres(db, sql)?.rows;
            found.extend(rows.iter().map(|row| {
                let [kind, name, table] = [0, 1, 2].map(|i| text(&row[i]).to_owned());
                [kind, name, table, plain_sql(text(&row[3]))]
            }));
        }
        objects(found, &mut out);
        let extensions = query_postgres(db, "SELECT extname FROM pg_extension ORDER BY 1")?.rows;
        out.checks.insert("extensions".into(), json!(extensions));
        let (mut sequences, mut behind) = (Map::new(), Vec::new());
        for row in query_postgres(db, SEQUENCES)?.rows {
            let (sequence, table, column) = (text(&row[0]), text(&row[1]), text(&row[2]));
            let sql = format!(
                "SELECT last_value, is_called FROM public.{}",
                ident(sequence)
            );
            let state = query_postgres(db, &sql)?.rows.remove(0);
            let last = number(&state[0])?.context("a sequence without a value")?;
            let next = if state[1][1] == true { last + 1 } else { last };
            sequences.insert(sequence.to_owned(), json!([table, column, next]));
            if !table.is_empty() && !column.is_empty() {
                let sql = format!("SELECT max({}) FROM public.{}", ident(column), ident(table));
                let top = number(&query_postgres(db, &sql)?.rows[0][0])?;
                if let Some(top) = top.filter(|top| next <= *top) {
                    behind.push(json!([sequence, table, column, next, top]));
                }
            }
        }
        out.checks
            .insert("sequences_behind_rows".into(), json!(behind));
        out.notes.insert("sequences_next".into(), sequences.into());
        let zone = query_postgres(db, "SELECT current_setting('TimeZone')")?.rows;
        out.notes.insert("server_timezone".into(), json!(zone));
        Ok(out)
    })
}

/// Row count and digest of each table, and the position of every sequence.
pub fn postgres_digest(cluster: &Cluster, name: &str) -> Result<Value> {
    read_only(cluster, name, |db| {
        let names = query_postgres(
            db,
            "SELECT tablename FROM pg_tables WHERE schemaname='public' ORDER BY 1",
        )?;
        let mut tables = Map::new();
        for row in &names.rows {
            let name = text(&row[0]);
            let sql = format!(
                "SELECT count(*), md5(coalesce(string_agg(t::text, E'\\n' ORDER BY t::text), '')) FROM public.{} t",
                ident(name)
            );
            tables.insert(name.to_owned(), json!(query_postgres(db, &sql)?.rows));
        }
        let sql = "SELECT sequencename, last_value FROM pg_sequences WHERE schemaname='public' ORDER BY 1";
        Ok(json!({"tables": tables, "sequences": query_postgres(db, sql)?.rows}))
    })
}

/// Copy a closed SQLite archive, and say how.
fn copy_sqlite(source: &Path, destination: &Path) -> Result<()> {
    let beside = |suffix: &str| {
        let mut name = source.as_os_str().to_owned();
        name.push(suffix);
        fs::metadata(name).is_ok_and(|info| info.len() > 0)
    };
    if beside("-journal") {
        bail!(
            "{} has a hot rollback journal; close the writer or recover the archive before comparing",
            source.display()
        );
    }
    if !beside("-wal") {
        // The bytes only: a read-only source must not make a read-only copy.
        fs::write(destination, fs::read(source)?)?;
        return Ok(());
    }
    // Committed rows can be in the WAL. The backup interface folds them into the copy.
    let (from, mut to) = (open_sqlite(source)?, Connection::open(destination)?);
    let backup = rusqlite::backup::Backup::new(&from, &mut to)?;
    Ok(backup.run_to_completion(1000, Duration::ZERO, None)?)
}

/// Copy one archive to the new folder `root`, and to the database `name` on PostgreSQL.
pub fn make_copy(source: &Target, root: &Path, name: &str, media: Option<&Path>) -> Result<Target> {
    fs::create_dir_all(root.join("backups"))?;
    let copy = match &source.store {
        Store::Sqlite(_) => Target::sqlite(root),
        Store::Postgres(cluster, _) => Target::postgres(root, cluster, name),
    };
    if let Some(media) = media.filter(|media| media.exists() || files::is_link(media)) {
        files::copy_tree(media, &copy.media())?;
    }
    match (&source.store, &copy.store) {
        (Store::Sqlite(from), Store::Sqlite(to)) => copy_sqlite(from, to)?,
        (Store::Postgres(cluster, template), _) => cluster.create(name, Some(template))?,
        _ => unreachable!("a copy has the backend of its source"),
    }
    Ok(copy)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cell_keeps_the_type_and_the_exact_value() {
        let db = Connection::open_in_memory().unwrap();
        let sql = "SELECT NULL, '', 0, 0.0, -0.0, '0', x'', x'00ff', 9007199254740993, 0.1, 1e300, '7' || char(0)";
        let found = query_sqlite(&db, sql).unwrap();
        let want = json!([
            null,
            ["text", ""],
            ["int", "0"],
            ["float", "0.0"],
            ["float", "-0.0"],
            ["text", "0"],
            ["bytes", ""],
            ["bytes", "00ff"],
            ["int", "9007199254740993"],
            ["float", "0.1"],
            ["float", "1e300"],
            ["text", "7\0"]
        ]);
        assert_eq!(json!(found.rows[0]), want);
        assert!(query_sqlite(&db, "SELECT CAST(x'ff' AS TEXT)").is_err());

        let cell = |kind, text| postgres_cell(kind, Some(text)).unwrap();
        assert_eq!(postgres_cell("text", None).unwrap(), Value::Null);
        assert_eq!(cell("bool", "t"), json!(["bool", true]));
        assert_eq!(cell("int8", "-5"), json!(["int", "-5"]));
        assert_eq!(
            cell("float8", "1577934245"),
            json!(["float", "1577934245.0"])
        );
        assert_eq!(cell("numeric", "1.10"), json!(["decimal", "1.10"]));
        assert_eq!(cell("bytea", "\\x00ff"), json!(["bytes", "00ff"]));
        assert_eq!(
            cell("timestamp", "2020-01-02 03:04:05.12"),
            json!(["datetime", "2020-01-02T03:04:05.120000"])
        );
        assert_eq!(
            cell("timestamp", "infinity"),
            json!(["datetime", "infinity"])
        );
        assert_eq!(
            cell("timestamptz", "2020-01-02 03:04:05+02"),
            json!(["datetime", "2020-01-02T03:04:05+02"])
        );
        assert_eq!(
            cell("json", r#"{"b": 1, "a": [1.0, "é"]}"#),
            json!(["json", r#"{"a":[1.0,"é"],"b":1}"#])
        );
        assert_eq!(
            cell("json", r#"{"z": -0, "f": -0.0, "i": 1, "d": 1.0}"#),
            json!(["json", r#"{"d":1.0,"f":-0.0,"i":1,"z":0}"#])
        );
        for kind in ["json", "jsonb"] {
            let big = r#"{"big": 99999999999999999999999}"#;
            let changed = r#"{"big": 99999999999999999999998}"#;
            assert_eq!(cell(kind, big), json!(["json-raw", big]));
            assert_ne!(cell(kind, big), cell(kind, changed));
            assert_ne!(cell(kind, big), json!(["json", big]));
            let huge = format!(r#"{{"n":1{}}}"#, "0".repeat(400));
            assert_eq!(
                postgres_cell(kind, Some(&huge)).unwrap(),
                json!(["json-raw", huge])
            );
            assert!(postgres_cell(kind, Some(r#"{"big": 99999999999999999999999"#)).is_err());
            assert!(postgres_cell(kind, Some("099999999999999999999999")).is_err());
        }
        assert!(postgres_cell("point", Some("(1,2)")).is_err());
    }

    #[test]
    fn names_are_quoted_for_urls_and_sql() {
        let cluster = Cluster {
            socket: "/tmp/a b".into(),
            user: "u@x".into(),
            port: 5432,
        };
        assert_eq!(
            cluster.url("d/e"),
            "postgresql://u%40x@/d%2Fe?host=%2Ftmp%2Fa%20b&port=5432"
        );
        assert_eq!(
            (ident("a\"b"), literal("it's")),
            ("\"a\"\"b\"".into(), "'it''s'".into())
        );
    }

    #[test]
    fn a_copy_holds_the_rows_that_are_only_in_the_wal() {
        let folder = tempfile::tempdir().unwrap();
        let source = Target::sqlite(&folder.path().join("a"));
        fs::create_dir_all(source.media()).unwrap();
        let Store::Sqlite(file) = &source.store else {
            unreachable!()
        };
        let db = Connection::open(file).unwrap();
        db.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE t (x); INSERT INTO t VALUES (1)")
            .unwrap();
        let copy = make_copy(&source, &folder.path().join("b"), "", Some(&source.media())).unwrap();
        assert_eq!(
            copy.contents().unwrap().tables["t"].rows,
            [[json!(["int", "1"])]]
        );
        assert!(copy.media().is_dir());
        drop(db);
        fs::write(
            folder.path().join("a/backups/telegram_backup.db-journal"),
            b"x",
        )
        .unwrap();
        assert!(make_copy(&source, &folder.path().join("c"), "", None).is_err());
    }

    #[test]
    fn sidecar_names_escape_after_appending_the_suffix() {
        let folder = tempfile::tempdir().unwrap();
        let backups = folder.path().join("backups");
        let target = Target {
            root: folder.path().to_path_buf(),
            store: Store::Sqlite(backups.join("bytes:a.db")),
        };
        let expected: Vec<String> = [
            "bytes:a.db",
            "bytes:a.db-wal",
            "bytes:a.db-shm",
            "bytes:a.db-journal",
        ]
        .into_iter()
        .map(|name| files::shown(std::ffi::OsStr::new(name)))
        .collect();
        assert_eq!(target.database_files(), expected);

        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStrExt;
            let raw = std::ffi::OsStr::from_bytes(b"a\xff.db");
            let target = Target {
                root: folder.path().to_path_buf(),
                store: Store::Sqlite(backups.join(raw)),
            };
            let expected: Vec<String> = [
                &b"a\xff.db"[..],
                &b"a\xff.db-wal"[..],
                &b"a\xff.db-shm"[..],
                &b"a\xff.db-journal"[..],
            ]
            .into_iter()
            .map(|name| files::shown(std::ffi::OsStr::from_bytes(name)))
            .collect();
            assert_eq!(target.database_files(), expected);
        }
    }
}
