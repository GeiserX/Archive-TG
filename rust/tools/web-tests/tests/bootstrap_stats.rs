// SPDX-License-Identifier: GPL-3.0-or-later
use ta_web_tests::*;

fn load_stats(payload: Value) -> Value {
    let prelude = r"const ref = (v) => ({ value: v });
const statsData = ref(null), showStatsUI = ref(true), viewerTimezone = ref(null);
const lastBackupTime = ref(null), lastBackupTimeSource = ref(null), listenerActive = ref(false);
const moment = null;
const fetch = async () => ({ ok: true, json: async () => (PAYLOAD) });
"
    .replace("PAYLOAD", &dumps(&payload));
    let program = [
        &prelude,
        setup_function(&HTML, "const loadStats = async () =>"),
        "\nloadStats().then(() => console.log(JSON.stringify(statsData.value)))\n",
    ]
    .concat();
    parse_json(&node_file(&program))
}

#[test]
fn absent_media_figures_load_as_null_not_zero() {
    let got = load_stats(json!({"chats":2,"messages":3}));
    for key in ["media_files", "total_size_mb"] {
        assert!(got.get(key).unwrap().is_null());
    }
}

#[test]
fn a_real_zero_survives_loading() {
    let got = load_stats(json!({"chats":0,"messages":0,"media_files":0,"total_size_mb":0.0}));
    assert_eq!(got["media_files"], 0);
    assert_eq!(got["total_size_mb"], 0);
}

#[test]
fn the_two_media_rows_hide_only_when_the_figure_is_absent() {
    assert_eq!(
        HTML.matches(r#"v-if="statsData.media_files != null""#)
            .count(),
        1
    );
    assert_eq!(
        HTML.matches(r#"v-if="statsData.total_size_mb != null""#)
            .count(),
        1
    );
    assert_eq!(
        HTML.matches(r#"v-else-if="statsData.total_size_mb != null""#)
            .count(),
        1
    );
}

#[test]
fn disk_use_has_one_home() {
    contains(
        &HTML,
        &[
            r#"@click="openStatusPanel('disk')""#,
            "{{ t('Disk use') }}",
            r#"id="status-disk-title""#,
        ],
    );
    assert_eq!(HTML.matches("{{ t('Total on disk') }}").count(), 1);
    excludes(
        &HTML,
        &[
            "formatBytesTitle(Math.round(statsData.total_size_mb",
            "formatBytesTitle(statusDiskTotal)",
        ],
    );
    let key = "Downloaded media files in this chat";
    assert!(HTML.contains(&format!(r#":title="t('{key}')""#)));
    let locales = ["en", "es", "ar", "zh-hans", "zh-hant"]
        .map(|lang| parse_json(&read(format!("{STATIC}/i18n/{lang}.json"))));
    let base = locales[0].as_object().unwrap();
    for locale in &locales {
        let entries = locale.as_object().unwrap();
        assert_eq!(entries.len(), base.len());
        assert!(entries.keys().all(|k| base.contains_key(k)));
        assert!(!entries[key].as_str().unwrap().is_empty());
    }
    contains(&HTML, &["{{ t('Media size') }}"]);
}

#[test]
fn each_tier_reads_as_measured() {
    let out = run_setup_helpers(
        &HTML,
        &[
            "const formatCount = (n) =>",
            "const formatBytes = (bytes) =>",
        ],
        "[0, null, 812, 1023.6, 1024, 10035, 476774, 1048371, 1677722, 10444000, 25165824, 1073741824 * 1.5, 3 * 1024 ** 4].map(formatBytes)",
        "",
    );
    assert_eq!(
        out,
        json!([
            "0 B", "", "812 B", "1.0 KB", "1.0 KB", "9.8 KB", "466 KB", "1.0 MB", "1.6 MB",
            "10 MB", "24 MB", "1.5 GB", "3.0 TB"
        ])
    );
}

#[test]
fn counts_keep_every_digit() {
    let out = run_setup_helpers(
        &HTML,
        &["const formatCount = (n) =>"],
        "[0, 7, 1234, 12345, 1234567, null].map(formatCount)",
        "",
    );
    assert_eq!(out, json!(["0", "7", "1,234", "12,345", "1,234,567", "0"]));
    excludes(&HTML, &["const formatNumber"]);
    excludes(&HTML, &["KiB"]);
    excludes(&HTML, &["MiB"]);
}

#[test]
fn durations_read_like_the_apps() {
    let out = run_setup_helpers(
        &HTML,
        &["const formatDuration = (seconds) =>"],
        "[0, 14, 723, 3765, null, -3].map(formatDuration)",
        "",
    );
    assert_eq!(
        out,
        json!(["0:00", "0:14", "12:03", "1:02:45", "0:00", "0:00"])
    );
    excludes(&HTML, &["formatAudioTime"]);
}

#[test]
fn the_chat_figures_carry_the_exact_bytes() {
    contains(
        &HTML,
        &[
            r#":title="formatBytesTitle(chatStats.total_size_bytes)">{{ formatBytes(chatStats.total_size_bytes ?? (chatStats.total_size_mb || 0) * 1048576) }}"#,
            "plural(bytes, '{count} byte', '{count} bytes')",
        ],
    );
}
