// SPDX-License-Identifier: GPL-3.0-or-later
//! Start an isolated viewer on a copy of the generated demo and capture its dark UI.

use std::ffi::OsString;
use std::fs;
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::Path;
use std::process::{Child, Command};
use std::thread::sleep;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use rusqlite::{Connection, OpenFlags};
use serde_json::{Map, Value};

use crate::files::{repo_root, walk};
use crate::process::{resolved, wait_for};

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

/// A program that is stopped with its owner, whatever happened before.
struct Viewer(Child);

impl Drop for Viewer {
    fn drop(&mut self) {
        #[cfg(unix)]
        if let (Ok(None), Ok(pid)) = (self.0.try_wait(), libc::pid_t::try_from(self.0.id())) {
            // SAFETY: kill takes two integers, and the child was not reaped yet.
            unsafe { libc::kill(pid, libc::SIGTERM) };
            if matches!(wait_for(&mut self.0, Duration::from_secs(5)), Ok(Some(_))) {
                return;
            }
        }
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn wait_until_ready(viewer: &mut Viewer, port: u16) -> Result<()> {
    let address = (Ipv4Addr::LOCALHOST, port).into();
    for _ in 0..180 {
        if viewer.0.try_wait()?.is_some() {
            bail!("viewer failed to start");
        }
        if TcpStream::connect_timeout(&address, Duration::from_millis(500)).is_ok() {
            return Ok(());
        }
        sleep(Duration::from_millis(250));
    }
    bail!("the viewer did not open its port in time")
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
    let child = command.spawn();
    let mut viewer = Viewer(child.with_context(|| format!("cannot start {}", program.display()))?);
    wait_until_ready(&mut viewer, port)?;

    let optional = |name| std::env::var_os(name).unwrap_or_default();
    let mut node = Command::new("node")
        .arg(repo_root().join("rust/parity/browser/demo.mjs"))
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
        .env("MEDIA", media.to_string())
        .spawn()
        .context("cannot start node")?;
    match wait_for(&mut node, Duration::from_secs(200))? {
        Some(status) if status.success() => Ok(()),
        Some(status) => bail!("the browser checks failed: {status}"),
        None => {
            let _ = node.kill();
            let _ = node.wait();
            bail!("the browser checks did not finish in 200 seconds")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
