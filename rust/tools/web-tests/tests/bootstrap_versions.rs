// SPDX-License-Identifier: GPL-3.0-or-later
use ta_web_tests::*;

#[test]
fn message_versions_are_loaded_only_from_click_handler() {
    contains(
        &HTML,
        &[
            r#"@click.stop="onEditMarkClick(msg)""#,
            r#"v-if="versionsMessage""#,
            r#"<div v-if="versionsMessage && versionsSheet" class="versions-scrim"#,
            r#"@click="closeVersionsPanel()" aria-hidden="true""#,
            "const loadMessageVersions = async (msg) =>",
            "const toggleMessageVersions = async (msg) =>",
            "const versionsMessage = ref(null)",
        ],
    );
    let click = setup_slice(&HTML, "const onEditMarkClick = (msg) =>");
    contains(click, &["toggleMessageVersions(msg)"]);
    let load_start = HTML
        .find("const loadMessageVersions = async (msg) =>")
        .unwrap();
    let toggle_start = HTML
        .find("const toggleMessageVersions = async (msg) =>")
        .unwrap();
    let versions_fetch = HTML.find("/versions?limit=100").unwrap();
    assert!(load_start < versions_fetch);
    assert!(versions_fetch < toggle_start);
    assert_eq!(HTML.matches("/versions?limit=100").count(), 1);
    excludes(&HTML, &["/edits?limit=100"]);
}

#[test]
fn the_edit_mark_is_a_pencil_with_the_count() {
    excludes(
        &HTML,
        &["fa-solid fa-pen", "edited({{ msg.version_count }})"],
    );
    let button = cut(&HTML, r#"<button v-if="isEditedMessage(msg)""#, "</button>");
    contains(
        button,
        &[
            r#"<path d="M16.5 3.5a2.1 2.1 0 0 1 3 3L7 19l-4 1 1-4Z"/>"#,
            r#"<span v-if="editedCount(msg) > 0" class="meta-edited-count">{{ formatCount(editedCount(msg)) }}</span>"#,
        ],
    );
    excludes(button, &["</svg>edited"]);
    contains(
        button,
        &[
            r#"class="meta-edited hit-40 order-2"#,
            r#":aria-label="editedLabel(msg)""#,
            r#"aria-haspopup="dialog""#,
            r#":aria-expanded="isVersionsPanelOpenFor(msg) ? 'true' : 'false'""#,
        ],
    );
    excludes(button, &[":title="]);
}

#[test]
fn edited_without_versions_is_still_a_button() {
    excludes(&HTML, &[r#"<span v-else-if="msg.edit_date""#]);
    contains(
        &HTML,
        &[
            "const isEditedMessage = (msg) => !!shownEditDate(msg) || editedCount(msg) > 0",
            "The archive did not see an earlier version.",
        ],
    );
}

#[test]
fn versions_can_open_without_edit_date_when_count_exists() {
    contains(&HTML, &[r#"<button v-if="isEditedMessage(msg)""#]);
    excludes(
        &HTML,
        &[r#"v-if="msg.edit_date && Number(msg.version_count) > 0""#],
    );
    contains(
        &HTML,
        &["const editedCount = (msg) => Number(msg?.version_count) || 0"],
    );
}

#[test]
fn message_versions_ignore_stale_load_responses() {
    contains(
        &HTML,
        &[
            "const messageVersionsRequestSeq = ref({})",
            "const requestSeq = (messageVersionsRequestSeq.value[key] || 0) + 1",
            "setMessageVersionsRecord(messageVersionsRequestSeq, key, requestSeq)",
        ],
    );
    assert_eq!(
        HTML.matches("messageVersionsRequestSeq.value[key] !== requestSeq")
            .count(),
        3
    );
    contains(
        &HTML,
        &["if (messageVersionsRequestSeq.value[key] === requestSeq)"],
    );
}

#[test]
fn realtime_edits_increment_visible_version_count() {
    let edit_case =
        &HTML[HTML.find("case 'edit':").unwrap()..HTML.find("case 'reaction':").unwrap()];
    excludes(edit_case, &["previousText"]);
    contains(
        edit_case,
        &["editMsg.version_count = (Number(editMsg.version_count) || 0) + 1"],
    );
}

#[test]
fn message_status_badges_show_timestamps_on_hover() {
    contains(&HTML, &[r#":aria-label="editedLabel(msg)""#]);
    excludes(
        &HTML,
        &[
            "isBubbleDeleted(msg) && metaOpensInfo",
            r#"<span v-else-if="isBubbleDeleted(msg)" class="meta-deleted"#,
        ],
    );
    contains(
        &HTML,
        &[r#"<span class="deleted-head" :title="deletedNoticedTitle(msg)">"#],
    );
    let deleted = &HTML[HTML.find("const deletedTitle = (msg) =>").unwrap()..];
    let deleted = deleted.split_once("\n                }\n").unwrap().0;
    contains(
        deleted,
        &["formatStamp(member.deleted_at)", "The archive kept it."],
    );
    let edited = setup_slice(&HTML, "const editedLabel = (msg) =>");
    contains(
        edited,
        &[
            "t(kept === 1 ? '{count} earlier version kept' : '{count} earlier versions kept', { count: kept })",
            "The archive did not see the earlier text",
        ],
    );
    contains(
        &HTML,
        &[
            r#"<span v-else class="order-3" :title="messageTimeTitle(msg)">{{ formatTime(msg.date) }}</span>"#,
        ],
    );
    let body = cut(
        &HTML,
        "const messageTimeTitle = (msg) =>",
        "\n                }\n",
    );
    contains(
        body,
        &[
            "formatMetadataTimestampTitle(t('Edited'), shownEditDate(msg))",
            "formatMetadataTimestampTitle(t('Deletion noticed'), msg.deleted_at)",
            "t(versions === 1 ? '{count} earlier version kept' : '{count} earlier versions kept', { count: versions })",
        ],
    );
    contains(
        &HTML,
        &[
            "const formatMetadataTimestampTitle = (label, dateStr) =>",
            "`${label} ${formatStamp(dateStr)}`",
        ],
    );
}

#[test]
fn message_versions_use_drawer_not_inline_panel() {
    let drawer_index = HTML.find("<!-- Message Versions Drawer -->").unwrap();
    let lightbox_index = HTML.find("<!-- Lightbox Modal for Images -->").unwrap();
    let metadata_index = HTML.find("<!-- Metadata -->").unwrap();
    assert!(metadata_index < drawer_index);
    assert!(drawer_index < lightbox_index);
}

#[test]
fn message_versions_no_client_resort() {
    excludes(&HTML, &["messageVersionSortTime"]);
    contains(&HTML, &["const getMessageVersions = (msg) =>"]);
    let get_start = HTML.find("const getMessageVersions = (msg) =>").unwrap();
    let next_fn = get_start
        + HTML[get_start..]
            .find("const isMessageVersionsLoading")
            .unwrap();
    let get_body = &HTML[get_start..next_fn];
    excludes(get_body, &[".sort("]);
    excludes(&HTML, &["entry.change_hash"]);
}

#[test]
fn versions_escape_closes_panel() {
    contains(
        &HTML,
        &[
            "const handleVersionsKeydown = (e) =>",
            "document.addEventListener('keydown', handleVersionsKeydown)",
            "document.removeEventListener('keydown', handleVersionsKeydown)",
        ],
    );
    let handler_start = HTML.find("const handleVersionsKeydown = (e) =>").unwrap();
    let next_fn = handler_start
        + HTML[handler_start..]
            .find("const formatReactionEmoji")
            .unwrap();
    let handler_body = &HTML[handler_start..next_fn];
    contains(handler_body, &["Escape", "closeVersionsPanel()"]);
}

#[test]
fn versions_drawer_dialog_semantics() {
    let aside = cut(
        &HTML,
        r#"<aside v-if="versionsMessage" ref="versionsDialog""#,
        ">",
    );
    contains(
        aside,
        &[
            r#"role="dialog""#,
            r#"aria-labelledby="versions-title""#,
            r#":aria-modal="versionsSheet ? 'true' : null""#,
        ],
    );
}

#[test]
fn versions_401_sets_unauthenticated() {
    let load_start = HTML
        .find("const loadMessageVersions = async (msg) =>")
        .unwrap();
    let toggle_start = HTML
        .find("const toggleMessageVersions = async (msg) =>")
        .unwrap();
    let load_body = &HTML[load_start..toggle_start];
    contains(
        load_body,
        &["res.status === 401", "isAuthenticated.value = false"],
    );
}
