# SPDX-License-Identifier: GPL-3.0-or-later
"""What is inside a released image. ta-parity runs this there, with the image's own Python.

It only looks at files and installed packages. It never imports the application.
"""

import json
import os
import platform
import re
import sys
from importlib import metadata

root = os.getcwd()
pkg = "telegram_archive" if os.path.isdir(os.path.join(root, "telegram_archive", "db")) else "src"
alembic = None
for candidate in (os.path.join(root, pkg, "alembic"), os.path.join(root, "alembic")):
    if os.path.isdir(candidate):
        alembic = candidate
        break
version = None
try:
    with open(os.path.join(root, pkg, "__init__.py"), encoding="utf-8") as handle:
        found = re.search(r"^__version__\s*=\s*[\"']([^\"']+)", handle.read(), re.M)
    version = found.group(1) if found else None
except OSError:
    pass
dists = {}
for name in ("SQLAlchemy", "alembic", "asyncpg", "aiosqlite", "psycopg2", "psycopg2-binary", "greenlet"):
    try:
        dists[name] = metadata.version(name)
    except metadata.PackageNotFoundError:
        dists[name] = None
db = os.path.join(root, pkg, "db")
print(
    json.dumps(
        {
            "python": platform.python_version(),
            "executable": sys.executable,
            "cwd": root,
            "uid": os.getuid(),
            "gid": os.getgid(),
            "package": pkg,
            "package_db_readable": os.path.isdir(db) and os.access(db, os.R_OK | os.X_OK),
            "alembic_scripts": alembic,
            "alembic_env": bool(alembic) and os.path.isfile(os.path.join(alembic, "env.py")),
            "app_version": version,
            "dists": dists,
        }
    )
)
