"""
Migration utilities for Telegram Backup database.

Provides tools to migrate data between SQLite and PostgreSQL.
"""

import logging
import os
from collections import Counter
from urllib.parse import quote_plus

from sqlalchemy import func, insert, select, text, tuple_
from sqlalchemy.exc import SQLAlchemyError
from sqlalchemy.ext.asyncio import AsyncConnection, AsyncSession

from .base import DatabaseManager
from .cleaning import clean_values, storable_rows
from .models import (
    Account,
    AppSettings,
    AvatarHistory,
    Base,
    Chat,
    ChatFolder,
    ChatFolderMember,
    CustomEmoji,
    ForumTopic,
    Media,
    MediaTranscript,
    MediaVersion,
    Message,
    MessageSnapshot,
    MessageVersion,
    Metadata,
    PushSubscription,
    Reaction,
    ReactionHistory,
    SyncStatus,
    User,
    ViewerAccount,
    ViewerAuditLog,
    ViewerSession,
    ViewerToken,
)

logger = logging.getLogger(__name__)

# Account leads: it is the registry every account_id below points at, and it
# carries real data — label, telegram_user_id (filled on first login) — that
# the target's own 022 seed cannot recreate: it only knows (1, 'default', NULL).
MIGRATION_MODELS = [
    Account,
    User,
    Chat,
    AvatarHistory,
    Message,
    MessageVersion,
    MessageSnapshot,
    Media,
    MediaVersion,
    MediaTranscript,
    Reaction,
    ReactionHistory,
    CustomEmoji,
    SyncStatus,
    Metadata,
    PushSubscription,
    ForumTopic,
    ChatFolder,
    ChatFolderMember,
    ViewerAccount,
    ViewerAuditLog,
    ViewerSession,
    ViewerToken,
    AppSettings,
]


# ORM tables the copy leaves behind, each with the reason. A new table lands in
# MIGRATION_MODELS or here (tests/test_db_migrate.py checks), so a move to
# PostgreSQL never drops one silently.
MIGRATION_EXCLUDED: dict[str, str] = {}

# Copied tables whose key PostgreSQL assigns from a sequence. Rows are copied with
# their ids, so the sequence has to move past them or the next insert collides with
# a copied row. Read from the models, so a new table cannot be forgotten.
SERIAL_ID_MODELS = [model for model in MIGRATION_MODELS if model.__table__.autoincrement_column is not None]


async def _reset_id_sequence(conn: AsyncConnection, model) -> None:
    """Move a serial key's sequence past the copied rows. Both names come from the models."""
    table, column = model.__tablename__, model.__table__.autoincrement_column.name
    await conn.execute(
        text(
            f"SELECT setval(pg_get_serial_sequence('{table}', '{column}'), "
            f"COALESCE((SELECT MAX({column}) FROM {table}), 0) + 1, false)"
        )
    )


def _is_missing_table_error(exc: Exception, table_name: str) -> bool:
    """Return True only for the anchored dialect messages for a missing table.

    Deliberately strict: loose containment (any "does not exist" plus the table
    name appearing anywhere, including in the echoed SQL statement) could
    classify real errors — schema drift, dropped connections — as "table
    missing" and silently report 0 records during migration verification.
    """
    message = str(exc).lower()
    table = table_name.lower()
    return (
        f"no such table: {table}" in message  # SQLite / aiosqlite
        or f'relation "{table}" does not exist' in message  # PostgreSQL / asyncpg
    )


async def _count_model_records(session: AsyncSession, model: type[Base], missing_table_is_zero: bool = False) -> int:
    """Count records for a model, optionally treating missing legacy tables as empty."""
    table_name = model.__tablename__
    try:
        result = await session.execute(select(func.count()).select_from(model))
    except SQLAlchemyError as exc:
        if missing_table_is_zero and _is_missing_table_error(exc, table_name):
            await session.rollback()
            logger.info(f"  {table_name}: source table missing; treating as 0 records")
            return 0
        raise
    return result.scalar() or 0


async def check_viewer_usernames(source: DatabaseManager) -> None:
    """Raise when PostgreSQL cannot hold a viewer's username exactly as it is.

    The username is the identity a trusted proxy or a login presents. Shortened
    or changed, a grant would belong to whoever has the new name. The message
    names the row and the length only: a username is private.
    """
    limit = ViewerAccount.__table__.c.username.type.length
    async with source.get_session() as session:
        if not await _count_model_records(session, ViewerAccount, missing_table_is_zero=True):
            return
        accounts = (await session.execute(select(ViewerAccount.id, ViewerAccount.username))).all()
    refused = [
        f"id {row.id} ({len(row.username)} characters)"
        for row in accounts
        if clean_values(ViewerAccount, {"username": row.username}, postgresql=True)["username"] != row.username
    ]
    if refused:
        raise ValueError(
            f"viewer_accounts.username cannot be stored unchanged in PostgreSQL for {', '.join(refused)}. "
            f"The limit is {limit} characters, without NUL characters. Nothing was copied. "
            "Rename or delete these viewer accounts in the SQLite archive, then run the move again."
        )


async def migrate_sqlite_to_postgres(
    sqlite_path: str = None, postgres_url: str = None, batch_size: int = 1000
) -> dict[str, int]:
    """
    Migrate data from SQLite to PostgreSQL.

    Args:
        sqlite_path: Path to SQLite database file.
                    Defaults to DB_PATH env var or /data/backups/telegram_backup.db
        postgres_url: PostgreSQL connection URL.
                     Defaults to building from POSTGRES_* env vars
        batch_size: Number of records to migrate per batch

    Returns:
        Dict with counts of migrated records per table

    Example:
        from telegram_archive.db.migrate import migrate_sqlite_to_postgres
        import asyncio

        result = asyncio.run(migrate_sqlite_to_postgres())
        print(f"Migrated: {result}")
    """
    # Resolve SQLite path - check v2 env vars first for backward compatibility
    if sqlite_path is None:
        sqlite_path = os.getenv("DATABASE_PATH")  # v2: full path
        if not sqlite_path:
            db_dir = os.getenv("DATABASE_DIR")  # v2: directory only
            if db_dir:
                sqlite_path = os.path.join(db_dir, "telegram_backup.db")
        if not sqlite_path:
            sqlite_path = os.getenv("DB_PATH")  # v3: new variable
        if not sqlite_path:
            backup_path = os.getenv("BACKUP_PATH", "/data/backups")
            sqlite_path = os.path.join(backup_path, "telegram_backup.db")
        sqlite_path = os.path.abspath(sqlite_path)

    if not os.path.exists(sqlite_path):
        raise FileNotFoundError(f"SQLite database not found: {sqlite_path}")

    # Resolve PostgreSQL URL
    if postgres_url is None:
        host = os.getenv("POSTGRES_HOST", "localhost")
        port = os.getenv("POSTGRES_PORT", "5432")
        user = quote_plus(os.getenv("POSTGRES_USER", "telegram"))
        password = quote_plus(os.getenv("POSTGRES_PASSWORD", ""))
        db = os.getenv("POSTGRES_DB", "telegram_backup")
        postgres_url = f"postgresql+asyncpg://{user}:{password}@{host}:{port}/{db}"

    sqlite_url = f"sqlite+aiosqlite:///{sqlite_path}"

    logger.info(f"Migrating from SQLite ({sqlite_path}) to PostgreSQL")

    # Initialize both database connections
    source = DatabaseManager(sqlite_url)
    await source.init()

    target = DatabaseManager(postgres_url)
    await target.init()

    counts = {}

    try:
        # Before the first write to PostgreSQL.
        await check_viewer_usernames(source)

        # Create tables in PostgreSQL (checkfirst=True skips existing tables)
        async with target.engine.begin() as conn:
            await conn.run_sync(lambda sync_conn: Base.metadata.create_all(sync_conn, checkfirst=True))

        # Migration order matters due to foreign key relationships.
        for model in MIGRATION_MODELS:
            counts[model.__tablename__] = await _migrate_table(source, target, model, batch_size)
        async with target.engine.begin() as conn:
            for model in SERIAL_ID_MODELS:
                await _reset_id_sequence(conn, model)

        logger.info(f"Migration complete: {counts}")

    finally:
        await source.close()
        await target.close()

    return counts


async def _migrate_table(source: DatabaseManager, target: DatabaseManager, model, batch_size: int) -> int:
    """Migrate a single table from source to target."""
    table_name = model.__tablename__
    total = 0

    async with source.get_session() as src_session:
        # Get total count
        total_records = await _count_model_records(src_session, model, missing_table_is_zero=True)

        if total_records == 0:
            logger.info(f"  {table_name}: 0 records (empty)")
            return 0

        logger.info(f"  {table_name}: migrating {total_records} records...")

        # Stream records in primary-key keyset order. LIMIT/OFFSET over an
        # unordered scan let a source that changed mid-copy (or a planner that
        # varied its scan order) shift a later window and silently skip rows
        # that were still present; the ordered cursor removes that entire
        # failure class for SURVIVING rows. It cannot copy a row deleted
        # before its batch is read, nor track a primary key that mutates
        # mid-copy — so still run the copy with the backup container stopped
        # (rows written behind the cursor are also not re-read).
        pk_columns = list(model.__mapper__.primary_key)
        last_key = None
        while True:
            stmt = select(model).order_by(*pk_columns).limit(batch_size)
            if last_key is not None:
                if len(pk_columns) == 1:
                    stmt = stmt.where(pk_columns[0] > last_key[0])
                else:
                    stmt = stmt.where(tuple_(*pk_columns) > last_key)
            result = await src_session.execute(stmt)
            records = result.scalars().all()

            if not records:
                break
            last_key = tuple(getattr(records[-1], column.key) for column in pk_columns)

            # Write batch to target
            async with target.get_session() as tgt_session:
                rows = [{c.key: getattr(record, c.key) for c in model.__table__.c} for record in records]
                # SQLite holds values that PostgreSQL refuses
                rows = await tgt_session.run_sync(
                    lambda session, rows=rows: storable_rows(session.connection(), model.__table__, rows)
                )
                for record, row in zip(records, rows, strict=True):
                    # Detach from source session and merge into target
                    src_session.expunge(record)
                    for key, value in row.items():
                        setattr(record, key, value)
                    await tgt_session.merge(record)
                await tgt_session.commit()

            total += len(records)

            if total % 10000 == 0:
                logger.info(f"    {table_name}: {total}/{total_records} migrated")
            if len(records) < batch_size:
                break

    logger.info(f"  {table_name}: {total} records migrated")
    return total


async def backfill_avatar_history(sqlite_path: str, postgres_url: str, *, dry_run: bool = False) -> dict[str, int]:
    """Add the ``avatar_history`` rows an earlier move left behind, and touch nothing else.

    Releases before 9.16.3 did not copy the table. The target has been in use
    since, so its own rows may hold the same ids as the old ones: rows are
    compared by content, and the missing ones take new ids. Readers order by
    ``seen_at``, not by id. A second run finds every row present and adds none.

    Returns:
        ``source`` (rows in SQLite), ``present`` (already in PostgreSQL) and
        ``missing`` (added, or with ``dry_run`` only counted).
    """
    # Connecting to a path that does not exist would create an empty archive there.
    if not os.path.exists(sqlite_path):
        raise FileNotFoundError(f"SQLite database not found: {sqlite_path}")

    columns = [column for column in AvatarHistory.__table__.c if column.key != "id"]
    source = DatabaseManager(f"sqlite+aiosqlite:///{sqlite_path}")
    target = DatabaseManager(postgres_url)
    try:
        await source.init()
        await target.init()

        rows = []
        async with source.get_session() as session:
            if await _count_model_records(session, AvatarHistory, missing_table_is_zero=True):
                rows = (await session.execute(select(*columns).order_by(AvatarHistory.id))).all()

        async with target.engine.begin() as conn:
            if not dry_run:
                # Two runs at once would each add the same rows.
                await conn.execute(text("LOCK TABLE avatar_history IN SHARE ROW EXCLUSIVE MODE"))
            unmatched = Counter(tuple(row) for row in await conn.execute(select(*columns)))
            missing = []
            for row in map(tuple, rows):
                if unmatched[row]:
                    unmatched[row] -= 1
                else:
                    missing.append(dict(zip((column.key for column in columns), row, strict=True)))
            if missing and not dry_run:
                await _reset_id_sequence(conn, AvatarHistory)
                await conn.execute(insert(AvatarHistory.__table__), missing)
    finally:
        await source.close()
        await target.close()

    return {"source": len(rows), "present": len(rows) - len(missing), "missing": len(missing)}


async def verify_migration(sqlite_path: str = None, postgres_url: str = None) -> dict[str, dict[str, int]]:
    """
    Verify migration by comparing record counts.

    Returns:
        Dict with table names and counts from both databases
    """
    # Resolve SQLite path - check v2 env vars first for backward compatibility
    if sqlite_path is None:
        sqlite_path = os.getenv("DATABASE_PATH")  # v2: full path
        if not sqlite_path:
            db_dir = os.getenv("DATABASE_DIR")  # v2: directory only
            if db_dir:
                sqlite_path = os.path.join(db_dir, "telegram_backup.db")
        if not sqlite_path:
            sqlite_path = os.getenv("DB_PATH")  # v3: new variable
        if not sqlite_path:
            backup_path = os.getenv("BACKUP_PATH", "/data/backups")
            sqlite_path = os.path.join(backup_path, "telegram_backup.db")
        sqlite_path = os.path.abspath(sqlite_path)

    if postgres_url is None:
        host = os.getenv("POSTGRES_HOST", "localhost")
        port = os.getenv("POSTGRES_PORT", "5432")
        user = quote_plus(os.getenv("POSTGRES_USER", "telegram"))
        password = quote_plus(os.getenv("POSTGRES_PASSWORD", ""))
        db = os.getenv("POSTGRES_DB", "telegram_backup")
        postgres_url = f"postgresql+asyncpg://{user}:{password}@{host}:{port}/{db}"

    sqlite_url = f"sqlite+aiosqlite:///{sqlite_path}"

    source = DatabaseManager(sqlite_url)
    await source.init()

    target = DatabaseManager(postgres_url)
    await target.init()

    results = {}
    models = MIGRATION_MODELS

    try:
        for model in models:
            table_name = model.__tablename__

            async with source.get_session() as session:
                sqlite_count = await _count_model_records(session, model, missing_table_is_zero=True)

            async with target.get_session() as session:
                postgres_count = await _count_model_records(session, model)

            results[table_name] = {
                "sqlite": sqlite_count,
                "postgres": postgres_count,
                "match": sqlite_count == postgres_count,
            }

    finally:
        await source.close()
        await target.close()

    return results
