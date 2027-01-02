// SPDX-License-Identifier: GPL-3.0-or-later
use ta_web_tests::*;

fn run(drive: &str) -> Value {
    let slices = &[
        "const STICK_TO_BOTTOM_PX = ",
        "const sortTimeCache = new WeakMap()",
        "const JUMP_OUTLINE_MS = ",
        "const jumpTarget = ref(null)",
        "const jumpDateById = new Map()",
        "let jumpPicking = false",
        "const startViewJump = (",
        "const selectTopic = async (chat, topic, options = {}) =>",
        "const selectChat = async (chat, options = {}) =>",
    ];
    let functions = &[
        "const messageSortTime = (msg) =>",
        "const compareMessagesDesc = (a, b) =>",
        "const messageCursor = (msg) =>",
        "const newestLoadedMessage = () =>",
        "const oldestMessageFrom = (messageList) =>",
        "const updateOldestMessageCursor = (loadedMessages) =>",
        "const isNearMessageBottom = (container) =>",
        "const activeTopicId = () =>",
        "const markJumpTarget = (msgId) =>",
        "const noteViewPick = () =>",
        "const viewTicket = () =>",
        "const scrollToMessage = (msgId, instant = false, hold = false) =>",
        "const jumpToReply = async (",
        "const scrollToBottom = (immediate = false) =>",
        "const scrollToLatest = async () =>",
        "const loadMessages = async () =>",
        "const retryLoadMessages = async () =>",
        "const loadMessagesAroundId = async (",
        "const closeChat = () =>",
        "const clearChatSearchView = async (",
        "const performLogout = async () =>",
    ];
    let mut parts = vec![
        r"
const print = console.log
console.log = () => {}
console.error = () => {}
console.warn = () => {}
const ref = (value) => ({ value })
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms))
const nextTick = async (fn) => { await null; return fn?.() }
const requestAnimationFrame = (fn) => setTimeout(fn, 1)

// The archive: every chat has messages 1 to 400. GONE and SERVICE are ids.
const GONE = new Set()
const SERVICE = new Set()
let ON_REQUEST = async () => {}
// Block exactly the next matching request, letting competing requests finish.
const holdRequest = (part) => {
    let arrive, release
    const started = new Promise(resolve => { arrive = resolve })
    const response = new Promise(resolve => { release = resolve })
    ON_REQUEST = url => {
        if (!url.includes(part)) return
        ON_REQUEST = async () => {}
        arrive()
        return response
    }
    return { started, release }
}
let FAIL = () => false
let LOGOUT_URL = null
const URLS = []
const fetch = async (url) => {
    URLS.push(url)
    await ON_REQUEST(url)
    if (FAIL(url)) return { ok: false, status: 503 }
    if (url === '/api/logout') return { ok: true, json: async () => ({ logout_url: LOGOUT_URL }) }
    const query = new URL(url, 'https://archive.example').searchParams
    let ids = Array.from({ length: 400 }, (_, i) => 400 - i).filter((id) => !GONE.has(id))
    if (query.get('hide_service')) ids = ids.filter((id) => !SERVICE.has(id))
    if (query.has('before_id')) ids = ids.filter((id) => id < Number(query.get('before_id')))
    if (query.has('after_id')) ids = ids.filter((id) => id > Number(query.get('after_id'))).slice(-50)
    const rows = ids.slice(0, 50).map(id => ({ id, date: new Date(id * 1000).toISOString() }))
    return { ok: true, status: 200, json: async () => rows }
}

// Rows of 100 px in a pane of 500, newest at the bottom: scrollTop 0 is the
// newest row and a reader further up has a negative one.
const messages = ref([])
const pane = {
    y: 0, clientHeight: 500,
    get scrollTop() { return Math.max(this.y, -Math.max(0, messages.value.length * 100 - 500)) },
    set scrollTop(y) { this.y = Math.min(0, y); this.y = this.scrollTop },
    getBoundingClientRect: () => ({ top: 0, bottom: 500 }),
    querySelectorAll: () => messages.value.map((m) => row(m.id)),
}
const row = (id) => ({
    dataset: { msgId: String(id) }, querySelector: () => null,
    getBoundingClientRect() {
        const bottom = 500 - messages.value.findIndex((m) => m.id === id) * 100 - pane.scrollTop
        return { top: bottom - 100, bottom, height: 100 }
    },
    scrollIntoView() { pane.scrollTop += this.getBoundingClientRect().top - 200 },
})
const messagesContainer = ref(pane)
const findMessageElement = (id) => messages.value.some((m) => m.id === Number(id)) ? row(Number(id)) : null
const sortedMessages = messages
const lowest = () => {
    const seen = messages.value.map((m) => row(m.id)).filter((el) => el.getBoundingClientRect().bottom <= 500)
    return seen.length ? Number(seen[0].dataset.msgId) : null
}
// A reader's own scroll, and the save its pause ends in.
const scrollTo = async (y) => { pane.scrollTop = y; scheduleChatPositionSave(); await sleep(320) }

const STORE = {}
const localStorage = {
    getItem: (key) => STORE[key] ?? null,
    setItem: (key, value) => { STORE[key] = String(value) },
    removeItem: (key) => { delete STORE[key] },
}
const window = { matchMedia: () => ({ matches: true }), location: { assign: () => {}, reload: () => {} } }
const isAuthenticated = ref(true)
const currentUsername = ref('ana')
const userRole = ref('viewer')
const showAdminPanel = ref(false)
let signingOut = false
const unsubscribeFromPush = async () => {}

const selectedChat = ref(null)
const selectedPaneTopic = ref(null)
const messageSearchQuery = ref('')
const deletedOnly = ref(false)
const editedOnly = ref(false)
const messageFilterOn = () => deletedOnly.value || editedOnly.value
const messageSearchActive = () => Boolean(messageSearchQuery.value.trim())
const chatSearchPanelOn = () => messageSearchActive() || messageFilterOn()
const chatStats = ref(null)
const pinnedMessages = ref([])
const currentPinnedIndex = ref(0)
const showPinnedOnly = ref(false)
const showMediaGallery = ref(false)
const showInfoPanel = ref(false)
const chatSearchOpen = ref(false)
const selectedMessage = ref(null)
const messageHighlight = ref(null)
const showScrollToBottom = ref(false)
const unseenMessageCount = ref(0)
const navStack = ref([])
const loading = ref(false)
const page = ref(0)
const hasMore = ref(true)
const hasMoreNewer = ref(false)
const viewingPinnedWindow = ref(false)
const messagesLoadError = ref(false)
const messageWindowIsContiguous = ref(false)
const loadMoreSentinel = ref(null)
const loadNewerSentinel = ref(null)
let messagesScrollObserver = null
let messagesNewerObserver = null
let messageSearchDebounceTimer = null
let galleryReturnState = null
let oldestMessageCursor = null
let newestMessageId = null
let newestMessageCursor = null
let chatVersion = 0
let viewEpoch = 0
let heldLink = null
const holdLink = () => {}
let stopHoldingJumpTarget = () => {}
const explicitJumpRows = new WeakSet()
const openDeletedMessages = ref({})
const isDeletedFolded = () => false
const hideService = ref(false)
const viewerFilterParams = () => hideService.value ? '&hide_service=1' : ''
const resetMessagePagination = () => {
    page.value = 0; hasMore.value = true; hasMoreNewer.value = false
    oldestMessageCursor = null
    viewingPinnedWindow.value = false; messagesLoadError.value = false
}
const moment = { utc: date => {
    const time = Date.parse(date)
    return { isValid: () => Number.isFinite(time), valueOf: () => time }
} }
const newestLoadedMessageId = () => messages.value[0]?.id ?? null
const upsertMessages = (rows) => { messages.value = [...messages.value, ...rows] }
const syncPendingMediaNotice = () => {}
const resetPendingMediaNotice = () => {}
const resetChatSearchState = () => {}
const dropChatSearch = () => { messageSearchQuery.value = '' }
const keepChatSearch = () => {}
const stopMessageRefresh = () => {}
const startMessageRefresh = () => {}
const setupMessagesScrollObserver = () => {}
const openForumTopics = async () => {}
const TOASTS = []
const showToast = (text) => TOASTS.push(text)
const t = (text) => text
// The stats answer after the rows are on screen.
let ON_STATS = async () => {}
const loadChatStats = async () => { await ON_STATS() }
const PIN_REQUESTS = []
const loadPinnedMessages = async ref => PIN_REQUESTS.push(ref)
const A = { ref: 'a' }
const B = { ref: 'b' }
const FORUM = { ref: 'f' }
const saved = (user = 'ana') => {
    const all = JSON.parse(STORE[`viewerChatPositions:${user}`] || '{}')
    return Object.fromEntries(Object.entries(all).map(([key, pos]) => [key, pos.atBottom ? 'bottom' : pos.id]))
}
// Read chat A up to message 100, far outside the newest page, and leave it.
const readTo100 = async () => {
    await selectChat(A)
    await loadMessagesAroundId(100)
    await scrollTo(-messages.value.findIndex((m) => m.id === 100) * 100 + 30)
    closeChat()
    URLS.length = 0
}
",
    ];
    parts.extend(slices.iter().map(|name| setup_slice(&HTML, name)));
    parts.extend(functions.iter().map(|name| setup_function(&HTML, name)));
    parts.push(reading_position_js());
    let epilogue = [
        "(async () => {\nconst OUT = []\n",
        drive,
        "\nprint(JSON.stringify(OUT))\nprocess.exit(0)\n",
        "})().catch((e) => { process.stderr.write(String(e.stack)); process.exit(1) })",
    ]
    .concat();
    run_setup_program(&HTML, &[], &parts.join("\n"), &epilogue)
}

fn failed_opening(change: &str) -> Value {
    let end = "\n                })";
    let watcher = cut(
        &HTML,
        "watch([isAuthenticated, selectedChat, selectedPaneTopic, ",
        end,
    );
    run(&[
        concat!(
            r"
            let runWatcher
            const watch = (sources, callback) => {
                let last = sources.map(source => source.value)
                runWatcher = () => {
                    const now = sources.map(source => source.value)
                    if (now.some((value, i) => value !== last[i])) callback()
                    last = now
                }
            }
",
            "            "
        ),
        watcher,
        end,
        concat!(
            r"
            FAIL = () => true
            // As in the page, the watcher sees the new chat before the answer comes.
            ON_REQUEST = async () => runWatcher()
            await selectChat(A)
            OUT.push(messagesLoadError.value)
",
            "            "
        ),
        change,
        concat!(
            r"
            runWatcher()
            OUT.push(messagesLoadError.value)
            FAIL = () => false
            await retryLoadMessages()
            OUT.push(messages.value.length, messagesLoadError.value)
",
            "            "
        ),
    ]
    .concat())
}

fn retry_after_arrival(arrival: &str) {
    let out = run(&[
        concat!(
            r"
            await readTo100()
            FAIL = () => true
            await selectChat(A)
            FAIL = () => false
            const hidePendingMedia = ref(false), hideServiceMessages = ref(false)
            const notificationPermission = ref('denied')
            const messageBelongsToCurrentTopic = () => true
            const messageIdKey = m => String(m.id)
            const sortedLoadedMessages = messages
            let isRefreshing = false
",
            "            "
        ),
        setup_function(&HTML, "const checkForNewMessages = async () =>"),
        "\n",
        setup_function(&HTML, "const handleWebSocketMessage = (data) =>"),
        "\n",
        arrival,
        concat!(
            r"
            OUT.push(messages.value.length > 0)
            const retry = URLS.length
            await retryLoadMessages()
            OUT.push(URLS[retry] === URLS[0], lowest(), saved())
",
            "            "
        ),
    ]
    .concat());
    assert_eq!(out, json!([true,true,100,{"a#":101}]));
}

#[test]
fn a_chat_reopens_where_the_reader_left_it() {
    assert_eq!(
        run(concat!(
            r"
            await selectChat(A)
            await scrollTo(-1230)
            const left = [lowest(), pane.scrollTop]
            await selectChat(B)
            OUT.push(lowest())
            await selectChat(A)
            await sleep(20)
            OUT.push([lowest(), pane.scrollTop], left, jumpTarget.value, URLS.length)
",
            "            "
        )),
        json!([400, [387, -1230], [387, -1230], null, 3])
    );
}

#[test]
fn a_position_outside_the_newest_page_loads_its_window_without_an_outline() {
    assert_eq!(
        run(concat!(
            r"
            await readTo100()
            OUT.push(saved())
            await selectChat(A)
            await sleep(20)
            OUT.push(lowest(), jumpTarget.value, viewingPinnedWindow.value, TOASTS)
",
            "            "
        )),
        json!([{"a#": 101}, 100, null, true, []])
    );
}

#[test]
fn another_pane_height_keeps_the_same_message_at_the_lower_edge() {
    assert_eq!(
        run(concat!(
            r"
            await selectChat(A)
            await scrollTo(-1200)
            OUT.push(lowest())
            closeChat()
            pane.getBoundingClientRect = () => ({ top: 200, bottom: 500 })
            pane.clientHeight = 300
            await selectChat(A)
            OUT.push(lowest())
",
            "            "
        )),
        json!([388, 388])
    );
}

#[test]
fn a_reader_at_the_bottom_reopens_at_the_newest_message() {
    assert_eq!(
        run(concat!(
            r"
            await selectChat(A)
            await scrollTo(-1200)
            await scrollTo(0)
            OUT.push(saved())
            await selectChat(B)
            await selectChat(A)
            OUT.push(lowest())
",
            "            "
        )),
        json!([{"a#": "bottom"}, 400])
    );
}

#[test]
fn each_topic_has_its_own_position_and_all_messages_shares_the_chats() {
    assert_eq!(
        run(concat!(
            r"
            await selectTopic(FORUM, { id: 7 })
            await scrollTo(-1000)
            await selectTopic(FORUM, { id: 'all' })
            await scrollTo(-2000)
            await selectTopic(FORUM, { id: 7 })
            OUT.push(lowest())
            await selectTopic(FORUM, { id: 'all' })
            OUT.push(lowest(), saved())
",
            "            "
        )),
        json!([390, 380, {"f#7": 390, "f#": 380}])
    );
}

fn leaving_while_the_rows_load_keeps_the_saved_position(leave: &str) {
    let out = run(&concat!(
        r"
                    await readTo100()
                    const request = holdRequest('/api/chats/a/messages?limit=50')
                    const opening = selectChat(A)
                    await request.started
                    TEST_LEAVE
                    request.release()
                    await opening
                    OUT.push(saved()['a#'])
",
        "                    "
    )
    .replace("TEST_LEAVE", leave));
    assert_eq!(out, json!([101]));
}

cases!(
    leaving_while_the_rows_load_keeps_the_saved_position,
    close("closeChat()"),
    switch("await selectChat(B)"),
    save("saveCurrentChatPosition()"),
);

fn leaving_between_the_newest_page_and_the_saved_window_keeps_the_position(opening: &str) {
    let out = run(&concat!(
        r"
                    await readTo100()
                    const request = holdRequest('before_id=102')
                    const opening = TEST_OPENING
                    await request.started
                    OUT.push(messages.value.length)
                    saveCurrentChatPosition()
                    closeChat()
                    request.release()
                    await opening
                    OUT.push(saved())
",
        "                    "
    )
    .replace("TEST_OPENING", opening));
    assert_eq!(out, json!([50, {"a#": 101}]));
}

cases!(
    leaving_between_the_newest_page_and_the_saved_window_keeps_the_position,
    chat("selectChat(A)"),
    topic("selectTopic(A, { id: 'all' })"),
);

#[test]
fn a_503_keeps_the_position_and_retry_restores_it() {
    assert_eq!(
        run(concat!(
            r"
            await readTo100()
            FAIL = () => true
            await selectChat(A)
            saveCurrentChatPosition()
            OUT.push(messages.value.length, messagesLoadError.value, saved())
            FAIL = () => false
            await retryLoadMessages()
            OUT.push(lowest(), saved())
",
            "            "
        )),
        json!([0, "opening", {"a#": 101}, 100, {"a#": 101}])
    );
}

#[test]
fn a_search_without_hits_keeps_the_failed_opening_and_its_retry() {
    assert_eq!(
        failed_opening("messageSearchQuery.value = 'nothing'"),
        json!(["opening", "opening", 50, false])
    );
}

#[test]
fn a_filter_ends_the_failed_opening() {
    let out = failed_opening("editedOnly.value = true");
    assert_eq!(
        &out.as_array().unwrap()[..2],
        json!(["opening", false]).as_array().unwrap()
    );
}

#[test]
fn switch_during_stats_skips_the_old_pin_request() {
    assert_eq!(
        run(concat!(
            r"
            ON_STATS = async () => {
                ON_STATS = async () => {}
                await selectChat(B)
            }
            await selectChat(A)
            OUT.push(PIN_REQUESTS)
",
            "        "
        )),
        json!([["b"]])
    );
}

#[test]
fn retry_after_poll_restores_position() {
    retry_after_arrival("await checkForNewMessages()");
}

#[test]
fn retry_after_live_message_restores_position() {
    retry_after_arrival(
        "handleWebSocketMessage({type: 'new_message', chat_ref: A.ref, message: {id: 400, date: '2026-01-01'}})",
    );
}

#[test]
fn failed_older_page_waits_for_retry_at_the_same_cursor() {
    let observer = setup_function(&HTML, "const setupMessagesScrollObserver = () =>");
    let out = run(&[
        observer,
        concat!(
            r"
            const updateFloatingDate = () => {}
            class IntersectionObserver {
                constructor(callback) { this.callback = callback }
                observe() {}
            }
            await selectChat(A)
            setupMessagesScrollObserver()
            URLS.length = 0
            FAIL = () => true
            for (let i = 0; i < 3; i++) {
                messagesScrollObserver.callback([{ isIntersecting: true }])
                await sleep(0)
            }
            const state = () => ({ requests: URLS.length, oldest: messages.value.at(-1).id,
                page: page.value, more: hasMore.value, error: messagesLoadError.value })
            OUT.push(state())
            FAIL = () => false
            await retryLoadMessages()
            OUT.push(state(), oldestMessageCursor.id)
            messagesScrollObserver.callback([{ isIntersecting: true }])
            await sleep(0)
            OUT.push(URLS)
",
            "            "
        ),
    ]
    .concat());
    let [failed, retried, cursor, urls] = out.as_array().unwrap().as_slice() else {
        panic!("{out}")
    };
    assert_eq!(
        failed,
        &json!({"requests":1,"oldest":351,"page":1,"more":true,"error":"page"})
    );
    assert_eq!(
        retried,
        &json!({"requests":2,"oldest":301,"page":2,"more":true,"error":false})
    );
    assert!(urls[0].as_str().unwrap().contains("before_id=351"));
    assert_eq!(urls[1], urls[0]);
    assert_eq!(cursor, 301);
    assert!(urls[2].as_str().unwrap().contains("before_id=301"));
}

#[test]
fn a_503_for_the_saved_window_shows_the_newest_page_and_keeps_the_position() {
    assert_eq!(
        run(concat!(
            r"
            await readTo100()
            FAIL = (url) => url.includes('_id=')
            await selectChat(A)
            OUT.push(lowest())
            await selectChat(B)
            OUT.push(saved()['a#'])
            FAIL = () => false
            await selectChat(A)
            OUT.push(lowest())
",
            "            "
        )),
        json!([400, 101, 100])
    );
}

#[test]
fn a_pane_the_phone_hides_is_not_a_position() {
    assert_eq!(
        run(concat!(
            r"
            await selectChat(A)
            await scrollTo(-1200)
            pane.clientHeight = 0
            pane.scrollTop = 0
            saveCurrentChatPosition()
            OUT.push(saved())
",
            "            "
        )),
        json!([{"a#": 388}])
    );
}

fn a_reader_who_scrolls_while_the_window_loads_keeps_their_place(y: i32, expected: i32) {
    let out = run(&concat!(
        r"
                    await readTo100()
                    ON_REQUEST = async (url) => { if (url.includes('before_id')) pane.scrollTop = TEST_Y }
                    ON_STATS = async () => { OUT.push(lowest()) }
                    await selectChat(A)
                    OUT.push(messages.value[0].id)
",
        "                    "
    )
    .replace("TEST_Y", &y.to_string()));
    assert_eq!(out, json!([expected, 400]));
}

cases!(
    a_reader_who_scrolls_while_the_window_loads_keeps_their_place,
    up_900(-900, 391),
    up_100(-100, 399),
);

#[test]
fn a_reader_who_scrolls_after_the_restore_is_not_pulled_back() {
    assert_eq!(
        run(concat!(
            r"
            await selectChat(A)
            await scrollTo(-1200)
            await selectChat(B)
            ON_STATS = async () => { pane.scrollTop = -2500 }
            await selectChat(A)
            await sleep(20)
            OUT.push(lowest())
",
            "            "
        )),
        json!([375])
    );
}

fn a_reply_jump_made_while_the_position_loads_keeps_its_target(jump_target: i32) {
    let out = run(&concat!(
        r"
                    await readTo100()
                    const request = holdRequest('before_id=102')
                    const opening = selectChat(A)
                    await request.started
                    await jumpToReply(TEST_JUMP_TARGET)
                    request.release()
                    await opening
                    OUT.push(jumpTarget.value.id, lowest() - TEST_JUMP_TARGET)
",
        "                    "
    )
    .replace("TEST_JUMP_TARGET", &jump_target.to_string()));
    assert_eq!(out, json!([jump_target, 2]));
}

cases!(
    a_reply_jump_made_while_the_position_loads_keeps_its_target,
    nearby(102),
    distant(250),
);

#[test]
fn a_link_to_a_message_ignores_the_saved_position() {
    assert_eq!(
        run(concat!(
            r"
            await readTo100()
            await selectChat(A, { skipInitialLoad: true })
            OUT.push(URLS.length)
            await loadMessagesAroundId(300)
            await sleep(20)
            OUT.push(jumpTarget.value.id, Math.abs(lowest() - 300) < 4)
            closeChat()
            OUT.push(saved()['a#'] > 290)
",
            "            "
        )),
        json!([0, 300, true, true])
    );
}

#[test]
fn a_search_typed_while_the_position_loads_stops_the_restore() {
    assert_eq!(
        run(concat!(
            r"
            await readTo100()
            ON_REQUEST = async (url) => { if (url.includes('before_id')) { noteViewPick(); messageSearchQuery.value = 'x' } }
            await selectChat(A)
            OUT.push(messages.value[0].id, saved())
",
            "            "
        )),
        json!([400, {"a#": 101}])
    );
}

fn a_deleted_anchor_opens_the_newest_page(opening: &str) {
    let out = run(&concat!(
        r"
                    await readTo100()
                    GONE.add(101)
                    await TEST_OPENING
                    await sleep(20)
                    OUT.push(lowest(), messages.value.length, viewingPinnedWindow.value, hasMoreNewer.value, TOASTS)
                    closeChat()
                    OUT.push(saved())
",
        "                    "
    )
    .replace("TEST_OPENING", opening));
    assert_eq!(out, json!([400, 50, false, false, [], {"a#": "bottom"}]));
}

cases!(
    a_deleted_anchor_opens_the_newest_page,
    chat("selectChat(A)"),
    topic("selectTopic(A, { id: 'all' })"),
);

#[test]
fn the_restored_window_keeps_the_viewers_hide_filters() {
    assert_eq!(
        run(concat!(
            r"
            await readTo100()
            SERVICE.add(99).add(103)
            hideService.value = true
            await selectChat(A)
            OUT.push(URLS.every((url) => url.includes('hide_service=1')), messages.value.some((m) => SERVICE.has(m.id)))
            OUT.push(lowest())
",
            "            "
        )),
        json!([true, false, 100])
    );
}

#[test]
fn an_anchor_the_filters_hide_opens_the_newest_page() {
    assert_eq!(
        run(concat!(
            r"
            await readTo100()
            SERVICE.add(101)
            hideService.value = true
            await selectChat(A)
            OUT.push(lowest(), viewingPinnedWindow.value)
",
            "            "
        )),
        json!([400, false])
    );
}

#[test]
fn another_login_on_the_same_browser_starts_at_the_newest() {
    assert_eq!(
        run(concat!(
            r"
            await readTo100()
            currentUsername.value = 'ben'
            await selectChat(A)
            OUT.push(lowest())
            await scrollTo(-1200)
            OUT.push(saved('ana'), saved('ben'))
",
            "            "
        )),
        json!([400, {"a#": 101}, {"a#": 388}])
    );
}

fn signing_out_forgets_the_positions_and_the_page_that_leaves_writes_none(logout_url: &str) {
    let out = run(&concat!(
        r"
                    await selectChat(A)
                    await scrollTo(-1200)
                    STORE['viewerChatPositions:ben'] = '{}'
                    // A scroll whose save is still waiting when the reader signs out.
                    pane.scrollTop = -1500
                    scheduleChatPositionSave()
                    ON_REQUEST = async () => { saveCurrentChatPosition(); await sleep(350) }
                    LOGOUT_URL = TEST_LOGOUT_URL
                    await performLogout()
                    saveCurrentChatPosition()
                    OUT.push(Object.keys(STORE))
",
        "                    "
    )
    .replace("TEST_LOGOUT_URL", logout_url));
    assert_eq!(out, json!([["viewerChatPositions:ben"]]));
}

cases!(
    signing_out_forgets_the_positions_and_the_page_that_leaves_writes_none,
    local("null"),
    sso("'https://sso.example/logout'"),
);

fn a_session_that_ended_writes_nothing(ended: &str) {
    let out = run(&r"await selectChat(A)
pane.scrollTop = -1200
TEST_ENDED
saveCurrentChatPosition()
OUT.push(STORE)"
        .replace("TEST_ENDED", ended));
    assert_eq!(out, json!([{}]));
}

cases!(
    a_session_that_ended_writes_nothing,
    signed_out("isAuthenticated.value = false"),
    cleared_user("currentUsername.value = ''"),
);

#[test]
fn signing_out_in_another_tab_stops_the_saves_of_this_one() {
    assert_eq!(
        run(concat!(
            r"
            const events = []
            localStorage.setItem = (key, value) => {
                if (STORE[key] !== value) events.push({ key, newValue: value })
                STORE[key] = value
            }
            localStorage.removeItem = (key) => {
                if (key in STORE) events.push({ key, newValue: null })
                delete STORE[key]
            }
            await selectChat(A)
            forgetChatPositions()
            events.splice(0).forEach(onChatPositionsStorage)
            pane.scrollTop = -1200
            saveCurrentChatPosition(new Object())
            OUT.push(Object.keys(STORE))
            // The same login is back in the other tab, and saves there.
            onChatPositionsStorage({ key: 'viewerChatPositions:ana', newValue: '{}' })
            onChatPositionsStorage({ key: 'viewerChatPositions:ben', newValue: null })
            saveCurrentChatPosition()
            OUT.push(saved())
",
            "            "
        )),
        json!([[], {"a#": 388}])
    );
}

#[test]
fn a_scroll_just_before_a_search_is_saved_and_one_in_its_hits_is_not() {
    assert_eq!(
        run(concat!(
            r"
            await selectChat(A)
            pane.scrollTop = -1200
            scheduleChatPositionSave()
            messageSearchQuery.value = 'x'
            onChatSearchStart(true)
            OUT.push(saved())
            pane.scrollTop = -3000
            onChatSearchStart(true)
            saveCurrentChatPosition(new Object())
            OUT.push(saved())
",
            "            "
        )),
        json!([{"a#": 388}, {"a#": 388}])
    );
}

fn a_scroll_in_the_hits_is_not_saved_when_the_query_is_replaced(scroll: &str, after: &str) {
    let out = run(&concat!(
        r"
                        await selectChat(A)
                        await scrollTo(-1200)
                        messageSearchQuery.value = 'x'
                        onChatSearchStart(true)
                        const scroll = () => { pane.scrollTop = -3000; scheduleChatPositionSave() }
                        messageSearchDebounceTimer = 1
                        TEST_SCROLL
                        TEST_AFTER
                        OUT.push(saved())
                        messageSearchQuery.value = ''
                        messageSearchDebounceTimer = null
                        await scrollTo(-1500)
                        OUT.push(saved())
",
        "                        "
    )
    .replace("TEST_SCROLL", scroll)
    .replace("TEST_AFTER", after));
    assert_eq!(out, json!([{"a#": 388}, {"a#": 385}]));
}

cases!(
    a_scroll_in_the_hits_is_not_saved_when_the_query_is_replaced,
    scroll_first_replace(
        "scroll(); messageSearchQuery.value = ''",
        "messageSearchQuery.value = 'y'\nonChatSearchStart(true)"
    ),
    scroll_first_wait(
        "scroll(); messageSearchQuery.value = ''",
        "await sleep(320)"
    ),
    clear_first_replace(
        "messageSearchQuery.value = ''; scroll()",
        "messageSearchQuery.value = 'y'\nonChatSearchStart(true)"
    ),
    clear_first_wait(
        "messageSearchQuery.value = ''; scroll()",
        "await sleep(320)"
    ),
);

#[test]
fn the_lower_edge_of_an_older_window_is_not_the_bottom_of_the_chat() {
    assert_eq!(
        run(concat!(
            r"
            await selectChat(A)
            await loadMessagesAroundId(100)
            await scrollTo(0)
            OUT.push(hasMoreNewer.value, saved())
",
            "            "
        )),
        json!([true, {"a#": 150}])
    );
}

fn a_search_or_a_filter_neither_saves_nor_loses_the_position(change: &str) {
    let out = run(&concat!(
        r"
                    await selectChat(A)
                    await scrollTo(-1200)
                    TEST_CHANGE
                    await scrollTo(-3000)
                    OUT.push(saved())
                    messageSearchQuery.value = ''
                    deletedOnly.value = editedOnly.value = false
                    await clearChatSearchView()
                    OUT.push(lowest())
",
        "                    "
    )
    .replace("TEST_CHANGE", change));
    assert_eq!(out, json!([{"a#": 388}, 388]));
}

cases!(
    a_search_or_a_filter_neither_saves_nor_loses_the_position,
    query("messageSearchQuery.value = 'x'"),
    deleted("deletedOnly.value = true"),
    edited("editedOnly.value = true"),
);

#[test]
fn an_entry_that_holds_no_message_id_is_ignored() {
    let entries = json!([{"id": "1\"],body,[x=\"", "offset": 0}, {"id": "101", "offset": 0}, {"id": -5, "offset": 0}, {"id": 1.5, "offset": 0}, {"id": 101, "offset": null}, {"id": 101}, "text", null, {"atBottom": true}]);
    let drive = concat!(
        r"
            for (const entry of INVALID_ENTRIES) {
                STORE['viewerChatPositions:ana'] = JSON.stringify({ 'a#': entry })
                await selectChat(A)
                OUT.push([lowest(), URLS.length])
                closeChat()
                URLS.length = 0
            }
            for (const text of ['not json', '[]', '5', 'null']) {
                STORE['viewerChatPositions:ana'] = text
                await selectChat(A)
                OUT.push([lowest(), URLS.length])
                closeChat()
                URLS.length = 0
            }
",
        "            "
    )
    .replace("INVALID_ENTRIES", &dumps(&entries));
    assert_eq!(run(&drive), json!([[400, 1]; 13].as_slice()));
}

#[test]
fn the_browser_keeps_the_200_chats_read_last() {
    assert_eq!(
        run(concat!(
            r"
            const all = {}
            for (let i = 0; i < 200; i++) all[`old${i}#`] = { atBottom: true, updated: i + 1 }
            STORE['viewerChatPositions:ana'] = JSON.stringify(all)
            await selectChat(A)
            await scrollTo(-1200)
            const keys = Object.keys(saved())
            OUT.push(keys.length, keys.includes('old0#'), keys.includes('old1#'), keys.includes('a#'))
",
            "            "
        )),
        json!([200, false, true, true])
    );
}

#[test]
fn scrolling_and_leaving_the_page_save_the_position() {
    assert!(
        setup_function(&HTML, "const handleScroll = (e) =>").contains("scheduleChatPositionSave()")
    );
    contains(
        &HTML,
        &[
            "window.addEventListener('pagehide', saveCurrentChatPosition)",
            "window.addEventListener('storage', onChatPositionsStorage)",
            "watch(messageSearchActive, onChatSearchStart, { flush: 'sync' })",
        ],
    );
    assert!(
        setup_function(&HTML, "const startSession = (data, role) =>")
            .contains("chatPositionsForgotten = false")
    );
}
