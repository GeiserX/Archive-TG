// SPDX-License-Identifier: GPL-3.0-or-later
use ta_web_tests::*;

const REORDERED_CHAT: &str = r"
const ref = value => ({ value });
const moment = { utc: value => {
    const time = Date.parse(`${value}Z`);
    return { isValid: () => Number.isFinite(time), valueOf: () => time };
} };
const messageSortTime = msg => Date.parse(`${msg.date}Z`);
const viewerFilterParams = () => '';
const syncPendingMediaNotice = () => {};
const activeTopicId = () => null;
const nextTick = async () => {};
const startMessageRefresh = () => {};
const selectedChat = ref({ id: 77, ref: 'opaque-cal-a' });
const isAuthenticated = ref(true);
const console = { error: () => {}, warn: () => {} };
let chatVersion = 4;

// 121 messages, one per second. The later a message, the lower its id.
const archive = Array.from({ length: 121 }, (_, index) => ({
    id: 300 - index,
    date: new Date(Date.UTC(2024, 0, 1, 0, 0, index)).toISOString().slice(0, 19),
}));
const requestedUrls = [];
// The server's rule: order by date, then id, and answer newest first.
const fetch = async url => {
    requestedUrls.push(url);
    const query = new URL(url, 'http://viewer').searchParams;
    const forward = query.has('after_date');
    const date = query.get(forward ? 'after_date' : 'before_date');
    const id = Number(query.get(forward ? 'after_id' : 'before_id'));
    assert.ok(date && id, url);
    const order = row => row.date < date ? -1 : row.date > date ? 1 : row.id - id;
    const limit = Number(query.get('limit'));
    const rows = forward
        ? archive.filter(row => order(row) > 0).slice(0, limit)
        : archive.filter(row => order(row) < 0).slice(-limit);
    return { ok: true, json: async () => rows.map(row => ({ ...row })).reverse() };
};
const messages = ref([]);
const seenIds = new Set();
const upsertMessages = rows => {
    for (const row of rows) {
        assert.equal(seenIds.has(row.id), false, `message ${row.id} came twice`);
        seenIds.add(row.id);
        messages.value.push(row);
    }
};
";

#[test]
fn newer_pages_follow_the_dates_when_ids_run_against_them() {
    run_node(
        &[
            r#""use strict";"#,
            "const assert = require('node:assert/strict');",
            REORDERED_CHAT,
            extract_const_arrow_function(&HTML, "messageCursor", false),
            r"
const loadingNewer = ref(false);
const newerLoadError = ref('');
const hasMoreNewer = ref(true);
const viewingPinnedWindow = ref(true);
const loadNewerSentinel = ref(null);
const messagesNewerObserver = null;
let newerLoadRequestSeq = 0;
upsertMessages([{ ...archive[0] }]);
const newestLoadedMessage = () => messages.value[0];
let newestMessageId = archive[0].id;
let newestMessageCursor = messageCursor(archive[0]);
",
            extract_const_arrow_function(&HTML, "loadNewerMessages", true),
            r"
(async () => {
    while (hasMoreNewer.value && requestedUrls.length < 10) {
        await loadNewerMessages();
        assert.equal(newerLoadError.value, '');
    }
    assert.equal(seenIds.size, 121);
    assert.equal(requestedUrls.length, 3);
    assert.equal(newestMessageId, 180);
    assert.equal(newestMessageCursor.id, 180);
    assert.equal(viewingPinnedWindow.value, false);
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
fn older_pages_follow_the_dates_when_ids_run_against_them() {
    run_node(
        &[
            r#""use strict";"#,
            "const assert = require('node:assert/strict');",
            REORDERED_CHAT,
            extract_const_arrow_function(&HTML, "messageCursor", false),
            extract_const_arrow_function(&HTML, "compareMessagesDesc", false),
            extract_const_arrow_function(&HTML, "oldestMessageFrom", false),
            r"
let oldestMessageCursor = null;
const loading = ref(false);
const hasMore = ref(true);
const page = ref(1);
const messagesLoadError = ref(false);
const messageWindowIsContiguous = ref(true);
const messageFilterOn = () => false;
const viewTicket = () => ({ current: () => true });
const showToast = text => { throw new Error(text); };
const messagesScrollObserver = null;
const loadMoreSentinel = ref(null);
upsertMessages([{ ...archive[120] }]);
",
            extract_const_arrow_function(&HTML, "updateOldestMessageCursor", false),
            extract_const_arrow_function(&HTML, "loadMessages", true),
            r"
(async () => {
    while (hasMore.value && requestedUrls.length < 10) {
        await loadMessages();
        assert.equal(messagesLoadError.value, false);
    }
    assert.equal(seenIds.size, 121);
    assert.equal(requestedUrls.length, 3);
    assert.equal(oldestMessageCursor.id, 300);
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
fn load_newer_messages_pages_to_topic_tail_without_duplicates() {
    run_node(
        &[
            r#""use strict";"#,
            "const assert = require('node:assert/strict');",
            r"
const ref = value => ({ value });
const loadingNewer = ref(false);
const newerLoadError = ref('');
const messagesLoadError = ref(false);
const hasMoreNewer = ref(true);
const viewerFilterParams = () => '';
const syncPendingMediaNotice = () => {};
const selectedChat = ref({ id: 77, ref: 'opaque-cal-a' });
const isAuthenticated = ref(true);
const viewingPinnedWindow = ref(true);
const loadNewerSentinel = ref({});
let newestMessageId = 100;
let newestMessageCursor = null;
const messageCursor = () => null;
const newestLoadedMessage = () => null;
let newerLoadRequestSeq = 0;
let chatVersion = 4;
let refreshStarts = 0;
let observerCalls = 0;
const activeTopicId = () => 9;
const nextTick = async () => {};
const startMessageRefresh = () => { refreshStarts += 1; };
const messagesNewerObserver = { observe: () => { observerCalls += 1; } };
const requestedUrls = [];
const pages = [
    Array.from({ length: 50 }, (_, index) => ({ id: 101 + index })),
    [{ id: 151 }, { id: 152 }],
];
const fetch = async (url, options) => {
    requestedUrls.push(url);
    assert.deepEqual(options, { credentials: 'include' });
    return { ok: true, json: async () => ({ messages: pages.shift() }) };
};
const capturedIds = [];
const seenIds = new Set();
const upsertMessages = rows => {
    for (const row of rows) {
        assert.equal(seenIds.has(row.id), false, `duplicate upsert for message ${row.id}`);
        seenIds.add(row.id);
        capturedIds.push(row.id);
    }
};
const console = { error: () => {} };
",
            extract_const_arrow_function(&HTML, "loadNewerMessages", true),
            r"
(async () => {
    await loadNewerMessages();

    assert.equal(newestMessageId, 150);
    assert.equal(hasMoreNewer.value, true);
    assert.equal(viewingPinnedWindow.value, true);
    assert.equal(refreshStarts, 0);

    await loadNewerMessages();

    assert.deepEqual(requestedUrls, [
        '/api/chats/opaque-cal-a/messages?after_id=100&limit=50&topic_id=9',
        '/api/chats/opaque-cal-a/messages?after_id=150&limit=50&topic_id=9',
    ]);
    assert.equal(newestMessageId, 152);
    assert.equal(hasMoreNewer.value, false);
    assert.equal(viewingPinnedWindow.value, false);
    assert.equal(refreshStarts, 1);
    assert.equal(capturedIds.length, 52);
    assert.equal(seenIds.size, 52);
    assert.equal(observerCalls, 2);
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
fn newer_failure_requires_manual_retry_and_preserves_forward_paging() {
    run_node(
        &[
            r#""use strict";"#,
            "const assert = require('node:assert/strict');",
            r"
const ref = value => ({ value });
const loadingNewer = ref(false);
const newerLoadError = ref('');
const messagesLoadError = ref(false);
const hasMoreNewer = ref(true);
const viewerFilterParams = () => '';
const syncPendingMediaNotice = () => {};
const selectedChat = ref({ id: 88, ref: 'opaque-cal-b' });
const isAuthenticated = ref(true);
const viewingPinnedWindow = ref(true);
const loadNewerSentinel = ref({});
let newestMessageId = 200;
let newestMessageCursor = null;
const messageCursor = () => null;
const newestLoadedMessage = () => null;
let newerLoadRequestSeq = 0;
let chatVersion = 5;
let fetchCalls = 0;
let observerCalls = 0;
let upsertCalls = 0;
const activeTopicId = () => 12;
const nextTick = async () => {};
const startMessageRefresh = () => {};
const messagesNewerObserver = { observe: () => { observerCalls += 1; } };
const fetch = async url => {
    fetchCalls += 1;
    assert.match(url, /topic_id=12$/);
    if (fetchCalls === 1) {
        throw new Error('simulated network failure');
    }
    return { ok: true, json: async () => ({ messages: [{ id: 201 }] }) };
};
const upsertMessages = () => { upsertCalls += 1; };
const console = { error: () => {} };
",
            extract_const_arrow_function(&HTML, "loadNewerMessages", true),
            extract_const_arrow_function(&HTML, "retryNewerMessages", false),
            r"
(async () => {
    await loadNewerMessages();

    assert.equal(hasMoreNewer.value, true);
    assert.equal(newerLoadError.value, 'Could not load newer messages.');
    assert.equal(observerCalls, 0);
    assert.equal(fetchCalls, 1);

    // A stale observer callback cannot loop while the visible error gate is active.
    await loadNewerMessages();
    assert.equal(fetchCalls, 1);

    retryNewerMessages();
    await new Promise(resolve => setImmediate(resolve));

    assert.equal(fetchCalls, 2);
    assert.equal(upsertCalls, 1);
    assert.equal(newerLoadError.value, '');
    assert.equal(hasMoreNewer.value, false);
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
fn jump_to_date_cancellation_and_latest_intent_win() {
    run_node(
        &[
            r#""use strict";"#,
            "const assert = require('node:assert/strict');",
            r"
const ref = value => ({ value });
const selectedChat = ref({ id: 99, ref: 'opaque-cal-c' });
const selectedDate = ref('2026-01-10');
const calendarAvailableDates = ref(new Set(['2026-01-10', '2026-01-11', '2026-01-12']));
const viewerTimezone = ref('Europe/Madrid');
const sortedMessages = ref([]);
const showDatePickerModal = ref(true);
const calendarMonthView = ref(false);
const calendarCursor = ref(null);
let dateJumpRequestSeq = 0;
const jumpDateById = new Map();
let chatVersion = 8;
let flatpickrInstance = null;
let datePickerTrigger = null;
const activeTopicId = () => 44;
const handleDatePickerKeydown = () => {};
const document = { removeEventListener: () => {} };
const resetCalendarAvailability = () => {};
const nextTick = async callback => { if (callback) callback(); };
const momentSurface = value => {
    const api = { format: () => value.slice(0, 10), locale: () => api };
    return api;
};
const moment = {
    utc: value => ({ tz: () => momentSurface(value) }),
};
const t = (key, params) => key.replace(/\{(\w+)\}/g, (match, name) => params && params[name] != null ? String(params[name]) : match);
const deferredFetches = [];
const fetch = (url, options) => {
    let resolve;
    const promise = new Promise(resolver => { resolve = resolver; });
    deferredFetches.push({ url, options, resolve });
    return promise;
};
// The reader changes no other view here: every date jump's ticket stays current.
const startViewJump = () => ({ current: () => true, pick: (open) => open() });
const loaderCalls = [];
const loadMessagesAroundId = async (messageId, externalGuard) => {
    assert.equal(typeof externalGuard, 'function');
    assert.equal(externalGuard(), true);
    loaderCalls.push({ messageId, externalGuard });
};
const scrollCalls = [];
const scrollToMessage = messageId => { scrollCalls.push(messageId); };
const toastCalls = [];
const showToast = message => { toastCalls.push(message); };
const console = { error: () => {} };
",
            extract_const_arrow_function(&HTML, "closeDatePicker", false),
            extract_const_arrow_function(&HTML, "jumpToDate", true),
            r"
const response = (id, date) => ({
    ok: true,
    json: async () => ({ id, date: `${date}T10:00:00Z` }),
});

(async () => {
    const cancelledJump = jumpToDate();
    assert.equal(deferredFetches.length, 1);
    closeDatePicker();
    deferredFetches[0].resolve(response(300, '2026-01-10'));
    await cancelledJump;

    assert.equal(loaderCalls.length, 0);
    assert.equal(scrollCalls.length, 0);

    selectedDate.value = '2026-01-11';
    const olderJump = jumpToDate();
    selectedDate.value = '2026-01-12';
    const latestJump = jumpToDate();
    assert.equal(deferredFetches.length, 3);

    deferredFetches[2].resolve(response(302, '2026-01-12'));
    await latestJump;
    deferredFetches[1].resolve(response(301, '2026-01-11'));
    await olderJump;

    assert.deepEqual(
        deferredFetches.map(request => request.url),
        [
            '/api/chats/opaque-cal-c/messages/by-date?date=2026-01-10&timezone=Europe%2FMadrid&topic_id=44',
            '/api/chats/opaque-cal-c/messages/by-date?date=2026-01-11&timezone=Europe%2FMadrid&topic_id=44',
            '/api/chats/opaque-cal-c/messages/by-date?date=2026-01-12&timezone=Europe%2FMadrid&topic_id=44',
        ],
    );
    for (const request of deferredFetches) {
        assert.deepEqual(request.options, { credentials: 'include' });
    }
    assert.deepEqual(loaderCalls.map(call => call.messageId), [302]);
    assert.equal(typeof loaderCalls[0].externalGuard, 'function');
    assert.equal(loaderCalls[0].externalGuard(), true);
    assert.equal(scrollCalls.length, 0);
    assert.equal(toastCalls.length, 0);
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
