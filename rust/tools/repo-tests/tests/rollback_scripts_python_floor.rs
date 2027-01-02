// SPDX-License-Identifier: GPL-3.0-or-later
//! The host runs the shell's embedded block on Python 3.6. The helper needs 3.8 syntax.

use serde_json::{Value, json};
use std::process::{Command, Output, Stdio};
use std::sync::OnceLock;
use std::time::Duration;
use ta_repo_tests::*;

const HELPER: &str = "scripts/prepare_viewer_rollback.py";
const VIEWER: &str = "drumsergio/telegram-archive-viewer:9.16.2";
// dis and sys.settrace must run inside the interpreter executing the block.
const DRIVER: &str = r##"
import contextlib, dis, io, json, os, sys, tempfile

source = sys.stdin.read()
scratch = tempfile.TemporaryDirectory()
folder = scratch.name
stub = os.path.join(folder, "docker")
with open(stub, "w") as f:
    f.write("#!/bin/sh\n"
            "test \"$*\" = \"compose config --format json telegram-viewer\" || exit 9\n"
            "printf '%s' '" + sys.argv[1] + "'\n")
os.chmod(stub, 0o755)
os.environ["PATH"] = folder + os.pathsep + os.environ["PATH"]
sys.argv = ["-", "telegram-viewer"]
code = compile(source, "<block>", "exec")

def lines(code):
    found = {line for _, line in dis.findlinestarts(code)}
    for const in code.co_consts:
        if hasattr(const, "co_code"):
            found |= lines(const)
    return found

ran = set()
def trace(frame, event, arg):
    if frame.f_code.co_filename != "<block>":
        return None
    if event == "line":
        ran.add(frame.f_lineno)
    return trace

out = io.StringIO()
with contextlib.redirect_stdout(out):
    sys.settrace(trace)
    try:
        exec(code, {"__name__": "__main__"})
    finally:
        sys.settrace(None)
print(json.dumps({"python": list(sys.version_info[:2]), "output": out.getvalue(), "missed": sorted(lines(code) - ran)}))
"##;

fn host_block() -> String {
    one(
        r"(?ms)<<'PY'\n(.*?)^PY$",
        &read("scripts/rollback-viewer.sh"),
    )
}

fn python36() -> Result<Vec<&'static str>, String> {
    let local = output_with_timeout(
        Command::new("python3.6")
            .arg("--version")
            .stdin(Stdio::null()),
        Duration::from_secs(60),
    );
    if local.is_ok_and(|out| out.status.success()) {
        return Ok(vec!["python3.6"]);
    }
    let args = vec![
        "docker",
        "run",
        "--rm",
        "-i",
        "--network",
        "none",
        "--memory",
        "256m",
        "--cpus",
        "1",
        "python:3.6.15-slim",
        "python3",
    ];
    let probe = output_with_timeout(
        Command::new(args[0])
            .args(&args[1..])
            .arg("--version")
            .stdin(Stdio::null()),
        Duration::from_secs(300),
    )
    .map_err(|e| e.to_string())?;
    if !probe.status.success() {
        return Err(format!("cannot start Python 3.6: {probe:?}"));
    }
    Ok(args)
}

fn execute(runtime: &Result<Vec<&str>, String>, source: &str) -> Result<Output, String> {
    let args = runtime
        .as_ref()
        .map_err(|why| format!("Python 3.6 required: {why}"))?;
    let services =
        json!({"services":{"postgres":{"image":"postgres:18"},"telegram-viewer":{"image":VIEWER}}});
    let mut input = tempfile::tempfile().unwrap();
    use std::io::{Seek, Write};
    input.write_all(source.as_bytes()).unwrap();
    input.rewind().unwrap();
    output_with_timeout(
        Command::new(args[0])
            .args(&args[1..])
            .args(["-I", "-c", DRIVER])
            .arg(services.to_string())
            .stdin(input),
        Duration::from_secs(60),
    )
    .map_err(|e| e.to_string())
}

fn run(extra: &str) -> Output {
    static CMD: OnceLock<Result<Vec<&str>, String>> = OnceLock::new();
    execute(CMD.get_or_init(python36), &(host_block() + extra)).unwrap()
}

fn report(extra: &str) -> Value {
    let out = run(extra);
    assert!(out.status.success(), "{out:?}");
    serde_json::from_slice(&out.stdout).unwrap()
}

#[test]
fn every_line_of_the_host_block_runs_on_python_36() {
    assert_eq!(
        report(""),
        json!({"python":[3,6],"output":format!("{VIEWER}\n"),"missed":[]})
    );
}

fn the_python_36_run_rejects_newer_code(code: &str, error: &str) {
    let out = run(&format!("{code}\n"));
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8(out.stderr).unwrap().contains(error));
}

cases!(
    the_python_36_run_rejects_newer_code,
    capture("subprocess.run(['true'], capture_output=True)", "TypeError"),
    property("from functools import cached_property", "ImportError"),
    resources("from importlib import resources", "ImportError"),
    unlink(
        "import pathlib; pathlib.Path('absent').unlink(missing_ok=True)",
        "TypeError"
    ),
    assignment("print(x := 1)", "SyntaxError")
);

#[test]
fn the_python_36_run_reports_a_line_that_did_not_run() {
    assert_eq!(
        report("if not viewer:\n    print('unreached')\n")["missed"],
        json!([host_block().matches('\n').count() + 2])
    );
}

#[test]
fn a_missing_python_36_fails_when_it_is_required() {
    // Missing interpreters are errors locally too. No environment flag can skip this check.
    assert_eq!(
        execute(&Err("synthetic".into()), "").unwrap_err(),
        "Python 3.6 required: synthetic"
    );
}

fn parse(text: &str) -> Output {
    Command::new("python3")
        .args([
            "-I",
            "-c",
            "import ast, sys; ast.parse(sys.argv[1], filename=sys.argv[2], feature_version=(3, 8))",
            text,
            HELPER,
        ])
        .output()
        .unwrap()
}

#[test]
fn helper_parses_on_its_floor() {
    let out = parse(&read(HELPER));
    assert!(out.status.success(), "{out:?}");
}

#[test]
fn the_helper_floor_rejects_newer_syntax() {
    let out = parse("try:\n    pass\nexcept ImportError, ValueError:\n    pass\n");
    assert_eq!(out.status.code(), Some(1));
    assert!(
        String::from_utf8(out.stderr)
            .unwrap()
            .contains("SyntaxError")
    );
}

#[test]
fn ruff_targets_the_helper_floor() {
    let config = files::read_toml(&repo_root().join("pyproject.toml")).unwrap();
    assert_eq!(
        config["tool"]["ruff"]["per-file-target-version"][HELPER],
        "py38"
    );
}
