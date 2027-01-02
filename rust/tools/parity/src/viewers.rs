// SPDX-License-Identifier: GPL-3.0-or-later
//! Serve both upgraded copies with both viewers, and compare what they answer.
//!
//! Each viewer gets its own clone of a copy, so what it writes at its start never reaches the
//! checks of the migration. Then the answers of both viewers on one copy must be the same,
//! apart from the differences in [`crate::shapes`]; the answers on both copies must be the
//! same; each must show the known fixture; and the copies must not have changed.

use std::ffi::OsString;
use std::fs::{self, File};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Map, Value, json};
use ta_xtask::process::{code, interrupted, wait_for};

use crate::answers::{self, ADMIN, FOLDERS, Fixture, Set, finding};
use crate::archive::{Cluster, Store, Target, ident, postgres_digest};
use crate::dump::{Baselines, Found};
use crate::files;
use crate::oracle::Reference;
use crate::peer::Peer;
use crate::time::Window;

/// Runs the released viewer with a fixed clock.
const REFERENCE: &str = include_str!("../../../parity/viewer/reference.py");
/// The time that both viewers see: 2025-01-01.
const EPOCH: &str = "1735689600";
/// The two copies, named after the program that migrated them.
pub const SIDES: [&str; 2] = ["python", "rust"];
pub const ENGINES: [&str; 2] = ["python", "native"];
pub const STAGES: [&str; 2] = ["migrated", "reopened"];

/// Every clone of a full run.
pub fn every_clone() -> impl Iterator<Item = (&'static str, &'static str, &'static str)> {
    STAGES.into_iter().flat_map(|stage| {
        SIDES
            .into_iter()
            .flat_map(move |side| ENGINES.into_iter().map(move |engine| (stage, side, engine)))
    })
}

/// The database of one clone, such as `upgrade_cmp_vm_pn`.
pub fn database(prefix: &str, stage: &str, side: &str, engine: &str) -> String {
    format!("{prefix}_v{}_{}{}", &stage[..1], &side[..1], &engine[..1])
}

/// What must not change while viewers run.
pub fn fingerprint(target: &Target) -> Result<Value> {
    let rows = match &target.store {
        Store::Postgres(cluster, name) => postgres_digest(cluster, name)?,
        Store::Sqlite(_) => Value::Null,
    };
    Ok(json!({"files": files::manifest(&target.backups(), &[])?, "rows": rows}))
}

/// Whether the archive has chat folders without the ref that v10 adds.
fn folders_without_ref(target: &Target) -> Result<bool> {
    let sql = match target.store {
        Store::Sqlite(_) => "SELECT name FROM pragma_table_info('chat_folders')",
        Store::Postgres(..) => {
            "SELECT column_name::text FROM information_schema.columns
             WHERE table_schema='public' AND table_name='chat_folders'"
        }
    };
    let columns = target.query(sql)?.rows;
    Ok(!columns.is_empty() && !columns.iter().any(|row| row[0][1] == "ref"))
}

/// Copy an archive for one viewer, and say which setting leads to its database.
pub fn clone(target: &Target, data: &Path, name: &str) -> Result<(&'static str, OsString)> {
    files::copy_tree(&target.backups(), data)?;
    Ok(match &target.store {
        Store::Sqlite(file) => {
            let inside = file
                .strip_prefix(target.backups())
                .context("the copy has its database elsewhere")?;
            ("DATABASE_PATH", data.join(inside).into())
        }
        Store::Postgres(cluster, template) => {
            cluster.create(name, Some(template))?;
            ("DATABASE_URL", cluster.url(name).into())
        }
    })
}

/// A viewer that is stopped when this goes, so none outlives its comparison.
pub struct Running {
    child: Child,
}

impl Running {
    /// Start a program and wait until it listens.
    pub fn start(command: &mut Command, port: u16, limit: Duration) -> Result<Self> {
        let mut viewer = Self {
            child: command.spawn().context("the viewer cannot start")?,
        };
        let (address, start) = (SocketAddr::from(([127, 0, 0, 1], port)), Instant::now());
        while start.elapsed() < limit && !interrupted() {
            if let Some(status) = viewer.child.try_wait()? {
                bail!("the viewer stopped while it started ({})", code(status));
            }
            if TcpStream::connect_timeout(&address, Duration::from_millis(300)).is_ok() {
                return Ok(viewer);
            }
            thread::sleep(Duration::from_millis(50));
        }
        bail!("the viewer did not listen in time")
    }

    /// Stop the viewer. It is an error if it had already stopped.
    pub fn stop(mut self) -> Result<()> {
        match self.child.try_wait()? {
            Some(status) => bail!("the viewer stopped before the end ({})", code(status)),
            None => Ok(()),
        }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        if let Ok(pid) = i32::try_from(self.child.id())
            && matches!(self.child.try_wait(), Ok(None))
        {
            // SAFETY: kill takes two integers, and this child has not been waited for.
            unsafe { libc::kill(pid, libc::SIGTERM) };
        }
        if !matches!(
            wait_for(&mut self.child, Duration::from_secs(5)),
            Ok(Some(_))
        ) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

fn random(bytes: usize) -> Result<String> {
    let mut data = vec![0; bytes];
    getrandom::fill(&mut data).map_err(|error| anyhow!("no random numbers: {error}"))?;
    Ok(files::hex(&data))
}

/// The native viewer, and the checkout with the released Python viewer.
pub struct Viewers {
    pub native: PathBuf,
    pub reference: Reference,
    pub prefix: String,
    pub keep: bool,
    pub baselines: [Baselines; 2],
}

/// One question round: which copy, which viewer, and the questions if they are known.
pub struct Round<'a> {
    pub side: usize,
    pub engine: usize,
    pub plan: Option<&'a [String]>,
}

impl Viewers {
    /// The answers of one viewer on a fresh clone of one copy.
    fn collect(
        &self,
        round: &Round,
        target: &Target,
        home: &Path,
        name: &str,
        fixture: Option<&Fixture>,
    ) -> Result<Set> {
        let data = home.join("data");
        fs::create_dir_all(home)?;
        let (setting, database) = clone(target, &data, name).context("the clone failed")?;
        let port = TcpListener::bind("127.0.0.1:0")?.local_addr()?.port();
        let password = random(16)?;
        let env: [(&str, OsString); 17] = [
            ("PATH", "/usr/bin:/bin".into()),
            ("HOME", home.into()),
            ("TZ", "UTC".into()),
            ("PYTHON_DOTENV_DISABLED", "1".into()),
            ("PYTHONDONTWRITEBYTECODE", "1".into()),
            ("BACKUP_PATH", data.into()),
            ("SESSION_DIR", home.join("sessions").into()),
            ("VIEWER_HOST", "127.0.0.1".into()),
            ("VIEWER_PORT", port.to_string().into()),
            ("VIEWER_USERNAME", ADMIN.into()),
            ("VIEWER_PASSWORD", password.clone().into()),
            ("VIEWER_TIMEZONE", "UTC".into()),
            ("PARITY_EPOCH", EPOCH.into()),
            ("INTERNAL_PUSH_SECRET", random(32)?.into()),
            ("TRANSCRIPTION_ENABLED", "false".into()),
            ("PUSH_NOTIFICATIONS", "off".into()),
            (setting, database),
        ];
        let mut command = if ENGINES[round.engine] == "python" {
            self.reference.command(&["-c", REFERENCE], env)
        } else {
            let mut command = Command::new(&self.native);
            command.current_dir(home).env_clear().envs(env);
            command
        };
        // The log stays in the work folder. Nothing of it is printed.
        let log = File::create(home.join("server.log"))?;
        command
            .stdin(Stdio::null())
            .stdout(log.try_clone()?)
            .stderr(log);
        let viewer = Running::start(&mut command, port, Duration::from_secs(120))?;
        let mut peer = Peer::new(&format!("http://127.0.0.1:{port}"));
        let set = answers::ask(&mut peer, &password, round.plan, fixture)?;
        viewer.stop()?;
        Ok(set)
    }

    /// Ask and compare everything after one stage of the upgrade.
    pub fn check(
        &self,
        stage: &str,
        copies: &[Target; 2],
        windows: &[Vec<Window>; 2],
        work: &Path,
        fixture: Option<&str>,
    ) -> Result<Found> {
        let fixture = fixture
            .map(|name| answers::fixture(name).with_context(|| format!("no fixture {name}")))
            .transpose()?;
        let mut made: Vec<(Cluster, String)> = Vec::new();
        let result = check_with(stage, copies, windows, fixture, &self.baselines, |round| {
            let (side, engine) = (SIDES[round.side], ENGINES[round.engine]);
            let (target, name) = (
                &copies[round.side],
                database(&self.prefix, stage, side, engine),
            );
            if let Store::Postgres(cluster, _) = &target.store {
                made.push((cluster.clone(), name.clone()));
            }
            self.collect(
                round,
                target,
                &work.join(stage).join(side).join(engine),
                &name,
                fixture,
            )
        });
        let clean = result.as_ref().is_ok_and(|found| found.findings.is_empty());
        if clean && !self.keep {
            for (cluster, name) in made {
                cluster.drop(&[name])?;
            }
            return result;
        }
        let kept = made.iter().map(|(_, name)| json!({"kind": "note", "note": "viewer-database-kept", "database": ident(name)}));
        let mut found = result?;
        found.notes.extend(kept);
        Ok(found)
    }
}

/// The checks of one stage, with `collect` as the source of the answers.
pub fn check_with(
    stage: &str,
    copies: &[Target; 2],
    windows: &[Vec<Window>; 2],
    fixture: Option<&Fixture>,
    baselines: &[Baselines; 2],
    mut collect: impl FnMut(&Round) -> Result<Set>,
) -> Result<Found> {
    let mut out = Found::default();
    let without_ref = folders_without_ref(&copies[0])?;
    let before = [fingerprint(&copies[0])?, fingerprint(&copies[1])?];
    let mut sets: [[Option<Set>; 2]; 2] = Default::default();
    for (side, name) in SIDES.iter().enumerate() {
        for (engine, viewer) in ENGINES.iter().enumerate() {
            let plan = sets[side][0].as_ref().map(|set| set.plan.clone());
            let place = json!({"side": name, "viewer": viewer});
            if engine == 1 && plan.is_none() {
                out.findings.push(finding(
                    "viewer-skipped",
                    stage,
                    place,
                    json!({"detail": "no reference plan"}),
                ));
                continue;
            }
            match collect(&Round {
                side,
                engine,
                plan: plan.as_deref(),
            }) {
                Ok(set) => {
                    if set.dropped > 0 {
                        let note = json!({"side": name, "dropped": set.dropped});
                        out.notes
                            .push(finding("note", stage, json!({"note": "media-cap"}), note));
                    }
                    sets[side][engine] = Some(set);
                }
                Err(_) if interrupted() => bail!("interrupted"),
                // Only that it failed. The text of an error can carry a part of an answer.
                Err(error) => {
                    eprintln!("{stage} {name} {viewer}: {}", safe_reason(&error));
                    let detail = json!({"detail": safe_reason(&error)});
                    out.findings
                        .push(finding("viewer-failed", stage, place, detail));
                }
            }
        }
    }
    for (side, name) in SIDES.iter().enumerate() {
        let after = fingerprint(&copies[side])?;
        for part in ["files", "rows"]
            .into_iter()
            .filter(|part| before[side][*part] != after[*part])
        {
            let place = json!({"side": name, "part": part});
            out.findings
                .push(finding("viewer-wrote-source", stage, place, Value::Null));
        }
    }
    let mut counts = Map::new();
    for (side, name) in SIDES.iter().enumerate() {
        for (engine, viewer) in ENGINES.iter().enumerate() {
            if let Some(set) = &sets[side][engine] {
                counts.insert(format!("{name}/{viewer}"), set.answers.len().into());
                for problem in answers::verify(fixture, &set.answers) {
                    let place = json!({"side": name, "viewer": viewer});
                    out.findings
                        .push(finding("viewer-expectation", stage, place, problem));
                }
            }
        }
    }
    for (side, name) in SIDES.iter().enumerate() {
        if let [Some(python), Some(native)] = &sets[side] {
            for item in answers::native_differences(python, native, without_ref && side == 0)? {
                out.findings.push(finding(
                    "viewer-differs",
                    stage,
                    json!({"side": name}),
                    item,
                ));
            }
        }
    }
    if without_ref
        && answers::no_folders(sets[0][1].as_ref().and_then(|set| set.answers.get(FOLDERS)))
    {
        let note = json!({"side": "python", "viewer": "native", "url": FOLDERS});
        out.notes.push(finding(
            "note",
            stage,
            json!({"note": "unmigrated-folders"}),
            note,
        ));
    }
    for (engine, viewer) in ENGINES.iter().enumerate() {
        if let (Some(python), Some(rust)) = (&sets[0][engine], &sets[1][engine]) {
            for item in
                answers::copies_differ(engine == 1, [python, rust], windows, without_ref, baselines)
            {
                out.findings.push(finding(
                    "viewer-copies-differ",
                    stage,
                    json!({"viewer": viewer}),
                    item,
                ));
            }
        }
    }
    let note = json!({"fixture": fixture.map(|fixture| fixture.name), "answers": counts});
    out.notes.push(finding(
        "note",
        stage,
        json!({"note": "viewer-answers"}),
        note,
    ));
    Ok(out)
}

/// The outermost text of an error if it is one of this crate's fixed ones.
pub fn safe_reason(error: &anyhow::Error) -> String {
    const KNOWN: [&str; 7] = [
        "the viewer cannot start",
        "the viewer stopped while it started",
        "the viewer did not listen in time",
        "the viewer stopped before the end",
        "the sign-in was refused",
        "the request failed",
        "the clone failed",
    ];
    let text = error.to_string();
    let known = KNOWN.iter().find(|known| text.starts_with(**known));
    known.map_or_else(
        || "another error; see server.log in the work folder".into(),
        |known| (*known).into(),
    )
}
