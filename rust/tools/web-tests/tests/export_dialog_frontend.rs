// SPDX-License-Identifier: GPL-3.0-or-later
use ta_web_tests::*;

#[test]
fn run_export_sends_the_parameters_the_route_reads() {
    let body = cut(
        &HTML,
        "const runExport = async () => {",
        "const resp = await fetch(url",
    );
    for name in [
        "'format', 'html'",
        "'media'",
        "'max_file_mb'",
        "'players'",
        "'from'",
        "'to'",
    ] {
        assert!(body.contains(&format!("params.set({name}")), "{name}");
    }
    assert!(body.contains("exportPlayers.value ? 'true' : 'false'"));
    contains(&HTML, &[r#"min="1" max="3900""#, "mb <= 3900"]);
    let filters = "ta-export/src/filters.rs";
    assert!(
        read(format!("{CRATES}/{filters}")).contains("pub const MAX_FILE_MB_LIMIT: u64 = 3900;")
    );

    let kinds = [
        "photo",
        "video",
        "voice",
        "video_note",
        "gif",
        "sticker",
        "file",
    ];
    let pattern = re(r"\{ value: '(\w+)', label: '[^']+', on: (true|false) \}");
    let options: Vec<_> = pattern
        .captures_iter(&HTML)
        .map(|c| c.extract::<2>().1)
        .collect();
    assert_eq!(
        options.iter().map(|[name, _]| *name).collect::<Vec<_>>(),
        kinds
    );
    assert_eq!(rust_strings(filters, "MEDIA_KINDS"), kinds);
    let off: Vec<_> = options
        .into_iter()
        .filter(|[_, on]| *on == "false")
        .map(|[name, _]| name)
        .collect();
    assert_eq!(off, ["file"]);
}

fn in_zone(script: &str, zone: &str) -> Value {
    let clock = r#"
"use strict";
const fs = require('node:fs'), vm = require('node:vm');
const box = vm.createContext({ console: { error() {}, warn() {}, log() {} } });
for (const file of ['moment-2.29.4.min.js', 'moment-timezone-with-data-1970-2030-0.5.43.min.js'])
    vm.runInContext(fs.readFileSync(VENDOR_PATH + '/' + file, 'utf8'), box);
const moment = box.moment;
const ref = (value) => ({ value });
const t = (key) => key;
"#
    .replace("VENDOR_PATH", &dumps(&json!(repo_root().join(VENDOR))));
    parse_json(&node_eval(&(clock + script), 30, &[("TZ", zone)]))
}

fn query(from: &str, to: &str, zone: &str) -> Value {
    let script = r"
let viewerTimezoneLoaded = true;
const selectedChat = ref({ ref: 'room' }), viewerTimezone = ref(VIEWER_ZONE);
const exportBusy = ref(false), exportRangeInvalid = ref(false), exportSizeInvalid = ref(false);
const exportFormat = ref('json'), exportError = ref(''), isAuthenticated = ref(true);
const exportFromDate = ref(FROM_DAY), exportToDate = ref(TO_DAY);
let asked = '';
const fetch = async (url) => { asked = url; return { ok: false, status: 500, json: async () => ({}) }; };
RUN_EXPORT
runExport().then(() => {
    const params = new URL(asked, 'http://archive.invalid').searchParams;
    console.log(JSON.stringify(Object.fromEntries(params)));
});
"
        .replace("VIEWER_ZONE", &json!(zone).to_string())
        .replace("FROM_DAY", &json!(from).to_string())
        .replace("TO_DAY", &json!(to).to_string())
        .replace(
            "RUN_EXPORT",
            extract_const_arrow_function(&HTML, "runExport", true),
        );
    in_zone(&script, "America/New_York")
}

fn whole_days(from: &str, to: &str, expected: Value) {
    assert_eq!(query(from, to, "Europe/Madrid"), expected);
}

cases!(
    whole_days,
    across_summer_time(
        "2026-03-01",
        "2026-03-31",
        json!({"from":"2026-02-28T23:00:00.000Z","to":"2026-03-31T22:00:00.000Z"})
    ),
    from_only("2026-03-01", "", json!({"from":"2026-02-28T23:00:00.000Z"})),
    to_only("", "2026-03-31", json!({"to":"2026-03-31T22:00:00.000Z"})),
    clock_change_on_last_day("", "2026-03-29", json!({"to":"2026-03-29T22:00:00.000Z"})),
    no_bounds("", "", json!({})),
);

fn skipped_midnight(day: &str, end: &str) {
    assert_eq!(query("", day, "America/Santiago"), json!({"to":end}));
}

cases!(
    skipped_midnight,
    before_jump("2024-09-07", "2024-09-08T04:00:00.000Z"),
    day_of_jump("2024-09-08", "2024-09-09T03:00:00.000Z"),
);

fn picked_day(viewer: &str, browser: &str) {
    let script = r"
moment.tz.setDefault(VIEWER_ZONE);
const currentLocale = ref('en'), bcp47For = (code) => code;
FORMAT_DAY
console.log(JSON.stringify(formatDayValue('2026-03-01')));
"
    .replace("VIEWER_ZONE", &json!(viewer).to_string())
    .replace(
        "FORMAT_DAY",
        extract_const_arrow_function(&HTML, "formatDayValue", false),
    );
    assert_eq!(in_zone(&script, browser), "Mar 1, 2026");
}

cases!(
    picked_day,
    utc_in_utc("UTC", "UTC"),
    utc_in_new_york("UTC", "America/New_York"),
    utc_in_auckland("UTC", "Pacific/Auckland"),
    madrid_in_utc("Europe/Madrid", "UTC"),
    madrid_in_new_york("Europe/Madrid", "America/New_York"),
    madrid_in_auckland("Europe/Madrid", "Pacific/Auckland"),
    new_york_in_utc("America/New_York", "UTC"),
    new_york_in_new_york("America/New_York", "America/New_York"),
    new_york_in_auckland("America/New_York", "Pacific/Auckland"),
);

fn bounded_export_retries_stats(available: bool) {
    let script = r"
let viewerTimezoneLoaded = false;
const viewerTimezone = ref('Europe/Madrid'), selectedChat = ref({ref: 'room'});
const statsData = ref(null), showStatsUI = ref(false), lastBackupTime = ref(null);
const lastBackupTimeSource = ref(''), listenerActive = ref(false);
const exportBusy = ref(false), exportRangeInvalid = ref(false), exportSizeInvalid = ref(false);
const exportFormat = ref('json'), exportError = ref(''), isAuthenticated = ref(true);
const exportFromDate = ref('2026-01-01'), exportToDate = ref('');
const urls = [];
const fetch = async url => {
    urls.push(url);
    return {ok: url === '/api/stats' && AVAILABLE, status: 503, json: async () => ({timezone: 'Asia/Tokyo'})};
};
LOAD_STATS
RUN_EXPORT
runExport().then(() => console.log(JSON.stringify([urls, exportError.value, exportBusy.value])));
"
        .replace("AVAILABLE", &available.to_string())
        .replace(
            "LOAD_STATS",
            extract_const_arrow_function(&HTML, "loadStats", true),
        )
        .replace(
            "RUN_EXPORT",
            extract_const_arrow_function(&HTML, "runExport", true),
        );
    let result = in_zone(&script, "America/New_York");
    let [urls, error, busy] = result.as_array().unwrap().as_slice() else {
        panic!("unexpected result: {result}")
    };
    assert_eq!(urls[0], "/api/stats");
    assert_eq!(busy, false);
    if available {
        assert_eq!(
            urls[1],
            "/api/chats/room/export?from=2025-12-31T15%3A00%3A00.000Z"
        );
    } else {
        assert_eq!(urls.as_array().unwrap().len(), 1);
        assert!(!error.as_str().unwrap().is_empty());
    }
}
cases!(
    bounded_export_retries_stats,
    available(true),
    unavailable(false)
);
