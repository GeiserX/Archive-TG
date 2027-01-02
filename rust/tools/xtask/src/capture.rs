// SPDX-License-Identifier: GPL-3.0-or-later
//! Run a child with a deadline and drain both output streams concurrently.

use std::io::Read;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};

use crate::files;

pub fn shown(command: &Command) -> String {
    let words = std::iter::once(command.get_program()).chain(command.get_args());
    let words: Vec<_> = words.map(|word| word.to_string_lossy()).collect();
    words.join(" ")
}

/// The exit status as a number, negative for the signal that ended the program.
pub fn code(status: ExitStatus) -> i32 {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(signal) = status.signal() {
            return -signal;
        }
    }
    status.code().unwrap_or(-1)
}

/// Wait up to `limit`; `None` if the program still runs then.
pub fn wait_for(child: &mut Child, limit: Duration) -> Result<Option<ExitStatus>> {
    let deadline = Instant::now() + limit;
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(Some(status));
        }
        if Instant::now() >= deadline {
            return Ok(None);
        }
        thread::sleep(Duration::from_millis(20));
    }
}

pub struct Output {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

/// Run a program to its end and keep what it printed.
pub fn capture(command: &mut Command, limit: Duration) -> Result<Output> {
    let shown = shown(command);
    let deadline = Instant::now() + limit;
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command
        .spawn()
        .with_context(|| format!("cannot start {shown}"))?;
    let (send, receive) = mpsc::channel();
    let streams: [Box<dyn Read + Send>; 2] = [
        Box::new(child.stdout.take().expect("piped")),
        Box::new(child.stderr.take().expect("piped")),
    ];
    for (index, mut stream) in streams.into_iter().enumerate() {
        let send = send.clone();
        thread::spawn(move || {
            let mut data = Vec::new();
            let _ = stream.read_to_end(&mut data);
            let _ = send.send((index, files::lf(&String::from_utf8_lossy(&data))));
        });
    }
    let mut text = [String::new(), String::new()];
    let mut finished = true;
    for _ in 0..text.len() {
        match receive.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok((index, data)) => text[index] = data,
            Err(_) => finished = false,
        }
    }
    let left = deadline.saturating_duration_since(Instant::now());
    let status = if finished {
        wait_for(&mut child, left)?
    } else {
        None
    };
    let Some(status) = status else {
        let _ = child.kill();
        let _ = child.wait();
        bail!("{shown} did not finish in {} seconds", limit.as_secs());
    };
    let [stdout, stderr] = text;
    Ok(Output {
        code: code(status),
        stdout,
        stderr,
    })
}
