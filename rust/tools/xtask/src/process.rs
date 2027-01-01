// SPDX-License-Identifier: GPL-3.0-or-later
//! Run programs in a clean environment, and prove that none of them is left running.

use std::collections::BTreeMap;
#[cfg(unix)]
use std::collections::BTreeSet;
use std::ffi::{OsStr, OsString};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::{OnceLock, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};

use crate::files;

pub type Env = BTreeMap<OsString, OsString>;

// Variables a developer or CI shell may carry that would change what is tested.
// Any *_FILE setting is read in place of its value, and any *_PATH or *_DIR can
// point the smoke at a real archive, session or media folder.
const SCRUB: &[&str] = &[
    "PYTHONPATH",
    "PYTHONHOME",
    "VIEWER_WEB_DIR",
    "BACKUP_PATH",
    "DATABASE_URL",
    "DATABASE_PATH",
];
const SCRUB_PREFIXES: &[&str] = &[
    "DB_",
    "TA_",
    "VIEWER_",
    "AUTH_",
    "API_",
    "SESSION",
    "TELEGRAM_",
    "TG_ACCOUNT_",
    "DATABASE_",
    "SQLITE_",
    "POSTGRES_",
    "ALEMBIC_",
    "MEDIA_",
    "THUMBNAIL_",
    "HEARTBEAT",
];
const SCRUB_SUFFIXES: &[&str] = &["_FILE", "_PATH", "_DIR"];

/// `vars` without every setting that could point a test at real data, plus `extra`.
pub fn scrub(
    vars: impl IntoIterator<Item = (OsString, OsString)>,
    extra: &[(&str, &OsStr)],
) -> Env {
    let mut env: Env = vars
        .into_iter()
        .filter(|(key, _)| {
            let key = key.to_string_lossy().to_uppercase();
            !SCRUB.contains(&key.as_str())
                && !SCRUB_PREFIXES.iter().any(|p| key.starts_with(p))
                && !SCRUB_SUFFIXES.iter().any(|s| key.ends_with(s))
        })
        .collect();
    env.extend(extra.iter().map(|(key, value)| (key.into(), value.into())));
    env
}

pub fn clean_env(extra: &[(&str, &OsStr)]) -> Env {
    scrub(std::env::vars_os(), extra)
}

/// A command that gets exactly `env` and starts in `cwd`.
pub fn command<S: AsRef<OsStr>>(program: &Path, args: &[S], cwd: &Path, env: &Env) -> Command {
    let mut command = Command::new(program);
    command.args(args).current_dir(cwd).env_clear().envs(env);
    command
}

fn shown(command: &Command) -> String {
    let words = std::iter::once(command.get_program()).chain(command.get_args());
    let words: Vec<_> = words.map(|word| word.to_string_lossy()).collect();
    words.join(" ")
}

/// The exit status as a number, negative for the signal that ended the program.
fn code(status: ExitStatus) -> i32 {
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

/// The standard output of a program that must succeed within two minutes.
pub fn run(command: &mut Command) -> Result<String> {
    let output = capture(command, Duration::from_secs(120))?;
    if output.code != 0 {
        bail!(
            "{} exited {}, expected 0\nstdout: {}\nstderr: {}",
            shown(command),
            output.code,
            output.stdout,
            output.stderr
        );
    }
    Ok(output.stdout)
}

/// The Python that installs and imports the wheels: the first working one on `PATH`.
pub fn python() -> Result<&'static Path> {
    static FOUND: OnceLock<Option<PathBuf>> = OnceLock::new();
    // On Windows "python3" can be the stub that opens the store.
    let names = if cfg!(windows) {
        ["python", "python3"]
    } else {
        ["python3", "python"]
    };
    let find = |name: &&str| {
        let mut command = Command::new(name);
        command.args(["-c", "import sys; print(sys.executable)"]);
        let path = PathBuf::from(run(&mut command).ok()?.trim());
        path.is_file().then_some(path)
    };
    FOUND
        .get_or_init(|| names.iter().find_map(find))
        .as_deref()
        .context("this check needs Python 3 on PATH")
}

/// `bytes` random bytes as hexadecimal text.
pub fn random_hex(bytes: usize) -> Result<String> {
    let mut data = vec![0; bytes];
    getrandom::fill(&mut data).map_err(|error| anyhow::anyhow!("no random bytes: {error}"))?;
    Ok(data.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// One process of this POSIX host that has not ended yet.
#[cfg(unix)]
struct Running {
    pid: u32,
    parent: u32,
    group: u32,
    user: u32,
    /// Stopped by a signal, so it runs nothing until it is continued or killed.
    frozen: bool,
    command: String,
}

#[cfg(unix)]
impl Running {
    fn line(&self) -> String {
        format!("{} {}", self.pid, self.command)
    }
}

/// Every process on this POSIX host that is not a zombie.
#[cfg(unix)]
fn ps() -> Result<Vec<Running>> {
    let columns = ["pid=", "ppid=", "pgid=", "uid=", "stat=", "args="];
    let mut command = Command::new("ps");
    command.args(["-A", "-ww"]);
    command.args(columns.iter().flat_map(|column| ["-o", column]));
    let listing = run(&mut command)?;
    let mut rows = Vec::new();
    let mut this_process = false;
    for line in listing.lines() {
        let mut rest = line.trim_start();
        let mut field = || {
            let (word, after) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
            rest = after.trim_start();
            word
        };
        let [pid, parent, group, user] = std::array::from_fn(|_| field().parse().ok());
        let state = field();
        let (Some(pid), Some(parent), Some(group), Some(user)) = (pid, parent, group, user) else {
            continue;
        };
        this_process |= pid == std::process::id();
        if !state.contains('Z') {
            let command = rest.to_owned();
            rows.push(Running {
                pid,
                parent,
                group,
                user,
                frozen: state.starts_with(['T', 't']),
                command,
            });
        }
    }
    if !this_process {
        bail!("ps did not list this process, so it cannot prove which processes are left");
    }
    Ok(rows)
}

/// The variable that marks every process of one [`ProcessTree`] on POSIX.
#[cfg(unix)]
const TREE_TOKEN: &str = "TA_XTASK_TREE_TOKEN";

/// The environment that `pid` started with, as `NAME=value` entries that end with a NUL.
/// Empty if the process has ended or the system does not show it.
#[cfg(all(unix, not(target_os = "macos")))]
fn environment(pid: u32) -> Vec<u8> {
    std::fs::read(format!("/proc/{pid}/environ")).unwrap_or_default()
}

#[cfg(target_os = "macos")]
fn environment(pid: u32) -> Vec<u8> {
    let mut name = [libc::CTL_KERN, libc::KERN_PROCARGS2, pid.cast_signed()];
    // The system limits the arguments and the environment to 1 MiB together.
    let mut data = vec![0_u8; 1 << 20];
    let mut size = data.len();
    // SAFETY: both buffers are live locals of the sizes given with them.
    let status = unsafe {
        libc::sysctl(
            name.as_mut_ptr(),
            name.len() as libc::c_uint,
            data.as_mut_ptr().cast(),
            &raw mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    data.truncate(if status == 0 { size } else { 0 });
    // The number of arguments, the program, NUL padding, the arguments, the environment.
    let Some((count, rest)) = data.split_first_chunk() else {
        return Vec::new();
    };
    let count = usize::try_from(i32::from_ne_bytes(*count)).unwrap_or(0);
    let program = rest.iter().position(|byte| *byte == 0).unwrap_or(0);
    let padding = rest[program..].iter().take_while(|byte| **byte == 0);
    let arguments = &rest[program + padding.count()..];
    let mut entries = arguments.splitn(count + 1, |byte| *byte == 0);
    entries.nth(count).unwrap_or_default().to_vec()
}

/// What holds every process of a tree together when its process group does not.
pub trait Job {
    fn members(&self) -> Result<Vec<String>>;
    fn terminate(&self) -> Result<()>;
    fn close(&mut self) -> Result<()>;
}

/// Poll `survivors` until it is empty or `limit` passes; return what is left.
fn wait_until_empty(
    mut survivors: impl FnMut() -> Result<Vec<String>>,
    limit: Duration,
) -> Result<Vec<String>> {
    let deadline = Instant::now() + limit;
    loop {
        let left = survivors()?;
        if left.is_empty() || Instant::now() >= deadline {
            return Ok(left);
        }
        thread::sleep(Duration::from_millis(200));
    }
}

/// A program started so that it and every process it starts can be stopped and proven gone.
///
/// On Windows each console script is a launcher that starts Python, which starts the
/// program, so stopping the launcher alone leaves the program running with its executable
/// locked. The launcher starts suspended and joins a job object before it runs, so no
/// descendant can escape the job. On POSIX the program gets its own process group and a
/// random token in its environment. The token finds what has left the group: Playwright
/// starts each browser in a group of its own, and a browser that hangs outlives it.
pub struct ProcessTree {
    pub process: Child,
    /// The entry `NAME=token` in the environment of this tree and of no other process.
    #[cfg(unix)]
    marker: String,
    job: Option<Box<dyn Job>>,
    stopped: bool,
    closed: bool,
}

impl ProcessTree {
    pub fn spawn(command: &mut Command) -> Result<Self> {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(windows_sys::Win32::System::Threading::CREATE_SUSPENDED);
            Self::spawn_in(command, |pid| Ok(Box::new(windows::JobObject::new(pid)?)))
        }
        #[cfg(unix)]
        {
            Self::start(command)
        }
    }

    fn start(command: &mut Command) -> Result<Self> {
        #[cfg(unix)]
        let marker = {
            use std::os::unix::process::CommandExt;
            let token = random_hex(16)?;
            command.process_group(0).env(TREE_TOKEN, &token);
            format!("{TREE_TOKEN}={token}")
        };
        let process = command
            .spawn()
            .with_context(|| format!("cannot start {}", shown(command)))?;
        Ok(Self {
            process,
            #[cfg(unix)]
            marker,
            job: None,
            stopped: false,
            closed: false,
        })
    }

    /// `attach` puts the started process in a job. On Windows it is still suspended then.
    #[cfg(any(windows, test))]
    pub fn spawn_in(
        command: &mut Command,
        attach: impl FnOnce(u32) -> Result<Box<dyn Job>>,
    ) -> Result<Self> {
        let mut tree = Self::start(command)?;
        match attach(tree.process.id()) {
            Ok(job) => {
                tree.job = Some(job);
                Ok(tree)
            }
            Err(error) => {
                let _ = tree.process.kill();
                let _ = tree.process.wait();
                Err(error)
            }
        }
    }

    /// Processes of this tree that are still running.
    pub fn survivors(&self) -> Result<Vec<String>> {
        if let Some(job) = &self.job {
            return job.members();
        }
        #[cfg(unix)]
        {
            let rows = ps()?;
            let owned = self.owned(&rows);
            let group = self.process.id();
            let left = rows
                .iter()
                .filter(|row| row.group == group || owned.contains(&row.pid));
            Ok(left.map(Running::line).collect())
        }
        #[cfg(not(unix))]
        bail!("the process is in no job object")
    }

    /// Processes that are still in the process group of this tree.
    #[cfg(unix)]
    fn group_members(&self) -> Result<Vec<String>> {
        let group = self.process.id();
        let rows = ps()?;
        let left = rows.iter().filter(|row| row.group == group);
        Ok(left.map(Running::line).collect())
    }

    /// The processes of this user in `rows` that provably belong to this tree: each one that
    /// carries its token, and everything that those started. Chromium blanks the environment
    /// of its helper processes, so only their parent shows whose they are.
    #[cfg(unix)]
    fn owned(&self, rows: &[Running]) -> BTreeSet<u32> {
        // SAFETY: geteuid takes nothing, touches no memory and cannot fail.
        let user = unsafe { libc::geteuid() };
        let ours = |row: &&Running| row.user == user && row.pid != std::process::id();
        let marked = |row: &&Running| {
            let environment = environment(row.pid);
            let mut entries = environment.split(|byte| *byte == 0);
            entries.any(|entry| entry == self.marker.as_bytes())
        };
        let pids = rows.iter().filter(ours).filter(marked).map(|row| row.pid);
        let mut owned: BTreeSet<u32> = pids.collect();
        loop {
            let children = rows
                .iter()
                .filter(ours)
                .filter(|row| owned.contains(&row.parent) && !owned.contains(&row.pid));
            let children: Vec<u32> = children.map(|row| row.pid).collect();
            if children.is_empty() {
                return owned;
            }
            owned.extend(children);
        }
    }

    /// Kill what has left the process group, one proven process at a time.
    ///
    /// All of them are frozen first. A frozen process starts nothing and stays the parent of
    /// its children, so none of them can get away while the others are killed.
    #[cfg(unix)]
    fn kill_owned(&self, limit: Duration) -> Result<()> {
        let deadline = Instant::now() + limit;
        loop {
            let rows = ps()?;
            let owned = self.owned(&rows);
            if owned.is_empty() {
                return Ok(());
            }
            let late = Instant::now() >= deadline;
            let frozen = |row: &Running| row.frozen || !owned.contains(&row.pid);
            let signal = if late || rows.iter().all(frozen) {
                libc::SIGKILL
            } else {
                libc::SIGSTOP
            };
            for pid in owned {
                signal_process(pid, signal)?;
            }
            if late {
                return Ok(());
            }
            thread::sleep(Duration::from_millis(20));
        }
    }

    #[cfg(unix)]
    fn signal(&self, signal: libc::c_int) -> Result<()> {
        signal_group(self.process.id(), signal)
    }

    pub fn stop(&mut self) -> Result<()> {
        self.stop_within(Duration::from_secs(30), Duration::from_secs(5))
    }

    /// Stop every process of the tree and wait until none is left; fail if one survives.
    ///
    /// POSIX gets SIGTERM, then SIGKILL for whatever is still in the group after `grace`,
    /// even when the launcher itself has already exited. What has left the group gets
    /// SIGKILL after that.
    pub fn stop_within(&mut self, limit: Duration, grace: Duration) -> Result<()> {
        if let Some(job) = &self.job {
            job.terminate()?;
        } else {
            #[cfg(unix)]
            {
                self.signal(libc::SIGTERM)?;
                wait_for(&mut self.process, grace)?;
                if !wait_until_empty(|| self.group_members(), grace)?.is_empty() {
                    self.signal(libc::SIGKILL)?;
                }
                self.kill_owned(grace)?;
            }
            #[cfg(not(unix))]
            let _ = grace;
        }
        if wait_for(&mut self.process, limit)?.is_none() {
            bail!(
                "pid {} did not exit after it was stopped",
                self.process.id()
            );
        }
        let left = wait_until_empty(|| self.survivors(), limit)?;
        if !left.is_empty() {
            bail!(
                "processes of the stopped program are still running:\n{}",
                left.join("\n")
            );
        }
        self.stopped = true;
        Ok(())
    }

    /// Release the job after every check that reads it; a second call does nothing.
    pub fn close(&mut self) -> Result<()> {
        match &mut self.job {
            Some(job) if !self.closed => {
                self.closed = true;
                job.close()
            }
            _ => Ok(()),
        }
    }
}

impl Drop for ProcessTree {
    /// A failure between the start and the stop leaves no program behind, also when the
    /// first program has already ended and only what it started still runs.
    fn drop(&mut self) {
        if !self.stopped {
            let _ = self.stop();
        }
        let _ = self.close();
    }
}

#[cfg(unix)]
fn signal_group(group: u32, signal: libc::c_int) -> Result<()> {
    let group = libc::pid_t::try_from(group)?;
    // SAFETY: killpg takes two integers and touches no memory of this process.
    if unsafe { libc::killpg(group, signal) } != 0 {
        let error = std::io::Error::last_os_error();
        if error.raw_os_error() != Some(libc::ESRCH) {
            return Err(error).context(format!("cannot signal process group {group}"));
        }
    }
    Ok(())
}

#[cfg(unix)]
fn signal_process(pid: u32, signal: libc::c_int) -> Result<()> {
    let pid = libc::pid_t::try_from(pid)?;
    // SAFETY: kill takes two integers and touches no memory of this process.
    if unsafe { libc::kill(pid, signal) } != 0 {
        let error = std::io::Error::last_os_error();
        if error.raw_os_error() != Some(libc::ESRCH) {
            return Err(error).context(format!("cannot signal process {pid}"));
        }
    }
    Ok(())
}

/// The form in which two paths of one file compare equal.
fn same_case(text: &str) -> String {
    if cfg!(windows) {
        text.to_lowercase().replace('/', "\\")
    } else {
        text.to_owned()
    }
}

/// `path` without links, as a command line shows it: Windows adds no `\\?\` there.
/// An error if it does not lead to a file or folder.
pub fn canonical(path: &Path) -> std::io::Result<PathBuf> {
    let real = path.canonicalize()?;
    Ok(
        match real.to_str().and_then(|text| text.strip_prefix(r"\\?\")) {
            Some(plain) => plain.into(),
            None => real,
        },
    )
}

/// The canonical form of `path`, or `path` itself if it has none.
pub fn resolved(path: &Path) -> PathBuf {
    canonical(path).unwrap_or_else(|_| path.to_owned())
}

/// Running processes as lines that start with the process id.
#[cfg(unix)]
fn listing() -> Result<Vec<String>> {
    Ok(ps()?.iter().map(Running::line).collect())
}

#[cfg(windows)]
fn listing() -> Result<Vec<String>> {
    let script = "$ErrorActionPreference = 'Stop'; Get-CimInstance Win32_Process | ForEach-Object \
                  { \"$($_.ProcessId) $($_.ExecutablePath) $($_.CommandLine)\" }";
    let mut command = Command::new("powershell");
    command.args(["-NoProfile", "-NonInteractive", "-Command", script]);
    let lines: Vec<String> = run(&mut command)?.lines().map(str::to_owned).collect();
    let this = std::process::id().to_string();
    if !lines
        .iter()
        .any(|line| line.split(' ').next() == Some(&this))
    {
        bail!("Win32_Process did not list this process, so it cannot prove which are left");
    }
    Ok(lines)
}

/// Whether a command line names a path under `root`.
fn names(root: &Path) -> impl Fn(&str) -> bool {
    let roots = [root.to_owned(), resolved(root)].map(|r| same_case(&r.to_string_lossy()));
    move |line| roots.iter().any(|root| same_case(line).contains(root))
}

/// Running processes whose program or command line lies under `root`, one line each.
pub fn running_from(root: &Path) -> Result<Vec<String>> {
    let under_root = names(root);
    let mut lines = listing()?;
    lines.retain(|line| under_root(line));
    Ok(lines.iter().map(|line| line.trim().to_owned()).collect())
}

/// Fail if a process started from `root` outlived its test, after `grace` to exit.
pub fn assert_none_running(root: &Path, grace: Duration) -> Result<()> {
    let left = wait_until_empty(|| running_from(root), grace)?;
    if !left.is_empty() {
        bail!(
            "processes from {} are still running:\n{}",
            root.display(),
            left.join("\n")
        );
    }
    Ok(())
}

#[cfg(windows)]
mod windows {
    use std::ffi::c_void;
    use std::io::Error;
    use std::ptr::null;

    use anyhow::{Result, bail};
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, NTSTATUS};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectBasicProcessIdList,
        JobObjectExtendedLimitInformation, QueryInformationJobObject, SetInformationJobObject,
        TerminateJobObject,
    };
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_SET_QUOTA, PROCESS_SUSPEND_RESUME, PROCESS_TERMINATE,
    };

    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn NtResumeProcess(process: HANDLE) -> NTSTATUS;
    }

    /// JOBOBJECT_BASIC_PROCESS_ID_LIST with room for every process a test can start.
    #[repr(C)]
    struct ProcessIds {
        assigned: u32,
        listed: u32,
        ids: [usize; 1024],
    }

    /// A handle that is closed with its owner.
    struct Handle(HANDLE);

    impl Drop for Handle {
        fn drop(&mut self) {
            // SAFETY: the handle is open and owned here, and nothing uses it after this.
            unsafe { CloseHandle(self.0) };
        }
    }

    fn check(ok: bool, call: &str) -> Result<()> {
        if !ok {
            bail!("{call} failed: {}", Error::last_os_error());
        }
        Ok(())
    }

    /// A job object whose processes die when it is terminated or closed.
    pub struct JobObject(Option<Handle>);

    impl JobObject {
        /// Put the suspended process `pid` in a new job, then let it run.
        pub fn new(pid: u32) -> Result<Self> {
            // SAFETY: every pointer is null or points to a live local of the size given with
            // it, and each handle is checked before use and closed by its owner.
            unsafe {
                let job = CreateJobObjectW(null(), null());
                check(!job.is_null(), "CreateJobObject")?;
                let job = Handle(job);
                let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
                limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                let ok = SetInformationJobObject(
                    job.0,
                    JobObjectExtendedLimitInformation,
                    (&raw const limits).cast::<c_void>(),
                    size_of_val(&limits) as u32,
                );
                check(ok != 0, "SetInformationJobObject")?;
                let access = PROCESS_TERMINATE | PROCESS_SET_QUOTA | PROCESS_SUSPEND_RESUME;
                let process = OpenProcess(access, 0, pid);
                check(!process.is_null(), "OpenProcess")?;
                let process = Handle(process);
                let ok = AssignProcessToJobObject(job.0, process.0);
                check(ok != 0, "AssignProcessToJobObject")?;
                let status = NtResumeProcess(process.0);
                if status != 0 {
                    bail!("NtResumeProcess failed with NTSTATUS {status:#010x}");
                }
                Ok(Self(Some(job)))
            }
        }

        fn handle(&self) -> Result<HANDLE> {
            match &self.0 {
                Some(job) => Ok(job.0),
                None => bail!("the job object is already closed"),
            }
        }
    }

    impl super::Job for JobObject {
        fn members(&self) -> Result<Vec<String>> {
            let handle = self.handle()?;
            let mut list = ProcessIds {
                assigned: 0,
                listed: 0,
                ids: [0; 1024],
            };
            // SAFETY: the handle is open, and the list is a live local of the given size.
            let ok = unsafe {
                QueryInformationJobObject(
                    handle,
                    JobObjectBasicProcessIdList,
                    (&raw mut list).cast::<c_void>(),
                    size_of_val(&list) as u32,
                    std::ptr::null_mut(),
                )
            };
            check(ok != 0, "QueryInformationJobObject")?;
            let ids = &list.ids[..list.listed as usize];
            Ok(ids.iter().map(|pid| format!("pid {pid}")).collect())
        }

        fn terminate(&self) -> Result<()> {
            // SAFETY: the handle is open.
            let ok = unsafe { TerminateJobObject(self.handle()?, 1) };
            check(ok != 0, "TerminateJobObject")
        }

        /// Close the job once; closing it again does nothing.
        fn close(&mut self) -> Result<()> {
            self.0 = None;
            Ok(())
        }
    }
}

#[cfg(test)]
pub mod tests;
