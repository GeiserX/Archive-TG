// SPDX-License-Identifier: GPL-3.0-or-later
//! Ctrl+C must stop what a command has started and remove its temporary folder.
#![cfg(unix)]

use std::fs;
use std::path::Path;
use std::process::{Child, Command};
use std::thread::sleep;
use std::time::{Duration, Instant};

/// Stands in for a viewer that is still starting: it never opens its port. It starts a second
/// program, and then writes both process ids.
const VIEWER: &str = r#"
import os, pathlib, subprocess, sys, time
if len(sys.argv) > 1:
    child = subprocess.Popen([sys.executable, __file__])
    ready = pathlib.Path(sys.argv[1])
    ready.with_suffix(".new").write_text(f"{os.getpid()} {child.pid}")
    ready.with_suffix(".new").rename(ready)
time.sleep(120)
"#;

/// Kills the command if the test fails, so that it does not run on.
struct Started(Child);

impl Drop for Started {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Whether the process runs. One that has ended but was not collected yet does not.
fn running(pid: &str) -> bool {
    let output = Command::new("ps").args(["-o", "stat=", "-p", pid]).output();
    let state = String::from_utf8(output.expect("ps runs").stdout).unwrap();
    !state.trim().is_empty() && !state.trim().starts_with('Z')
}

/// Poll `done` for up to 30 seconds.
fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !done() {
        assert!(Instant::now() < deadline, "{what}");
        sleep(Duration::from_millis(50));
    }
}

fn demo(folder: &Path) {
    fs::create_dir_all(folder.join("backups")).unwrap();
    let db = rusqlite::Connection::open(folder.join("backups/telegram_backup.db")).unwrap();
    db.execute_batch(
        "CREATE TABLE chats (account_id, id, ref);
         CREATE TABLE media (account_id, chat_id, message_id, type, downloaded);
         INSERT INTO chats VALUES (1, 2, 'chat');
         INSERT INTO media VALUES (1, 2, 3, 'video', 1), (1, 2, 4, 'voice', 1);",
    )
    .unwrap();
}

#[test]
fn ctrl_c_stops_the_viewer_and_removes_the_temporary_folder() {
    let folder = tempfile::tempdir().unwrap();
    let path = |name: &str| folder.path().join(name);
    demo(&path("demo"));
    fs::write(path("viewer.py"), VIEWER).unwrap();
    fs::create_dir(path("tmp")).unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_ta-xtask"));
    command
        .arg("browser-demo")
        .args([path("demo"), path("screenshots")])
        .arg("python3")
        .args([path("viewer.py"), path("ready")])
        .env("TMPDIR", path("tmp"));
    let mut started = Started(command.spawn().unwrap());
    wait_until("the viewer never started", || path("ready").exists());
    assert_eq!(fs::read_dir(path("tmp")).unwrap().count(), 1);
    let pids = fs::read_to_string(path("ready")).unwrap();
    assert!(pids.split(' ').all(running), "{pids}");

    let pid = started.0.id().cast_signed();
    // SAFETY: kill takes two integers, and the command was not collected yet.
    assert_eq!(unsafe { libc::kill(pid, libc::SIGINT) }, 0);
    let mut status = None;
    wait_until("the command did not end", || {
        status = started.0.try_wait().unwrap();
        status.is_some()
    });
    assert_eq!(status.unwrap().code(), Some(130));
    wait_until("a program is still running", || {
        !pids.split(' ').any(running)
    });
    assert_eq!(fs::read_dir(path("tmp")).unwrap().count(), 0);
}
