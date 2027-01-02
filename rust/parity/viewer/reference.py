# SPDX-License-Identifier: GPL-3.0-or-later
"""Isolated, test-only Python viewer of the released version. Run in its checkout."""

import mimetypes
import os
import time
from datetime import datetime

import uvicorn


def builtin_mime_types():
    """Guess media types only from Python's own table, as the 9.x viewer image does.

    That image installs no mime.types file. Without this, the expected types
    follow the host: a Mac's /etc/apache2/mime.types answers image/x-icon for
    .ico, a Debian /etc/mime.types answers image/vnd.microsoft.icon.
    """
    mimetypes.knownfiles = []
    mimetypes.init()


def main():
    builtin_mime_types()
    from telegram_archive import message_utils
    from telegram_archive.web import main as viewer

    # Leave the event loop's monotonic clock alone. All ORM defaults call
    # message_utils.utcnow_naive, including ones bound before this patch.
    epoch = int(os.environ["PARITY_EPOCH"])

    class Clock(datetime):
        @classmethod
        def now(cls, tz=None):
            return datetime.fromtimestamp(epoch, tz)

    message_utils.datetime = Clock
    time.time = lambda: float(epoch)
    uvicorn.run(
        viewer.app, host="127.0.0.1", port=int(os.environ["VIEWER_PORT"]), log_level="error", proxy_headers=False
    )


if __name__ == "__main__":
    main()
