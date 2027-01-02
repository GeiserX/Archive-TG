// SPDX-License-Identifier: GPL-3.0-or-later
use std::fmt::Write;
use std::process::Command;
use std::time::Duration;

use super::*;
use ta_xtask::capture::capture;

/// Match json.dumps separators and ASCII escapes in JavaScript inputs.
pub fn dumps(value: &Value) -> String {
    let mut out = String::new();
    let mut quoted = false;
    let mut escaped = false;
    for c in value.to_string().chars() {
        match c {
            '"' if !escaped => {
                quoted = !quoted;
                out.push(c);
            }
            ':' | ',' if !quoted => {
                out.push(c);
                out.push(' ');
            }
            '\u{7f}'.. => {
                for unit in c.encode_utf16(&mut [0; 2]) {
                    write!(out, "\\u{unit:04x}").unwrap();
                }
            }
            _ => out.push(c),
        }
        escaped = c == '\\' && !escaped;
    }
    out
}

#[track_caller]
pub fn parse_json(text: &str) -> Value {
    serde_json::from_str(text).unwrap_or_else(|e| panic!("invalid JSON: {e}\n{text}"))
}

#[track_caller]
fn execute(command: &mut Command, seconds: u64) -> String {
    let result = capture(command, Duration::from_secs(seconds))
        .unwrap_or_else(|error| panic!("could not run node (required on PATH): {error:#}"));
    assert_eq!(
        result.code, 0,
        "node failed\nstdout:\n{}\nstderr:\n{}",
        result.stdout, result.stderr
    );
    result.stdout
}

#[track_caller]
pub fn node_eval(script: &str, seconds: u64, env: &[(&str, &str)]) -> String {
    assert!(!script.trim().is_empty());
    execute(
        Command::new("node")
            .args(["-e", script])
            .envs(env.iter().copied()),
        seconds,
    )
}

#[track_caller]
pub fn run_node_output(script: &str) -> String {
    node_eval(script, 30, &[])
}

#[track_caller]
pub fn run_node(script: &str, marker: Option<&str>) {
    let stdout = run_node_output(&with_i18n_stubs(script));
    if let Some(marker) = marker {
        assert!(
            !marker.is_empty() && stdout.contains(marker),
            "node did not reach {marker:?}\n{stdout}"
        );
    }
}

#[track_caller]
pub fn node_file(program: &str) -> String {
    assert!(!program.trim().is_empty());
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("helpers.js");
    std::fs::write(&path, program).unwrap();
    execute(Command::new("node").arg(path), 60)
}

#[track_caller]
pub fn run_setup_program(
    html: &str,
    declarations: &[&str],
    prelude: &str,
    epilogue: &str,
) -> Value {
    let mut parts = vec![prelude];
    parts.extend(declarations.iter().map(|d| setup_slice(html, d)));
    parts.extend([epilogue, ""]);
    parse_json(&node_file(&with_i18n_stubs(&parts.join("\n"))))
}

#[track_caller]
pub fn run_setup_helpers(
    html: &str,
    declarations: &[&str],
    expression: &str,
    prelude: &str,
) -> Value {
    run_setup_program(
        html,
        declarations,
        prelude,
        &format!("console.log(JSON.stringify({expression}))"),
    )
}
