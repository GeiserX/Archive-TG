"""How often the number of accounts is read, and what happens when a second one is added.

With one account a limited login and the backup read the ``users`` row. Every
account writes that row, so its names stop being theirs the moment a second
account exists. SQLite and PostgreSQL.
"""

# ruff: noqa: F401, F811  (the imported ``archive``, ``capture`` and ``push`` are fixtures)

from unittest.mock import AsyncMock, patch

import pytest
from sqlalchemy import insert, text

from telegram_archive.db.adapter import DatabaseAdapter, SenderSource, sender_source_for
from telegram_archive.db.models import Account
from telegram_archive.web import main as web_main
from tests.test_capture_names import GROUP_ID, KINDS, NO_NAME, PERSON, expected, person
from tests.test_capture_names import archive as capture
from tests.test_sender_details import GROUP, SENDER, SHARED, archive, body, get, places, push, ref, seed, shared_details


async def add_account_elsewhere(db, account: int) -> None:
    """A second account as another process adds it: this one hears nothing of it."""
    async with db.db_manager.async_session_factory() as session:
        await session.execute(insert(Account).values(id=account, label=f"account {account}"))
        await session.commit()


# ============================================================================
# The backup
# ============================================================================


@pytest.mark.parametrize("accounts", [(1,), (1, 2)])
async def test_a_batch_of_forwards_counts_the_accounts_once(capture, accounts):
    await capture.seed(accounts)
    await capture.private_chat(1, "Onefirst")
    await capture.shared("Onefirst")
    with patch.object(capture.db, "get_account_ids", wraps=capture.db.get_account_ids) as count:
        for number in range(10, 30):
            assert await capture.capture(1, "forward", number=number) == "Onefirst"
        assert count.await_count == 1
        # A new batch asks again.
        await capture.backup(1)._commit_batch([], GROUP_ID)
        await capture.capture(1, "forward", number=30)
        assert count.await_count == 2


@pytest.mark.parametrize("kind", KINDS)
async def test_an_account_this_process_adds_counts_at_once(capture, kind):
    await capture.seed(accounts=(1,))
    await capture.shared("Onefirst", "Onelast")
    assert await capture.capture(1, kind, number=11) == expected(kind, "Onefirst Onelast")
    if not capture.db._is_sqlite:
        # ``seed`` names the ids itself, so PostgreSQL's sequence has not moved yet.
        async with capture.db.db_manager.async_session_factory() as session:
            await session.execute(text("SELECT setval(pg_get_serial_sequence('accounts', 'id'), 1)"))
            await session.commit()
    # Another adapter: the scheduler, the listener and the backup each have their own.
    await DatabaseAdapter(capture.db.db_manager).ensure_account(telegram_user_id=2, env_index=2, label="Second")
    await capture.shared("Twofirst", "Twolast")
    # In the middle of a batch: neither the kept name nor the shared one.
    assert await capture.capture(1, kind, number=12) == NO_NAME[kind]
    assert capture.requests() == 0


@pytest.mark.parametrize("kind", KINDS)
async def test_a_name_is_never_read_with_an_old_count(capture, kind):
    """The count is still kept, and the shared row is read after another process added an account."""
    await capture.seed(accounts=(1,))
    assert await capture.backup(1)._has_one_account() is True
    await add_account_elsewhere(capture.db, 2)
    await capture.shared("Twofirst", "Twolast")
    assert await capture.capture(1, kind) == NO_NAME[kind]
    assert await capture.backup(1)._has_one_account() is False
    assert capture.requests() == 0


async def test_a_kept_name_goes_with_the_next_batch(capture):
    await capture.seed(accounts=(1,))
    await capture.shared("Archfirst")
    assert await capture.capture(1, "forward", number=11) == "Archfirst"
    await add_account_elsewhere(capture.db, 2)
    await capture.backup(1)._commit_batch([], GROUP_ID)
    assert await capture.capture(1, "forward", number=12) is None


async def test_the_count_and_the_row_come_from_one_statement(capture):
    await capture.seed(accounts=(1,))
    await capture.shared("Archfirst")
    one, row = await capture.db.get_user_if_only_account(PERSON)
    assert one is True and row == await capture.db.get_user_by_id(PERSON)
    assert await capture.db.get_user_if_only_account(PERSON + 1) == (True, None)
    await add_account_elsewhere(capture.db, 2)
    assert await capture.db.get_user_if_only_account(PERSON) == (False, None)


async def test_a_count_that_cannot_be_read_is_not_kept_past_the_batch(capture):
    await capture.seed(accounts=(1,))
    await capture.shared("Archfirst")
    with patch.object(capture.db, "get_account_ids", AsyncMock(side_effect=RuntimeError("down"))):
        assert await capture.capture(1, "forward", number=11) is None
    await capture.backup(1)._commit_batch([], GROUP_ID)
    assert await capture.backup(1)._has_one_account() is True


# ============================================================================
# The viewer
# ============================================================================


@pytest.mark.parametrize("grant", [{"allowed_accounts": {2}}, {"allowed_chat_refs": {ref(2)}}])
async def test_a_request_that_saw_one_account_never_reads_the_names_of_two(archive, monkeypatch, grant):
    """The second account comes in after the request chose its source and before it reads."""
    await seed(archive, accounts=(2,))
    named = [place for place, url in places(2).items() if shared_details(body(await get(url, **grant)))]
    assert {"messages", "by date", "pinned", "gallery", "json export", "html export", "chat list"} <= set(named)

    second = iter(range(10, 100))

    async def then_another_account(*args):
        source = await sender_source_for(*args)
        await add_account_elsewhere(archive, next(second))
        return source

    monkeypatch.setattr(web_main, "sender_source_for", then_another_account)
    for place in named:
        async with archive.db_manager.async_session_factory() as session:
            await session.execute(Account.__table__.delete().where(Account.id != 2))
            await session.commit()
        response = await get(places(2)[place], **grant)
        assert response.status_code == 200, place
        assert shared_details(body(response)) == [], place


async def test_only_a_limited_reader_depends_on_the_count(archive):
    await seed(archive, accounts=(2,))
    assert await sender_source_for(archive, None, None) is SenderSource.ARCHIVE
    assert await sender_source_for(archive, {2}, None) is SenderSource.ONLY_ACCOUNT
    await add_account_elsewhere(archive, 1)
    for source, name in ((SenderSource.ARCHIVE, SHARED[0]), (SenderSource.ONLY_ACCOUNT, None)):
        rows = await archive.get_messages_paginated(GROUP[2], account_id=2, senders=source)
        assert {row["first_name"] for row in rows if row["sender_id"] == SENDER} == {name}


# ============================================================================
# Push
# ============================================================================


async def test_a_notification_counts_the_accounts_once(archive, push):
    with patch.object(archive, "get_account_ids", wraps=archive.get_account_ids) as count:
        sent = await push()
    assert len(sent) == 4  # three of them limited
    assert count.await_count == 1


async def test_a_notification_to_open_readers_counts_nothing(archive, push):
    with patch.object(archive, "get_account_ids", wraps=archive.get_account_ids) as count:
        subscriptions = await web_main.push_manager.get_subscriptions(None)
    assert len(subscriptions) == 1
    assert count.await_count == 0


async def test_a_shared_name_that_cannot_be_read_costs_nobody_the_notification(archive, push):
    with patch.object(archive, "get_user_by_id", AsyncMock(side_effect=RuntimeError("down"))):
        assert await push(account=1) == {
            "open": "hello",
            "both": "Onefirst Onelast: hello",
            "elsewhere": "Onefirst Onelast: hello",
        }


async def test_an_own_name_that_cannot_be_read_is_never_replaced_by_the_shared_one(archive, push):
    real = archive.get_chat_by_id

    async def only_the_sender_fails(chat_id, **kwargs):
        if chat_id == SENDER:
            raise RuntimeError("down")
        return await real(chat_id, **kwargs)

    with patch.object(archive, "get_chat_by_id", only_the_sender_fails):
        assert await push(account=1) == {
            "open": "Archfirst Archlast: hello",
            "both": "hello",
            "elsewhere": "hello",
        }
