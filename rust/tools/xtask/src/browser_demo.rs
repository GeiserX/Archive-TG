// SPDX-License-Identifier: GPL-3.0-or-later
//! Start an isolated viewer on a copy of the generated demo and capture its dark UI.

use std::ffi::OsString;
use std::fs;
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::Path;
use std::process::Command;
use std::thread::sleep;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use rusqlite::{Connection, OpenFlags};
use serde_json::{Map, Value};

use crate::files::{repo_root, walk};
use crate::process::{ProcessTree, clean_up_on_interrupt, resolved, wait_for};

/// Copy a folder, with the files that its links point to.
fn copy_tree(from: &Path, to: &Path) -> Result<()> {
    fs::create_dir_all(to)?;
    for relative in walk(from)? {
        let (source, target) = (from.join(&relative), to.join(&relative));
        if !source.is_dir() {
            fs::create_dir_all(target.parent().context("a path below the folder")?)?;
            fs::copy(&source, &target)
                .with_context(|| format!("cannot copy {}", source.display()))?;
        } else if source.is_symlink() {
            copy_tree(&source, &target)?;
        } else {
            fs::create_dir_all(&target)?;
        }
    }
    Ok(())
}

/// The address of the first downloaded video and voice message.
fn media_urls(database: &Path) -> Result<Value> {
    let db = Connection::open_with_flags(database, OpenFlags::SQLITE_OPEN_READ_WRITE)
        .with_context(|| format!("cannot open {}", database.display()))?;
    let mut urls = Map::new();
    for (kind, tag) in [("video", "video"), ("voice", "audio")] {
        let (chat, message): (String, i64) = db
            .query_row(
                "SELECT c.ref, m.message_id FROM media m \
                 JOIN chats c ON (m.account_id,m.chat_id)=(c.account_id,c.id) \
                 WHERE m.type=? AND m.downloaded=1 ORDER BY m.message_id LIMIT 1",
                [kind],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .with_context(|| format!("the demo has no downloaded {kind}"))?;
        urls.insert(tag.into(), format!("/media/{chat}/{message}_{kind}").into());
    }
    Ok(urls.into())
}

/// Start the viewer and wait for its port. An error also stops its process tree.
fn start_viewer(command: &mut Command, port: u16, limit: Duration) -> Result<ProcessTree> {
    let mut viewer = ProcessTree::spawn(command)?;
    let address = (Ipv4Addr::LOCALHOST, port).into();
    let deadline = Instant::now() + limit;
    while Instant::now() < deadline {
        if viewer.process.try_wait()?.is_some() {
            bail!("viewer failed to start");
        }
        if TcpStream::connect_timeout(&address, Duration::from_millis(500)).is_ok() {
            return Ok(viewer);
        }
        sleep(Duration::from_millis(250));
    }
    bail!("the viewer did not open its port in time")
}

/// Run the browser checks, then stop their process group, whatever the result.
/// Playwright starts each browser in a group of its own and closes it on SIGTERM.
fn run_checks(command: &mut Command, limit: Duration) -> Result<()> {
    let mut checks = ProcessTree::spawn(command)?;
    let ended = wait_for(&mut checks.process, limit);
    let stopped = checks.stop();
    checks.close()?;
    match ended? {
        Some(status) if status.success() => stopped,
        Some(status) => bail!("the browser checks failed: {status}"),
        None => bail!(
            "the browser checks did not finish in {} seconds",
            limit.as_secs()
        ),
    }
}

pub fn main(demo: &Path, screenshots: &Path, viewer: &[OsString]) -> Result<()> {
    let (program, args) = viewer.split_first().context("no viewer given")?;
    clean_up_on_interrupt();
    fs::create_dir_all(screenshots)?;
    let screenshots = resolved(screenshots);
    let folder = tempfile::tempdir()?;
    let home = folder.path();
    let data = home.join("backups");
    copy_tree(&demo.join("backups"), &data)?;
    let database = data.join("telegram_backup.db");
    let media = media_urls(&database)?;
    let port = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?
        .local_addr()?
        .port();
    let mut secret = [0; 24];
    getrandom::fill(&mut secret).map_err(|error| anyhow::anyhow!("no random bytes: {error}"))?;
    let password: String = secret.iter().map(|byte| format!("{byte:02x}")).collect();
    let username = "demo-admin";
    let path = std::env::var_os("PATH").context("PATH is not set")?;

    let mut command = Command::new(program);
    command
        .args(args)
        .env_clear()
        .env("HOME", home)
        .env("PATH", &path)
        .env("BACKUP_PATH", &data)
        .env("DATABASE_PATH", &database)
        .env("SESSION_DIR", home.join("sessions"))
        .env("VIEWER_USERNAME", username)
        .env("VIEWER_PASSWORD", &password)
        .env("VIEWER_HOST", "127.0.0.1")
        .env("VIEWER_PORT", port.to_string())
        .env("VIEWER_DEFAULT_THEME", "night")
        .env("PUSH_NOTIFICATIONS", "off")
        .env("TZ", "UTC")
        .env("PYTHON_DOTENV_DISABLED", "1");
    let mut viewer = start_viewer(&mut command, port, Duration::from_secs(90))?;

    let optional = |name| std::env::var_os(name).unwrap_or_default();
    let mut node = Command::new("node");
    node.arg(repo_root().join("rust/parity/browser/demo.mjs"))
        .env_clear()
        .env("PATH", &path)
        .env("HOME", home)
        .env("CHROME_CHANNEL", optional("CHROME_CHANNEL"))
        .env(
            "PLAYWRIGHT_BROWSERS_PATH",
            optional("PLAYWRIGHT_BROWSERS_PATH"),
        )
        .env("BASE", format!("http://127.0.0.1:{port}"))
        .env("USERNAME", username)
        .env("PASSWORD", &password)
        .env("OUTPUT", &screenshots)
        .env("MEDIA", media.to_string());
    let checked = run_checks(&mut node, Duration::from_secs(200));
    let stopped = viewer.stop();
    viewer.close()?;
    checked.and(stopped)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::process::assert_none_running;
    use crate::programs::{PROGRAM, folder, python_with};

    /// Starts PROGRAM twice and waits until both run.
    /// Then it ends with the status it was given, or never.
    const PARENT: &str = r#"
import os, subprocess, sys, time
here = os.path.dirname(os.path.abspath(__file__))
ready = [os.path.join(here, "ready-1"), os.path.join(here, "ready-2")]
for path in ready:
    subprocess.Popen([sys.executable, "-S", os.path.join(here, "program.py"), path])
while not all(os.path.exists(path) for path in ready):
    time.sleep(0.05)
if sys.argv[1] == "hang":
    time.sleep(120)
sys.exit(int(sys.argv[1]))
"#;

    /// Run `start` on a parent of two programs that ignore SIGTERM, and require `message`
    /// and no program after it. The limit is long enough for both to start.
    fn leaves_nothing(end: &str, message: &str, start: impl FnOnce(&mut Command) -> Result<()>) {
        let tmp = folder(&[("program.py", PROGRAM), ("parent.py", PARENT)]);
        let parent = tmp.path().join("parent.py");
        let mut command = python_with(["-S".as_ref(), parent.as_os_str(), end.as_ref()]);
        let result = start(&mut command);
        for name in ["ready-1", "ready-2"] {
            assert!(tmp.path().join(name).exists(), "{name}: never started");
        }
        assert_none_running(tmp.path(), Duration::ZERO).unwrap();
        let shown = result.map_or_else(|error| format!("{error:#}"), |()| "passed".into());
        assert!(shown.contains(message), "{shown:?} is not {message:?}");
    }

    const LIMIT: Duration = Duration::from_secs(10);

    #[test]
    fn checks_that_hang_leave_no_program() {
        let message = "did not finish in 10 seconds";
        leaves_nothing("hang", message, |command| run_checks(command, LIMIT));
    }

    #[test]
    fn checks_that_fail_or_pass_early_leave_no_program() {
        for (end, message) in [("3", "the browser checks failed"), ("0", "passed")] {
            leaves_nothing(end, message, |command| {
                run_checks(command, Duration::from_secs(60))
            });
        }
    }

    #[test]
    fn a_viewer_that_hangs_or_fails_leaves_no_program() {
        for (end, limit, message) in [
            ("hang", LIMIT, "did not open its port in time"),
            ("3", Duration::from_secs(60), "viewer failed to start"),
        ] {
            leaves_nothing(end, message, |command| {
                // Port 0 can never be bound by another test, so connect_timeout always refuses it.
                start_viewer(command, 0, limit).map(drop)
            });
        }
    }

    #[test]
    fn media_addresses_name_the_first_downloaded_files() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("telegram_backup.db");
        let db = Connection::open(&path).unwrap();
        db.execute_batch(
            "CREATE TABLE chats(account_id INTEGER, id INTEGER, ref TEXT);
             CREATE TABLE media(account_id INTEGER, chat_id INTEGER, message_id INTEGER,
                                type TEXT, downloaded INTEGER);
             INSERT INTO chats VALUES (1, 7, 'one'), (2, 7, 'two');
             INSERT INTO media VALUES (1, 7, 3, 'video', 0), (2, 7, 5, 'video', 1),
                                      (1, 7, 9, 'video', 1);",
        )
        .unwrap();
        let error = format!("{:#}", media_urls(&path).unwrap_err());
        assert!(error.contains("no downloaded voice"), "{error}");
        db.execute("INSERT INTO media VALUES (1, 7, 4, 'voice', 1)", [])
            .unwrap();
        assert_eq!(
            media_urls(&path).unwrap().to_string(),
            r#"{"video":"/media/two/5_video","audio":"/media/one/4_voice"}"#
        );
    }

    #[test]
    fn the_copy_holds_every_file() {
        let folder = tempfile::tempdir().unwrap();
        let (from, to) = (folder.path().join("a"), folder.path().join("b"));
        fs::create_dir_all(from.join("media/empty")).unwrap();
        fs::write(from.join("media/x.jpg"), "x").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(from.join("media"), from.join("link")).unwrap();
        copy_tree(&from, &to).unwrap();
        assert_eq!(fs::read(to.join("media/x.jpg")).unwrap(), b"x");
        assert!(to.join("media/empty").is_dir());
        #[cfg(unix)]
        assert!(to.join("link/x.jpg").is_file() && !to.join("link").is_symlink());
    }
}
