// SPDX-License-Identifier: GPL-3.0-or-later
use ta_web_tests::*;

const STALE_PANEL_FETCH_STUB: &str = r"
let statsRequestSeq = 0, pinsRequestSeq = 0;
const selectedPaneTopic = { value: null };
const requests = [];
const fetch = url => new Promise((resolve, reject) => { requests.push({ url, resolve, reject }); });
const respond = (index, payload) => requests[index].resolve({ ok: true, json: async () => payload });
const respondError = (index, status) => requests[index].resolve({ ok: false, status, json: async () => ({}) });
const fail = index => requests[index].reject(new TypeError('network down'));
const flush = () => new Promise(resolve => setImmediate(resolve));
";

const SERVICE_WORKER: &str = "web/static/sw.js";

#[test]
fn chat_search_input_is_debounced_not_fired_per_keystroke() {
    assert!(HTML.contains(r#"@input="onMessageSearchInput""#));
    assert!(!HTML.contains(r#"@input="searchMessages""#));
    let arm = if HTML.contains("const armChatSearch = () =>") {
        extract_const_arrow_function(&HTML, "armChatSearch", false)
    } else {
        ""
    };
    run_node(
        &[
            r#""use strict";
const assert = require('node:assert/strict');

const ref = value => ({ value });
const messageSearchQuery = ref('');
const selectedChat = ref({ id: 42 });
let messageSearchDebounceTimer = null;
// selectChat and every typed character note a view pick.
let viewEpoch = 0;
let jumpPicking = false;
const noteViewPick = () => { viewEpoch++; };
let searchCalls = 0;
const searchMessages = async () => { searchCalls += 1; };
const sleep = ms => new Promise(resolve => setTimeout(resolve, ms));
"#,
            extract_const_arrow_function(&HTML, "viewTicket", false),
            extract_const_arrow_function(&HTML, "onMessageSearchInput", false),
            arm,
            r"
(async () => {
    for (const char of 'birthday22') {
        messageSearchQuery.value += char;
        onMessageSearchInput();
    }
    assert.equal(searchCalls, 0, 'typing must not search before the pause');
    await sleep(450);
    assert.equal(searchCalls, 1, `10 keystrokes issued ${searchCalls} searches`);

    // A chat switch clears the box and rebuilds the pane; the pending timer must
    // not then run the previous chat's query over the new view.
    messageSearchQuery.value = 'holiday';
    onMessageSearchInput();
    noteViewPick();
    selectedChat.value = { id: 99 };
    messageSearchQuery.value = '';
    await sleep(450);
    assert.equal(searchCalls, 1, 'a superseded query ran after the chat changed');
})().catch(error => {
    process.stderr.write(`${error.stack}\n`);
    process.exitCode = 1;
});
",
        ]
        .join("\n"),
        None,
    );
}

#[test]
fn media_gallery_tab_switch_supersedes_the_in_flight_page() {
    run_node(
        &[
            r#""use strict";
const assert = require('node:assert/strict');

const ref = value => ({ value });
const selectedChat = ref({ id: 7, ref: 'ref-chat-7' });
const mediaGalleryTab = ref('photos');
const mediaGalleryItems = ref([]);
const mediaGalleryLoading = ref(false);
const mediaGalleryHasMore = ref(true);
const mediaGalleryCounts = ref({});
let mediaGalleryRequestSeq = 0;
// The follow-up look for a sentinel still in view is not under test here.
let mediaGalleryEmptyPages = 0;
const mediaGalleryError = ref(false);
const galleryShownCount = () => mediaGalleryItems.value.length;
const nextTick = fn => Promise.resolve().then(fn);
const loadMoreMediaIfInView = () => {};
const toasts = [];
const showToast = message => { toasts.push(message); };
const console = { error: () => {} };
const requests = [];
const fetch = async url => {
    let settle;
    const body = new Promise(resolve => { settle = resolve; });
    requests.push({ url, settle });
    return body;
};
"#,
            extract_const_arrow_function(&HTML, "loadMediaGallery", true),
            extract_const_arrow_function(&HTML, "switchMediaTab", false),
            r"
const flush = () => new Promise(resolve => setImmediate(resolve));
const respond = (index, items) => requests[index].settle({
    ok: true,
    json: async () => ({ items, has_more: false }),
});
(async () => {
    loadMediaGallery();
    await flush();
    assert.equal(requests.length, 1);
    assert.ok(requests[0].url.includes('types=photo%2Cvideo%2Canimation'), requests[0].url);

    // Switch tabs while the photos page is still in flight.
    switchMediaTab('files');
    await flush();
    assert.equal(requests.length, 2, 'the new tab never issued its own request');
    assert.ok(requests[1].url.includes('types=document'), requests[1].url);

    // The superseded photos page lands first and must be discarded.
    respond(0, [{ id: 'photo-1', type: 'photo' }]);
    await flush();
    assert.deepEqual(mediaGalleryItems.value, [], 'the old tab painted into the new tab');

    respond(1, [{ id: 'doc-1', type: 'document' }]);
    await flush();
    assert.deepEqual(mediaGalleryItems.value.map(item => item.id), ['doc-1']);
    assert.equal(mediaGalleryTab.value, 'files');
    assert.equal(mediaGalleryLoading.value, false);
})().catch(error => {
    process.stderr.write(`${error.stack}\n`);
    process.exitCode = 1;
});
",
        ]
        .join("\n"),
        None,
    );
}

#[test]
fn media_gallery_response_that_outlived_its_chat_is_discarded() {
    run_node(
        &[
            r#""use strict";
const assert = require('node:assert/strict');

const ref = value => ({ value });
// Chats are URL-addressed by their opaque ref; the id is payload data only.
const selectedChat = ref({ id: 111, ref: 'ref-chat-111' });
const mediaGalleryTab = ref('photos');
const mediaGalleryItems = ref([]);
const mediaGalleryLoading = ref(false);
const mediaGalleryHasMore = ref(true);
const mediaGalleryCounts = ref({});
let mediaGalleryRequestSeq = 0;
// The follow-up look for a sentinel still in view is not under test here.
let mediaGalleryEmptyPages = 0;
const mediaGalleryError = ref(false);
const galleryShownCount = () => mediaGalleryItems.value.length;
const nextTick = fn => Promise.resolve().then(fn);
const loadMoreMediaIfInView = () => {};
const showToast = () => {};
const console = { error: () => {} };
const requests = [];
const fetch = async url => {
    let settle;
    const body = new Promise(resolve => { settle = resolve; });
    requests.push({ url, settle });
    return body;
};
"#,
            extract_const_arrow_function(&HTML, "loadMediaGallery", true),
            r#"
const flush = () => new Promise(resolve => setImmediate(resolve));
(async () => {
    loadMediaGallery();
    await flush();
    assert.ok(requests[0].url.startsWith('/api/chats/ref-chat-111/media?'), requests[0].url);

    selectedChat.value = { id: 222, ref: 'ref-chat-222' };
    requests[0].settle({ ok: true, json: async () => ({ items: [{ id: 'from-111' }], has_more: true }) });
    await flush();
    assert.deepEqual(mediaGalleryItems.value, [], "chat 111's media landed in chat 222");
})().catch(error => {
    process.stderr.write(`${error.stack}\n`);
    process.exitCode = 1;
});
"#,
        ]
        .join("\n"),
        None,
    );
}

#[test]
fn deep_link_without_a_message_loads_the_chat_and_a_failed_jump_falls_back() {
    run_node(
        &[
            r#""use strict";
const assert = require('node:assert/strict');

const ref = value => ({ value });
const chats = ref([{ id: 1, ref: 'plainRef', title: 'plain' }, { id: 2, ref: 'forumRef', title: 'forum', is_forum: true }]);
const opened = [];
const selectChat = async (chat, options = {}) => { opened.push([chat.ref, Boolean(options.skipInitialLoad)]); };
const topicsOpened = [];
const selectTopic = async (chat, topic, options = {}) => { topicsOpened.push([chat.ref, topic.id, Boolean(options.skipInitialLoad)]); };
const messages = ref([]);
const selectedPaneTopic = ref(null);
let jumpResult = true;
const jumps = [];
const loadMessagesAroundId = async id => { jumps.push(id); return jumpResult; };
const GENERAL_TOPIC_ID = 1;
const topics = { value: [{ id: 1, title: 'General' }] };
const nextTick = async () => {};
const toasts = [];
const showToast = message => { toasts.push(message); };
const console = { error: () => {}, log: () => {}, warn: () => {} };
const fetch = async () => ({ ok: true, json: async () => [{id: 99}] });
const startViewJump = () => ({ current: () => true, pick: open => open() });
"#,
            extract_const_arrow_function(&HTML, "resolveChatById", true),
            extract_const_arrow_function(&HTML, "openNotificationTarget", true),
            extract_const_arrow_function(&HTML, "reloadViewAfterFailedJump", true),
            r"
(async () => {
    // No message id: the ordinary entry, which loads the newest page itself.
    assert.equal(await openNotificationTarget('plainRef', null), true);
    assert.deepEqual(opened, [['plainRef', false]]);
    assert.deepEqual(jumps, []);

    // A message id: the window around it is the only load.
    opened.length = 0;
    assert.equal(await openNotificationTarget('plainRef', 4242), true);
    assert.deepEqual(opened, [['plainRef', true]]);
    assert.deepEqual(jumps, [4242]);

    // The jump fails on an empty pane: fall back to the ordinary entry.
    opened.length = 0; jumps.length = 0; jumpResult = false;
    assert.equal(await openNotificationTarget('plainRef', 4243), false);
    assert.deepEqual(opened, [['plainRef', true], ['plainRef', false]]);

    // A stale-view abort is not a failure (undefined, not false): no fallback.
    opened.length = 0; jumpResult = undefined;
    assert.equal(await openNotificationTarget('plainRef', 4244), false);
    assert.deepEqual(opened, [['plainRef', true]]);

    // A forum jump enters its topic without the topic's own load; the fallback re-enters that topic.
    opened.length = 0; topicsOpened.length = 0; jumpResult = false;
    selectedPaneTopic.value = { id: 1, title: 'General' };
    assert.equal(await openNotificationTarget('forumRef', 99), false);
    assert.deepEqual(topicsOpened, [['forumRef', 1, true], ['forumRef', 1, false]]);
    assert.deepEqual(toasts, []);
})().catch(error => {
    process.stderr.write(`${error.stack}\n`);
    process.exitCode = 1;
});
",
        ]
        .join("\n"),
        None,
    );
}

#[test]
fn scroll_to_latest_restarts_the_poll_after_a_jump_only_entry() {
    run_node(
        &[
            r#""use strict";
const assert = require('node:assert/strict');

const ref = value => ({ value });
const showScrollToBottom = ref(true);
const unseenMessageCount = ref(3);
const viewingPinnedWindow = ref(true);
const loading = ref(false);
const messages = ref([{ id: 1 }]);
let chatVersion = 7;
let chatPositionHeld = false;
const calls = [];
const resetMessagePagination = () => { calls.push('reset'); viewingPinnedWindow.value = false; };
const loadMessages = async () => { calls.push('load'); messages.value = [{ id: 2 }]; };
const nextTick = async () => {};
const setupMessagesScrollObserver = () => { calls.push('observer'); };
const startMessageRefresh = () => { calls.push('poll'); };
const scrollToBottom = () => { calls.push('scroll'); };
"#,
            extract_const_arrow_function(&HTML, "scrollToLatest", true),
            r"
(async () => {
    await scrollToLatest();
    assert.deepEqual(calls, ['reset', 'load', 'observer', 'poll', 'scroll']);
    assert.equal(viewingPinnedWindow.value, false);

    // Not pinned: nothing to reload, nothing to re-arm — just scroll.
    calls.length = 0;
    await scrollToLatest();
    assert.deepEqual(calls, ['scroll']);
})().catch(error => {
    process.stderr.write(`${error.stack}\n`);
    process.exitCode = 1;
});
",
        ]
        .join("\n"),
        None,
    );
}

#[test]
fn in_chat_filter_sets_the_mark_intent_before_loading_and_every_view_entry_clears_it() {
    run_node(
        &[
            r#""use strict";
const assert = require('node:assert/strict');

const ref = value => ({ value });
let chatVersion = 0;
const loading = ref(false);
const messages = ref([{ id: 1 }]);
const resetPendingMediaNotice = () => {};
const messageSearchQuery = ref('needle');
const messageSearchTotal = ref(0);
const messageSearchTotalCapped = ref(false);
const messageSearchTotalLoading = ref(false);
const messageSearchCountError = ref(false);
const messageSearchTotalFromHits = ref(false);
const messageSearchIndex = ref(0);
let messageSearchNavSeq = 0;
const chatSearchListOpen = ref(false);
const deletedOnly = ref(true);
const editedOnly = ref(false);
const chatSearchHits = ref([]);
const chatSearchHitsHasMore = ref(false);
const chatSearchTag = ref(null);
const chatSearchTagTab = ref('chat');
const chatSearchHitsLoading = ref(false);
const chatSearchHitsError = ref(false);
let chatSearchHitsSeq = 0;
let chatSearchHitsOffset = 0;
const chatSearchTagTruncated = ref(false);
const messageFilterOn = () => deletedOnly.value || editedOnly.value;
const chatSearchPanelOn = () => !!messageSearchQuery.value || messageFilterOn();
const messageSearchActive = () => !!messageSearchQuery.value.trim();
const loadMessageSearchTotal = async () => {};
// A search is a view pick: it stops a jump still on its way.
let viewPicks = 0;
const noteViewPick = () => { viewPicks++; };
const messageHighlight = ref({ query: 'stale', messageId: 4 });
const selectedMessage = ref({ id: 4 });
const previewFallback = ref({ 4: 'hidden' });
const order = [];
const page = ref(3);
const hasMore = ref(false);
let oldestMessageCursor = 'x';
const hasMoreNewer = ref(true);
const loadingNewer = ref(true);
const newerLoadError = ref('e');
const messagesLoadError = ref(false);
let newestMessageId = 5;
let newestMessageCursor = null;
let newerLoadRequestSeq = 0;
const resetCalendarAvailability = () => {};
const viewingPinnedWindow = ref(true);
const messageWindowIsContiguous = ref(true);
const unseenMessageCount = ref(2);
const loadMessages = async () => { order.push(['load', JSON.stringify(messageHighlight.value)]); };
"#,
            extract_const_arrow_function(&HTML, "resetMessagePagination", false),
            extract_const_arrow_function(&HTML, "resetChatSearchResults", false),
            extract_const_arrow_function(&HTML, "searchFilteredMessages", true),
            r"
(async () => {
    await searchFilteredMessages();
    // The load saw the intent already set for its own query.
    assert.deepEqual(order, [['load', JSON.stringify({ query: 'needle', messageId: null })]]);
    assert.deepEqual(messageHighlight.value, { query: 'needle', messageId: null });

    // Clearing the box clears the intent.
    messageSearchQuery.value = '   ';
    await searchFilteredMessages();
    assert.equal(messageHighlight.value, null);
    assert.equal(viewPicks, 2, 'each filtered search is a view pick');

    // Any view entry drops whatever the previous view emphasised.
    messageHighlight.value = { query: 'needle', messageId: 7 };
    resetMessagePagination();
    assert.equal(messageHighlight.value, null);
})().catch(error => {
    process.stderr.write(`${error.stack}\n`);
    process.exitCode = 1;
});
",
        ]
        .join("\n"),
        None,
    );
}

#[test]
fn notification_deep_link_resolves_a_chat_outside_the_loaded_page() {
    run_node(
        &[
            r#""use strict";
const assert = require('node:assert/strict');

const ref = value => ({ value });
// The sidebar page: 50 non-archived chats, none of them the notification's target.
// Notifications address chats by their opaque ref (chat ids stay out of URLs).
const chats = ref(Array.from({ length: 50 }, (_, index) => ({ id: 1000 + index, ref: `ref${1000 + index}`, title: 'chat' })));
const archived = { id: -1009999, ref: 'archivedTargetRef', title: 'archived chat', is_archived: true };
const opened = [];
const scrolled = [];
const toasts = [];
const selectChat = async chat => { opened.push(chat.id); };
// The shared opener rides the #367-hardened jump now (scrollToMessage was a
// silent no-op outside the rendered window); the non-forum path never touches
// the topic helpers, but the identifiers must exist for the forum branch.
const loadMessagesAroundId = async id => { scrolled.push(id); return true; };
const GENERAL_TOPIC_ID = 1;
const topics = { value: [] };
const selectTopic = async () => {};
const nextTick = async () => {};
const showToast = message => { toasts.push(message); };
const t = (key, params) => key.replace(/\{(\w+)\}/g, (match, name) => params && params[name] != null ? String(params[name]) : match);
const console = { error: () => {}, log: () => {} };
const requested = [];
const fetch = async url => {
    requested.push(url);
    // The ref route answers one chat row, or 404; the list is never paged for a deep link.
    if (url === '/api/chats/archivedTargetRef') return { ok: true, json: async () => archived };
    return { ok: false, status: 404, json: async () => ({ detail: 'Chat not found' }) };
};
const startViewJump = () => ({ current: () => true, pick: open => open() });
"#,
            extract_const_arrow_function(&HTML, "resolveChatById", true),
            extract_const_arrow_function(&HTML, "openNotificationTarget", true),
            r"
(async () => {
    const wasOpened = await openNotificationTarget('archivedTargetRef', 4242);
    assert.equal(wasOpened, true, 'the deep link silently failed');
    assert.deepEqual(opened, [-1009999]);
    assert.deepEqual(scrolled, [4242]);
    assert.deepEqual(toasts, []);
    assert.equal(requested.length, 1, 'no wider lookup was issued');
    // Resolved by ref through the chat route: any entitled chat, archived or
    // thousands of rows down the list, never a paged scan of the sidebar.
    assert.equal(requested[0], '/api/chats/archivedTargetRef');

    // A chat in the loaded page needs no request at all.
    requested.length = 0;
    assert.equal(await openNotificationTarget('ref1003', null), true);
    assert.deepEqual(requested, []);
    assert.deepEqual(scrolled, [4242]);

    // Genuinely unresolvable: say so instead of doing nothing.
    const missing = await openNotificationTarget('noSuchRefAnywhere', 7);
    assert.equal(missing, false);
    assert.equal(toasts.length, 1, 'a failed deep link stayed silent');
    assert.deepEqual(opened, [-1009999, 1003]);
})().catch(error => {
    process.stderr.write(`${error.stack}\n`);
    process.exitCode = 1;
});
",
        ]
        .join("\n"),
        None,
    );
}

#[test]
fn load_topics_clears_stale_rows_and_surfaces_a_failure() {
    run_node(
        &[
            r#""use strict";
const assert = require('node:assert/strict');

const ref = value => ({ value });
const topics = ref([{ id: 77, title: 'chat A topic' }]);
const loadingTopics = ref(false);
const topicsError = ref('');
let topicsRequestSeq = 0;
const console = { error: () => {} };
const fetch = async () => ({ ok: false, status: 503, json: async () => ({}) });
"#,
            extract_const_arrow_function(&HTML, "loadTopics", true),
            r#"
(async () => {
    await loadTopics(-100222);
    assert.deepEqual(topics.value, [], "the previous chat's topics stayed on screen");
    assert.notEqual(topicsError.value, '', 'the failure was swallowed silently');
    assert.equal(loadingTopics.value, false);
})().catch(error => {
    process.stderr.write(`${error.stack}\n`);
    process.exitCode = 1;
});
"#,
        ]
        .join("\n"),
        None,
    );
}

#[test]
fn load_topics_ignores_a_response_that_lost_the_race() {
    run_node(
        &[
            r#""use strict";
const assert = require('node:assert/strict');

const ref = value => ({ value });
const topics = ref([]);
const loadingTopics = ref(false);
const topicsError = ref('');
let topicsRequestSeq = 0;
const console = { error: () => {} };
const pending = [];
const fetch = async url => {
    let settle;
    const body = new Promise(resolve => { settle = resolve; });
    pending.push({ url, settle });
    return body;
};
"#,
            extract_const_arrow_function(&HTML, "loadTopics", true),
            r"
const flush = () => new Promise(resolve => setImmediate(resolve));
const rows = (label) => ({ ok: true, json: async () => ({ topics: [{ id: 1, title: label }] }) });
(async () => {
    loadTopics(-100111);   // chat A, slow
    await flush();
    loadTopics(-100222);   // chat B, fast
    await flush();
    assert.equal(pending.length, 2);

    pending[1].settle(rows('chat B topic'));
    await flush();
    pending[0].settle(rows('chat A topic'));
    await flush();

    assert.deepEqual(topics.value.map(topic => topic.title), ['chat B topic']);
    assert.equal(loadingTopics.value, false, 'the spinner never cleared');
})().catch(error => {
    process.stderr.write(`${error.stack}\n`);
    process.exitCode = 1;
});
",
        ]
        .join("\n"),
        None,
    );
}

#[test]
fn notification_click_during_startup_is_parked_and_replayed_once() {
    run_node(
        &[
            r#""use strict";
const assert = require('node:assert/strict');

let pendingNotificationClick = null;
let notificationClickReady = false;
const opened = [];
const openNotificationTarget = async (chatRef, messageId) => { opened.push([chatRef, messageId]); return true; };
const console = { log: () => {} };
"#,
            extract_const_arrow_function(&HTML, "flushPendingNotificationClick", true),
            extract_const_arrow_function(&HTML, "onServiceWorkerMessage", true),
            r"
(async () => {
    // Before initialization is done: the click is parked, not acted on and not lost.
    // Push payloads carry the chat's opaque ref — never a chat id.
    await onServiceWorkerMessage({ data: { type: 'NOTIFICATION_CLICK', data: { chat_ref: 'parkedRef', message_id: 55 } } });
    assert.deepEqual(opened, [], 'acted on a click before the app could open a chat');

    // Non-clicks and payloads without a chat must not park anything.
    await onServiceWorkerMessage({ data: { type: 'SOMETHING_ELSE' } });
    await onServiceWorkerMessage({ data: { type: 'NOTIFICATION_CLICK', data: {} } });
    await onServiceWorkerMessage({});

    // Initialization finishes: the parked click replays exactly once.
    await flushPendingNotificationClick();
    assert.deepEqual(opened, [['parkedRef', 55]], 'the parked click was dropped');
    await flushPendingNotificationClick();
    assert.deepEqual(opened, [['parkedRef', 55]], 'the parked click replayed twice');

    // From now on clicks are handled directly.
    await onServiceWorkerMessage({ data: { type: 'NOTIFICATION_CLICK', data: { chat_ref: 'directRef' } } });
    assert.deepEqual(opened, [['parkedRef', 55], ['directRef', undefined]]);
})().catch(error => {
    process.stderr.write(`${error.stack}\n`);
    process.exitCode = 1;
});
",
        ]
        .join("\n"),
        None,
    );
}

#[test]
fn floating_day_pill_costs_log_rect_reads_not_one_per_day() {
    run_node(
        &[
            r#""use strict";
const assert = require('node:assert/strict');

const ref = value => ({ value });
const FLOATING_DATE_TRIP_PX = 12;
const FLOATING_DATE_PILL_TOP = 8;
const floatingDateLabel = ref('');
const floatingDateIso = ref(null);
const floatingDateCovered = ref(false);
let rectReads = 0;
let markers = [];
const container = {
    clientHeight: 600,
    getBoundingClientRect: () => ({ top: 0 }),
    querySelectorAll: selector => {
        assert.equal(selector, '.date-separator');
        return markers;
    },
};
const messagesContainer = ref(container);

const DAYS = 400;
// One separator per loaded day, 800px apart. `reversed` is the shipped layout:
// flex-col-reverse puts the newest day (DOM index 0) at the bottom.
const buildMarkers = (scrollOffset, reversed) => {
    const built = [];
    for (let day = 0; day < DAYS; day++) {
        const top = day * 800 - scrollOffset;
        built.push({
            top,
            dataset: { dateLabel: `day-${day}`, dateIso: `2026-01-${day}` },
            getBoundingClientRect() { rectReads += 1; return { top: this.top }; },
        });
    }
    return reversed ? built.reverse() : built;
};

// The behaviour being preserved, written out plainly.
const linearAnswer = () => {
    let best = null;
    let bestTop = -Infinity;
    let firstBelow = null;
    let firstBelowTop = Infinity;
    for (const marker of markers) {
        const top = marker.top;
        if (top <= FLOATING_DATE_TRIP_PX) {
            if (top > bestTop) { bestTop = top; best = marker; }
        } else if (top < firstBelowTop) { firstBelowTop = top; firstBelow = marker; }
    }
    best = best || firstBelow;
    return best ? best.dataset.dateLabel : '';
};
"#,
            extract_const_arrow_function(&HTML, "updateFloatingDate", false),
            r"
let worstReads = 0;
for (const reversed of [true, false]) {
    for (let step = 0; step < 40; step++) {
        const scrollOffset = step * 8000;
        markers = buildMarkers(scrollOffset, reversed);
        const expected = linearAnswer();
        rectReads = 0;
        updateFloatingDate();
        assert.equal(floatingDateLabel.value, expected,
            `wrong day at offset ${scrollOffset} (reversed=${reversed})`);
        worstReads = Math.max(worstReads, rectReads);
    }
}
// A linear scan would read all 400 every frame; a binary search reads ~log2(400).
assert.equal(markers.length, 400);
// One more read per frame decides whether the day's own separator covers the pill.
assert.ok(worstReads <= 21, `read ${worstReads} rects per frame for ${markers.length} separators`);

// Boundaries: an empty list clears the pill, one separator still resolves.
floatingDateLabel.value = 'stale';
markers = [];
updateFloatingDate();
assert.equal(floatingDateLabel.value, '');
// One separator, and it sits below the trip line: the top-of-history branch.
markers = buildMarkers(0, true).slice(0, 1);
updateFloatingDate();
assert.equal(floatingDateLabel.value, 'day-399');

// The pill hides while its own day's separator is on screen at or below the
// pill's slot, and only then: the date is drawn once, never twice. It takes over
// the moment the separator reaches its slot, so a date is always readable.
const coveredAt = top => {
    markers = [{ top, dataset: { dateLabel: 'd', dateIso: 'x' }, getBoundingClientRect() { return { top: this.top }; } }];
    updateFloatingDate();
    return floatingDateCovered.value;
};
assert.equal(coveredAt(10), true, 'separator right under the pill');
assert.equal(coveredAt(8), true, 'separator exactly in the pill slot');
assert.equal(coveredAt(7), false, 'separator passing under the pill');
assert.equal(coveredAt(-20), false, 'separator half under the pill');
assert.equal(coveredAt(-400), false, 'separator scrolled away above');
assert.equal(coveredAt(47), true);
// Below the trip line (the start of history, a short chat) it is still the day
// shown, and its separator is on screen: one date, in its place.
assert.equal(coveredAt(52), true);
assert.equal(coveredAt(400), true);
// Below the pane it is not on screen: the pill names the day.
assert.equal(coveredAt(700), false);
",
        ]
        .join("\n"),
        None,
    );
}

#[test]
fn media_error_handlers_log_the_event_without_the_media_url() {
    run_node(
        &[
            r#""use strict";
const assert = require('node:assert/strict');

const logged = [];
const console = { error: (...args) => { logged.push(args.join(' ')); } };
const flagged = [];
const flagFailedMedia = (row) => { flagged.push(row); };
const msg = { id: 5, chat_id: -1001234567890, media: { type: 'video' } };
const img = { onerror: () => {}, style: {}, onclick: () => {} };
const video = { parentElement: { set innerHTML(value) { throw new Error('wrote innerHTML'); } } };
// The image placeholder reads the palette's neutral colours off <html>.
const document = { documentElement: {} };
const getComputedStyle = () => ({ getPropertyValue: () => ' 55 65 81' });
"#,
            extract_const_arrow_function(&HTML, "handleImageError", false),
            extract_const_arrow_function(&HTML, "handleMediaError", false),
            r"
handleImageError({ target: img }, msg);
handleMediaError({ target: video }, msg);
assert.equal(logged.length, 2);
assert.deepEqual(flagged, [msg, msg]);
for (const line of logged) {
    assert.equal(/\d/.test(line), false, `console line carries an identifier: ${line}`);
    assert.equal(line.includes('/media/'), false, line);
}
",
        ]
        .join("\n"),
        None,
    );
}

#[test]
fn media_error_placeholder_is_rendered_by_vue_not_written_into_the_dom() {
    let handler = extract_const_arrow_function(&HTML, "handleMediaError", false);
    assert!(!without_comments(handler).contains("innerHTML"));
    assert!(handler.contains("flagFailedMedia(msg)"));
    contains(
        &HTML,
        &[
            r#"<template v-for="ph in [mediaPlaceholder(msg)]""#,
            "const missing = !!media.file_path && mediaUnavailable(msg)",
            "const mediaUnavailable = (msg) => !!msg.mediaLoadFailed || msg.media?.downloaded === false",
            "(msg.media?.file_path && !mediaUnavailable(msg) && !isMetadataOnlyMedia(msg)) || isFirstInAlbum(msg, index)",
        ],
    );
    let video = cut(
        &HTML,
        "<!-- Videos - click to open in lightbox -->",
        "<!-- Stickers",
    );
    before(video, r#"<template v-if="!msg.mediaLoadFailed">"#, "<video");
    let image = extract_const_arrow_function(&HTML, "handleImageError", false);
    assert!(image.contains("flagFailedMedia(msg)"));
    assert!(!image.contains("data:image/svg+xml"));
    run_node(
        &[
            r#""use strict";
const assert = require('node:assert/strict');

const console = { error: () => {} };
const flagged = [];
const flagFailedMedia = (row) => { flagged.push(row); };
const msg = { id: 9, chat_id: -100, media: { type: 'video' } };
const parent = { set innerHTML(value) { throw new Error('handleMediaError wrote innerHTML'); } };
"#,
            extract_const_arrow_function(&HTML, "handleMediaError", false),
            r"
handleMediaError({ target: { parentElement: parent } }, msg);
assert.deepEqual(flagged, [msg], 'the row was not flagged, so Vue cannot render the placeholder');
",
        ]
        .join("\n"),
        None,
    );
}

#[test]
fn chat_stats_response_that_outlived_its_chat_is_discarded() {
    run_node(
        &[
            r#""use strict";
const assert = require('node:assert/strict');

const ref = value => ({ value });
// Loaders address and guard by the chat's opaque ref, not its id.
const selectedChat = ref({ ref: 'ref-111' });
const chatStats = ref(null);
// The info panel's "Could not load the archive figures" flag.
const chatStatsFailed = ref(false);
const console = { error: () => {} };
"#,
            STALE_PANEL_FETCH_STUB,
            extract_const_arrow_function(&HTML, "loadChatStats", true),
            r#"
(async () => {
    loadChatStats('ref-111');
    await flush();
    assert.ok(requests[0].url.startsWith('/api/chats/ref-111/stats'), requests[0].url);

    // The user switches chats while chat 111's stats are still in flight
    // (selectChat resets the panel and issues the new chat's request).
    selectedChat.value = { ref: 'ref-222' };
    chatStats.value = null;
    loadChatStats('ref-222');
    await flush();

    respond(1, { message_count: 5 });
    await flush();
    assert.deepEqual(chatStats.value, { message_count: 5 });

    // The superseded response lands last and must be discarded.
    respond(0, { message_count: 999 });
    await flush();
    assert.deepEqual(chatStats.value, { message_count: 5 },
        "chat 111's stats landed in chat 222's header");

    // A stale network error must not blank the header either.
    loadChatStats('ref-222');
    await flush();
    selectedChat.value = { ref: 'ref-333' };
    chatStats.value = null;
    loadChatStats('ref-333');
    await flush();
    respond(3, { message_count: 7 });
    await flush();
    fail(2);
    await flush();
    assert.deepEqual(chatStats.value, { message_count: 7 },
        "chat 222's network error blanked chat 333's header");

    // The CURRENT chat's failure still clears: the guard must not pin stale numbers.
    loadChatStats('ref-333');
    await flush();
    fail(4);
    await flush();
    assert.equal(chatStats.value, null, 'a live network error no longer clears the header');
    assert.equal(chatStatsFailed.value, true, 'the panel says the figures failed, with a retry');

    // A stale HTTP failure must not blank the header either.
    loadChatStats('ref-333');
    await flush();
    selectedChat.value = { ref: 'ref-444' };
    chatStats.value = null;
    loadChatStats('ref-444');
    await flush();
    respond(6, { message_count: 9 });
    await flush();
    respondError(5, 500);
    await flush();
    assert.deepEqual(chatStats.value, { message_count: 9 },
        "chat 333's HTTP failure blanked chat 444's header");

    // A CURRENT chat's non-ok response leaves the header as it was: unlike the
    // pinned banner, loadChatStats has no else-branch write — only a network
    // error clears the header.
    loadChatStats('ref-444');
    await flush();
    respondError(7, 500);
    await flush();
    assert.deepEqual(chatStats.value, { message_count: 9 },
        'a live non-ok response started clearing the header');
})().catch(error => {
    process.stderr.write(`${error.stack}\n`);
    process.exitCode = 1;
});
"#,
        ]
        .join("\n"),
        None,
    );
}

#[test]
fn pinned_messages_response_that_outlived_its_chat_is_discarded() {
    run_node(
        &[
            r#""use strict";
const assert = require('node:assert/strict');

const ref = value => ({ value });
// Loaders address and guard by the chat's opaque ref, not its id.
const selectedChat = ref({ ref: 'ref-111' });
const pinnedMessages = ref([]);
const currentPinnedIndex = ref(0);
const console = { error: () => {} };
"#,
            STALE_PANEL_FETCH_STUB,
            &pin_functions(&HTML),
            r#"
(async () => {
    loadPinnedMessages('ref-111');
    await flush();
    assert.ok(requests[0].url.startsWith('/api/chats/ref-111/pinned'), requests[0].url);

    // Chat switch while 111's request is in flight (selectChat's resets).
    selectedChat.value = { ref: 'ref-222' };
    pinnedMessages.value = [];
    currentPinnedIndex.value = 0;
    loadPinnedMessages('ref-222');
    await flush();

    respond(1, [{ id: 'pin-222-newest' }, { id: 'pin-222-older' }]);
    await flush();
    assert.deepEqual(pinnedMessages.value.map(pin => pin.id), ['pin-222-newest', 'pin-222-older']);
    currentPinnedIndex.value = 1;   // the user cycled the banner

    // The superseded 111 response lands last and must be discarded entirely.
    respond(0, [{ id: 'pin-111' }]);
    await flush();
    assert.deepEqual(pinnedMessages.value.map(pin => pin.id), ['pin-222-newest', 'pin-222-older'],
        "chat 111's pinned messages landed in chat 222");
    assert.equal(currentPinnedIndex.value, 1, 'a stale response reset the banner cycle');

    // A stale HTTP failure must not wipe the current chat's banner.
    loadPinnedMessages('ref-222');
    await flush();
    selectedChat.value = { ref: 'ref-333' };
    pinnedMessages.value = [];
    currentPinnedIndex.value = 0;
    loadPinnedMessages('ref-333');
    await flush();
    respond(3, [{ id: 'pin-333' }]);
    await flush();
    respondError(2, 500);
    await flush();
    assert.deepEqual(pinnedMessages.value.map(pin => pin.id), ['pin-333'],
        "chat 222's failed request wiped chat 333's banner");

    // A stale network error must not wipe it either.
    loadPinnedMessages('ref-333');
    await flush();
    selectedChat.value = { ref: 'ref-444' };
    pinnedMessages.value = [];
    loadPinnedMessages('ref-444');
    await flush();
    respond(5, [{ id: 'pin-444' }]);
    await flush();
    fail(4);
    await flush();
    assert.deepEqual(pinnedMessages.value.map(pin => pin.id), ['pin-444'],
        "chat 333's network error wiped chat 444's banner");

    // The CURRENT chat's failures still clear: the guard must not pin a stale banner.
    loadPinnedMessages('ref-444');
    await flush();
    respondError(6, 500);
    await flush();
    assert.deepEqual(pinnedMessages.value, [], 'a live failed reload no longer clears the banner');

    pinnedMessages.value = [{ id: 'left-behind' }];
    loadPinnedMessages('ref-444');
    await flush();
    fail(7);
    await flush();
    assert.deepEqual(pinnedMessages.value, [], 'a live network error no longer clears the banner');
})().catch(error => {
    process.stderr.write(`${error.stack}\n`);
    process.exitCode = 1;
});
"#,
        ]
        .join("\n"),
        None,
    );
}

#[test]
fn interpolated_fetch_paths_encode_their_segments() {
    run_node(
        &[
            r#""use strict";
const assert = require('node:assert/strict');

const ref = value => ({ value });
const selectedChat = ref({ id: 111, ref: '../admin' });
const messageVersionsByMessage = ref({});
const messageVersionsErrors = ref({});
const messageVersionsRequestSeq = ref({});
const messageVersionsLoading = ref({});
const isAuthenticated = ref(true);
const console = { error: () => {} };
const urls = [];
const fetch = async (url) => { urls.push(url); return { ok: false, status: 500, json: async () => ({}) }; };
const messageVersionsKey = msg => String(msg.id);
const setMessageVersionsRecord = (store, key, value) => { store.value = { ...store.value, [key]: value }; };
const clearMessageVersionsRecord = (store, key) => { const next = { ...store.value }; delete next[key]; store.value = next; };
"#,
            extract_const_arrow_function(&HTML, "loadMessageVersions", true),
            r"
(async () => {
    await loadMessageVersions({ id: 7 });
    assert.equal(urls.length, 1, 'expected exactly one request');
    assert.ok(urls[0].includes('..%2Fadmin'), `separator not encoded: ${urls[0]}`);
    assert.ok(!/\/\.\.\//.test(urls[0]), `raw dot-dot segment survived: ${urls[0]}`);
})().catch(error => {
    process.stderr.write(`${error.stack}\n`);
    process.exitCode = 1;
});
",
        ]
        .join("\n"),
        None,
    );
}

#[test]
fn logout_drops_this_browsers_push_channel_before_the_session_dies() {
    run_node(
        &[
            r#""use strict";
const assert = require('node:assert/strict');

const ref = value => ({ value });
const isAuthenticated = ref(true);
const userRole = ref('viewer');
const currentUsername = ref('someone');
const showAdminPanel = ref(true);
const calls = [];
const store = { push_enabled: 'true' };
const localStorage = {
    getItem: key => (key in store ? store[key] : null),
    setItem: (key, value) => { store[key] = String(value); },
    removeItem: key => { delete store[key]; },
};
const unsubscribeFromPush = async () => { calls.push('unsubscribeFromPush'); };
const fetch = async (url) => { calls.push(`fetch:${url}`); return { ok: true }; };
const noteViewPick = () => {};
const forgetChatPositions = () => {};
let signingOut = false;
"#,
            extract_const_arrow_function(&HTML, "performLogout", true),
            r"
(async () => {
    await performLogout();

    const unsubscribedAt = calls.indexOf('unsubscribeFromPush');
    const loggedOutAt = calls.indexOf('fetch:/api/logout');
    assert.ok(unsubscribedAt >= 0, 'logout never unsubscribed this browser from push');
    assert.ok(loggedOutAt >= 0, 'logout no longer posts /api/logout');
    assert.ok(unsubscribedAt < loggedOutAt,
        'the push unsubscribe ran after the cookie was gone, so it could only 401');
    assert.equal(store.push_enabled, undefined,
        'push_enabled survived logout, so the next load re-subscribes this browser');
    assert.equal(isAuthenticated.value, false, 'logout no longer clears the session state');
})().catch(error => {
    process.stderr.write(`${error.stack}\n`);
    process.exitCode = 1;
});
",
        ]
        .join("\n"),
        None,
    );
}

#[test]
fn escape_in_admin_settings_clears_a_filter_and_keeps_a_form() {
    run_node(
        &[
            r#""use strict";
const assert = require('node:assert/strict');

const ref = value => ({ value });
class Element { constructor(inForm) { this.inForm = inForm; } closest(sel) { return sel === '.admin-form' && this.inForm ? {} : null; } }
class HTMLInputElement extends Element { constructor(type, value, inForm) { super(inForm); this.type = type; this.value = value; } }
const document = { querySelector: () => null };
const showAdminPanel = ref(true);
const confirmState = ref(null);
const adminChatFilter = ref('hik');
const cycleTabWithin = () => {};
const escape = target => ({ key: 'Escape', target, defaultPrevented: false, preventDefault() { this.defaultPrevented = true; } });
"#,
            extract_const_arrow_function(&HTML, "handleAdminKeydown", false),
            r"
handleAdminKeydown(escape(new HTMLInputElement('search', 'hik', true)));
assert.equal(adminChatFilter.value, '', 'Escape in a filled filter clears it');
assert.equal(showAdminPanel.value, true, 'and keeps the dialog');

handleAdminKeydown(escape(new HTMLInputElement('search', '', true)));
assert.equal(showAdminPanel.value, true, 'a half-built form survives Escape');

handleAdminKeydown(escape(new HTMLInputElement('password', 'pw1', true)));
assert.equal(showAdminPanel.value, true, 'a typed password survives Escape');

confirmState.value = { title: 'Delete?' };
handleAdminKeydown(escape(new Element(false)));
assert.equal(showAdminPanel.value, true, 'the confirm dialog on top owns Escape');
confirmState.value = null;

handleAdminKeydown(escape(new Element(false)));
assert.equal(showAdminPanel.value, false, 'Escape outside a form closes the dialog');
",
        ]
        .join("\n"),
        None,
    );
}

#[test]
fn search_marks_never_mutate_the_vue_managed_container() {
    let body = extract_const_arrow_function(&HTML, "applyMessageHighlight", false);
    excludes(
        body,
        &["container.normalize()", "container.querySelectorAll('mark"],
    );
    contains(
        body,
        &[
            "block.normalize()",
            "container.querySelectorAll('.message-text, .transcript-text')",
        ],
    );
    let marker = extract_const_arrow_function(&HTML, "markMatchesIn", false);
    assert!(marker.contains("textNode.replaceWith(fragment)"));
    assert!(!marker.contains("normalize"));
}

#[test]
fn notification_click_listener_is_not_gated_on_an_active_controller() {
    assert!(
        !HTML.contains("if ('serviceWorker' in navigator && navigator.serviceWorker.controller) {")
    );
    let listener = without_comments(cut(
        &HTML,
        "// Listen for notification clicks when app is already open",
        "finishInitialization()",
    ));
    contains(
        &listener,
        &[
            "if ('serviceWorker' in navigator) {",
            "await openNotificationTarget(chat_ref, message_id)",
        ],
    );
    assert!(!listener.contains("navigator.serviceWorker.controller"));
}

fn service_worker_click_script(body: &str) -> String {
    let path = repo_root().join(SERVICE_WORKER);
    let path = path
        .to_str()
        .unwrap()
        .replace('\\', "\\\\")
        .replace('\'', "\\'");
    [
        "\"use strict\";",
        "const assert = require('node:assert/strict');",
        "const fs = require('node:fs');",
        "const vm = require('node:vm');",
        &format!("const SW_PATH = '{path}';"),
        r"
const handlers = {};
const calls = [];
let windowClients = [];
globalThis.self = {
    addEventListener: (type, handler) => { handlers[type] = handler; },
    location: { origin: 'https://archive.example' },
    skipWaiting: () => {},
    clients: { claim: () => {} },
    registration: { showNotification: async () => {} },
};
globalThis.clients = {
    matchAll: async () => windowClients,
    openWindow: async url => { calls.push(['openWindow', url]); return {}; },
};
globalThis.caches = { keys: async () => [], delete: async () => {} };
const originalConsole = console;
globalThis.console = { log: () => {}, warn: () => {}, error: () => {} };
vm.runInThisContext(fs.readFileSync(SW_PATH, 'utf8'), { filename: 'sw.js' });

const appTab = () => ({
    url: 'https://archive.example/',
    focus: async function () { calls.push(['focus']); return this; },
    postMessage: message => { calls.push(['postMessage', message.type, message.data]); },
    navigate: async url => { calls.push(['navigate', url]); return {}; },
});
const click = async (data) => {
    calls.length = 0;
    const waited = [];
    await handlers.notificationclick({
        notification: { data, close: () => {} },
        waitUntil: promise => { waited.push(promise); },
    });
    await Promise.all(waited);
};
",
        body,
    ]
    .join("\n")
}

#[test]
fn notification_click_talks_to_an_open_tab_instead_of_reloading_it() {
    run_node(
        &service_worker_click_script(
            r"
(async () => {
    windowClients = [appTab()];
    await click({ chat_id: -100123, message_id: 55, url: '/?chat=-100123&msg=55' });

    const kinds = calls.map(entry => entry[0]);
    assert.ok(kinds.includes('focus'), 'the open tab was not focused');
    assert.ok(kinds.includes('postMessage'), 'the in-place path is still unreachable');
    assert.equal(kinds.includes('navigate'), false, 'the click still hard-reloads the app');
    assert.equal(kinds.includes('openWindow'), false);
    const message = calls.find(entry => entry[0] === 'postMessage');
    assert.equal(message[1], 'NOTIFICATION_CLICK');
    assert.deepEqual(message[2], { chat_id: -100123, message_id: 55, url: '/?chat=-100123&msg=55' });
})().catch(error => {
    originalConsole.error(error.stack);
    process.exitCode = 1;
});
",
        ),
        None,
    );
}

#[test]
fn notification_click_opens_an_absolute_url_when_no_tab_is_open() {
    run_node(
        &service_worker_click_script(
            r"
(async () => {
    windowClients = [];
    await click({ chat_id: -100123, url: '/?chat=-100123' });
    assert.deepEqual(calls, [['openWindow', 'https://archive.example/?chat=-100123']]);

    // A window belonging to some other origin is not ours to focus or message.
    windowClients = [{ url: 'https://elsewhere.example/', focus: async () => {}, postMessage: () => {
        throw new Error('messaged a cross-origin client');
    } }];
    await click({ url: '/' });
    assert.deepEqual(calls, [['openWindow', 'https://archive.example/']]);
})().catch(error => {
    originalConsole.error(error.stack);
    process.exitCode = 1;
});
",
        ),
        None,
    );
}

#[test]
fn notification_click_opens_a_window_when_no_tab_is_focusable() {
    run_node(
        &service_worker_click_script(
            r"
(async () => {
    windowClients = [{
        url: 'https://archive.example/',
        postMessage: () => { calls.push(['postMessage']); },
    }];
    await click({ chat_id: -100123, message_id: 55, url: '/?chat=-100123&msg=55' });
    assert.deepEqual(calls, [['openWindow', 'https://archive.example/?chat=-100123&msg=55']],
        'an unfocusable tab still swallowed the click');
})().catch(error => {
    originalConsole.error(error.stack);
    process.exitCode = 1;
});
",
        ),
        None,
    );
}

#[test]
fn notification_click_focus_failure_still_lands_the_click() {
    run_node(
        &service_worker_click_script(
            r"
(async () => {
    windowClients = [{
        url: 'https://archive.example/',
        focus: async () => { throw new Error('focus rejected'); },
        postMessage: () => { calls.push(['postMessage']); },
    }];
    await click({ chat_id: -100123, url: '/?chat=-100123' });   // resolves, or this test throws
    assert.deepEqual(calls, [['openWindow', 'https://archive.example/?chat=-100123']],
        'a refused focus() left the click a silent no-op');
})().catch(error => {
    originalConsole.error(error.stack);
    process.exitCode = 1;
});
",
        ),
        None,
    );
}

#[test]
fn notification_click_selects_tabs_on_focus_not_postmessage() {
    let source = without_comments(&read(SERVICE_WORKER));
    excludes(
        &source,
        &["'postMessage' in client", r#""postMessage" in client"#],
    );
    let handler = after(&source, "'notificationclick'");
    assert!(handler.contains("'focus' in client"));
    assert!(handler.matches("clients.openWindow(targetUrl)").count() >= 2);
}

#[test]
fn notification_click_listener_attaches_before_initialization_awaits() {
    let mounted = after(&HTML, "onMounted(async () => {");
    let first = "await fetch('/api/auth/check'";
    before(
        mounted,
        "navigator.serviceWorker.addEventListener('message'",
        first,
    );
    before(mounted, "navigator.serviceWorker.startMessages?.()", first);
}

fn check_console(forbidden: &[&str]) {
    let calls = re(r"\bconsole\.(log|warn|error|info|debug)\(");
    for path in [INDEX_HTML, SERVICE_WORKER] {
        let source = read(path);
        assert!(calls.is_match(&source), "{path}");
        for line in source.lines().filter(|line| calls.is_match(line)) {
            excludes(line, forbidden);
        }
    }
}

#[test]
fn no_identifiers_are_written_to_the_browser_console() {
    check_console(&[
        "chat_id",
        "chatId",
        "message_id",
        "messageId",
        "msgId",
        "topic_id",
        "topicId",
        "getMediaUrl",
    ]);
    excludes(
        &HTML,
        &[
            "console.error('Failed to load image:', getMediaUrl(msg))",
            "console.error('Failed to load media:', getMediaUrl(msg))",
            "console.log('[WS] Subscribed to chat:', data.chat_id)",
            "console.warn('[WS] Subscription denied for chat:', data.chat_id)",
        ],
    );
}

#[test]
fn console_never_carries_a_whole_message_payload() {
    check_console(&["event.data"]);
}

fn run_pins(body: &str) {
    run_node(
        &[
            r#"
"use strict";
const assert = require('node:assert/strict');
const ref = value => ({ value });
const selectedChat = ref({ ref: 'a' });
const messages = ref([]);
const pinnedMessages = ref([]);
const currentPinnedIndex = ref(0);
const pinnedMessage = { get value() { return pinnedMessages.value[currentPinnedIndex.value] || null; } };
const showPinnedOnly = ref(false);
const console = { error() {}, log() {} };
let resubscribedRef = null;
const pins = (...ids) => ids.map(id => ({ id }));
const shown = () => pinnedMessages.value.map(pin => pin.id);
const remove = (id, mode = 'hard', chat = 'a') => handleWebSocketMessage(
    { type: 'delete', chat_ref: chat, message_id: id, deletion_mode: mode, deleted_at: '2026-10-01T10:00:00' });
// Where a click leads: a loaded row scrolls, another one loads its window.
const scrolled = [], windows = [];
const scrollToMessage = id => { scrolled.push(id); };
const loadMessagesAroundId = async id => { windows.push(id); };
const findMessageElement = id => messages.value.some(m => m.id === id) ? {} : null;
"#,
            STALE_PANEL_FETCH_STUB,
            &pin_functions(&HTML),
            extract_const_arrow_function(&HTML, "handleWebSocketMessage", false),
            extract_const_arrow_function(&HTML, "jumpToReply", true),
            extract_const_arrow_function(&HTML, "handlePinnedClick", false),
            "(async () => {",
            body,
            "process.stdout.write('DONE');",
            "})().catch(e => { process.stderr.write(e.stack); process.exit(1); });",
        ]
        .join("\n"),
        Some("DONE"),
    );
}

#[test]
fn the_banner_opens_a_pin_outside_the_loaded_rows() {
    run_pins(concat!(
        r"
    messages.value = pins(90, 89);
    pinnedMessages.value = pins(20, 10);
    // Two quick clicks ask for two different pins, in the banner's order.
    handlePinnedClick();
    handlePinnedClick();
    await flush();
    assert.deepEqual(windows, [20, 10]);
    assert.equal(currentPinnedIndex.value, 0, 'the banner went round');
    assert.deepEqual(scrolled, []);
",
        "    "
    ));
}

#[test]
fn the_banner_scrolls_to_a_loaded_pin_and_the_pinned_list_never_leaves() {
    run_pins(concat!(
        r#"
    messages.value = pins(90, 89);
    pinnedMessages.value = pins(89, 10);
    handlePinnedClick();
    await flush();
    assert.deepEqual([scrolled, windows, currentPinnedIndex.value], [[89], [], 1]);
    // In the "Pinned messages" list the rows on screen are the pins themselves.
    showPinnedOnly.value = true;
    handlePinnedClick();
    await flush();
    assert.deepEqual([scrolled, windows, currentPinnedIndex.value], [[89, 10], [], 1]);
"#,
        "    "
    ));
}

#[test]
fn a_hard_deleted_pin_leaves_the_banner_on_the_pin_it_shows() {
    run_pins(concat!(
        r#"
    // No pin is among the loaded rows.
    messages.value = pins(90);
    // [current index, deleted pin, pins left, pin shown after it]
    for (const [at, gone, left, now] of [
        [2, 50, [40, 30, 20], 30],
        [2, 20, [50, 40, 30], 30],
        [2, 30, [50, 40, 20], 20],
        [3, 20, [50, 40, 30], 30],
    ]) {
        pinnedMessages.value = pins(50, 40, 30, 20);
        currentPinnedIndex.value = at;
        remove(gone, 'hard', 'b');
        assert.equal(shown().length, 4, "another chat's deletion");
        remove(gone);
        assert.deepEqual([shown(), pinnedMessage.value.id], [left, now], `at ${at}, without ${gone}`);
    }
    pinnedMessages.value = pins(50);
    currentPinnedIndex.value = 0;
    remove(50);
    assert.deepEqual([shown(), currentPinnedIndex.value], [[], 0]);
    remove(90);
    assert.deepEqual(messages.value, [], 'a loaded row still goes');
"#,
        "    "
    ));
}

#[test]
fn a_soft_deleted_pin_stays_and_is_marked() {
    run_pins(concat!(
        r"
    pinnedMessages.value = pins(50, 40);
    currentPinnedIndex.value = 1;
    remove(50, 'soft');
    assert.deepEqual(pinnedMessages.value, [{ id: 50, is_deleted: 1, deleted_at: '2026-10-01T10:00:00' }, { id: 40 }]);
    assert.equal(currentPinnedIndex.value, 1);
",
        "    "
    ));
}

#[test]
fn a_deletion_during_a_pins_request_applies_to_its_answer() {
    run_pins(concat!(
        r"
    const loading = loadPinnedMessages('a');
    remove(50);
    remove(40, 'soft');
    respond(0, pins(50, 40, 30));
    await loading;
    assert.deepEqual(shown(), [40, 30]);
    assert.equal(pinnedMessages.value[0].is_deleted, 1);
    assert.equal(requests.length, 1, 'a deletion sends no request of its own');
    // A later answer is newer than those deletions: the message may be back.
    const again = loadPinnedMessages('a');
    respond(1, pins(50, 40, 30));
    await again;
    assert.deepEqual(pinnedMessages.value, pins(50, 40, 30));
",
        "    "
    ));
}

#[test]
fn the_pins_of_a_chat_stay_out_of_its_topics() {
    run_pins(concat!(
        r#"
    const pin = { type: 'pin', chat_ref: 'a' };
    // "all" is the pane of every topic. It shows no pins either.
    for (const id of [7, 'all']) {
        selectedPaneTopic.value = { id };
        handleWebSocketMessage(pin);
        await flush();
        assert.equal(requests.length, 0, `a pin event in topic ${id} asked for the pins`);
    }
    selectedPaneTopic.value = null;
    handleWebSocketMessage(pin);
    respond(0, pins(50));
    await flush();
    assert.deepEqual(shown(), [50], 'the ordinary chat still loads');
    // selectTopic empties the banner while a request is under way.
    handleWebSocketMessage(pin);
    selectedPaneTopic.value = { id: 7 };
    pinnedMessages.value = [];
    respond(1, pins(60, 50));
    await flush();
    assert.deepEqual(shown(), [], 'a late answer reached the topic');
"#,
        "    "
    ));
}

#[test]
fn only_a_pending_pins_request_retains_deletions() {
    run_pins(concat!(
        r"
    const older = loadPinnedMessages('a');
    const newer = loadPinnedMessages('a');
    respond(0, pins(50));
    await older;
    remove(50);
    respond(1, pins(50, 40));
    await newer;
    assert.deepEqual(shown(), [40]);
    remove(40);
    assert.deepEqual(shown(), []);
    assert.equal(pinDeletions?.size ?? 0, 0, 'completed request retained deletions');
    const failed = loadPinnedMessages('a');
    remove(30);
    requests[2].reject(new Error('offline'));
    await failed;
    assert.equal(pinDeletions?.size ?? 0, 0, 'failed request retained deletions');
",
        "    "
    ));
}

#[test]
fn every_chat_scoped_url_interpolation_is_encoded() {
    let mut paths = HTML.split("/api/chats/${").skip(1).peekable();
    assert!(paths.peek().is_some());
    for path in paths {
        assert!(path.starts_with("encodeURIComponent("));
    }
}

#[test]
fn admin_settings_takes_focus_and_gives_it_back() {
    let dialog = cut(&HTML, r#"aria-labelledby="admin-title""#, "<!-- Tabs -->");
    assert!(dialog.contains(r#"id="admin-title" ref="adminHeading" tabindex="-1""#));
    assert!(!cut(&HTML, r#"<div v-if="showAdminPanel""#, ">").contains("@keydown.escape"));
    let watcher = cut(
        &HTML,
        "watch(showAdminPanel, (open) => {",
        "\n                })\n",
    );
    contains(
        watcher,
        &[
            "document.addEventListener('keydown', handleAdminKeydown)",
            "nextTick(() => adminHeading.value?.focus())",
            "document.removeEventListener('keydown', handleAdminKeydown)",
            "else mainMenuButton.value?.focus()",
        ],
    );
    assert!(HTML.contains("                    adminHeading,\n"));
}

#[test]
fn enter_in_a_chat_filter_never_submits_the_admin_form() {
    let filters = matches(r#"(<input v-model="adminChatFilter"[^>]*>)"#, &HTML);
    assert_eq!(filters.len(), 2);
    for field in filters {
        assert!(field.contains("@keydown.enter.prevent"));
    }
}

#[test]
fn the_changes_feed_does_not_crawl_for_a_filter_that_shows_nothing() {
    contains(
        &HTML,
        &[
            r#"<div v-if="changesNextBefore && changesAnyKind" ref="changesSentinel""#,
            "const CHANGES_EMPTY_AUTO_PAGES = 3",
            r#"@click="loadMoreChangesByHand""#,
        ],
    );
    assert!(
        cut(
            &HTML,
            "const loadMoreChangesIfInView = () => {",
            "\n                }\n"
        )
        .contains("if (!changesAnyKind.value || changesAutoPaused.value) return")
    );
}

#[test]
fn the_gallery_keeps_a_way_to_load_more_on_screen() {
    let sentinel = cut(&HTML, r#"ref="mediaGallerySentinel""#, "</div>");
    contains(
        sentinel,
        &[
            ">{{ t('Load more') }}</button>",
            "{{ t('Could not load more. Retry') }}",
        ],
    );
    assert!(
        cut(
            &HTML,
            "const loadMediaGallery = async",
            "const loadMediaCounts"
        )
        .contains("nextTick(loadMoreMediaIfInView)")
    );
}

#[test]
fn i18n_stubs_keep_strict_mode() {
    for script in [
        "\"use strict\";\nx = t(\"a\")",
        "\n  \"use strict\";\nx = t(\"a\")",
        "'use strict'\nx = t('a')",
    ] {
        let out = with_i18n_stubs(script);
        let out = out.trim_start();
        assert!(out.starts_with("'use strict'") || out.starts_with("\"use strict\""));
        assert!(out.contains("const t = "));
    }
    assert!(with_i18n_stubs("x = t('a')").starts_with("const t = "));
    let local = "const t = (k) => k; t('a')";
    assert_eq!(with_i18n_stubs(local), local);
}

fn check_newer_panel_request_wins(loader: &str, field: &str, source: &str) {
    run_node(
        &[
            STALE_PANEL_FETCH_STUB,
            r"
const assert = require('node:assert/strict');
const selectedChat = {value: {ref: 'a'}};
const chatStats = {}, chatStatsFailed = {}, pinnedMessages = {}, currentPinnedIndex = {};
const console = {error() {}};
",
            source,
            &r"
(async () => {
    for (const stale of [i => respond(i, ['old']), i => respondError(i, 503), fail]) {
        const i = requests.length;
        const first = __LOADER__('a');
        selectedChat.value = {ref: 'b'};
        selectedChat.value = {ref: 'a'};
        const latest = __LOADER__('a');
        respond(i + 1, ['new']);
        await latest;
        stale(i);
        await first;
        assert.deepEqual(__FIELD__.value, ['new']);
        assert.ok(!chatStatsFailed.value);
    }
    process.stdout.write('all stale answers checked');
})().catch(e => { process.stderr.write(e.stack); process.exit(1); });
"
            .replace("__LOADER__", loader)
            .replace("__FIELD__", field),
        ]
        .concat(),
        Some("all stale answers checked"),
    );
}

fn newer_panel_request_wins_even_after_reopening_the_same_chat(loader: &str, field: &str) {
    let source = if loader == "loadPinnedMessages" {
        pin_functions(&HTML)
    } else {
        extract_const_arrow_function(&HTML, loader, true).to_owned()
    };
    check_newer_panel_request_wins(loader, field, &source);
}

cases!(
    newer_panel_request_wins_even_after_reopening_the_same_chat,
    stats("loadChatStats", "chatStats"),
    pins("loadPinnedMessages", "pinnedMessages")
);

fn a_panel_loader_that_never_answers_fails_its_test(loader: &str, field: &str) {
    let stalled = format!(
        "const {loader} = async ref => {{ await fetch(ref); await new Promise(() => {{}}); }};"
    );
    let error =
        std::panic::catch_unwind(|| check_newer_panel_request_wins(loader, field, &stalled))
            .expect_err("a stalled loader must fail");
    assert!(
        error
            .downcast_ref::<String>()
            .unwrap()
            .contains("node did not reach \"all stale answers checked\"")
    );
}

cases!(
    a_panel_loader_that_never_answers_fails_its_test,
    stats("loadChatStats", "chatStats"),
    pins("loadPinnedMessages", "pinnedMessages")
);

#[test]
fn fullscreen_video_keeps_arrow_keys_and_swipes() {
    run_lightbox(concat!(
        r"
        press('f');
        for (const key of ['ArrowLeft', 'ArrowRight']) assert.equal(press(key, video).prevented, false);
        swipe(-150, 0, video); swipe(150, 0, video);
        assert.deepEqual(steps, []);
        press('f');
        press('ArrowLeft'); swipe(-150, 0);
        assert.deepEqual(steps, ['prev', 'next']);
",
        "    "
    ));
}
