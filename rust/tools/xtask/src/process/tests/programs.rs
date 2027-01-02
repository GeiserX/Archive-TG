// SPDX-License-Identifier: GPL-3.0-or-later
//! The stand-in programs of the process and browser tests.

use std::ffi::OsStr;
use std::fs;
use std::process::Command;

use tempfile::TempDir;

use crate::process::python;

/// The program ignores SIGTERM, so only escalation, the process group or the job object can
/// stop it once its launcher has gone.
pub const PROGRAM: &str = r#"
import signal, sys, time
signal.signal(signal.SIGTERM, signal.SIG_IGN)
with open(sys.argv[1], "w") as f:
    f.write("up")
time.sleep(120)
"#;

/// Python with these arguments, away from the settings and packages of this host.
pub fn python_with<S: AsRef<OsStr>>(args: impl IntoIterator<Item = S>) -> Command {
    let mut command = Command::new(python().expect("Python 3"));
    command.args(args);
    command
}

pub fn folder(files: &[(&str, &str)]) -> TempDir {
    let folder = tempfile::tempdir().expect("a temporary folder");
    for (name, text) in files {
        fs::write(folder.path().join(name), text).expect("a file");
    }
    folder
}
