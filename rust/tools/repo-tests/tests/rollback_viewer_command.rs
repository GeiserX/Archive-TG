// SPDX-License-Identifier: GPL-3.0-or-later
//! A restored viewer may only start after a verified logout.

use serde_json::{Value, json};
use std::process::{Command, Stdio};
use std::time::Duration;
use ta_repo_tests::*;

const DOCKER: &str = r##"set -eu
test "$1" = compose
if [ "$*" = "compose config --services" ]; then
    echo "$BACKUP"
    echo "$VIEWER"
    exit 0
fi
echo "$2" >> steps
case "$2" in
    ps)
        test "$*" = "compose ps --status running --quiet $BACKUP $VIEWER"
        test "$SCENARIO" != ps-error || exit 3
        if [ "$SCENARIO" = running ]; then echo running; fi ;;
    config)
        test "$*" = "compose config --format json $VIEWER"
        image="drumsergio/telegram-archive-viewer:$TAG"
        dependency=postgres
        if [ "$SCENARIO" = wrong-image ]; then dependency=$image; image=other; fi
        printf '{"name":"archive","services":{"db":{"image":"%s"},"%s":{"image":"%s","environment":%s}}}\n' \
            "$dependency" "$VIEWER" "$image" "$SETTINGS" ;;
    run)
        test "$*" = "compose run --rm --no-deps -T --entrypoint python $VIEWER - --revoke-all"
        cat > received
        test "$SCENARIO" != failed-check || exit 4 ;;
    up) test "$*" = "compose up -d --no-deps $VIEWER" ;;
    *) exit 5 ;;
esac
"##;
const ALL: &[&str] = &["ps", "config", "run", "up"];
const REVOKE: &[&str] = &["--revoke-all"];

#[cfg(unix)]
fn terminal(cmd: &mut Command, answer: &str) -> std::fs::File {
    use std::io::Write;
    use std::os::fd::FromRawFd;
    use std::ptr::null_mut;
    let (mut master, mut slave) = (-1, -1);
    // SAFETY: openpty fills both descriptors. The optional name, termios and size are unused.
    let result =
        unsafe { libc::openpty(&mut master, &mut slave, null_mut(), null_mut(), null_mut()) };
    assert_eq!(result, 0, "{}", std::io::Error::last_os_error());
    // SAFETY: each new descriptor has one owner from here on.
    let (mut master, slave) = unsafe {
        (
            std::fs::File::from_raw_fd(master),
            std::fs::File::from_raw_fd(slave),
        )
    };
    master.write_all(answer.as_bytes()).unwrap();
    cmd.stdin(slave);
    master
}

#[cfg(not(unix))]
fn terminal(_: &mut Command, _: &str) -> std::fs::File {
    panic!("rollback tests require a Unix terminal")
}

struct Rollback<'a> {
    args: &'a [&'a str],
    scenario: &'a str,
    viewer: &'a str,
    backup: &'a str,
    tag: &'a str,
    settings: Value,
    answer: Option<&'a str>,
}

impl Default for Rollback<'_> {
    fn default() -> Self {
        Self {
            args: REVOKE,
            scenario: "ready",
            viewer: "telegram-viewer",
            backup: "telegram-backup",
            tag: "9.14.2",
            settings: Value::Null,
            answer: None,
        }
    }
}

impl Rollback<'_> {
    fn run(self, code: i32, expected: &[&str]) -> String {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        stub(root, "docker", DOCKER);
        let mut cmd = isolated("sh", root);
        cmd.stdin(Stdio::null())
            .arg(repo_root().join("scripts/rollback-viewer.sh"))
            .args(self.args)
            .env("SCENARIO", self.scenario)
            .env("VIEWER", self.viewer)
            .env("BACKUP", self.backup)
            .env("TAG", self.tag)
            .env("SETTINGS", self.settings.to_string());
        let _master = self.answer.map(|s| terminal(&mut cmd, s));
        let out = output_with_timeout(&mut cmd, Duration::from_secs(10)).unwrap();
        assert_eq!(out.status.code(), Some(code), "{out:?}");
        let steps = root.join("steps");
        let actual = if steps.try_exists().unwrap() {
            read(steps)
        } else {
            String::new()
        };
        assert_eq!(actual.lines().collect::<Vec<_>>(), expected);
        if expected.contains(&"run") {
            assert_eq!(
                files::read(&root.join("received")).unwrap(),
                files::read(&repo_root().join("scripts/prepare_viewer_rollback.py")).unwrap()
            );
        }
        let err = String::from_utf8(out.stderr).unwrap();
        assert!(
            !err.contains("canary") && !String::from_utf8(out.stdout).unwrap().contains("canary")
        );
        err
    }
}

fn only_start_after_verified_logout(scenario: &str, code: i32, n: usize) {
    let args = if scenario == "no-confirmation" {
        &[][..]
    } else {
        REVOKE
    };
    Rollback {
        scenario,
        args,
        ..Default::default()
    }
    .run(code, &ALL[..n]);
}

cases!(
    only_start_after_verified_logout,
    no_confirmation("no-confirmation", 2, 0),
    ps_error("ps-error", 3, 1),
    running("running", 1, 1),
    wrong_image("wrong-image", 1, 2),
    failed_check("failed-check", 4, 3),
    ready("ready", 0, 4)
);

fn names_the_database_before_logout(settings: Value, shown: &str) {
    let err = Rollback {
        settings,
        ..Default::default()
    }
    .run(0, ALL);
    assert_eq!(
        err.lines().collect::<Vec<_>>(),
        ["Compose project: archive", shown]
    );
}

fn names_the_file_that_the_helper_opens(settings: Value, file: &str) {
    let err = Rollback {
        settings: settings.clone(),
        ..Default::default()
    }
    .run(0, ALL);
    assert_eq!(
        err.lines().nth(1).unwrap(),
        format!("Database of the viewer: a SQLite database: {file}")
    );
    let out = success(
        Command::new("python3")
            .args([
                "-I",
                "-c",
                r#"import json, runpy, sys
helper = runpy.run_path(sys.argv[1])
print(helper["resolve_database_url"](json.loads(sys.argv[2]) or {}))"#,
            ])
            .arg(repo_root().join("scripts/prepare_viewer_rollback.py"))
            .arg(settings.to_string()),
    );
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        format!("sqlite+aiosqlite:///{file}\n")
    );
}

fn a_terminal_must_confirm_the_database(answer: &str, yes: bool) {
    let err = Rollback {
        settings: json!({"DB_PATH":"/data/backups/x.db"}),
        answer: Some(answer),
        ..Default::default()
    }
    .run(if yes { 0 } else { 1 }, if yes { ALL } else { &ALL[..2] });
    before(&err, "a SQLite database: /data/backups/x.db", "Type yes");
}

cases!(
    a_terminal_must_confirm_the_database,
    yes("yes\n", true),
    no("no\n", false),
    empty("\n", false),
    short("y\n", false),
    padded(" yes \n", false)
);

#[test]
fn custom_services() {
    Rollback {
        args: &[
            "--viewer-service",
            "ui",
            "--revoke-all",
            "--backup-service",
            "archive",
        ],
        viewer: "ui",
        backup: "archive",
        ..Default::default()
    }
    .run(0, ALL);
}

fn other_release_tags(tag: &str) {
    Rollback {
        tag,
        ..Default::default()
    }
    .run(0, ALL);
}

fn digest() -> String {
    format!("sha256:{}", files::sha256(b"synthetic viewer image"))
}

fn release_tags_pinned_by_digest(tag: &str) {
    other_release_tags(&format!("{tag}@{}", digest()));
}

fn digest_pin_needs_a_supported_tag_and_a_full_digest(tag: String) {
    let err = Rollback {
        tag: &tag,
        ..Default::default()
    }
    .run(1, &ALL[..2]);
    assert!(err.contains("@sha256:"));
}

cases!(
    digest_pin_needs_a_supported_tag_and_a_full_digest,
    old(format!("9.14.1@{}", digest())),
    minor(format!("9.15@{}", digest())),
    latest(format!("latest@{}", digest())),
    short(format!("9.15.1@{}", &digest()[..70])),
    long(format!("9.15.1@{}0", digest())),
    uppercase(format!("9.15.1@{}", digest().to_uppercase())),
    empty("9.15.1@sha256:".into()),
    twice(format!("9.15.1@{0}@{0}", digest()))
);

fn require_pinned_release(tag: &str) {
    let err = Rollback {
        tag,
        ..Default::default()
    }
    .run(1, &ALL[..2]);
    assert_eq!(err.lines().count(), 3);
    assert!(
        err.lines()
            .last()
            .unwrap()
            .starts_with("Pin the restored viewer to one exact 9.x release, 9.14.2 or later")
    );
}

fn missing_service(flag: &str) {
    let err = Rollback {
        args: &["--revoke-all", flag, "unknown"],
        ..Default::default()
    }
    .run(1, &[]);
    contains(&err, &[flag, "unknown"]);
}

cases!(
    missing_service,
    viewer("--viewer-service"),
    backup("--backup-service")
);

fn invalid_arguments(args: &[&str]) {
    Rollback {
        args,
        ..Default::default()
    }
    .run(2, &[]);
}

cases!(
    invalid_arguments,
    no_revoke(&["--viewer-service", "ui"]),
    no_value(&["--revoke-all", "--viewer-service"]),
    duplicate(&["--revoke-all", "--revoke-all"])
);

cases!(
    names_the_database_before_logout,
    sqlite(
        json!({"DB_TYPE": "sqlite", "DB_PATH": "/data/back ups/me@home.db", "DATABASE_URL": ""}),
        "Database of the viewer: a SQLite database: /data/back ups/me@home.db"
    ),
    postgres(
        json!({"POSTGRES_HOST": "db", "POSTGRES_PORT": "5433", "POSTGRES_DB": "archive", "POSTGRES_PASSWORD": "canary", "POSTGRES_USER": "canary", "DB_TYPE": "PostgreSQL", "DB_PATH": "/canary"}),
        "Database of the viewer: DB_TYPE=PostgreSQL, POSTGRES_HOST=db, POSTGRES_PORT=5433, POSTGRES_DB=archive"
    ),
    url(
        json!({"DATABASE_URL": "postgresql://canary:canary@db:5432/archive"}),
        "Database of the viewer: a PostgreSQL database set by DATABASE_URL: host db, database archive"
    ),
    asyncpg(
        json!({"DATABASE_URL": "postgresql+asyncpg://u:can%40canary@db/archive"}),
        "Database of the viewer: a PostgreSQL database set by DATABASE_URL: host db, database archive"
    ),
    precedence(
        json!({"DATABASE_URL": "postgresql://u:canary@db/a", "DB_PATH": "/canary"}),
        "Database of the viewer: a PostgreSQL database set by DATABASE_URL: host db, database a"
    ),
    sqlite_url(
        json!({"DATABASE_URL": "sqlite:////data/backups/a.db"}),
        "Database of the viewer: a SQLite database set by DATABASE_URL: /data/backups/a.db"
    ),
    query(
        json!({"DATABASE_URL": "postgresql://u:p@db/archive?application_name=x@y&password=canary"}),
        "Database of the viewer: a PostgreSQL database set by DATABASE_URL"
    ),
    query_user(
        json!({"DATABASE_URL": "postgresql://db/archive?user=u&password=canary"}),
        "Database of the viewer: a PostgreSQL database set by DATABASE_URL"
    ),
    double_at(
        json!({"DATABASE_URL": "postgresql://u:pass@canary@db/archive"}),
        "Database of the viewer: a PostgreSQL database set by DATABASE_URL"
    ),
    slash(
        json!({"DATABASE_URL": "postgresql://u:pass/canary@db/archive"}),
        "Database of the viewer: a PostgreSQL database set by DATABASE_URL"
    ),
    hash(
        json!({"DATABASE_URL": "postgresql://u:pass#canary@db/archive"}),
        "Database of the viewer: a PostgreSQL database set by DATABASE_URL"
    ),
    incomplete(
        json!({"DATABASE_URL": "postgresql://u:canary"}),
        "Database of the viewer: a PostgreSQL database set by DATABASE_URL"
    ),
    port(
        json!({"DATABASE_URL": "postgresql://canary:12345/archive"}),
        "Database of the viewer: a PostgreSQL database set by DATABASE_URL"
    ),
    no_slashes(
        json!({"DATABASE_URL": "postgresql:u:canary@db/archive"}),
        "Database of the viewer: a PostgreSQL database set by DATABASE_URL"
    ),
    encoded(
        json!({"DATABASE_URL": "postgresql://u:p@db/archive%3Fpassword%3Dcanary"}),
        "Database of the viewer: a PostgreSQL database set by DATABASE_URL"
    ),
    newline(
        json!({"DATABASE_URL": "postgresql://u:p@db/archive\ncanary"}),
        "Database of the viewer: a PostgreSQL database set by DATABASE_URL"
    ),
    sqlite_private(
        json!({"DATABASE_URL": "sqlite:////data/canary@home/a.db"}),
        "Database of the viewer: a SQLite database set by DATABASE_URL"
    ),
    unknown(
        json!({"DATABASE_URL": "u:canary@db/archive"}),
        "Database of the viewer: a database set by DATABASE_URL"
    ),
);

cases!(
    names_the_file_that_the_helper_opens,
    default_file(json!(null), "/data/backups/telegram_backup.db"),
    sqlite(
        json!({"DB_TYPE": "sqlite"}),
        "/data/backups/telegram_backup.db"
    ),
    backup_path(
        json!({"BACKUP_PATH": "/srv/archive"}),
        "/srv/archive/telegram_backup.db"
    ),
    db_path(
        json!({"POSTGRES_HOST": "db", "DB_PATH": "/srv/d.db", "BACKUP_PATH": "/srv/archive"}),
        "/srv/d.db"
    ),
    database_dir(
        json!({"DATABASE_DIR": "/srv/dir", "DB_PATH": "/srv/d.db"}),
        "/srv/dir/telegram_backup.db"
    ),
    database_path(
        json!({"DATABASE_PATH": "/srv/p.db", "DATABASE_DIR": "/srv/dir", "DB_PATH": "/srv/d.db"}),
        "/srv/p.db"
    ),
    empty(
        json!({"DATABASE_PATH": "", "DATABASE_DIR": "", "DB_PATH": ""}),
        "/data/backups/telegram_backup.db"
    ),
);

cases!(
    other_release_tags,
    tag_v9_14_2("v9.14.2"),
    tag_v9_14_20("v9.14.20"),
    tag_9_15_0("9.15.0"),
    tag_v9_15_1("v9.15.1"),
    tag_9_15_2("9.15.2"),
    tag_9_16_0("9.16.0"),
    tag_9_16_1("9.16.1"),
    tag_v9_16_1("v9.16.1"),
    tag_9_16_2("9.16.2"),
    tag_v9_16_2("v9.16.2"),
    tag_9_16_3("9.16.3"),
    tag_v9_16_3("v9.16.3"),
    tag_9_20_0("9.20.0"),
    tag_9_15_100000("9.15.100000"),
    tag_9_100000_1("9.100000.1"),
);

cases!(
    release_tags_pinned_by_digest,
    tag_9_14_2("9.14.2"),
    tag_v9_14_2("v9.14.2"),
    tag_9_15_0("9.15.0"),
    tag_v9_15_1("v9.15.1"),
    tag_9_16_2("9.16.2"),
    tag_v9_16_2("v9.16.2"),
    tag_9_16_3("9.16.3"),
    tag_v9_16_3("v9.16.3"),
);

cases!(
    require_pinned_release,
    tag_9("9"),
    tag_v9("v9"),
    tag_9_14("9.14"),
    tag_9_15("9.15"),
    tag_9_16("9.16"),
    tag_latest("latest"),
    tag_9_14_1("9.14.1"),
    tag_v9_14_0("v9.14.0"),
    tag_9_9_0("9.9.0"),
    tag_9_2_10("9.2.10"),
    tag_8_20_3("8.20.3"),
    tag_10_0_0("10.0.0"),
    tag_v10_0_0("v10.0.0"),
    tag_19_15_0("19.15.0"),
    tag_9_15_("9.15."),
    tag_missing_minor("9..1"),
    tag_9_15_1_2("9.15.1.2"),
    tag_9_15_1_rc1("9.15.1-rc1"),
    tag_9_15_x("9.15.x"),
    tag_vv9_15_1("vv9.15.1"),
    tag_9_015_1("9.015.1"),
);
