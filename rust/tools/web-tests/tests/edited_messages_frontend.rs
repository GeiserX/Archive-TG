// SPDX-License-Identifier: GPL-3.0-or-later
use ta_web_tests::*;

const LABELS: &[&str] = &[
    "const editedCount = (msg) =>",
    "const shownEditDate = (msg) =>",
    "const isEditedMessage = (msg) =>",
    "const editedMoment = (msg) =>",
    "const intlDate = (dateStr, options, fallbackFormat = '') =>",
    "const editedWhen = (msg) =>",
    "const editedLabel = (msg) =>",
    "const editedHeadText = (msg) =>",
];

const TIMELINE: &[&str] = &[
    "const WORD_DIFF_CELLS = 40000",
    "const diffTokens = (text, byChar) =>",
    "const diffWords = (before, after) =>",
    "const intlDate = (dateStr, options, fallbackFormat = '') =>",
    "const versionWhen = (msg, dateStr) =>",
    "const versionGap = (fromStr, toStr) =>",
    "const formattedSlice = (text, entityList, start, end) =>",
    "const versionHtml = (entry, before) =>",
    "const VERSIONS_LIMIT = 100",
    "const versionHistoryShape = (msg, kept) =>",
    "const versionEntries = computed(() =>",
    "const versionMediaKind = (type) =>",
    "const VERSION_MEDIA_WORDS = {",
    "const versionMediaItems = (list, keyBase, prefix) =>",
    "const getMediaDisplayName = (media) =>",
    "const messageVersionsKey = (msg) =>",
    "const getMessageVersions = (msg) =>",
    "const isMessageVersionsLoading = (msg) =>",
];

const FORWARD_HEADER: &[&str] = &[
    "const hasForwardHeader = (msg) =>",
    "const getForwardName = (msg) =>",
];

const FORWARD_ORIGIN: &[&str] = &[
    "const hasForwardHeader = (msg) =>",
    "const getForwardName = (msg) =>",
    "const upsertMessages = (incomingMessages, ",
];

const PEEK: &[&str] = &[
    "const WORD_DIFF_CELLS = 40000",
    "const diffTokens = (text, byChar) =>",
    "const diffWords = (before, after) =>",
    "const versionWhen = (msg, dateStr) =>",
    "const VERSIONS_LIMIT = 100",
    "const messageVersionsKey = (msg) =>",
    "const getMessageVersions = (msg) =>",
    "const editedCount = (msg) =>",
    "const shownEditDate = (msg) =>",
    "const isEditedMessage = (msg) =>",
    "const editedMoment = (msg) =>",
    "const intlDate = (dateStr, options, fallbackFormat = '') =>",
    "const editedWhen = (msg) =>",
    "const editedLabel = (msg) =>",
    "const editedHeadText = (msg) =>",
];

const PRELUDE: &str = r"
const viewerTimezone = { value: 'UTC' }
const selectedChat = { value: { id: 7, ref: 'r7' } }
const ref = (value) => ({ value })
const computed = (fn) => ({ get value() { return fn() } })
const versionsMessage = { value: null }
const messageVersionsByMessage = { value: {} }
const messageVersionsLoading = { value: {} }
const messageVersionsErrors = { value: {} }
const currentLocale = ref('en')
const bcp47For = (code) => code
const t = (key, params) => key.replace(/\{(\w+)\}/g, (match, name) => params && params[name] != null ? String(params[name]) : match)
";

fn timeline(setup: &str, expression: &str) -> Value {
    let prelude = [MOMENT.as_str(), PRELUDE, &renderer_bundle(&HTML), setup].concat();
    run_setup_helpers(&HTML, TIMELINE, expression, &prelude)
}

fn subtitle(setup: &str) -> Value {
    let declarations = [TIMELINE, &["const versionsSubtitle = computed("]].concat();
    run_setup_helpers(
        &HTML,
        &declarations,
        "versionsSubtitle.value",
        &[MOMENT.as_str(), PRELUDE, setup].concat(),
    )
}

fn live_edit(setup: &str, drive: &str, expression: &str) -> Value {
    let handler = cut(&HTML, "case 'edit':", "case 'reaction':");
    let prelude = [MOMENT.as_str(), PRELUDE, setup, "        ", handler, drive].concat();
    run_setup_helpers(&HTML, &[], expression, &prelude)
}

fn peek(setup: &str, drive: &str) -> Value {
    let body = cut(
        &HTML,
        "                const editPeek = ref(null)",
        "                // The peek grows when",
    );
    run_setup_program(
        &HTML,
        PEEK,
        &[MOMENT.as_str(), PRELUDE, setup].concat(),
        &[body, drive].concat(),
    )
}

#[test]
fn the_name_gives_the_edit_time_and_the_versions_kept() {
    let out = run_setup_helpers(
        &HTML,
        LABELS,
        r#"(() => { const rows = [{"id": 5, "chat_id": 7, "date": "2026-09-30T08:52:00", "edit_date": "2026-09-30T08:57:00", "version_count": 2, "text": "The north lot. It fills up by 8, so get there early."}, {"id": 5, "chat_id": 7, "date": "2026-09-30T08:52:00", "edit_date": "2026-09-30T08:57:00", "version_count": 1, "text": "The north lot. It fills up by 8, so get there early."}, {"id": 5, "chat_id": 7, "date": "2026-09-30T08:52:00", "edit_date": "2026-09-30T08:57:00", "version_count": 0, "text": "The north lot. It fills up by 8, so get there early."}, {"id": 5, "chat_id": 7, "date": "2026-09-30T08:52:00", "edit_date": null, "version_count": 1, "text": "The north lot. It fills up by 8, so get there early."}, {"id": 5, "chat_id": 7, "date": "2026-09-30T08:52:00", "edit_date": null, "version_count": 0, "text": "The north lot. It fills up by 8, so get there early."}]; return { counts: rows.map(editedCount), edited: rows.map(isEditedMessage), labels: rows.map(editedLabel), heads: rows.map(editedHeadText) }})()"#,
        &[MOMENT.as_str(), PRELUDE].concat(),
    );
    assert_eq!(out["counts"], json!([2, 1, 0, 1, 0]));
    assert_eq!(out["edited"], json!([true, true, true, true, false]));
    assert_eq!(
        out["labels"],
        json!([
            "Edited at 08:57, 2 earlier versions kept",
            "Edited at 08:57, 1 earlier version kept",
            "Edited at 08:57. The archive did not see the earlier text",
            "Edited, 1 earlier version kept",
            "Edited. The archive did not see the earlier text"
        ])
    );
    assert_eq!(
        json!(out["heads"].as_array().unwrap()[..3]),
        json!(["Edited · 08:57", "Edited · 08:57", "Edited · 08:57"])
    );
    assert_eq!(out["heads"][3], "Edited");
}

#[test]
fn an_edit_telegram_hides_is_not_an_edit() {
    let out = run_setup_helpers(
        &HTML,
        LABELS,
        r#"(() => { const rows = [{"id": 5, "chat_id": 7, "date": "2026-09-30T08:52:00", "edit_date": "2026-09-30T08:57:00", "version_count": 0, "text": "The north lot. It fills up by 8, so get there early.", "edit_hide": 1}, {"id": 5, "chat_id": 7, "date": "2026-09-30T08:52:00", "edit_date": "2026-09-30T08:57:00", "version_count": 1, "text": "The north lot. It fills up by 8, so get there early.", "edit_hide": 1}, {"id": 5, "chat_id": 7, "date": "2026-09-30T08:52:00", "edit_date": "2026-09-30T08:57:00", "version_count": 0, "text": "The north lot. It fills up by 8, so get there early.", "edit_hide": 0}, {"id": 5, "chat_id": 7, "date": "2026-09-30T08:52:00", "edit_date": "2026-09-30T08:57:00", "version_count": 0, "text": "The north lot. It fills up by 8, so get there early.", "edit_hide": null}]; return { counts: rows.map(editedCount), edited: rows.map(isEditedMessage), labels: rows.map(editedLabel), heads: rows.map(editedHeadText) }})()"#,
        &[MOMENT.as_str(), PRELUDE].concat(),
    );
    assert_eq!(out["edited"], json!([false, true, true, true]));
    assert_eq!(out["labels"][1], "Edited, 1 earlier version kept");
    assert_eq!(out["heads"][1], "Edited");
    assert_eq!(
        out["labels"][2],
        "Edited at 08:57. The archive did not see the earlier text"
    );
}

#[test]
fn an_edit_on_a_later_day_names_the_day() {
    let out = run_setup_helpers(
        &HTML,
        LABELS,
        r#"(() => { const rows = [{"id": 5, "chat_id": 7, "date": "2026-09-30T08:52:00", "edit_date": "2026-10-01T09:05:00", "version_count": 2, "text": "The north lot. It fills up by 8, so get there early."}, {"id": 5, "chat_id": 7, "date": "2025-12-31T23:00:00", "edit_date": "2026-01-02T09:05:00", "version_count": 2, "text": "The north lot. It fills up by 8, so get there early."}]; return { counts: rows.map(editedCount), edited: rows.map(isEditedMessage), labels: rows.map(editedLabel), heads: rows.map(editedHeadText) }})()"#,
        &[MOMENT.as_str(), PRELUDE].concat(),
    );
    assert_eq!(
        out["labels"],
        json!([
            "Edited on Oct 1 at 09:05, 2 earlier versions kept",
            "Edited on Jan 2, 2026 at 09:05, 2 earlier versions kept"
        ])
    );
    assert_eq!(
        out["heads"],
        json!(["Edited · Oct 1, 09:05", "Edited · Jan 2, 2026, 09:05"])
    );
}

#[test]
fn the_time_follows_the_viewer_timezone() {
    let out = run_setup_helpers(
        &HTML,
        LABELS,
        r#"[editedLabel({"id": 5, "chat_id": 7, "date": "2026-09-30T08:52:00", "edit_date": "2026-09-30T22:30:00", "version_count": 2, "text": "The north lot. It fills up by 8, so get there early."}), (viewerTimezone.value = 'Europe/Madrid', editedLabel({"id": 5, "chat_id": 7, "date": "2026-09-30T08:52:00", "edit_date": "2026-09-30T22:30:00", "version_count": 2, "text": "The north lot. It fills up by 8, so get there early."}))]"#,
        &[MOMENT.as_str(), PRELUDE].concat(),
    );
    assert_eq!(
        out,
        json!([
            "Edited at 22:30, 2 earlier versions kept",
            "Edited on Oct 1 at 00:30, 2 earlier versions kept"
        ])
    );
}

#[test]
fn the_versions_run_down_a_timeline_with_their_changes() {
    let out = timeline(
        THE_VERSIONS_RUN_DOWN_A_TIMELINE_WITH_THEIR_CHANGES_SETUP,
        THE_VERSIONS_RUN_DOWN_A_TIMELINE_WITH_THEIR_CHANGES,
    );
    assert_eq!(
        json!(
            out.as_array()
                .unwrap()
                .iter()
                .map(|row| [
                    row.get("when").unwrap(),
                    row.get("what").unwrap(),
                    row.get("gap").unwrap(),
                    row.get("current").unwrap()
                ])
                .collect::<Vec<_>>()
        ),
        json!([
            ["08:52", "Sent", "", false],
            ["08:54", "Edit 1", "2 min later", false],
            ["08:57", "Edit 2, current", "3 min later", true]
        ])
    );
    assert_eq!(out[0]["parts"], "none");
    assert!(
        out[1]["parts"]
            .as_array()
            .unwrap()
            .contains(&json!({"kind": "ins", "text": " It fills up by 9."}))
    );
    assert!(
        out[2]["parts"]
            .as_array()
            .unwrap()
            .contains(&json!({"kind": "del", "text": "9."}))
    );
    assert!(
        out[2]["parts"]
            .as_array()
            .unwrap()
            .contains(&json!({"kind": "ins", "text": "8, so get there early."}))
    );
}

#[test]
fn gaps_read_in_minutes_hours_and_days_and_a_later_day_shows_its_date() {
    let out = timeline(
        r#"
const watch = () => {}
versionsMessage.value = {"id": 5, "chat_id": 7, "date": "2026-09-30T08:52:00", "edit_date": "2026-10-03T12:00:00", "version_count": 2, "text": "The north lot. It fills up by 8, so get there early."}
messageVersionsByMessage.value = { '7:5': [{"text": "b", "date": "2026-09-30T11:52:00"}, {"text": "a", "date": "2026-09-30T08:52:00"}] }
"#,
        THE_VERSIONS_RUN_DOWN_A_TIMELINE_WITH_THEIR_CHANGES,
    );
    assert_eq!(
        json!(
            out.as_array()
                .unwrap()
                .iter()
                .map(|row| [row.get("when").unwrap(), row.get("gap").unwrap()])
                .collect::<Vec<_>>()
        ),
        json!([
            ["08:52", ""],
            ["11:52", "3 h later"],
            ["Oct 3, 12:00", "3 days later"]
        ])
    );
}

#[test]
fn no_numbers_when_the_archive_returned_its_limit() {
    let out = timeline(
        r#"
const watch = () => {}
versionsMessage.value = {"id": 5, "chat_id": 7, "date": "2026-09-30T08:52:00", "edit_date": "2026-09-30T08:57:00", "version_count": 2, "text": "The north lot. It fills up by 8, so get there early."}
messageVersionsByMessage.value = { '7:5': [{"text": "v0", "date": "2026-09-30T08:52:00"}, {"text": "v1", "date": "2026-09-30T08:52:00"}, {"text": "v2", "date": "2026-09-30T08:52:00"}, {"text": "v3", "date": "2026-09-30T08:52:00"}, {"text": "v4", "date": "2026-09-30T08:52:00"}, {"text": "v5", "date": "2026-09-30T08:52:00"}, {"text": "v6", "date": "2026-09-30T08:52:00"}, {"text": "v7", "date": "2026-09-30T08:52:00"}, {"text": "v8", "date": "2026-09-30T08:52:00"}, {"text": "v9", "date": "2026-09-30T08:52:00"}, {"text": "v10", "date": "2026-09-30T08:52:00"}, {"text": "v11", "date": "2026-09-30T08:52:00"}, {"text": "v12", "date": "2026-09-30T08:52:00"}, {"text": "v13", "date": "2026-09-30T08:52:00"}, {"text": "v14", "date": "2026-09-30T08:52:00"}, {"text": "v15", "date": "2026-09-30T08:52:00"}, {"text": "v16", "date": "2026-09-30T08:52:00"}, {"text": "v17", "date": "2026-09-30T08:52:00"}, {"text": "v18", "date": "2026-09-30T08:52:00"}, {"text": "v19", "date": "2026-09-30T08:52:00"}, {"text": "v20", "date": "2026-09-30T08:52:00"}, {"text": "v21", "date": "2026-09-30T08:52:00"}, {"text": "v22", "date": "2026-09-30T08:52:00"}, {"text": "v23", "date": "2026-09-30T08:52:00"}, {"text": "v24", "date": "2026-09-30T08:52:00"}, {"text": "v25", "date": "2026-09-30T08:52:00"}, {"text": "v26", "date": "2026-09-30T08:52:00"}, {"text": "v27", "date": "2026-09-30T08:52:00"}, {"text": "v28", "date": "2026-09-30T08:52:00"}, {"text": "v29", "date": "2026-09-30T08:52:00"}, {"text": "v30", "date": "2026-09-30T08:52:00"}, {"text": "v31", "date": "2026-09-30T08:52:00"}, {"text": "v32", "date": "2026-09-30T08:52:00"}, {"text": "v33", "date": "2026-09-30T08:52:00"}, {"text": "v34", "date": "2026-09-30T08:52:00"}, {"text": "v35", "date": "2026-09-30T08:52:00"}, {"text": "v36", "date": "2026-09-30T08:52:00"}, {"text": "v37", "date": "2026-09-30T08:52:00"}, {"text": "v38", "date": "2026-09-30T08:52:00"}, {"text": "v39", "date": "2026-09-30T08:52:00"}, {"text": "v40", "date": "2026-09-30T08:52:00"}, {"text": "v41", "date": "2026-09-30T08:52:00"}, {"text": "v42", "date": "2026-09-30T08:52:00"}, {"text": "v43", "date": "2026-09-30T08:52:00"}, {"text": "v44", "date": "2026-09-30T08:52:00"}, {"text": "v45", "date": "2026-09-30T08:52:00"}, {"text": "v46", "date": "2026-09-30T08:52:00"}, {"text": "v47", "date": "2026-09-30T08:52:00"}, {"text": "v48", "date": "2026-09-30T08:52:00"}, {"text": "v49", "date": "2026-09-30T08:52:00"}, {"text": "v50", "date": "2026-09-30T08:52:00"}, {"text": "v51", "date": "2026-09-30T08:52:00"}, {"text": "v52", "date": "2026-09-30T08:52:00"}, {"text": "v53", "date": "2026-09-30T08:52:00"}, {"text": "v54", "date": "2026-09-30T08:52:00"}, {"text": "v55", "date": "2026-09-30T08:52:00"}, {"text": "v56", "date": "2026-09-30T08:52:00"}, {"text": "v57", "date": "2026-09-30T08:52:00"}, {"text": "v58", "date": "2026-09-30T08:52:00"}, {"text": "v59", "date": "2026-09-30T08:52:00"}, {"text": "v60", "date": "2026-09-30T08:52:00"}, {"text": "v61", "date": "2026-09-30T08:52:00"}, {"text": "v62", "date": "2026-09-30T08:52:00"}, {"text": "v63", "date": "2026-09-30T08:52:00"}, {"text": "v64", "date": "2026-09-30T08:52:00"}, {"text": "v65", "date": "2026-09-30T08:52:00"}, {"text": "v66", "date": "2026-09-30T08:52:00"}, {"text": "v67", "date": "2026-09-30T08:52:00"}, {"text": "v68", "date": "2026-09-30T08:52:00"}, {"text": "v69", "date": "2026-09-30T08:52:00"}, {"text": "v70", "date": "2026-09-30T08:52:00"}, {"text": "v71", "date": "2026-09-30T08:52:00"}, {"text": "v72", "date": "2026-09-30T08:52:00"}, {"text": "v73", "date": "2026-09-30T08:52:00"}, {"text": "v74", "date": "2026-09-30T08:52:00"}, {"text": "v75", "date": "2026-09-30T08:52:00"}, {"text": "v76", "date": "2026-09-30T08:52:00"}, {"text": "v77", "date": "2026-09-30T08:52:00"}, {"text": "v78", "date": "2026-09-30T08:52:00"}, {"text": "v79", "date": "2026-09-30T08:52:00"}, {"text": "v80", "date": "2026-09-30T08:52:00"}, {"text": "v81", "date": "2026-09-30T08:52:00"}, {"text": "v82", "date": "2026-09-30T08:52:00"}, {"text": "v83", "date": "2026-09-30T08:52:00"}, {"text": "v84", "date": "2026-09-30T08:52:00"}, {"text": "v85", "date": "2026-09-30T08:52:00"}, {"text": "v86", "date": "2026-09-30T08:52:00"}, {"text": "v87", "date": "2026-09-30T08:52:00"}, {"text": "v88", "date": "2026-09-30T08:52:00"}, {"text": "v89", "date": "2026-09-30T08:52:00"}, {"text": "v90", "date": "2026-09-30T08:52:00"}, {"text": "v91", "date": "2026-09-30T08:52:00"}, {"text": "v92", "date": "2026-09-30T08:52:00"}, {"text": "v93", "date": "2026-09-30T08:52:00"}, {"text": "v94", "date": "2026-09-30T08:52:00"}, {"text": "v95", "date": "2026-09-30T08:52:00"}, {"text": "v96", "date": "2026-09-30T08:52:00"}, {"text": "v97", "date": "2026-09-30T08:52:00"}, {"text": "v98", "date": "2026-09-30T08:52:00"}, {"text": "v99", "date": "2026-09-30T08:52:00"}] }
"#,
        THE_VERSIONS_RUN_DOWN_A_TIMELINE_WITH_THEIR_CHANGES,
    );
    assert_eq!(
        out.as_array().unwrap()[..out.as_array().unwrap().len() - 1]
            .iter()
            .map(|row| row["what"].as_str().unwrap())
            .collect::<std::collections::BTreeSet<_>>(),
        std::collections::BTreeSet::from(["Earlier version"])
    );
    assert_eq!(out.as_array().unwrap().last().unwrap()["what"], "Current");
    assert_eq!(out[1]["gap"], "");
}

#[test]
fn the_marks_sit_on_the_formatted_words() {
    let out = timeline(
        THE_VERSIONS_RUN_DOWN_A_TIMELINE_WITH_THEIR_CHANGES_SETUP,
        THE_VERSIONS_RUN_DOWN_A_TIMELINE_WITH_THEIR_CHANGES,
    );
    assert_eq!(out[0]["html"], "The north lot.");
    assert!(
        out[1]["html"]
            .as_str()
            .unwrap()
            .contains(r#"<span class="diff-ins"> It fills up by 9.</span>"#)
    );
    assert!(
        out[2]["html"]
            .as_str()
            .unwrap()
            .contains(r#"<span class="diff-del">9.</span>"#)
    );
}

#[test]
fn each_version_keeps_its_own_formatting() {
    let out = timeline(
        r#"
const watch = () => {}
versionsMessage.value = {"id": 5, "chat_id": 7, "date": "2026-09-30T08:52:00", "edit_date": "2026-09-30T08:57:00", "version_count": 2, "text": "Meet at 8", "raw_data": {"entities": [{"type": "italic", "offset": 8, "length": 1}]}}
messageVersionsByMessage.value = { '7:5': [{"text": "Meet at 9", "date": "2026-09-30T08:54:00", "entities": [{"type": "bold", "offset": 8, "length": 1}]}, {"text": "Meet at 9", "date": "2026-09-30T08:52:00", "entities": null}] }
"#,
        THE_VERSIONS_RUN_DOWN_A_TIMELINE_WITH_THEIR_CHANGES,
    );
    assert_eq!(out[0]["html"], "Meet at 9");
    assert_eq!(out[1]["html"], "Meet at <strong>9</strong>");
    assert_eq!(out[1]["formattingOnly"], true);
    assert_eq!(out[2]["formattingOnly"], false);
    assert!(
        out[2]["html"]
            .as_str()
            .unwrap()
            .contains(r#"<span class="diff-del"><strong>9</strong></span>"#)
    );
    assert!(
        out[2]["html"]
            .as_str()
            .unwrap()
            .contains(r#"<span class="diff-ins"><em>8</em></span>"#)
    );
}

#[test]
fn the_card_escapes_the_text() {
    let out = timeline(
        r#"
const watch = () => {}
versionsMessage.value = {"id": 5, "chat_id": 7, "date": "2026-09-30T08:52:00", "edit_date": "2026-09-30T08:57:00", "version_count": 2, "text": "<b>now</b> and then"}
messageVersionsByMessage.value = { '7:5': [{"text": "<img src=x onerror=alert(1)>", "date": "2026-09-30T08:52:00", "entities": null}] }
"#,
        THE_VERSIONS_RUN_DOWN_A_TIMELINE_WITH_THEIR_CHANGES,
    );
    assert!(!out[0]["html"].as_str().unwrap().contains("<img"));
    assert!(!out[1]["html"].as_str().unwrap().contains("<b>"));
    assert!(
        out[1]["html"]
            .as_str()
            .unwrap()
            .contains("&lt;b&gt;now&lt;/b&gt;")
    );
}

#[test]
fn versions_from_the_sync_make_the_count_a_lower_bound_sync() {
    let out = timeline(
        r#"
const watch = () => {}
versionsMessage.value = {"id": 5, "chat_id": 7, "date": "2026-09-30T08:52:00", "edit_date": "2026-09-30T08:57:00", "version_count": 2, "text": "The north lot. It fills up by 8, so get there early."}
messageVersionsByMessage.value = { '7:5': [{"text": "The north lot. It fills up by 9.", "date": "2026-09-30T08:54:00", "source": "sync"}, {"text": "The north lot.", "date": "2026-09-30T08:52:00", "source": "listener"}] }
"#,
        THE_VERSIONS_RUN_DOWN_A_TIMELINE_WITH_THEIR_CHANGES,
    );
    assert_eq!(
        json!(
            out.as_array()
                .unwrap()
                .iter()
                .map(|row| row.get("what").unwrap())
                .collect::<Vec<_>>()
        ),
        json!(["Sent", "Edit", "Current"])
    );
}

#[test]
fn versions_from_the_sync_make_the_count_a_lower_bound_backup() {
    let out = timeline(
        r#"
const watch = () => {}
versionsMessage.value = {"id": 5, "chat_id": 7, "date": "2026-09-30T08:52:00", "edit_date": "2026-09-30T08:57:00", "version_count": 2, "text": "The north lot. It fills up by 8, so get there early."}
messageVersionsByMessage.value = { '7:5': [{"text": "The north lot. It fills up by 9.", "date": "2026-09-30T08:54:00", "source": "backup"}, {"text": "The north lot.", "date": "2026-09-30T08:52:00", "source": "listener"}] }
"#,
        THE_VERSIONS_RUN_DOWN_A_TIMELINE_WITH_THEIR_CHANGES,
    );
    assert_eq!(
        json!(
            out.as_array()
                .unwrap()
                .iter()
                .map(|row| row.get("what").unwrap())
                .collect::<Vec<_>>()
        ),
        json!(["Sent", "Edit", "Current"])
    );
}

#[test]
fn versions_from_the_sync_make_the_count_a_lower_bound_import() {
    let out = timeline(
        r#"
const watch = () => {}
versionsMessage.value = {"id": 5, "chat_id": 7, "date": "2026-09-30T08:52:00", "edit_date": "2026-09-30T08:57:00", "version_count": 2, "text": "The north lot. It fills up by 8, so get there early."}
messageVersionsByMessage.value = { '7:5': [{"text": "The north lot. It fills up by 9.", "date": "2026-09-30T08:54:00", "source": "import"}, {"text": "The north lot.", "date": "2026-09-30T08:52:00", "source": "listener"}] }
"#,
        THE_VERSIONS_RUN_DOWN_A_TIMELINE_WITH_THEIR_CHANGES,
    );
    assert_eq!(
        json!(
            out.as_array()
                .unwrap()
                .iter()
                .map(|row| row.get("what").unwrap())
                .collect::<Vec<_>>()
        ),
        json!(["Sent", "Edit", "Current"])
    );
}

#[test]
fn versions_from_the_sync_make_the_count_a_lower_bound_unspecified() {
    let out = timeline(
        r#"
const watch = () => {}
versionsMessage.value = {"id": 5, "chat_id": 7, "date": "2026-09-30T08:52:00", "edit_date": "2026-09-30T08:57:00", "version_count": 2, "text": "The north lot. It fills up by 8, so get there early."}
messageVersionsByMessage.value = { '7:5': [{"text": "The north lot. It fills up by 9.", "date": "2026-09-30T08:54:00", "source": null}, {"text": "The north lot.", "date": "2026-09-30T08:52:00", "source": "listener"}] }
"#,
        THE_VERSIONS_RUN_DOWN_A_TIMELINE_WITH_THEIR_CHANGES,
    );
    assert_eq!(
        json!(
            out.as_array()
                .unwrap()
                .iter()
                .map(|row| row.get("what").unwrap())
                .collect::<Vec<_>>()
        ),
        json!(["Sent", "Edit", "Current"])
    );
    let out = timeline(
        THE_VERSIONS_RUN_DOWN_A_TIMELINE_WITH_THEIR_CHANGES_SETUP,
        THE_VERSIONS_RUN_DOWN_A_TIMELINE_WITH_THEIR_CHANGES,
    );
    assert_eq!(
        json!(
            out.as_array()
                .unwrap()
                .iter()
                .map(|row| row.get("what").unwrap())
                .collect::<Vec<_>>()
        ),
        json!(["Sent", "Edit 1", "Edit 2, current"])
    );
}

#[test]
fn one_edit_seen_by_the_listener_is_edit_1() {
    let out = timeline(
        r#"
const watch = () => {}
versionsMessage.value = {"id": 5, "chat_id": 7, "date": "2026-09-30T08:52:00", "edit_date": "2026-09-30T08:57:00", "version_count": 1, "text": "The north lot. It fills up by 8, so get there early."}
messageVersionsByMessage.value = { '7:5': [{"text": "The north lot.", "date": "2026-09-30T08:52:00", "source": "listener"}] }
"#,
        THE_VERSIONS_RUN_DOWN_A_TIMELINE_WITH_THEIR_CHANGES,
    );
    assert_eq!(
        json!(
            out.as_array()
                .unwrap()
                .iter()
                .map(|row| row.get("what").unwrap())
                .collect::<Vec<_>>()
        ),
        json!(["Sent", "Edit 1, current"])
    );
}

#[test]
fn a_message_first_seen_already_edited_says_so() {
    let out = timeline(
        r#"
const watch = () => {}
versionsMessage.value = {"id": 5, "chat_id": 7, "date": "2026-09-30T08:52:00", "edit_date": "2026-09-30T08:57:00", "version_count": 2, "text": "The north lot. It fills up by 8, so get there early."}
messageVersionsByMessage.value = { '7:5': [{"text": "The north lot. It fills up by 9.", "date": "2026-09-30T08:54:00", "source": "backup"}] }
"#,
        THE_VERSIONS_RUN_DOWN_A_TIMELINE_WITH_THEIR_CHANGES,
    );
    assert_eq!(
        json!(
            out.as_array()
                .unwrap()
                .iter()
                .map(|row| row.get("what").unwrap())
                .collect::<Vec<_>>()
        ),
        json!(["First seen, already edited", "Current"])
    );
}

#[test]
fn the_subtitle_says_at_least_when_edits_may_be_missing() {
    let out = subtitle(
        r#"
const watch = () => {}
const formatDatePill = () => 'September 30'
const formatTime = () => '08:52'
versionsMessage.value = {"id": 5, "chat_id": 7, "date": "2026-09-30T08:52:00", "edit_date": "2026-09-30T08:57:00", "version_count": 2, "text": "The north lot. It fills up by 8, so get there early."}
messageVersionsByMessage.value = { '7:5': [{"text": "The north lot. It fills up by 9.", "date": "2026-09-30T08:54:00", "source": "listener"}, {"text": "The north lot.", "date": "2026-09-30T08:52:00", "source": "listener"}] }
"#,
    );
    assert_eq!(out, "Sent September 30 at 08:52 · 2 earlier versions");
    let out = subtitle(
        r#"
const watch = () => {}
const formatDatePill = () => 'September 30'
const formatTime = () => '08:52'
versionsMessage.value = {"id": 5, "chat_id": 7, "date": "2026-09-30T08:52:00", "edit_date": "2026-09-30T08:57:00", "version_count": 2, "text": "The north lot. It fills up by 8, so get there early."}
messageVersionsByMessage.value = { '7:5': [{"text": "The north lot. It fills up by 9.", "date": "2026-09-30T08:54:00", "source": "sync"}, {"text": "The north lot.", "date": "2026-09-30T08:52:00", "source": "listener"}] }
"#,
    );
    assert_eq!(out, "Sent September 30 at 08:52 · at least 2 edits");
    let out = subtitle(
        r#"
const watch = () => {}
const formatDatePill = () => 'September 30'
const formatTime = () => '08:52'
versionsMessage.value = {"id": 5, "chat_id": 7, "date": "2026-09-30T08:52:00", "edit_date": "2026-09-30T08:57:00", "version_count": 2, "text": "The north lot. It fills up by 8, so get there early."}
messageVersionsByMessage.value = { '7:5': [{"text": "The north lot. It fills up by 9.", "date": "2026-09-30T08:54:00", "source": "backup"}, {"text": "The north lot.", "date": "2026-09-30T08:52:00", "source": "listener"}] }
"#,
    );
    assert_eq!(out, "Sent September 30 at 08:52 · at least 2 edits");
    let out = subtitle(
        r#"
const watch = () => {}
const formatDatePill = () => 'September 30'
const formatTime = () => '08:52'
versionsMessage.value = {"id": 5, "chat_id": 7, "date": "2026-09-30T08:52:00", "edit_date": "2026-09-30T08:57:00", "version_count": 2, "text": "The north lot. It fills up by 8, so get there early."}
messageVersionsByMessage.value = { '7:5': [{"text": "The north lot. It fills up by 9.", "date": "2026-09-30T08:54:00", "source": "import"}, {"text": "The north lot.", "date": "2026-09-30T08:52:00", "source": "listener"}] }
"#,
    );
    assert_eq!(out, "Sent September 30 at 08:52 · at least 2 edits");
    let out = subtitle(
        r#"
const watch = () => {}
const formatDatePill = () => 'September 30'
const formatTime = () => '08:52'
versionsMessage.value = {"id": 5, "chat_id": 7, "date": "2026-09-30T08:52:00", "edit_date": "2026-09-30T08:57:00", "version_count": 2, "text": "The north lot. It fills up by 8, so get there early."}
messageVersionsByMessage.value = { '7:5': [{"text": "The north lot. It fills up by 9.", "date": "2026-09-30T08:54:00", "source": null}, {"text": "The north lot.", "date": "2026-09-30T08:52:00", "source": "listener"}] }
"#,
    );
    assert_eq!(out, "Sent September 30 at 08:52 · at least 2 edits");
    let out = subtitle(
        r#"
const watch = () => {}
const formatDatePill = () => 'September 30'
const formatTime = () => '08:52'
versionsMessage.value = {"id": 5, "chat_id": 7, "date": "2026-09-30T08:52:00", "edit_date": "2026-09-30T08:57:00", "version_count": 2, "text": "The north lot. It fills up by 8, so get there early."}
messageVersionsByMessage.value = { '7:5': [{"text": "The north lot. It fills up by 9.", "date": "2026-09-30T08:54:00", "source": "listener"}] }
"#,
    );
    assert_eq!(out, "Sent September 30 at 08:52 · at least 2 edits");
}

#[test]
fn an_earlier_photo_sits_on_its_version_and_the_current_one_beside_it() {
    let out = timeline(
        r#"
const watch = () => {}
versionsMessage.value = {"id": 5, "chat_id": 7, "date": "2026-09-30T08:52:00", "edit_date": "2026-09-30T08:57:00", "version_count": 2, "text": "Look", "media": {"type": "photo", "url": "/media/r7/5_photo"}}
messageVersionsByMessage.value = { '7:5': [{"text": "Look", "date": "2026-09-30T08:52:00", "source": "listener", "media": [{"type": "photo", "url": "/media/r7/5_v3", "file_name": "111.jpg", "downloaded": true}]}] }
"#,
        AN_EARLIER_PHOTO_SITS_ON_ITS_VERSION_AND_THE_CURRENT_ONE_BESIDE_IT,
    );
    assert_eq!(
        out[0]["media"],
        json!([{"key":"2026-09-30T08:52:00:0:m0","url":"/media/r7/5_v3","thumbUrl":"/media/thumb/320/r7/5_v3","label":"Earlier photo"}])
    );
    assert_eq!(
        out[1]["media"],
        json!([{"key":"current:m0","url":"/media/r7/5_photo","thumbUrl":"/media/thumb/320/r7/5_photo","label":"Current photo"}])
    );
}

#[test]
fn without_earlier_media_the_current_entry_shows_none() {
    let out = timeline(
        r#"
const watch = () => {}
versionsMessage.value = {"id": 5, "chat_id": 7, "date": "2026-09-30T08:52:00", "edit_date": "2026-09-30T08:57:00", "version_count": 2, "text": "The north lot. It fills up by 8, so get there early.", "media": {"type": "photo", "url": "/media/r7/5_photo"}}
messageVersionsByMessage.value = { '7:5': [{"text": "The north lot. It fills up by 9.", "date": "2026-09-30T08:54:00", "source": "listener"}, {"text": "The north lot.", "date": "2026-09-30T08:52:00", "source": "listener"}] }
"#,
        AN_EARLIER_PHOTO_SITS_ON_ITS_VERSION_AND_THE_CURRENT_ONE_BESIDE_IT,
    );
    assert_eq!(
        json!(
            out.as_array()
                .unwrap()
                .iter()
                .map(|row| row.get("media").unwrap())
                .collect::<Vec<_>>()
        ),
        json!([[], [], []])
    );
}

#[test]
fn a_file_is_named_and_a_file_not_downloaded_says_so() {
    let out = timeline(
        r#"
const watch = () => {}
versionsMessage.value = {"id": 5, "chat_id": 7, "date": "2026-09-30T08:52:00", "edit_date": "2026-09-30T08:57:00", "version_count": 2, "text": "The north lot. It fills up by 8, so get there early."}
messageVersionsByMessage.value = { '7:5': [{"text": "The north lot.", "date": "2026-09-30T08:52:00", "media": [{"type": "document", "url": null, "file_name": "2222_report.pdf", "downloaded": false}, {"type": "video", "url": null, "no_download": true}]}] }
"#,
        AN_EARLIER_PHOTO_SITS_ON_ITS_VERSION_AND_THE_CURRENT_ONE_BESIDE_IT,
    );
    assert_eq!(
        json!(
            out[0]["media"]
                .as_array()
                .unwrap()
                .iter()
                .map(|row| [
                    row.get("label").unwrap(),
                    row.get("url").unwrap(),
                    row.get("thumbUrl").unwrap()
                ])
                .collect::<Vec<_>>()
        ),
        json!([
            ["Earlier file · report.pdf · not downloaded", "", ""],
            ["Earlier video", "", ""]
        ])
    );
}

#[test]
fn a_version_kept_only_as_media_has_no_card_and_the_diff_runs_past_it() {
    let out = timeline(
        r#"
const watch = () => {}
versionsMessage.value = {"id": 5, "chat_id": 7, "date": "2026-09-30T08:52:00", "edit_date": "2026-09-30T08:57:00", "version_count": 2, "text": "The north lot. It fills up by 8, so get there early."}
messageVersionsByMessage.value = { '7:5': [{"text": null, "media_only": true, "date": "2026-09-30T08:54:00", "media": [{"type": "photo", "url": "/media/r7/5_v1"}]}, {"text": "The north lot.", "date": "2026-09-30T08:52:00", "source": "listener"}] }
"#,
        AN_EARLIER_PHOTO_SITS_ON_ITS_VERSION_AND_THE_CURRENT_ONE_BESIDE_IT,
    );
    assert_eq!(
        json!(
            out.as_array().unwrap()[..2]
                .iter()
                .map(|row| [row.get("what").unwrap(), row.get("mediaOnly").unwrap()])
                .collect::<Vec<_>>()
        ),
        json!([["Sent", false], ["Earlier media", true]])
    );
    assert_eq!(out[1]["html"], "");
    assert_eq!(out[1]["parts"], "none");
    assert!(
        out[2]["parts"]
            .as_array()
            .unwrap()
            .contains(&json!({"kind": "ins", "text": " It fills up by 8, so get there early."}))
    );
}

#[test]
fn a_replacing_edit_swaps_in_the_new_media_at_once() {
    let out = live_edit(
        A_REPLACING_EDIT_SWAPS_IN_THE_NEW_MEDIA_AT_ONCE_SETUP,
        A_REPLACING_EDIT_SWAPS_IN_THE_NEW_MEDIA_AT_ONCE_SETUP_2,
        "messages.value[0]",
    );
    assert_eq!(
        out["media"],
        json!({"id":"5_photo","type":"photo","url":"/media/r7/5_photo?v=1","file_name":"new.jpg"})
    );
    assert_eq!(out["mediaLoadFailed"], false);
    assert_eq!(out["mediaPreviewFailed"], false);
    assert_eq!(out["mapLoadFailed"], false);
    assert_eq!(out["version_count"], 1);
    let out = live_edit(
        A_REPLACING_EDIT_SWAPS_IN_THE_NEW_MEDIA_AT_ONCE_SETUP,
        A_REPLACING_EDIT_SWAPS_IN_THE_NEW_MEDIA_AT_ONCE_SETUP_3,
        "messages.value[0]",
    );
    assert_eq!(
        out["media"],
        json!({"id":"5_photo","type":"photo","url":"/media/r7/5_photo","file_name":"old.jpg"})
    );
}

#[test]
fn a_replacing_edit_tells_the_gif_watcher_once_and_a_text_edit_does_not() {
    let out = live_edit(
        r#"
const messages = { value: [{"id": 5, "text": "Look", "version_count": 0, "media": {"id": "5_photo", "type": "photo", "url": "/media/r7/5_photo", "file_name": "old.jpg"}}] }
const pinnedMessages = { value: [{"id": 5, "text": "Look", "version_count": 0, "media": {"id": "5_photo", "type": "photo", "url": "/media/r7/5_photo", "file_name": "old.jpg"}}] }
const hidePendingMedia = { value: false }
const clearMessageVersionsCache = () => {}
const isVersionsPanelOpenFor = () => false
const isEditPeekFor = () => false
const loadMessageVersions = () => {}
const mediaRevision = { value: 0 }
const handle = (data) => {
    switch (data.type) {
"#,
        A_REPLACING_EDIT_SWAPS_IN_THE_NEW_MEDIA_AT_ONCE_SETUP_2,
        "mediaRevision.value",
    );
    assert!(out.as_u64().unwrap() >= 1);
    let out = live_edit(
        r#"
const messages = { value: [{"id": 5, "text": "Look", "version_count": 0, "media": {"id": "5_photo", "type": "photo", "url": "/media/r7/5_photo", "file_name": "old.jpg"}}] }
const pinnedMessages = { value: [] }
const hidePendingMedia = { value: false }
const clearMessageVersionsCache = () => {}
const isVersionsPanelOpenFor = () => false
const isEditPeekFor = () => false
const loadMessageVersions = () => {}
const mediaRevision = { value: 0 }
const handle = (data) => {
    switch (data.type) {
"#,
        A_REPLACING_EDIT_SWAPS_IN_THE_NEW_MEDIA_AT_ONCE_SETUP_3,
        "mediaRevision.value",
    );
    assert_eq!(out, 0);
}

#[test]
fn a_pinned_row_takes_the_edit_too() {
    let out = live_edit(
        r#"
const messages = { value: [{"id": 5, "text": "Look", "version_count": 0, "media": {"id": "5_photo", "type": "photo", "url": "/media/r7/5_photo", "file_name": "old.jpg"}}] }
const pinnedMessages = { value: [{"id": 5, "text": "Look", "version_count": 0, "media": {"id": "5_photo", "type": "photo", "url": "/media/r7/5_photo", "file_name": "old.jpg"}}, {"id": 6, "text": "Other", "version_count": 0, "media": {"id": "5_photo", "type": "photo", "url": "/media/r7/5_photo", "file_name": "old.jpg"}}] }
const hidePendingMedia = { value: false }
const clearMessageVersionsCache = () => {}
const isVersionsPanelOpenFor = () => false
const isEditPeekFor = () => false
const loadMessageVersions = () => {}
const mediaRevision = { value: 0 }
const handle = (data) => {
    switch (data.type) {
"#,
        A_REPLACING_EDIT_SWAPS_IN_THE_NEW_MEDIA_AT_ONCE_SETUP_2,
        "[messages.value, pinnedMessages.value]",
    );
    assert_eq!(out.as_array().unwrap().len(), 2);
    assert_eq!(
        out[0][0]["media"],
        json!({"id":"5_photo","type":"photo","url":"/media/r7/5_photo?v=1","file_name":"new.jpg"})
    );
    assert_eq!(out[1][0]["text"], "Look at this");
    assert_eq!(
        out[1][0]["media"],
        json!({"id":"5_photo","type":"photo","url":"/media/r7/5_photo?v=1","file_name":"new.jpg"})
    );
    assert_eq!(out[1][0]["version_count"], 1);
    assert_eq!(out[1][1]["text"], "Other");
    assert_eq!(
        out[1][1]["media"],
        json!({"id":"5_photo","type":"photo","url":"/media/r7/5_photo","file_name":"old.jpg"})
    );
}

#[test]
fn a_late_sender_name_is_not_an_edit() {
    let out = live_edit(
        r#"
const messages = { value: [{"id": 5, "text": "Newer text", "edit_date": null, "sender_id": 9, "sender_name": null}] }
const pinnedMessages = { value: [{"id": 5, "text": "Newer text", "edit_date": null, "sender_id": 9, "sender_name": null}] }
const hidePendingMedia = { value: false }
const clearMessageVersionsCache = () => {}
const isVersionsPanelOpenFor = () => false
const isEditPeekFor = () => false
const loadMessageVersions = () => {}
const mediaRevision = { value: 0 }
const handle = (data) => {
    switch (data.type) {
"#,
        r#"
    }
}
handle({"type": "edit", "chat_ref": "r7", "message_id": 5, "new_text": "Older text", "edit_date": null, "edit_hide": 0, "sender_name": "Test User"})
"#,
        "[messages.value, pinnedMessages.value]",
    );
    assert_eq!(out.as_array().unwrap().len(), 2);
    assert_eq!(
        out[0],
        json!([{"id":5,"text":"Newer text","edit_date":null,"sender_id":9,"sender_name":"Test User"}])
    );
    assert_eq!(
        out[1],
        json!([{"id":5,"text":"Newer text","edit_date":null,"sender_id":9,"sender_name":"Test User"}])
    );
    let out = live_edit(
        A_LATE_SENDER_NAME_IS_NOT_AN_EDIT_SETUP_3,
        r#"
    }
}
handle({"type": "edit", "chat_ref": "r8", "message_id": 5, "new_text": "Older text", "edit_date": null, "edit_hide": 0, "sender_name": "Test User"})
"#,
        "messages.value",
    );
    assert_eq!(
        out,
        json!([{"id":5,"text":"Newer text","edit_date":null,"sender_id":9,"sender_name":null}])
    );
    let out = live_edit(
        A_LATE_SENDER_NAME_IS_NOT_AN_EDIT_SETUP_3,
        r#"
    }
}
handle({"type": "edit", "chat_ref": "r7", "message_id": 6, "new_text": "Older text", "edit_date": null, "edit_hide": 0, "sender_name": "Test User"})
"#,
        "messages.value",
    );
    assert_eq!(
        out,
        json!([{"id":5,"text":"Newer text","edit_date":null,"sender_id":9,"sender_name":null}])
    );
}

#[test]
fn a_formatting_only_edit_takes_the_new_entities_and_counts_a_version() {
    let out = live_edit(
        A_FORMATTING_ONLY_EDIT_TAKES_THE_NEW_ENTITIES_AND_COUNTS_A_VERSION_SETUP,
        r#"
    }
}
handle({"type": "edit", "chat_ref": "r7", "message_id": 5, "new_text": "Meet at nine", "edit_date": "2026-09-30T08:54:00", "edit_hide": 0, "entities": [{"type": "italic", "offset": 8, "length": 4}]})
"#,
        "messages.value[0]",
    );
    assert_eq!(
        out["raw_data"],
        json!({"entities":[{"type":"italic","offset":8,"length":4}],"webpage":{"url":"https://keep.example"}})
    );
    assert_eq!(out["version_count"], 1);
    assert_eq!(out["edit_date"], "2026-09-30T08:54:00");
    let out = live_edit(
        A_FORMATTING_ONLY_EDIT_TAKES_THE_NEW_ENTITIES_AND_COUNTS_A_VERSION_SETUP,
        r#"
    }
}
handle({"type": "edit", "chat_ref": "r7", "message_id": 5, "new_text": "Meet at nine", "edit_date": "2026-09-30T08:54:00", "edit_hide": 0, "entities": null})
"#,
        "messages.value[0]",
    );
    assert_eq!(
        out["raw_data"],
        json!({"webpage":{"url":"https://keep.example"}})
    );
    let out = live_edit(
        A_FORMATTING_ONLY_EDIT_TAKES_THE_NEW_ENTITIES_AND_COUNTS_A_VERSION_SETUP,
        r#"
    }
}
handle({"type": "edit", "chat_ref": "r7", "message_id": 5, "new_text": "Meet at nine", "edit_date": "2026-09-30T08:54:00", "edit_hide": 0})
"#,
        "messages.value[0]",
    );
    assert_eq!(
        out["raw_data"]["entities"],
        json!([{"type":"bold","offset":0,"length":4}])
    );
    assert_eq!(out["version_count"], 1);
}

#[test]
fn the_source_of_a_forward_alone_is_not_an_edit() {
    let out = live_edit(
        THE_SOURCE_OF_A_FORWARD_ALONE_IS_NOT_AN_EDIT_SETUP,
        THE_SOURCE_OF_A_FORWARD_ALONE_IS_NOT_AN_EDIT_SETUP_2,
        "[messages.value, pinnedMessages.value]",
    );
    let expected = json!({
      "id":5, "text":"Newer text", "edit_date":null, "version_count":1,
      "raw_data":{
         "entities":[], "forward_from_name":"Test Channel",
         "forward_origin":{"chat_id":-1000000000025_i64,"message_id":42}
      },
      "forward_from_id":-1000000000025_i64
    });
    assert_eq!(out, json!([[expected], [expected]]));
    let out = run_setup_helpers(
        &HTML,
        FORWARD_HEADER,
        "[messages.value[0], pinnedMessages.value[0]].map(m => [hasForwardHeader(m), getForwardName(m)])",
        &[
            MOMENT.as_str(),
            PRELUDE,
            THE_SOURCE_OF_A_FORWARD_ALONE_IS_NOT_AN_EDIT_SETUP,
            "        ",
            cut(&HTML, "case 'edit':", "case 'reaction':"),
            THE_SOURCE_OF_A_FORWARD_ALONE_IS_NOT_AN_EDIT_SETUP_2,
        ]
        .concat(),
    );
    assert_eq!(out, json!([[true, "Test Channel"], [true, "Test Channel"]]));
    let out = live_edit(
        THE_SOURCE_OF_A_FORWARD_ALONE_IS_NOT_AN_EDIT_SETUP_3,
        r#"
    }
}
handle({"type": "edit", "chat_ref": "r8", "message_id": 5, "new_text": "Older text", "edit_date": "2026-09-30T08:54:00", "edit_hide": 0, "metadata_only": true, "forward_from_id": -1000000000025, "forward_from_name": "Test Channel", "forward_origin": {"chat_id": -1000000000025, "message_id": 42}})
"#,
        "messages.value",
    );
    assert_eq!(
        out,
        json!([{"id":5,"text":"Newer text","edit_date":null,"version_count":1,"raw_data":{"entities":[]}}])
    );
    let out = live_edit(
        THE_SOURCE_OF_A_FORWARD_ALONE_IS_NOT_AN_EDIT_SETUP_3,
        r#"
    }
}
handle({"type": "edit", "chat_ref": "r7", "message_id": 6, "new_text": "Older text", "edit_date": "2026-09-30T08:54:00", "edit_hide": 0, "metadata_only": true, "forward_from_id": -1000000000025, "forward_from_name": "Test Channel", "forward_origin": {"chat_id": -1000000000025, "message_id": 42}})
"#,
        "messages.value",
    );
    assert_eq!(
        out,
        json!([{"id":5,"text":"Newer text","edit_date":null,"version_count":1,"raw_data":{"entities":[]}}])
    );
}

#[test]
fn an_edit_brings_the_source_of_a_forward_with_its_text() {
    let out = live_edit(
        r#"
const messages = { value: [{"id": 5, "text": "Before", "edit_date": null, "version_count": 0, "raw_data": null}] }
const pinnedMessages = { value: [] }
const hidePendingMedia = { value: false }
const clearMessageVersionsCache = () => {}
const isVersionsPanelOpenFor = () => false
const isEditPeekFor = () => false
const loadMessageVersions = () => {}
const mediaRevision = { value: 0 }
const handle = (data) => {
    switch (data.type) {
"#,
        r#"
    }
}
handle({"type": "edit", "chat_ref": "r7", "message_id": 5, "new_text": "After", "edit_date": "2026-09-30T08:54:00", "edit_hide": 0, "entities": null, "forward_from_name": "Hidden Sender"})
"#,
        "messages.value[0]",
    );
    assert_eq!(out["text"], "After");
    assert_eq!(out["version_count"], 1);
    assert_eq!(
        out["raw_data"],
        json!({"forward_from_name":"Hidden Sender"})
    );
    assert!(!out.as_object().unwrap().contains_key("forward_from_id"));
    let out = live_edit(
        r#"
const messages = { value: [{"id": 5, "text": "Before", "edit_date": null, "version_count": 0, "raw_data": {"forward_from_name": "Test Author"}, "forward_from_id": 7}] }
const pinnedMessages = { value: [] }
const hidePendingMedia = { value: false }
const clearMessageVersionsCache = () => {}
const isVersionsPanelOpenFor = () => false
const isEditPeekFor = () => false
const loadMessageVersions = () => {}
const mediaRevision = { value: 0 }
const handle = (data) => {
    switch (data.type) {
"#,
        r#"
    }
}
handle({"type": "edit", "chat_ref": "r7", "message_id": 5, "new_text": "After", "edit_date": "2026-09-30T08:54:00", "edit_hide": 0, "entities": null})
"#,
        "messages.value[0]",
    );
    assert_eq!(out["forward_from_id"], 7);
    assert_eq!(out["raw_data"], json!({"forward_from_name":"Test Author"}));
}

#[test]
fn a_new_forward_shows_its_source_on_arrival() {
    let out = run_setup_helpers(
        &HTML,
        FORWARD_HEADER,
        "messages.value.map(m => [m.id, hasForwardHeader(m), getForwardName(m)])",
        &[
            MOMENT.as_str(),
            PRELUDE,
            r"
const messages = { value: [] }
const off = { value: false }
const hidePendingMedia = off, hideServiceMessages = off, viewingPinnedWindow = off, messagesContainer = off
const messageFilterOn = () => false, messageSearchActive = () => false
const messageBelongsToCurrentTopic = () => true, isNearMessageBottom = () => false
const unseenMessageCount = { value: 0 }
const notificationPermission = { value: 'denied' }
const upsertMessages = (rows) => messages.value.push(...rows)
const handle = (data) => {
    switch (data.type) {
",
            "        ",
            cut(&HTML, "case 'new_message':", "case 'edit':"),
            r#"
    }
}
handle({"type": "new_message", "chat_ref": "r7", "message": {"id": 6, "text": "passed on", "forward_from_id": -1000000000025, "raw_data": {"entities": [], "forward_from_name": "Test Channel"}}})
"#,
        ]
        .concat(),
    );
    assert_eq!(out, json!([[6, true, "Test Channel"]]));
}

#[test]
fn a_message_that_comes_twice_shows_the_source_it_adds() {
    let out = run_setup_helpers(
        &HTML,
        FORWARD_ORIGIN,
        r#"["chat", "jump", "filter", "search"].map(view => show(view, [{"type": "edit", "chat_ref": "r7", "message_id": 5, "new_text": "passed on", "edit_date": null, "edit_hide": 0, "metadata_only": true, "forward_from_id": -1000000000025, "forward_from_name": "Test Channel", "forward_origin": {"chat_id": -1000000000025, "message_id": 42}}, {"type": "new_message", "chat_ref": "r7", "message": {"id": 5, "text": "passed on", "edit_date": null, "version_count": 0, "raw_data": {"entities": [], "forward_from_name": "Test Channel", "forward_origin": {"chat_id": -1000000000025, "message_id": 42}}, "forward_from_id": -1000000000025}}]))"#,
        &[
            MOMENT.as_str(),
            PRELUDE,
            A_MESSAGE_THAT_COMES_TWICE_SHOWS_THE_SOURCE_IT_ADDS_SETUP,
            "        ",
            cut(&HTML, "case 'new_message':", "case 'reaction':"),
            A_MESSAGE_THAT_COMES_TWICE_SHOWS_THE_SOURCE_IT_ADDS_SETUP_2,
        ]
        .concat(),
    );
    assert_eq!(
        out,
        json!([
            [
                [[5, true, "Test Channel", null, 0]],
                [[5, true, "Test Channel", null, 0]]
            ],
            [
                [[5, true, "Test Channel", null, 0]],
                [[5, true, "Test Channel", null, 0]]
            ],
            [
                [[5, true, "Test Channel", null, 0]],
                [[5, true, "Test Channel", null, 0]]
            ],
            [
                [[5, true, "Test Channel", null, 0]],
                [[5, true, "Test Channel", null, 0]]
            ]
        ])
    );
    let out = run_setup_helpers(
        &HTML,
        FORWARD_ORIGIN,
        r#"["chat", "jump", "filter", "search"].map(view => show(view, [{"type": "new_message", "chat_ref": "r7", "message": {"id": 5, "text": "passed on", "edit_date": null, "version_count": 0, "raw_data": {"entities": [], "forward_from_name": "Test Channel", "forward_origin": {"chat_id": -1000000000025, "message_id": 42}}, "forward_from_id": -1000000000025}}]))"#,
        &[
            MOMENT.as_str(),
            PRELUDE,
            A_MESSAGE_THAT_COMES_TWICE_SHOWS_THE_SOURCE_IT_ADDS_SETUP,
            "        ",
            cut(&HTML, "case 'new_message':", "case 'reaction':"),
            A_MESSAGE_THAT_COMES_TWICE_SHOWS_THE_SOURCE_IT_ADDS_SETUP_2,
        ]
        .concat(),
    );
    assert_eq!(
        out,
        json!([
            [[[5, false, null, null, 0]], [[5, false, null, null, 0]]],
            [[[5, false, null, null, 0]], [[5, false, null, null, 0]]],
            [[[5, false, null, null, 0]], [[5, false, null, null, 0]]],
            [[[5, false, null, null, 0]], [[5, false, null, null, 0]]]
        ])
    );
}

#[test]
fn open_escape_and_back_to_the_pencil() {
    let out = run_setup_helpers(
        &HTML,
        &[
            "const messageVersionsKey = (msg) =>",
            "const toggleMessageVersions = async (msg) =>",
            "const closeVersionsPanel = (restoreFocus = true) =>",
            "const handleVersionsKeydown = (e) =>",
        ],
        r"(() => {
    document.activeElement = mark
    toggleMessageVersions({ id: 5, chat_id: 7 })
    const opened = { focused: FOCUSED.slice(), open: !!versionsMessage.value, listening: !!LISTENERS.keydown }
    // Escape typed in the chat's search field is the field's own.
    LISTENERS.keydown({ key: 'Escape', target: { closest: () => ({}) } })
    const afterFieldEscape = !!versionsMessage.value
    LISTENERS.keydown({ key: 'Tab', target: {} })
    const cycledBeside = CYCLED.length
    versionsSheet.value = true
    LISTENERS.keydown({ key: 'Tab', target: {} })
    const cycledOnSheet = CYCLED.length
    versionsSheet.value = false
    LISTENERS.keydown({ key: 'Escape', target: { closest: () => null } })
    return { opened, afterFieldEscape, cycledBeside, cycledOnSheet, closed: versionsMessage.value, focused: FOCUSED, listening: !!LISTENERS.keydown }
})()",
        &[
            MOMENT.as_str(),
            &[
                PRELUDE,
                r"
const FOCUSED = []
const LISTENERS = {}
const document = {
    activeElement: null,
    addEventListener: (type, fn) => { LISTENERS[type] = fn },
    removeEventListener: (type) => { delete LISTENERS[type] },
}
globalThis.HTMLElement = class {}
const mark = Object.assign(new HTMLElement(), { isConnected: true, focus: () => FOCUSED.push('mark') })
const nextTick = (fn) => { if (fn) fn(); return Promise.resolve() }
const versionsCloseBtn = { value: { focus: () => FOCUSED.push('close') } }
const versionsDialog = { value: { contains: (el) => el === 'inside' } }
const versionsFromFeed = { value: false }
const versionsSheet = { value: false }
const messagesContainer = { value: null }
let versionsTrigger = null
const CYCLED = []
const cycleTabWithin = () => CYCLED.push('tab')
const closeEditPeek = () => {}
const loadMessageVersions = async () => {}
const watch = () => {}
",
            ]
            .concat(),
        ]
        .concat(),
    );
    assert_eq!(
        out["opened"],
        json!({"focused":["close"],"open":true,"listening":true})
    );
    assert_eq!(out["afterFieldEscape"], true);
    assert_eq!(out["cycledBeside"], 0);
    assert_eq!(out["cycledOnSheet"], 1);
    assert_eq!(out.get("closed").unwrap(), &Value::Null);
    assert_eq!(out["focused"], json!(["close", "mark"]));
    assert_eq!(out["listening"], false);
}

#[test]
fn it_shows_the_text_before_the_last_edit_and_how_many_versions() {
    let out = peek(
        IT_SHOWS_THE_TEXT_BEFORE_THE_LAST_EDIT_AND_HOW_MANY_VERSIONS_SETUP,
        r"
editPeekEl.value = PEEK
openEditPeek(MSG, anchorAt({ top: 500, bottom: 518, left: 880, right: 900 }))
console.log(JSON.stringify({ before: editPeekBefore.value, count: editPeekVersionCount.value, loads: LOADS }))",
    );
    assert_eq!(
        out["before"]["label"],
        "Before the last edit · edited 08:54"
    );
    assert_eq!(out["before"]["text"], "The north lot. It fills up by 9.");
    assert_eq!(
        out["before"]["parts"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["kind"].as_str().unwrap())
            .collect::<std::collections::BTreeSet<_>>(),
        std::collections::BTreeSet::from(["del", "same"])
    );
    assert!(
        out["before"]["parts"]
            .as_array()
            .unwrap()
            .contains(&json!({"kind": "del", "text": "9."}))
    );
    assert_eq!(out["count"], 3);
    assert_eq!(out["loads"], json!([]));
}

#[test]
fn one_kept_version_is_the_sent_text_and_the_first_peek_loads() {
    let out = peek(
        r#"
let NOW = 0
let TIMERS = []
let SEQ = 0
const setTimeout = (fn, ms) => { const id = ++SEQ; TIMERS.push({ id, at: NOW + ms, fn }); return id }
const clearTimeout = (id) => { TIMERS = TIMERS.filter(t => t.id !== id) }
const advance = (ms) => {
    NOW += ms
    for (;;) {
        const due = TIMERS.filter(t => t.at <= NOW).sort((a, b) => a.at - b.at)[0]
        if (!due) break
        TIMERS = TIMERS.filter(t => t !== due)
        due.fn()
    }
}
Date.now = () => NOW
const requestAnimationFrame = (fn) => { fn(); return 1 }
const LISTENERS = {}
const document = {
    activeElement: null,
    documentElement: { clientWidth: 1440 },
    addEventListener: (type, fn) => { LISTENERS[type] = fn },
    removeEventListener: (type) => { delete LISTENERS[type] },
}
const window = { innerWidth: 1440, innerHeight: 900, addEventListener() {}, removeEventListener() {} }
const nextTick = (fn) => { if (fn) fn(); return Promise.resolve() }
const PEEK = { offsetWidth: 300, offsetHeight: 120, contains: (el) => el === 'in-peek' }
const LOADS = []
const loadMessageVersions = (msg) => { LOADS.push(msg.id) }
const TOGGLED = []
const toggleMessageVersions = (msg) => { TOGGLED.push(msg.id) }
const anchorAt = (rect, focusVisible = false) => ({
    isConnected: true,
    getBoundingClientRect: () => rect,
    matches: () => focusVisible,
    contains: (el) => el === 'in-mark',
    focus() {},
})
const MSG = {"id": 5, "chat_id": 7, "date": "2026-09-30T08:52:00", "edit_date": "2026-09-30T08:57:00", "version_count": 2, "text": "The north lot. It fills up by 8, so get there early."}
"#,
        r"
editPeekEl.value = PEEK
openEditPeek(MSG, anchorAt({ top: 500, bottom: 518, left: 880, right: 900 }))
const loads = LOADS.slice()
messageVersionsByMessage.value = { '7:5': [{ text: 'The north lot.', date: MSG.date }] }
console.log(JSON.stringify({ loads, label: editPeekBefore.value.label }))",
    );
    assert_eq!(out["loads"], json!([5]));
    assert_eq!(out["label"], "Before the last edit · sent 08:52");
}

#[test]
fn it_stays_inside_the_screen() {
    let out = peek(
        IT_SHOWS_THE_TEXT_BEFORE_THE_LAST_EDIT_AND_HOW_MANY_VERSIONS_SETUP,
        r"
editPeekEl.value = PEEK
const at = (rect, width = 1440) => {
    document.documentElement.clientWidth = width
    closeEditPeek()
    openEditPeek(MSG, anchorAt(rect))
    return { ...editPeekPos.value }
}
console.log(JSON.stringify({
    above: at({ top: 500, bottom: 518, left: 880, right: 900 }),
    nearTop: at({ top: 40, bottom: 58, left: 880, right: 900 }),
    nearLeft: at({ top: 500, bottom: 518, left: 60, right: 80 }),
    phone: at({ top: 500, bottom: 518, left: 360, right: 386 }, 390),
}))",
    );
    assert_eq!(
        out["above"],
        json!({"top":374,"left":600,"below":false,"placed":true})
    );
    assert_eq!(
        out["nearTop"],
        json!({"top":64,"left":600,"below":true,"placed":true})
    );
    assert_eq!(out["nearLeft"]["left"], 8);
    assert_eq!(out["phone"]["left"], 82);
}

#[test]
fn a_pointer_rests_before_it_opens_and_may_move_onto_it() {
    let out = peek(
        IT_SHOWS_THE_TEXT_BEFORE_THE_LAST_EDIT_AND_HOW_MANY_VERSIONS_SETUP,
        r"
editPeekEl.value = PEEK
const mark = anchorAt({ top: 500, bottom: 518, left: 880, right: 900 })
const ev = (extra = {}) => ({ pointerType: 'mouse', currentTarget: mark, ...extra })
const log = {}
onEditMarkPointerEnter(MSG, ev())
advance(300); log.before = !!editPeek.value
advance(150); log.after = !!editPeek.value
// Out of the pencil and onto the peek within the grace time: it stays.
onEditMarkPointerLeave(ev())
advance(100)
cancelEditPeekClose()
advance(1000); log.onThePeek = !!editPeek.value
// Off the peek: it closes after the grace time, not at once.
onEditPeekPointerLeave({ pointerType: 'mouse' })
advance(100); log.graceful = !!editPeek.value
advance(200); log.closed = !editPeek.value
// A quick pass over the pencil never opens it.
onEditMarkPointerEnter(MSG, ev())
advance(200)
onEditMarkPointerLeave(ev())
advance(1000); log.quickPass = !!editPeek.value
console.log(JSON.stringify(log))",
    );
    assert_eq!(
        out,
        json!({"before":false,"after":true,"onThePeek":true,"graceful":true,"closed":true,"quickPass":false})
    );
}

#[test]
fn escape_closes_only_the_peek_and_focus_stays() {
    let out = peek(
        IT_SHOWS_THE_TEXT_BEFORE_THE_LAST_EDIT_AND_HOW_MANY_VERSIONS_SETUP,
        r"
editPeekEl.value = PEEK
const mark = anchorAt({ top: 500, bottom: 518, left: 880, right: 900 }, true)
onEditMarkFocus(MSG, { currentTarget: mark })
const opened = !!editPeek.value && !!LISTENERS.keydown
let stopped = false, prevented = false
LISTENERS.keydown({ key: 'Escape', stopPropagation: () => { stopped = true }, preventDefault: () => { prevented = true } })
console.log(JSON.stringify({ opened, closed: !editPeek.value, stopped, prevented, listening: !!LISTENERS.keydown }))",
    );
    assert_eq!(
        out,
        json!({"opened":true,"closed":true,"stopped":true,"prevented":true,"listening":false})
    );
}

#[test]
fn a_click_focus_does_not_peek_and_blur_closes() {
    let out = peek(
        IT_SHOWS_THE_TEXT_BEFORE_THE_LAST_EDIT_AND_HOW_MANY_VERSIONS_SETUP,
        r"
editPeekEl.value = PEEK
const clicked = anchorAt({ top: 500, bottom: 518, left: 880, right: 900 }, false)
onEditMarkFocus(MSG, { currentTarget: clicked })
const byClick = !!editPeek.value
const keyed = anchorAt({ top: 500, bottom: 518, left: 880, right: 900 }, true)
onEditMarkFocus(MSG, { currentTarget: keyed })
const byKey = !!editPeek.value
// Focus moving into the peek keeps it; anywhere else closes it.
onEditMarkBlur({ currentTarget: keyed, relatedTarget: 'in-peek' })
const intoPeek = !!editPeek.value
onEditMarkBlur({ currentTarget: keyed, relatedTarget: null })
console.log(JSON.stringify({ byClick, byKey, intoPeek, blurred: !editPeek.value }))",
    );
    assert_eq!(
        out,
        json!({"byClick":false,"byKey":true,"intoPeek":true,"blurred":true})
    );
}

#[test]
fn a_long_press_peeks_and_the_tap_that_ends_it_opens_nothing() {
    let out = peek(
        IT_SHOWS_THE_TEXT_BEFORE_THE_LAST_EDIT_AND_HOW_MANY_VERSIONS_SETUP,
        r"
editPeekEl.value = PEEK
const mark = anchorAt({ top: 500, bottom: 518, left: 880, right: 900 })
const touch = { pointerType: 'touch', currentTarget: mark, clientX: 10, clientY: 10 }
onEditMarkPointerDown(MSG, touch)
advance(300); const early = !!editPeek.value
advance(250); const pressed = !!editPeek.value
let menuBlocked = false
onEditMarkContextMenu({ preventDefault: () => { menuBlocked = true } })
onEditMarkClick(MSG)
const toggledAfterPress = TOGGLED.slice()
// A tap elsewhere closes it.
LISTENERS.pointerdown({ target: 'elsewhere' })
const tappedAway = !editPeek.value
// A short tap opens the history; a moving finger is a scroll, not a press.
advance(2000)
onEditMarkPointerDown(MSG, touch)
advance(100)
cancelEditLongPress()
onEditMarkClick(MSG)
onEditMarkPointerDown(MSG, touch)
onEditMarkPointerMove({ clientX: 10, clientY: 40 })
advance(1000)
console.log(JSON.stringify({ early, pressed, menuBlocked, toggledAfterPress, tappedAway, toggled: TOGGLED, scrolled: !editPeek.value }))",
    );
    assert_eq!(
        out,
        json!({"early":false,"pressed":true,"menuBlocked":true,"toggledAfterPress":[],"tappedAway":true,"toggled":[5],"scrolled":true})
    );
}

#[test]
fn see_all_opens_the_history_and_a_touch_never_hovers() {
    let out = peek(
        IT_SHOWS_THE_TEXT_BEFORE_THE_LAST_EDIT_AND_HOW_MANY_VERSIONS_SETUP,
        r"
editPeekEl.value = PEEK
const mark = anchorAt({ top: 500, bottom: 518, left: 880, right: 900 })
onEditMarkPointerEnter(MSG, { pointerType: 'touch', currentTarget: mark })
advance(1000)
const hovered = !!editPeek.value
openEditPeek(MSG, mark)
openVersionsFromPeek()
console.log(JSON.stringify({ hovered, toggled: TOGGLED, closed: !editPeek.value }))",
    );
    assert_eq!(out, json!({"hovered":false,"toggled":[5],"closed":true}));
}

#[test]
fn the_list_asks_the_server_for_edits_only() {
    let out = run_setup_program(
        &HTML,
        &[
            "const messageIdKey = (msg) =>",
            "const upsertMessages = (incomingMessages, ",
            "const resetMessagePagination = () =>",
            "const loadMessages = async () =>",
        ],
        &producer_prelude(&HTML),
        r"
(async () => {
    const shape = async (search, edited) => {
        messageSearchQuery.value = search
        editedOnly.value = edited
        messages.value = []
        loading.value = false
        hasMore.value = true
        URLS.length = 0
        resetMessagePagination()
        await loadMessages()
        return { url: URLS[0], contiguous: messageWindowIsContiguous.value }
    }
    console.log(JSON.stringify({
        plain: await shape('', false),
        edited: await shape('', true),
        narrowed: await shape('north', true),
    }))
})();
",
    );
    assert!(
        !out["plain"]["url"]
            .as_str()
            .unwrap()
            .contains("edited_only")
    );
    assert_eq!(out["plain"]["contiguous"], true);
    assert!(out["edited"]["url"].as_str().unwrap().contains("offset=0"));
    assert!(
        out["edited"]["url"]
            .as_str()
            .unwrap()
            .contains("&edited_only=true")
    );
    assert!(
        !out["edited"]["url"]
            .as_str()
            .unwrap()
            .contains("deleted_only")
    );
    assert!(!out["edited"]["url"].as_str().unwrap().contains("search="));
    assert_eq!(out["edited"]["contiguous"], false);
    assert!(
        out["narrowed"]["url"]
            .as_str()
            .unwrap()
            .contains("search=north")
    );
    assert!(
        out["narrowed"]["url"]
            .as_str()
            .unwrap()
            .contains("&edited_only=true")
    );
}

#[test]
fn open_close_and_show_in_chat() {
    let out = run_setup_program(
        &HTML,
        &[
            "const openEditedOnly = async () =>",
            "const closeEditedOnly = async () =>",
            "const showDeletedInChat = async (msg) =>",
        ],
        r"
const chatMenuOpen = { value: true }
const deletedOnly = { value: true }
const editedOnly = { value: false }
const messageSearchQuery = { value: 'north' }
const chatSearchOpen = { value: false }
let messageSearchDebounceTimer = null
const CALLS = []
const closePinnedView = () => CALLS.push('closePinned')
const searchMessages = async () => CALLS.push(`search:${deletedOnly.value}:${editedOnly.value}`)
const openChatSearch = async () => { chatSearchOpen.value = true; CALLS.push('openSearch') }
const loadMessagesAroundDate = (id, date, ...rest) => loadMessagesAroundId(id, ...rest);
const loadMessagesAroundId = async (id) => CALLS.push(`jump:${id}:${editedOnly.value}:${messageSearchQuery.value}`)
const nextTick = () => Promise.resolve()
const chatSearchInput = { value: { focus: () => CALLS.push('focusSearch') } }
",
        r"(async () => {
    await openEditedOnly()
    const opened = { deletedOnly: deletedOnly.value, editedOnly: editedOnly.value, menu: chatMenuOpen.value, calls: CALLS.splice(0) }
    await closeEditedOnly()
    const closed = { editedOnly: editedOnly.value, calls: CALLS.splice(0) }
    editedOnly.value = true
    await showDeletedInChat({ id: 5 })
    console.log(JSON.stringify({ opened, closed, shown: { editedOnly: editedOnly.value, search: chatSearchOpen.value, calls: CALLS } }))
})();",
    );
    assert_eq!(
        out["opened"],
        json!({"deletedOnly":false,"editedOnly":true,"menu":false,"calls":["closePinned","search:false:true","openSearch"]})
    );
    assert_eq!(
        out["closed"],
        json!({"editedOnly":false,"calls":["search:false:false","focusSearch"]})
    );
    assert_eq!(
        out["shown"],
        json!({"editedOnly":false,"search":false,"calls":["jump:5:false:"]})
    );
}

#[test]
fn the_button_is_wired_for_pointer_keyboard_and_touch() {
    let marker = r#"<button v-if="isEditedMessage(msg)""#;
    let button = cut(&HTML, marker, "</button>");
    let meta = cut(
        &HTML,
        marker,
        "</span>\n                                    </div>",
    );
    contains(
        button,
        &[
            "@click.stop=\"onEditMarkClick(msg)\"",
            "@pointerenter=\"onEditMarkPointerEnter(msg, $event)\"",
            "@pointerleave=\"onEditMarkPointerLeave($event)\"",
            "@pointerdown=\"onEditMarkPointerDown(msg, $event)\"",
            "@pointerup=\"cancelEditLongPress\"",
            "@pointercancel=\"cancelEditLongPress\"",
            "@contextmenu=\"onEditMarkContextMenu($event)\"",
            "@focus=\"onEditMarkFocus(msg, $event)\"",
            "@blur=\"onEditMarkBlur($event)\"",
            ":aria-describedby=\"isEditPeekFor(msg) ? 'edit-peek-desc' : null\"",
        ],
    );
    before(meta, "meta-edited", "formatTime(msg.date)");
}

#[test]
fn every_edited_check_goes_through_the_one_rule() {
    assert!(!HTML.contains("edit_date || Number("));
    assert!(!HTML.contains("msg.edit_date || versions"));
    assert!(HTML.contains(r#"<component v-if="isEditedMessage(infoPanelMessage)""#));
    assert!(HTML.contains("editMsg.edit_hide = data.edit_hide ?? null"));
}

#[test]
fn a_long_press_does_not_select_or_open_the_system_menu() {
    let rule = cut(&HTML, "        .message-meta .meta-edited {", "}");
    assert!(rule.contains("-webkit-touch-callout: none;"));
    assert!(rule.contains("user-select: none;"));
    assert!(HTML.contains("@media (hover: hover) {\n            .message-meta .meta-edited:hover"));
}

#[test]
fn the_template_draws_the_label_and_the_card() {
    let item = cut(
        &HTML,
        r#"<li v-for="entry in versionEntries" :key="entry.key""#,
        "</li>",
    );
    assert!(item.contains(r#":class="{ 'is-current': entry.current }""#));
    assert!(
        item.contains(r#"<span v-if="entry.when" class="version-when">{{ entry.when }}</span>"#)
    );
    assert!(item.contains(r#"<span class="version-what">{{ entry.what }}<template v-if="entry.gap"> · {{ entry.gap }}</template>"#));
    assert!(item.contains(
        r#"<template v-if="entry.formattingOnly"> · {{ t('formatting only') }}</template>"#
    ));
    assert!(item.contains(r#"<span v-if="entry.html" v-html="entry.html"></span>"#));
    assert_eq!(item.matches("v-html").count(), 1);
}

#[test]
fn the_template_draws_a_thumbnail_a_link_and_no_card_for_media_only() {
    let item = cut(
        &HTML,
        r#"<li v-for="entry in versionEntries" :key="entry.key""#,
        "</li>",
    );
    assert!(
        item.contains(
            r#"<div v-for="media in entry.media" :key="media.key" class="version-media">"#
        )
    );
    assert!(
        item.contains(
            r#"<a v-if="media.thumbUrl" :href="media.url" target="_blank" rel="noopener""#
        )
    );
    assert!(item.contains(r#"<img :src="media.thumbUrl" :alt="media.label" loading="lazy">"#));
    assert!(
        item.contains(r#"<span v-else class="version-media-caption">{{ media.label }}</span>"#)
    );
    assert!(item.contains(r#"<div v-if="!entry.mediaOnly" class="version-bubble""#));
    assert_eq!(item.matches("v-html").count(), 1);
}

#[test]
fn every_video_element_is_keyed_by_its_media_url() {
    let bubble: Vec<_> = HTML
        .split("<video")
        .skip(1)
        .map(|chunk| chunk.split_once('>').unwrap().0)
        .filter(|tag| tag.contains("getMediaUrl(") && !tag.contains(r#":src=""#))
        .collect();
    assert_eq!(bubble.len(), 3);
    let key = re(r#":key="getMediaUrl\((msg|albumMsg)\)""#);
    for tag in bubble {
        assert!(key.is_match(tag), "{tag}");
    }
    assert!(HTML.contains(r#":key="videoStillUrl(msg)" :src="videoStillUrl(msg)""#));
    assert!(HTML.contains(r#":key="videoStillUrl(albumMsg)""#));
}

#[test]
fn it_sits_beside_the_chat_in_the_main_row() {
    let panel = r#"<aside v-if="versionsMessage" ref="versionsDialog" id="versions-panel""#;
    before(
        &HTML,
        "<!-- Main Chat Area - full width on mobile -->",
        panel,
    );
    before(
        &HTML,
        panel,
        r#"<aside v-if="showInfoPanel && selectedChat" id="info-panel""#,
    );
    assert!(HTML.contains(r#"<div v-if="versionsMessage && versionsSheet" class="versions-scrim"#));
    assert!(!HTML.contains(r#"@click.self="closeVersionsPanel""#));
}

#[test]
fn the_layout_is_a_sheet_then_an_overlay_then_a_column() {
    let sheet = cut(&HTML, "        .versions-panel {", "}");
    contains(
        sheet,
        &[
            "position: fixed;",
            "bottom: 0;",
            "max-height: 85%;",
            "border-radius: 16px 16px 0 0;",
        ],
    );
    let wide = cut(
        &HTML,
        "        @media (min-width: 768px) {\n            .versions-panel {",
        "}",
    );
    assert!(wide.contains("width: clamp(300px, 34vw, 380px);"));
    let column_rule = cut(
        &HTML,
        "        @media (min-width: 1024px) {\n            .versions-panel {",
        "}",
    );
    assert!(column_rule.contains("position: relative;"));
    assert!(column_rule.contains("flex-shrink: 0;"));
    assert!(HTML.contains(".versions-panel .versions-header::before {"));
}

#[test]
fn the_message_is_highlighted_in_the_chat_while_open() {
    assert!(HTML.contains(
        "isSelectedMessage(msg) || isVersionsPanelOpenFor(msg) ? 'message-info-selected' : ''"
    ));
}

#[test]
fn the_sheet_is_modal_and_the_panel_is_not() {
    let query = setup_slice(&HTML, "const versionsSheetQuery = window.matchMedia");
    let handler = setup_slice(&HTML, "const handleVersionsKeydown = (e) =>");
    assert!(query.contains("window.matchMedia('(max-width: 767px)')"));
    assert!(handler.contains("if (versionsSheet.value) cycleTabWithin(versionsDialog.value, e)"));
}

#[test]
fn another_chat_closes_the_panel_and_the_peek() {
    let watcher = cut(
        &HTML,
        "watch(() => selectedChat.value?.ref || null, () => {",
        "// ---- The peek on the pencil",
    );
    assert!(watcher.contains("closeVersionsPanel(false)"));
    assert!(watcher.contains("closeEditPeek()"));
}

#[test]
fn the_peek_is_one_element_outside_the_list() {
    let peek = cut(
        &HTML,
        r#"<div v-if="editPeek" ref="editPeekEl" class="edit-peek" role="tooltip" id="edit-peek""#,
        "<!-- Lightbox Modal for Images -->",
    );
    let rule = |selector: &str| cut(&HTML, &format!("        {selector}"), "}");
    assert!(peek.contains(r#"<div id="edit-peek-desc">"#));
    assert!(peek.contains("{{ editedLabel(editPeek.msg) }}"));
    assert!(peek.contains("{{ t('See all {count} versions', { count: editPeekVersionCount }) }}"));
    assert!(peek.contains(r#"tabindex="-1" class="edit-peek-all""#));
    assert!(rule(".edit-peek {").contains("visibility: hidden;"));
    assert!(rule(".edit-peek.is-placed {").contains("visibility: visible;"));
}

#[test]
fn the_menu_item_sits_under_deleted_messages_with_the_count() {
    let menu = cut(
        &HTML,
        r#"<div v-if="!noDownload || chatDeletedCount > 0 || chatEditedCount > 0" class="relative phone-hide">"#,
        "<!-- Info panel toggle",
    );
    let item = cut(
        menu,
        r#"<button v-if="chatEditedCount !== 0" type="button" @click="openEditedOnly""#,
        "</button>",
    );
    assert!(item.contains(r#"<span class="flex-1 text-left">{{ t('Edited messages') }}</span>"#));
    assert!(item.contains(r#"<span v-if="chatEditedCount" class="info-action-count">{{ formatCount(chatEditedCount) }}</span>"#));
    before(menu, "openDeletedOnly", "openEditedOnly");
    before(menu, "openEditedOnly", "exportChat()");
}

#[test]
fn the_count_comes_from_the_chat_figures_like_the_deleted_one() {
    let count = setup_slice(&HTML, "const chatEditedCount = computed(() =>");
    assert!(count.contains("chatStats.value?.edited_messages"));
    assert!(count.contains("return count == null ? null : Number(count) || 0"));
}

#[test]
fn the_info_panel_row_opens_the_same_mode() {
    let body = setup_slice(&HTML, "const openEditedOnlyFromInfo = () =>");
    assert!(HTML.contains(r#"<button v-if="chatStats.edited_messages > 0" type="button" class="tg-row" @click="openEditedOnlyFromInfo""#));
    assert!(body.contains("closeInfoPanel()"));
    assert!(body.contains("openEditedOnly()"));
}

#[test]
fn the_mode_has_the_same_chip_and_way_out() {
    let bar = cut(
        &HTML,
        r#"<div v-if="editedOnly && !showMediaGallery" class="deleted-filter-bar edited-filter-bar""#,
        "</div>",
    );
    let close = setup_slice(&HTML, "const closeChatSearch = async () =>");
    for decl in [
        "const selectChat = async (chat, options = {}) =>",
        "const selectTopic = async (",
    ] {
        assert!(
            setup_slice(&HTML, decl).contains("editedOnly.value = false"),
            "{decl}"
        );
    }
    assert!(
        bar.contains(r#"class="deleted-filter-chip" aria-pressed="true" @click="closeEditedOnly""#)
    );
    assert!(bar.contains(r#":aria-label="t('Edited only. Remove this filter')""#));
    assert!(bar.contains("{{ t('Edited only') }}"));
    assert!(bar.contains(r#"class="deleted-filter-x""#));
    assert!(
        bar.contains(
            "plural(chatEditedCount, '{count} edited message', '{count} edited messages')"
        )
    );
    assert!(close.contains("editedOnly.value = false"));
    assert!(HTML.contains("'No edited messages in this chat'"));
    assert!(HTML.contains("editedOnly ? t('Search edited')"));
}

#[test]
fn each_result_offers_the_way_to_the_chat() {
    assert_eq!(HTML.matches(r#"<button type="button" class="deleted-hide edited-show" @click.stop="showDeletedInChat(msg)">{{ t('Show in chat') }}</button>"#).count(),2);
    assert_eq!(
        HTML.matches("<span>{{ editedHeadText(msg) }}</span>")
            .count(),
        2
    );
    assert!(HTML.contains(r#"<template v-else-if="editedOnly"><span class="deleted-head-group">"#));
    assert!(HTML.contains(r#"<div v-else-if="editedOnly" class="deleted-head-row">"#));
    assert_eq!(
        HTML.matches(r#"<template v-if="deletedOnly || editedOnly">"#)
            .count(),
        2
    );
}

const THE_VERSIONS_RUN_DOWN_A_TIMELINE_WITH_THEIR_CHANGES_SETUP: &str = r#"
const watch = () => {}
versionsMessage.value = {"id": 5, "chat_id": 7, "date": "2026-09-30T08:52:00", "edit_date": "2026-09-30T08:57:00", "version_count": 2, "text": "The north lot. It fills up by 8, so get there early."}
messageVersionsByMessage.value = { '7:5': [{"text": "The north lot. It fills up by 9.", "date": "2026-09-30T08:54:00", "source": "listener"}, {"text": "The north lot.", "date": "2026-09-30T08:52:00", "source": "listener"}] }
"#;

const THE_VERSIONS_RUN_DOWN_A_TIMELINE_WITH_THEIR_CHANGES: &str = r"versionEntries.value.map(e => ({ what: e.what, when: e.when, gap: e.gap, current: e.current, parts: e.parts === undefined ? 'none' : e.parts, html: e.html, formattingOnly: !!e.formattingOnly }))";

const AN_EARLIER_PHOTO_SITS_ON_ITS_VERSION_AND_THE_CURRENT_ONE_BESIDE_IT: &str = r"versionEntries.value.map(e => ({ what: e.what, media: e.media, mediaOnly: e.mediaOnly, html: e.html, parts: e.parts === undefined ? 'none' : e.parts }))";

const A_REPLACING_EDIT_SWAPS_IN_THE_NEW_MEDIA_AT_ONCE_SETUP: &str = r#"
const messages = { value: [{"id": 5, "text": "Look at this", "version_count": 0, "media": {"id": "5_photo", "type": "photo", "url": "/media/r7/5_photo", "file_name": "old.jpg"}, "mediaLoadFailed": true, "mediaPreviewFailed": true, "mapLoadFailed": true}] }
const pinnedMessages = { value: [] }
const hidePendingMedia = { value: false }
const clearMessageVersionsCache = () => {}
const isVersionsPanelOpenFor = () => false
const isEditPeekFor = () => false
const loadMessageVersions = () => {}
const mediaRevision = { value: 0 }
const handle = (data) => {
    switch (data.type) {
"#;

const A_REPLACING_EDIT_SWAPS_IN_THE_NEW_MEDIA_AT_ONCE_SETUP_2: &str = r#"
    }
}
handle({"type": "edit", "chat_ref": "r7", "message_id": 5, "new_text": "Look at this", "edit_date": "2026-09-30T08:54:00", "edit_hide": 0, "media": {"id": "5_photo", "type": "photo", "url": "/media/r7/5_photo?v=1", "file_name": "new.jpg"}})
"#;

const A_REPLACING_EDIT_SWAPS_IN_THE_NEW_MEDIA_AT_ONCE_SETUP_3: &str = r#"
    }
}
handle({"type": "edit", "chat_ref": "r7", "message_id": 5, "new_text": "Look at this", "edit_date": "2026-09-30T08:54:00", "edit_hide": 0})
"#;

const A_LATE_SENDER_NAME_IS_NOT_AN_EDIT_SETUP_3: &str = r#"
const messages = { value: [{"id": 5, "text": "Newer text", "edit_date": null, "sender_id": 9, "sender_name": null}] }
const pinnedMessages = { value: [] }
const hidePendingMedia = { value: false }
const clearMessageVersionsCache = () => {}
const isVersionsPanelOpenFor = () => false
const isEditPeekFor = () => false
const loadMessageVersions = () => {}
const mediaRevision = { value: 0 }
const handle = (data) => {
    switch (data.type) {
"#;

const A_FORMATTING_ONLY_EDIT_TAKES_THE_NEW_ENTITIES_AND_COUNTS_A_VERSION_SETUP: &str = r#"
const messages = { value: [{"id": 5, "text": "Meet at nine", "edit_date": null, "version_count": 0, "raw_data": {"entities": [{"type": "bold", "offset": 0, "length": 4}], "webpage": {"url": "https://keep.example"}}}] }
const pinnedMessages = { value: [] }
const hidePendingMedia = { value: false }
const clearMessageVersionsCache = () => {}
const isVersionsPanelOpenFor = () => false
const isEditPeekFor = () => false
const loadMessageVersions = () => {}
const mediaRevision = { value: 0 }
const handle = (data) => {
    switch (data.type) {
"#;

const THE_SOURCE_OF_A_FORWARD_ALONE_IS_NOT_AN_EDIT_SETUP: &str = r#"
const messages = { value: [{"id": 5, "text": "Newer text", "edit_date": null, "version_count": 1, "raw_data": {"entities": []}}] }
const pinnedMessages = { value: [{"id": 5, "text": "Newer text", "edit_date": null, "version_count": 1, "raw_data": {"entities": []}}] }
const hidePendingMedia = { value: false }
const clearMessageVersionsCache = () => {}
const isVersionsPanelOpenFor = () => false
const isEditPeekFor = () => false
const loadMessageVersions = () => {}
const mediaRevision = { value: 0 }
const handle = (data) => {
    switch (data.type) {
"#;

const THE_SOURCE_OF_A_FORWARD_ALONE_IS_NOT_AN_EDIT_SETUP_2: &str = r#"
    }
}
handle({"type": "edit", "chat_ref": "r7", "message_id": 5, "new_text": "Older text", "edit_date": "2026-09-30T08:54:00", "edit_hide": 0, "metadata_only": true, "forward_from_id": -1000000000025, "forward_from_name": "Test Channel", "forward_origin": {"chat_id": -1000000000025, "message_id": 42}})
"#;

const THE_SOURCE_OF_A_FORWARD_ALONE_IS_NOT_AN_EDIT_SETUP_3: &str = r#"
const messages = { value: [{"id": 5, "text": "Newer text", "edit_date": null, "version_count": 1, "raw_data": {"entities": []}}] }
const pinnedMessages = { value: [] }
const hidePendingMedia = { value: false }
const clearMessageVersionsCache = () => {}
const isVersionsPanelOpenFor = () => false
const isEditPeekFor = () => false
const loadMessageVersions = () => {}
const mediaRevision = { value: 0 }
const handle = (data) => {
    switch (data.type) {
"#;

const A_MESSAGE_THAT_COMES_TWICE_SHOWS_THE_SOURCE_IT_ADDS_SETUP: &str = r"
let pinnedWindow, filtered, searching
const messages = { value: [] }, pinnedMessages = { value: [] }
const hidePendingMedia = { value: false }, hideServiceMessages = { value: false }
const viewingPinnedWindow = { get value() { return pinnedWindow } }
const messageFilterOn = () => filtered, messageSearchActive = () => searching
const messagesContainer = { value: null }, unseenMessageCount = { value: 0 }
const messageWindowIsContiguous = { value: false }, mediaRevision = { value: 0 }
const messageIdKey = (msg) => msg.id
const messageBelongsToCurrentTopic = () => true, isNearMessageBottom = () => false
const notificationPermission = { value: 'denied' }
const handle = (data) => {
    switch (data.type) {
";

const A_MESSAGE_THAT_COMES_TWICE_SHOWS_THE_SOURCE_IT_ADDS_SETUP_2: &str = r#"
    }
}
const show = (view, frames) => {
    pinnedWindow = view === 'jump'
    filtered = view === 'filter'
    searching = view === 'search'
    messages.value = [{"id": 5, "text": "passed on", "edit_date": null, "version_count": 0, "raw_data": {"entities": []}}]
    pinnedMessages.value = [{"id": 5, "text": "passed on", "edit_date": null, "version_count": 0, "raw_data": {"entities": []}}]
    frames.forEach(handle)
    return [messages, pinnedMessages].map(list => list.value.map(
        m => [m.id, hasForwardHeader(m), getForwardName(m), m.edit_date, m.version_count]))
}
"#;

const IT_SHOWS_THE_TEXT_BEFORE_THE_LAST_EDIT_AND_HOW_MANY_VERSIONS_SETUP: &str = r#"
let NOW = 0
let TIMERS = []
let SEQ = 0
const setTimeout = (fn, ms) => { const id = ++SEQ; TIMERS.push({ id, at: NOW + ms, fn }); return id }
const clearTimeout = (id) => { TIMERS = TIMERS.filter(t => t.id !== id) }
const advance = (ms) => {
    NOW += ms
    for (;;) {
        const due = TIMERS.filter(t => t.at <= NOW).sort((a, b) => a.at - b.at)[0]
        if (!due) break
        TIMERS = TIMERS.filter(t => t !== due)
        due.fn()
    }
}
Date.now = () => NOW
const requestAnimationFrame = (fn) => { fn(); return 1 }
const LISTENERS = {}
const document = {
    activeElement: null,
    documentElement: { clientWidth: 1440 },
    addEventListener: (type, fn) => { LISTENERS[type] = fn },
    removeEventListener: (type) => { delete LISTENERS[type] },
}
const window = { innerWidth: 1440, innerHeight: 900, addEventListener() {}, removeEventListener() {} }
const nextTick = (fn) => { if (fn) fn(); return Promise.resolve() }
const PEEK = { offsetWidth: 300, offsetHeight: 120, contains: (el) => el === 'in-peek' }
const LOADS = []
const loadMessageVersions = (msg) => { LOADS.push(msg.id) }
const TOGGLED = []
const toggleMessageVersions = (msg) => { TOGGLED.push(msg.id) }
const anchorAt = (rect, focusVisible = false) => ({
    isConnected: true,
    getBoundingClientRect: () => rect,
    matches: () => focusVisible,
    contains: (el) => el === 'in-mark',
    focus() {},
})
const MSG = {"id": 5, "chat_id": 7, "date": "2026-09-30T08:52:00", "edit_date": "2026-09-30T08:57:00", "version_count": 2, "text": "The north lot. It fills up by 8, so get there early."}
messageVersionsByMessage.value = { '7:5': [{"text": "The north lot. It fills up by 9.", "date": "2026-09-30T08:54:00", "source": "listener"}, {"text": "The north lot.", "date": "2026-09-30T08:52:00", "source": "listener"}] }
"#;
