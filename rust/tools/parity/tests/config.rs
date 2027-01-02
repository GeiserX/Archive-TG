// SPDX-License-Identifier: GPL-3.0-or-later
//! Run the configuration loader of v10 as a program, and check what it was decided to do with
//! the settings of 9.x.
//!
//! Every value is synthetic. Each test has its own folder and a minimal environment, so no
//! real setting, credential or session reaches the program. Every `config` command must leave
//! that folder unchanged.
//!
//! The tests are ignored, because they need a built program. They fail, and never pass
//! quietly, without it, as root, or in a container, which forces container mode:
//!
//! ```sh
//! cd rust/tools
//! TA_UPGRADE_CLI=$PWD/../target/debug/telegram-archive TA_UPGRADE_ENTRYPOINTS=$PWD/../docker \
//!     cargo test -p ta-parity --test config -- --ignored
//! ```
#![cfg(unix)]

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::CString;
use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::Duration;

use regex::Regex;
use serde_json::{Value, json};
use ta_parity::files::{executable, sha256};
use ta_parity::run::run;
use tempfile::TempDir;

/// The schema revision in the marker of the database.
const REVISION: &str = "045";
const API_HASH: &str = "5eed5eed5eed5eed5eed5eed5eed5eed";
const PHONE: &str = "+15550142857";
const PHONE_MIDDLE: &str = "5501428";
const ACCOUNT_PHONE: &str = "+15550163749";
const CANARY: &str = "syncanary";
const MARKER: &str = ".telegram-archive-database.json";

const RENAMED_LISTS: [(&str, &str); 3] = [
    ("INCLUDE_CHAT_IDS", "GLOBAL_INCLUDE_CHAT_IDS"),
    ("EXCLUDE_CHAT_IDS", "GLOBAL_EXCLUDE_CHAT_IDS"),
    ("INCLUDE_FOLDER_IDS", "GLOBAL_INCLUDE_FOLDER_IDS"),
];
const IGNORED: [&str; 4] = [
    "LISTEN_ALBUMS",
    "AVATAR_REFRESH_HOURS",
    "MASS_OPERATION_BUFFER_DELAY",
    "ALEMBIC_CONFIG",
];

const MISMATCH: &str = "Viewer and backup database locations or revisions differ.";
const MATCHES: &str = "notice: The PostgreSQL host, port, database and schema revision match those the backup recorded. This check does not connect to PostgreSQL.";
const UNVERIFIED: &str = "The backup database location could not be verified.";
const LEGACY_PYTHON: &str = "Running the legacy Python command as archive-tg.";
const LEGACY_UVICORN: &str = "Running the legacy Uvicorn command as archive-tg viewer.";

/// Both roles of the program.
const ROLES: [&str; 2] = ["backup", "viewer"];

type Env = BTreeMap<String, String>;

fn with(env: &Env, more: &[(&str, &str)]) -> Env {
    let mut env = env.clone();
    env.extend(
        more.iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned())),
    );
    env
}

/// Link or copy the program, so that it never looks for settings in the checkout.
fn place(source: &Path, folder: &Path) -> PathBuf {
    fs::create_dir_all(folder).unwrap();
    let target = folder.join("telegram-archive");
    if fs::hard_link(source, &target).is_err() {
        fs::copy(source, &target).unwrap();
    }
    target
}

fn needed(name: &str) -> PathBuf {
    std::env::var_os(name)
        .map(PathBuf::from)
        .unwrap_or_else(|| panic!("{name} is not set"))
}

/// One copy of the program for all tests that run at the same time.
fn program() -> Arc<TempDir> {
    static SHARED: Mutex<Weak<TempDir>> = Mutex::new(Weak::new());
    let mut shared = SHARED.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(folder) = shared.upgrade() {
        return folder;
    }
    let source = needed("TA_UPGRADE_CLI");
    assert!(
        source.is_absolute() && executable(&source),
        "TA_UPGRADE_CLI must be the absolute path of a program"
    );
    // SAFETY: geteuid has no precondition.
    assert_ne!(
        unsafe { libc::geteuid() },
        0,
        "root reads and writes everything; use a normal user"
    );
    for marker in ["/.dockerenv", "/run/.containerenv"] {
        assert!(
            !Path::new(marker).exists(),
            "a container forces container mode; run this outside"
        );
    }
    let folder = Arc::new(tempfile::tempdir().unwrap());
    place(&source, folder.path());
    *shared = Arc::downgrade(&folder);
    folder
}

/// Kind, mode, size, time and content of everything below a folder. Nothing follows a link.
fn snapshot(root: &Path) -> BTreeMap<String, String> {
    fn add(root: &Path, path: &Path, found: &mut BTreeMap<String, String>) {
        let info = path.symlink_metadata().unwrap();
        let data = if info.is_file() && info.len() <= 4 << 20 {
            sha256(path).ok()
        } else {
            None
        };
        let entry = format!(
            "{:o} {} {}.{} {data:?}",
            info.mode(),
            info.len(),
            info.mtime(),
            info.mtime_nsec()
        );
        found.insert(
            path.strip_prefix(root).unwrap().display().to_string(),
            entry,
        );
        if info.is_dir() {
            for entry in fs::read_dir(path).unwrap() {
                add(root, &entry.unwrap().path(), found);
            }
        }
    }
    let mut found = BTreeMap::new();
    add(root, root, &mut found);
    found
}

/// What one run printed.
struct Done {
    what: String,
    code: Option<i32>,
    out: String,
    err: String,
}

impl Done {
    fn text(&self) -> String {
        format!("{}{}", self.out, self.err)
    }

    #[track_caller]
    fn code(&self, code: i32) -> &Self {
        assert_eq!(self.code, Some(code), "{}: {}", self.what, self.text());
        self
    }

    #[track_caller]
    fn out_has(&self, part: &str) -> &Self {
        assert!(
            self.out.contains(part),
            "{}: no {part:?} in {}",
            self.what,
            self.text()
        );
        self
    }

    #[track_caller]
    fn err_has(&self, part: &str) -> &Self {
        assert!(
            self.err.contains(part),
            "{}: no {part:?} in the errors: {}",
            self.what,
            self.text()
        );
        self
    }

    /// Neither output holds this.
    #[track_caller]
    fn lacks(&self, part: &str) -> &Self {
        assert!(
            !self.text().contains(part),
            "{}: {part:?} in {}",
            self.what,
            self.text()
        );
        self
    }

    /// The lines of the output that start like this.
    fn lines(&self, start: &str) -> Vec<&str> {
        self.out
            .lines()
            .filter(|line| line.starts_with(start))
            .collect()
    }

    fn json(&self) -> Value {
        serde_json::from_str(&self.out)
            .unwrap_or_else(|_| panic!("{}: no JSON: {}", self.what, self.text()))
    }

    /// The settings of `show --json` by their name.
    fn settings(&self) -> BTreeMap<String, Value> {
        let found = self.json()["settings"].as_array().cloned();
        let found = found.unwrap_or_else(|| panic!("{}: no settings: {}", self.what, self.text()));
        found
            .into_iter()
            .map(|item| (item["name"].as_str().unwrap().to_owned(), item))
            .collect()
    }

    /// The `.env` and the `telegram.env` part of what `migrate` printed.
    fn migrated(&self) -> (&str, &str) {
        self.out
            .split_once("# ===== telegram.env")
            .expect("both parts")
    }
}

/// A row of the table that `config docs` prints.
struct Row {
    used: String,
    kind: String,
    section: String,
}

/// One folder for one test.
struct Case {
    root: PathBuf,
    program: Arc<TempDir>,
    _folder: TempDir,
}

impl Drop for Case {
    fn drop(&mut self) {
        // A folder that a test closed could not be removed.
        for path in ["data", "data/backups"] {
            let _ = fs::set_permissions(self.root.join(path), fs::Permissions::from_mode(0o700));
        }
    }
}

/// One start of the program. The environment is exactly the one given.
struct Start<'a> {
    case: &'a Case,
    argv: Vec<PathBuf>,
    env: Env,
    cwd: PathBuf,
    container: bool,
    may_write: bool,
}

impl Start<'_> {
    /// Not in container mode.
    fn native(mut self) -> Self {
        self.container = false;
        self
    }

    fn program(mut self, file: &Path) -> Self {
        self.argv = vec![file.to_owned()];
        self
    }

    fn cwd(mut self, folder: &Path) -> Self {
        self.cwd = folder.to_owned();
        self
    }

    fn run(mut self, args: &[&str]) -> Done {
        if self.container {
            self.env.insert("TA_CONTAINER_MIGRATE".into(), "1".into());
        }
        let root = &self.case.root;
        let before = snapshot(root);
        let mut command = Command::new(&self.argv[0]);
        command
            .args(&self.argv[1..])
            .args(args)
            .current_dir(&self.cwd)
            .env_clear()
            .envs(&self.env);
        let ran = run(&mut command, Stdio::null(), Duration::from_secs(60)).unwrap();
        assert!(ran.code.is_some(), "{args:?} did not finish in 60 seconds");
        if !self.may_write {
            assert_eq!(snapshot(root), before, "{args:?} changed its folder");
        }
        Done {
            what: format!("{args:?}"),
            code: ran.code,
            out: ran.stdout,
            err: ran.stderr,
        }
    }

    /// `config` with these words.
    fn config(self, args: &[&str]) -> Done {
        self.run(&[&["config"], args].concat())
    }
}

impl Case {
    fn new() -> Self {
        let program = program();
        let folder = tempfile::tempdir().unwrap();
        // The program compares real paths, and the temporary folder of macOS is behind a link.
        let root = fs::canonicalize(folder.path()).unwrap();
        for name in ["home", "tmp", "work", "data"] {
            fs::create_dir(root.join(name)).unwrap();
        }
        Self {
            root,
            program,
            _folder: folder,
        }
    }

    fn path(&self, name: &str) -> String {
        self.root.join(name).display().to_string()
    }

    fn backups(&self) -> PathBuf {
        self.root.join("data/backups")
    }

    fn base(&self) -> Env {
        let (home, tmp, heartbeat) = (self.path("home"), self.path("tmp"), self.path("heartbeat"));
        with(
            &Env::new(),
            &[
                ("HOME", &home),
                ("TMPDIR", &tmp),
                ("PATH", "/usr/bin:/bin"),
                ("BACKUP_PATH", &self.path("data/backups")),
                ("HEARTBEAT_FILE", &heartbeat),
            ],
        )
    }

    fn backup(&self, more: &[(&str, &str)]) -> Env {
        let known = [
            ("TELEGRAM_API_ID", "12345"),
            ("TELEGRAM_API_HASH", API_HASH),
            ("TELEGRAM_PHONE", PHONE),
        ];
        with(&with(&self.base(), &known), more)
    }

    fn viewer(&self, more: &[(&str, &str)]) -> Env {
        with(
            &with(&self.base(), &[("ALLOW_ANONYMOUS_VIEWER", "true")]),
            more,
        )
    }

    /// The valid environment of a role.
    fn role(&self, role: &str, more: &[(&str, &str)]) -> Env {
        if role == "viewer" {
            self.viewer(more)
        } else {
            self.backup(more)
        }
    }

    fn write(&self, name: &str, content: impl AsRef<[u8]>) -> String {
        let path = self.root.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, content).unwrap();
        path.display().to_string()
    }

    fn fifo(&self, name: &str) -> String {
        let path = self.root.join(name);
        let text = CString::new(path.as_os_str().as_bytes()).unwrap();
        // SAFETY: the path is a valid C string that outlives the call.
        assert_eq!(unsafe { libc::mkfifo(text.as_ptr(), 0o600) }, 0);
        path.display().to_string()
    }

    fn binary(&self) -> PathBuf {
        self.program.path().join("telegram-archive")
    }

    /// The program in container mode, in the folder `work`.
    fn start(&self, env: &Env) -> Start<'_> {
        Start {
            case: self,
            argv: vec![self.binary()],
            env: env.clone(),
            cwd: self.root.join("work"),
            container: true,
            may_write: false,
        }
    }

    fn config(&self, args: &[&str], env: &Env) -> Done {
        self.start(env).config(args)
    }

    fn viewer_config(&self, args: &[&str], env: &Env) -> Done {
        self.start(env).run(&[&["viewer", "config"], args].concat())
    }

    fn role_config(&self, role: &str, args: &[&str], env: &Env) -> Done {
        if role == "viewer" {
            self.viewer_config(args, env)
        } else {
            self.config(args, env)
        }
    }

    /// The table of `config docs`, by the name of the setting.
    fn docs(&self) -> BTreeMap<String, Row> {
        let result = self.config(&["docs"], &self.base());
        result.code(0);
        let row =
            Regex::new(r"^\| `([^`]+)` \| (.*?) \| (backup, viewer|backup|viewer|—) \| ([^|]*) \|")
                .unwrap();
        let (mut rows, mut section) = (BTreeMap::new(), String::new());
        for line in result.out.lines() {
            if let Some(title) = line.strip_prefix("## ") {
                section = title.trim().to_owned();
            } else if let Some(found) = row.captures(line) {
                let (used, kind) = (found[3].to_owned(), found[4].to_owned());
                rows.insert(
                    found[1].to_owned(),
                    Row {
                        used,
                        kind,
                        section: section.clone(),
                    },
                );
            }
        }
        assert!(!rows.is_empty(), "config docs has no table");
        rows
    }

    /// The names that only this role uses.
    fn only(&self, role: &str) -> BTreeSet<String> {
        let rows = self
            .docs()
            .into_iter()
            .filter(|(name, row)| row.used == role && !name.contains('<'));
        let names: BTreeSet<_> = rows.map(|(name, _)| name).collect();
        assert!(!names.is_empty());
        names
    }
}

fn no_common(shown: &BTreeMap<String, Value>, names: &BTreeSet<String>) {
    let common: Vec<_> = shown.keys().filter(|name| names.contains(*name)).collect();
    assert!(common.is_empty(), "{common:?}");
}

// The commands.

#[test]
#[ignore = "needs TA_UPGRADE_CLI"]
fn version_and_docs_need_no_settings() {
    let case = Case::new();
    let bare = with(&Env::new(), &[("PATH", "/usr/bin:/bin")]);
    let version = case.start(&bare).run(&["--version"]);
    assert!(
        version.code(0).out.starts_with("Archive-TG "),
        "{}",
        version.out
    );
    let clean = case.config(&["docs"], &case.base());
    let broken = case.config(
        &["docs"],
        &with(
            &case.base(),
            &[("BATCH_SIZE", "broken"), ("CHAT_IDS", "abc")],
        ),
    );
    clean.code(0).out_has("# Environment variables");
    assert_eq!(clean.out, broken.out);
}

#[test]
#[ignore = "needs TA_UPGRADE_CLI"]
fn docs_hold_the_v10_names_and_list_ignored_names() {
    let table = Case::new().docs();
    for (old, new) in RENAMED_LISTS
        .into_iter()
        .chain([("DATABASE_PATH", "DB_PATH"), ("DATABASE_DIR", "DB_PATH")])
    {
        assert!(table.contains_key(new), "{new}");
        assert!(
            !table.contains_key(old),
            "{old} must not be documented as a v10 setting"
        );
    }
    for name in IGNORED {
        assert_eq!(table[name].section, "Ignored names", "{name}");
    }
    for name in [
        "TELEGRAM_API_HASH",
        "VIEWER_PASSWORD",
        "DATABASE_URL",
        "OIDC_CLIENT_SECRET",
    ] {
        assert!(
            table[name].kind.contains("secret") && table[name].kind.contains("_FILE"),
            "{name}"
        );
    }
    assert!(table.contains_key("TG_ACCOUNT_<N>_API_HASH"));
}

#[test]
#[ignore = "needs TA_UPGRADE_CLI"]
fn usage_mistakes_exit_two() {
    let case = Case::new();
    let env = case.backup(&[]);
    for args in [
        &["check", "--for", "8"][..],
        &["check", "--for"],
        &["check", "--loose"],
        &["show", "--yaml"],
        &["migrate", "--write"],
        &["docs", "extra"],
        &["unknown"],
    ] {
        assert_eq!(case.config(args, &env).code(2).out, "", "{args:?}");
    }
    case.start(&env)
        .run(&[
            "--env-file",
            "a.env",
            "--env-file",
            "b.env",
            "config",
            "check",
        ])
        .code(2);
    case.start(&case.viewer(&[]))
        .run(&["viewer", "unexpected"])
        .code(2);
}

#[test]
#[ignore = "needs TA_UPGRADE_CLI"]
fn help_exits_zero() {
    let case = Case::new();
    for args in [&["--help"][..], &["check", "--help"], &["help"]] {
        case.config(args, &case.backup(&[]))
            .code(0)
            .out_has("usage: archive-tg config");
    }
}

// The exit codes of `check`.

#[test]
#[ignore = "needs TA_UPGRADE_CLI"]
fn valid_warning_and_strict() {
    let case = Case::new();
    case.config(&["check"], &case.backup(&[]))
        .code(0)
        .out_has("config check (backup): valid (0 errors");
    let env = case.backup(&[("LISTEN_ALBUMS", "garbage")]);
    case.config(&["check"], &env)
        .code(0)
        .out_has("warning: LISTEN_ALBUMS is ignored in v10. Remove it.");
    case.config(&["check", "--strict"], &env)
        .code(1)
        .out_has("invalid under --strict");
}

#[test]
#[ignore = "needs TA_UPGRADE_CLI"]
fn session_name_requires_a_filename_before_startup() {
    let case = Case::new();
    case.config(&["check"], &case.backup(&[])).code(0);
    for name in ["", "work/", ".", "..", "work/.", "work/.."] {
        let result = case.config(&["check"], &case.backup(&[("SESSION_NAME", name)]));
        assert!(result.code(1).text().contains("SESSION_NAME"), "{name:?}");
    }
}

#[test]
#[ignore = "needs TA_UPGRADE_CLI"]
fn backup_check_requires_credentials() {
    let case = Case::new();
    case.config(&["check"], &case.base())
        .code(1)
        .out_has("missing required Telegram credentials");
}

#[test]
#[ignore = "needs TA_UPGRADE_CLI"]
fn ignored_names_with_bad_values_do_not_stop_startup() {
    let case = Case::new();
    for role in ROLES {
        let env = case.role(role, &IGNORED.map(|name| (name, "not a valid value")));
        let result = case.role_config(role, &["check"], &env);
        result.code(0);
        for name in IGNORED {
            result.out_has(&format!("{name} is ignored in v10"));
        }
    }
}

// Each role checks only what it uses.

#[test]
#[ignore = "needs TA_UPGRADE_CLI"]
fn backup_never_validates_viewer_settings() {
    let case = Case::new();
    let env = case.backup(&[
        ("AUTH_SESSION_DAYS", "abc"),
        ("MAX_WS_CONNECTIONS", "-1"),
        ("MAX_WS_SUBSCRIPTIONS_PER_CONNECTION", "x"),
        ("ALLOW_ANONYMOUS_VIEWER", "1"),
        ("TRUST_PROXY_HEADERS", "yes"),
        ("OIDC_ISSUER", "https://id.invalid"),
    ]);
    let result = case.config(&["check"], &env);
    result.code(0);
    for name in [
        "AUTH_SESSION_DAYS",
        "MAX_WS",
        "ALLOW_ANONYMOUS_VIEWER",
        "TRUST_PROXY_HEADERS",
        "OIDC",
    ] {
        result.lacks(name);
    }
}

#[test]
#[ignore = "needs TA_UPGRADE_CLI"]
fn viewer_never_validates_backup_settings() {
    let case = Case::new();
    let env = case.viewer(&[
        ("BATCH_SIZE", "bad"),
        ("DELETION_MODE", "maybe"),
        ("CHAT_IDS", "abc"),
        ("SCHEDULE", "not cron"),
        ("TG_ACCOUNT_1_API_ID", "x"),
        ("TG_ACCOUNT_3_LABEL", "gap"),
        ("TELEGRAM_PROXY_TYPE", "socks5"),
    ]);
    let result = case.viewer_config(&["check"], &env);
    result.code(0).out_has("config check (viewer): valid");
    for name in [
        "BATCH_SIZE",
        "DELETION_MODE",
        "CHAT_IDS",
        "SCHEDULE",
        "TG_ACCOUNT_",
        "PROXY",
    ] {
        result.lacks(&format!("error: {name}"));
    }
}

#[test]
#[ignore = "needs TA_UPGRADE_CLI"]
fn each_role_reports_its_own_problems() {
    let case = Case::new();
    let viewer = case.viewer(&[("AUTH_SESSION_DAYS", "abc")]);
    case.viewer_config(&["check"], &viewer)
        .code(1)
        .out_has("AUTH_SESSION_DAYS");
    case.config(&["check"], &case.backup(&[("BATCH_SIZE", "bad")]))
        .code(1)
        .out_has("BATCH_SIZE");
}

#[test]
#[ignore = "needs TA_UPGRADE_CLI"]
fn shared_settings_are_checked_by_both_roles() {
    let case = Case::new();
    for role in ROLES {
        let check = |more| case.role_config(role, &["check"], &case.role(role, &[more]));
        check(("DATABASE_TIMEOUT", "loud"))
            .code(0)
            .out_has("DATABASE_TIMEOUT is invalid. Using 60.");
        check(("DB_ECHO", "1")).code(1).out_has("DB_ECHO");
    }
}

#[test]
#[ignore = "needs TA_UPGRADE_CLI"]
fn only_the_backup_reads_log_level() {
    let case = Case::new();
    let loud = [("LOG_LEVEL", "loud")];
    case.config(&["check"], &case.backup(&loud))
        .code(0)
        .out_has("LOG_LEVEL is invalid. Using INFO.");
    case.viewer_config(&["check"], &case.viewer(&loud))
        .code(0)
        .lacks("LOG_LEVEL");
}

#[test]
#[ignore = "needs TA_UPGRADE_CLI"]
fn show_all_lists_only_the_settings_of_the_role() {
    let case = Case::new();
    let all = ["show", "--all", "--json"];
    let viewer = case.viewer_config(&all, &case.viewer(&[])).settings();
    let backup = case.config(&all, &case.backup(&[])).settings();
    no_common(&viewer, &case.only("backup"));
    no_common(&backup, &case.only("viewer"));
    for (shown, name) in [(&viewer, "AUTH_SESSION_DAYS"), (&backup, "BATCH_SIZE")] {
        assert!(
            shown.contains_key("BACKUP_PATH") && shown.contains_key(name),
            "{name}"
        );
    }
}

#[test]
#[ignore = "needs TA_UPGRADE_CLI"]
fn booleans_that_9x_read_as_false_stop_startup() {
    let case = Case::new();
    for (role, name) in [
        ("viewer", "ALLOW_ANONYMOUS_VIEWER"),
        ("viewer", "TRUST_PROXY_HEADERS"),
        ("backup", "DB_ECHO"),
    ] {
        let check =
            |value: &str| case.role_config(role, &["check"], &case.role(role, &[(name, value)]));
        for (value, shown) in [
            ("1", "1"),
            ("yes", "yes"),
            ("on", "on"),
            (" TRUE ", "\" TRUE \""),
        ] {
            let message = format!(
                "{name}={shown}: 9.x read this value as false; set true or false explicitly."
            );
            check(value).code(1).out_has(&message);
        }
        for value in ["true", "TRUE", "false", "0", "no", ""] {
            check(value).lacks("9.x read this value as false");
        }
    }
}

#[test]
#[ignore = "needs TA_UPGRADE_CLI"]
fn secure_cookies_keeps_three_states() {
    let case = Case::new();
    for value in ["true", "false", "0", "auto", ""] {
        case.viewer_config(&["check"], &case.viewer(&[("SECURE_COOKIES", value)]))
            .code(0);
    }
}

#[test]
#[ignore = "needs TA_UPGRADE_CLI"]
fn viewer_cross_checks() {
    let case = Case::new();
    let check = |more: &[(&str, &str)]| case.viewer_config(&["check"], &case.viewer(more));
    check(&[("VIEWER_USERNAME", "synthetic")]).out_has("Set VIEWER_PASSWORD with VIEWER_USERNAME.");
    // As in 9.x, an incomplete OIDC setup leaves single sign-on off and password login on, so
    // it is a warning and not an error.
    let result = check(&[("OIDC_ISSUER", "https://id.invalid")]);
    let warning = "OIDC_* is set but incomplete, single sign-on is OFF; \
                   missing: OIDC_CLIENT_ID, OIDC_CLIENT_SECRET, OIDC_REDIRECT_URI";
    assert!(result.code(0).text().contains(warning), "{}", result.text());
    // The Compose file of 9.x passes every name, and gives three optional ones a default.
    check(&[
        ("OIDC_ISSUER", ""),
        ("OIDC_CLIENT_ID", ""),
        ("OIDC_CLIENT_SECRET", ""),
        ("OIDC_REDIRECT_URI", ""),
        ("OIDC_ADMIN_USERS", ""),
        ("OIDC_USER_MAP", ""),
        ("OIDC_SCOPES", "openid email profile"),
        ("OIDC_USERNAME_CLAIM", "email"),
        ("OIDC_DEFAULT_ACCESS", "none"),
    ])
    .code(0)
    .lacks("OIDC");
    fs::create_dir(case.root.join("data/session")).unwrap();
    check(&[])
        .code(0)
        .lacks("The viewer can see a session directory.");
    case.write("data/session/telegram_backup.session", "");
    check(&[]).out_has("The viewer can see a session directory.");
}

// Renamed settings.

fn warned(result: &Done, part: &str) -> bool {
    let warnings = result.json()["warnings"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    warnings
        .iter()
        .any(|warning| warning.as_str().unwrap_or_default().contains(part))
}

#[test]
#[ignore = "needs TA_UPGRADE_CLI"]
fn list_renames_follow_9x_priority() {
    let case = Case::new();
    for (old, new) in RENAMED_LISTS {
        let show = |more: &[(&str, &str)]| case.config(&["show", "--json"], &case.backup(more));
        let alone = show(&[(old, "11,12,13")]);
        let shown = alone.code(0).settings();
        assert_eq!(shown[new]["count"], 3, "{old}");
        assert!(
            shown[new]["source"]
                .as_str()
                .unwrap()
                .contains(&format!("{old} (renamed")),
            "{old}"
        );
        assert!(!shown.contains_key(old), "{old}");
        assert!(
            warned(&alone, &format!("Translated {old} to {new}")),
            "{old}"
        );

        let both = show(&[(old, "11"), (new, "21,22")]);
        let entry = &both.settings()[new];
        assert_eq!(
            (&entry["count"], &entry["source"]),
            (&json!(2), &json!("environment")),
            "{old}"
        );
        assert!(
            warned(&both, &format!("Ignoring {old}. Use {new}")),
            "{old}"
        );

        assert_eq!(
            show(&[(old, "11"), (new, "")]).settings()[new]["count"],
            1,
            "{old}"
        );
    }
}

#[test]
#[ignore = "needs TA_UPGRADE_CLI"]
fn database_renames_follow_9x_priority() {
    let case = Case::new();
    let at = |name: &str| case.path(&format!("work/{name}"));
    let (dir, picked, old, kept) = (at("dir"), at("picked.db"), at("old.db"), at("kept.db"));
    let (unused, new) = (at("unused.db"), at("new.db"));
    let in_dir = at("dir/telegram_backup.db");
    let cases: [(&[(&str, &str)], &str); 4] = [
        (&[("DATABASE_DIR", &dir), ("DB_PATH", &unused)], &in_dir),
        (
            &[
                ("DATABASE_PATH", &picked),
                ("DATABASE_DIR", &dir),
                ("DB_PATH", "x.db"),
            ],
            &picked,
        ),
        (&[("DATABASE_PATH", &old), ("DB_PATH", &new)], &old),
        (&[("DATABASE_DIR", ""), ("DB_PATH", &kept)], &kept),
    ];
    for role in ROLES {
        for (values, expected) in cases {
            let result = case.role_config(role, &["show", "--json"], &case.role(role, values));
            let shown = result.code(0).settings();
            assert_eq!(shown["DB_PATH"]["value"], expected, "{role} {values:?}");
            assert!(
                !shown.contains_key("DATABASE_DIR") && !shown.contains_key("DATABASE_PATH"),
                "{role} {values:?}"
            );
        }
    }
}

#[test]
#[ignore = "needs TA_UPGRADE_CLI"]
fn migrate_writes_only_v10_names() {
    let case = Case::new();
    let env = case.backup(&[
        ("INCLUDE_CHAT_IDS", "1,2"),
        ("EXCLUDE_CHAT_IDS", "3"),
        ("INCLUDE_FOLDER_IDS", "4"),
        ("DATABASE_DIR", &case.path("work/db")),
    ]);
    let result = case.config(&["migrate"], &env);
    result.code(0);
    for (old, new) in RENAMED_LISTS {
        assert!(result.lines(&format!("{old}=")).is_empty(), "{old}");
        assert!(!result.lines(&format!("{new}=")).is_empty(), "{new}");
    }
    result.out_has("GLOBAL_INCLUDE_CHAT_IDS=1,2");
    result.out_has(&format!(
        "DB_PATH={}",
        case.path("work/db/telegram_backup.db")
    ));
    result.out_has("# was DATABASE_DIR (renamed");
    assert!(result.lines("DATABASE_DIR=").is_empty());
}

#[test]
#[ignore = "needs TA_UPGRADE_CLI"]
fn renamed_targets_survive_a_rollback() {
    let case = Case::new();
    let env = case.backup(&[
        ("INCLUDE_CHAT_IDS", "1"),
        ("DATABASE_DIR", &case.path("work")),
    ]);
    let message = "rollback: 9.14.2 and later 9.x (including 9.15.x) read every setting here";
    case.config(&["check", "--for", "9"], &env)
        .code(0)
        .out_has(message);
}

#[test]
#[ignore = "needs TA_UPGRADE_CLI"]
fn old_names_through_files() {
    let case = Case::new();
    let ids = case.write("secrets/include", "5\n6\n");
    let result = case.config(
        &["show", "--json"],
        &case.backup(&[("INCLUDE_CHAT_IDS_FILE", &ids)]),
    );
    let entry = &result.code(0).settings()["GLOBAL_INCLUDE_CHAT_IDS"];
    assert_eq!(entry["count"], 2);
    assert!(
        entry["source"]
            .as_str()
            .unwrap()
            .contains("INCLUDE_CHAT_IDS_FILE")
    );
    let result = case.config(&["check"], &case.backup(&[("DATABASE_DIR_FILE", &ids)]));
    result.code(1).out_has("DATABASE_DIR_FILE is unsupported");
}

// One report for all problems.

#[test]
#[ignore = "needs TA_UPGRADE_CLI"]
fn one_report_names_every_problem() {
    let case = Case::new();
    let env = case.backup(&[
        ("BATCH_SIZE", "bad"),
        ("DELETION_MODE", "maybe"),
        ("CHAT_IDS", "1,abc"),
        ("TG_ACCOUNT_1_API_ID", "x"),
        ("TG_ACCOUNT_3_LABEL", "gap"),
        ("GROUPS_INCLUDE_CHAT_IDS_FILE", "relative/path"),
        ("BATCH_SIZE_FILE", &case.path("work")),
    ]);
    let result = case.config(&["check"], &env);
    result.code(1);
    for name in [
        "BATCH_SIZE",
        "DELETION_MODE",
        "CHAT_IDS",
        "TG_ACCOUNT_1_API_HASH",
        "TG_ACCOUNT_1_PHONE_NUMBER",
        "TG_ACCOUNT_2_API_ID",
        "TG_ACCOUNT_3_API_HASH",
        "GROUPS_INCLUDE_CHAT_IDS_FILE",
        "BATCH_SIZE_FILE is unsupported",
    ] {
        result.out_has(name);
    }
    assert_eq!(
        result.lines("config check (backup): invalid").len(),
        1,
        "{}",
        result.out
    );
    assert!(result.lines("error: ").len() >= 8, "{}", result.out);
}

#[test]
#[ignore = "needs TA_UPGRADE_CLI"]
fn viewer_groups_its_problems() {
    let case = Case::new();
    let env = case.viewer(&[
        ("AUTH_SESSION_DAYS", "x"),
        ("MAX_WS_CONNECTIONS", "-2"),
        ("VIEWER_PORT", "0"),
        ("OIDC_ISSUER", "https://id.invalid"),
        ("VIEWER_PASSWORD_FILE", &case.path("absent")),
    ]);
    let result = case.viewer_config(&["check"], &env);
    result.code(1);
    for name in [
        "AUTH_SESSION_DAYS",
        "MAX_WS_CONNECTIONS",
        "VIEWER_PORT",
        "OIDC_CLIENT_ID",
        "VIEWER_PASSWORD_FILE",
    ] {
        result.out_has(name);
    }
}

#[test]
#[ignore = "needs TA_UPGRADE_CLI"]
fn an_incomplete_proxy_does_not_hide_later_problems() {
    let case = Case::new();
    let cases: [(&[(&str, &str)], &str); 2] = [
        (
            &[
                ("TELEGRAM_PROXY_TYPE", "socks5"),
                ("ENABLE_LISTENER", "maybe"),
            ],
            "ENABLE_LISTENER",
        ),
        (
            &[
                ("TELEGRAM_PROXY_TYPE", "mtproxy"),
                ("TELEGRAM_PROXY_ADDR", "proxy.invalid"),
                ("TELEGRAM_PROXY_PORT", "443"),
                ("LOG_CHAT_TITLES", "maybe"),
            ],
            "LOG_CHAT_TITLES",
        ),
    ];
    for (values, later) in cases {
        case.config(&["check"], &case.backup(values))
            .code(1)
            .out_has("TELEGRAM_PROXY")
            .out_has(later);
    }
}

// Names that are no setting.

#[test]
#[ignore = "needs TA_UPGRADE_CLI"]
fn close_names_get_a_hint() {
    let case = Case::new();
    for role in ROLES {
        let env = case.role(
            role,
            &[("LISTEN_DELETION", "true"), ("VIEWER_PASWORD", "x")],
        );
        case.role_config(role, &["check"], &env)
            .code(0)
            .out_has("LISTEN_DELETION is not a setting. Did you mean LISTEN_DELETIONS?")
            .out_has("VIEWER_PASWORD is not a setting. Did you mean VIEWER_PASSWORD?");
    }
}

#[test]
#[ignore = "needs TA_UPGRADE_CLI"]
fn foreign_names_stay_quiet() {
    let case = Case::new();
    let names = [
        ("SYNTHETIC_UNRELATED_NAME", "1"),
        ("LANG", "C"),
        ("HOSTNAME", "box"),
        ("lower_case_name", "1"),
    ];
    let result = case.config(&["check"], &case.backup(&names));
    result.code(0);
    for (name, _) in names {
        result.lacks(name);
    }
}

#[test]
#[ignore = "needs TA_UPGRADE_CLI"]
fn account_names_keep_their_strict_check() {
    let case = Case::new();
    for name in [
        "TG_ACCOUNT_1_API_HASHH",
        "TG_ACCOUNT_01_API_ID",
        "TG_ACCOUNT_X_API_ID",
    ] {
        case.config(&["check"], &case.backup(&[(name, "1")]))
            .code(1)
            .out_has(name);
        case.viewer_config(&["check"], &case.viewer(&[(name, "1")]))
            .code(0);
    }
}

#[test]
#[ignore = "needs TA_UPGRADE_CLI"]
fn file_suffix_on_a_setting_without_file_support() {
    let case = Case::new();
    let path = case.write("value", "7\n");
    let result = case.config(&["check"], &case.backup(&[("BATCH_SIZE_FILE", &path)]));
    result
        .code(1)
        .out_has("BATCH_SIZE_FILE is unsupported. Set BATCH_SIZE directly.");
}

// Neither role reads the secrets of the other.

/// An env file of 9.x that both containers read, with files the viewer cannot open.
fn unsplit(case: &Case) -> Env {
    let fifo = case.fifo("data/fifo");
    fs::create_dir(case.root.join("data/directory")).unwrap();
    case.viewer(&[
        ("TELEGRAM_API_ID", "12345"),
        ("TELEGRAM_API_HASH", &format!("{CANARY}-hash")),
        ("TELEGRAM_PHONE", PHONE),
        ("TELEGRAM_PROXY_PASSWORD_FILE", &fifo),
        ("TELEGRAM_PHONE_CODE_HASH_FILE", &case.path("absent")),
        ("TG_ACCOUNT_1_API_HASH_FILE", &case.path("data/directory")),
        ("TG_ACCOUNT_1_API_ID", "1001"),
        ("TG_ACCOUNT_1_PHONE_NUMBER", ACCOUNT_PHONE),
        ("EVENT_WEBHOOK_URL_FILE", "relative/never/read"),
        ("TRANSCRIPTION_API_KEY", &format!("{CANARY}-key")),
        ("BATCH_SIZE", "bad"),
        ("CHAT_IDS_FILE", &fifo),
    ])
}

#[test]
#[ignore = "needs TA_UPGRADE_CLI"]
fn viewer_never_reads_backup_inputs() {
    let case = Case::new();
    let result = case.viewer_config(&["check"], &unsplit(&case));
    assert!(result.code(0).lines("error: ").is_empty(), "{}", result.out);
    for name in [
        "TELEGRAM_API_HASH",
        "TELEGRAM_PROXY_PASSWORD_FILE",
        "TG_ACCOUNT_1_API_HASH_FILE",
        "TRANSCRIPTION_API_KEY",
    ] {
        result.out_has(&format!("{name} reached the viewer"));
    }
    result.lacks("BATCH_SIZE").lacks(CANARY).lacks(PHONE_MIDDLE);
}

#[test]
#[ignore = "needs TA_UPGRADE_CLI"]
fn viewer_output_holds_no_backup_names() {
    let case = Case::new();
    let env = unsplit(&case);
    let mut backup_only = case.docs();
    backup_only.retain(|_, row| row.used == "backup");
    for args in [&["show", "--json"][..], &["show", "--all", "--json"]] {
        for name in case.viewer_config(args, &env).settings().keys() {
            assert!(
                !backup_only.contains_key(name) && !name.starts_with("TG_ACCOUNT_"),
                "{args:?}: {name}"
            );
        }
    }
    let result = case.viewer_config(&["migrate"], &env);
    assert!(
        result.code(0).migrated().1.contains("# (nothing to set)"),
        "{}",
        result.out
    );
    // The fixed note about telegram.env names the pattern TELEGRAM_*. No line may set or ask
    // for such a setting.
    let asks = Regex::new(r"(?m)^#? ?TELEGRAM_\w*=").unwrap();
    assert!(!asks.is_match(&result.out), "{}", result.out);
}

#[test]
#[ignore = "needs TA_UPGRADE_CLI"]
fn backup_never_reads_viewer_inputs() {
    let case = Case::new();
    let (fifo, absent) = (case.fifo("data/fifo"), case.path("absent"));
    let env = case.backup(&[
        ("VIEWER_PASSWORD_FILE", &fifo),
        ("OIDC_CLIENT_SECRET_FILE", &absent),
        ("VAPID_PRIVATE_KEY_FILE", "relative"),
        ("VIEWER_USERNAME", "synthetic"),
    ]);
    case.config(&["check"], &env).code(0);
    case.config(&["show"], &env).code(0);
    let migrate = case.config(&["migrate"], &env);
    migrate
        .code(0)
        .out_has("# VIEWER_PASSWORD_FILE=")
        .out_has("VIEWER_USERNAME=synthetic");
    migrate.lacks(&fifo).lacks(&absent);
}

// Settings from files.

#[test]
#[ignore = "needs TA_UPGRADE_CLI"]
fn list_and_secret_files() {
    let case = Case::new();
    let ids = case.write("secrets/ids", "1,2\r\n3\n");
    let secret = case.write("secrets/hash", format!("{CANARY}-from-file\n"));
    let env = case.backup(&[
        ("GROUPS_INCLUDE_CHAT_IDS_FILE", &ids),
        ("TELEGRAM_API_HASH", ""),
        ("TELEGRAM_API_HASH_FILE", &secret),
    ]);
    let result = case.config(&["show", "--json"], &env);
    let shown = result.code(0).lacks(CANARY).settings();
    let groups = &shown["GROUPS_INCLUDE_CHAT_IDS"];
    assert_eq!(groups["count"], 3);
    assert!(
        groups["source"]
            .as_str()
            .unwrap()
            .contains("GROUPS_INCLUDE_CHAT_IDS_FILE")
    );
    let hash = &shown["TELEGRAM_API_HASH"];
    assert_eq!(
        (hash["redacted"].as_bool(), hash.get("value")),
        (Some(true), Some(&Value::Null))
    );
    case.config(&["check"], &env).code(0);
}

#[test]
#[ignore = "needs TA_UPGRADE_CLI"]
fn account_secrets_from_files() {
    let case = Case::new();
    let secret = case.write("secrets/account", format!("{CANARY}-account\n"));
    let env = with(
        &case.base(),
        &[
            ("TG_ACCOUNT_1_API_ID", "1001"),
            ("TG_ACCOUNT_1_API_HASH_FILE", &secret),
            ("TG_ACCOUNT_1_PHONE_NUMBER", ACCOUNT_PHONE),
        ],
    );
    case.config(&["check"], &env).code(0).lacks(CANARY);
}

#[test]
#[ignore = "needs TA_UPGRADE_CLI"]
fn file_problems_name_the_variable_and_path_only() {
    let case = Case::new();
    let check = |path: &str| case.config(&["check"], &case.backup(&[("CHAT_IDS_FILE", path)]));
    for (path, reason) in [
        (case.write("inputs/empty", " ,\n"), "empty list file"),
        (case.path("data"), "expected a regular file"),
        (case.path("inputs/absent"), "cannot read the file"),
        (
            case.write("inputs/binary", b"\xff\xfe"),
            "expected UTF-8 text",
        ),
        (case.write("inputs/nul", "1\x002"), "NUL"),
        (
            case.write("inputs/big", vec![b'1'; 1024 * 1024 + 1]),
            "file exceeds 1 MiB",
        ),
    ] {
        check(&path)
            .code(1)
            .out_has(&format!("CHAT_IDS_FILE ({path}): "))
            .out_has(reason);
    }
    check("inputs/empty").out_has("use an absolute path");
    let bad = case.write("inputs/bad", format!("1,{CANARY}\n"));
    check(&bad).code(1).out_has("CHAT_IDS").lacks(CANARY);
}

#[test]
#[ignore = "needs TA_UPGRADE_CLI"]
fn unreadable_file() {
    let case = Case::new();
    let path = case.write("inputs/locked", "1\n");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o000)).unwrap();
    let result = case.config(&["check"], &case.backup(&[("CHAT_IDS_FILE", &path)]));
    result
        .code(1)
        .out_has("CHAT_IDS_FILE")
        .out_has("cannot read the file");
}

#[test]
#[ignore = "needs TA_UPGRADE_CLI"]
fn both_forms_set() {
    let case = Case::new();
    let path = case.write("inputs/ids", "1\n");
    let both = case.backup(&[("CHAT_IDS", "2"), ("CHAT_IDS_FILE", &path)]);
    let message = "CHAT_IDS and CHAT_IDS_FILE are both set. Choose one.";
    case.config(&["check"], &both).code(1).out_has(message);
    let empty = case.backup(&[("CHAT_IDS", "2"), ("CHAT_IDS_FILE", "")]);
    let result = case.config(&["show", "--json"], &empty);
    assert_eq!(
        result.code(0).settings()["CHAT_IDS"]["source"],
        "environment"
    );
}

#[test]
#[ignore = "needs TA_UPGRADE_CLI"]
fn rollback_lists_file_inputs() {
    let case = Case::new();
    let path = case.write("inputs/ids", "1\n");
    let env = case.backup(&[("CHAT_IDS_FILE", &path)]);
    case.config(&["check", "--for", "9"], &env)
        .code(0)
        .out_has("rollback: 9.x cannot load CHAT_IDS_FILE");
    case.config(&["check", "--for", "9", "--strict"], &env)
        .code(1);
}

#[test]
#[ignore = "needs TA_UPGRADE_CLI"]
fn rollback_lists_values_9x_rejects() {
    // 9.14.2 rejects the chat type "none" and new lines inside an id list.
    let case = Case::new();
    for (name, value) in [("CHAT_TYPES", "none"), ("GLOBAL_INCLUDE_CHAT_IDS", "1\n2")] {
        let result = case.config(&["check", "--for", "9"], &case.backup(&[(name, value)]));
        let lines = result.code(0).lines("rollback: ");
        assert!(
            lines.iter().any(|line| line.contains(name)),
            "{}",
            result.out
        );
    }
}

#[test]
#[ignore = "needs TA_UPGRADE_CLI"]
fn lists_accept_new_lines() {
    let case = Case::new();
    let env = case.backup(&[("GLOBAL_INCLUDE_CHAT_IDS", "1\n2,3\n")]);
    let result = case.config(&["show", "--json"], &env);
    assert_eq!(
        result.code(0).settings()["GLOBAL_INCLUDE_CHAT_IDS"]["count"],
        3
    );
}

#[test]
#[ignore = "needs TA_UPGRADE_CLI"]
fn empty_chat_types_stays_empty_with_a_warning() {
    let case = Case::new();
    let result = case.config(&["check"], &case.backup(&[("CHAT_TYPES", "")]));
    result
        .code(0)
        .out_has("CHAT_TYPES selects no types. Write none");
}

// No command writes anything.

#[test]
#[ignore = "needs TA_UPGRADE_CLI"]
fn commands_create_nothing() {
    let case = Case::new();
    let env = case.backup(&[
        ("DB_PATH", &case.path("data/never/telegram_backup.db")),
        ("SESSION_DIR", &case.path("data/never-session")),
        ("MEDIA_PATH", &case.path("data/never-media")),
        ("THUMBNAIL_CACHE_DIR", &case.path("data/never-thumbs")),
    ]);
    for role in ROLES {
        for args in [
            &["check"][..],
            &["check", "--for", "9"],
            &["show"],
            &["show", "--all", "--json"],
            &["migrate"],
        ] {
            case.role_config(role, args, &env);
        }
    }
    assert!(!case.backups().exists() && !case.root.join("heartbeat").exists());
}

#[test]
#[ignore = "needs TA_UPGRADE_CLI"]
fn read_only_archive() {
    let case = Case::new();
    case.write("data/backups/telegram_backup.db", "");
    for path in [case.backups(), case.root.join("data")] {
        fs::set_permissions(path, fs::Permissions::from_mode(0o555)).unwrap();
    }
    for role in ROLES {
        for args in [&["check"][..], &["show", "--json"], &["migrate"]] {
            case.role_config(role, args, &case.role(role, &[])).code(0);
        }
    }
    assert!(!case.backups().join(MARKER).exists());
}

#[test]
#[ignore = "needs TA_UPGRADE_CLI"]
fn failed_start_creates_and_discloses_nothing() {
    let case = Case::new();
    let env = case.backup(&[
        ("BATCH_SIZE", "bad"),
        ("TELEGRAM_API_HASH", &format!("{CANARY}-start")),
    ]);
    for command in ["schedule", "backup", "stats"] {
        case.start(&env)
            .run(&[command])
            .code(1)
            .err_has("BATCH_SIZE")
            .lacks(CANARY)
            .lacks(PHONE_MIDDLE);
    }
    let env = case.viewer(&[
        ("ALLOW_ANONYMOUS_VIEWER", "1"),
        ("VIEWER_PASSWORD", &format!("{CANARY}-v")),
    ]);
    case.start(&env)
        .run(&["viewer"])
        .code(1)
        .err_has("ALLOW_ANONYMOUS_VIEWER")
        .lacks(CANARY);
    assert!(!case.backups().exists());
}

// Which source wins.

fn show_with(file: &str) -> [&str; 5] {
    ["--env-file", file, "config", "show", "--json"]
}

/// The value and the source of a setting.
fn origin(shown: &BTreeMap<String, Value>, name: &str) -> (String, String) {
    let text = |key: &str| shown[name][key].as_str().unwrap_or_default().to_owned();
    (text("value"), text("source"))
}

fn pair(value: &str, source: &str) -> (String, String) {
    (value.to_owned(), source.to_owned())
}

#[test]
#[ignore = "needs TA_UPGRADE_CLI"]
fn container_mode_ignores_the_working_directory_file() {
    let case = Case::new();
    case.write("work/.env", "BATCH_SIZE=6\n");
    assert!(
        !case
            .config(&["show", "--json"], &case.backup(&[]))
            .settings()
            .contains_key("BATCH_SIZE")
    );
}

#[test]
#[ignore = "needs TA_UPGRADE_CLI"]
fn explicit_file_in_container_mode() {
    let case = Case::new();
    let path = case.write("conf/explicit.env", "BATCH_SIZE=8\nLOG_CHAT_TITLES=true\n");
    let shown = case
        .start(&case.backup(&[]))
        .run(&show_with(&path))
        .settings();
    assert_eq!(origin(&shown, "BATCH_SIZE"), pair("8", "--env-file"));
    let shown = case
        .start(&case.backup(&[("BATCH_SIZE", "7")]))
        .run(&show_with(&path))
        .settings();
    assert_eq!(origin(&shown, "BATCH_SIZE"), pair("7", "environment"));
    let option = format!("--env-file={path}");
    case.start(&case.viewer(&[]))
        .run(&["viewer", &option, "config", "show", "--json"])
        .code(0);
}

#[test]
#[ignore = "needs TA_UPGRADE_CLI"]
fn missing_explicit_file_stops() {
    let case = Case::new();
    let args = ["--env-file", &case.path("absent.env"), "config", "check"];
    case.start(&case.backup(&[]))
        .run(&args)
        .code(1)
        .out_has("Cannot read settings from");
}

#[test]
#[ignore = "needs TA_UPGRADE_CLI"]
fn file_value_wins_over_an_empty_process_value() {
    let case = Case::new();
    let ids = case.write("inputs/ids", "4,5\n");
    let conf = case.write("conf/explicit.env", format!("CHAT_IDS_FILE={ids}\n"));
    let result = case
        .start(&case.backup(&[("CHAT_IDS", "")]))
        .run(&show_with(&conf));
    assert_eq!(result.code(0).settings()["CHAT_IDS"]["count"], 2);
}

#[test]
#[ignore = "needs TA_UPGRADE_CLI"]
fn native_sources() {
    let case = Case::new();
    case.write("work/.env", "BATCH_SIZE=6\nLOG_CHAT_TITLES=true\n");
    let show = |more: &[(&str, &str)]| {
        case.start(&case.backup(more))
            .native()
            .config(&["show", "--json"])
            .settings()
    };
    assert_eq!(origin(&show(&[]), "BATCH_SIZE"), pair("6", ".env"));
    assert_eq!(
        origin(&show(&[("BATCH_SIZE", "7")]), "BATCH_SIZE"),
        pair("7", "environment")
    );
    let explicit = case.write("conf/alt.env", "BATCH_SIZE=8\n");
    let chosen = case
        .start(&case.backup(&[]))
        .native()
        .run(&show_with(&explicit))
        .settings();
    assert_eq!(chosen["BATCH_SIZE"]["value"], "8");
    assert!(
        !chosen.contains_key("LOG_CHAT_TITLES"),
        "an explicit file must replace ./.env"
    );
}

#[test]
#[ignore = "needs TA_UPGRADE_CLI"]
fn native_warning_without_any_file() {
    const HINT: &str = "No local .env found";
    let case = Case::new();
    // An environment that already configures v10 needs no file.
    case.start(&case.backup(&[]))
        .native()
        .config(&["check", "--strict"])
        .code(0)
        .lacks(HINT);
    // No settings at all, or a name of 9.x, looks like an upgrade that has just begun.
    let bare = with(
        &Env::new(),
        &[("PATH", "/usr/bin:/bin"), ("HOME", &case.path("home"))],
    );
    let old = case.backup(&[("INCLUDE_CHAT_IDS", "1")]);
    for env in [&bare, &old] {
        case.start(env).native().config(&["check"]).out_has(HINT);
    }
    case.config(&["check"], &old).lacks(HINT);
}

#[test]
#[ignore = "needs TA_UPGRADE_CLI"]
fn native_upgrade_names_the_skipped_checkout() {
    const SKIPPED: &str = "Skipped a 9.x checkout";
    let case = Case::new();
    case.write("old/telegram_archive/config.py", "");
    case.write("old/pyproject.toml", "");
    let file = case.write(
        "old/.env",
        format!("BATCH_SIZE=9\nTELEGRAM_API_HASH={CANARY}-old\n"),
    );
    let old = case.root.join("old");
    let binary = place(&case.binary(), &old.join("bin"));
    let env = case.backup(&[]);
    let native = || case.start(&env).native().program(&binary);
    native()
        .config(&["check"])
        .out_has(&format!("{SKIPPED} file at {file}"))
        .lacks(CANARY);
    assert!(
        !native()
            .config(&["show", "--json"])
            .settings()
            .contains_key("BATCH_SIZE")
    );
    let chosen = native().run(&show_with(&file));
    assert_eq!(chosen.lacks(SKIPPED).settings()["BATCH_SIZE"]["value"], "9");
    let inside = native().cwd(&old).config(&["show", "--json"]);
    assert_eq!(inside.lacks(SKIPPED).settings()["BATCH_SIZE"]["value"], "9");
    case.start(&env)
        .program(&binary)
        .config(&["check"])
        .lacks(SKIPPED);
}

// No output holds a secret.

fn secret_names(case: &Case) -> Vec<String> {
    let secret = |(name, row): &(String, Row)| row.kind.contains("secret") && !name.contains('<');
    let names: Vec<_> = case
        .docs()
        .into_iter()
        .filter(secret)
        .map(|(name, _)| name)
        .collect();
    assert!(names.len() >= 10, "{names:?}");
    names
}

/// Every command that prints settings, each without a planted value.
#[track_caller]
fn clean_outputs(case: &Case, role: &str, env: &Env) -> Vec<Done> {
    let commands = [
        &["check"][..],
        &["check", "--for", "9"],
        &["show"],
        &["show", "--all"],
        &["show", "--json"],
        &["migrate"],
    ];
    let results: Vec<_> = commands
        .iter()
        .map(|args| case.role_config(role, args, env))
        .collect();
    for result in &results {
        result.lacks(CANARY).lacks(PHONE_MIDDLE);
    }
    results
}

#[test]
#[ignore = "needs TA_UPGRADE_CLI"]
fn inline_secrets_never_print() {
    let case = Case::new();
    let names = secret_names(&case);
    for role in ROLES {
        let mut env = case.role(role, &[]);
        env.extend(
            names
                .iter()
                .enumerate()
                .map(|(i, name)| (name.clone(), format!("{CANARY}-{i:03}"))),
        );
        clean_outputs(&case, role, &env);
        clean_outputs(&case, role, &with(&env, &[("BATCH_SIZE", "bad")]));
    }
}

#[test]
#[ignore = "needs TA_UPGRADE_CLI"]
fn file_secrets_never_print() {
    let case = Case::new();
    let names = secret_names(&case);
    for role in ROLES {
        let mut env = case.role(role, &[]);
        env.retain(|name, _| !names.contains(name));
        for (i, name) in names.iter().enumerate() {
            let path = case.write(
                &format!("secrets/{role}-{i}"),
                format!("{CANARY}-file-{i:03}\n"),
            );
            env.insert(format!("{name}_FILE"), path);
        }
        clean_outputs(&case, role, &env);
    }
}

#[test]
#[ignore = "needs TA_UPGRADE_CLI"]
fn valid_secrets_show_as_set() {
    let case = Case::new();
    let env = case.backup(&[
        ("TELEGRAM_PROXY_TYPE", "socks5"),
        ("TELEGRAM_PROXY_ADDR", "proxy.invalid"),
        ("TELEGRAM_PROXY_PORT", "1080"),
        ("TELEGRAM_PROXY_USERNAME", "synthetic-user"),
        ("TELEGRAM_PROXY_PASSWORD", &format!("{CANARY}-proxy")),
        (
            "DATABASE_URL",
            &format!("postgresql://synthetic:{CANARY}-db@db.invalid:5432/archive"),
        ),
        ("TRANSCRIPTION_API_KEY", &format!("{CANARY}-transcription")),
        (
            "EVENT_WEBHOOK_URL",
            &format!("https://hooks.invalid/{CANARY}"),
        ),
        ("INTERNAL_PUSH_SECRET", &format!("{CANARY}-push")),
        ("GLOBAL_INCLUDE_CHAT_IDS", "1,2,3"),
    ]);
    for result in clean_outputs(&case, "backup", &env) {
        result.code(0);
    }
    let shown = case.config(&["show", "--json"], &env).settings();
    for name in [
        "TELEGRAM_API_HASH",
        "TELEGRAM_PROXY_PASSWORD",
        "DATABASE_URL",
        "INTERNAL_PUSH_SECRET",
    ] {
        assert_eq!(shown[name]["redacted"], true, "{name}");
        assert_eq!(shown[name].get("value"), Some(&Value::Null), "{name}");
    }
    let phone = &shown["TELEGRAM_PHONE"];
    let value = phone["value"].as_str().unwrap();
    assert!(
        phone["redacted"] == true && value.starts_with("+15") && value.ends_with("857"),
        "{value}"
    );
    assert_eq!(shown["GLOBAL_INCLUDE_CHAT_IDS"]["count"], 3);
    let text = case.config(&["show"], &env).out;
    for line in [
        r"TELEGRAM_API_HASH\s+<set>\s+environment",
        r"GLOBAL_INCLUDE_CHAT_IDS\s+3 ids\s+environment",
    ] {
        assert!(Regex::new(line).unwrap().is_match(&text), "{line}: {text}");
    }
}

#[test]
#[ignore = "needs TA_UPGRADE_CLI"]
fn migrate_places_and_redacts() {
    let case = Case::new();
    let path = case.write("secrets/password", format!("{CANARY}-viewer\n"));
    let env = case.backup(&[
        ("TELEGRAM_PROXY_TYPE", "socks5"),
        ("TELEGRAM_PROXY_ADDR", "proxy.invalid"),
        ("TELEGRAM_PROXY_PORT", "1080"),
        ("TRANSCRIPTION_API_KEY", &format!("{CANARY}-transcription")),
        (
            "EVENT_WEBHOOK_URL",
            &format!("https://hooks.invalid/{CANARY}"),
        ),
        ("VIEWER_PASSWORD_FILE", &path),
        ("VIEWER_USERNAME", "synthetic"),
        ("BATCH_SIZE", "100"),
        ("LISTEN_ALBUMS", "true"),
        ("TRANSCRIPTION_HOTWORDS", "alpha beta"),
        ("GLOBAL_INCLUDE_CHAT_IDS", "1,2"),
    ]);
    let result = case.config(&["migrate"], &env);
    let (shared, telegram) = result.code(0).migrated();
    for part in [
        "# TELEGRAM_API_HASH=",
        "# TELEGRAM_PHONE=",
        "TELEGRAM_API_ID=12345",
        "TELEGRAM_PROXY_ADDR=proxy.invalid",
        "# TRANSCRIPTION_API_KEY=",
        "# EVENT_WEBHOOK_URL=",
    ] {
        assert!(telegram.contains(part), "{part}: {telegram}");
    }
    for part in ["# VIEWER_PASSWORD_FILE=", "VIEWER_USERNAME=synthetic"] {
        assert!(shared.contains(part), "{part}: {shared}");
    }
    result
        .out_has("TRANSCRIPTION_HOTWORDS='alpha beta'")
        .out_has("GLOBAL_INCLUDE_CHAT_IDS=1,2");
    let misplaced = |line: &str| line.starts_with("TELEGRAM_") || line.starts_with("# TELEGRAM_");
    assert!(!shared.lines().any(misplaced), "{shared}");
    assert!(
        result.lines("BATCH_SIZE=").is_empty(),
        "defaults are left out"
    );
    assert!(
        result.lines("LISTEN_ALBUMS=").is_empty(),
        "ignored names are left out"
    );
    result.lacks(&path).lacks(CANARY).lacks(PHONE_MIDDLE);
}

#[test]
#[ignore = "needs TA_UPGRADE_CLI"]
fn invalid_input_withholds_values() {
    let case = Case::new();
    let env = case.backup(&[
        ("BATCH_SIZE", "bad"),
        ("VIEWER_USERNAME", "synthetic-visible"),
    ]);
    assert_eq!(
        case.config(&["show"], &env)
            .code(1)
            .err_has("settings withheld")
            .out,
        ""
    );
    let found = case.config(&["show", "--json"], &env).code(1).json();
    assert!(
        found["valid"] == false && found.get("settings").is_none(),
        "{found}"
    );
    assert_eq!(
        case.config(&["migrate"], &env)
            .code(1)
            .err_has("nothing printed until")
            .out,
        ""
    );
}

// The marker that ties the viewer to the database of the backup.

/// A case with an empty database, and its path.
fn archive() -> (Case, String) {
    let case = Case::new();
    let db = case.write("data/backups/telegram_backup.db", "");
    (case, db)
}

fn mark(case: &Case, value: &Value) {
    fs::write(case.backups().join(MARKER), value.to_string()).unwrap();
}

fn sqlite_marker(file: &str, revision: &str) -> Value {
    let info = fs::metadata(file).unwrap();
    let real = fs::canonicalize(file).unwrap();
    json!({"kind": "sqlite", "file": real.to_str().unwrap(), "revision": revision,
           "identity": {"device": info.dev(), "inode": info.ino()}})
}

fn check_db(case: &Case, db: &str, more: &[&str]) -> Done {
    case.viewer_config(
        &[&["check"], more].concat(),
        &case.viewer(&[("DB_PATH", db)]),
    )
}

#[test]
#[ignore = "needs TA_UPGRADE_CLI"]
fn missing_marker_warns() {
    let (case, db) = archive();
    check_db(&case, &db, &[]).code(0).out_has(UNVERIFIED);
    check_db(&case, &db, &["--strict"]).code(1);
}

#[test]
#[ignore = "needs TA_UPGRADE_CLI"]
fn path_only_does_not_prove_identity() {
    let (case, db) = archive();
    let mut marker = sqlite_marker(&db, REVISION);
    marker.as_object_mut().unwrap().remove("identity");
    mark(&case, &marker);
    check_db(&case, &db, &[]).out_has(UNVERIFIED);
}

#[test]
#[ignore = "needs TA_UPGRADE_CLI"]
fn same_path_different_mount() {
    let (case, db) = archive();
    mark(&case, &sqlite_marker(&db, REVISION));
    fs::rename(&db, case.backups().join("original.db")).unwrap();
    fs::write(&db, "").unwrap();
    check_db(&case, &db, &[]).out_has(MISMATCH);
}

#[test]
#[ignore = "needs TA_UPGRADE_CLI"]
fn matching_sqlite_marker() {
    let (case, db) = archive();
    mark(&case, &sqlite_marker(&db, REVISION));
    let result = check_db(&case, &db, &[]);
    result
        .code(0)
        .lacks(UNVERIFIED)
        .lacks(MISMATCH)
        .lacks("Viewer SQLite file not found");
}

#[test]
#[ignore = "needs TA_UPGRADE_CLI"]
fn copied_archive_and_old_revision_differ() {
    let (case, db) = archive();
    let copy = case.write("data/backups/copy.db", "");
    mark(&case, &sqlite_marker(&db, REVISION));
    check_db(&case, &copy, &[]).out_has(MISMATCH);
    mark(&case, &sqlite_marker(&db, "043"));
    check_db(&case, &db, &[]).out_has(MISMATCH);
}

#[test]
#[ignore = "needs TA_UPGRADE_CLI"]
fn malformed_markers() {
    let (case, db) = archive();
    let marker = case.backups().join(MARKER);
    for text in [
        "{not json",
        r#"{"kind": "sqlite"}"#,
        r#"{"kind": "other", "revision": "045"}"#,
    ] {
        fs::write(&marker, text).unwrap();
        check_db(&case, &db, &[]).code(0).out_has(UNVERIFIED);
    }
    fs::remove_file(&marker).unwrap();
    fs::create_dir(&marker).unwrap();
    check_db(&case, &db, &[]).out_has(UNVERIFIED);
}

#[test]
#[ignore = "needs TA_UPGRADE_CLI"]
fn two_postgres_databases_under_one_mount() {
    let (case, _) = archive();
    let secret = format!("{CANARY}-pg");
    let check = |more: &[(&str, &str)]| {
        let result = case.viewer_config(&["check"], &case.viewer(more));
        result.lacks(CANARY);
        result
    };
    let named = |name: &str| {
        check(&[
            ("DB_TYPE", "postgres"),
            ("POSTGRES_HOST", "db.invalid"),
            ("POSTGRES_PASSWORD", &secret),
            ("POSTGRES_DB", name),
        ])
    };
    let marker = |revision: &str| json!({"kind": "postgres", "host": "db.invalid", "port": 5432, "database": "archive_a", "revision": revision});
    mark(&case, &marker(REVISION));
    // Offline, the schema cannot be read. Everything else agrees, and the check says so once.
    let same = named("archive_a");
    same.code(0).lacks(MISMATCH).lacks(UNVERIFIED);
    assert_eq!(same.out.matches(MATCHES).count(), 1, "{}", same.out);
    named("archive_b").lacks(MATCHES).out_has(MISMATCH);
    let url = format!("postgresql://synthetic:{CANARY}@db.invalid:5432/archive_a");
    check(&[("DATABASE_URL", &url)])
        .code(0)
        .lacks(MISMATCH)
        .out_has(MATCHES);
    mark(&case, &marker("043"));
    named("archive_a").lacks(MATCHES).out_has(MISMATCH);
    fs::remove_file(case.backups().join(MARKER)).unwrap();
    named("archive_a").lacks(MATCHES).out_has(UNVERIFIED);
}

#[test]
#[ignore = "needs TA_UPGRADE_CLI"]
fn read_only_mount() {
    let (case, db) = archive();
    mark(&case, &sqlite_marker(&db, REVISION));
    fs::set_permissions(case.backups(), fs::Permissions::from_mode(0o555)).unwrap();
    check_db(&case, &db, &[]).code(0).lacks(MISMATCH);
}

#[test]
#[ignore = "needs TA_UPGRADE_CLI"]
fn backup_check_never_publishes() {
    let (case, db) = archive();
    case.config(&["check"], &case.backup(&[("DB_PATH", &db)]))
        .code(0);
    assert!(!case.backups().join(MARKER).exists());
}

// The entry points of the images. Every run that could reach Telegram or a database gets
// invalid settings.

/// An entry point, called directly or by one of the names that the image links to it.
fn entry<'a>(case: &'a Case, script: &str, alias: Option<&str>, env: &Env) -> Start<'a> {
    let mut path = needed("TA_UPGRADE_ENTRYPOINTS").join(script);
    assert!(
        path.is_file(),
        "no {} for TA_UPGRADE_ENTRYPOINTS",
        path.display()
    );
    if let Some(alias) = alias {
        let link = case.root.join("aliases").join(script).join(alias);
        fs::create_dir_all(link.parent().unwrap()).unwrap();
        if !link.is_symlink() {
            symlink(&path, &link).unwrap();
        }
        path = link;
    }
    let search = format!("{}:/usr/bin:/bin", case.program.path().display());
    let mut start = case.start(&with(env, &[("PATH", &search)]));
    start.argv = vec!["/bin/sh".into(), path];
    start
}

fn archive_entry<'a>(case: &'a Case, env: &Env) -> Start<'a> {
    entry(case, "start-archive.sh", None, env)
}

#[test]
#[ignore = "needs TA_UPGRADE_CLI and TA_UPGRADE_ENTRYPOINTS"]
fn backup_commands_of_9x_run_with_a_notice() {
    let case = Case::new();
    for argv in [
        ["python", "-m", "telegram_archive", "config", "check"],
        ["python3", "-m", "src", "config", "check"],
    ] {
        let result = archive_entry(&case, &case.backup(&[])).run(&argv);
        result
            .code(0)
            .out_has("config check (backup): valid")
            .err_has(LEGACY_PYTHON);
    }
    let invalid = case.backup(&[("BATCH_SIZE", "bad")]);
    for argv in [
        &["telegram_archive", "schedule"][..],
        &["telegram_archive.setup_auth"],
        &["telegram_archive.scheduler"],
        &["telegram_archive.export_backup", "stats"],
    ] {
        let result = archive_entry(&case, &invalid).run(&[&["python", "-m"], argv].concat());
        result.code(1).err_has(LEGACY_PYTHON).err_has("BATCH_SIZE");
    }
}

#[test]
#[ignore = "needs TA_UPGRADE_CLI and TA_UPGRADE_ENTRYPOINTS"]
fn alembic_forms_map_to_migrate() {
    let case = Case::new();
    // DB_ECHO=1 stays in the database settings, so migrate stops before it opens the database.
    let invalid = case.backup(&[("DB_ECHO", "1")]);
    for (argv, notice) in [
        (
            &["alembic", "upgrade", "head"][..],
            "Running the legacy Alembic command as archive-tg migrate.",
        ),
        (&["alembic", "current"], "archive-tg migrate --status"),
    ] {
        archive_entry(&case, &invalid)
            .run(argv)
            .code(1)
            .err_has(notice)
            .err_has("DB_ECHO");
    }
    archive_entry(&case, &invalid)
        .run(&["alembic", "downgrade", "base"])
        .code(2);
}

#[test]
#[ignore = "needs TA_UPGRADE_CLI and TA_UPGRADE_ENTRYPOINTS"]
fn exec_aliases_never_sign_in() {
    let case = Case::new();
    let invalid = case.backup(&[("BATCH_SIZE", "bad")]);
    let start = |alias: &str, env: &Env| entry(&case, "start-archive.sh", Some(alias), env);
    for (alias, args) in [
        ("python", &["-m", "telegram_archive", "auth"][..]),
        ("python", &["-m", "telegram_archive.setup_auth"]),
        ("python3", &["-m", "telegram_archive", "unknown-command"]),
    ] {
        start(alias, &invalid).run(args).code(2);
    }
    start("python", &invalid)
        .run(&["-m", "telegram_archive", "stats"])
        .code(1)
        .err_has(LEGACY_PYTHON);
    start("alembic", &case.backup(&[("DB_ECHO", "1")]))
        .run(&["upgrade", "head"])
        .code(1)
        .err_has("DB_ECHO");
}

#[test]
#[ignore = "needs TA_UPGRADE_CLI and TA_UPGRADE_ENTRYPOINTS"]
fn legacy_health_check() {
    let case = Case::new();
    let result = archive_entry(&case, &case.backup(&[]))
        .run(&["python3", "/app/scripts/healthcheck_backup.py"]);
    result.err_has("Running the legacy health check as archive-tg check-health.");
    assert!(matches!(result.code, Some(0 | 1)), "{}", result.text());
}

#[test]
#[ignore = "needs TA_UPGRADE_CLI and TA_UPGRADE_ENTRYPOINTS"]
fn unknown_forms_exit_two() {
    let case = Case::new();
    for argv in [
        &["python", "-m", "bogus"][..],
        &["python", "script.py"],
        &["python", "-m", "telegram_archive.listener", "extra"],
        &["uvicorn", "telegram_archive.web.main:app"],
        &["viewer"],
    ] {
        archive_entry(&case, &case.backup(&[])).run(argv).code(2);
    }
    for argv in [
        &["python", "-m", "telegram_archive", "schedule"][..],
        &["uvicorn", "other:app"],
        &["telegram-archive", "stats"],
        &["alembic", "upgrade", "head"],
    ] {
        entry(&case, "start-viewer.sh", None, &case.viewer(&[]))
            .run(argv)
            .code(2);
    }
}

#[test]
#[ignore = "needs TA_UPGRADE_CLI and TA_UPGRADE_ENTRYPOINTS"]
fn viewer_commands_of_9x() {
    let case = Case::new();
    let start = |alias: Option<&str>, env: &Env| entry(&case, "start-viewer.sh", alias, env);
    start(None, &case.viewer(&[]))
        .config(&["check"])
        .code(0)
        .out_has("config check (viewer)");
    let invalid = case.viewer(&[("ALLOW_ANONYMOUS_VIEWER", "1")]);
    for (alias, argv) in [
        (
            None,
            &[
                "uvicorn",
                "telegram_archive.web.main:app",
                "--host",
                "198.51.100.7",
                "--port",
                "8000",
            ][..],
        ),
        (
            None,
            &[
                "python",
                "-m",
                "uvicorn",
                "src.web.main:app",
                "--host=198.51.100.7",
                "--port=8000",
            ],
        ),
        (
            Some("uvicorn"),
            &[
                "telegram_archive.web.main:app",
                "--host",
                "198.51.100.7",
                "--port",
                "8000",
            ],
        ),
    ] {
        let result = start(alias, &invalid).run(argv);
        result
            .code(1)
            .err_has(LEGACY_UVICORN)
            .err_has("ALLOW_ANONYMOUS_VIEWER")
            .lacks("198.51.100.7");
    }
    let version = start(None, &case.viewer(&[])).run(&["--version"]);
    assert!(version.out.starts_with("Archive-TG "), "{}", version.text());
}

#[test]
#[ignore = "needs TA_UPGRADE_CLI and TA_UPGRADE_ENTRYPOINTS"]
fn config_globals_match_native_under_python() {
    let case = Case::new();
    case.write("work/settings", "BATCH_SIZE=8\n");
    case.write("work/invalid", "DB_TYPE=unknown_backend\n");
    let env = case.backup(&[("TA_CONTAINER", "1")]);
    for (options, code) in [
        (&["--data-dir", "sample"][..], 0),
        (&["--data-dir", "sample", "--env-file", "settings"], 0),
        (&["--env-file", "settings", "--data-dir", "sample"], 0),
        (&["--data-dir=sample", "--env-file=settings"], 0),
        (&["--env-file=invalid", "--data-dir=sample"], 1),
    ] {
        let args = [options, &["config", "check"]].concat();
        let native = case.start(&env).native().run(&args);
        native.code(code);
        for alias in [None, Some("python"), Some("python3")] {
            let program: &[&str] = if alias.is_none() { &["python"] } else { &[] };
            let argv = [program, &["-m", "telegram_archive"], &args].concat();
            let result = entry(&case, "start-archive.sh", alias, &env)
                .native()
                .run(&argv);
            assert_eq!(
                (result.code, &result.out),
                (native.code, &native.out),
                "{alias:?} {options:?}"
            );
            let (notice, err) = result.err.split_once('\n').expect("a notice");
            assert!(notice.starts_with(LEGACY_PYTHON), "{notice}");
            assert_eq!(err, native.err, "{alias:?} {options:?}");
        }
    }
}

#[test]
#[ignore = "needs TA_UPGRADE_CLI and TA_UPGRADE_ENTRYPOINTS"]
fn exec_alias_checks_the_command_after_global_options() {
    let case = Case::new();
    for (command, reason) in [
        ("unknown-command", "Unsupported Python"),
        ("auth", "Sign-in does not run"),
    ] {
        let start = entry(&case, "start-archive.sh", Some("python"), &case.base()).native();
        let args = [
            "-m",
            "telegram_archive",
            "--env-file",
            "config",
            "--data-dir",
            "stats",
            command,
        ];
        start
            .run(&args)
            .code(2)
            .err_has(reason)
            .lacks(LEGACY_PYTHON);
    }
}

// What the archive commands say about a bad backend.

fn bad_backend(case: &Case, binary: &Path, options: &[&str], notices: usize) {
    let base = case.base();
    let start = || case.start(&base).native().program(binary);
    // As in 9.x, --data-dir creates its two folders before the settings are read, and nothing
    // else.
    let names = || snapshot(&case.root).into_keys().collect::<BTreeSet<_>>();
    let mut wanted = names();
    wanted.extend(["work/sample", "work/sample/backups", "work/sample/session"].map(str::to_owned));
    let mut first = start();
    first.may_write = true;
    first.run(&[options, &["stats"]].concat());
    assert_eq!(names(), wanted);
    for (command, failed) in [
        (&["stats"][..], "Stats failed"),
        (&["check-media"], "Media check failed"),
        (
            &["export-chat", "--chat", "7", "-o", "test.json"],
            "Export failed",
        ),
    ] {
        let result = start().run(&[options, command].concat());
        assert_eq!(result.code(1).out, "", "{command:?}");
        assert_eq!(
            result.err.matches("(beside the venv)").count(),
            notices,
            "{}",
            result.err
        );
        result.lacks("Database:");
        let message = format!("{failed}: DB_TYPE: unsupported value 'unknown_backend'.");
        let count = result
            .err
            .lines()
            .filter(|line| line.starts_with(&message))
            .count();
        assert_eq!(count, 1, "{}", result.err);
    }
}

#[test]
#[ignore = "needs TA_UPGRADE_CLI"]
fn bad_backend_preserves_command_diagnostics() {
    let case = Case::new();
    case.write("work/settings", "DB_TYPE=unknown_backend\n");
    bad_backend(
        &case,
        &case.binary(),
        &["--data-dir", "sample", "--env-file", "settings"],
        0,
    );
    bad_backend(
        &case,
        &case.binary(),
        &["--env-file=settings", "--data-dir=sample"],
        0,
    );
}

#[test]
#[ignore = "needs TA_UPGRADE_CLI"]
fn venv_notice_and_explicit_file_with_command_diagnostics() {
    let case = Case::new();
    let binary = place(&case.binary(), &case.root.join("project/.venv/bin"));
    case.write("project/.env", "DB_TYPE=unknown_backend\n");
    bad_backend(&case, &binary, &["--data-dir", "sample"], 1);
    case.write("work/settings", "DB_TYPE=unknown_backend\n");
    bad_backend(
        &case,
        &binary,
        &["--data-dir", "sample", "--env-file", "settings"],
        0,
    );
}
