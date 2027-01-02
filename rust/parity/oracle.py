# SPDX-License-Identifier: GPL-3.0-or-later
"""The answers that only the released Python program can give.

ta-parity in rust/tools/parity runs this in a checkout of that release, with its
locked packages. A request is a JSON list: an operation and its arguments. With
a request as the argument it prints one answer. Without one it answers each line
of standard input. Every answer is one line of JSON.
"""

import json
import os
import platform
import runpy
import sys
from contextlib import contextmanager


@contextmanager
def engine(url):
    import sqlalchemy as sa

    found = sa.create_engine(url)
    try:
        yield found
    finally:
        found.dispose()


def version():
    from telegram_archive import __version__

    return {"python": platform.python_version(), "telegram_archive": __version__}


def upgrade(url, revision):
    from alembic import command

    from telegram_archive.db.migrations import alembic_config

    os.environ["DATABASE_URL"] = url
    command.upgrade(alembic_config(), revision)


def create_all(url):
    from telegram_archive.db.models import Base

    with engine(url) as db:
        Base.metadata.create_all(db)


def snapshot(url):
    """The schema as the release's own parity test reflects it."""
    return runpy.run_path("tests/test_schema_parity.py")["_snapshot"](url)


def load(url):
    """Load every row through the ORM, and name the Alembic revision of the archive."""
    import sqlalchemy as sa
    from alembic.runtime.migration import MigrationContext
    from alembic.script import ScriptDirectory
    from sqlalchemy.orm import Session

    from telegram_archive.db.migrations import alembic_config
    from telegram_archive.db.models import Base

    rows = {}
    with engine(url) as db:
        with db.connect() as conn:
            current = MigrationContext.configure(conn).get_current_heads()
        with Session(db) as session:
            for mapper in Base.registry.mappers:
                objects = session.scalars(sa.select(mapper.class_)).all()
                for item in objects:
                    for attribute in mapper.column_attrs:
                        getattr(item, attribute.key)
                rows[mapper.local_table.name] = len(objects)
    heads = ScriptDirectory.from_config(alembic_config()).get_heads()
    return {"heads": sorted(heads), "current": sorted(current), "rows": rows}


def write(url):
    """Write through the ORM to every table that v10 indexes, and to chat_folders."""
    from datetime import datetime

    from sqlalchemy.orm import Session

    from telegram_archive.db import models as m

    at = datetime(2024, 1, 1, 12, 0, 0, 123456)
    chat = {"account_id": 1, "chat_id": -100}
    with engine(url) as db, Session(db) as session, session.begin():
        # Each group needs the rows before it. 9.x knows no folder ref, so its folder gets none.
        for group in (
            [m.Chat(account_id=1, id=-100, type="group", title="rollback")],
            [
                m.Message(**chat, id=1, date=at, text="rollback", is_deleted=1, deleted_at=at),
                m.Media(**chat, id="rollback", message_id=1, type="voice"),
            ],
            [
                m.MessageVersion(**chat, message_id=1, date=at, change_hash="0" * 64, captured_at=at),
                m.ReactionHistory(**chat, message_id=1, emoji="x", count=0, previous_count=1, observed_at=at),
                m.MediaTranscript(account_id=1, media_id="rollback", status="completed", completed_at=at),
                m.ChatFolder(account_id=1, id=2, title="rollback"),
            ],
        ):
            session.add_all(group)
            session.flush()


def search(samples):
    """The PostgreSQL expression, and per sample if it has words and its FTS5 query."""
    global fts
    fts = globals().get("fts") or runpy.run_path("telegram_archive/db/fts.py")
    found = [[fts["search_has_words"](text), fts["fts_match_query"](text)] for text in samples]
    return [fts["PG_TSQUERY_FROM_SEARCH"], found]


def openapi():
    from telegram_archive.web.main import app

    return app.openapi()


OPERATIONS = {f.__name__: f for f in (version, upgrade, create_all, snapshot, load, write, search, openapi)}


def main():
    # Nothing but the answers may reach standard output.
    out, sys.stdout = sys.stdout, sys.stderr
    sys.path.insert(0, os.getcwd())
    for request in sys.argv[1:] or sys.stdin:
        name, *args = json.loads(request)
        print(json.dumps(OPERATIONS[name](*args)), file=out, flush=True)


if __name__ == "__main__":
    main()
