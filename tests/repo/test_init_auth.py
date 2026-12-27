"""init_auth helper scripts must invoke v10 auth, create session dir, and propagate exit codes."""

from __future__ import annotations

import os
import stat
import subprocess
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
INIT_SH = REPO / "init_auth.sh"
INIT_BAT = REPO / "init_auth.bat"


def _make_docker_stub(bin_dir: Path, exit_code: int, log_file: Path) -> None:
    stub = bin_dir / "docker"
    stub.write_text(
        f'#!/bin/sh\nprintf \'%s\n\' "$*" > "{log_file}"\nexit {exit_code}\n',
        encoding="utf-8",
    )
    stub.chmod(stub.stat().st_mode | stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH)


def test_init_auth_sh_propagates_nonzero_exit_code_and_uses_v10_auth(tmp_path: Path):
    (tmp_path / ".env").write_text("BACKUP_PATH=/data/backups\n", encoding="utf-8")
    bin_dir = tmp_path / "bin"
    bin_dir.mkdir()
    log_file = tmp_path / "docker.log"
    _make_docker_stub(bin_dir, 7, log_file)

    env = os.environ.copy()
    env["PATH"] = f"{bin_dir}:{env.get('PATH', '')}"
    result = subprocess.run(["bash", str(INIT_SH)], cwd=tmp_path, env=env, capture_output=True, text=True)

    assert result.returncode == 7, f"expected exit 7, got {result.returncode}: {result.stdout}{result.stderr}"
    assert (tmp_path / "data" / "backups").is_dir()
    assert (tmp_path / "data" / "session").is_dir()
    assert log_file.read_text(encoding="utf-8").strip() == "compose run --rm telegram-backup auth"


def test_init_auth_sh_exits_zero_when_docker_succeeds(tmp_path: Path):
    (tmp_path / ".env").write_text("BACKUP_PATH=/data/backups\n", encoding="utf-8")
    bin_dir = tmp_path / "bin"
    bin_dir.mkdir()
    log_file = tmp_path / "docker.log"
    _make_docker_stub(bin_dir, 0, log_file)

    env = os.environ.copy()
    env["PATH"] = f"{bin_dir}:{env.get('PATH', '')}"
    result = subprocess.run(["bash", str(INIT_SH)], cwd=tmp_path, env=env, capture_output=True, text=True)

    assert result.returncode == 0
    assert "Authentication completed" in result.stdout


def test_init_auth_sh_requires_env_file_and_mentions_telegram_env(tmp_path: Path):
    result = subprocess.run(["bash", str(INIT_SH)], cwd=tmp_path, capture_output=True, text=True)
    assert result.returncode == 1
    assert ".env" in result.stdout and "telegram.env" in result.stdout


def test_init_auth_bat_uses_v10_auth_creates_session_dir_and_propagates_exit_code():
    text = INIT_BAT.read_text(encoding="utf-8")
    assert "docker compose run --rm telegram-backup auth" in text
    assert "setup_auth" not in text
    assert "data\\session" in text
    assert "telegram.env" in text
    assert "exit /b %EXIT_CODE%" in text or "exit /b !EXIT_CODE!" in text
