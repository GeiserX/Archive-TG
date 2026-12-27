"""The SQLite to PostgreSQL move on real engines: every table arrives, and the archive can go on writing.

Targets are built both ways an install can have them: by the mover's own
``create_all`` and by the real migrations, as the image entrypoint does.
"""

import asyncio
import subprocess
import sys
from datetime import datetime, timedelta
from pathlib import Path

import pytest
from sqlalchemy import DateTime, String, delete, insert, select
from sqlalchemy.dialects import postgresql
from sqlalchemy.exc import IntegrityError
from sqlalchemy.schema import CreateTable

from telegram_archive.db import migrate
from telegram_archive.db.base import DatabaseManager
from telegram_archive.db.models import AvatarHistory, Base, Chat, Message, ViewerAccount
from tests.test_merge_command import sqlite_url, upgrade_to_head

CHAT, OTHER_CHAT = -420900101, -420900102
WHEN = datetime(2026, 9, 1, 12, 30, 15, 123456)
SCRIPT = Path(__file__).resolve().parents[1] / "scripts" / "migrate-sqlite-to-postgres.py"

# (account, chat, photo, seen): several photos for one chat, a removal, a photo
# that came back, and the same chat seen by a second account.
AVATARS = [
    (1, CHAT, 9001, WHEN),
    (1, CHAT, 9002, WHEN + timedelta(days=1)),
    (1, CHAT, None, WHEN + timedelta(days=2)),
    (1, CHAT, 9001, WHEN + timedelta(days=3)),
    (2, CHAT, 9001, WHEN),
    (2, OTHER_CHAT, 9003, WHEN + timedelta(days=1)),
]


def avatar_rows(rows) -> list[dict]:
    return [dict(zip(("account_id", "chat_id", "photo_id", "seen_at"), row, strict=True)) for row in rows]


async def run_on(url: str, *statements) -> list:
    """Run the statements in one transaction and return the rows of the last one."""
    manager = DatabaseManager(url)
    await manager.init()
    try:
        async with manager.engine.begin() as conn:
            for statement in statements:
                result = await conn.execute(statement)
            return [tuple(row) for row in result] if result.returns_rows else []
    finally:
        await manager.close()


async def stored_avatars(url: str, *, with_id: bool = False) -> list:
    columns = [AvatarHistory.account_id, AvatarHistory.chat_id, AvatarHistory.photo_id, AvatarHistory.seen_at]
    return await run_on(url, select(*([AvatarHistory.id] if with_id else []), *columns).order_by(AvatarHistory.id))


@pytest.fixture
async def source(tmp_path) -> Path:
    path = tmp_path / "source.db"
    await run_on(
        sqlite_url(path),
        insert(Chat).values(
            [
                {"account_id": account, "id": chat, "ref": f"ref-{account}-{chat}", "type": "channel", "title": "Demo"}
                for account, chat in ((1, CHAT), (2, CHAT), (2, OTHER_CHAT))
            ]
        ),
        insert(AvatarHistory).values(avatar_rows(AVATARS)),
    )
    return path


@pytest.fixture(params=["create_all", "alembic"])
async def target_url(request, require_postgres, make_postgres_database) -> str:
    url, _ = make_postgres_database("telegram_archive_pytest_9163")
    if request.param == "alembic":
        await asyncio.to_thread(upgrade_to_head, url)
    return url


# ---------------------------------------------------------------------------
# avatar_history: the move, and the backfill for archives moved before 9.16.3
# ---------------------------------------------------------------------------


async def test_the_move_copies_every_earlier_photo_and_the_next_one_is_kept(source, target_url):
    counts = await migrate.migrate_sqlite_to_postgres(str(source), target_url, batch_size=4)
    assert counts["avatar_history"] == len(AVATARS)
    verified = await migrate.verify_migration(str(source), target_url)
    assert verified["avatar_history"] == {"sqlite": len(AVATARS), "postgres": len(AVATARS), "match": True}
    assert await stored_avatars(target_url, with_id=True) == await stored_avatars(sqlite_url(source), with_id=True)
    assert await stored_avatars(target_url) == AVATARS

    fresh = (1, CHAT, 9004, WHEN + timedelta(days=9))
    await run_on(target_url, insert(AvatarHistory).values(avatar_rows([fresh])))
    assert await stored_avatars(target_url, with_id=True) == [
        *((number, *row) for number, row in enumerate(AVATARS, start=1)),
        (len(AVATARS) + 1, *fresh),
    ]


async def moved_without_avatars(source: Path, target_url: str, later: list) -> None:
    """The state 9.16.2 left: no old rows, and ``later`` recorded since under ids the old rows also have."""
    await migrate.migrate_sqlite_to_postgres(str(source), target_url)
    await run_on(target_url, migrate.text("TRUNCATE avatar_history RESTART IDENTITY"))
    if later:
        await run_on(target_url, insert(AvatarHistory).values(avatar_rows(later)))


LATER = [(1, CHAT, 9005, WHEN + timedelta(days=20)), (2, CHAT, None, WHEN + timedelta(days=21))]


async def test_the_backfill_keeps_the_rows_recorded_since_the_move(source, target_url):
    await moved_without_avatars(source, target_url, LATER)
    # Changed since the move: the backfill must not put the old title back.
    await run_on(target_url, migrate.text("UPDATE chats SET title = 'Renamed'"))

    missing = {"source": 6, "present": 0, "missing": 6}
    assert await migrate.backfill_avatar_history(str(source), target_url, dry_run=True) == missing
    assert await stored_avatars(target_url) == LATER
    assert await migrate.backfill_avatar_history(str(source), target_url) == missing
    assert await stored_avatars(target_url) == LATER + AVATARS

    # Again: nothing is added twice.
    assert await migrate.backfill_avatar_history(str(source), target_url) == {"source": 6, "present": 6, "missing": 0}
    assert await stored_avatars(target_url) == LATER + AVATARS
    assert await run_on(target_url, select(Chat.title).distinct()) == [("Renamed",)]

    fresh = (1, CHAT, 9006, WHEN + timedelta(days=30))
    await run_on(target_url, insert(AvatarHistory).values(avatar_rows([fresh])))
    assert await stored_avatars(target_url) == [*LATER, *AVATARS, fresh]


async def test_the_backfill_adds_only_the_rows_that_are_missing(source, target_url):
    """Also with a counter that is behind the rows, and with one sighting stored twice in the source."""
    await run_on(sqlite_url(source), insert(AvatarHistory).values(avatar_rows([AVATARS[0]])))
    await moved_without_avatars(source, target_url, AVATARS[:3])
    await run_on(target_url, migrate.text("SELECT setval(pg_get_serial_sequence('avatar_history', 'id'), 1, false)"))
    counts = await migrate.backfill_avatar_history(str(source), target_url)
    assert counts == {"source": 7, "present": 3, "missing": 4}
    assert await stored_avatars(target_url) == [*AVATARS, AVATARS[0]]


async def test_two_backfills_at_once_add_each_row_once(source, target_url):
    await moved_without_avatars(source, target_url, [])
    runs = await asyncio.gather(*(migrate.backfill_avatar_history(str(source), target_url) for _ in range(4)))
    assert sorted(run["missing"] for run in runs) == [0, 0, 0, 6]
    assert await stored_avatars(target_url) == AVATARS


async def test_the_backfill_accepts_an_archive_from_before_the_table(source, target_url):
    await moved_without_avatars(source, target_url, LATER)
    await run_on(sqlite_url(source), migrate.text("DROP TABLE avatar_history"))
    counts = await migrate.backfill_avatar_history(str(source), target_url)
    assert counts == {"source": 0, "present": 0, "missing": 0}
    assert await stored_avatars(target_url) == LATER


async def test_the_backfill_refuses_a_missing_file_and_does_not_create_it(tmp_path):
    path = tmp_path / "typo.db"
    with pytest.raises(FileNotFoundError):
        await migrate.backfill_avatar_history(str(path), "postgresql+asyncpg://u:p@127.0.0.1:1/none")
    assert not path.exists()


async def test_the_script_backfills_and_verifies(source, target_url):
    await moved_without_avatars(source, target_url, LATER)

    async def script(*options: str) -> int:
        command = [sys.executable, SCRIPT, "--sqlite", source, "--postgres", target_url, "--only-avatar-history"]
        done = await asyncio.to_thread(subprocess.run, [*command, *options], capture_output=True, text=True)
        return done.returncode

    assert await script("--verify-only") == 1
    assert await script("--dry-run") == 0
    assert await stored_avatars(target_url) == LATER
    assert await script() == 0
    assert await stored_avatars(target_url) == LATER + AVATARS
    assert await script("--verify-only") == 0


# ---------------------------------------------------------------------------
# Id counters: after the move every copied table takes a new row at once
# ---------------------------------------------------------------------------

COPIED_ROWS = 3
# The tables reported in #1046, by name: the derived list must never lose one of them.
REPORTED = {
    "accounts",
    "avatar_history",
    "media_transcripts",
    "media_versions",
    "message_snapshots",
    "message_versions",
    "push_subscriptions",
    "reaction_history",
    "reactions",
    "viewer_accounts",
    "viewer_audit_log",
    "viewer_tokens",
}


def synthetic_row(table, number: int) -> dict:
    """A valid row for any table with a serial key, without that key; every value differs per number."""
    row = {}
    for column in table.c:
        if column.primary_key:
            continue
        if column.name in ("account_id", "message_id"):
            row[column.name] = 1
        elif column.name == "chat_id":
            row[column.name] = CHAT
        elif column.nullable:
            continue
        elif isinstance(column.type, String):
            row[column.name] = f"{number}-{column.name}"[: column.type.length]
        elif isinstance(column.type, DateTime):
            row[column.name] = WHEN + timedelta(minutes=number)
        else:
            row[column.name] = number
    return row


def test_every_copied_table_with_a_serial_key_is_advanced():
    """Judged by the DDL PostgreSQL gets, not by the attribute the list is built from."""
    serial = {
        model.__tablename__
        for model in migrate.MIGRATION_MODELS
        if "SERIAL" in str(CreateTable(model.__table__).compile(dialect=postgresql.dialect()))
    }
    assert {model.__tablename__ for model in migrate.SERIAL_ID_MODELS} == serial
    assert serial >= REPORTED


async def test_every_table_takes_a_new_row_on_the_first_try_after_the_move(source, target_url):
    tables = [table for table in Base.metadata.sorted_tables if table.name in REPORTED]
    tables += [m.__table__ for m in migrate.SERIAL_ID_MODELS if m.__tablename__ not in REPORTED]
    message = {"account_id": 1, "chat_id": CHAT, "id": 1, "date": WHEN, "text": "demo"}
    await run_on(
        sqlite_url(source),
        insert(Message).values(message),
        *(delete(table) for table in tables),
        *(
            insert(table).values(id=number, **synthetic_row(table, number))
            for table in tables
            for number in range(1, COPIED_ROWS + 1)
        ),
    )
    await migrate.migrate_sqlite_to_postgres(str(source), target_url)

    # The database's own list of generated keys: no copied table may be missing.
    generated = await run_on(
        target_url,
        migrate.text(
            "SELECT table_name FROM information_schema.columns WHERE table_schema = 'public' "
            "AND (column_default LIKE 'nextval(%' OR is_identity = 'YES')"
        ),
    )
    copied = {model.__tablename__ for model in migrate.MIGRATION_MODELS}
    assert {name for (name,) in generated} & copied == {table.name for table in tables}

    outcome = {}
    for table in tables:
        try:
            statement = insert(table).values(synthetic_row(table, COPIED_ROWS + 1)).returning(table.c.id)
            outcome[table.name] = (await run_on(target_url, statement))[0][0]
        except IntegrityError as error:
            outcome[table.name] = type(error.orig.__cause__).__name__
    assert outcome == {table.name: COPIED_ROWS + 1 for table in tables}


async def test_an_empty_table_starts_at_one_after_the_move(source, target_url):
    await migrate.migrate_sqlite_to_postgres(str(source), target_url)
    table = Base.metadata.tables["viewer_tokens"]
    assert await run_on(target_url, insert(table).values(synthetic_row(table, 1)).returning(table.c.id)) == [(1,)]


# ---------------------------------------------------------------------------
# Viewer usernames: an identity is copied exactly or the move is refused
# ---------------------------------------------------------------------------


def viewer(number: int, username: str) -> dict:
    return {"id": number, "username": username, "password_hash": "hash", "salt": "salt"}


@pytest.mark.parametrize("name", ["x" * 256, "nul\x00name"], ids=["256_characters", "nul"])
async def test_a_username_postgresql_cannot_hold_refuses_the_move_before_any_write(
    source, require_postgres, make_postgres_database, name
):
    # "x" * 255 is another person, who would get the grant of a shortened name.
    accounts = [viewer(1, "viewer"), viewer(7, name)]
    await run_on(sqlite_url(source), insert(ViewerAccount).values(accounts))
    url, _ = make_postgres_database("telegram_archive_pytest_9163")
    with pytest.raises(ValueError, match="viewer_accounts.username") as refusal:
        await migrate.migrate_sqlite_to_postgres(str(source), url)
    assert f"id 7 ({len(name)} characters)" in str(refusal.value)
    assert "id 1 " not in str(refusal.value) and name not in str(refusal.value)
    tables = migrate.text("SELECT count(*) FROM information_schema.tables WHERE table_schema = 'public'")
    assert await run_on(url, tables) == [(0,)]

    command = [sys.executable, SCRIPT, "--sqlite", source, "--postgres", url]
    for options in ([], ["--dry-run"]):
        done = await asyncio.to_thread(subprocess.run, [*command, *options], capture_output=True, text=True)
        assert done.returncode == 1
        assert f"id 7 ({len(name)} characters)" in done.stderr
    assert await run_on(url, tables) == [(0,)]


async def test_the_longest_username_postgresql_holds_moves_unchanged(source, target_url):
    name = "\u00f1" * 255  # characters count, not bytes
    await run_on(sqlite_url(source), insert(ViewerAccount).values(viewer(1, name)))
    await migrate.migrate_sqlite_to_postgres(str(source), target_url)
    assert await run_on(target_url, select(ViewerAccount.username)) == [(name,)]
