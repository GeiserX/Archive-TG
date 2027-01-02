// SPDX-License-Identifier: GPL-3.0-or-later
use ta_web_tests::*;

const FOLD: &[&str] = &[
    "const messageFilterOn = () =>",
    "const formatStamp = (iso, withZone = false) =>",
    "const isAlbumPicture = (m) =>",
    "const deletedAlbumMember = (msg) =>",
    "const isBubbleDeleted = (msg) =>",
    "const deletedFoldable = (msg) =>",
    "const deletedKey = (msg) =>",
    "const isDeletedOpen = (msg) =>",
    "const chatSearchHitIds = computed(",
    "const isChatSearchHit = (msg) =>",
    "const isDeletedFolded = (msg) =>",
    "const PAYLOAD_CARD_KINDS = [",
    "const payloadCardKind = (msg) =>",
    "const DELETED_KIND = {",
    "const deletedKindLabel = (msg) =>",
    "const noticedStamp = (sentIso, noticedIso) =>",
    "const deletedStamp = (msg) =>",
    "const deletedHeadText = (msg) =>",
    "const deletedNoticedTitle = (msg) =>",
];

const FOLD_PRELUDE: &str = r"
const viewerTimezone = { value: 'UTC' }
const selectedChat = { value: { id: 7, ref: 'r7' } }
const intlDate = (dateStr, options, fallbackFormat = '') => {
  const when = moment.utc(dateStr).tz(viewerTimezone.value)
  return fallbackFormat && when.isValid() ? when.format(fallbackFormat) : ''
}
const t = (key, params) => key.replace(/\{(\w+)\}/g, (match, name) => params && params[name] != null ? String(params[name]) : match)
const messageSearchQuery = { value: '' }
const messageSearchActive = () => !!messageSearchQuery.value
const chatSearchHits = { value: [] }
const computed = (getter) => ({ get value() { return getter() } })
const deletedOnly = { value: false }
const editedOnly = { value: false }
const openDeletedMessages = { value: {} }
let ALBUMS = {}
const getAlbumForMessage = (msg) => ALBUMS[msg.raw_data?.grouped_id] || null
";

#[test]
fn the_kind_names_what_was_deleted() {
    let out = run_setup_helpers(
        &HTML,
        FOLD,
        r#"[{"id": 0, "chat_id": 7, "date": "2026-09-29T08:34:00", "is_deleted": 1, "deleted_at": "2026-09-29T08:38:00", "media": {"type": "photo"}}, {"id": 1, "chat_id": 7, "date": "2026-09-29T08:34:00", "is_deleted": 1, "deleted_at": "2026-09-29T08:38:00", "media": {"type": "video"}}, {"id": 2, "chat_id": 7, "date": "2026-09-29T08:34:00", "is_deleted": 1, "deleted_at": "2026-09-29T08:38:00", "media": {"type": "video_note"}}, {"id": 3, "chat_id": 7, "date": "2026-09-29T08:34:00", "is_deleted": 1, "deleted_at": "2026-09-29T08:38:00", "media": {"type": "voice"}}, {"id": 4, "chat_id": 7, "date": "2026-09-29T08:34:00", "is_deleted": 1, "deleted_at": "2026-09-29T08:38:00", "media": {"type": "sticker"}}, {"id": 5, "chat_id": 7, "date": "2026-09-29T08:34:00", "is_deleted": 1, "deleted_at": "2026-09-29T08:38:00", "media": {"type": "document"}}, {"id": 6, "chat_id": 7, "date": "2026-09-29T08:34:00", "is_deleted": 1, "deleted_at": "2026-09-29T08:38:00", "media": {"type": "audio"}}, {"id": 7, "chat_id": 7, "date": "2026-09-29T08:34:00", "is_deleted": 1, "deleted_at": "2026-09-29T08:38:00", "media": {"type": "poll"}}, {"id": 8, "chat_id": 7, "date": "2026-09-29T08:34:00", "is_deleted": 1, "deleted_at": "2026-09-29T08:38:00", "media": {"type": "geo"}}, {"id": 9, "chat_id": 7, "date": "2026-09-29T08:34:00", "is_deleted": 1, "deleted_at": "2026-09-29T08:38:00", "media": {"type": "venue"}}, {"id": 10, "chat_id": 7, "date": "2026-09-29T08:34:00", "is_deleted": 1, "deleted_at": "2026-09-29T08:38:00", "media": {"type": "geo_live"}}, {"id": 11, "chat_id": 7, "date": "2026-09-29T08:34:00", "is_deleted": 1, "deleted_at": "2026-09-29T08:38:00", "media": {"type": "contact"}}, {"id": 99, "chat_id": 7, "date": "2026-09-29T08:34:00", "is_deleted": 1, "deleted_at": "2026-09-29T08:38:00"}, {"id": 100, "chat_id": 7, "date": "2026-09-29T08:34:00", "is_deleted": 1, "deleted_at": "2026-09-29T08:38:00", "raw_data": {"contact": {"first_name": "Alex"}}}, {"id": 101, "chat_id": 7, "date": "2026-09-29T08:34:00", "is_deleted": 1, "deleted_at": "2026-09-29T08:38:00", "raw_data": {"geo_live": {"lat": 1.0, "long": 2.0}}}].map(deletedKindLabel)"#,
        &[MOMENT.as_str(), FOLD_PRELUDE].concat(),
    );
    assert_eq!(
        out,
        json!([
            "Deleted photo",
            "Deleted video",
            "Deleted video",
            "Deleted voice message",
            "Deleted sticker",
            "Deleted file",
            "Deleted file",
            "Deleted message",
            "Deleted location",
            "Deleted location",
            "Deleted live location",
            "Deleted contact",
            "Deleted message",
            "Deleted contact",
            "Deleted live location"
        ])
    );
}

#[test]
fn the_time_is_when_the_archive_noticed_with_the_day_when_it_differs() {
    let out = run_setup_helpers(
        &HTML,
        FOLD,
        r#"{ stamps: [{"id": 1, "chat_id": 7, "date": "2026-09-29T08:34:00", "is_deleted": 1, "deleted_at": "2026-09-29T08:38:00"}, {"id": 2, "chat_id": 7, "date": "2026-09-29T08:34:00", "is_deleted": 1, "deleted_at": "2026-09-30T21:59:00"}, {"id": 3, "chat_id": 7, "date": "2025-12-31T23:00:00", "is_deleted": 1, "deleted_at": "2026-01-02T09:05:00"}, {"id": 4, "chat_id": 7, "date": "2026-09-29T08:34:00", "is_deleted": 1, "deleted_at": null}].map(deletedStamp), heads: [{"id": 1, "chat_id": 7, "date": "2026-09-29T08:34:00", "is_deleted": 1, "deleted_at": "2026-09-29T08:38:00"}, {"id": 2, "chat_id": 7, "date": "2026-09-29T08:34:00", "is_deleted": 1, "deleted_at": "2026-09-30T21:59:00"}, {"id": 3, "chat_id": 7, "date": "2025-12-31T23:00:00", "is_deleted": 1, "deleted_at": "2026-01-02T09:05:00"}, {"id": 4, "chat_id": 7, "date": "2026-09-29T08:34:00", "is_deleted": 1, "deleted_at": null}].map(deletedHeadText), titles: [{"id": 1, "chat_id": 7, "date": "2026-09-29T08:34:00", "is_deleted": 1, "deleted_at": "2026-09-29T08:38:00"}, {"id": 2, "chat_id": 7, "date": "2026-09-29T08:34:00", "is_deleted": 1, "deleted_at": "2026-09-30T21:59:00"}, {"id": 3, "chat_id": 7, "date": "2025-12-31T23:00:00", "is_deleted": 1, "deleted_at": "2026-01-02T09:05:00"}, {"id": 4, "chat_id": 7, "date": "2026-09-29T08:34:00", "is_deleted": 1, "deleted_at": null}].map(deletedNoticedTitle) }"#,
        &[MOMENT.as_str(), FOLD_PRELUDE].concat(),
    );
    assert_eq!(
        out["stamps"],
        json!(["08:38", "Sep 30, 21:59", "Jan 2, 2026, 09:05", ""])
    );
    assert_eq!(
        out["heads"],
        json!([
            "Deleted · 08:38",
            "Deleted · Sep 30, 21:59",
            "Deleted · Jan 2, 2026, 09:05",
            "Deleted"
        ])
    );
    assert_eq!(
        out["titles"][1],
        "Deleted in Telegram. The archive noticed on September 30, 2026 at 21:59. Telegram does not say when a message was deleted."
    );
    assert!(
        out["titles"][3]
            .as_str()
            .unwrap()
            .contains("The archive kept it.")
    );
}

#[test]
fn the_day_follows_the_viewer_timezone() {
    let out = run_setup_helpers(
        &HTML,
        FOLD,
        r#"[deletedStamp({"id": 1, "chat_id": 7, "date": "2026-09-29T08:34:00", "is_deleted": 1, "deleted_at": "2026-09-29T22:30:00"}), (viewerTimezone.value = 'Europe/Madrid', deletedStamp({"id": 1, "chat_id": 7, "date": "2026-09-29T08:34:00", "is_deleted": 1, "deleted_at": "2026-09-29T22:30:00"}))]"#,
        &[MOMENT.as_str(), FOLD_PRELUDE].concat(),
    );
    assert_eq!(out, json!(["22:30", "Sep 30, 00:30"]));
}

#[test]
fn folded_until_opened_and_open_while_the_list_is_filtered() {
    let out = run_setup_helpers(
        &HTML,
        FOLD,
        r#"(() => {
    const msg = {"id": 5, "chat_id": 7, "date": "2026-09-29T08:34:00", "is_deleted": 1, "deleted_at": "2026-09-29T08:38:00"}
    const res = { live: isDeletedFolded({"id": 6, "chat_id": 7, "date": "2026-09-29T08:34:00", "is_deleted": 0, "deleted_at": null}), folded: isDeletedFolded(msg) }
    openDeletedMessages.value = { [deletedKey(msg)]: true }
    res.opened = isDeletedFolded(msg)
    openDeletedMessages.value = {}
    messageSearchQuery.value = 'north'
    chatSearchHits.value = [{ id: 5 }]
    res.searching = isDeletedFolded(msg)
    // The rest of the timeline around the hits keeps its folds.
    chatSearchHits.value = [{ id: 9 }]
    res.searchingNotAHit = isDeletedFolded(msg)
    chatSearchHits.value = []
    messageSearchQuery.value = ''
    deletedOnly.value = true
    res.deletedOnly = isDeletedFolded(msg)
    deletedOnly.value = false
    res.back = isDeletedFolded(msg)
    // The key names the chat too: the same id in another chat is another message.
    openDeletedMessages.value = { '8:5': true }
    res.otherChat = isDeletedFolded(msg)
    return res
})()"#,
        &[MOMENT.as_str(), FOLD_PRELUDE].concat(),
    );
    assert_eq!(
        out,
        json!({"live":false,"folded":true,"opened":false,"searching":false,"searchingNotAHit":true,"deletedOnly":false,"back":true,"otherChat":true})
    );
}

#[test]
fn an_album_folds_only_when_all_of_it_was_deleted() {
    let out = run_setup_helpers(
        &HTML,
        FOLD,
        r#"(() => {
    const partial = [{"id": 1, "chat_id": 7, "date": "2026-09-29T08:34:00", "is_deleted": 1, "deleted_at": "2026-09-29T08:38:00", "raw_data": {"grouped_id": 42}, "media": {"type": "photo"}}, {"id": 2, "chat_id": 7, "date": "2026-09-29T08:34:00", "is_deleted": 0, "deleted_at": null, "raw_data": {"grouped_id": 42}, "media": {"type": "photo"}}], whole = [{"id": 3, "chat_id": 7, "date": "2026-09-29T08:34:00", "is_deleted": 1, "deleted_at": "2026-09-29T08:38:00", "raw_data": {"grouped_id": 42}, "media": {"type": "photo"}}, {"id": 4, "chat_id": 7, "date": "2026-09-29T08:34:00", "is_deleted": 1, "deleted_at": "2026-09-29T08:38:00", "raw_data": {"grouped_id": 42}, "media": {"type": "photo"}}]
    ALBUMS = { 42: partial }
    const p = { marked: isBubbleDeleted(partial[1]), folds: deletedFoldable(partial[1]), head: deletedHeadText(partial[1]) }
    ALBUMS = { 42: whole }
    const w = { folds: deletedFoldable(whole[0]), kind: deletedKindLabel(whole[0]), head: deletedHeadText(whole[0]) }
    return { p, w }
})()"#,
        &[MOMENT.as_str(), FOLD_PRELUDE].concat(),
    );
    assert_eq!(
        out["p"],
        json!({"marked":true,"folds":false,"head":"Picture deleted · 08:38"})
    );
    assert_eq!(
        out["w"],
        json!({"folds":true,"kind":"Deleted album","head":"Deleted · 08:38"})
    );
}

#[test]
fn show_and_hide_keep_the_state_for_the_session() {
    let out = run_setup_program(
        &HTML,
        &[
            FOLD,
            &[
                "const focusDeletedControl = (msg, selector) =>",
                "const openDeletedMessage = (msg) =>",
                "const foldDeletedMessage = (msg) =>",
            ],
        ]
        .concat(),
        &[
            MOMENT.as_str(),
            FOLD_PRELUDE,
            r"
const FOCUSED = []
const messagesContainer = { value: { querySelector: () => ({ querySelector: (sel) => ({ focus: () => FOCUSED.push(sel) }) }) } }
const nextTick = (fn) => { if (fn) fn(); return Promise.resolve() }
",
        ]
        .concat(),
        r#"const msg = {"id": 5, "chat_id": 7, "date": "2026-09-29T08:34:00", "is_deleted": 1, "deleted_at": "2026-09-29T08:38:00"}, other = {"id": 9, "chat_id": 7, "date": "2026-09-29T08:34:00", "is_deleted": 1, "deleted_at": "2026-09-29T08:40:00"}
openDeletedMessage(msg)
openDeletedMessage(other)
const afterShow = [isDeletedFolded(msg), isDeletedFolded(other)]
foldDeletedMessage(msg)
console.log(JSON.stringify({ afterShow, afterHide: [isDeletedFolded(msg), isDeletedFolded(other)], focused: FOCUSED }))"#,
    );
    assert_eq!(out["afterShow"], json!([false, false]));
    assert_eq!(out["afterHide"], json!([true, false]));
    assert_eq!(
        out["focused"],
        json!([".deleted-hide", ".deleted-hide", ".deleted-pill"])
    );
}

#[test]
fn a_folded_target_opens_before_the_outline_and_the_scroll() {
    let out = run_setup_program(
        &HTML,
        &[
            FOLD,
            &["const scrollToMessage = (msgId, instant = false, hold = false) =>"],
        ]
        .concat(),
        &[MOMENT.as_str(), FOLD_PRELUDE, r#"
const ROWS = [{"id": 5, "chat_id": 7, "date": "2026-09-29T08:34:00", "is_deleted": 1, "deleted_at": "2026-09-29T08:38:00"}]
const sortedMessages = { value: ROWS }
const SCROLLED = []
const el = {
    dataset: { msgId: '5' },
    querySelector: () => null,
    scrollIntoView: () => SCROLLED.push(Object.keys(openDeletedMessages.value)),
}
const markJumpTarget = () => SCROLLED.push(['outline', ...Object.keys(openDeletedMessages.value)])
const findMessageElement = () => el
const nextTick = (fn) => Promise.resolve().then(fn)
let viewEpoch = 0
const window = { matchMedia: () => ({ matches: true }) }
"#].concat(),
        r"scrollToMessage(5)
setTimeout(() => console.log(JSON.stringify({ open: Object.keys(openDeletedMessages.value), scrolled: SCROLLED })), 20)",
    );
    assert_eq!(
        out,
        json!({"open":["7:5"],"scrolled":[["outline","7:5"],["7:5"]]})
    );
}

#[test]
fn a_live_target_changes_nothing() {
    let out = run_setup_program(
        &HTML,
        &[
            FOLD,
            &["const scrollToMessage = (msgId, instant = false, hold = false) =>"],
        ]
        .concat(),
        &[
            MOMENT.as_str(),
            &[
                FOLD_PRELUDE,
                r#"
const ROWS = [{"id": 6, "chat_id": 7, "date": "2026-09-29T08:34:00", "is_deleted": 0, "deleted_at": null}]
const sortedMessages = { value: ROWS }
const SCROLLED = []
const el = {
    dataset: { msgId: '6' },
    querySelector: () => null,
    scrollIntoView: () => SCROLLED.push(Object.keys(openDeletedMessages.value)),
}
const markJumpTarget = () => SCROLLED.push(['outline', ...Object.keys(openDeletedMessages.value)])
const findMessageElement = () => el
const nextTick = (fn) => Promise.resolve().then(fn)
let viewEpoch = 0
const window = { matchMedia: () => ({ matches: true }) }
"#,
            ]
            .concat(),
        ]
        .concat(),
        r"scrollToMessage(6)
setTimeout(() => console.log(JSON.stringify({ open: Object.keys(openDeletedMessages.value), scrolled: SCROLLED })), 20)",
    );
    assert_eq!(out, json!({"open":[],"scrolled":[["outline"],[]]}));
}

#[test]
fn an_album_member_opens_the_row_that_draws_the_album() {
    let out = run_setup_program(
        &HTML,
        &[
            FOLD,
            &["const scrollToMessage = (msgId, instant = false, hold = false) =>"],
        ]
        .concat(),
        &[MOMENT.as_str(), FOLD_PRELUDE, r#"
ALBUMS = { 77: [{"id": 11, "chat_id": 7, "date": "2026-09-29T08:34:00", "is_deleted": 1, "deleted_at": "2026-09-29T08:38:00", "raw_data": {"grouped_id": 77}, "media": {"type": "photo"}}, {"id": 12, "chat_id": 7, "date": "2026-09-29T08:34:00", "is_deleted": 1, "deleted_at": "2026-09-29T08:38:00", "raw_data": {"grouped_id": 77}, "media": {"type": "photo"}}] }
const sortedMessages = { value: ALBUMS[77] }
const markJumpTarget = () => {}
const el = { dataset: { msgId: '11' }, querySelector: () => null, scrollIntoView: () => {} }
const findMessageElement = () => el
const nextTick = (fn) => Promise.resolve().then(fn)
let viewEpoch = 0
const window = { matchMedia: () => ({ matches: false }) }
"#].concat(),
        "scrollToMessage(12)\nsetTimeout(() => console.log(JSON.stringify(Object.keys(openDeletedMessages.value))), 20)",
    );
    assert_eq!(out, json!(["7:11"]));
}

#[test]
fn the_list_asks_the_server_for_deletions_only() {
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
    const shape = async (search, deleted) => {
        messageSearchQuery.value = search
        deletedOnly.value = deleted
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
        deleted: await shape('', true),
        narrowed: await shape('north', true),
    }))
})();
",
    );
    assert!(
        !out["plain"]["url"]
            .as_str()
            .unwrap()
            .contains("deleted_only")
    );
    assert_eq!(out["plain"]["contiguous"], true);
    assert!(out["deleted"]["url"].as_str().unwrap().contains("offset=0"));
    assert!(
        out["deleted"]["url"]
            .as_str()
            .unwrap()
            .contains("&deleted_only=true")
    );
    assert!(!out["deleted"]["url"].as_str().unwrap().contains("search="));
    assert_eq!(out["deleted"]["contiguous"], false);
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
            .contains("&deleted_only=true")
    );
}

#[test]
fn open_and_show_in_chat() {
    let out = run_setup_program(
        &HTML,
        &[
            "const openDeletedOnly = async () =>",
            "const showDeletedInChat = async (msg) =>",
        ],
        r"
const chatMenuOpen = { value: true }
const deletedOnly = { value: false }
const editedOnly = { value: true }
const messageSearchQuery = { value: 'north' }
const chatSearchOpen = { value: false }
let messageSearchDebounceTimer = null
const CALLS = []
const closePinnedView = () => CALLS.push('closePinned')
const searchMessages = async () => CALLS.push(`search:${deletedOnly.value}`)
const openChatSearch = async () => { chatSearchOpen.value = true; CALLS.push('openSearch') }
const loadMessagesAroundDate = (id, date, ...rest) => loadMessagesAroundId(id, ...rest);
const loadMessagesAroundId = async (id) => CALLS.push(`jump:${id}:${deletedOnly.value}:${messageSearchQuery.value}`)
",
        r"(async () => {
    await openDeletedOnly()
    const opened = { deletedOnly: deletedOnly.value, editedOnly: editedOnly.value, menu: chatMenuOpen.value, search: chatSearchOpen.value, calls: CALLS.slice() }
    CALLS.length = 0
    await showDeletedInChat({ id: 5 })
    console.log(JSON.stringify({ opened, shown: { deletedOnly: deletedOnly.value, editedOnly: editedOnly.value, search: chatSearchOpen.value, calls: CALLS } }))
})();",
    );
    assert_eq!(
        out["opened"],
        json!({"deletedOnly":true,"editedOnly":false,"menu":false,"search":true,"calls":["closePinned","search:true","openSearch"]})
    );
    assert_eq!(
        out["shown"],
        json!({"deletedOnly":false,"editedOnly":false,"search":false,"calls":["jump:5:false:"]})
    );
}

#[test]
fn the_pill_replaces_the_bubble_and_says_what_and_when() {
    let marker = r#"<button v-if="isDeletedFolded(msg)" type="button""#;
    let pill = cut(&HTML, marker, "</button>");
    let after = after(after(&HTML, marker), "</button>");
    assert!(
        after
            .trim_start()
            .starts_with("<!-- bubble-in / bubble-out")
    );
    assert!(
        after
            .chars()
            .take(400)
            .collect::<String>()
            .contains(r#"<div v-else class="message-bubble""#)
    );
    assert!(pill.contains(r#":class="isOwnMessage(msg) ? 'bubble-out' : 'bubble-in'""#));
    assert!(pill.contains(r#"aria-expanded="false""#));
    assert!(pill.contains(r#"@click.stop="openDeletedMessage(msg)""#));
    assert!(pill.contains(r#":title="deletedNoticedTitle(msg)""#));
    assert!(pill.contains("{{ deletedKindLabel(msg) }}"));
    assert!(pill.contains("{{ deletedStamp(msg) }}"));
    assert!(pill.contains(r#"<span class="deleted-pill-show">{{ t('Show') }}</span>"#));
    assert!(pill.contains(r#"<path d="M3 6h18"/>"#));
}

#[test]
fn the_pill_is_tinted_and_shows_its_focus() {
    let rule = cut(&HTML, "        .deleted-pill {", "}");
    let focus = cut(&HTML, ".deleted-pill:focus-visible {", "}");
    for (side, fill) in [("in", "--tg-other"), ("out", "--tg-own")] {
        let block = cut(&HTML, &format!(".deleted-pill.bubble-{side} {{"), "}");
        contains(
            block,
            &[
                &format!("--tg-bubble-fill: var({fill});"),
                &format!("--tg-deleted-fg: var(--tg-deleted-fg-{side});"),
                &format!("--tg-meta: var(--tg-meta-{side});"),
                &format!("--tg-quote: var(--tg-quote-{side});"),
            ],
        );
    }
    assert!(rule.contains(
        "background-image: linear-gradient(var(--tg-deleted-wash), var(--tg-deleted-wash));"
    ));
    assert!(rule.contains("rgb(var(--tg-deleted-fg) / 0.45)"));
    assert!(focus.contains("outline: 2px solid rgb(var(--tg-focus-pane));"));
}

#[test]
fn the_opened_bubble_carries_its_header_and_hide() {
    let meta = cut(
        &HTML,
        "<!-- Marks first, then the time, in Telegram's order:",
        "</span>\n                                    </div>",
    );
    assert_eq!(
        HTML.matches(r#"<span class="deleted-head" :title="deletedNoticedTitle(msg)">"#)
            .count(),
        2
    );
    assert_eq!(HTML.matches(r#"<button type="button" class="deleted-hide" aria-expanded="true" @click.stop="foldDeletedMessage(msg)">{{ t('Hide') }}</button>"#).count(),2);
    assert!(HTML.contains(r#"<div v-else-if="isBubbleDeleted(msg)" class="deleted-head-row">"#));
    assert_eq!(HTML.matches(r#"<button type="button" class="deleted-hide" @click.stop="showDeletedInChat(msg)">{{ t('Show in chat') }}</button>"#).count(),2);
    assert!(meta.contains("formatTime(msg.date)"));
    assert!(!meta.contains("meta-deleted"));
    assert!(!meta.contains("isBubbleDeleted"));
}

#[test]
fn the_menu_item_shows_the_count_and_hides_at_zero() {
    let menu = cut(
        &HTML,
        r#"<div v-if="!noDownload || chatDeletedCount > 0 || chatEditedCount > 0" class="relative phone-hide">"#,
        "<!-- Info panel toggle",
    );
    let item = cut(
        menu,
        r#"<button v-if="chatDeletedCount !== 0" type="button" @click="openDeletedOnly""#,
        "</button>",
    );
    let header = cut(
        &HTML,
        r#"<div class="flex items-center gap-0.5 min-w-0">"#,
        "<!-- Media Gallery Button -->",
    );
    assert!(item.contains(r#"<span class="flex-1 text-left">{{ t('Deleted messages') }}</span>"#));
    assert!(item.contains(r#"<span v-if="chatDeletedCount" class="info-action-count">{{ formatCount(chatDeletedCount) }}</span>"#));
    before(menu, "openDeletedOnly", "exportChat()");
    assert!(menu.contains(
        r#"<button v-if="!noDownload" type="button" @click="chatMenuOpen = false; exportChat()""#
    ));
    assert!(menu.contains(r#"v-if="transcriptionState.enabled && !noDownload""#));
    assert!(!header.contains("openDeletedOnly"));
    assert!(!header.contains("chatDeletedCount"));
}

#[test]
fn the_count_is_the_chat_figure_when_known() {
    let count = setup_slice(&HTML, "const chatDeletedCount = computed(() =>");
    assert!(count.contains("chatStats.value?.deleted_messages"));
    assert!(count.contains("return count == null ? null : Number(count) || 0"));
}

#[test]
fn the_mode_has_a_visible_way_out() {
    let bar = cut(
        &HTML,
        r#"<div v-if="deletedOnly && !showMediaGallery" class="deleted-filter-bar""#,
        "</div>",
    );
    let close = setup_slice(&HTML, "const closeChatSearch = async () =>");
    for decl in [
        "const selectChat = async (chat, options = {}) =>",
        "const selectTopic = async (",
    ] {
        assert!(
            setup_slice(&HTML, decl).contains("deletedOnly.value = false"),
            "{decl}"
        );
    }
    assert!(bar.contains(r#"aria-pressed="true" @click="closeDeletedOnly""#));
    assert!(bar.contains(r#":aria-label="t('Deleted only. Remove this filter')""#));
    assert!(bar.contains(r#"class="deleted-filter-x""#));
    assert!(close.contains("deletedOnly.value = false"));
    assert!(HTML.contains("'No deleted messages in this chat'"));
}
