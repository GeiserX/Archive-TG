// SPDX-License-Identifier: GPL-3.0-or-later
use ta_web_tests::*;

#[test]
fn media_gallery_refs_are_initialized_before_watcher() {
    let state_index = HTML.find("const showMediaGallery = ref(false)").unwrap();
    let watcher_index = HTML.find("watch(showMediaGallery").unwrap();
    assert!(state_index < watcher_index);
}

#[test]
fn media_gallery_close_reconnects_message_observer() {
    let watcher_body = cut(
        &HTML,
        "watch(showMediaGallery",
        "const filteredChats = computed",
    );
    contains(
        watcher_body,
        &[
            "watch(showMediaGallery, async (val) =>",
            "} else {",
            "await nextTick()",
            "setupMessagesScrollObserver()",
        ],
    );
    assert!(
        watcher_body.find("await nextTick()").unwrap()
            < watcher_body.rfind("setupMessagesScrollObserver()").unwrap()
    );
}

#[test]
fn message_spacing_changes_at_sender_boundaries() {
    excludes(&HTML, &["gap-1 messages-scroll"]);
    contains(
        &HTML,
        &[
            "message-run-continue",
            "message-run-break",
            "const getSenderRunKey = (msg) =>",
            "const isSenderBreak = (index) =>",
            "const runKeys = computed(() => sortedMessages.value.map(getRunKey))",
            "computeRunPositions(runSegmentKeys.value)",
            "runSegmentKeys.value,",
            "const showSenderName = (index) => runPositions.value[index]?.start ?? true",
            "const isRunEnd = (index) => runPositions.value[index]?.end ?? true",
            "return index > 0 && isRunEnd(index)",
            "isSenderBreak,",
        ],
    );
}

#[test]
fn runs_skip_unpainted_rows_and_end_at_a_break() {
    let positions = run_setup_program(
        &HTML,
        &["const computeRunPositions = (keys) =>"],
        "",
        "console.log(JSON.stringify(computeRunPositions(['a', 'a', null, 'a', 'b', 'svc', 'b'])))",
    );
    assert_eq!(
        json!(
            positions
                .as_array()
                .unwrap()
                .iter()
                .map(|p| [&p["start"], &p["end"]])
                .collect::<Vec<_>>()
        ),
        json!([
            [false, true],
            [false, false],
            [true, true],
            [true, false],
            [true, true],
            [true, true],
            [true, true]
        ])
    );
}

#[test]
fn a_pause_of_more_than_15_minutes_starts_a_new_run() {
    let positions = run_setup_program(
        &HTML,
        &[
            "const computeRunPositions = (keys) =>",
            "const splitRunsAtPauses = (keys, times) =>",
        ],
        "",
        r"const minute = 60 * 1000;
const keys = ['a', 'a', null, 'a', 'a', 'b'];
const times = [61, 60, 45, 45, 29, 0].map((m) => m * minute);
console.log(JSON.stringify(computeRunPositions(splitRunsAtPauses(keys, times))))",
    );
    assert_eq!(
        json!(
            positions
                .as_array()
                .unwrap()
                .iter()
                .map(|p| [&p["start"], &p["end"]])
                .collect::<Vec<_>>()
        ),
        json!([
            [false, true],
            [false, false],
            [true, true],
            [true, false],
            [true, true],
            [true, true]
        ])
    );
}

#[test]
fn a_run_that_opens_frameless_names_its_sender_on_the_next_bubble() {
    let names = run_setup_program(
        &HTML,
        &[
            "const computeRunPositions = (keys) =>",
            "const computeNameRows = (keys, positions, isFramelessAt) =>",
        ],
        "",
        r"const keys = ['a', 'a', null, 'a', 'b', 'c', 'c'];
const frameless = new Set([3, 4, 6]);
console.log(JSON.stringify(computeNameRows(keys, computeRunPositions(keys), (i) => frameless.has(i))))",
    );
    assert_eq!(
        names,
        json!([false, true, false, false, false, true, false])
    );
}

#[test]
fn the_name_template_reads_the_name_rows() {
    contains(
        &HTML,
        &[
            "const showNameAt = (index) => nameRows.value[index] ?? true",
            r#"<div v-if="!isOwnMessage(msg) && isGroup && showNameAt(index)""#,
        ],
    );
    excludes(&HTML, &[r#"isFramelessMedia(msg, index)""#]);
}

#[test]
fn sender_snapshot_precedes_current_profile_name() {
    let start = HTML.find("const getSenderName = (msg) =>").unwrap();
    let end = start
        + HTML[start..]
            .find("const getCurrentSenderName = (msg) =>")
            .unwrap();
    let body = &HTML[start..end];
    contains(
        body,
        &[
            "msg.raw_data.post_author",
            "if (msg.sender_name) return msg.sender_name",
        ],
    );
    before(body, "msg.raw_data.post_author", "msg.sender_name");
    before(body, "msg.sender_name", "getCurrentSenderName(msg)");
}

#[test]
fn sender_avatar_opens_accessible_details_dialog() {
    contains(
        &HTML,
        &[
            r#"@click="openSenderInfo(msg, $event)""#,
            r#"role="dialog" aria-modal="true" aria-labelledby="sender-info-title""#,
            "senderInfoMessage.sender_name ? t('Name when this message was sent')",
            "getCurrentSenderName(senderInfoMessage) ? t('Latest known name') : t('Name')",
            "hasDifferentCurrentSenderName(senderInfoMessage)",
            "senderInfoMessage.sender_id ?? t('Unknown')",
            "event.key === 'Escape'",
            "event.key !== 'Tab'",
            "senderInfoDialog.value.querySelectorAll",
            "senderInfoCloseBtn.value?.focus()",
            "trigger?.focus()",
        ],
    );
}

#[test]
fn imported_document_display_name_hides_storage_prefix() {
    let start = HTML.find("const getMediaDisplayName = (media) =>").unwrap();
    let end = start
        + HTML[start..]
            .find("const getDocumentDisplayName = (msg) =>")
            .unwrap();
    let body = &HTML[start..end];
    contains(body, &["/^(?:import_-?[0-9]+_[0-9]+_|[0-9]+_)/"]);
    excludes(body, &["storagePrefix"]);
    contains(&HTML, &["{{ getMediaDisplayName(item) }}"]);
}

fn media_display_name_matches_the_server_download_name(stored: &str, shown: &str) {
    let body = &HTML[HTML.find("const getMediaDisplayName = (media) =>").unwrap()
        ..HTML
            .find("const getDocumentDisplayName = (msg) =>")
            .unwrap()];
    let js = one(r"name\.replace\(/\^(.+?)/, ''\)", body);
    let source = read(format!("{CRATES}/ta-export/src/media.rs"));
    let rust = one(r#"(?s)static PREFIX: .+?Regex::new\(r"\^(.+?)"\)"#, &source);
    assert_eq!(rust.replace("[0-9]", r"\d"), js.replace("[0-9]", r"\d"));
    let stripped = re(&format!("^{js}")).replace(stored, "");
    assert_eq!(
        if stripped.is_empty() {
            stored
        } else {
            &stripped
        },
        shown
    );
}

cases!(
    media_display_name_matches_the_server_download_name,
    negative_import("import_-1002176572213_1453_holiday.mp4", "holiday.mp4"),
    import("import_7654321_7_holiday.mp4", "holiday.mp4"),
    numeric("5551234_holiday.jpg", "holiday.jpg"),
    plain("holiday.jpg", "holiday.jpg"),
    empty_tail("5551234_", "5551234_"),
);
