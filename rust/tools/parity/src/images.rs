// SPDX-License-Identifier: GPL-3.0-or-later
//! Upgrade the archive of every released Python image.
//!
//! For each tag this gets the published image by its pinned digest, or builds the image from
//! the pinned revision of the tag; looks at what is inside; seeds an archive in it, once for
//! SQLite and once for PostgreSQL, with the image's own Python and adapter; checks the seeded
//! rows and files; and runs `ta-parity compare` on both archives.
//!
//! A container gets no network, a read-only root and no capabilities. It sees only the seed
//! program, an empty folder and the socket of a fresh PostgreSQL cluster without a TCP port.
//!
//! `--out` gets one folder per tag (logs, `probe.json`, `compare.json`, `result.json`) and
//! `summary.json` and `summary.tsv`. `ta-xtask upgrade-images` checks these files again.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, FileTypeExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use clap::Args as Arguments;
use regex::Regex;
use serde_json::{Map, Value, json};
use ta_xtask::process::{canonical, interrupted};

use crate::archive::{Cluster, Store, Target};
use crate::compare::{work_folder, write_report};
use crate::files;
use crate::oracle::Reference;
use crate::run::{Ran, run, tail};
use crate::time::Stamp;

const SCHEMA: &str = "ta-upgrade-images/1";
const PROBE: &str = include_str!("../../../parity/upgrade/probe.py");
const SEED: &str = "rust/parity/upgrade/seed.py";
const SEED_INSIDE: &str = "/opt/ta-upgrade/seed.py";
const TEMPLATE: &str = "release_template";
const SAMPLE: (&str, &[u8]) = ("7/orchard.txt", b"sample archive\n");
/// The rows that the seed program writes with the adapter of every release.
const ROWS: [(&str, i64); 5] = [
    ("chats", 2),
    ("messages", 3),
    ("media", 1),
    ("reactions", 1),
    ("sync_status", 2),
];
/// The same, for tables that the first releases do not have.
const LATER_ROWS: [(&str, i64); 2] = [("chat_folders", 1), ("chat_folder_members", 1)];
#[cfg(test)]
use ta_xtask::upgrade_report::SECTIONS;
use ta_xtask::upgrade_report::{EXPECTED_VERSION, PUBLISHED_9_TAG, check_report};
const CLIP: usize = 600;

#[derive(Arguments)]
pub struct Args {
    /// Release tags, separated by spaces or commas
    #[arg(
        required_unless_present = "all",
        conflicts_with = "all",
        value_delimiter = ','
    )]
    tags: Vec<String>,
    /// Every tag of the matrix
    #[arg(long)]
    all: bool,
    /// Rust telegram-archive executable
    #[arg(long)]
    rust: PathBuf,
    /// Native viewer executable with parity-clock
    #[arg(long)]
    viewer: PathBuf,
    /// Empty or missing folder for the reports and logs
    #[arg(long)]
    out: PathBuf,
    /// Tag to image digest, or null for a build from git [default: images.json of --repo]
    #[arg(long)]
    matrix: Option<PathBuf>,
    #[arg(long, default_value = "docker.io/drumsergio/telegram-archive")]
    image_repo: String,
    /// Checkout of this repository, with the tags that are built from git
    #[arg(long, default_value = ".")]
    repo: PathBuf,
    #[command(flatten)]
    reference: Reference,
    /// PostgreSQL server programs [default: pg_config --bindir]
    #[arg(long)]
    pg_bindir: Option<PathBuf>,
    #[arg(long, default_value = "docker")]
    docker: String,
    /// The only revision that a tag without an image may be built from (repeatable)
    #[arg(long, value_name = "TAG=SHA")]
    source_commit: Vec<String>,
    /// Version of the reference, for `compare`
    #[arg(long)]
    expect_version: Option<String>,
    /// Seconds for each seed, probe or cluster step
    #[arg(long, default_value_t = 600.0)]
    timeout: f64,
    /// Seconds for one comparison
    #[arg(long, default_value_t = 3600.0)]
    compare_timeout: f64,
    /// Seconds for each pull or build
    #[arg(long, default_value_t = 1800.0)]
    build_timeout: f64,
    /// Copy the seeded and the compared archives into --out after a pass too
    #[arg(long)]
    keep: bool,
    /// Leave the images in Docker
    #[arg(long)]
    keep_images: bool,
    /// Seconds that the 9.14.2 image may run on a v10 archive
    #[arg(long, default_value_t = 120.0)]
    published_9_seconds: f64,
    /// Word of a command in place of the image's own, for a test that must fail (repeatable)
    #[arg(long, value_name = "WORD", allow_hyphen_values = true)]
    published_9_command: Vec<String>,
}

/// The user that owns the files here, for a container that shares them.
pub fn user() -> String {
    // SAFETY: both calls only return a number.
    let (user, group) = unsafe { (libc::getuid(), libc::getgid()) };
    format!("{user}:{group}")
}

fn now() -> String {
    Stamp::now().floor_second().iso() + "Z"
}

fn short(text: &str) -> String {
    let text = text.trim();
    let end = tail(text, CLIP);
    if end.len() == text.len() {
        text.to_owned()
    } else {
        format!("...{end}")
    }
}

/// Mount options and PostgreSQL settings cannot carry every character.
fn plain_path(path: &Path) -> Result<&str> {
    let text = path.to_str().filter(|text| {
        text.starts_with('/')
            && text
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._/+-".contains(&b))
    });
    text.with_context(|| {
        format!(
            "the path {} has a character that a mount cannot carry",
            path.display()
        )
    })
}

fn words(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| (*word).to_owned()).collect()
}

/// The programs that ran for one tag, each with its full log.
struct Steps<'a> {
    out: &'a Path,
    docker: &'a str,
    records: Vec<Value>,
}

#[derive(Default)]
struct With<'a> {
    env: Option<&'a [(&'a str, String)]>,
    stdin: Option<&'a Path>,
    /// Remove this container if the time is up.
    container: Option<&'a str>,
    /// A failure is an answer, not an error.
    may_fail: bool,
}

impl Steps<'_> {
    fn run(&mut self, name: &str, argv: &[String], seconds: f64, with: &With) -> Result<Ran> {
        let log = format!("{:02}-{name}.log", self.records.len() + 1);
        let mut record = json!({"step": name, "argv": argv, "log": log, "returncode": null});
        let mut command = Command::new(&argv[0]);
        command.args(&argv[1..]);
        if let Some(env) = with.env {
            command
                .env_clear()
                .envs(env.iter().map(|(key, value)| (key, value)));
        }
        let stdin = with
            .stdin
            .map_or(Ok(Stdio::null()), |path| File::open(path).map(Stdio::from))?;
        let ran = match run(&mut command, stdin, Duration::from_secs_f64(seconds)) {
            Ok(ran) => ran,
            Err(error) => {
                record["error"] = error.to_string().into();
                self.records.push(record);
                return Err(error.context(name.to_owned()));
            }
        };
        record["returncode"] = json!(ran.code);
        record["seconds"] = ran.seconds.into();
        self.records.push(record);
        let code = ran.code.map_or("timed out".into(), |code| code.to_string());
        let text = format!(
            "$ {}\nexit: {code}\n--- stdout\n{}\n--- stderr\n{}\n",
            json!(argv),
            ran.stdout,
            ran.stderr
        );
        fs::write(self.out.join(&log), text)?;
        match ran.code {
            None => {
                if let Some(container) = with.container {
                    let mut remove = Command::new(self.docker);
                    remove.args(["rm", "-f", container]);
                    let _ = run(&mut remove, Stdio::null(), Duration::from_secs(120));
                }
                bail!("{name}: timed out after {seconds} s");
            }
            Some(code) if code != 0 && !with.may_fail => {
                let said = if ran.stderr.trim().is_empty() {
                    &ran.stdout
                } else {
                    &ran.stderr
                };
                bail!("{name}: exit {code}: {}", short(said));
            }
            Some(_) => Ok(ran),
        }
    }

    fn docker(&mut self, name: &str, args: &[&str], seconds: f64, with: &With) -> Result<Ran> {
        let mut argv = vec![self.docker.to_owned()];
        argv.extend(words(args));
        self.run(name, &argv, seconds, with)
    }
}

// --- images --------------------------------------------------------------

fn plain_repo(name: &str) -> &str {
    let hosts = ["docker.io/", "index.docker.io/", "registry-1.docker.io/"];
    hosts
        .iter()
        .find_map(|host| name.strip_prefix(host))
        .unwrap_or(name)
}

fn inspect(steps: &mut Steps, name: &str, seconds: f64) -> Result<Value> {
    let ran = steps.docker(
        "inspect",
        &["image", "inspect", "--format", "{{json .}}", name],
        seconds,
        &With::default(),
    )?;
    let data: Value =
        serde_json::from_str(&ran.stdout).context("docker image inspect gave no JSON")?;
    let config = &data["Config"];
    let labels = config["Labels"].as_object().into_iter().flatten();
    let labels = labels.filter(|(key, _)| key.starts_with("org.opencontainers.image."));
    let labels: Map<_, _> = labels
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    if !data["Id"].is_string() {
        bail!("docker image inspect gave no id");
    }
    Ok(json!({
        "id": data["Id"],
        "repo_digests": data["RepoDigests"].as_array().cloned().unwrap_or_default(),
        "os": data["Os"],
        "architecture": data["Architecture"],
        "created": data["Created"],
        "workdir": config["WorkingDir"].as_str().unwrap_or_default(),
        "user": config["User"].as_str().unwrap_or_default(),
        "entrypoint": config["Entrypoint"],
        "labels": labels,
    }))
}

fn add(image: &mut Value, fields: Value) {
    let (Some(image), Value::Object(fields)) = (image.as_object_mut(), fields) else {
        return;
    };
    image.extend(fields);
}

fn pull(steps: &mut Steps, repo: &str, digest: &str, seconds: f64) -> Result<Value> {
    let name = format!("{repo}@{digest}");
    for attempt in 1.. {
        let may_fail = With {
            may_fail: true,
            ..With::default()
        };
        let ran = steps.docker(
            &format!("pull-{attempt}"),
            &["pull", &name],
            seconds,
            &may_fail,
        )?;
        if ran.code == Some(0) {
            break;
        }
        if attempt == 3 {
            bail!("docker pull {name}: {}", short(&ran.stderr));
        }
        std::thread::sleep(Duration::from_secs(15 * attempt));
    }
    let mut image = inspect(steps, &name, seconds)?;
    let wanted = format!("{}@{digest}", plain_repo(repo));
    let digests = image["repo_digests"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str);
    if !digests.map(plain_repo).any(|found| found == wanted) {
        bail!("the pulled image does not carry {wanted}");
    }
    add(
        &mut image,
        json!({"source": "registry", "ref": name, "digest": digest, "verified_digest": true}),
    );
    Ok(image)
}

fn object(text: &str) -> bool {
    matches!(text.len(), 40 | 64)
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Build the image of a tag from its own tree and Dockerfile. This runs the code of that tag,
/// so only the pinned revision is built.
fn build(
    steps: &mut Steps,
    repo: &Path,
    tag: &str,
    pin: &str,
    work: &Path,
    seconds: f64,
) -> Result<Value> {
    let repo = plain_path(repo)?;
    let git = |args: &[&str]| [words(&["git", "-C", repo]), words(args)].concat();
    let mut find = |end: &str| -> Result<String> {
        let name = format!("refs/tags/{tag}{end}");
        let may_fail = With {
            may_fail: true,
            ..With::default()
        };
        let ran = steps.run(
            "git-tag",
            &git(&["rev-parse", "--verify", "--quiet", &name]),
            60.0,
            &may_fail,
        )?;
        let found = ran.stdout.trim();
        if ran.code != Some(0) || !object(found) {
            bail!("the tag {tag} is not in {repo}; it needs the full history with tags");
        }
        Ok(found.to_owned())
    };
    let (named, commit) = (find("")?, find("^{commit}")?);
    if pin != named && pin != commit {
        bail!("refs/tags/{tag} is {named} (commit {commit}), not the pinned {pin}");
    }
    steps.run(
        "git-dockerfile",
        &git(&["cat-file", "-e", &format!("{commit}:Dockerfile")]),
        60.0,
        &With::default(),
    )?;
    let context = work.join("source.tar");
    let archive = git(&[
        "archive",
        "--format=tar",
        "-o",
        plain_path(&context)?,
        &commit,
    ]);
    steps.run("git-archive", &archive, 300.0, &With::default())?;
    let name = format!("ta-upgrade-src:{tag}-{}", &commit[..12]);
    let version = tag.trim_start_matches('v');
    let labels = [
        format!("org.opencontainers.image.revision={commit}"),
        format!("org.opencontainers.image.version={version}"),
        "ta-upgrade-images=1".to_owned(),
    ];
    let mut args = vec!["build", "--pull", "--progress", "plain"];
    args.extend(labels.iter().flat_map(|label| ["--label", label]));
    args.extend(["--tag", &name, "--file", "Dockerfile", "-"]);
    steps.docker(
        "build",
        &args,
        seconds,
        &With {
            stdin: Some(&context),
            ..With::default()
        },
    )?;
    let mut image = inspect(steps, &name, seconds)?;
    let hash = files::sha256(&context)?;
    fs::remove_file(&context)?;
    add(
        &mut image,
        json!({"source": "git", "ref": name, "commit": commit, "context_sha256": hash}),
    );
    Ok(image)
}

/// `docker run` for the Python of an image.
fn container(
    docker: &str,
    name: &str,
    image: &Value,
    mounts: &[(&Path, &str, bool)],
) -> Result<Vec<String>> {
    let workdir = image["workdir"]
        .as_str()
        .filter(|dir| !dir.is_empty())
        .unwrap_or("/app");
    let mut argv = words(&[
        docker,
        "run",
        "--rm",
        "--name",
        name,
        "--pull",
        "never",
        "--network",
        "none",
        "--user",
        &user(),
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
        "--entrypoint",
        "python",
        "--workdir",
        workdir,
    ]);
    for (source, target, writable) in mounts {
        let end = if *writable { "" } else { ",readonly" };
        argv.extend([
            "--mount".into(),
            format!(
                "type=bind,source={},target={target}{end}",
                plain_path(source)?
            ),
        ]);
    }
    argv.push(
        image["id"]
            .as_str()
            .context("an image without an id")?
            .to_owned(),
    );
    Ok(argv)
}

// --- the cluster ---------------------------------------------------------

/// A disposable cluster that trusts one role on a socket in a private folder.
struct Server {
    base: PathBuf,
    bin: PathBuf,
    cluster: Cluster,
    env: Vec<(&'static str, String)>,
    seconds: f64,
}

impl Server {
    /// Describe a cluster below `base`. Nothing of the caller's PostgreSQL settings gets in.
    fn new(bin: &Path, base: &Path, seconds: f64) -> Result<Self> {
        let home = plain_path(base)?.to_owned();
        let env = vec![
            ("PATH", format!("{}:/usr/bin:/bin", bin.display())),
            ("HOME", home.clone()),
            ("TZ", "UTC".into()),
            ("LC_ALL", "C".into()),
            ("PGPASSFILE", "/dev/null".into()),
            ("PGSYSCONFDIR", home),
        ];
        let cluster = Cluster {
            socket: base.join("s"),
            user: "synthetic".into(),
            port: 5432,
        };
        Ok(Self {
            base: base.to_owned(),
            bin: bin.to_owned(),
            cluster,
            env,
            seconds,
        })
    }

    fn data(&self) -> PathBuf {
        self.base.join("d")
    }

    fn tool(&self, steps: &mut Steps, name: &str, tool: &str, args: &[&str]) -> Result<Ran> {
        let argv = [vec![self.bin.join(tool).display().to_string()], words(args)].concat();
        steps.run(
            name,
            &argv,
            self.seconds,
            &With {
                env: Some(&self.env),
                ..With::default()
            },
        )
    }

    fn start(&self, steps: &mut Steps) -> Result<Value> {
        for folder in [&self.base, &self.cluster.socket] {
            fs::DirBuilder::new().mode(0o700).create(folder)?;
        }
        let (data, socket) = (self.data(), plain_path(&self.cluster.socket)?);
        let data_text = plain_path(&data)?;
        let init = [
            "-D",
            data_text,
            "-U",
            &self.cluster.user,
            "-A",
            "trust",
            "--no-locale",
            "-E",
            "UTF8",
        ];
        self.tool(steps, "initdb", "initdb", &init)?;
        let mut config = File::options()
            .append(true)
            .open(data.join("postgresql.conf"))?;
        writeln!(
            config,
            "\nlisten_addresses = ''\nport = {}\nunix_socket_directories = '{socket}'\nunix_socket_permissions = 0700",
            self.cluster.port
        )?;
        drop(config);
        let log = self.base.join("server.log");
        let start = [
            "-D",
            data_text,
            "-l",
            plain_path(&log)?,
            "-w",
            "-t",
            "120",
            "start",
        ];
        self.tool(steps, "pg-start", "pg_ctl", &start)?;
        let place = self
            .cluster
            .socket
            .join(format!(".s.PGSQL.{}", self.cluster.port));
        if !fs::metadata(&place).is_ok_and(|info| info.file_type().is_socket()) {
            bail!("the cluster started without its private socket");
        }
        self.cluster.create(TEMPLATE, None)?;
        let found = self.template().query(
            "SELECT current_setting('listen_addresses'), current_setting('server_version')",
        )?;
        let (listen, version) = (&found.rows[0][0][1], &found.rows[0][1][1]);
        if *listen != "" {
            bail!("the cluster listens on {listen}, and must have no TCP port");
        }
        Ok(json!({"server_version": version, "listen_addresses": listen, "socket": socket}))
    }

    fn template(&self) -> Target {
        Target::postgres(&self.base, &self.cluster, TEMPLATE)
    }

    fn dump(&self, steps: &mut Steps, file: &Path) -> Result<()> {
        let (port, socket) = (
            self.cluster.port.to_string(),
            plain_path(&self.cluster.socket)?,
        );
        let args = [
            "-h",
            socket,
            "-p",
            &port,
            "-U",
            &self.cluster.user,
            "--no-owner",
            "-f",
            plain_path(file)?,
            TEMPLATE,
        ];
        self.tool(steps, "pg-dump", "pg_dump", &args).map(drop)
    }

    fn stop(&self, steps: &mut Steps) -> Result<()> {
        // Also after a start that timed out: the server can be up without pg_ctl seeing it.
        let data = self.data();
        if data.join("postmaster.pid").exists() {
            let args = [
                "-D",
                plain_path(&data)?,
                "-m",
                "fast",
                "-w",
                "-t",
                "120",
                "stop",
            ];
            self.tool(steps, "pg-stop", "pg_ctl", &args)?;
        }
        Ok(())
    }
}

// --- the seed ------------------------------------------------------------

/// The tables of a seeded archive, the rows of the ones the seed fills, and its revision.
fn facts(target: &Target) -> Result<Value> {
    let found = target.contents()?;
    let wanted = [("users", 0)].iter().chain(&ROWS).chain(&LATER_ROWS);
    let rows: Map<_, _> = wanted
        .filter_map(|(name, _)| {
            Some((
                (*name).to_owned(),
                found.tables.get(*name)?.rows.len().into(),
            ))
        })
        .collect();
    let revision = found.tables.get("alembic_version").map(|table| {
        let mut all: Vec<_> = table
            .rows
            .iter()
            .map(|row| row[0][1].as_str().unwrap_or_default().to_owned())
            .collect();
        all.sort();
        all
    });
    Ok(
        json!({"tables": found.tables.keys().collect::<Vec<_>>(), "rows": rows, "alembic_version": revision}),
    )
}

/// What is wrong with a seeded archive. `orm` says that the release builds its schema without
/// Alembic.
pub fn check_seed(facts: &Value, orm: bool, backend: &str) -> Vec<String> {
    let mut problems = Vec::new();
    let has = |table: &str| {
        facts["tables"]
            .as_array()
            .is_some_and(|tables| tables.iter().any(|name| name == table))
    };
    let later = LATER_ROWS.iter().filter(|(table, _)| has(table));
    for (table, count) in ROWS.iter().chain(later) {
        let found = &facts["rows"][*table];
        if found != count {
            problems.push(format!(
                "{backend}: {table} has {found} rows, expected {count}"
            ));
        }
    }
    let revision = &facts["alembic_version"];
    if orm && !revision.is_null() {
        problems.push(format!(
            "{backend}: a seed without Alembic has the revision {revision}"
        ));
    }
    if !orm && revision.as_array().is_none_or(Vec::is_empty) {
        problems.push(format!("{backend}: a seed with Alembic has no revision"));
    }
    problems
}

// --- one tag -------------------------------------------------------------

/// What every tag of a run shares.
struct Plan {
    args: Args,
    reference: Reference,
    pins: BTreeMap<String, String>,
    bin: PathBuf,
    work: PathBuf,
    context: Value,
}

/// One tag under test. `result` keeps what is known when a step fails.
struct Tag<'a> {
    plan: &'a Plan,
    tag: &'a str,
    work: PathBuf,
    steps: Steps<'a>,
    result: Value,
    server: Option<Server>,
}

impl Tag<'_> {
    fn problem(&mut self, text: String) {
        self.result["problems"]
            .as_array_mut()
            .expect("a list")
            .push(text.into());
    }

    fn note(&mut self, text: String) {
        self.result["notes"]
            .as_array_mut()
            .expect("a list")
            .push(text.into());
    }

    fn name(&self, end: &str) -> String {
        format!("ta-upgrade-{}-{}-{end}", std::process::id(), self.tag)
    }

    fn container_python(
        &mut self,
        step: &str,
        mounts: &[(&Path, &str, bool)],
        args: &[&str],
    ) -> Result<Ran> {
        let (name, image) = (self.name(step), &self.result["image"]);
        let mut argv = container(&self.plan.args.docker, &name, image, mounts)?;
        argv.extend(words(args));
        self.steps.run(
            step,
            &argv,
            self.plan.args.timeout,
            &With {
                container: Some(&name),
                ..With::default()
            },
        )
    }

    fn exercise(&mut self, digest: Option<&str>) -> Result<()> {
        let args = &self.plan.args;
        let context = &self.plan.context;
        // 1. The image.
        let image = match digest {
            Some(digest) => pull(
                &mut self.steps,
                &args.image_repo,
                digest,
                args.build_timeout,
            )?,
            None => {
                let repo = Path::new(context["repo"]["path"].as_str().expect("set at the start"));
                build(
                    &mut self.steps,
                    repo,
                    self.tag,
                    &self.plan.pins[self.tag],
                    &self.work,
                    args.build_timeout,
                )?
            }
        };
        let (ours, theirs) = (image["architecture"].clone(), &context["docker"]["arch"]);
        self.result["image"] = image;
        if ours != *theirs {
            self.note(format!("the image is {ours}, the daemon is {theirs}"));
        }

        // 2. What is inside it.
        let said = self.container_python("probe", &[], &["-c", PROBE])?.stdout;
        let probe: Value = serde_json::from_str(said.trim().lines().last().unwrap_or_default())
            .context("the probe gave no JSON")?;
        write_report(&self.steps.out.join("probe.json"), &probe)?;
        self.result["probe"] = probe.clone();
        if probe["app_version"] != self.tag.trim_start_matches('v') {
            // Releases up to 6.x kept an old number. The digest is what names the image.
            self.note(format!("package __version__ is {}", probe["app_version"]));
        }
        if probe["package_db_readable"] != true {
            bail!(
                "{}/db is missing or unreadable in {}",
                probe["package"],
                probe["cwd"]
            );
        }
        let (orm, why) = if self.tag.starts_with("v5.") {
            (
                true,
                "5.x: the release builds its schema with create_all at startup".to_owned(),
            )
        } else if probe["alembic_scripts"].is_null() {
            (
                true,
                "the image ships no Alembic scripts; its startup create_all builds the schema"
                    .to_owned(),
            )
        } else {
            (
                false,
                format!(
                    "alembic upgrade head with the image's {}",
                    probe["alembic_scripts"]
                ),
            )
        };
        self.result["seed_mode"] = json!({"orm": orm, "reason": why});

        // 3. A cluster of its own.
        let server = self.server.insert(Server::new(
            &self.plan.bin,
            &self.work.join("pg"),
            args.timeout,
        )?);
        self.result["cluster"] = server.start(&mut self.steps)?;
        let (socket, template) = (server.cluster.socket.clone(), server.template());

        // 4. Seed both backends inside the image.
        let fixture = self.work.join("fixture");
        fs::create_dir(&fixture)?;
        let (inside, socket_text) = (
            plain_path(&fixture)?.to_owned(),
            plain_path(&socket)?.to_owned(),
        );
        let seed = PathBuf::from(context["seed"].as_str().expect("set at the start"));
        for backend in ["sqlite", "postgres"] {
            let mut mounts = vec![
                (seed.as_path(), SEED_INSIDE, false),
                (fixture.as_path(), inside.as_str(), true),
            ];
            let mut options = Vec::new();
            if backend == "postgres" {
                options.extend(["--socket", &socket_text]);
                mounts.push((&socket, &socket_text, true));
            }
            if orm {
                options.push("--orm");
            }
            if self.tag == "v6.2.0" && backend == "postgres" {
                options.push("--commit-legacy-lock");
            }
            let folder = format!("{inside}/{backend}");
            let words = [vec![SEED_INSIDE, &folder], options.clone()].concat();
            self.container_python(&format!("seed-{backend}"), &mounts, &words)?;
            self.result["seed"][backend]["options"] = json!(options);
        }

        // 5. What the seed left behind.
        let file = fixture.join("sqlite/telegram_backup.db");
        if !file.is_file() {
            bail!("the SQLite seed wrote no telegram_backup.db");
        }
        let mut trees = Vec::new();
        for backend in ["sqlite", "postgres"] {
            let media = fixture.join(backend).join("media");
            if fs::read(media.join(SAMPLE.0)).ok().as_deref() != Some(SAMPLE.1) {
                self.problem(format!(
                    "{backend}: media/{} is missing or changed",
                    SAMPLE.0
                ));
            }
            trees.push(files::manifest(&media, &[])?);
        }
        if trees[0] != trees[1] {
            self.problem("the two seeds wrote different media files".into());
        }
        self.result["seed"]["media"] = json!(trees[0]);
        let sqlite = Target {
            root: fixture.clone(),
            store: Store::Sqlite(file.clone()),
        };
        for (backend, target) in [("sqlite", &sqlite), ("postgres", &template)] {
            let found = facts(target)?;
            for problem in check_seed(&found, orm, backend) {
                self.problem(problem);
            }
            add(&mut self.result["seed"][backend], found);
        }
        if self.result["problems"] != json!([]) {
            bail!("the seed check failed");
        }

        // 6. Python against Rust on copies of both.
        let before = files::sha256(&file)?;
        self.result["seed"]["sqlite"]["sha256"] = before.clone().into();
        let (report_path, compared) = (
            self.steps.out.join("compare.json"),
            self.work.join("compare"),
        );
        let text = |path: &Path| path.display().to_string();
        let seconds = args.timeout.to_string();
        let mut argv = words(&[
            &text(&std::env::current_exe()?),
            "compare",
            "--rust",
            &text(&args.rust),
            "--viewer",
            &text(&args.viewer),
            "--viewer-fixture",
            "seed",
            "--reference",
            &text(&self.plan.reference.reference),
            "--python",
            &text(self.plan.reference.python()),
            "--backend",
            "both",
            "--sqlite",
            &text(&file),
            "--media",
            &text(&fixture.join("sqlite/media")),
            "--pg-socket",
            &socket_text,
            "--pg-template",
            TEMPLATE,
            "--workdir",
            &text(&compared),
            "--report",
            &text(&report_path),
            "--timeout",
            &seconds,
        ]);
        if let Some(version) = &args.expect_version {
            argv.extend(words(&["--expect-version", version]));
        }
        let home = std::env::var("HOME").unwrap_or_default();
        if self.tag == PUBLISHED_9_TAG {
            // This image is the published 9.14.2, so it is also started on a v10 archive.
            let image = self.result["image"]["id"].as_str().expect("checked");
            let limit = args.published_9_seconds.to_string();
            argv.extend(words(&[
                "--published-9",
                image,
                "--docker",
                &args.docker,
                "--docker-home",
                &home,
            ]));
            argv.extend(words(&["--published-9-seconds", &limit]));
            argv.extend(
                args.published_9_command
                    .iter()
                    .map(|word| format!("--published-9-command={word}")),
            );
        }
        let mut env = vec![
            ("HOME", text(&self.work)),
            ("TZ", "UTC".into()),
            ("LC_ALL", "C.UTF-8".into()),
        ];
        for key in ["PATH", "DOCKER_HOST", "DOCKER_CONFIG", "DOCKER_CONTEXT"] {
            env.extend(std::env::var(key).ok().map(|value| (key, value)));
        }
        let with = With {
            env: Some(&env),
            may_fail: true,
            ..With::default()
        };
        let ran = self
            .steps
            .run("compare", &argv, args.compare_timeout, &with)?;
        let verdict = ran.stdout.trim().lines().last().unwrap_or_default();
        self.result["compare"] = json!({"returncode": ran.code, "verdict": verdict});
        let report = fs::read(&report_path)
            .map_err(|_| anyhow!("compare wrote no report: {}", short(&ran.stderr)))?;
        let report: Value =
            serde_json::from_slice(&report).context("the report of compare is not JSON")?;
        let sections = |outcome: &Value| -> Value {
            let parts = outcome["sections"].as_object().into_iter().flatten();
            parts
                .map(|(name, part)| (name.clone(), part["passed"].clone()))
                .collect::<Map<_, _>>()
                .into()
        };
        let backends = report["backends"].as_object().into_iter().flatten();
        let sections: Map<_, _> = backends
            .map(|(name, outcome)| (name.clone(), sections(outcome)))
            .collect();
        add(
            &mut self.result["compare"],
            json!({
                "report_sha256": files::sha256(&report_path)?,
                "telegram_archive": report["telegram_archive"],
                "sections": sections,
                "error": report["error"],
            }),
        );
        if ran.code != Some(0) {
            self.problem(format!("compare exit {:?}", ran.code));
        }
        if files::sha256(&file)? != before {
            self.problem("compare changed the SQLite archive".into());
        }
        let text_of = |value: &Value| value.as_str().unwrap_or_default().to_owned();
        for problem in check_report(
            &report,
            &text_of(&context["rust"]["sha256"]),
            self.tag,
            Some(args.expect_version.as_deref().unwrap_or(EXPECTED_VERSION)),
        ) {
            self.problem(problem);
        }
        if report["viewer_sha256"] != context["viewer"]["sha256"] {
            self.problem("compare ran a different viewer".into());
        }
        if report["sqlite_source_sha256"] != before {
            self.problem("compare read a different SQLite archive".into());
        }
        if report["workdir"] != text(&compared) {
            self.problem("compare used the folder of another release".into());
        }
        let error = ran.code == Some(2) || report.get("error").is_some();
        let clean = self.result["problems"] == json!([]);
        self.result["status"] = if error {
            "error"
        } else if clean {
            "pass"
        } else {
            "fail"
        }
        .into();
        Ok(())
    }

    /// Keep the archives that explain a failure, and take everything else away.
    fn finish(mut self) -> Result<Value> {
        let args = &self.plan.args;
        if self.result["status"] != "pass" || args.keep {
            for (from, to) in [("fixture", "fixture"), ("compare", "compare-work")] {
                let (from, to) = (self.work.join(from), self.steps.out.join(to));
                if from.is_dir()
                    && let Err(error) = files::copy_tree(&from, &to)
                {
                    self.note(format!("keeping evidence: {error:#}"));
                }
            }
            if let Some(server) = self
                .server
                .as_ref()
                .filter(|server| server.data().join("postmaster.pid").exists())
            {
                let file = self.steps.out.join(format!("{TEMPLATE}.sql"));
                if let Err(error) = server.dump(&mut self.steps, &file) {
                    self.note(format!("keeping evidence: {error:#}"));
                }
            }
        }
        // A server that does not stop turns a pass into an error, never the other way round.
        if let Some(Err(error)) = self
            .server
            .as_ref()
            .map(|server| server.stop(&mut self.steps))
        {
            self.problem(format!("stopping the cluster: {error:#}"));
            self.result["status"] = "error".into();
        }
        if let Some(name) = self.result["image"]["ref"]
            .as_str()
            .filter(|_| !args.keep_images)
        {
            let may_fail = With {
                may_fail: true,
                ..With::default()
            };
            if let Err(error) =
                self.steps
                    .docker("image-rm", &["image", "rm", name], 300.0, &may_fail)
            {
                self.note(format!("removing the image: {error:#}"));
            }
        }
        if let Err(error) = fs::remove_dir_all(&self.work) {
            self.note(format!("removing the work folder: {error}"));
        }
        self.result["finished"] = now().into();
        self.result["steps"] = self.steps.records.into();
        write_report(&self.steps.out.join("result.json"), &self.result)?;
        Ok(self.result)
    }
}

fn test_tag(plan: &Plan, tag: &str, digest: Option<&str>) -> Result<Value> {
    let (out, work) = (plan.args.out.join(tag), plan.work.join(tag));
    fs::create_dir_all(&out)?;
    fs::create_dir_all(&work)?;
    let result = json!({
        "tag": tag, "matrix_digest": digest, "started": now(), "status": "error", "problems": [], "notes": [],
    });
    let steps = Steps {
        out: &out,
        docker: &plan.args.docker,
        records: Vec::new(),
    };
    let mut test = Tag {
        plan,
        tag,
        work,
        steps,
        result,
        server: None,
    };
    if let Err(error) = test.exercise(digest) {
        test.result["error"] = format!("{error:#}").into();
        test.result["status"] = "error".into();
    }
    test.finish()
}

// --- the run -------------------------------------------------------------

type Matrix = Vec<(String, Option<String>)>;

fn is_tag(text: &str) -> bool {
    Regex::new(r"^v[0-9]+\.[0-9]+\.[0-9]+$")
        .expect("a valid pattern")
        .is_match(text)
}

/// Every released tag with the digest of its image, or `None` for a build from git.
pub fn read_matrix(text: &str) -> Result<Matrix> {
    let digest = Regex::new("^sha256:[0-9a-f]{64}$").expect("a valid pattern");
    let matrix: Map<String, Value> =
        serde_json::from_str(text).context("the matrix is no JSON object")?;
    if matrix.is_empty() {
        bail!("the matrix is empty");
    }
    let entry = |(tag, value): (String, Value)| {
        let found = value
            .as_str()
            .filter(|found| digest.is_match(found))
            .map(str::to_owned);
        if !is_tag(&tag) || (found.is_none() && !value.is_null()) {
            bail!("bad matrix entry {tag:?}: {value}");
        }
        Ok((tag, found))
    };
    matrix.into_iter().map(entry).collect()
}

/// The tags to test, and the pinned revision of each one that is built from git.
pub fn select(
    matrix: &Matrix,
    tags: Option<&[String]>,
    pins: &[String],
) -> Result<(Matrix, BTreeMap<String, String>)> {
    let mut wanted: Vec<&str> = Vec::new();
    for tag in tags
        .into_iter()
        .flatten()
        .flat_map(|tags| tags.split_whitespace())
    {
        if !wanted.contains(&tag) {
            wanted.push(tag);
        }
    }
    let find = |tag: &&str| {
        matrix
            .iter()
            .find(|(name, _)| name == tag)
            .cloned()
            .with_context(|| format!("{tag} is not in the matrix"))
    };
    let selected: Matrix = match tags {
        None => matrix.clone(),
        Some(_) => wanted.iter().map(find).collect::<Result<_>>()?,
    };
    if selected.is_empty() {
        bail!("no tag to test");
    }
    let pin = |item: &String| match item.split_once('=') {
        Some((tag, sha)) if is_tag(tag) && object(sha) => Ok((tag.to_owned(), sha.to_owned())),
        _ => bail!("--source-commit {item:?} must be TAG=SHA"),
    };
    let pins: BTreeMap<_, _> = pins.iter().map(pin).collect::<Result<_>>()?;
    if let Some((tag, _)) = selected
        .iter()
        .find(|(tag, digest)| digest.is_none() && !pins.contains_key(tag))
    {
        bail!("{tag} is built from git and needs --source-commit");
    }
    Ok((selected, pins))
}

fn said(command: &mut Command) -> Result<String> {
    let ran = run(command, Stdio::null(), Duration::from_secs(120))?;
    if ran.code != Some(0) {
        bail!(
            "{} failed: {}",
            command.get_program().display(),
            short(&ran.stderr)
        );
    }
    Ok(ran.stdout.trim().to_owned())
}

/// The folder of the PostgreSQL server programs.
pub fn server_programs(given: Option<&Path>) -> Result<PathBuf> {
    let folder = match given {
        Some(folder) => folder.to_owned(),
        None => said(Command::new("pg_config").arg("--bindir"))
            .context("pass --pg-bindir")?
            .into(),
    };
    for tool in ["initdb", "pg_ctl", "pg_dump"] {
        if !files::executable(&folder.join(tool)) {
            bail!("{} is not an executable file", folder.join(tool).display());
        }
    }
    Ok(canonical(&folder)?)
}

fn summary_table(results: &[Value]) -> String {
    let mut lines = vec!["tag\tstatus\timage\tseed\tcompare\tdetail".to_owned()];
    for result in results {
        let text = |value: &Value| value.as_str().unwrap_or("-").to_owned();
        let image = &result["image"];
        let source = image["commit"]
            .as_str()
            .map_or_else(|| text(&image["digest"]), |commit| format!("git:{commit}"));
        let seed = match result["seed_mode"]["orm"].as_bool() {
            Some(true) => "orm",
            Some(false) => "alembic",
            None => "-",
        };
        let problems = result["problems"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str);
        let problems = problems.collect::<Vec<_>>().join("; ");
        let detail =
            result["error"]
                .as_str()
                .unwrap_or(if problems.is_empty() { "-" } else { &problems });
        let detail: String = detail
            .replace(['\t', '\n'], " ")
            .chars()
            .take(CLIP)
            .collect();
        let row = [
            text(&result["tag"]),
            text(&result["status"]),
            source,
            seed.into(),
            text(&result["compare"]["verdict"]),
            detail,
        ];
        lines.push(row.join("\t"));
    }
    lines.join("\n") + "\n"
}

/// 0 if every tag passed, 1 if a comparison found a difference, 2 if a tag could not be tested.
pub fn main(mut args: Args) -> Result<u8> {
    if !cfg!(target_os = "linux") {
        bail!("this runs on Linux only: containers reach the PostgreSQL socket through a mount");
    }
    if user().starts_with("0:") {
        bail!("run this as an ordinary user: initdb refuses root");
    }
    for (path, name) in [(&mut args.rust, "--rust"), (&mut args.viewer, "--viewer")] {
        *path = canonical(path).with_context(|| format!("{name} must be an executable file"))?;
        if !files::executable(path) {
            bail!("{name} must be an executable file");
        }
    }
    let times = [
        args.timeout,
        args.compare_timeout,
        args.build_timeout,
        args.published_9_seconds,
    ];
    if !times.iter().all(|seconds| *seconds > 0.0) {
        bail!("the time limits must be positive");
    }
    let repo = canonical(&args.repo).context("--repo must be a checkout")?;
    let matrix_path = args
        .matrix
        .clone()
        .unwrap_or_else(|| repo.join("rust/parity/upgrade/images.json"));
    let matrix = fs::read_to_string(&matrix_path)
        .with_context(|| format!("cannot read {}", matrix_path.display()))?;
    let (selected, pins) = select(
        &read_matrix(&matrix)?,
        (!args.all).then_some(&args.tags[..]),
        &args.source_commit,
    )?;
    let (seed, reference) = (repo.join(SEED), args.reference.checked()?);
    plain_path(&seed)?;
    if fs::read_dir(&args.out).is_ok_and(|mut list| list.next().is_some()) {
        bail!("--out must be empty or missing");
    }
    let bin = server_programs(args.pg_bindir.as_deref())?;
    let docker =
        said(Command::new(&args.docker).args(["version", "--format", "{{json .Server}}"]))?;
    let docker: Value = serde_json::from_str(&docker).context("docker version gave no JSON")?;
    let initdb = said(Command::new(bin.join("initdb")).arg("--version"))?;
    let head = said(
        Command::new("git")
            .arg("-C")
            .arg(&repo)
            .args(["rev-parse", "HEAD"]),
    )
    .ok();
    let binary = |path: &Path| -> Result<Value> {
        Ok(json!({"path": path, "sha256": files::sha256(path)?}))
    };
    let mut context = json!({
        "schema": SCHEMA,
        "started": now(),
        "selected": selected.iter().map(|(tag, _)| tag).collect::<Vec<_>>(),
        "viewer": binary(&args.viewer)?,
        "rust": binary(&args.rust)?,
        "repo": {"path": repo, "head": head},
        "files": {
            "driver": files::sha256(&std::env::current_exe()?)?,
            "seed": files::sha256(&seed)?,
            "matrix": files::sha256(&matrix_path)?,
        },
        "seed": seed,
        "matrix": matrix_path,
        "image_repo": args.image_repo,
        "python": {"path": reference.python()},
        "docker": {"version": docker["Version"], "os": docker["Os"], "arch": docker["Arch"]},
        "postgres": {"bindir": bin, "initdb": initdb},
        "user": user(),
    });
    fs::create_dir_all(&args.out)?;
    args.out = canonical(&args.out)?;
    let plan = Plan {
        work: work_folder("ta-images-")?,
        args,
        reference,
        pins,
        bin,
        context: context.clone(),
    };
    let summary = plan.args.out.join("summary.json");
    let mut results = Vec::new();
    for (tag, digest) in &selected {
        println!(
            "== {tag} ({})",
            digest.as_deref().unwrap_or("build from git")
        );
        let result = test_tag(&plan, tag, digest.as_deref())?;
        let status = result["status"].as_str().unwrap_or("error").to_uppercase();
        println!(
            "{tag} {status}{}",
            result["error"]
                .as_str()
                .map_or(String::new(), |error| format!(": {error}"))
        );
        for problem in result["problems"].as_array().into_iter().flatten().take(5) {
            println!("  {}", short(problem.as_str().unwrap_or_default()));
        }
        results.push(result);
        let mut partial = context.clone();
        add(&mut partial, json!({"complete": false, "results": results}));
        write_report(&summary, &partial)?;
        if interrupted() {
            bail!("interrupted");
        }
    }
    fs::remove_dir_all(&plan.work)?;
    let count = |status: &str| {
        results
            .iter()
            .filter(|result| result["status"] == status)
            .count()
    };
    let (pass, fail, error) = (count("pass"), count("fail"), count("error"));
    let passed = pass == selected.len() && results.len() == selected.len();
    add(
        &mut context,
        json!({
            "finished": now(),
            "complete": results.len() == selected.len(),
            "counts": {"pass": pass, "fail": fail, "error": error},
            "passed": passed,
            "results": results,
        }),
    );
    write_report(&summary, &context)?;
    fs::write(plan.args.out.join("summary.tsv"), summary_table(&results))?;
    println!("{pass} pass, {fail} fail, {error} error");
    let (code, verdict) = match (passed, error) {
        (true, _) => (0, "PASS"),
        (false, 0) => (1, "FAIL"),
        _ => (2, "ERROR"),
    };
    println!("{verdict}");
    Ok(code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_report_passes_only_if_it_is_complete() {
        let digest = "2".repeat(64);
        let clean = json!({"passed": true, "findings": [], "notes": []});
        let viewer_part = |stage: &str| {
            json!({
                "passed": true,
                "findings": [],
                "notes": [{
                    "kind": "note",
                    "stage": stage,
                    "note": "viewer-answers",
                    "answers": {
                        "python/python": 12,
                        "python/native": 12,
                        "rust/python": 12,
                        "rust/native": 12,
                    }
                }]
            })
        };
        let mut sections: Map<_, _> = SECTIONS
            .iter()
            .map(|name| ((*name).to_owned(), clean.clone()))
            .collect();
        sections.insert("viewer-after-migrations".into(), viewer_part("migrated"));
        sections.insert("viewer-after-reopen".into(), viewer_part("reopened"));
        let backend = json!({"failed": false, "sections": sections});
        let old = json!({
            "passed": true,
            "telegram_archive": EXPECTED_VERSION,
            "rust": {"sha256": digest},
            "backends": {"postgres": backend, "sqlite": backend},
        });
        assert!(check_report(&old, &digest, "v9.10.0", Some(EXPECTED_VERSION)).is_empty());
        // Missing or wrong telegram_archive fails; explicit --expect-version wins.
        let mut missing_ver = old.clone();
        missing_ver
            .as_object_mut()
            .unwrap()
            .shift_remove("telegram_archive");
        assert!(!check_report(&missing_ver, &digest, "v9.10.0", Some(EXPECTED_VERSION)).is_empty());
        let mut wrong_ver = old.clone();
        wrong_ver["telegram_archive"] = "9.14.1".into();
        assert!(!check_report(&wrong_ver, &digest, "v9.10.0", Some(EXPECTED_VERSION)).is_empty());
        assert!(check_report(&wrong_ver, &digest, "v9.10.0", Some("9.14.1")).is_empty());
        // Only 9.14.2 also starts the published image on a v10 archive, and it must.
        assert_eq!(
            check_report(&old, &digest, "v9.14.2", Some(EXPECTED_VERSION)).len(),
            2
        );
        let mut good = old.clone();
        for backend in ["postgres", "sqlite"] {
            good["backends"][backend]["sections"]["published-9-start"] = clean.clone();
        }
        assert!(check_report(&good, &digest, "v9.14.2", Some(EXPECTED_VERSION)).is_empty());
        for (place, value) in [
            ("/passed", json!(false)),
            ("/passed", json!("true")),
            ("/rust/sha256", json!("3")),
            ("/backends", json!({})),
            ("/backends/sqlite/failed", json!(true)),
            ("/backends/sqlite/failed", json!(null)),
            ("/backends/sqlite/sections", json!({})),
            ("/backends/sqlite/sections/rust-repeat/passed", json!(false)),
            (
                "/backends/sqlite/sections/viewer-after-migrations/notes",
                json!([]),
            ),
            (
                "/backends/sqlite/sections/viewer-after-reopen/notes/0/answers/rust~1native",
                json!(0),
            ),
            (
                "/backends/sqlite/sections/published-9-start/findings",
                json!([{"kind": "rows"}]),
            ),
            (
                "/backends/sqlite/sections/published-9-start/findings",
                json!(null),
            ),
        ] {
            let mut bad = good.clone();
            *bad.pointer_mut(place).expect(place) = value;
            assert!(
                !check_report(&bad, &digest, "v9.14.2", Some(EXPECTED_VERSION)).is_empty(),
                "{place}"
            );
        }
        let mut bad = good.clone();
        bad["error"] = "x".into();
        assert!(!check_report(&bad, &digest, "v9.14.2", Some(EXPECTED_VERSION)).is_empty());
        good["backends"]
            .as_object_mut()
            .unwrap()
            .shift_remove("postgres");
        assert!(!check_report(&good, &digest, "v9.14.2", Some(EXPECTED_VERSION)).is_empty());
    }

    #[test]
    fn a_seed_needs_every_row_and_the_right_revision() {
        let facts = |change: &dyn Fn(&mut Value)| {
            let mut facts = json!({
                "tables": ["chats", "chat_folders"],
                "rows": {"chats": 2, "messages": 3, "media": 1, "reactions": 1, "sync_status": 2, "chat_folders": 1},
                "alembic_version": ["044"],
            });
            change(&mut facts);
            facts
        };
        let count = |orm: bool, change: &dyn Fn(&mut Value)| {
            check_seed(&facts(change), orm, "sqlite").len()
        };
        assert_eq!(count(false, &|_| {}), 0);
        assert_eq!(
            count(true, &|facts| facts["alembic_version"] = Value::Null),
            0
        );
        assert_eq!(count(true, &|_| {}), 1);
        assert_eq!(
            count(false, &|facts| facts["alembic_version"] = json!([])),
            1
        );
        assert_eq!(
            count(false, &|facts| facts["alembic_version"] = Value::Null),
            1
        );
        assert_eq!(
            count(false, &|facts| facts["rows"]["messages"] = 2.into()),
            1
        );
        assert_eq!(
            count(false, &|facts| facts["rows"]["chat_folders"] = 0.into()),
            1
        );
        assert_eq!(count(false, &|facts| facts["rows"] = json!({})), 6);
    }

    #[test]
    fn only_known_and_pinned_tags_are_tested() {
        let digest = format!("sha256:{}", "a".repeat(64));
        let matrix = read_matrix(&json!({"v1.0.0": digest, "v2.0.0": null}).to_string()).unwrap();
        let tags = |text: &str| vec![text.to_owned()];
        let pin = format!("v2.0.0={}", "b".repeat(40));
        assert_eq!(
            select(&matrix, Some(&tags("v1.0.0 v1.0.0")), &[])
                .unwrap()
                .0
                .len(),
            1
        );
        assert_eq!(
            select(&matrix, None, std::slice::from_ref(&pin))
                .unwrap()
                .0
                .len(),
            2
        );
        assert!(select(&matrix, None, &[]).is_err());
        assert!(select(&matrix, Some(&tags("v3.0.0")), &[]).is_err());
        assert!(select(&matrix, Some(&tags(" ")), &[]).is_err());
        assert!(select(&matrix, None, &[pin, "v2.0.0=short".into()]).is_err());
        for bad in [
            "{}",
            "[]",
            r#"{"v1.0": null}"#,
            r#"{"v1.0.0": "latest"}"#,
            r#"{"v1.0.0": 5}"#,
        ] {
            assert!(read_matrix(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_container_is_shut_off() {
        let image = json!({"id": "sha256:1", "workdir": ""});
        let argv = container("docker", "n", &image, &[(Path::new("/tmp/a"), "/b", false)])
            .unwrap()
            .join(" ");
        for part in [
            "--network none",
            "--read-only",
            "--cap-drop ALL",
            "--workdir /app",
            "source=/tmp/a,target=/b,readonly",
        ] {
            assert!(argv.contains(part), "{part}");
        }
        assert!(argv.ends_with(" sha256:1"));
        assert!(
            container(
                "docker",
                "n",
                &image,
                &[(Path::new("/tmp/a,b"), "/b", false)]
            )
            .is_err()
        );
    }
}
