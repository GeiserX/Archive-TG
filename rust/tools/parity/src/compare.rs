// SPDX-License-Identifier: GPL-3.0-or-later
//! Upgrade two identical copies of one old archive, one with Python 9.14.2 and one with the
//! Rust CLI, and compare everything.
//!
//! For each backend this requires that
//!
//! * every table, column and row agrees, with each generated chat ref bound to its account
//!   and chat, and with the times that a migration wrote hidden;
//! * every file below the backup folder keeps its path, kind, mode, hash and link target, and
//!   every stored `*_path` leads to the same file;
//! * a second Rust migration changes nothing;
//! * Python opens the Rust result once the stamp is back at 044: its own `migrate` changes
//!   nothing, Alembic is at its head, and every ORM model loads every row;
//! * with `--viewer`, both viewers answer the same questions alike on clones of both copies,
//!   after the migrations and again after Python opened the Rust copy ([`crate::viewers`]);
//! * with `--published-9`, the published 9.14.2 image refuses or changes nothing when it is
//!   started on a fresh archive that Rust upgraded.
//!
//! The old archive is built here from synthetic rows, or passed in. It is never changed.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use clap::{Args as Arguments, ValueEnum};
use serde_json::{Map, Value, json};
use ta_xtask::process::canonical;

use crate::archive::{Backend, Cluster, Store, Target, make_copy};
use crate::dump::{self, Dump, Found, SAMPLES, diff, dump, own_checks, total};
use crate::files;
use crate::fixture;
use crate::oracle::Reference;
use crate::run::{CLIP, Runner, StepFailed, clip, run, step, tail};
use crate::schema;
use crate::time::Window;
use crate::viewers::Viewers;

pub const EXPECTED_VERSION: &str = "9.14.2";
/// The media root inside the published images.
pub const IMAGE_MEDIA: &str = "/data/backups/media";
const PUBLISHED_9: &str = "published-9-start";
/// The entrypoint of 9.14.2 prints one of these when it has reached the archive. Without one
/// the image never ran on the copy, and an unchanged archive proves nothing.
const REACHED: [&str; 2] = ["SQLite database found at ", "Connecting to PostgreSQL at "];
/// `docker run` itself failed: no image, no entrypoint or no command.
const DOCKER_FAILED: [i32; 3] = [125, 126, 127];
/// PostgreSQL cuts a longer name without an error.
const NAME_BYTES: usize = 63;

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Backends {
    Sqlite,
    Postgres,
    Both,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum ViewerFixture {
    None,
    Seed,
    Builtin,
}

#[derive(Arguments, Clone, Debug)]
pub struct Args {
    /// Rust telegram-archive executable
    #[arg(long)]
    pub rust: PathBuf,
    /// Native viewer executable: also compare the answers of both viewers
    #[arg(long)]
    pub viewer: Option<PathBuf>,
    /// Synthetic content that the viewers must show [default: builtin for the built archive]
    #[arg(long, requires = "viewer")]
    pub viewer_fixture: Option<ViewerFixture>,
    #[arg(long, value_enum, default_value = "sqlite")]
    pub backend: Backends,
    /// Old SQLite archive with rows
    #[arg(long)]
    pub sqlite: Option<PathBuf>,
    /// Media folder of --sqlite or --pg-template
    #[arg(long)]
    pub media: Option<PathBuf>,
    /// Socket folder of a disposable PostgreSQL cluster
    #[arg(long)]
    pub pg_socket: Option<PathBuf>,
    /// Old database with rows in that cluster
    #[arg(long)]
    pub pg_template: Option<String>,
    #[arg(long, default_value = "synthetic")]
    pub pg_user: String,
    #[arg(long, default_value_t = 5432)]
    pub pg_port: u16,
    /// Start of the names of the databases that this makes
    #[arg(long, default_value = "upgrade_cmp")]
    pub pg_prefix: String,
    /// Another media root that stored paths start with (repeatable)
    #[arg(long)]
    pub media_prefix: Vec<String>,
    /// Alembic revision of the built archive, 010 to 021
    #[arg(long, default_value = "021")]
    pub fixture_revision: String,
    #[command(flatten)]
    pub reference: Reference,
    #[arg(long, default_value = EXPECTED_VERSION)]
    pub expect_version: String,
    /// Empty or missing folder for the copies, which then stay
    #[arg(long)]
    pub workdir: Option<PathBuf>,
    /// Keep the work folder and the databases
    #[arg(long)]
    pub keep: bool,
    /// Write the JSON report here
    #[arg(long)]
    pub report: Option<PathBuf>,
    /// Seconds for each program
    #[arg(long, default_value_t = 600.0)]
    pub timeout: f64,
    /// Local id of the published 9.14.2 image, to start on a fresh upgraded copy
    #[arg(long, value_name = "IMAGE")]
    pub published_9: Option<String>,
    #[arg(long, default_value = "docker")]
    pub docker: String,
    /// HOME of the docker client [default: yours]
    #[arg(long)]
    pub docker_home: Option<PathBuf>,
    /// Seconds that the 9.14.2 start may run
    #[arg(long, default_value_t = 120.0)]
    pub published_9_seconds: f64,
    /// Word of a command in place of the image's own, for a test that must fail (repeatable)
    #[arg(
        long,
        value_name = "WORD",
        allow_hyphen_values = true,
        requires = "published_9"
    )]
    pub published_9_command: Vec<String>,
}

pub fn safe_name(name: &str) -> bool {
    let first = name.bytes().next();
    first.is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
        && name.len() <= NAME_BYTES
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// Check every database name that a run can make, before it makes one.
pub fn check_names(
    prefix: &str,
    template: Option<&str>,
    published: bool,
    viewer: bool,
) -> Result<()> {
    let mut names = vec![format!("{prefix}_python"), format!("{prefix}_rust")];
    if template.is_none() {
        names.push(format!("{prefix}_fixture"));
    }
    if published {
        names.push(format!("{prefix}_published"));
    }
    if viewer {
        for (stage, side, engine) in crate::viewers::every_clone() {
            names.push(crate::viewers::database(prefix, stage, side, engine));
        }
    }
    if let Some(name) = names
        .iter()
        .map(String::as_str)
        .chain(template)
        .find(|name| !safe_name(name))
    {
        bail!("the PostgreSQL name {name:?} is unsafe or longer than {NAME_BYTES} bytes");
    }
    if template.is_some_and(|template| names.iter().any(|name| name == template)) {
        bail!("--pg-template has the name of a database that --pg-prefix {prefix:?} makes");
    }
    names.sort();
    names.dedup();
    let wanted =
        2 + usize::from(template.is_none()) + usize::from(published) + if viewer { 8 } else { 0 };
    if names.len() != wanted {
        bail!("--pg-prefix {prefix:?} gives two databases the same name");
    }
    Ok(())
}

/// The arguments with absolute paths, and the cluster they name.
struct Job {
    args: Args,
    reference: Reference,
    backends: Vec<Backend>,
    cluster: Option<Cluster>,
}

impl Job {
    fn new(mut args: Args) -> Result<Self> {
        let program = |path: &Path, name: &str| {
            let path = canonical(path).unwrap_or_else(|_| path.to_owned());
            if files::executable(&path) {
                Ok(path)
            } else {
                Err(anyhow!("{name} must be an executable file"))
            }
        };
        args.rust = program(&args.rust, "--rust")?;
        args.viewer = args
            .viewer
            .map(|path| program(&path, "--viewer"))
            .transpose()?;
        let reference = args.reference.checked()?;
        let backends = match args.backend {
            Backends::Sqlite => vec![Backend::Sqlite],
            Backends::Postgres => vec![Backend::Postgres],
            Backends::Both => vec![Backend::Sqlite, Backend::Postgres],
        };
        let (sqlite, postgres) = (
            backends.contains(&Backend::Sqlite),
            backends.contains(&Backend::Postgres),
        );
        let revision = args.fixture_revision.parse().unwrap_or(0);
        if args.fixture_revision.len() != 3 || !fixture::REVISIONS.contains(&revision) {
            bail!("--fixture-revision must be 010 to 021");
        }
        if let Some(file) = &mut args.sqlite {
            if !sqlite {
                bail!("--sqlite needs --backend sqlite or both");
            }
            *file = canonical(file).context("--sqlite must be an existing file")?;
        }
        if !postgres && (args.pg_socket.is_some() || args.pg_template.is_some()) {
            bail!("--pg-socket and --pg-template need --backend postgres or both");
        }
        let mut cluster = None;
        if postgres {
            let socket = args
                .pg_socket
                .as_ref()
                .context("PostgreSQL needs --pg-socket of a disposable cluster")?;
            let socket = canonical(socket).context("--pg-socket must be a folder")?;
            let name = format!(".s.PGSQL.{}", args.pg_port);
            if !socket.join(&name).exists() {
                bail!("there is no {name} in --pg-socket");
            }
            if !safe_name(&args.pg_user) {
                bail!("unsafe PostgreSQL user {:?}", args.pg_user);
            }
            let template = args.pg_template.as_deref();
            check_names(
                &args.pg_prefix,
                template,
                args.published_9.is_some(),
                args.viewer.is_some(),
            )?;
            cluster = Some(Cluster {
                socket,
                user: args.pg_user.clone(),
                port: args.pg_port,
            });
        }
        if let Some(media) = &mut args.media {
            *media = canonical(media).context("--media must be a folder")?;
            if !media.is_dir() {
                bail!("--media must be a folder");
            }
            if args.sqlite.is_none() && args.pg_template.is_none() {
                bail!("--media belongs to an archive that is passed in; the built one has its own");
            }
        }
        if args
            .workdir
            .as_ref()
            .is_some_and(|dir| fs::read_dir(dir).is_ok_and(|mut list| list.next().is_some()))
        {
            bail!("--workdir must be empty or missing");
        }
        Ok(Self {
            args,
            reference,
            backends,
            cluster,
        })
    }

    fn python_migrate(&self, runner: &mut Runner, label: &str, target: &Target) -> Result<Window> {
        let mut command = self
            .reference
            .command(&["-m", "telegram_archive", "migrate"], target.environment());
        let python = self.reference.python().display().to_string();
        let shown = [
            python,
            "-m".into(),
            "telegram_archive".into(),
            "migrate".into(),
        ];
        Ok(runner.step(label, &mut command, &shown)?.0)
    }

    /// Migrate an archive that no Alembic made. The entrypoint of the image finds out its
    /// revision, and this runs exactly that part of the entrypoint. The rest of it needs GNU
    /// realpath, and its URL parser drops the socket options of PostgreSQL.
    fn python_unstamped(
        &self,
        runner: &mut Runner,
        label: &str,
        target: &Target,
    ) -> Result<Window> {
        let script = fs::read_to_string(self.reference.reference.join("scripts/entrypoint.sh"))?;
        let mut env = target.environment();
        let (connect, start) = match &target.store {
            Store::Sqlite(file) => {
                env.push(("DATABASE_PATH".into(), file.into()));
                let connect = "import sqlite3; conn = sqlite3.connect(os.environ['DATABASE_PATH'])";
                (connect, "conn = sqlite3.connect(db_path)")
            }
            Store::Postgres(..) => {
                let connect = "import psycopg2; conn = psycopg2.connect(os.environ['DATABASE_URL']); cur = conn.cursor()";
                (connect, "cur = conn.cursor()")
            }
        };
        let part = script
            .split_once(start)
            .and_then(|(_, rest)| rest.split_once("# Now run normal Alembic upgrade"));
        let part = part.map(|(part, _)| part.replace("\\\"", "\""));
        let part =
            part.filter(|part| part.contains("stamp_version") && part.contains("conn.close()"));
        let part = part.context("the entrypoint of 9.x has another revision detector")?;
        let program = format!("import os\n{connect}\n{part}");
        let shown = [
            self.reference.python().display().to_string(),
            "-c".into(),
            "<revision detector>".into(),
        ];
        let mut command = self.reference.command(&["-c", &program], env);
        runner.step(&format!("{label} (stamp)"), &mut command, &shown)?;
        self.python_migrate(runner, label, target)
    }

    fn rust_migrate(&self, runner: &mut Runner, label: &str, target: &Target) -> Result<Window> {
        let mut command = Command::new(&self.args.rust);
        // It starts in the copy, so no .env of this checkout is in reach.
        command
            .arg("migrate")
            .current_dir(&target.root)
            .env_clear()
            .envs(target.environment());
        Ok(runner
            .step(
                label,
                &mut command,
                &[self.args.rust.display().to_string(), "migrate".into()],
            )?
            .0)
    }

    fn ask(
        &self,
        runner: &mut Runner,
        label: &str,
        target: &Target,
        request: &Value,
    ) -> Result<Value> {
        let (mut command, shown) = self.reference.ask(request, &target.environment());
        let said = runner.step(label, &mut command, &shown)?.1;
        serde_json::from_str(&said)
            .map_err(|_| StepFailed(format!("{label}: the answer is not JSON")).into())
    }

    /// The docker client with its own settings only.
    fn docker(&self, args: &[String]) -> Command {
        let mut command = Command::new(&self.args.docker);
        let home = self
            .args
            .docker_home
            .clone()
            .map(OsString::from)
            .or_else(|| std::env::var_os("HOME"));
        command
            .args(args)
            .env_clear()
            .env("HOME", home.unwrap_or_default());
        for key in ["PATH", "DOCKER_HOST", "DOCKER_CONFIG", "DOCKER_CONTEXT"] {
            if let Some(value) = std::env::var_os(key) {
                command.env(key, value);
            }
        }
        command
    }

    /// Start the published 9.14.2 image on one copy, as a deployment would.
    ///
    /// It gets no network, a read-only root, and only the copy and the cluster socket. Its
    /// Telegram login is made up, so it stops or keeps trying until the time limit.
    fn published_start(&self, runner: &mut Runner, label: &str, target: &Target) -> Result<Value> {
        let name = format!(
            "ta-published9-{}-{}",
            std::process::id(),
            target.backend().name()
        );
        let argv = published_argv(&name, target, &self.args);
        let limit = Duration::from_secs_f64(self.args.published_9_seconds);
        let ran = run(&mut self.docker(&argv), Stdio::null(), limit)?;
        let mut record = json!({
            "label": label,
            "argv": argv,
            "seconds_allowed": self.args.published_9_seconds,
            "returncode": ran.code,
            "outcome": match ran.code { None => "running", Some(0) => "exited", Some(_) => "refused" },
            "stdout": tail(&ran.stdout, 2000),
            "stderr": tail(&ran.stderr, 4000),
        });
        let mut stuck = None;
        if ran.code.is_none() {
            // It neither refused nor stopped. Remove it, then judge the data.
            let words = |words: &[&str]| {
                words
                    .iter()
                    .map(|word| (*word).to_owned())
                    .collect::<Vec<_>>()
            };
            let remove = words(&["rm", "--force", "--volumes", &name]);
            let removed = run(&mut self.docker(&remove), Stdio::null(), runner.timeout)?;
            record["removed"] = json!(removed.code);
            if removed.code != Some(0) {
                let inspect = words(&["inspect", "--format", "{{.State.Running}}", &name]);
                let found = run(&mut self.docker(&inspect), Stdio::null(), runner.timeout)?;
                if found.code == Some(0) || !found.stderr.to_lowercase().contains("no such") {
                    stuck = Some(format!(
                        "{label}: could not stop the container {name} after its time limit"
                    ));
                }
            }
        }
        let said = ran.stdout + &ran.stderr;
        record["reached_archive"] = REACHED.iter().any(|line| said.contains(line)).into();
        runner.steps.push(record.clone());
        match stuck {
            Some(message) => Err(StepFailed(message).into()),
            None => Ok(record),
        }
    }
}

/// The words after `docker`.
pub fn published_argv(name: &str, target: &Target, args: &Args) -> Vec<String> {
    let mut env = BTreeMap::from([
        ("HOME", "/tmp".to_owned()),
        ("TZ", "UTC".into()),
        ("PYTHON_DOTENV_DISABLED", "1".into()),
        ("SESSION_DIR", "/tmp/session".into()),
        ("BACKUP_PATH", target.backups().display().to_string()),
        ("TELEGRAM_API_ID", "12345".into()),
        ("TELEGRAM_API_HASH", "x".into()),
        ("TELEGRAM_PHONE", "+1".into()),
    ]);
    let mut mounts = vec![target.root.display().to_string()];
    match &target.store {
        Store::Sqlite(file) => {
            env.extend([
                ("DB_TYPE", "sqlite".to_owned()),
                ("DATABASE_PATH", file.display().to_string()),
            ]);
        }
        Store::Postgres(cluster, database) => {
            // The URL parser of the entrypoint drops socket options. A folder as the host works.
            let socket = cluster.socket.display().to_string();
            env.extend([
                ("DB_TYPE", "postgresql".to_owned()),
                ("POSTGRES_HOST", socket.clone()),
                ("POSTGRES_PORT", cluster.port.to_string()),
                ("POSTGRES_USER", cluster.user.clone()),
                ("POSTGRES_DB", database.clone()),
            ]);
            mounts.push(socket);
        }
    }
    let user = crate::images::user();
    let mut argv: Vec<String> = [
        "run",
        "--rm",
        "--name",
        name,
        "--pull",
        "never",
        "--network",
        "none",
        "--user",
        &user,
        "--read-only",
        "--tmpfs",
        "/tmp:rw,nosuid,nodev,size=64m",
        "--cap-drop",
        "ALL",
        "--security-opt",
        "no-new-privileges",
        "--pids-limit",
        "512",
        "--label",
        "ta-upgrade-images=1",
    ]
    .map(str::to_owned)
    .into();
    for path in mounts {
        argv.extend([
            "--mount".into(),
            format!("type=bind,source={path},target={path}"),
        ]);
    }
    for (key, value) in env {
        argv.extend(["--env".into(), format!("{key}={value}")]);
    }
    argv.extend(args.published_9.clone());
    argv.extend(args.published_9_command.clone());
    argv
}

/// The checks of one backend, in the order they ran.
#[derive(Default)]
struct Sections(Vec<(&'static str, Found)>);

impl Sections {
    fn add(&mut self, name: &'static str, found: Found) {
        match self.0.iter_mut().find(|(other, _)| *other == name) {
            Some((_, all)) => all.add(found),
            None => self.0.push((name, found)),
        }
    }

    fn fail(&mut self, name: &'static str, finding: Value) {
        self.add(
            name,
            Found {
                findings: vec![finding],
                notes: vec![],
            },
        );
    }

    fn failed(&self) -> bool {
        self.0.iter().any(|(_, found)| !found.findings.is_empty())
    }

    fn report(&self) -> Map<String, Value> {
        let report = |found: &Found| json!({"passed": found.findings.is_empty(), "findings": found.findings, "notes": found.notes});
        self.0
            .iter()
            .map(|(name, found)| ((*name).to_owned(), report(found)))
            .collect()
    }
}

/// The databases that a run made.
type Made = Vec<String>;

/// Compare Python with Rust on one backend. Returns its report.
fn exercise(job: &Job, backend: Backend, runner: &mut Runner, work: &Path) -> Result<Value> {
    let mut made = Made::new();
    let (mut result, sections) =
        compared(job, backend, runner, &work.join(backend.name()), &mut made)?;
    result["sections"] = sections.report().into();
    result["failed"] = sections.failed().into();
    if let Some(cluster) = job
        .cluster
        .as_ref()
        .filter(|_| !job.args.keep && !sections.failed())
    {
        cluster.drop(&made)?;
    }
    Ok(result)
}

const SIDES: [&str; 2] = ["python", "rust"];

fn compared(
    job: &Job,
    backend: Backend,
    runner: &mut Runner,
    base: &Path,
    made: &mut Made,
) -> Result<(Value, Sections)> {
    let args = &job.args;
    let name = backend.name();
    let mut sections = Sections::default();
    let mut result = json!({"backend": name});
    let named = |side: &str| format!("{}_{side}", args.pg_prefix);

    // 1. The old archive.
    let (source, media, built) = match (backend, &args.sqlite, &args.pg_template) {
        (Backend::Sqlite, Some(file), _) => {
            let root = file.parent().expect("an absolute path").to_owned();
            (
                Target {
                    root,
                    store: Store::Sqlite(file.clone()),
                },
                args.media.clone(),
                false,
            )
        }
        (Backend::Postgres, _, Some(template)) => {
            let cluster = job.cluster.as_ref().expect("checked");
            (
                Target::postgres(&base.join("template"), cluster, template),
                args.media.clone(),
                false,
            )
        }
        _ => {
            let root = base.join("fixture");
            let source = match &job.cluster {
                Some(cluster) if backend == Backend::Postgres => {
                    Target::postgres(&root, cluster, &named("fixture"))
                }
                _ => Target::sqlite(&root),
            };
            fs::create_dir_all(source.backups())?;
            if let Store::Postgres(cluster, database) = &source.store {
                made.push(database.clone());
                cluster.create(database, None)?;
            }
            let revision = &args.fixture_revision;
            let request = json!(["upgrade", source.url(), revision]);
            job.ask(
                runner,
                &format!("{name}: alembic upgrade {revision} (fixture)"),
                &source,
                &request,
            )?;
            result["fixture"] = json!({"revision": revision, "skipped": fixture::fill(&source)?});
            let media = source.media();
            (source, Some(media), true)
        }
    };
    let media = media.as_deref();
    let mut prefixes = vec![IMAGE_MEDIA.to_owned()];
    prefixes.extend(args.media_prefix.clone());
    prefixes.extend(media.map(|media| media.display().to_string()));
    let source_media = media
        .map(|media| files::manifest(media, &[]))
        .transpose()?
        .unwrap_or_default();

    // 2. Two copies, shown to be identical before a migration runs.
    let mut copy = |side: &str| {
        made.push(named(side));
        make_copy(&source, &base.join(side), &named(side), media)
    };
    let copies = [copy("python")?, copy("rust")?];
    let before = [
        dump(&copies[0], &prefixes, &[], None)?,
        dump(&copies[1], &prefixes, &[], None)?,
    ];
    let found = diff(&before[0], &before[1], SIDES);
    if !found.findings.is_empty() {
        let first: Vec<_> = found.findings.iter().take(SAMPLES).collect();
        bail!("the copies differ before the migration: {}", json!(first));
    }
    let counts: Map<_, _> = before[0]
        .rows
        .iter()
        .map(|(table, rows)| (table.clone(), total(rows).into()))
        .collect();
    for table in ["chats", "messages"] {
        if counts.get(table).is_none_or(|count| *count == 0) {
            bail!("the old archive has no {table}, so a comparison would prove nothing");
        }
    }
    result["source"] = json!({
        "url": source.url(), "media": media, "prefixes": prefixes, "tables": counts,
    });

    // 3. Migrate each copy with its own program.
    let stamped = before[0].tables.contains_key("alembic_version");
    let label = format!("{name}: python migrate");
    let python = if stamped {
        job.python_migrate(runner, &label, &copies[0])
    } else {
        job.python_unstamped(runner, &label, &copies[0])
    };
    let rust = job.rust_migrate(runner, &format!("{name}: rust migrate"), &copies[1]);
    sections.add("migrations", Found::default());
    let (python, rust) = match (step(python)?, step(rust)?) {
        (Ok(python), Ok(rust)) => (python, rust),
        (python, rust) => {
            for (side, failed) in SIDES.iter().zip([python.err(), rust.err()]) {
                if let Some(detail) = failed {
                    sections.fail(
                        "migrations",
                        json!({"kind": "migration-failed", "side": side, "detail": detail}),
                    );
                }
            }
            return Ok((result, sections));
        }
    };
    let mut windows = [vec![python], vec![rust]];

    // 4. Every row, file, path and schema object.
    let after = [
        dump(&copies[0], &prefixes, &windows[0], Some(&before[0]))?,
        dump(&copies[1], &prefixes, &windows[1], Some(&before[1]))?,
    ];
    let schema = ["python", "rust"].iter().zip(&copies).map(|(side, copy)| {
        job.ask(
            runner,
            &format!("{name}: schema of the {side} copy"),
            copy,
            &json!(["snapshot", copy.url()]),
        )
    });
    let schema: Vec<Value> = schema.collect::<Result<_>>()?;
    sections.add(
        "python-vs-rust",
        python_vs_rust(&after, [&schema[0], &schema[1]], backend)?,
    );
    sections.add(
        "media-unchanged",
        media_unchanged(media, &source_media, &after)?,
    );

    // 5. Another Rust migration changes nothing. Viewers only get clones, so this also shows
    // that they left the copy alone.
    let settled = dump(&copies[1], &prefixes, &[], None)?;
    let fixture = match args.viewer_fixture {
        Some(ViewerFixture::None) => None,
        Some(ViewerFixture::Seed) => Some("seed"),
        Some(ViewerFixture::Builtin) => Some("builtin"),
        None => built.then_some("builtin"),
    };
    let viewers = args.viewer.as_ref().map(|native| Viewers {
        native: native.clone(),
        reference: job.reference.clone(),
        prefix: args.pg_prefix.clone(),
        keep: args.keep,
        baselines: after.each_ref().map(|dump| dump.baselines.clone()),
    });
    let viewer_work = base.join("viewer");
    if let Some(viewers) = &viewers {
        let found = viewers.check("migrated", &copies, &windows, &viewer_work, fixture)?;
        sections.add("viewer-after-migrations", found);
    }
    match step(job.rust_migrate(
        runner,
        &format!("{name}: rust migrate (repeat)"),
        &copies[1],
    ))? {
        Ok(_) => {
            let again = dump(&copies[1], &prefixes, &[], None)?;
            sections.add("rust-repeat", diff(&settled, &again, ["first", "repeat"]));
        }
        Err(detail) => sections.fail(
            "rust-repeat",
            json!({"kind": "repeat-failed", "detail": detail}),
        ),
    }

    // 6. Python opens the Rust result: its migrate does nothing at 044, and the ORM loads all.
    let section = "python-opens-rust";
    dump::restamp(&copies[1])?;
    let settled = dump(&copies[1], &prefixes, &[], None)?;
    let reopened = step(job.python_migrate(
        runner,
        &format!("{name}: python migrate on rust copy"),
        &copies[1],
    ))?;
    match &reopened {
        Ok(window) => {
            windows[1].push(*window);
            let again = dump(&copies[1], &prefixes, &[], None)?;
            sections.add(section, diff(&settled, &again, ["rust", "after-python"]));
        }
        Err(detail) => sections.fail(
            section,
            json!({"kind": "python-migrate-failed", "detail": detail}),
        ),
    }
    let mut opened = Map::new();
    for (side, copy) in SIDES.iter().zip(&copies) {
        let label = format!("{name}: python ORM open {side} copy");
        match step(job.ask(runner, &label, copy, &json!(["load", copy.url()])))? {
            Ok(state) => drop(opened.insert((*side).to_owned(), state)),
            Err(detail) => {
                sections.fail(
                    section,
                    json!({"kind": "orm-open-failed", "side": side, "detail": detail}),
                );
            }
        }
    }
    sections.add(section, orm_state(&opened));
    result["orm"] = opened.into();
    if let (Some(viewers), Ok(_)) = (&viewers, &reopened) {
        let found = viewers.check("reopened", &copies, &windows, &viewer_work, fixture)?;
        sections.add("viewer-after-reopen", found);
    }

    // 7. The published 9.14.2 image on a v10 archive refuses or changes nothing.
    if args.published_9.is_some() {
        sections.add(PUBLISHED_9, Found::default());
        made.push(named("published"));
        let copy = make_copy(&source, &base.join("published"), &named("published"), media)?;
        let migrated = step(job.rust_migrate(
            runner,
            &format!("{name}: rust migrate (copy for 9.14.2)"),
            &copy,
        ))?;
        let upgraded = dump(&copy, &prefixes, &[], None)?;
        let started = match migrated {
            Ok(_) => step(job.published_start(
                runner,
                &format!("{name}: published 9.14.2 start"),
                &copy,
            ))?,
            Err(detail) => Err(detail),
        };
        match started {
            Ok(outcome) => {
                let mut found = diff(
                    &upgraded,
                    &dump(&copy, &prefixes, &[], None)?,
                    ["v10", "after-9.14.2"],
                );
                found.findings.extend(did_not_run(&outcome));
                sections.add(PUBLISHED_9, found);
                let keys = ["outcome", "returncode", "reached_archive", "removed"];
                result["published_9"] = keys
                    .iter()
                    .map(|key| ((*key).to_owned(), outcome[*key].clone()))
                    .collect::<Map<_, _>>()
                    .into();
            }
            Err(detail) => sections.fail(
                PUBLISHED_9,
                json!({"kind": "published-start-failed", "detail": detail}),
            ),
        }
    }
    Ok((result, sections))
}

/// A finding if the image never got to the archive.
pub fn did_not_run(outcome: &Value) -> Option<Value> {
    let code = outcome["returncode"].as_i64();
    let docker_failed =
        code.is_some_and(|code| DOCKER_FAILED.iter().any(|bad| i64::from(*bad) == code));
    (docker_failed || outcome["reached_archive"] != true).then(|| {
        let text = |key: &str| outcome[key].as_str().unwrap_or_default().trim().to_owned();
        let said = [text("stderr"), text("stdout")].into_iter().find(|text| !text.is_empty()).unwrap_or_default();
        json!({"kind": "published-start-did-not-run", "returncode": code, "detail": tail(&said, CLIP)})
    })
}

/// Every difference between the two upgraded copies that v10 does not explain.
pub fn python_vs_rust(
    [python, rust]: &[Dump; 2],
    schema: [&Value; 2],
    backend: Backend,
) -> Result<Found> {
    let mut view = rust.clone();
    let mut found = dump::expect_v10_revision(&mut view);
    let columns = dump::expect_v10_columns(python, &mut view);
    let accepted: Vec<_> = columns
        .notes
        .iter()
        .map(|note| {
            let text = |key: &str| note[key].as_str().expect("a note has a place").to_owned();
            format!(
                "column-only-in-alembic:{}.{}",
                text("table"),
                text("column")
            )
        })
        .collect();
    found.add(dump::expect_v10_marker(diff(python, &view, SIDES)));
    found.add(columns);
    for (side, dump) in SIDES.iter().zip([python, rust]) {
        found.findings.extend(own_checks(dump, side));
    }
    if schema
        .iter()
        .any(|schema| schema.as_object().is_none_or(Map::is_empty))
    {
        bail!("the released Python reflected no table");
    }
    let schema = schema::python_to_rust(schema[0], schema[1], backend);
    let schema = schema
        .into_iter()
        .filter(|(key, _)| !accepted.contains(key));
    found.findings.extend(
        schema.map(|(key, detail)| json!({"kind": "schema", "key": key, "detail": detail})),
    );
    Ok(found)
}

/// Every media file of both copies against the source.
fn media_unchanged(
    media: Option<&Path>,
    source: &files::Manifest,
    after: &[Dump; 2],
) -> Result<Found> {
    let mut expected: files::Manifest = source
        .iter()
        .map(|(name, entry)| (format!("media/{name}"), entry.clone()))
        .collect();
    if let Some(media) = media {
        // A copy is a real folder with the mode of the source, also if the source is a link.
        expected.insert(
            "media".into(),
            json!(["dir", files::mode(&fs::metadata(media)?)]),
        );
    }
    let mut out = Found::default();
    for (side, dump) in SIDES.iter().zip(after) {
        // The rest of the backup folder is compared between Python and Rust.
        let ours = dump
            .files
            .iter()
            .filter(|(name, _)| *name == "media" || name.starts_with("media/"));
        let ours: BTreeMap<_, _> = ours.collect();
        let mut names: Vec<_> = expected.keys().chain(ours.keys().copied()).collect();
        names.sort();
        names.dedup();
        for name in names
            .into_iter()
            .filter(|name| expected.get(*name) != ours.get(*name).copied())
        {
            out.findings.push(json!({
                "kind": "file", "side": side, "path": name, "source": expected.get(name), *side: ours.get(name),
            }));
        }
    }
    Ok(out)
}

/// Both copies must be at the one Alembic head, with the same number of rows in each model.
pub fn orm_state(opened: &Map<String, Value>) -> Found {
    let mut out = Found::default();
    for (side, state) in opened {
        let heads = state["heads"].as_array().map_or(0, Vec::len);
        if heads != 1 || state["current"] != state["heads"] {
            let (heads, current) = (&state["heads"], &state["current"]);
            out.findings.push(json!({"kind": "alembic-not-at-head", "side": side, "heads": heads, "current": current}));
        }
        if state["rows"].as_object().is_none_or(Map::is_empty) {
            out.findings
                .push(json!({"kind": "orm-loaded-nothing", "side": side}));
        }
    }
    let rows: Vec<_> = opened.values().map(|state| &state["rows"]).collect();
    if rows.len() == 2 && rows[0] != rows[1] {
        out.findings.push(json!({"kind": "orm-row-counts", "python": opened["python"]["rows"], "rust": opened["rust"]["rows"]}));
    }
    out
}

/// A new folder directly in `/tmp`. A socket path in a deeper folder can be too long.
pub fn work_folder(name: &str) -> Result<PathBuf> {
    let folder = tempfile::Builder::new()
        .prefix(name)
        .tempdir_in(canonical(Path::new("/tmp"))?)?;
    Ok(folder.keep())
}

/// Write a JSON report with its folder.
pub fn write_report(path: &Path, report: &Value) -> Result<()> {
    if let Some(folder) = path
        .parent()
        .filter(|folder| !folder.as_os_str().is_empty())
    {
        fs::create_dir_all(folder)?;
    }
    let text = serde_json::to_string_pretty(report)? + "\n";
    fs::write(path, text).with_context(|| format!("cannot write {}", path.display()))
}

/// 0 if everything agrees, 1 if something differs, 2 if the comparison could not run.
pub fn main(args: Args) -> Result<u8> {
    let job = Job::new(args)?;
    let args = &job.args;
    let work = match &args.workdir {
        Some(folder) => {
            fs::create_dir_all(folder)?;
            canonical(folder)?
        }
        None => work_folder("ta-upgrade-")?,
    };
    let mut runner = Runner::new(Duration::from_secs_f64(args.timeout));
    let hash = |path: &Option<PathBuf>| path.as_deref().map(files::sha256).transpose();
    let mut report = json!({
        "rust": {"path": args.rust, "sha256": files::sha256(&args.rust)?},
        "viewer_sha256": hash(&args.viewer)?,
        "sqlite_source_sha256": hash(&args.sqlite)?,
        "workdir": work,
        "backends": {},
    });
    let mut all = || -> Result<bool> {
        let here = Target::sqlite(&work);
        let version = job.ask(&mut runner, "python version", &here, &json!(["version"]))?;
        report["python"] = version["python"].clone();
        report["telegram_archive"] = version["telegram_archive"].clone();
        if version["telegram_archive"] != args.expect_version {
            bail!(
                "the reference is {}, expected {}",
                version["telegram_archive"],
                args.expect_version
            );
        }
        let mut failed = false;
        for backend in &job.backends {
            let found = exercise(&job, *backend, &mut runner, &work)?;
            failed |= found["failed"] != false;
            report["backends"][backend.name()] = found;
        }
        Ok(failed)
    };
    let status = match all() {
        Ok(failed) => u8::from(failed),
        Err(error) => {
            report["error"] = format!("{error:#}").into();
            2
        }
    };
    report["steps"] = runner.steps.into();
    report["passed"] = (status == 0).into();
    if let Some(path) = &args.report {
        write_report(path, &report)?;
    }
    for (backend, outcome) in report["backends"].as_object().expect("an object") {
        for (name, part) in outcome["sections"].as_object().expect("an object") {
            let list = |key: &str| part[key].as_array().expect("a list");
            let findings = list("findings");
            if findings.is_empty() {
                println!("{backend} {name}: ok");
            } else {
                println!("{backend} {name}: FAILED ({} findings)", findings.len());
            }
            for item in findings.iter().take(SAMPLES) {
                println!("  {}", clip(&item.to_string()));
            }
            if !list("notes").is_empty() {
                println!("  {} non-fatal notes in the report", list("notes").len());
            }
        }
    }
    if let Some(error) = report["error"].as_str() {
        eprintln!("setup error: {error}");
    }
    if args.keep || args.workdir.is_some() || status != 0 {
        println!("work directory kept: {}", work.display());
    } else {
        fs::remove_dir_all(&work)?;
    }
    println!("{}", ["PASS", "FAIL", "ERROR"][usize::from(status)]);
    Ok(status)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_checked_before_a_database_is_made() {
        let check = |prefix: &str, template| check_names(prefix, template, true, true);
        assert!(check("up", None).is_ok() && check("up", Some("old")).is_ok());
        let long = "a".repeat(NAME_BYTES - "_published".len());
        assert!(check(&long, None).is_ok());
        assert!(check(&format!("{long}a"), None).is_err());
        assert!(check_names(&format!("{long}a"), None, false, false).is_ok());
        for template in [
            "up_python",
            "up_rust",
            "up_published",
            "up_vm_pp",
            "a b",
            "",
            "1a",
            "a\"b",
            "é",
        ] {
            assert!(check("up", Some(template)).is_err(), "{template}");
        }
        assert!(check("up", Some("up_fixture")).is_ok());
        assert!(check("a-b", None).is_err());
    }

    #[test]
    fn an_image_that_never_reached_the_archive_proves_nothing() {
        let outcome = |code: Value, reached: bool| json!({"returncode": code, "reached_archive": reached, "stderr": "x"});
        assert_eq!(did_not_run(&outcome(json!(1), true)), None);
        assert_eq!(did_not_run(&outcome(json!(null), true)), None);
        assert!(did_not_run(&outcome(json!(0), false)).is_some());
        for code in DOCKER_FAILED {
            assert!(did_not_run(&outcome(json!(code), true)).is_some());
        }
    }

    #[test]
    fn python_must_load_the_same_rows_at_its_head() {
        let state = |current: &str, rows: Value| json!({"heads": ["044"], "current": [current], "rows": rows});
        let kinds = |python: Value, rust: Value| {
            let opened = json!({"python": python, "rust": rust});
            let found = orm_state(opened.as_object().unwrap()).findings;
            found
                .iter()
                .map(|item| item["kind"].as_str().unwrap().to_owned())
                .collect::<Vec<_>>()
                .join(" ")
        };
        let good = || state("044", json!({"chats": 2}));
        assert_eq!(kinds(good(), good()), "");
        assert_eq!(
            kinds(good(), state("043", json!({"chats": 2}))),
            "alembic-not-at-head"
        );
        assert_eq!(
            kinds(good(), state("044", json!({"chats": 1}))),
            "orm-row-counts"
        );
        assert_eq!(
            kinds(state("044", json!({})), good()),
            "orm-loaded-nothing orm-row-counts"
        );
        let two = json!({"heads": ["043", "044"], "current": ["043", "044"], "rows": {"chats": 2}});
        assert_eq!(
            kinds(two.clone(), two),
            "alembic-not-at-head alembic-not-at-head"
        );
    }
}
