// SPDX-License-Identifier: GPL-3.0-or-later
use ta_web_tests::*;

mod bootstrap;
use bootstrap::code_only;

#[test]
fn service_branch_falls_back_to_raw_data() {
    contains(
        &HTML,
        &[
            "const serviceMessagePredicate = (msg) =>",
            "const serviceMessageView = (msg) =>",
            "serviceMessageView(msg)",
        ],
    );
    excludes(
        &HTML,
        &[
            r#"<div class="service-message px-4 py-1.5 rounded-full text-xs text-center max-w-[80%]""#,
        ],
    );
}

#[test]
fn malformed_raw_data_cannot_throw() {
    let body = setup_slice(&HTML, "const serviceRawData = (msg) =>");
    contains(body, &["typeof raw === 'object'"]);
    let action_body = setup_slice(&HTML, "const serviceActionType = (msg) =>");
    contains(action_body, &["typeof type === 'string' ? type : ''"]);
}

#[test]
fn add_and_delete_user_never_name_the_sender() {
    let unknown = setup_slice(&HTML, "const SERVICE_UNKNOWN_SUBJECT = {");
    contains(
        unknown,
        &[
            "chat_add_user: 'Someone was added to the group'",
            "chat_delete_user: 'Someone was removed from the group'",
        ],
    );
    assert_eq!(unknown.matches("Someone").count(), 2);
    let named = setup_slice(&HTML, "const SERVICE_PREDICATES = {");
    let titled = setup_slice(&HTML, "const SERVICE_TITLE_PREDICATES = {");
    for action in ["chat_add_user", "chat_delete_user"] {
        excludes(named, &[action]);
        excludes(titled, &[action]);
    }
    contains(
        named,
        &[
            "chat_joined_by_link: 'joined the group via invite link'",
            "chat_joined_by_request: 'joined the group'",
            "chat_edit_photo: 'changed the group photo'",
            "chat_delete_photo: 'removed the group photo'",
        ],
    );
    contains(
        titled,
        &[
            "chat_edit_title: 'changed the group name to'",
            "chat_create: 'created the group'",
            "channel_create: 'created the channel'",
        ],
    );
}

#[test]
fn unmapped_actions_and_blank_rows_render_nothing() {
    let predicate = setup_slice(&HTML, "const serviceMessagePredicate = (msg) =>");
    contains(
        predicate,
        &[
            "Object.hasOwn(SERVICE_UNKNOWN_SUBJECT, action)",
            "Object.hasOwn(SERVICE_PREDICATES, action)",
            "Object.hasOwn(SERVICE_TITLE_PREDICATES, action)",
        ],
    );
    assert!(
        code_only(predicate)
            .trim_end()
            .trim_end_matches('}')
            .trim_end()
            .ends_with("return ''")
    );
    contains(
        &HTML,
        &[
            "const isRenderedMessageRow = (msg, index) =>",
            r#"<div v-if="view.tail || view.actor""#,
        ],
    );
}

#[test]
fn a_non_service_row_is_never_suppressed() {
    contains(
        &HTML,
        &[
            r#"v-else-if="!isHiddenAlbumMessage(msg, index)""#,
            r#"v-if="msg.raw_data?.service_type === 'service'""#,
        ],
    );
    let rendered = &code_only(setup_slice(
        &HTML,
        "const isRenderedMessageRow = (msg, index) =>",
    ));
    assert_eq!(
        rendered
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .rev()
            .nth(1)
            .unwrap(),
        "return !isHiddenAlbumMessage(msg, index)"
    );
    excludes(&HTML, &["isBlankMessageRow"]);
}

#[test]
fn rendered_row_predicate_executed_against_real_row_shapes() {
    let verdicts = run_setup_helpers(
        &HTML,
        &[
            "const SERVICE_PREDICATES = {",
            "const SERVICE_TITLE_PREDICATES = {",
            "const SERVICE_UNKNOWN_SUBJECT = {",
            "const getSenderName = (msg) =>",
            "const getCurrentSenderName = (msg) =>",
            "const serviceRawData = (msg) =>",
            "const serviceActionType = (msg) =>",
            "const serviceActorIsSender = (msg) =>",
            "const serviceMessagePredicate = (msg) =>",
            "const serviceMessageView = (msg) =>",
            "const getGroupedId = (msg) =>",
            "const isFirstInAlbum = (msg, index) =>",
            "const isHiddenAlbumMessage = (msg, index) =>",
            "const isRenderedMessageRow = (msg, index) =>",
        ],
        r#"[{"id": 1, "text": "", "media": null, "raw_data": {}}, {"id": 2, "text": null, "media": null, "raw_data": null}, {"id": 3, "text": "", "media": null, "raw_data": "unparseable"}, {"id": 4, "text": "", "media": null, "raw_data": {"grouped_id": null}}, {"id": 5, "text": "", "media": null, "raw_data": {"service_type": "service", "action_type": "nope"}}, {"id": 6, "text": "", "media": null, "raw_data": {"service_type": "service", "action_type": "chat_edit_photo"}}, {"id": 7, "text": "hi", "media": null, "raw_data": {"service_type": "service", "action_type": "nope"}}, {"id": 8, "text": "", "media": {"type": "photo"}, "raw_data": {"service_type": "service", "action_type": "nope"}}, {"id": 9, "text": "", "media": null, "reactions": [{"emoji": "x"}], "raw_data": {"service_type": "service", "action_type": "nope"}}, {"id": 10, "text": "", "media": null, "reply_to_msg_id": 5, "forward_from_id": 42, "raw_data": {"service_type": "service", "action_type": "nope", "poll": {"question": "?"}}}].map(isRenderedMessageRow)"#,
        "const sortedMessages = { value: [] }\n",
    );
    assert_eq!(
        verdicts,
        json!([
            true, true, true, true, false, true, true, false, false, false
        ])
    );
}

#[test]
fn the_day_divider_lands_on_a_row_that_is_actually_painted() {
    contains(
        &HTML,
        &[r#"<div v-if="showDateSeparator(index)" class="date-separator""#],
    );
    let body = &code_only(setup_slice(&HTML, "const showDateSeparator = (index) =>"));
    contains(
        body,
        &[
            "if (!isRenderedMessageRow(currMsg, index)) return false",
            "if (!isRenderedMessageRow(olderMsg, older)) continue",
        ],
    );
    before(
        body,
        "isRenderedMessageRow(currMsg, index)",
        "messageDayKey(currMsg)",
    );
    excludes(body, &["sortedMessages.value[index + 1]"]);
    let rendered = &code_only(setup_slice(
        &HTML,
        "const isRenderedMessageRow = (msg, index) =>",
    ));
    contains(
        rendered,
        &[
            "!isHiddenAlbumMessage(msg, index)",
            "serviceRawData(msg)?.service_type === 'service'",
            "const view = serviceMessageView(msg)",
            "return !!(view.actor || view.tail)",
        ],
    );
    contains(&HTML, &[r#"<div v-if="view.tail || view.actor""#]);
}

#[test]
fn a_service_row_with_reactions_but_no_wording_does_not_orphan_a_divider() {
    let verdicts = run_setup_helpers(
        &HTML,
        &[
            "const SERVICE_PREDICATES = {",
            "const SERVICE_TITLE_PREDICATES = {",
            "const SERVICE_UNKNOWN_SUBJECT = {",
            "const getSenderName = (msg) =>",
            "const getCurrentSenderName = (msg) =>",
            "const serviceRawData = (msg) =>",
            "const serviceActionType = (msg) =>",
            "const serviceActorIsSender = (msg) =>",
            "const serviceMessagePredicate = (msg) =>",
            "const serviceMessageView = (msg) =>",
            "const getGroupedId = (msg) =>",
            "const isFirstInAlbum = (msg, index) =>",
            "const isHiddenAlbumMessage = (msg, index) =>",
            "const isRenderedMessageRow = (msg, index) =>",
            "const dayKeyCache = new WeakMap()",
            "const messageDayKey = (msg) =>",
            "const showDateSeparator = (index) =>",
        ],
        "[showDateSeparator(0), showDateSeparator(1), showDateSeparator(2)]",
        r#"
const sortedMessages = { value: [{"id": 3, "date": "2026-07-30 09:00:00", "text": "later", "raw_data": {}}, {"id": 2, "date": "2026-07-29 12:00:00", "text": "", "reactions": [{"emoji": "x", "count": 1}], "raw_data": {"service_type": "service", "action_type": "nope"}}, {"id": 1, "date": "2026-07-28 08:00:00", "text": "hi", "raw_data": {}}] }
const viewerTimezone = { value: 'UTC' }
// The rows are naive UTC and the zone is UTC, so the real
// moment.utc(s).tz(z).format('YYYY-MM-DD') is exactly the date prefix.
const moment = { utc: (s) => { const api = { format: () => String(s).slice(0, 10), locale: () => api }; return { tz: () => api }; } }
const t = (key, params) => key.replace(/\{(\w+)\}/g, (match, name) => params && params[name] != null ? String(params[name]) : match);
"#,
    );
    assert_eq!(verdicts, json!([true, false, true]));
}

#[test]
fn quoted_title_is_reproduced_for_title_bearing_actions() {
    let predicate = setup_slice(&HTML, "const serviceMessagePredicate = (msg) =>");
    contains(
        predicate,
        &[
            "const title = serviceRawData(msg)?.new_title",
            r#"`${SERVICE_TITLE_PREDICATES[action]} "${typeof title === 'string' ? title : ''}"`"#,
        ],
    );
}
