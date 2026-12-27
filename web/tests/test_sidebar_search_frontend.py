"""The sidebar search, executed: one field driving the chat and message sections.

The real setup-scope functions are lifted out of the template and run under
node with stubbed fetch/DOM, so these pin behaviour (debounce, stale answers,
Enter, clearing, the deep-link entry) rather than source text.
"""

from test_frontend_audit_fixes import INDEX_HTML, _extract_const_arrow_function, _run_node

PRELUDE = """
"use strict";
const assert = require('node:assert/strict');
const ref = value => ({ value });
const computed = getter => ({ get value() { return getter(); } });
const nextTick = async () => {};
const console = { error: () => {}, log: () => {}, warn: () => {} };
const searchQuery = ref('');
const searchActive = computed(() => searchQuery.value.trim().length > 0);
const searchActiveIndex = ref(-1);
const searchInput = ref({ focus() { focused.push('focus'); }, blur() { focused.push('blur'); } });
const focused = [];
const messageSearch = ref({ results: [], offset: 0, loading: false, hasMore: false, error: '', truncated: false, indexed: true, total: 0, total_capped: false, index: 0 });
const MESSAGE_SEARCH_MAX_OFFSET = 5000;
const messageSearchSentinel = ref(null);
let searchGeneration = 0;
let chatRowsGeneration = 0;
let messageRowsGeneration = 0;
let messageSearchObserver = null;
const searchResults = ref([]);
const searchLoading = ref(false);
const chatSearchFailed = ref(false);
let searchDebounceTimer = null;
const isAuthenticated = ref(true);
const filteredChats = computed(() => searchQuery.value.trim() ? searchResults.value : []);
const parseTelegramLink = () => null;
const openTelegramLink = async () => {};
const opened = [];
const messageHighlight = ref(null);
const selectedMessage = ref(null);
const previewFallback = ref({});
const selectedChat = ref(null);
let openOutcome = true;
const selectChat = async chat => { opened.push(['chat', chat.ref]); };
// The reader changes no view here: every jump stays current.
const startViewJump = () => ({ current: () => true, pick: open => open() });
const openNotificationTarget = async (chatRef, messageId) => { opened.push(['message', chatRef, messageId]); await new Promise(r => setTimeout(r, 5)); selectedChat.value = { ref: chatRef }; return openOutcome; };
globalThis.document = { getElementById: () => null };
const requests = [];
// Each request resolves when the test releases it, so answer order is under test control.
const pending = new Map();
const fetch = async url => {
    requests.push(url);
    return await new Promise(resolve => { pending.set(url, resolve); });
};
const answer = (url, body) => {
    const resolve = pending.get(url);
    assert.ok(resolve, `no pending request for ${url}`);
    pending.delete(url);
    resolve({ ok: true, status: 200, json: async () => body });
};
const fail = (url, status) => {
    const resolve = pending.get(url);
    pending.delete(url);
    resolve({ ok: false, status, json: async () => ({}) });
};
const sleep = ms => new Promise(resolve => setTimeout(resolve, ms));
const settle = async () => { for (let i = 0; i < 5; i++) await Promise.resolve(); };
const chatUrl = q => `/api/chats?search=${encodeURIComponent(q)}&limit=1000`;
const msgUrl = (q, offset = 0) => `/api/search/messages?q=${encodeURIComponent(q)}&limit=20&offset=${offset}`;
"""

SIMPLE_CLICK = """
const selectGlobalMessageResult = async (row, index) => {
    messageSearch.value.index = index;
    await openMessageSearchResult(row);
};
"""

FUNCTIONS = (
    "onSearchInput",
    "dispatchSearch",
    "runChatSearch",
    "retryChatSearch",
    "runMessageSearch",
    "observeMessageSearchSentinel",
    "resetSearchResults",
    "clearSearch",
    "onSearchEscape",
    "onSearchEnter",
    "moveSearchSelection",
    "openSearchSelection",
    "openMessageSearchResult",
    "dropHitHighlight",
)


def _script(body: str, navigation: str = SIMPLE_CLICK) -> str:
    html = INDEX_HTML.read_text(encoding="utf-8")
    lifted = [
        _extract_const_arrow_function(
            html,
            name,
            asynchronous=name
            not in (
                "onSearchInput",
                "observeMessageSearchSentinel",
                "resetSearchResults",
                "dispatchSearch",
                "retryChatSearch",
                "clearSearch",
                "onSearchEscape",
                "onSearchEnter",
                "moveSearchSelection",
                "openSearchSelection",
                "dropHitHighlight",
            ),
        )
        for name in FUNCTIONS
    ]
    if "const searchRowIsCurrent = " in html:
        lifted.append(_extract_const_arrow_function(html, "searchRowIsCurrent", asynchronous=False))
    return "\n".join([PRELUDE, *lifted, navigation, body])


def _navigation_script(body: str) -> str:
    """The same program with the page's own row click and Previous/Next."""
    html = INDEX_HTML.read_text(encoding="utf-8")
    names = ("selectGlobalMessageResult", "openGlobalMessageAt")
    lifted = [_extract_const_arrow_function(html, name, asynchronous=True) for name in names]
    helpers = """
const hit = (id, chat = 'c') => ({ id, chat: { ref: chat } });
const hits = (from, to) => Array.from({ length: from - to + 1 }, (_, i) => hit(from - i));
const ids = () => messageSearch.value.results.map(row => row.id);
// Search for 'q' and answer both halves: no chat, and this first page.
const firstPage = async body => {
    searchQuery.value = 'q';
    onSearchInput();
    onSearchEnter();
    answer(chatUrl('q'), { chats: [] });
    answer(msgUrl('q'), body);
    await sleep(1);
};
"""
    return _script(helpers + body, "\n".join(["let globalSearchNavSeq = 0;", *lifted]))


def test_one_keystroke_searches_chats_and_messages_after_the_debounce() -> None:
    _run_node(
        _script("""
(async () => {
    searchQuery.value = 'hel';
    onSearchInput();
    assert.deepEqual(requests, [], 'nothing fires before the debounce');
    assert.equal(searchLoading.value, true);
    await sleep(350);
    assert.deepEqual(requests, [chatUrl('hel'), msgUrl('hel')]);
    assert.equal(messageSearch.value.loading, true);

    answer(chatUrl('hel'), { chats: [{ ref: 'c1', title: 'Helen' }] });
    answer(msgUrl('hel'), { results: [{ id: 5, chat: { ref: 'c2' }, text: 'hello' }], has_more: true });
    await settle();
    assert.deepEqual(searchResults.value.map(c => c.ref), ['c1']);
    assert.deepEqual(messageSearch.value.results.map(r => r.id), [5]);
    assert.equal(messageSearch.value.hasMore, true);
    assert.equal(messageSearch.value.loading, false);
    assert.equal(messageSearch.value.error, '');

    // Loading more appends at the current offset; a second call while loading is a no-op.
    runMessageSearch(true);
    runMessageSearch(true);
    await settle();
    assert.deepEqual(requests.slice(2), [msgUrl('hel', 1)]);
    answer(msgUrl('hel', 1), { results: [{ id: 4, chat: { ref: 'c2' }, text: 'help' }], has_more: false });
    await settle();
    assert.deepEqual(messageSearch.value.results.map(r => r.id), [5, 4]);
    assert.equal(messageSearch.value.hasMore, false);
})().catch(error => { process.stderr.write(`${error.stack}\\n`); process.exitCode = 1; });
""")
    )


def test_a_slow_answer_for_an_older_query_never_overwrites_the_newer_one() -> None:
    _run_node(
        _script("""
(async () => {
    searchQuery.value = 'first';
    onSearchInput();
    await sleep(350);
    searchQuery.value = 'second';
    onSearchInput();
    await sleep(350);
    assert.deepEqual(requests, [chatUrl('first'), msgUrl('first'), chatUrl('second'), msgUrl('second')]);

    // The newer query answers first, then the stale one arrives late.
    answer(msgUrl('second'), { results: [{ id: 2, chat: { ref: 'c' }, text: 'second' }], has_more: false });
    await settle();
    answer(msgUrl('first'), { results: [{ id: 1, chat: { ref: 'c' }, text: 'first' }], has_more: true });
    await settle();
    assert.deepEqual(messageSearch.value.results.map(r => r.id), [2], 'the stale answer was discarded');
    assert.equal(messageSearch.value.hasMore, false);
    assert.equal(messageSearch.value.loading, false);

    // Clearing bumps the generation: an answer that lands afterwards changes nothing.
    searchQuery.value = 'third';
    onSearchInput();
    await sleep(350);
    clearSearch();
    assert.equal(searchQuery.value, '');
    assert.deepEqual(messageSearch.value.results, []);
    assert.deepEqual(focused, ['focus'], 'the field keeps focus after clearing');
    answer(msgUrl('third'), { results: [{ id: 3, chat: { ref: 'c' }, text: 'third' }], has_more: false });
    await settle();
    assert.deepEqual(messageSearch.value.results, []);
    assert.equal(messageSearch.value.loading, false);
})().catch(error => { process.stderr.write(`${error.stack}\\n`); process.exitCode = 1; });
""")
    )


def test_enter_flushes_the_debounce_once_and_opens_the_highlighted_row() -> None:
    _run_node(
        _script("""
(async () => {
    searchQuery.value = 'now';
    onSearchInput();
    onSearchEnter();
    assert.deepEqual(requests, [chatUrl('now'), msgUrl('now')], 'Enter searched immediately');
    await sleep(350);
    assert.equal(requests.length, 2, 'the cancelled debounce did not fire a second pair');

    answer(chatUrl('now'), { chats: [{ ref: 'chatA', title: 'A' }] });
    answer(msgUrl('now'), { results: [{ id: 9, chat: { ref: 'chatB' }, text: 'now' }], has_more: false });
    await settle();

    // Down twice walks past the one chat hit onto the message hit; Enter opens it.
    moveSearchSelection(1);
    moveSearchSelection(1);
    assert.equal(searchActiveIndex.value, 1);
    onSearchEnter();
    await settle();
    assert.deepEqual(opened, [['message', 'chatB', 9]]);
    moveSearchSelection(-1);
    onSearchEnter();
    await settle();
    assert.deepEqual(opened[1], ['chat', 'chatA']);

    // Escape: first press clears, second leaves the field.
    onSearchEscape();
    assert.equal(searchQuery.value, '');
    onSearchEscape();
    assert.deepEqual(focused.slice(-2), ['focus', 'blur']);
})().catch(error => { process.stderr.write(`${error.stack}\\n`); process.exitCode = 1; });
""")
    )


def test_only_rows_of_the_current_query_can_be_selected() -> None:
    """The old rows stay on screen, but Down and Enter must not open one of them."""
    _run_node(
        _navigation_script("""
(async () => {
    searchQuery.value = 'old';
    onSearchInput();
    onSearchEnter();
    answer(chatUrl('old'), { chats: [{ ref: 'oldChat' }] });
    answer(msgUrl('old'), { results: [hit(1), hit(2)], total: 2, has_more: false });
    await sleep(1);

    searchQuery.value = 'new';
    onSearchInput();
    // Once before the debounce, which Enter ends, and once before any answer.
    for (const stage of ['debounce', 'answer']) {
        moveSearchSelection(1);
        assert.equal(searchActiveIndex.value, -1, `an old row was highlighted before the ${stage}`);
        onSearchEnter();
        await openGlobalMessageAt(1);
        assert.deepEqual(opened, [], `an old row opened before the ${stage}`);
    }
    assert.deepEqual(requests.slice(2), [chatUrl('new'), msgUrl('new')]);
    assert.deepEqual(searchResults.value.map(c => c.ref), ['oldChat'], 'the list does not blink');
    assert.deepEqual(ids(), [1, 2]);

    // The chats answered: they open, and a slow message search does not matter.
    answer(chatUrl('new'), { chats: [{ ref: 'newChat' }] });
    await sleep(1);
    moveSearchSelection(1);
    moveSearchSelection(1);
    assert.equal(searchActiveIndex.value, 0, 'the old messages are not in the walk');
    onSearchEnter();
    await sleep(1);
    assert.deepEqual(opened, [['chat', 'newChat']]);

    answer(msgUrl('new'), { results: [hit(9)], total: 1, has_more: false });
    await sleep(1);
    moveSearchSelection(1);
    onSearchEnter();
    await sleep(10);
    assert.deepEqual(opened[1], ['message', 'c', 9]);
    assert.equal(opened.length, 2);
})().catch(error => { process.stderr.write(`${error.stack}\\n`); process.exitCode = 1; });
""")
    )


def test_a_click_opens_a_row_of_an_older_query_without_highlighting_its_successor() -> None:
    _run_node(
        _navigation_script("""
(async () => {
    await firstPage({ results: [hit(1), hit(2)], total: 2, has_more: false });
    searchQuery.value = 'qu';
    onSearchInput();
    onSearchEnter();
    await selectGlobalMessageResult(messageSearch.value.results[1], 1);
    assert.deepEqual(opened, [['message', 'c', 2]]);
    answer(chatUrl('qu'), { chats: [] });
    answer(msgUrl('qu'), { results: [hit(8), hit(7)], total: 2, has_more: false });
    await sleep(1);
    onSearchEnter();
    await sleep(10);
    assert.equal(opened.length, 1, 'Enter opened a row that nobody highlighted');
})().catch(error => { process.stderr.write(`${error.stack}\\n`); process.exitCode = 1; });
""")
    )


def test_messages_stay_selectable_while_the_chats_are_retried() -> None:
    _run_node(
        _navigation_script("""
(async () => {
    searchQuery.value = 'q';
    onSearchInput();
    onSearchEnter();
    fail(chatUrl('q'), 503);
    answer(msgUrl('q'), { results: [hit(5)], total: 1, has_more: false });
    await sleep(1);
    retryChatSearch();
    moveSearchSelection(1);
    onSearchEnter();
    await sleep(10);
    assert.deepEqual(opened, [['message', 'c', 5]]);
})().catch(error => { process.stderr.write(`${error.stack}\\n`); process.exitCode = 1; });
""")
    )


def test_a_failed_new_query_leaves_no_rows_and_no_count() -> None:
    _run_node(
        _navigation_script("""
(async () => {
    await firstPage({ results: hits(30, 11), total: 30, total_capped: true, has_more: true });
    messageSearch.value.truncated = true;
    await openGlobalMessageAt(3);
    opened.length = 0;
    searchQuery.value = 'qu';
    onSearchInput();
    onSearchEnter();
    answer(chatUrl('qu'), { chats: [] });
    fail(msgUrl('qu'), 500);
    await sleep(1);
    const { results, offset, total, total_capped, index, hasMore, error } = messageSearch.value;
    assert.equal(messageSearch.value.truncated, false);
    assert.deepEqual({ results, offset, total, total_capped, index, hasMore },
        { results: [], offset: 0, total: 0, total_capped: false, index: 0, hasMore: false });
    assert.equal(error, 'Search failed. Try again.');
    moveSearchSelection(1);
    onSearchEnter();
    assert.deepEqual(opened, []);
})().catch(error => { process.stderr.write(`${error.stack}\\n`); process.exitCode = 1; });
""")
    )


def test_a_row_that_moved_into_the_next_page_is_shown_once() -> None:
    """A newer message moves a row to the next page. Next still reaches the last hit."""
    _run_node(
        _navigation_script("""
(async () => {
    await firstPage({ results: hits(21, 2), total: 21, has_more: true });
    const next = openGlobalMessageAt(20);
    await sleep(1);
    answer(msgUrl('q', 20), { results: [hit(2), hit(1)], total: null, has_more: false });
    await next;
    assert.deepEqual(ids(), hits(21, 1).map(row => row.id));
    assert.deepEqual(opened, [['message', 'c', 1]]);
    assert.equal(messageSearch.value.total, 21);
    process.stdout.write('DONE');
})().catch(error => { process.stderr.write(`${error.stack}\\n`); process.exitCode = 1; });
"""),
        "DONE",
    )


def test_the_same_message_id_in_two_chats_is_two_hits() -> None:
    _run_node(
        _navigation_script("""
(async () => {
    await firstPage({ results: [hit(7, 'a'), hit(7, 'b')], total: 3, has_more: true });
    runMessageSearch(true);
    await sleep(1);
    answer(msgUrl('q', 2), { results: [hit(7, 'b'), hit(7, 'c')], total: null, has_more: false });
    await sleep(1);
    assert.deepEqual(messageSearch.value.results.map(row => row.chat.ref), ['a', 'b', 'c']);
})().catch(error => { process.stderr.write(`${error.stack}\\n`); process.exitCode = 1; });
""")
    )


def test_next_goes_past_a_page_of_repeats() -> None:
    """A page can add no row and still not be the last one."""
    _run_node(
        _navigation_script("""
(async () => {
    await firstPage({ results: hits(40, 21), total: 21, has_more: true });
    const next = openGlobalMessageAt(20);
    await sleep(1);
    answer(msgUrl('q', 20), { results: hits(40, 21), total: null, has_more: true });
    await sleep(1);
    assert.equal(ids().length, 20);
    assert.ok(pending.has(msgUrl('q', 40)), 'the third page is asked for at the raw offset');
    answer(msgUrl('q', 40), { results: [hit(20)], total: null, has_more: false });
    await next;
    assert.deepEqual(opened, [['message', 'c', 20]]);
    assert.deepEqual(requests.slice(1), [msgUrl('q'), msgUrl('q', 20), msgUrl('q', 40)]);
    process.stdout.write('DONE');
})().catch(error => { process.stderr.write(`${error.stack}\\n`); process.exitCode = 1; });
"""),
        "DONE",
    )


def test_an_empty_page_ends_the_paging_and_settles_the_count() -> None:
    _run_node(
        _navigation_script("""
(async () => {
    await firstPage({ results: hits(20, 1), total: 25, total_capped: true, has_more: true });
    runMessageSearch(true);
    await sleep(1);
    answer(msgUrl('q', 20), { results: [], total: null, has_more: true });
    await sleep(1);
    const { hasMore, total, total_capped, truncated } = messageSearch.value;
    assert.deepEqual({ hasMore, total, total_capped, truncated },
        { hasMore: false, total: 20, total_capped: false, truncated: false });
})().catch(error => { process.stderr.write(`${error.stack}\\n`); process.exitCode = 1; });
""")
    )


def test_the_offset_ceiling_counts_repeats_and_keeps_the_servers_total() -> None:
    _run_node(
        _navigation_script("""
(async () => {
    // Every page starts with the last row of the page before it.
    const page = n => hits(10000 - 19 * n, 10000 - 19 * n - 19);
    await firstPage({ results: page(0), total: 9000, total_capped: true, has_more: true });
    for (let n = 1; n < 250; n++) {
        runMessageSearch(true);
        await settle();
        answer(msgUrl('q', 20 * n), { results: page(n), total: null, has_more: true });
        await settle();
    }
    const before = requests.length;
    runMessageSearch(true);
    await settle();
    assert.equal(requests.length, before, 'no request at the ceiling');
    const { results, total, total_capped, truncated, hasMore } = messageSearch.value;
    assert.deepEqual({ rows: results.length, total, total_capped, truncated, hasMore },
        { rows: 4751, total: 9000, total_capped: true, truncated: true, hasMore: false });
})().catch(error => { process.stderr.write(`${error.stack}\\n`); process.exitCode = 1; });
""")
    )


def test_failures_are_shown_and_an_expired_session_returns_to_login() -> None:
    _run_node(
        _script("""
(async () => {
    searchQuery.value = 'boom';
    onSearchInput();
    await sleep(350);
    answer(chatUrl('boom'), { chats: [] });
    fail(msgUrl('boom'), 500);
    await settle();
    assert.equal(messageSearch.value.error, 'Search failed. Try again.');
    assert.equal(messageSearch.value.loading, false);

    searchQuery.value = 'expired';
    onSearchInput();
    await sleep(350);
    answer(chatUrl('expired'), { chats: [] });
    fail(msgUrl('expired'), 401);
    await settle();
    assert.equal(isAuthenticated.value, false);
})().catch(error => { process.stderr.write(`${error.stack}\\n`); process.exitCode = 1; });
""")
    )


def test_retry_searches_only_chats_and_keeps_the_selected_message() -> None:
    _run_node(
        _script("""
(async () => {
    searchQuery.value = '  sample  ';
    onSearchInput();
    onSearchEnter();
    fail(chatUrl('sample'), 503);
    await settle();
    assert.equal(chatSearchFailed.value, true);
    assert.equal(searchLoading.value, false);
    assert.equal(isAuthenticated.value, true);
    assert.deepEqual(searchResults.value, []);

    // Neither the pending message search nor its next page cancels the retry.
    retryChatSearch();
    retryChatSearch();
    assert.equal(searchLoading.value, true);
    answer(msgUrl('sample'), { results: [{ id: 9, chat: { ref: 'a' } }], total: 2, has_more: true });
    await settle();
    assert.equal(messageSearch.value.loading, false);
    runMessageSearch(true);
    assert.deepEqual(requests, [chatUrl('sample'), msgUrl('sample'), chatUrl('sample'), msgUrl('sample', 1)]);
    answer(msgUrl('sample', 1), { results: [{ id: 8, chat: { ref: 'b' } }], has_more: false });
    await settle();
    searchActiveIndex.value = 1;
    answer(chatUrl('sample'), { chats: [{ ref: 'c' }] });
    await settle();
    assert.equal(chatSearchFailed.value, false);
    assert.equal(searchLoading.value, false);
    assert.deepEqual(searchResults.value, [{ ref: 'c' }]);
    assert.deepEqual(messageSearch.value.results.map(row => row.id), [9, 8]);
    assert.equal(messageSearch.value.total, 2);
    assert.equal(searchActiveIndex.value, 2);
    onSearchEnter();
    await settle();
    assert.deepEqual(opened, [['message', 'b', 8]]);
})().catch(error => { process.stderr.write(`${error.stack}\\n`); process.exitCode = 1; });
""")
    )


def test_chat_search_discards_a_late_body_and_errors_during_the_debounce() -> None:
    _run_node(
        _script("""
(async () => {
    searchQuery.value = 'first';
    onSearchInput();
    onSearchEnter();
    let finishJson;
    const respond = pending.get(chatUrl('first'));
    pending.delete(chatUrl('first'));
    respond({ ok: true, status: 200, json: () => new Promise(r => { finishJson = r; }) });
    await settle();
    searchQuery.value = 'second';
    onSearchInput();
    finishJson({ chats: [{ ref: 'old' }] });
    await settle();
    assert.deepEqual(searchResults.value, []);
    assert.equal(searchLoading.value, true);
    onSearchEnter();
    fail(chatUrl('second'), 503);
    await settle();
    assert.equal(chatSearchFailed.value, true);
    retryChatSearch();
    searchQuery.value = 'third';
    onSearchInput();
    fail(chatUrl('second'), 503);
    await settle();
    assert.equal(chatSearchFailed.value, false);
    assert.equal(searchLoading.value, true);
    onSearchEnter();
    answer(chatUrl('third'), { chats: [] });
    await settle();
    assert.equal(chatSearchFailed.value, false);
    assert.equal(searchLoading.value, false);
})().catch(error => { process.stderr.write(`${error.stack}\\n`); process.exitCode = 1; });
""")
    )


def test_snippet_windows_on_the_match_and_escapes_the_message() -> None:
    html = INDEX_HTML.read_text(encoding="utf-8")
    script = "\n".join(
        [
            '"use strict";',
            "const assert = require('node:assert/strict');",
            "const ref = value => ({ value });",
            "const searchQuery = ref('');",
            "const escapeHtml = text => String(text).replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');",
            "const escapeRegExp = (value) => value.replace(/[.*+?^${}()|[\\]\\\\]/g, '\\\\$&');",
            "const SEARCH_WORD_RE = /[\\p{L}\\p{N}_]+/gu;",
            _extract_const_arrow_function(html, "foldForMatch", asynchronous=False),
            _extract_const_arrow_function(html, "searchMatchPattern", asynchronous=False),
            _extract_const_arrow_function(html, "searchMatchRanges", asynchronous=False),
            _extract_const_arrow_function(html, "searchSnippetHtml", asynchronous=False),
            """
const MARK = '<mark class="bg-tg-accent/30 text-tg-ink rounded-sm px-0.5">';
searchQuery.value = 'zana';
// Prefix semantics: the whole matched word is emphasised, case-insensitively.
assert.equal(searchSnippetHtml('Compra Zanahorias hoy'), `Compra ${MARK}Zanahorias</mark> hoy`);
// Markup in the message is text, and a query cannot split an escaped entity.
searchQuery.value = 'amp';
assert.equal(searchSnippetHtml('Tom & Jerry <b>amplify</b>'), `Tom &amp; Jerry &lt;b&gt;${MARK}amplify</mark>&lt;/b&gt;`);
// A late match is windowed with a leading ellipsis, and the term is inside the window.
searchQuery.value = 'needle';
const long = 'x'.repeat(300) + ' needle here ' + 'y'.repeat(300);
const snippet = searchSnippetHtml(long);
assert.ok(snippet.startsWith('…'), snippet.slice(0, 20));
assert.ok(snippet.includes(`${MARK}needle</mark>`), 'the match is in the window');
assert.ok(snippet.endsWith('…'));
assert.ok(snippet.length < 260, `bounded window, got ${snippet.length}`);
// No words in the query: plain escaped text, bounded.
searchQuery.value = '+++';
assert.equal(searchSnippetHtml('a <b> plus'), 'a &lt;b&gt; plus');
""",
        ]
    )
    _run_node(script)


def test_paging_stops_at_the_api_offset_ceiling_and_says_so() -> None:
    """The API caps offset at 5000; the client stops asking at 5,000 rows instead of failing on a 422."""
    _run_node(
        _script("""
(async () => {
    const page = (q, offset) => Array.from({ length: 20 }, (_, i) => ({ id: offset + i + 1, chat: { ref: 'c' }, text: q }));
    searchQuery.value = 'common';
    onSearchInput();
    await sleep(350);
    answer(chatUrl('common'), { chats: [] });
    answer(msgUrl('common'), { results: page('common', 0), has_more: true });
    await settle();
    // Page like the API does: twenty rows a time, up to the ceiling.
    for (let offset = 20; offset < 5000; offset += 20) {
        runMessageSearch(true);
        await settle();
        assert.equal(requests[requests.length - 1], msgUrl('common', offset));
        answer(msgUrl('common', offset), { results: page('common', offset), has_more: true });
        await settle();
    }
    assert.equal(messageSearch.value.results.length, 5000);
    assert.equal(messageSearch.value.hasMore, true);
    assert.equal(messageSearch.value.truncated, false);

    // At 5,000 rows the next append stops without a request, flagged as truncated.
    const before = requests.length;
    runMessageSearch(true);
    await settle();
    assert.equal(requests.length, before, 'no request at the ceiling');
    assert.equal(messageSearch.value.results.length, 5000);
    assert.equal(messageSearch.value.hasMore, false);
    assert.equal(messageSearch.value.truncated, true);
    assert.equal(messageSearch.value.error, '');

    // A fresh query clears the flag.
    searchQuery.value = 'rare';
    onSearchInput();
    await sleep(350);
    answer(chatUrl('rare'), { chats: [] });
    answer(msgUrl('rare'), { results: [{ id: 1, chat: { ref: 'c' }, text: 'rare' }], has_more: false });
    await settle();
    assert.equal(messageSearch.value.truncated, false);
    assert.equal(messageSearch.value.indexed, true);

    // An archive without the full-text layer is reported, not shown as "no results".
    searchQuery.value = 'more';
    onSearchInput();
    await sleep(350);
    answer(chatUrl('more'), { chats: [] });
    answer(msgUrl('more'), { results: [], has_more: false, indexed: false });
    await settle();
    assert.equal(messageSearch.value.indexed, false);
})().catch(error => { process.stderr.write(`${error.stack}\\n`); process.exitCode = 1; });
""")
    )


def test_whitespace_is_not_a_search_and_the_sections_read_as_searching_at_once() -> None:
    _run_node(
        _script("""
(async () => {
    // A keystroke marks BOTH sections as searching before the debounce fires,
    // so "No messages found" cannot flash for a query nothing has answered.
    searchQuery.value = 'x';
    onSearchInput();
    assert.equal(searchLoading.value, true);
    assert.equal(messageSearch.value.loading, true);
    await sleep(350);
    answer(chatUrl('x'), { chats: [] });
    answer(msgUrl('x'), { results: [{ id: 1, chat: { ref: 'c' }, text: 'x' }], has_more: false });
    await settle();
    assert.equal(messageSearch.value.results.length, 1);

    // Whitespace only: results reset, but what was typed stays in the field.
    searchQuery.value = '   ';
    onSearchInput();
    assert.equal(searchQuery.value, '   ');
    assert.deepEqual(messageSearch.value.results, []);
    assert.equal(messageSearch.value.loading, false);
    assert.equal(searchLoading.value, false);
    await sleep(350);
    assert.equal(requests.length, 2, 'no request for whitespace');
})().catch(error => { process.stderr.write(`${error.stack}\\n`); process.exitCode = 1; });
""")
    )


def test_the_chat_half_ignores_stale_answers_and_a_401_clears_its_rows() -> None:
    _run_node(
        _script("""
(async () => {
    searchQuery.value = 'first';
    onSearchInput();
    await sleep(350);
    searchQuery.value = 'second';
    onSearchInput();
    await sleep(350);
    // The newer chat lookup answers first; the older one arrives late and must be ignored.
    answer(chatUrl('second'), { chats: [{ ref: 'two', title: 'Two' }] });
    await settle();
    answer(chatUrl('first'), { chats: [{ ref: 'one', title: 'One' }] });
    await settle();
    assert.deepEqual(searchResults.value.map(c => c.ref), ['two'], 'the stale chat answer was discarded');
    answer(msgUrl('first'), { results: [], has_more: false });
    answer(msgUrl('second'), { results: [], has_more: false });
    await settle();
    assert.equal(searchLoading.value, false);

    // Clearing invalidates an in-flight chat lookup too.
    searchQuery.value = 'third';
    onSearchInput();
    await sleep(350);
    clearSearch();
    answer(chatUrl('third'), { chats: [{ ref: 'three', title: 'Three' }] });
    await settle();
    assert.deepEqual(searchResults.value, []);

    // An expired session clears the rows on show and returns to the login.
    searchQuery.value = 'fourth';
    onSearchInput();
    await sleep(350);
    answer(chatUrl('fourth'), { chats: [{ ref: 'four', title: 'Four' }] });
    answer(msgUrl('fourth'), { results: [], has_more: false });
    await settle();
    assert.deepEqual(searchResults.value.map(c => c.ref), ['four']);
    searchQuery.value = 'fourthagain';
    onSearchInput();
    await sleep(350);
    fail(chatUrl('fourthagain'), 401);
    answer(msgUrl('fourthagain'), { results: [], has_more: false });
    await settle();
    assert.deepEqual(searchResults.value, []);
    assert.equal(chatSearchFailed.value, false);
    assert.equal(isAuthenticated.value, false);
})().catch(error => { process.stderr.write(`${error.stack}\\n`); process.exitCode = 1; });
""")
    )


def test_match_rule_is_word_prefix_any_order_case_insensitive() -> None:
    """The one rule behind the sidebar snippet and the in-message marks: whole words that start with any query word."""
    html = INDEX_HTML.read_text(encoding="utf-8")
    script = "\n".join(
        [
            '"use strict";',
            "const assert = require('node:assert/strict');",
            "const SEARCH_WORD_RE = /[\\p{L}\\p{N}_]+/gu;",
            "const escapeRegExp = (value) => value.replace(/[.*+?^${}()|[\\]\\\\]/g, '\\\\$&');",
            _extract_const_arrow_function(html, "foldForMatch", asynchronous=False),
            _extract_const_arrow_function(html, "searchMatchPattern", asynchronous=False),
            _extract_const_arrow_function(html, "searchMatchRanges", asynchronous=False),
            """
const words = (text, query) => searchMatchRanges(text, searchMatchPattern(query)).map(([a, b]) => text.slice(a, b));
// A prefix marks the whole word, case-insensitively, and each query word counts on its own, in any order.
assert.deepEqual(words('Compra Zanahorias y numeros', 'zana'), ['Zanahorias']);
assert.deepEqual(words('covid-19 numbers are in', 'num covid'), ['covid', 'numbers']);
// A word boundary is required: nothing inside another word.
assert.deepEqual(words('xzana zana', 'zana'), ['zana']);
// Unicode letters are words; punctuation in the query is ignored; a query with no word matches nothing.
assert.deepEqual(words('Año nuevo, niño', 'niñ'), ['niño']);
assert.deepEqual(words('a+b (c)', '+++'), []);
assert.equal(searchMatchPattern('+++'), null);
// Regex metacharacters in a query word cannot escape into the pattern.
assert.deepEqual(words('c++ and c#', 'c'), ['c', 'c']);
assert.deepEqual(words('1.5 vs 1', '1.5'), ['1', '5', '1']);
// Ranges are half-open offsets into the text.
assert.deepEqual(searchMatchRanges('ab zanahoria', searchMatchPattern('zana')), [[3, 12]]);
// SQLite folds diacritics, so the mark must land on the accented word the server matched —
// both ways round, and on the ORIGINAL offsets whichever normal form the text arrives in.
assert.deepEqual(words('cafe con leche', 'café'), ['cafe']);
assert.deepEqual(words('café con leche', 'cafe'), ['café']);
assert.deepEqual(words('mas o menos, más o menos', 'mas'), ['mas', 'más']);
const decomposed = 'ma\u0301s tarde';   // NFD: m, a, combining acute, s
assert.equal(decomposed.length, 10, 'the fixture must really be decomposed');
assert.equal(decomposed.normalize('NFC').slice(0, 3), 'más');
assert.deepEqual(words(decomposed, 'mas'), ['ma\u0301s']);
assert.deepEqual(searchMatchRanges('un café', searchMatchPattern('cafe')), [[3, 7]]);
// An entity splits a word across DOM text nodes; the applier joins them and matches once,
// so the offsets have to be right across the seam.
assert.deepEqual(searchMatchRanges('hola ' + 'mun' + 'do', searchMatchPattern('mundo')), [[5, 10]]);
""",
        ]
    )
    _run_node(script)


def test_opening_a_hit_marks_that_message_only_for_the_search_that_produced_it() -> None:
    _run_node(
        _script("""
(async () => {
    // The hit opens and the query is unchanged: the intent names the row and the query.
    searchQuery.value = 'zana';
    await openMessageSearchResult({ id: 9, chat: { ref: 'chatB' } });
    assert.deepEqual(opened, [['message', 'chatB', 9]]);
    assert.deepEqual(messageHighlight.value, { query: 'zana', messageId: 9 });

    // The chat could not be opened: nothing to mark.
    messageHighlight.value = null; openOutcome = false;
    await openMessageSearchResult({ id: 10, chat: { ref: 'chatC' } });
    assert.equal(messageHighlight.value, null);
    openOutcome = true;

    // The query changed while the navigation ran: the old search does not mark the new one's pane.
    searchQuery.value = 'first';
    const opening = openMessageSearchResult({ id: 11, chat: { ref: 'chatD' } });
    searchQuery.value = 'second';
    await opening;
    assert.equal(messageHighlight.value, null, 'a superseded search must not mark');

    // An empty field still opens the hit (keyboard path) but marks nothing.
    searchQuery.value = '';
    await openMessageSearchResult({ id: 12, chat: { ref: 'chatE' } });
    assert.equal(opened[opened.length - 1][1], 'chatE');
    assert.equal(messageHighlight.value, null);
})().catch(error => { process.stderr.write(`${error.stack}\\n`); process.exitCode = 1; });
""")
    )


def test_a_hit_mark_belongs_to_the_search_that_opened_it() -> None:
    """Clearing or retyping the field takes the mark away; the in-chat filter's own marks stay."""
    _run_node(
        _script("""
(async () => {
    // The field is watched, and the watcher is this function: any change drops a hit mark.
    searchQuery.value = 'zana';
    await openMessageSearchResult({ id: 9, chat: { ref: 'chatB' } });
    assert.deepEqual(messageHighlight.value, { query: 'zana', messageId: 9 });
    dropHitHighlight();
    assert.equal(messageHighlight.value, null, 'a hit mark must not outlive its search');

    // The in-chat filter marks every row and has no message id: its box owns those.
    messageHighlight.value = { query: 'needle', messageId: null };
    dropHitHighlight();
    assert.deepEqual(messageHighlight.value, { query: 'needle', messageId: null });

    // Nothing marked: nothing to do.
    messageHighlight.value = null;
    dropHitHighlight();
    assert.equal(messageHighlight.value, null);
})().catch(error => { process.stderr.write(`${error.stack}\\n`); process.exitCode = 1; });
""")
    )


def test_the_field_watcher_is_wired_to_the_drop() -> None:
    """The behaviour above only reaches the user if the field actually drives it."""
    html = INDEX_HTML.read_text(encoding="utf-8")
    assert "watch(() => searchQuery.value.trim(), dropHitHighlight)" in html


def test_a_search_inside_the_archived_chats_is_headed_as_a_search() -> None:
    html = INDEX_HTML.read_text(encoding="utf-8")
    end = html.index("t('Archived Chats') : t('Back')")
    heading = html[html.rindex("{{", 0, end) + 2 : html.index("}}", end)]
    _run_node(
        f"""
const assert = require('node:assert/strict');
const t = (key) => key;
const heading = (searchActive, filter) => {{ const currentNav = {{ filter }}; return ({heading}); }};
assert.equal(heading(true, 'archived'), 'Search results', 'every chat is searched, not the archived ones');
assert.equal(heading(true, {{ folderId: 1 }}), 'Search results');
assert.equal(heading(false, 'archived'), 'Archived Chats');
assert.equal(heading(false, {{ folderId: 1 }}), 'Back');
"""
    )
