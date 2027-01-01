// SPDX-License-Identifier: GPL-3.0-or-later
//! Python stands in for the programs here, so no build of Archive-TG is needed.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::Duration;

use tempfile::TempDir;

use super::*;

/// The program ignores SIGTERM, so only escalation, the process group or the job object can
/// stop it once its launcher has gone.
pub const PROGRAM: &str = r#"
import pathlib, signal, sys, time
signal.signal(signal.SIGTERM, signal.SIG_IGN)
pathlib.Path(sys.argv[1]).write_text("up")
time.sleep(120)
"#;
const LAUNCHER: &str =
    "import subprocess, sys\nsubprocess.Popen([sys.executable, *sys.argv[1:]]).wait()\n";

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

/// Wait until the program has written its file, which it does once it handles its signals.
pub fn wait_until_ready(ready: &Path, process: &mut Child) {
    for _ in 0..600 {
        if ready.exists() || process.try_wait().expect("a status").is_some() {
            break;
        }
        thread::sleep(Duration::from_millis(50));
    }
    assert!(ready.exists(), "the program never started");
}

/// A process that a failed test does not leave behind.
struct Escaped(Child);

impl Drop for Escaped {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

mod clean_env {
    use super::*;

    const REDIRECTS: [(&str, &str); 17] = [
        ("DATABASE_DIR", "/real/archive"),
        ("DATABASE_URL_FILE", "/real/database-url"),
        ("DATABASE_URL", "sqlite:////real/archive.db"),
        ("DATABASE_PATH", "/real/archive.db"),
        ("DB_PATH", "/real/archive.db"),
        ("SQLITE_PATH", "/real/archive.db"),
        ("POSTGRES_HOST", "db.invalid"),
        ("ALEMBIC_CONFIG", "/real/alembic.ini"),
        ("BACKUP_PATH", "/real/backups"),
        ("MEDIA_PATH", "/real/media"),
        ("SESSION_DIR", "/real/sessions"),
        ("THUMBNAIL_CACHE_DIR", "/real/thumbnails"),
        ("HEARTBEAT_FILE", "/real/heartbeat"),
        ("CHAT_IDS_FILE", "/real/chat-ids"),
        ("VIEWER_PASSWORD_FILE", "/real/password"),
        ("TELEGRAM_API_HASH_FILE", "/real/api-hash"),
        ("SSL_CERT_FILE", "/real/ca.pem"),
    ];

    #[test]
    fn settings_that_can_point_the_smoke_at_real_data_are_removed() {
        let kept = [("KEEP_THIS_SETTING", "kept"), ("PATH", "/bin")];
        let vars = REDIRECTS.iter().chain(&kept);
        let vars = vars.map(|(key, value)| (key.into(), value.into()));
        let env = scrub(vars, &[("BACKUP_PATH", "/smoke/backups".as_ref())]);
        let expected = [("BACKUP_PATH", "/smoke/backups"), kept[0], kept[1]];
        assert_eq!(env, expected.map(|(k, v)| (k.into(), v.into())).into());
    }

    #[test]
    fn a_program_gets_the_clean_environment_and_nothing_else() {
        let show = "import json, os; print(json.dumps(dict(os.environ)))";
        let mut env = clean_env(&[("KEEP_THIS_SETTING", "kept".as_ref())]);
        assert!(env.keys().any(|key| key.eq_ignore_ascii_case("PATH")));
        // The caller's own variables must not come back through the parent process.
        env.retain(|key, _| !key.to_string_lossy().starts_with("CARGO"));
        assert!(
            std::env::var_os("CARGO_MANIFEST_DIR").is_some(),
            "cargo runs the tests"
        );
        let here = folder(&[]);
        let python = python().unwrap();
        let shown = run(&mut command(python, &["-I", "-c", show], here.path(), &env)).unwrap();
        let shown: serde_json::Value = serde_json::from_str(&shown).unwrap();
        assert_eq!(shown["KEEP_THIS_SETTING"], "kept");
        let names = shown.as_object().unwrap().keys();
        assert_eq!(names.filter(|name| name.starts_with("CARGO")).count(), 0);
    }
}

mod output {
    use super::*;

    #[test]
    fn both_streams_and_the_exit_status_are_kept_with_lf_line_ends() {
        let script = "import sys; sys.stdout.buffer.write(b'a\\r\\nb\\n'); sys.stderr.write('c\\n'); sys.exit(3)";
        let output = capture(&mut python_with(["-c", script]), Duration::from_secs(60)).unwrap();
        let shown = (output.code, output.stdout.as_str(), output.stderr.as_str());
        assert_eq!(shown, (3, "a\nb\n", "c\n"));
        let error = run(&mut python_with(["-c", script]))
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("exited 3, expected 0\nstdout: a\nb\n\nstderr: c"),
            "{error}"
        );
    }

    #[test]
    fn more_output_than_a_pipe_holds_does_not_stop_the_program() {
        let script = "import sys; print('x' * 400000); print('y' * 400000, file=sys.stderr)";
        let output = capture(&mut python_with(["-c", script]), Duration::from_secs(60)).unwrap();
        assert_eq!(
            (output.stdout.len(), output.stderr.len()),
            (400_001, 400_001)
        );
    }

    #[test]
    fn a_program_that_does_not_end_is_stopped() {
        let mut command = python_with(["-c", "import time; time.sleep(120)"]);
        let error = capture(&mut command, Duration::from_secs(1)).err().unwrap();
        assert!(
            error.to_string().ends_with("did not finish in 1 seconds"),
            "{error}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_signal_is_a_negative_status() {
        let mut command = Command::new("sh");
        let output = capture(command.args(["-c", "kill -9 $$"]), Duration::from_secs(60));
        assert_eq!(output.unwrap().code, -9);
    }
}

/// A launcher that starts the real program, like the Windows console script.
mod process_cleanup {
    use std::cell::Cell;
    use std::rc::Rc;

    use super::*;

    /// Stands in for the Windows job object on every OS; any use after close fails.
    struct JobDouble(Rc<Cell<u32>>);

    impl JobDouble {
        fn check_open(&self) -> Result<()> {
            if self.0.get() > 0 {
                bail!("the job object is already closed");
            }
            Ok(())
        }
    }

    impl Job for JobDouble {
        fn members(&self) -> Result<Vec<String>> {
            self.check_open()?;
            Ok(Vec::new())
        }

        fn terminate(&self) -> Result<()> {
            self.check_open()
        }

        fn close(&mut self) -> Result<()> {
            self.check_open()?;
            self.0.set(self.0.get() + 1);
            Ok(())
        }
    }

    #[test]
    fn stop_reaches_a_program_that_ignores_sigterm_and_outlives_its_launcher() {
        let tmp = folder(&[("program.py", PROGRAM), ("launcher.py", LAUNCHER)]);
        let args = ["launcher.py", "program.py", "ready"].map(|name| tmp.path().join(name));
        let mut tree = ProcessTree::spawn(&mut python_with(&args)).unwrap();
        wait_until_ready(&args[2], &mut tree.process);
        assert!(tree.survivors().unwrap().len() >= 2);
        let running = running_from(tmp.path()).unwrap();
        assert!(
            running.iter().any(|line| line.contains("program.py")),
            "{running:?}"
        );
        tree.stop().unwrap();
        assert_eq!(tree.survivors().unwrap(), [""; 0]);
        assert_none_running(tmp.path(), Duration::from_secs(10)).unwrap();
        tree.close().unwrap();
    }

    #[test]
    fn a_tree_that_is_dropped_leaves_no_program() {
        let tmp = folder(&[("program.py", PROGRAM), ("launcher.py", LAUNCHER)]);
        let args = ["launcher.py", "program.py", "ready"].map(|name| tmp.path().join(name));
        let mut tree = ProcessTree::spawn(&mut python_with(&args)).unwrap();
        wait_until_ready(&args[2], &mut tree.process);
        drop(tree);
        assert_none_running(tmp.path(), Duration::ZERO).unwrap();
    }

    /// The launcher fails early, so only its process group or job still holds the program.
    #[test]
    fn a_tree_that_is_dropped_after_its_launcher_ended_leaves_no_program() {
        let launcher = "import subprocess, sys\nsubprocess.Popen([sys.executable, *sys.argv[1:]])";
        let tmp = folder(&[("program.py", PROGRAM), ("launcher.py", launcher)]);
        let args = ["launcher.py", "program.py", "ready"].map(|name| tmp.path().join(name));
        let mut tree = ProcessTree::spawn(&mut python_with(&args)).unwrap();
        let ended = wait_for(&mut tree.process, Duration::from_secs(30)).unwrap();
        assert!(ended.is_some(), "the launcher still runs");
        for _ in 0..600 {
            if args[2].exists() {
                break;
            }
            thread::sleep(Duration::from_millis(50));
        }
        assert!(args[2].exists(), "the program never started");
        assert!(!running_from(tmp.path()).unwrap().is_empty());
        drop(tree);
        assert_none_running(tmp.path(), Duration::ZERO).unwrap();
    }

    /// The launcher starts a program in a session of its own and ends. That program starts
    /// another one without any environment, as Chromium has for its helper processes.
    #[cfg(unix)]
    #[test]
    fn stop_reaches_programs_that_left_the_process_group() {
        let launcher = "import subprocess, sys\n\
                        subprocess.Popen([sys.executable, *sys.argv[1:]], start_new_session=True)";
        let detached = "import subprocess, sys\n\
                        subprocess.Popen([sys.executable, *sys.argv[1:]], env={}).wait()";
        let tmp = folder(&[
            ("launcher.py", launcher),
            ("detached.py", detached),
            ("program.py", PROGRAM),
        ]);
        let names = ["launcher.py", "detached.py", "program.py", "ready"];
        let args = names.map(|name| tmp.path().join(name));
        let mut tree = ProcessTree::spawn(&mut python_with(&args)).unwrap();
        let ended = wait_for(&mut tree.process, Duration::from_secs(30)).unwrap();
        assert!(ended.is_some(), "the launcher still runs");
        for _ in 0..600 {
            if args[3].exists() {
                break;
            }
            thread::sleep(Duration::from_millis(50));
        }
        assert!(args[3].exists(), "the program never started");
        assert_eq!(tree.group_members().unwrap(), [""; 0]);
        let left = tree.survivors().unwrap();
        assert_eq!(left.len(), 2, "{left:?}");
        tree.stop().unwrap();
        assert_eq!(tree.survivors().unwrap(), [""; 0]);
        assert_none_running(tmp.path(), Duration::ZERO).unwrap();
    }

    /// Neither the folder nor the token on a command line makes a process ours.
    #[cfg(unix)]
    #[test]
    fn stop_leaves_an_unrelated_process_group_alone() {
        let tmp = folder(&[("program.py", PROGRAM), ("launcher.py", LAUNCHER)]);
        let args = ["launcher.py", "program.py", "ready"].map(|name| tmp.path().join(name));
        let mut tree = ProcessTree::spawn(&mut python_with(&args)).unwrap();
        wait_until_ready(&args[2], &mut tree.process);
        let ready = tmp.path().join("ready-other");
        let mut other = python_with([&args[0], &args[1], &ready]);
        let mut other = ProcessTree::spawn(other.arg(&tree.marker)).unwrap();
        wait_until_ready(&ready, &mut other.process);
        let group = || {
            let mut rows = ps().unwrap();
            rows.retain(|row| row.group == other.process.id());
            let rows = rows.iter().map(|row| (row.pid, row.frozen));
            rows.collect::<Vec<_>>()
        };
        let before = group();
        assert!(before.len() >= 2, "{before:?}");
        assert!(before.iter().all(|(_, frozen)| !frozen), "{before:?}");
        tree.stop().unwrap();
        assert_eq!(tree.survivors().unwrap(), [""; 0]);
        assert_eq!(group(), before);
        other.stop().unwrap();
        assert_none_running(tmp.path(), Duration::ZERO).unwrap();
    }

    #[test]
    fn the_job_stays_open_for_every_check_and_closes_once() {
        let closes = Rc::new(Cell::new(0));
        let job = JobDouble(Rc::clone(&closes));
        let mut command = python_with(["-c", "pass"]);
        let mut tree = ProcessTree::spawn_in(&mut command, |_| Ok(Box::new(job))).unwrap();
        tree.stop_within(Duration::from_secs(30), Duration::ZERO)
            .unwrap();
        assert_eq!(tree.survivors().unwrap(), [""; 0]);
        tree.close().unwrap();
        tree.close().unwrap();
        assert_eq!(closes.get(), 1);
        let error = tree.survivors().unwrap_err().to_string();
        assert!(error.contains("already closed"), "{error}");
    }

    #[test]
    fn a_program_that_cannot_join_its_job_is_stopped() {
        let tmp = folder(&[("program.py", PROGRAM)]);
        let mut command = python_with(["program.py", "ready"].map(|name| tmp.path().join(name)));
        let error = ProcessTree::spawn_in(&mut command, |_| bail!("no job"))
            .err()
            .unwrap();
        assert_eq!(error.to_string(), "no job");
        assert_none_running(tmp.path(), Duration::ZERO).unwrap();
    }

    #[test]
    fn leftover_check_fails_on_a_program_outside_any_tree() {
        // Positive control: an escaped program must fail the check.
        let tmp = folder(&[("program.py", PROGRAM)]);
        let args = ["program.py", "ready"].map(|name| tmp.path().join(name));
        let mut escaped = Escaped(python_with(&args).spawn().unwrap());
        wait_until_ready(&args[1], &mut escaped.0);
        let error = assert_none_running(tmp.path(), Duration::ZERO).unwrap_err();
        assert!(error.to_string().contains("still running"), "{error}");
    }
}

/// The program must not outlive the Python launcher that started it.
///
/// The launcher is the Python package in `rust/packaging/python`, so these tests are Python:
/// each replaces parts of the standard library inside its own process.
mod launcher_process_cleanup {
    use super::*;

    const SETUP: &str = r#"
import asyncio, ctypes, importlib.util, os, signal, subprocess, sys, time
from unittest import mock

spec = importlib.util.spec_from_file_location("ta_binary", sys.argv[1])
B = importlib.util.module_from_spec(spec)
spec.loader.exec_module(B)


class Kernel32:
    """The job calls of kernel32 on every system. ``fail`` names the call that is refused."""

    def __init__(self, fail=None):
        self.calls, self.flags = [], None
        answers = {
            "CreateJobObjectW": lambda *args: 41,
            "SetInformationJobObject": self._limits,
            "OpenProcess": lambda *args: 42,
            "AssignProcessToJobObject": lambda *args: 1,
            "CloseHandle": lambda *args: 1,
        }
        for name, answer in answers.items():
            setattr(self, name, self._call(name, (lambda *args: 0) if name == fail else answer))

    def _call(self, name, answer):
        def call(*args):
            self.calls.append((name, *args))
            return answer(*args)

        return call

    def _limits(self, job, kind, info, size):
        # LimitFlags follows two 64-bit times in JOBOBJECT_EXTENDED_LIMIT_INFORMATION.
        self.flags = ctypes.cast(info, ctypes.POINTER(ctypes.c_uint32))[4]
        return 1

    def named(self, name):
        return [args for call, *args in self.calls if call == name]


def windows(kernel32):
    """Take the Windows path of the launcher, with Python as the program."""
    mock.patch.object(B.os, "name", "nt").start()
    mock.patch.object(B, "binary_path", lambda: sys.executable).start()
    mock.patch.object(ctypes, "WinDLL", kernel32, create=True).start()
    # Only Windows has SIGBREAK; SIGTERM exists everywhere.
    number = getattr(signal, "SIGBREAK", signal.SIGTERM)
    mock.patch.object(signal, "SIGBREAK", number, create=True).start()


def same(actual, expected):
    assert actual == expected, f"{actual!r} is not {expected!r}"
"#;

    /// Run `body` after [`SETUP`] in a new Python, in an empty folder.
    fn check(body: &str) {
        let here = folder(&[("check.py", &format!("{SETUP}\n{body}\nprint('checked')\n"))]);
        let shim = files::repo_root().join("rust/packaging/python/telegram_archive/_binary.py");
        // -I also ignores PYTHONOPTIMIZE, which would drop every assertion.
        let args = ["-I".as_ref(), "check.py".as_ref(), shim.as_os_str()];
        let env = clean_env(&[]);
        let mut command = command(python().unwrap(), &args, here.path(), &env);
        assert_eq!(run(&mut command).unwrap(), "checked\n");
    }

    #[test]
    fn the_program_joins_a_job_that_ends_with_the_launcher() {
        check(
            r#"
kernel32 = Kernel32()
windows(lambda *args, **kwargs: kernel32)
same(B.main(["-c", "raise SystemExit(7)"]), 7)
# KILL_ON_JOB_CLOSE, and SILENT_BREAKAWAY_OK for what the program starts.
same(kernel32.flags, 0x3000)
same(kernel32.named("AssignProcessToJobObject"), [[41, 42]])
# The job stays open until the program has ended.
same(kernel32.calls[-1], ("CloseHandle", 41))
same(kernel32.named("CloseHandle"), [[42], [41]])
"#,
        );
    }

    #[test]
    fn run_backup_joins_the_same_job() {
        check(
            r#"
kernel32 = Kernel32()
# Python runs a script named "backup" from the current folder.
with open("backup", "w") as script:
    script.write("raise SystemExit(7)\n")
# A checkout cannot import the package: only the wheel holds its _version.py.
retired = mock.Mock(UPGRADE_URL="https://example.org")
modules = {"telegram_archive": mock.Mock(), "telegram_archive._retired": retired}
mock.patch.dict(sys.modules, modules).start()
windows(lambda *args, **kwargs: kernel32)
try:
    asyncio.run(B.run_backup())
except RuntimeError as error:
    assert "status 7" in str(error), error
else:
    raise SystemExit("no error")
same(kernel32.named("AssignProcessToJobObject"), [[41, 42]])
same(kernel32.calls[-1], ("CloseHandle", 41))
"#,
        );
    }

    #[test]
    fn the_program_runs_when_no_job_can_be_made() {
        check(
            r#"
def missing(*args, **kwargs):
    raise OSError("no kernel32")

windows(missing)
same(B.main(["-c", "raise SystemExit(7)"]), 7)
for call in ("CreateJobObjectW", "SetInformationJobObject", "OpenProcess", "AssignProcessToJobObject"):
    kernel32 = Kernel32(fail=call)
    with mock.patch.object(ctypes, "WinDLL", lambda *args, _k=kernel32, **kwargs: _k):
        same(B.main(["-c", "raise SystemExit(7)"]), 7)
    opened = {"CreateJobObjectW": 0, "SetInformationJobObject": 1, "OpenProcess": 1}.get(call, 2)
    same((call, len(kernel32.named("CloseHandle"))), (call, opened))
"#,
        );
    }

    #[test]
    fn ctrl_c_waits_for_the_exit_code_of_the_program() {
        check(
            r#"
kernel32 = Kernel32()
windows(lambda *args, **kwargs: kernel32)
wait, pressed = subprocess.Popen.wait, []

def interrupted(process, timeout=None):
    if not pressed:
        pressed.append(True)
        signal.raise_signal(signal.SIGINT)
    return wait(process, timeout)

before = signal.getsignal(signal.SIGINT)
with mock.patch.object(subprocess.Popen, "wait", interrupted):
    same(B.main(["-c", "raise SystemExit(7)"]), 7)
same(pressed, [True])
same(kernel32.calls[-1], ("CloseHandle", 41))
assert signal.getsignal(signal.SIGINT) is before
"#,
        );
    }

    /// Press one key at one moment of the start; the launcher must stop the program once
    /// it is in the job.
    fn press(name: &str, moment: &str) {
        let body = r#"
kernel32, started = Kernel32(), []
windows(lambda *args, **kwargs: kernel32)
press = lambda: signal.raise_signal(signal.NAME)

class Starting(subprocess.Popen):
    def __init__(self, *args, **kwargs):
        super().__init__(*args, **kwargs)
        started.append(self)
        if "MOMENT" == "inside Popen":
            press()

    def kill(self):
        kernel32.calls.append(("kill",))
        super().kill()

if "MOMENT" == "before the job":
    opened = kernel32.OpenProcess
    kernel32.OpenProcess = lambda *args: (press(), opened(*args))[1]
begun = time.monotonic()
try:
    with mock.patch.object(subprocess, "Popen", Starting):
        code = B.main(["-c", "import time; time.sleep(20)"])
    assert started[0].returncode is not None, "the program still runs"
finally:
    for process in started:
        subprocess.Popen.kill(process)
        process.wait()
assert time.monotonic() - begun < 15
same(code, 0xC000013A - 2**32)
calls = [call for call, *_ in kernel32.calls]
assert calls.index("AssignProcessToJobObject") < calls.index("kill"), calls
same(kernel32.calls[-1], ("CloseHandle", 41))
"#;
        check(&body.replace("NAME", name).replace("MOMENT", moment));
    }

    #[test]
    fn a_press_while_the_program_starts_stops_it_once_it_is_in_the_job() {
        for name in ["SIGINT", "SIGBREAK"] {
            for moment in ["inside Popen", "before the job"] {
                press(name, moment);
            }
        }
    }

    #[test]
    fn ctrl_break_does_not_end_the_launcher() {
        check(
            r#"
windows(lambda *args, **kwargs: Kernel32())
wait, pressed = subprocess.Popen.wait, []

def interrupted(process, timeout=None):
    handler = signal.getsignal(signal.SIGBREAK)
    assert callable(handler), "Ctrl+Break still ends the launcher"
    pressed.append(handler(signal.SIGBREAK, None))
    return wait(process, timeout)

with mock.patch.object(subprocess.Popen, "wait", interrupted):
    same(B.main(["-c", "raise SystemExit(7)"]), 7)
assert pressed
"#,
        );
    }

    #[test]
    fn the_exit_code_of_a_program_ended_by_ctrl_break_fits_a_c_long() {
        check(
            r#"
windows(lambda *args, **kwargs: Kernel32())
wait = subprocess.Popen.wait
ended = lambda process, timeout=None: wait(process, timeout) or 0xC000013A
with mock.patch.object(subprocess.Popen, "wait", ended):
    same(B.main(["-c", "pass"]), 0xC000013A - 2**32)
"#,
        );
    }

    /// Run `program` through the real launcher until it, or what it starts, is up.
    fn launch(program: &str, more: &[&str], flags: u32) -> (Escaped, TempDir, PathBuf) {
        const RUN: &str = "
import sys
sys.path.insert(0, sys.argv[1])
from telegram_archive import _binary
_binary.binary_path = lambda: sys.executable
raise SystemExit(_binary.main(sys.argv[2:]))
";
        let tmp = folder(&[("program.py", program), ("opened.py", PROGRAM)]);
        let root = tmp.path();
        // The package of a checkout has no _version.py, which only the wheel holds.
        let package = root.join("shim/telegram_archive");
        fs::create_dir_all(&package).unwrap();
        let shim = files::repo_root().join("rust/packaging/python/telegram_archive");
        for name in ["__init__.py", "_binary.py", "_retired.py"] {
            fs::copy(shim.join(name), package.join(name)).unwrap();
        }
        fs::write(package.join("_version.py"), "__version__ = \"10.0.0\"\n").unwrap();
        let ready = root.join("ready");
        let mut command = python_with(["-c", RUN]);
        command.args([root.join("shim"), root.join("program.py")]);
        command.args(more.iter().map(|name| root.join(name)));
        command.arg(&ready).stdin(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(flags);
        }
        #[cfg(unix)]
        assert_eq!(flags, 0, "only Windows has creation flags");
        let mut launcher = Escaped(command.spawn().unwrap());
        wait_until_ready(&ready, &mut launcher.0);
        (launcher, tmp, ready)
    }

    #[test]
    fn the_real_launcher_passes_the_arguments_and_the_exit_code() {
        let program =
            "import pathlib, sys\npathlib.Path(sys.argv[1]).write_text('up')\nsys.exit(7)\n";
        let (mut launcher, ..) = launch(program, &[], 0);
        assert_eq!(launcher.0.wait().unwrap().code(), Some(7));
    }

    #[cfg(windows)]
    mod on_windows {
        use windows_sys::Win32::System::Console::{CTRL_BREAK_EVENT, GenerateConsoleCtrlEvent};
        use windows_sys::Win32::System::Threading::CREATE_NEW_PROCESS_GROUP;

        use super::*;

        /// Ctrl+Break takes this program a second to shut down, as a real one may need.
        const SLOW_STOP: &str = r#"
import pathlib, signal, sys, time
def stop(*_):
    time.sleep(1)
    pathlib.Path(sys.argv[1] + ".clean").write_text("stopped")
    raise SystemExit(7)
signal.signal(signal.SIGBREAK, stop)
pathlib.Path(sys.argv[1]).write_text("up")
while True:
    time.sleep(0.1)
"#;
        /// Starts another program, as MEDIA_OPEN_CMD does, and waits.
        const OPENER: &str = r#"
import subprocess, sys, time
subprocess.Popen([sys.executable, *sys.argv[1:]])
time.sleep(120)
"#;

        #[test]
        fn a_force_stop_of_the_launcher_ends_the_program() {
            let (mut launcher, tmp, _) = launch(PROGRAM, &[], 0);
            launcher.0.kill().unwrap(); // TerminateProcess, as Stop-Process -Force does
            launcher.0.wait().unwrap();
            assert_none_running(tmp.path(), Duration::from_secs(10)).unwrap();
        }

        #[test]
        fn what_the_program_started_outlives_a_force_stop() {
            let (mut launcher, tmp, _) = launch(OPENER, &["opened.py"], 0);
            launcher.0.kill().unwrap();
            launcher.0.wait().unwrap();
            let ours = |line: &String| line.contains("program.py");
            let mut left = Vec::new();
            for _ in 0..100 {
                left = running_from(tmp.path()).unwrap();
                if !left.iter().any(ours) {
                    break;
                }
                thread::sleep(Duration::from_millis(100));
            }
            for line in &left {
                let id = line.split(' ').next().unwrap_or_default();
                let mut stop = Command::new("taskkill");
                let _ = capture(stop.args(["/F", "/PID", id]), Duration::from_secs(60));
            }
            assert!(
                !left.is_empty(),
                "the opened program was ended with the launcher"
            );
            assert!(!left.iter().any(ours), "{left:?}");
        }

        #[test]
        fn ctrl_break_lets_the_program_shut_down() {
            let (mut launcher, _tmp, ready) = launch(SLOW_STOP, &[], CREATE_NEW_PROCESS_GROUP);
            // SAFETY: the call takes two integers and touches no memory of this process.
            let sent = unsafe { GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, launcher.0.id()) };
            assert_ne!(sent, 0, "{}", std::io::Error::last_os_error());
            let status = wait_for(&mut launcher.0, Duration::from_secs(30)).unwrap();
            assert_eq!(status.and_then(|status| status.code()), Some(7));
            let clean = ready.with_file_name("ready.clean");
            assert!(clean.exists(), "the program was ended before it shut down");
        }
    }
}
