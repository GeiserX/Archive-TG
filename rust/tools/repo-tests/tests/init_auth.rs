// SPDX-License-Identifier: GPL-3.0-or-later
use std::fs;
use ta_repo_tests::*;
use tempfile::tempdir;

fn auth(code: i32) -> String {
    let dir = tempdir().unwrap();
    let root = dir.path();
    fs::write(root.join(".env"), "BACKUP_PATH=/data/backups\n").unwrap();
    stub(
        root,
        "docker",
        &format!("echo \"$*\" > docker.log\nexit {code}"),
    );
    let result = isolated("bash", root)
        .arg(repo_root().join("init_auth.sh"))
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(code), "{result:?}");
    for path in ["data/backups", "data/session"] {
        assert!(root.join(path).is_dir());
    }
    assert_eq!(
        read(root.join("docker.log")).trim(),
        "compose run --rm telegram-backup auth"
    );
    String::from_utf8(result.stdout).unwrap()
}

#[test]
fn init_auth_sh_propagates_nonzero_exit_code_and_uses_v10_auth() {
    auth(7);
}

#[test]
fn init_auth_sh_exits_zero_when_docker_succeeds() {
    assert!(auth(0).contains("Authentication completed"));
}

#[test]
fn init_auth_sh_requires_env_file_and_mentions_telegram_env() {
    let dir = tempdir().unwrap();
    let result = isolated("bash", dir.path())
        .arg(repo_root().join("init_auth.sh"))
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(1));
    contains(
        &String::from_utf8(result.stdout).unwrap(),
        &[".env", "telegram.env"],
    );
}

#[test]
fn init_auth_bat_uses_v10_auth_creates_session_dir_and_propagates_exit_code() {
    let text = read("init_auth.bat");
    contains(
        &text,
        &[
            "docker compose run --rm telegram-backup auth",
            r"data\session",
            "telegram.env",
        ],
    );
    excludes(&text, &["setup_auth"]);
    either(&text, "exit /b %EXIT_CODE%", "exit /b !EXIT_CODE!");
}
