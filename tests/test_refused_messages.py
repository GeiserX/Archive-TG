"""A message the database refuses is recorded before the chat's position moves past it.

The log line alone is gone after a log rotation. The real backup, listener and
importer run against real engines, on SQLite and on PostgreSQL.
"""

# ruff: noqa: F401, F811  (the imported ``archive`` and ``settings`` are fixtures)

import asyncio
import json
from datetime import datetime

import pytest
from telethon import events

from telegram_archive.db import adapter as adapter_module
from telegram_archive.db.adapter import DatabaseAdapter
from telegram_archive.db.base import DatabaseManager
from telegram_archive.db.models import account_metadata_key
from tests.test_storable_values import (
    ROOM,
    TOO_BIG,
    Client,
    archive,
    back_up,
    import_export,
    listen,
    position,
    settings,
    stored_ids,
    write_export,
)

KEY = f"refused_messages_{ROOM}"


async def record(db: DatabaseAdapter, key: str = KEY) -> dict | None:
    raw = await db.get_metadata(key)
    return json.loads(raw) if raw else None


def bad(number: int) -> dict:
    """A message with an id no column can hold."""
    date = datetime(2026, 1, 1)
    return {"id": number, "chat_id": ROOM, "date": date, "text": "m", "reply_to_msg_id": TOO_BIG, "raw_data": {}}


@pytest.mark.parametrize("batch_size", [2, 100])
async def test_the_record_is_there_before_the_position_moves(archive, settings, monkeypatch, batch_size):
    settings.batch_size, settings.checkpoint_interval = batch_size, 1
    seen = []
    real = DatabaseAdapter.update_sync_status

    async def watched(self, chat_id, last_message_id, message_count, *, account_id):
        if chat_id == ROOM and last_message_id >= 3:
            seen.append(await record(self))
        return await real(self, chat_id, last_message_id, message_count, account_id=account_id)

    monkeypatch.setattr(DatabaseAdapter, "update_sync_status", watched)
    await back_up(archive, settings, Client("refused"))
    assert await position(archive) == [5]
    assert seen and all(entry["total"] == 1 and list(entry["messages"]) == ["3"] for entry in seen)


async def test_the_position_stays_when_the_record_cannot_be_written(archive, settings, monkeypatch):
    async def full(*_args, **_kwargs):
        raise RuntimeError("disk full")

    with monkeypatch.context() as patch:
        patch.setattr(DatabaseAdapter, "_record_refused_messages", full)
        await back_up(archive, settings, Client("refused"))
    assert await position(archive) in ([], [0])

    # The next run reads the message again, and this time it is noted.
    await back_up(archive, settings, Client("refused"))
    assert await position(archive) == [5]
    assert list((await record(archive))["messages"]) == ["3"]


async def test_the_record_survives_a_restart(archive, settings):
    await back_up(archive, settings, Client("refused"))
    manager = DatabaseManager(archive.db_manager.database_url)
    await manager.init()
    try:
        restarted = DatabaseAdapter(manager)
        await back_up(restarted, settings, Client("refused", through=6))
        assert await stored_ids(restarted) == [1, 2, 4, 5, 6]
        kept = await record(restarted)
    finally:
        await manager.close()
    assert kept["total"] == 1
    assert list(kept["messages"]) == ["3"]
    # The kind of error, never the value.
    assert kept["messages"]["3"].isidentifier()


async def test_the_listener_and_the_import_record_it_too(archive, settings, tmp_path):
    client = Client("refused", through=1)
    await back_up(archive, settings, client)
    await listen(archive, settings, client, (2, 3, 4))
    assert list((await record(archive))["messages"]) == ["3"]

    # An edit of a message the archive does not hold takes the same way in.
    async with archive.db_manager.async_session_factory() as session:
        await session.execute(adapter_module.delete(adapter_module.Metadata))
        await session.commit()
    await listen(archive, settings, client, (3,), event=events.MessageEdited)
    assert list((await record(archive))["messages"]) == ["3"]

    await import_export(archive, tmp_path, write_export(tmp_path / "export", "refused"))
    assert (await record(archive))["total"] == 1


async def test_each_account_and_chat_has_its_own_record(archive):
    second = await archive.ensure_account(telegram_user_id=2, env_index=2, label="Second")
    await archive.insert_messages_batch([bad(7), {**bad(8), "chat_id": ROOM - 5}], account_id=second)
    await archive.insert_messages_batch([bad(9)], account_id=1)
    assert list((await record(archive))["messages"]) == ["9"]
    assert list((await record(archive, account_metadata_key(KEY, second)))["messages"]) == ["7"]
    other = account_metadata_key(f"refused_messages_{ROOM - 5}", second)
    assert list((await record(archive, other))["messages"]) == ["8"]


async def test_the_record_is_bounded_and_counts_each_message_once(archive, monkeypatch):
    monkeypatch.setattr(adapter_module, "REFUSED_MESSAGES_RECORD_LIMIT", 3)
    await archive.insert_messages_batch([bad(number) for number in (2, 9, 10)], account_id=1)
    await archive.insert_messages_batch([bad(9), bad(100)], account_id=1)
    kept = await record(archive)
    assert (kept["total"], list(kept["messages"])) == (4, ["9", "10", "100"])


async def test_two_writers_keep_each_others_messages(archive):
    """The backup and the listener can meet a refused message of one chat at the same moment."""
    writers = [archive._record_refused_messages(ROOM, {number: "DataError"}, account_id=1) for number in range(1, 9)]
    await asyncio.gather(*writers)
    kept = await record(archive)
    assert (kept["total"], list(kept["messages"])) == (8, [str(number) for number in range(1, 9)])


@pytest.mark.parametrize("damaged", ["", "{", "[]", '{"total": "x", "messages": {"x": "y"}}'])
async def test_a_record_that_cannot_be_read_is_started_again(archive, damaged):
    await archive.set_metadata(KEY, damaged)
    await archive.insert_messages_batch([bad(4)], account_id=1)
    assert list((await record(archive))["messages"]) == ["4"]
