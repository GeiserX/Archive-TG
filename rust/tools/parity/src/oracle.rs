// SPDX-License-Identifier: GPL-3.0-or-later
//! The released Python program, for the answers that only it can give.
//!
//! The program is `rust/parity/oracle.py`. It is part of this binary, so an old copy
//! can never answer.

use std::ffi::OsString;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use clap::Args;
use serde_json::{Value, json};
use ta_xtask::process;

use crate::files;

const PROGRAM: &str = include_str!("../../../parity/oracle.py");

/// Where the released Python program and its interpreter are.
#[derive(Args, Clone, Debug)]
pub struct Reference {
    /// Checkout of the released Python version, with its tests and scripts
    #[arg(long, value_name = "DIR")]
    pub reference: PathBuf,
    /// Interpreter with the locked packages of that release [default: its .venv]
    #[arg(long, value_name = "FILE")]
    pub python: Option<PathBuf>,
}

impl Reference {
    /// The same with absolute paths, or why the checkout cannot be used.
    pub fn checked(&self) -> Result<Self> {
        let root = process::canonical(&self.reference)
            .with_context(|| format!("no checkout at {}", self.reference.display()))?;
        if !root.join("telegram_archive/alembic.ini").is_file() {
            bail!("--reference must hold telegram_archive/alembic.ini");
        }
        let python = self
            .python
            .clone()
            .unwrap_or_else(|| root.join(".venv/bin/python"));
        // The interpreter of a virtual environment is a link that must not be followed.
        let python = std::path::absolute(python)?;
        if !files::executable(&python) {
            bail!("{} is not an executable file", python.display());
        }
        Ok(Self {
            reference: root,
            python: Some(python),
        })
    }

    pub fn python(&self) -> &Path {
        self.python.as_deref().expect("a checked reference")
    }

    /// Python in the checkout, with exactly `env`.
    pub fn command<K, V>(&self, args: &[&str], env: impl IntoIterator<Item = (K, V)>) -> Command
    where
        K: AsRef<std::ffi::OsStr>,
        V: AsRef<std::ffi::OsStr>,
    {
        let mut command = Command::new(self.python());
        command
            .args(args)
            .current_dir(&self.reference)
            .env_clear()
            .envs(env);
        command.env("PYTHONPATH", &self.reference);
        command
    }

    /// The command for one answer, and its words without the program text.
    pub fn ask(&self, request: &Value, env: &[(String, OsString)]) -> (Command, Vec<String>) {
        let request = request.to_string();
        let command = self.command(&["-c", PROGRAM, &request], env.iter().map(|(k, v)| (k, v)));
        let python = self.python().display().to_string();
        (
            command,
            vec![python, "-c".into(), "<oracle.py>".into(), request],
        )
    }
}

/// One Python process that answers many requests.
pub struct Oracle {
    child: Child,
    requests: Option<ChildStdin>,
    answers: Option<BufReader<ChildStdout>>,
}

impl Oracle {
    pub fn start(reference: &Reference, env: &[(&str, &Path)]) -> Result<Self> {
        let mut command = reference.command(&["-c", PROGRAM], env.iter().copied());
        command
            .env("PATH", "/usr/bin:/bin")
            .env("PYTHON_DOTENV_DISABLED", "1");
        let pipes = command.stdin(Stdio::piped()).stdout(Stdio::piped());
        let mut child = pipes.spawn().context("cannot start the Python oracle")?;
        Ok(Self {
            requests: child.stdin.take(),
            answers: Some(BufReader::new(child.stdout.take().expect("piped"))),
            child,
        })
    }

    pub fn ask(&mut self, request: &Value) -> Result<Value> {
        let name = &request[0];
        let requests = self.requests.as_mut().expect("open until the end");
        let sent = writeln!(requests, "{request}").and_then(|()| requests.flush());
        sent.with_context(|| format!("the Python oracle stopped before {name}"))?;
        let mut answer = String::new();
        self.answers
            .as_mut()
            .expect("open until the end")
            .read_line(&mut answer)?;
        if answer.is_empty() {
            bail!("the Python oracle failed on {name}; its error is above");
        }
        serde_json::from_str(&answer).with_context(|| format!("bad answer to {name}"))
    }

    pub fn upgrade(&mut self, url: &str, revision: &str) -> Result<()> {
        self.ask(&json!(["upgrade", url, revision])).map(drop)
    }

    /// End the process. One that fails after its last answer fails the comparison too.
    pub fn finish(mut self) -> Result<()> {
        drop(self.requests.take());
        // Drain remaining stdout without joining so a descendant keeping it open cannot extend the wait.
        if let Some(mut answers) = self.answers.take() {
            std::thread::spawn(move || {
                let _ = std::io::copy(&mut answers, &mut std::io::sink());
            });
        }
        match process::wait_for(&mut self.child, Duration::from_secs(60)) {
            Ok(Some(status)) => {
                ensure!(status.success(), "the Python oracle failed: {status}");
                Ok(())
            }
            other => {
                let _ = self.child.kill();
                let _ = self.child.wait();
                other?;
                bail!("the Python oracle did not stop after its last answer");
            }
        }
    }
}

impl Drop for Oracle {
    fn drop(&mut self) {
        drop(self.requests.take());
        drop(self.answers.take());
        if matches!(self.child.try_wait(), Ok(Some(_))) {
            return;
        }
        if !matches!(
            process::wait_for(&mut self.child, Duration::from_secs(2)),
            Ok(Some(_))
        ) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_that_fails_after_its_answers_is_an_error() {
        let finish = |code: u8| {
            let script = format!("read -r line; echo \"$line\"; cat >/dev/null; exit {code}");
            let mut child = Command::new("sh")
                .args(["-c", &script])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            let mut oracle = Oracle {
                requests: child.stdin.take(),
                answers: Some(BufReader::new(child.stdout.take().unwrap())),
                child,
            };
            assert_eq!(oracle.ask(&json!(["version"])).unwrap(), json!(["version"]));
            oracle.finish()
        };
        finish(0).unwrap();
        assert!(finish(37).unwrap_err().to_string().contains("37"));
    }

    #[test]
    fn finish_drains_large_stdout_after_last_answer_and_checks_status() {
        let run = |code: u8| {
            let script = format!(
                "read -r line; echo \"$line\"; head -c 262144 /dev/zero | tr '\\0' 'x'; exit {code}"
            );
            let mut child = Command::new("sh")
                .args(["-c", &script])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            let mut oracle = Oracle {
                requests: child.stdin.take(),
                answers: Some(BufReader::new(child.stdout.take().unwrap())),
                child,
            };
            assert_eq!(oracle.ask(&json!(["version"])).unwrap(), json!(["version"]));
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let _ = tx.send(oracle.finish());
            });
            rx.recv_timeout(Duration::from_secs(5))
                .expect("finish deadlocked on stdout after last answer")
        };
        run(0).unwrap();
        assert!(run(37).unwrap_err().to_string().contains("37"));
    }

    #[test]
    fn drop_kills_a_hung_oracle_within_a_bounded_wait() {
        let mut child = Command::new("sh")
            .args(["-c", "read -r line; echo \"$line\"; sleep 8"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut oracle = Oracle {
            requests: child.stdin.take(),
            answers: Some(BufReader::new(child.stdout.take().unwrap())),
            child,
        };
        assert_eq!(oracle.ask(&json!(["version"])).unwrap(), json!(["version"]));
        let started = std::time::Instant::now();
        drop(oracle);
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "drop waited {:?} instead of killing the hung oracle",
            started.elapsed()
        );
    }

    #[test]
    fn finish_does_not_wait_for_a_descendant_holding_stdout_open() {
        let mut child = Command::new("sh")
            .args(["-c", "read -r line; echo \"$line\"; sleep 4 & exit 0"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut oracle = Oracle {
            requests: child.stdin.take(),
            answers: Some(BufReader::new(child.stdout.take().unwrap())),
            child,
        };
        assert_eq!(oracle.ask(&json!(["version"])).unwrap(), json!(["version"]));
        let started = std::time::Instant::now();
        oracle.finish().unwrap();
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "finish waited {:?} for a descendant holding stdout open",
            started.elapsed()
        );
    }
}
