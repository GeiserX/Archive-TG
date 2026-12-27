"""The export dialog sends the parameters the export route reads."""

import json
import os
import re
import subprocess

import pytest
from page import CRATES, INDEX_HTML, NODE, STATIC, rust_strings
from test_frontend_audit_fixes import _extract_const_arrow_function

# What the export route accepts: MEDIA_KINDS and MAX_FILE_MB_LIMIT in
# rust/crates/ta-export/src/filters.rs.
MEDIA_KINDS = ("photo", "video", "voice", "video_note", "gif", "sticker", "file")
MAX_FILE_MB_LIMIT = 3900
VENDOR = STATIC / "vendor"


def _node_in_zone(script: str, zone: str) -> object:
    """Run ``script`` with the page's own moment under a browser clock in ``zone``."""
    prelude = f"""
"use strict";
const fs = require('node:fs'), vm = require('node:vm');
const box = vm.createContext({{ console: {{ error() {{}}, warn() {{}}, log() {{}} }} }});
for (const file of ['moment-2.29.4.min.js', 'moment-timezone-with-data-1970-2030-0.5.43.min.js'])
    vm.runInContext(fs.readFileSync({json.dumps(str(VENDOR))} + '/' + file, 'utf8'), box);
const moment = box.moment;
const ref = (value) => ({{ value }});
const t = (key) => key;
"""
    out = subprocess.run(
        [NODE, "-e", prelude + script], capture_output=True, text=True, timeout=30, env={**os.environ, "TZ": zone}
    )
    assert out.returncode == 0, out.stderr
    return json.loads(out.stdout)


def _export_query(from_day: str, to_day: str, zone: str = "Europe/Madrid") -> dict:
    """The from and to of the request ``runExport`` sends for two picked days."""
    run_export = _extract_const_arrow_function(INDEX_HTML.read_text(encoding="utf-8"), "runExport", asynchronous=True)
    return _node_in_zone(
        f"""
let viewerTimezoneLoaded = true;
const selectedChat = ref({{ ref: 'room' }}), viewerTimezone = ref({json.dumps(zone)});
const exportBusy = ref(false), exportRangeInvalid = ref(false), exportSizeInvalid = ref(false);
const exportFormat = ref('json'), exportError = ref(''), isAuthenticated = ref(true);
const exportFromDate = ref({json.dumps(from_day)}), exportToDate = ref({json.dumps(to_day)});
let asked = '';
const fetch = async (url) => {{ asked = url; return {{ ok: false, status: 500, json: async () => ({{}}) }}; }};
{run_export}
runExport().then(() => {{
    const params = new URL(asked, 'http://archive.invalid').searchParams;
    console.log(JSON.stringify(Object.fromEntries(params)));
}});
""",
        "America/New_York",
    )


class TestTheDialog:
    def test_run_export_sends_the_parameters_the_route_reads(self):
        """The dialog's request, as ``runExport`` builds it, names what ``export_chat`` parses."""
        template = INDEX_HTML.read_text(encoding="utf-8")
        start = template.index("const runExport = async () => {")
        body = template[start : template.index("const resp = await fetch(url", start)]
        for name in ("'format', 'html'", "'media'", "'max_file_mb'", "'players'", "'from'", "'to'"):
            assert f"params.set({name}" in body, name
        assert "exportPlayers.value ? 'true' : 'false'" in body
        assert 'min="1" max="3900"' in template
        assert f"mb <= {MAX_FILE_MB_LIMIT}" in template
        filters = (CRATES / "ta-export/src/filters.rs").read_text(encoding="utf-8")
        assert f"pub const MAX_FILE_MB_LIMIT: u64 = {MAX_FILE_MB_LIMIT};" in filters
        # Every kind the route knows, in its order, and all but files ticked.
        kinds = re.findall(r"\{ value: '(\w+)', label: '[^']+', on: (true|false) \}", template)
        assert [name for name, _on in kinds] == list(MEDIA_KINDS)
        assert rust_strings("ta-export/src/filters.rs", "MEDIA_KINDS") == list(MEDIA_KINDS)
        assert [name for name, on in kinds if on == "false"] == ["file"]

    @pytest.mark.parametrize(
        ("from_day", "to_day", "expected"),
        [
            # Summer time starts on 2026-03-29, inside the window.
            ("2026-03-01", "2026-03-31", {"from": "2026-02-28T23:00:00.000Z", "to": "2026-03-31T22:00:00.000Z"}),
            ("2026-03-01", "", {"from": "2026-02-28T23:00:00.000Z"}),
            ("", "2026-03-31", {"to": "2026-03-31T22:00:00.000Z"}),
            # The To day is the one that changes the clock.
            ("", "2026-03-29", {"to": "2026-03-29T22:00:00.000Z"}),
            ("", "", {}),
        ],
    )
    def test_the_picked_days_are_whole_days_in_the_viewer_time_zone(self, from_day, to_day, expected):
        """The API reads a bare date as UTC, so messages near midnight fell on the wrong side."""
        assert _export_query(from_day, to_day) == expected

    @pytest.mark.parametrize(
        ("day", "end"),
        [("2024-09-07", "2024-09-08T04:00:00.000Z"), ("2024-09-08", "2024-09-09T03:00:00.000Z")],
    )
    def test_export_ends_at_the_next_day_when_midnight_is_skipped(self, day, end):
        # Santiago jumped from 23:59 to 01:00. Only the second day starts at 01:00.
        assert _export_query("", day, "America/Santiago") == {"to": end}

    @pytest.mark.parametrize("zone", ["UTC", "America/New_York", "Pacific/Auckland"])
    @pytest.mark.parametrize("viewer_zone", ["UTC", "Europe/Madrid", "America/New_York"])
    def test_a_picked_day_reads_as_that_day(self, zone, viewer_zone):
        format_day = _extract_const_arrow_function(
            INDEX_HTML.read_text(encoding="utf-8"), "formatDayValue", asynchronous=False
        )
        script = f"""
moment.tz.setDefault({json.dumps(viewer_zone)});
const currentLocale = ref('en'), bcp47For = (code) => code;
{format_day}
console.log(JSON.stringify(formatDayValue('2026-03-01')));
"""
        assert _node_in_zone(script, zone) == "Mar 1, 2026"


@pytest.mark.parametrize("available", [True, False])
def test_bounded_export_retries_stats_before_using_the_viewer_timezone(available: bool):
    html = INDEX_HTML.read_text(encoding="utf-8")
    result = _node_in_zone(
        f"""
let viewerTimezoneLoaded = false;
const viewerTimezone = ref('Europe/Madrid'), selectedChat = ref({{ref: 'room'}});
const statsData = ref(null), showStatsUI = ref(false), lastBackupTime = ref(null);
const lastBackupTimeSource = ref(''), listenerActive = ref(false);
const exportBusy = ref(false), exportRangeInvalid = ref(false), exportSizeInvalid = ref(false);
const exportFormat = ref('json'), exportError = ref(''), isAuthenticated = ref(true);
const exportFromDate = ref('2026-01-01'), exportToDate = ref('');
const urls = [];
const fetch = async url => {{
    urls.push(url);
    return {{ok: url === '/api/stats' && {json.dumps(available)}, status: 503, json: async () => ({{timezone: 'Asia/Tokyo'}})}};
}};
{_extract_const_arrow_function(html, "loadStats", asynchronous=True)}
{_extract_const_arrow_function(html, "runExport", asynchronous=True)}
runExport().then(() => console.log(JSON.stringify([urls, exportError.value, exportBusy.value])));
""",
        "America/New_York",
    )
    urls, error, busy = result
    assert urls[0] == "/api/stats"
    assert not busy
    if available:
        assert urls[1] == "/api/chats/room/export?from=2025-12-31T15%3A00%3A00.000Z"
    else:
        assert len(urls) == 1 and error
