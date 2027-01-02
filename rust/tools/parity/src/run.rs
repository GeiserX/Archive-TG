// SPDX-License-Identifier: GPL-3.0-or-later
//! Run programs with a time limit and keep what they printed, also when they are stopped.

use std::fmt;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow, bail};
use serde_json::{Value, json};
use ta_xtask::process::{code, interrupted, wait_for};

use crate::time::{Stamp, Window};

/// How much of one value a finding shows.
pub const CLIP: usize = 300;

/// A migration or a helper failed. The comparison reports it as a finding.
#[derive(Debug)]
pub struct StepFailed(pub String);

impl fmt::Display for StepFailed {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for StepFailed {}

/// Split a failed step, which is a finding, from any other error, which ends the run.
pub fn step<T>(result: Result<T>) -> Result<Result<T, String>> {
    match result {
        Ok(value) => Ok(Ok(value)),
        Err(error) if error.is::<StepFailed>() => Ok(Err(error.to_string())),
        Err(error) => Err(error),
    }
}

pub fn clip(text: &str) -> String {
    let long = text.chars().count();
    if long <= CLIP {
        return text.to_owned();
    }
    let start: String = text.chars().take(CLIP).collect();
    format!("{start}...(+{} chars)", long - CLIP)
}

/// The last `size` characters.
pub fn tail(text: &str, size: usize) -> &str {
    let from = text.char_indices().rev().nth(size.saturating_sub(1));
    from.map_or(text, |(index, _)| &text[index..])
}

pub struct Ran {
    /// The exit status, negative for a signal. `None` if the time limit stopped the program.
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub seconds: f64,
}

/// Run a program to its end or to the time limit.
pub fn run(command: &mut Command, stdin: Stdio, limit: Duration) -> Result<Ran> {
    let name = command.get_program().to_string_lossy().into_owned();
    let start = Instant::now();
    let pipes = command
        .stdin(stdin)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = pipes
        .spawn()
        .map_err(|error| anyhow!("cannot start {name}: {error}"))?;
    let (done, finished) = mpsc::channel();
    let read = |mut stream: Box<dyn Read + Send>| {
        let (data, done) = (Arc::new(Mutex::new(Vec::new())), done.clone());
        let kept = Arc::clone(&data);
        thread::spawn(move || {
            let mut block = [0; 1 << 16];
            while let Ok(size @ 1..) = stream.read(&mut block) {
                kept.lock()
                    .expect("no reader panics")
                    .extend(&block[..size]);
            }
            let _ = done.send(());
        });
        data
    };
    let stdout = read(Box::new(child.stdout.take().expect("piped")));
    let stderr = read(Box::new(child.stderr.take().expect("piped")));
    let left = || limit.saturating_sub(start.elapsed());
    let closed = (0..2)
        .take_while(|_| finished.recv_timeout(left()).is_ok())
        .count();
    let status = if closed == 2 {
        wait_for(&mut child, left())?
    } else {
        None
    };
    if status.is_none() {
        let _ = child.kill();
        let _ = child.wait();
        // What the program wrote before it was stopped is still on its way.
        let stop = Instant::now() + Duration::from_secs(5);
        for _ in closed..2 {
            let _ = finished.recv_timeout(stop.saturating_duration_since(Instant::now()));
        }
    }
    if interrupted() {
        bail!("interrupted");
    }
    let text = |data: Arc<Mutex<Vec<u8>>>| {
        String::from_utf8_lossy(&data.lock().expect("no reader panics")).into_owned()
    };
    Ok(Ran {
        code: status.map(code),
        stdout: text(stdout),
        stderr: text(stderr),
        seconds: start.elapsed().as_secs_f64(),
    })
}

/// Runs the steps of one comparison and keeps a record of each.
pub struct Runner {
    pub timeout: Duration,
    pub steps: Vec<Value>,
}

impl Runner {
    pub fn new(timeout: Duration) -> Self {
        Self {
            timeout,
            steps: Vec::new(),
        }
    }

    /// Run a step that must succeed. `shown` are its words for the record.
    pub fn step(
        &mut self,
        label: &str,
        command: &mut Command,
        shown: &[String],
    ) -> Result<(Window, String)> {
        let cwd = command.get_current_dir().map(Path::to_path_buf);
        let start = Stamp::now();
        let ran = run(command, Stdio::null(), self.timeout)?;
        let end = Stamp::now();
        self.steps.push(json!({
            "label": label,
            "argv": shown,
            "cwd": cwd,
            "returncode": ran.code,
            "seconds": ran.seconds,
            "stdout": tail(&ran.stdout, 2000),
            "stderr": tail(&ran.stderr, 4000),
        }));
        match ran.code {
            Some(0) => Ok((Window { start, end }, ran.stdout)),
            Some(code) => {
                let said = tail(ran.stderr.trim(), CLIP);
                Err(StepFailed(format!("{label}: exit {code}: {said}")).into())
            }
            None => {
                let limit = self.timeout.as_secs_f64();
                Err(StepFailed(format!("{label}: timed out after {limit} s")).into())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shell(script: &str) -> Command {
        let mut command = Command::new("sh");
        command.args(["-c", script]);
        command
    }

    #[test]
    fn a_step_fails_on_its_exit_status_and_on_its_time_limit() {
        let mut runner = Runner::new(Duration::from_millis(300));
        let (window, said) = runner.step("good", &mut shell("echo yes"), &[]).unwrap();
        assert_eq!(said, "yes\n");
        assert!(window.start <= window.end);
        let bad = step(runner.step("bad", &mut shell("echo why >&2; exit 3"), &[])).unwrap();
        assert_eq!(bad.unwrap_err(), "bad: exit 3: why");
        let slow = step(runner.step("slow", &mut shell("echo begun; exec sleep 60"), &[])).unwrap();
        assert_eq!(slow.unwrap_err(), "slow: timed out after 0.3 s");
        assert_eq!(runner.steps[2]["returncode"], Value::Null);
        assert_eq!(runner.steps[2]["stdout"], "begun\n");
        let killed = step(runner.step("killed", &mut shell("kill -9 $$"), &[])).unwrap();
        assert_eq!(killed.unwrap_err(), "killed: exit -9: ");
        // A program that does not exist is a broken setup, not a finding.
        assert!(step(runner.step("none", &mut Command::new("/nonexistent/x"), &[])).is_err());
    }

    #[test]
    fn a_stopped_program_keeps_what_both_streams_still_held() {
        // Standard output ends with the program. Its child writes to standard error after that.
        let script = "(sleep 1; echo late >&2) >/dev/null & echo begun; exec sleep 60";
        let ran = run(
            &mut shell(script),
            Stdio::null(),
            Duration::from_millis(300),
        )
        .unwrap();
        assert_eq!(ran.code, None);
        assert_eq!(
            (ran.stdout.as_str(), ran.stderr.as_str()),
            ("begun\n", "late\n")
        );
    }

    #[test]
    fn long_text_is_cut_by_characters() {
        assert_eq!(clip(&"é".repeat(CLIP)), "é".repeat(CLIP));
        assert_eq!(
            clip(&"é".repeat(CLIP + 2)),
            "é".repeat(CLIP) + "...(+2 chars)"
        );
        assert_eq!(tail("aéb", 2), "éb");
        assert_eq!(tail("ab", 5), "ab");
    }
}
