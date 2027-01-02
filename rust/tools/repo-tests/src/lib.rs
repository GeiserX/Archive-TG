// SPDX-License-Identifier: GPL-3.0-or-later
//! Shared fixtures for checks that run against the checkout.

use std::fs;
use std::io::{self, Read, Seek};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{Duration, Instant};

use regex::Regex;
use serde_json::Value;
pub use ta_xtask::files::{self, repo_root};

#[track_caller]
pub fn read(name: impl AsRef<Path>) -> String {
    let path = repo_root().join(name);
    let text = files::read_text(&path).unwrap();
    assert!(!text.trim().is_empty(), "empty file {}", path.display());
    text
}

pub fn yaml(text: &str) -> Value {
    let mut value: yaml_serde::Value = yaml_serde::from_str(text).unwrap();
    // A merged anchor can itself merge another map (viewer-defaults uses database).
    fn merge(node: &mut yaml_serde::Value) {
        match node {
            yaml_serde::Value::Mapping(map) => {
                for child in map.values_mut() {
                    merge(child);
                }
                if map.contains_key("<<") {
                    node.apply_merge().unwrap();
                }
            }
            yaml_serde::Value::Sequence(seq) => {
                for child in seq {
                    merge(child)
                }
            }
            _ => {}
        }
    }
    merge(&mut value);
    serde_json::to_value(value).unwrap()
}

pub fn workflow(name: &str) -> String {
    read(format!(".github/workflows/{name}.yml"))
}

pub fn workflows(dir: &Path) -> Vec<PathBuf> {
    let mut paths: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|p| matches!(p.extension().and_then(|s| s.to_str()), Some("yml" | "yaml")))
        .collect();
    paths.sort();
    assert!(!paths.is_empty(), "no workflows in {}", dir.display());
    paths
}

pub fn tracked(pattern: &str) -> Vec<String> {
    let output = success(
        Command::new("git")
            .current_dir(repo_root())
            .args(["ls-files", "-z", "--", pattern]),
    );
    let names: Vec<_> = String::from_utf8(output.stdout)
        .unwrap()
        .split_terminator('\0')
        .map(str::to_owned)
        .collect();
    assert!(!names.is_empty(), "no tracked {pattern}");
    names
}

#[track_caller]
pub fn re(pattern: &str) -> Regex {
    Regex::new(pattern).unwrap()
}

#[track_caller]
pub fn matches(pattern: &str, text: &str) -> Vec<String> {
    let found: Vec<_> = re(pattern)
        .captures_iter(text)
        .map(|c| c[1].to_owned())
        .collect();
    assert!(!found.is_empty(), "no matches for {pattern}");
    found
}

#[track_caller]
pub fn one(pattern: &str, text: &str) -> String {
    let mut found = matches(pattern, text);
    assert_eq!(found.len(), 1, "{pattern}: {found:?}");
    found.pop().unwrap()
}

#[track_caller]
pub fn after<'a>(text: &'a str, marker: &str) -> &'a str {
    text.split_once(marker)
        .unwrap_or_else(|| panic!("missing {marker:?}"))
        .1
}

#[track_caller]
pub fn between<'a>(text: &'a str, start: &str, end: &str) -> &'a str {
    after(text, start)
        .split_once(end)
        .unwrap_or_else(|| panic!("missing {end:?} after {start:?}"))
        .0
}

#[track_caller]
pub fn section<'a>(text: &'a str, heading: &str) -> &'a str {
    let level = heading.split_whitespace().next().unwrap();
    let rest = after(text, &format!("\n{heading}\n"));
    rest.split(&format!("\n{level} ")).next().unwrap()
}

#[track_caller]
pub fn row<'a>(text: &'a str, prefix: &str) -> &'a str {
    text.lines()
        .find(|line| line.starts_with(prefix))
        .unwrap_or_else(|| panic!("missing row {prefix:?}"))
}

#[track_caller]
pub fn contains(text: &str, expected: &[&str]) {
    for item in expected {
        assert!(text.contains(item), "missing {item:?}")
    }
}

#[track_caller]
pub fn excludes(text: &str, unexpected: &[&str]) {
    for item in unexpected {
        assert!(!text.contains(item), "unexpected {item:?}")
    }
}

#[track_caller]
pub fn either(text: &str, a: &str, b: &str) {
    assert!(
        text.contains(a) || text.contains(b),
        "missing {a:?} or {b:?}"
    )
}

#[track_caller]
pub fn before(text: &str, first: &str, second: &str) {
    assert!(
        text.find(first).unwrap() < text.find(second).unwrap(),
        "{first:?} must precede {second:?}"
    )
}

#[track_caller]
pub fn success(command: &mut Command) -> Output {
    let output = command
        .output()
        .unwrap_or_else(|e| panic!("cannot run {command:?}: {e}"));
    assert!(output.status.success(), "{command:?}: {output:?}");
    output
}

/// Keep the caller's stdin (a terminal or a file). Capture to files so neither
/// a full pipe nor a descendant holding a pipe open can defeat the deadline.
pub fn output_with_timeout(command: &mut Command, limit: Duration) -> io::Result<Output> {
    fn contents(mut file: fs::File) -> io::Result<Vec<u8>> {
        file.rewind()?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        Ok(bytes)
    }

    let stdout = tempfile::tempfile()?;
    let stderr = tempfile::tempfile()?;
    command
        .stdout(stdout.try_clone()?)
        .stderr(stderr.try_clone()?);
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(command, 0);
    let mut child = command.spawn()?;
    let deadline = Instant::now() + limit;
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(Output {
                status,
                stdout: contents(stdout)?,
                stderr: contents(stderr)?,
            });
        }
        if Instant::now() >= deadline {
            // SAFETY: the unreaped child leads the private group created above.
            #[cfg(unix)]
            if unsafe { libc::killpg(child.id() as libc::pid_t, libc::SIGKILL) } == -1 {
                child.kill()?;
            }
            #[cfg(not(unix))]
            child.kill()?;
            child.wait()?;
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                format!("{command:?} exceeded {limit:?}"),
            ));
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn a_stalled_command_times_out() {
    let error = output_with_timeout(
        Command::new("sh").args(["-c", "exec sleep 10"]),
        Duration::from_millis(50),
    )
    .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::TimedOut);
}

pub fn stub(dir: &Path, name: &str, body: &str) {
    let path = dir.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    // Only the child opens the executable for writing. Another test forking at
    // the same time cannot inherit the writer and cause ETXTBSY on exec.
    success(
        Command::new("/bin/sh")
            .args([
                "-ec",
                r#"printf '%s\n' '#!/bin/sh' "$2" > "$1"; chmod 755 "$1""#,
                "stub",
            ])
            .arg(path)
            .arg(body),
    );
}

pub fn isolated(program: &str, dir: &Path) -> Command {
    let path = std::env::var_os("PATH").unwrap();
    let mut cmd = Command::new(program);
    cmd.current_dir(dir).env_clear().env(
        "PATH",
        std::env::join_paths(std::iter::once(dir.to_owned()).chain(std::env::split_paths(&path)))
            .unwrap(),
    );
    cmd
}

/// Each row is a separate test so a failure cannot mask the other inputs.
#[macro_export]
macro_rules! cases {
    ($check:ident, $($case:ident ($($arg:expr),* $(,)?)),+ $(,)?) => {
        mod $check {
            use super::*;

            $(
                #[test]
                fn $case() {
                    super::$check($($arg),*);
                }
            )+
        }
    };
}

pub const BACKUP: &str = "telegram-backup";
pub const VIEWER: &str = "telegram-viewer";

/// Render only the synthetic project, with no settings from the caller's shell.
#[derive(Default)]
pub struct Project<'a> {
    pub dotenv: &'a str,
    pub telegram: &'a str,
    pub alternate: Option<&'a str>,
    pub shell: std::collections::BTreeMap<String, String>,
    pub compose: Option<&'a str>,
}

impl Project<'_> {
    pub fn config(&self) -> Output {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::write(
            root.join("docker-compose.yml"),
            self.compose
                .map(str::to_owned)
                .unwrap_or_else(|| read("docker-compose.yml")),
        )
        .unwrap();
        fs::write(root.join(".env"), self.dotenv).unwrap();
        if !self.telegram.is_empty() {
            fs::write(root.join("telegram.env"), self.telegram).unwrap();
        }
        let mut cmd = Command::new("docker");
        cmd.args(["compose", "-p", "upgrade"])
            .env_clear()
            .current_dir(root);
        for key in [
            "PATH",
            "HOME",
            "USERPROFILE",
            "SYSTEMROOT",
            "PROGRAMFILES",
            "PROGRAMDATA",
            "TEMP",
            "TMPDIR",
        ] {
            if let Some(value) = std::env::var_os(key) {
                cmd.env(key, value);
            }
        }
        if let Some(file) = self.alternate {
            fs::write(root.join("alternate.env"), file).unwrap();
            cmd.args(["--env-file", "alternate.env"]);
        }
        cmd.envs(&self.shell)
            .args(["config", "--format", "json"])
            .output()
            .expect("docker compose config")
    }

    #[track_caller]
    pub fn render(&self) -> serde_json::Map<String, Value> {
        let output = self.config();
        assert!(output.status.success(), "{output:?}");
        let mut doc: Value = serde_json::from_slice(&output.stdout).unwrap();
        let services = doc["services"].as_object_mut().unwrap();
        for role in [BACKUP, VIEWER] {
            assert!(services[role]["environment"].is_object(), "{role}");
        }
        services
            .iter_mut()
            .map(|(name, service)| {
                let env = service["environment"].take();
                assert!(env.is_object(), "{name}");
                (name.clone(), env)
            })
            .collect()
    }
}
