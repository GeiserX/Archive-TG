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
use crate::process::{ProcessTree, random_hex, resolved, wait_for};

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

/// Start the viewer and wait for its port. After an error nothing that it started is left.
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

/// Run the browser checks, then stop them and every browser, whatever the result.
/// `folder` takes their temporary files, such as the profile of a browser.
fn run_checks(command: &mut Command, folder: &Path, limit: Duration) -> Result<()> {
    command.env("TMPDIR", folder);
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
    let password = random_hex(24)?;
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
    // A short path: a browser puts a socket in there, and the address of one is limited.
    let browsers = if cfg!(unix) {
        tempfile::tempdir_in("/tmp")?
    } else {
        tempfile::tempdir()?
    };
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
    let checked = run_checks(&mut node, browsers.path(), Duration::from_secs(200));
    let stopped = viewer.stop();
    viewer.close()?;
    checked.and(stopped)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::process::tests::{PROGRAM, folder, python_with, wait_until_ready};
    use crate::process::{assert_none_running, running_from};

    /// Starts PROGRAM twice, once in a session of its own like a browser, and waits for both.
    /// Then it ends with the status it was given, or never.
    const PARENT: &str = r#"
import pathlib, subprocess, sys, time
here = pathlib.Path(__file__).parent
ready = [here / "ready-group", here / "ready-session"]
for path in ready:
    alone = path == ready[1] and sys.argv[1] != "group"
    subprocess.Popen([sys.executable, here / "program.py", path], start_new_session=alone)
while not all(path.exists() for path in ready):
    time.sleep(0.05)
if sys.argv[2] == "hang":
    time.sleep(120)
sys.exit(int(sys.argv[2]))
"#;

    fn free_port() -> u16 {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        listener.local_addr().unwrap().port()
    }

    /// Run `start` on a parent of two programs that ignore SIGTERM, and require `message`
    /// and no program after it. The limit is long enough for both to start.
    fn leaves_nothing(
        children: &str,
        end: &str,
        message: &str,
        start: impl FnOnce(&mut Command, &Path) -> Result<()>,
    ) {
        let tmp = folder(&[("program.py", PROGRAM), ("parent.py", PARENT)]);
        let parent = tmp.path().join("parent.py");
        let mut command = python_with([parent.as_os_str(), children.as_ref(), end.as_ref()]);
        let result = start(&mut command, tmp.path());
        for name in ["ready-group", "ready-session"] {
            assert!(tmp.path().join(name).exists(), "{name}: never started");
        }
        assert_none_running(tmp.path(), Duration::ZERO).unwrap();
        let shown = result.map_or_else(|error| format!("{error:#}"), |()| "passed".into());
        assert!(shown.contains(message), "{shown:?} is not {message:?}");
    }

    const LIMIT: Duration = Duration::from_secs(10);

    #[test]
    fn checks_that_hang_leave_no_browser() {
        let message = "did not finish in 10 seconds";
        leaves_nothing("session", "hang", message, |command, folder| {
            run_checks(command, folder, LIMIT)
        });
    }

    #[test]
    fn checks_that_fail_or_pass_early_leave_no_browser() {
        for (end, message) in [("3", "the browser checks failed"), ("0", "passed")] {
            leaves_nothing("session", end, message, |command, folder| {
                run_checks(command, folder, Duration::from_secs(60))
            });
        }
    }

    /// Another program may name the same folder: it is not ours, so it must keep running.
    #[test]
    fn checks_leave_a_program_alone_that_only_names_their_folder() {
        let tmp = folder(&[("program.py", PROGRAM), ("parent.py", PARENT)]);
        let args = ["program.py", "ready-other"].map(|name| tmp.path().join(name));
        let mut other = ProcessTree::spawn(&mut python_with(&args)).unwrap();
        wait_until_ready(&args[1], &mut other.process);
        let before = running_from(tmp.path()).unwrap();
        assert!(!before.is_empty(), "the other program names the folder");
        let parent = tmp.path().join("parent.py");
        let mut command = python_with([parent.as_os_str(), "session".as_ref(), "0".as_ref()]);
        run_checks(&mut command, tmp.path(), Duration::from_secs(60)).unwrap();
        assert!(tmp.path().join("ready-session").exists(), "never started");
        assert_eq!(running_from(tmp.path()).unwrap(), before);
        other.stop().unwrap();
    }

    #[test]
    fn a_viewer_that_hangs_or_fails_leaves_no_program() {
        for (end, limit, message) in [
            ("hang", LIMIT, "did not open its port in time"),
            ("3", Duration::from_secs(60), "viewer failed to start"),
        ] {
            leaves_nothing("group", end, message, |command, _| {
                start_viewer(command, free_port(), limit).map(drop)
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
