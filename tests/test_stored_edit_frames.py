"""The viewer and the event webhook get an edit as the archive stored it.

The database cannot hold everything Telegram sends, so the adapter changes some
texts. What is announced must be what a reload of the page then shows. The real
listener runs against real engines, on SQLite and on PostgreSQL.
"""

# ruff: noqa: F401, F811  (the imported ``archive`` and ``settings`` are fixtures)

import json
from datetime import datetime, timedelta
from unittest.mock import AsyncMock, patch

import pytest
import sqlalchemy as sa
from telethon import events, types

from telegram_archive.event_webhook import EventWebhookSender
from telegram_archive.listener import TelegramListener
from tests.test_storable_values import BASE, HUGE, ROOM, ZERO, Client, archive, back_up, settings

TEXTS = {"zero": ZERO, "surrogate": "a\ud800b", "too_long": HUGE, "plain": "new text"}


async def edit(archive, settings, text: str, url: str = "https://example.invalid/") -> tuple[dict, dict]:
    """Edit message 5 through the real handler; returns the viewer's frame and the webhook's fields."""
    client = Client()
    await back_up(archive, settings, client)
    worker = TelegramListener(settings, archive, client, account_id=1)
    worker._notifier = AsyncMock()
    message = client.message(5)
    message.message, message.edit_date = text, BASE + timedelta(days=1)
    message.entities = [types.MessageEntityTextUrl(offset=0, length=1, url=url)]
    update = events.MessageEdited.Event(message)
    update._chat = client.room
    fired = []
    with (
        patch.object(EventWebhookSender, "wants", return_value=True),
        patch.object(EventWebhookSender, "fire", side_effect=lambda event, context: fired.append((event, context))),
    ):
        await worker.attach()
        try:
            await client.handlers[events.MessageEdited.Event](update)
        finally:
            await worker.stop()
    assert worker.stats["errors"] == 0
    (frame,) = [call.args[2] for call in worker._notifier.notify.await_args_list]
    ((event, context),) = fired
    assert event == "message_edited"
    return frame, context


async def stored(archive) -> tuple[str, list]:
    async with archive.db_manager.engine.connect() as conn:
        row = (
            await conn.execute(sa.text(f"SELECT text, raw_data FROM messages WHERE id = 5 AND chat_id = {ROOM}"))
        ).one()
    return row.text, json.loads(row.raw_data)["entities"]


@pytest.mark.parametrize("case", TEXTS)
async def test_an_edit_is_announced_as_it_was_stored(archive, settings, case):
    frame, context = await edit(archive, settings, TEXTS[case])
    text, entities = await stored(archive)
    assert frame["new_text"] == text
    assert frame["entities"] == entities
    assert context["text"] == context["new_text"] == text
    assert context["old_text"] == "m5"
    # The case itself: what Telegram sent is stored changed, except where the database takes it.
    changed = {"zero": not archive._is_sqlite, "too_long": not archive._is_sqlite, "surrogate": True, "plain": False}
    assert (text != TEXTS[case]) is changed[case]


async def test_the_formatting_is_announced_as_it_was_stored(archive, settings):
    frame, _ = await edit(archive, settings, "new text", url=ZERO)
    _, entities = await stored(archive)
    assert frame["entities"] == entities
    assert entities[0]["url"] == (ZERO if archive._is_sqlite else "a\ufffdb")


async def test_truncated_rich_media_edit_returns_stored_archived_entities(archive, settings):
    await back_up(archive, settings, Client())
    archived = [{"type": "MessageEntityBold", "offset": 0, "length": 2}]
    incoming = [{"type": "MessageEntityItalic", "offset": 0, "length": 2}]
    async with archive.db_manager.async_session_factory() as session:
        await session.execute(
            sa.text("UPDATE messages SET text = :text, raw_data = :raw WHERE id = 5 AND chat_id = :chat"),
            {"text": "ABCD", "raw": json.dumps({"entities": archived}), "chat": ROOM},
        )
        await session.commit()

    status, prior = await archive.update_message_text(
        account_id=1,
        chat_id=ROOM,
        message_id=5,
        new_text="AB",
        edit_date=datetime(2026, 12, 22, 12, 5, 0),
        entities=incoming,
        media_changed=True,
        text_may_be_truncated=True,
        source="listener",
    )
    assert status == "applied"
    assert prior["new_text"] == "ABCD"
    assert prior["new_entities"] == archived
