"""Reopening a chat puts the reader back where they left it.

The saved position is one entry per chat and topic in this browser's storage,
kept per login. These tests EXECUTE the page's own open, close, jump, search and
save functions under node, over a small archive and a pane with real geometry.
Each one guards a way the position was lost, or came back when it must not.
"""

import json
import unittest

from page import reading_position_js
from test_frontend_bootstrap import INDEX_HTML, _run_setup_program, _setup_function, _setup_slice

_PRELUDE = """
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
"""

_SLICES = (
    "const STICK_TO_BOTTOM_PX = ",
    "const sortTimeCache = new WeakMap()",
    "const JUMP_OUTLINE_MS = ",
    "const jumpTarget = ref(null)",
    "const jumpDateById = new Map()",
    "let jumpPicking = false",
    "const startViewJump = (",
    "const selectTopic = async (chat, topic, options = {}) =>",
    "const selectChat = async (chat, options = {}) =>",
)
_FUNCTIONS = (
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
)


class TestTheReadingPosition(unittest.TestCase):
    maxDiff = None

    def _run(self, drive: str) -> list:
        html = INDEX_HTML.read_text(encoding="utf-8")
        parts = [_PRELUDE, *(_setup_slice(html, name) for name in _SLICES)]
        parts += [_setup_function(html, name) for name in _FUNCTIONS]
        parts.append(reading_position_js())
        epilogue = (
            "(async () => {\nconst OUT = []\n"
            + drive
            + "\nprint(JSON.stringify(OUT))\nprocess.exit(0)\n"
            + "})().catch((e) => { process.stderr.write(String(e.stack)); process.exit(1) })"
        )
        return _run_setup_program(html, (), "\n".join(parts), epilogue)

    # ---- restore ----------------------------------------------------------

    def test_a_chat_reopens_where_the_reader_left_it(self) -> None:
        out = self._run(
            """
            await selectChat(A)
            await scrollTo(-1230)
            const left = [lowest(), pane.scrollTop]
            await selectChat(B)
            OUT.push(lowest())
            await selectChat(A)
            await sleep(20)
            OUT.push([lowest(), pane.scrollTop], left, jumpTarget.value, URLS.length)
            """
        )
        # Chat B, never read, opens at the newest. Inside the newest page the
        # restore asks for nothing more: three opens, three pages.
        self.assertEqual(out, [400, [387, -1230], [387, -1230], None, 3])

    def test_a_position_outside_the_newest_page_loads_its_window_without_an_outline(self) -> None:
        out = self._run(
            """
            await readTo100()
            OUT.push(saved())
            await selectChat(A)
            await sleep(20)
            OUT.push(lowest(), jumpTarget.value, viewingPinnedWindow.value, TOASTS)
            """
        )
        self.assertEqual(out, [{"a#": 101}, 100, None, True, []])

    def test_another_pane_height_keeps_the_same_message_at_the_lower_edge(self) -> None:
        # A bar above the pane, or a phone on its side, makes the pane shorter.
        out = self._run(
            """
            await selectChat(A)
            await scrollTo(-1200)
            OUT.push(lowest())
            closeChat()
            pane.getBoundingClientRect = () => ({ top: 200, bottom: 500 })
            pane.clientHeight = 300
            await selectChat(A)
            OUT.push(lowest())
            """
        )
        self.assertEqual(out, [388, 388])

    def test_a_reader_at_the_bottom_reopens_at_the_newest_message(self) -> None:
        out = self._run(
            """
            await selectChat(A)
            await scrollTo(-1200)
            await scrollTo(0)
            OUT.push(saved())
            await selectChat(B)
            await selectChat(A)
            OUT.push(lowest())
            """
        )
        self.assertEqual(out, [{"a#": "bottom"}, 400])

    def test_each_topic_has_its_own_position_and_all_messages_shares_the_chats(self) -> None:
        out = self._run(
            """
            await selectTopic(FORUM, { id: 7 })
            await scrollTo(-1000)
            await selectTopic(FORUM, { id: 'all' })
            await scrollTo(-2000)
            await selectTopic(FORUM, { id: 7 })
            OUT.push(lowest())
            await selectTopic(FORUM, { id: 'all' })
            OUT.push(lowest(), saved())
            """
        )
        self.assertEqual(out, [390, 380, {"f#7": 390, "f#": 380}])

    # ---- a slow or failed load is not a position ---------------------------

    def test_leaving_while_the_rows_load_keeps_the_saved_position(self) -> None:
        for leave in ("closeChat()", "await selectChat(B)", "saveCurrentChatPosition()"):
            with self.subTest(leave):
                out = self._run(
                    f"""
                    await readTo100()
                    const request = holdRequest('/api/chats/a/messages?limit=50')
                    const opening = selectChat(A)
                    await request.started
                    {leave}
                    request.release()
                    await opening
                    OUT.push(saved()['a#'])
                    """
                )
                self.assertEqual(out, [101])

    def test_leaving_between_the_newest_page_and_the_saved_window_keeps_the_position(self) -> None:
        # The newest page is on screen, at its bottom, while the window loads.
        for opening in ("selectChat(A)", "selectTopic(A, { id: 'all' })"):
            with self.subTest(opening):
                out = self._run(
                    f"""
                    await readTo100()
                    const request = holdRequest('before_id=102')
                    const opening = {opening}
                    await request.started
                    OUT.push(messages.value.length)
                    saveCurrentChatPosition()
                    closeChat()
                    request.release()
                    await opening
                    OUT.push(saved())
                    """
                )
                self.assertEqual(out, [50, {"a#": 101}])

    def test_a_503_keeps_the_position_and_retry_restores_it(self) -> None:
        out = self._run(
            """
            await readTo100()
            FAIL = () => true
            await selectChat(A)
            saveCurrentChatPosition()
            OUT.push(messages.value.length, messagesLoadError.value, saved())
            FAIL = () => false
            await retryLoadMessages()
            OUT.push(lowest(), saved())
            """
        )
        self.assertEqual(out, [0, "opening", {"a#": 101}, 100, {"a#": 101}])

    def _failed_opening(self, change: str) -> list:
        """Fail the first page, make a change, then retry. The page's own watcher runs."""
        html = INDEX_HTML.read_text(encoding="utf-8")
        start = html.index("watch([isAuthenticated, selectedChat, selectedPaneTopic, ")
        end = html.index("\n                })", start) + len("\n                })")
        return self._run(
            """
            let runWatcher
            const watch = (sources, callback) => {
                let last = sources.map(source => source.value)
                runWatcher = () => {
                    const now = sources.map(source => source.value)
                    if (now.some((value, i) => value !== last[i])) callback()
                    last = now
                }
            }
            """
            + html[start:end]
            + """
            FAIL = () => true
            // As in the page, the watcher sees the new chat before the answer comes.
            ON_REQUEST = async () => runWatcher()
            await selectChat(A)
            OUT.push(messagesLoadError.value)
            """
            + change
            + """
            runWatcher()
            OUT.push(messagesLoadError.value)
            FAIL = () => false
            await retryLoadMessages()
            OUT.push(messages.value.length, messagesLoadError.value)
            """
        )

    def test_a_search_without_hits_keeps_the_failed_opening_and_its_retry(self) -> None:
        out = self._failed_opening("messageSearchQuery.value = 'nothing'")
        self.assertEqual(out, ["opening", "opening", 50, False])

    def test_a_filter_ends_the_failed_opening(self) -> None:
        out = self._failed_opening("editedOnly.value = true")
        self.assertEqual(out[:2], ["opening", False])

    def test_switch_during_stats_skips_the_old_pin_request(self) -> None:
        out = self._run("""
            ON_STATS = async () => {
                ON_STATS = async () => {}
                await selectChat(B)
            }
            await selectChat(A)
            OUT.push(PIN_REQUESTS)
        """)
        self.assertEqual(out, [["b"]])

    def _retry_after_arrival(self, arrival: str) -> None:
        out = self._run(
            """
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
            """
            + _setup_function(INDEX_HTML.read_text(), "const checkForNewMessages = async () =>")
            + "\n"
            + _setup_function(INDEX_HTML.read_text(), "const handleWebSocketMessage = (data) =>")
            + "\n"
            + arrival
            + """
            OUT.push(messages.value.length > 0)
            const retry = URLS.length
            await retryLoadMessages()
            OUT.push(URLS[retry] === URLS[0], lowest(), saved())
            """
        )
        self.assertEqual(out, [True, True, 100, {"a#": 101}])

    def test_retry_after_poll_restores_position(self) -> None:
        self._retry_after_arrival("await checkForNewMessages()")

    def test_retry_after_live_message_restores_position(self) -> None:
        self._retry_after_arrival(
            "handleWebSocketMessage({type: 'new_message', chat_ref: A.ref, message: {id: 400, date: '2026-01-01'}})"
        )

    def test_failed_older_page_waits_for_retry_at_the_same_cursor(self) -> None:
        observer = _setup_function(INDEX_HTML.read_text(encoding="utf-8"), "const setupMessagesScrollObserver = () =>")
        out = self._run(
            observer
            + """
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
            """
        )
        failed, retried, cursor, urls = out
        self.assertEqual(failed, {"requests": 1, "oldest": 351, "page": 1, "more": True, "error": "page"})
        self.assertEqual(retried, {"requests": 2, "oldest": 301, "page": 2, "more": True, "error": False})
        self.assertIn("before_id=351", urls[0])
        self.assertEqual(urls[1], urls[0])
        self.assertEqual(cursor, 301)
        self.assertIn("before_id=301", urls[2])

    def test_a_503_for_the_saved_window_shows_the_newest_page_and_keeps_the_position(self) -> None:
        out = self._run(
            """
            await readTo100()
            FAIL = (url) => url.includes('_id=')
            await selectChat(A)
            OUT.push(lowest())
            await selectChat(B)
            OUT.push(saved()['a#'])
            FAIL = () => false
            await selectChat(A)
            OUT.push(lowest())
            """
        )
        self.assertEqual(out, [400, 101, 100])

    def test_a_pane_the_phone_hides_is_not_a_position(self) -> None:
        out = self._run(
            """
            await selectChat(A)
            await scrollTo(-1200)
            pane.clientHeight = 0
            pane.scrollTop = 0
            saveCurrentChatPosition()
            OUT.push(saved())
            """
        )
        self.assertEqual(out, [{"a#": 388}])

    # ---- the reader's newer action wins -------------------------------------

    def test_a_reader_who_scrolls_while_the_window_loads_keeps_their_place(self) -> None:
        # Also a short scroll, which the bottom snap would still follow.
        for y, expected in ((-900, 391), (-100, 399)):
            with self.subTest(y):
                out = self._run(
                    f"""
                    await readTo100()
                    ON_REQUEST = async (url) => {{ if (url.includes('before_id')) pane.scrollTop = {y} }}
                    ON_STATS = async () => {{ OUT.push(lowest()) }}
                    await selectChat(A)
                    OUT.push(messages.value[0].id)
                    """
                )
                self.assertEqual(out, [expected, 400])

    def test_a_reader_who_scrolls_after_the_restore_is_not_pulled_back(self) -> None:
        out = self._run(
            """
            await selectChat(A)
            await scrollTo(-1200)
            await selectChat(B)
            ON_STATS = async () => { pane.scrollTop = -2500 }
            await selectChat(A)
            await sleep(20)
            OUT.push(lowest())
            """
        )
        self.assertEqual(out, [375])

    def test_a_reply_jump_made_while_the_position_loads_keeps_its_target(self) -> None:
        # The jump's window (102) also holds the saved message, so a late
        # restore would find its row there.
        for jump_target in (102, 250):
            with self.subTest(jump_target):
                out = self._run(
                    f"""
                    await readTo100()
                    const request = holdRequest('before_id=102')
                    const opening = selectChat(A)
                    await request.started
                    await jumpToReply({jump_target})
                    request.release()
                    await opening
                    OUT.push(jumpTarget.value.id, lowest() - {jump_target})
                    """
                )
                # Outlined and centered: two rows show below it.
                self.assertEqual(out, [jump_target, 2])

    def test_a_link_to_a_message_ignores_the_saved_position(self) -> None:
        # The caller of a notification or a link brings its own window.
        out = self._run(
            """
            await readTo100()
            await selectChat(A, { skipInitialLoad: true })
            OUT.push(URLS.length)
            await loadMessagesAroundId(300)
            await sleep(20)
            OUT.push(jumpTarget.value.id, Math.abs(lowest() - 300) < 4)
            closeChat()
            OUT.push(saved()['a#'] > 290)
            """
        )
        self.assertEqual(out, [0, 300, True, True])

    def test_a_search_typed_while_the_position_loads_stops_the_restore(self) -> None:
        out = self._run(
            """
            await readTo100()
            ON_REQUEST = async (url) => { if (url.includes('before_id')) { noteViewPick(); messageSearchQuery.value = 'x' } }
            await selectChat(A)
            OUT.push(messages.value[0].id, saved())
            """
        )
        self.assertEqual(out, [400, {"a#": 101}])

    # ---- the anchor is gone, or hidden --------------------------------------

    def test_a_deleted_anchor_opens_the_newest_page(self) -> None:
        for opening in ("selectChat(A)", "selectTopic(A, { id: 'all' })"):
            with self.subTest(opening):
                out = self._run(
                    f"""
                    await readTo100()
                    GONE.add(101)
                    await {opening}
                    await sleep(20)
                    OUT.push(lowest(), messages.value.length, viewingPinnedWindow.value, hasMoreNewer.value, TOASTS)
                    closeChat()
                    OUT.push(saved())
                    """
                )
                self.assertEqual(out, [400, 50, False, False, [], {"a#": "bottom"}])

    def test_the_restored_window_keeps_the_viewers_hide_filters(self) -> None:
        out = self._run(
            """
            await readTo100()
            SERVICE.add(99).add(103)
            hideService.value = true
            await selectChat(A)
            OUT.push(URLS.every((url) => url.includes('hide_service=1')), messages.value.some((m) => SERVICE.has(m.id)))
            OUT.push(lowest())
            """
        )
        self.assertEqual(out, [True, False, 100])

    def test_an_anchor_the_filters_hide_opens_the_newest_page(self) -> None:
        out = self._run(
            """
            await readTo100()
            SERVICE.add(101)
            hideService.value = true
            await selectChat(A)
            OUT.push(lowest(), viewingPinnedWindow.value)
            """
        )
        self.assertEqual(out, [400, False])

    # ---- logins ---------------------------------------------------------------

    def test_another_login_on_the_same_browser_starts_at_the_newest(self) -> None:
        out = self._run(
            """
            await readTo100()
            currentUsername.value = 'ben'
            await selectChat(A)
            OUT.push(lowest())
            await scrollTo(-1200)
            OUT.push(saved('ana'), saved('ben'))
            """
        )
        self.assertEqual(out, [400, {"a#": 101}, {"a#": 388}])

    def test_signing_out_forgets_the_positions_and_the_page_that_leaves_writes_none(self) -> None:
        for logout_url in ("null", "'https://sso.example/logout'"):
            with self.subTest(logout_url):
                out = self._run(
                    f"""
                    await selectChat(A)
                    await scrollTo(-1200)
                    STORE['viewerChatPositions:ben'] = '{{}}'
                    // A scroll whose save is still waiting when the reader signs out.
                    pane.scrollTop = -1500
                    scheduleChatPositionSave()
                    ON_REQUEST = async () => {{ saveCurrentChatPosition(); await sleep(350) }}
                    LOGOUT_URL = {logout_url}
                    await performLogout()
                    saveCurrentChatPosition()
                    OUT.push(Object.keys(STORE))
                    """
                )
                self.assertEqual(out, [["viewerChatPositions:ben"]])

    def test_a_session_that_ended_writes_nothing(self) -> None:
        for ended in ("isAuthenticated.value = false", "currentUsername.value = ''"):
            with self.subTest(ended):
                out = self._run(
                    f"await selectChat(A)\npane.scrollTop = -1200\n{ended}\nsaveCurrentChatPosition()\nOUT.push(STORE)"
                )
                self.assertEqual(out, [{}])

    def test_signing_out_in_another_tab_stops_the_saves_of_this_one(self) -> None:
        # The other tab's removal is an event here also when nothing was saved yet.
        out = self._run(
            """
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
            """
        )
        self.assertEqual(out, [[], {"a#": 388}])

    # ---- what a save may say ---------------------------------------------------

    def test_a_scroll_just_before_a_search_is_saved_and_one_in_its_hits_is_not(self) -> None:
        out = self._run(
            """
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
            """
        )
        self.assertEqual(out, [{"a#": 388}, {"a#": 388}])

    def test_a_scroll_in_the_hits_is_not_saved_when_the_query_is_replaced(self) -> None:
        # The hits stay on screen after the box is cleared, until the debounce ends.
        for scroll in ("scroll(); messageSearchQuery.value = ''", "messageSearchQuery.value = ''; scroll()"):
            for after in ("messageSearchQuery.value = 'y'\nonChatSearchStart(true)", "await sleep(320)"):
                with self.subTest(scroll=scroll, after=after):
                    out = self._run(
                        f"""
                        await selectChat(A)
                        await scrollTo(-1200)
                        messageSearchQuery.value = 'x'
                        onChatSearchStart(true)
                        const scroll = () => {{ pane.scrollTop = -3000; scheduleChatPositionSave() }}
                        messageSearchDebounceTimer = 1
                        {scroll}
                        {after}
                        OUT.push(saved())
                        messageSearchQuery.value = ''
                        messageSearchDebounceTimer = null
                        await scrollTo(-1500)
                        OUT.push(saved())
                        """
                    )
                    self.assertEqual(out, [{"a#": 388}, {"a#": 385}])

    def test_the_lower_edge_of_an_older_window_is_not_the_bottom_of_the_chat(self) -> None:
        out = self._run(
            """
            await selectChat(A)
            await loadMessagesAroundId(100)
            await scrollTo(0)
            OUT.push(hasMoreNewer.value, saved())
            """
        )
        self.assertEqual(out, [True, {"a#": 150}])

    def test_a_search_or_a_filter_neither_saves_nor_loses_the_position(self) -> None:
        for change in ("messageSearchQuery.value = 'x'", "deletedOnly.value = true", "editedOnly.value = true"):
            with self.subTest(change):
                out = self._run(
                    f"""
                    await selectChat(A)
                    await scrollTo(-1200)
                    {change}
                    await scrollTo(-3000)
                    OUT.push(saved())
                    messageSearchQuery.value = ''
                    deletedOnly.value = editedOnly.value = false
                    await clearChatSearchView()
                    OUT.push(lowest())
                    """
                )
                self.assertEqual(out, [{"a#": 388}, 388])

    def test_an_entry_that_holds_no_message_id_is_ignored(self) -> None:
        entries = [
            {"id": '1"],body,[x="', "offset": 0},
            {"id": "101", "offset": 0},
            {"id": -5, "offset": 0},
            {"id": 1.5, "offset": 0},
            {"id": 101, "offset": None},
            {"id": 101},
            "text",
            None,
            {"atBottom": True},
        ]
        out = self._run(
            f"""
            for (const entry of {json.dumps(entries)}) {{
                STORE['viewerChatPositions:ana'] = JSON.stringify({{ 'a#': entry }})
                await selectChat(A)
                OUT.push([lowest(), URLS.length])
                closeChat()
                URLS.length = 0
            }}
            for (const text of ['not json', '[]', '5', 'null']) {{
                STORE['viewerChatPositions:ana'] = text
                await selectChat(A)
                OUT.push([lowest(), URLS.length])
                closeChat()
                URLS.length = 0
            }}
            """
        )
        self.assertEqual(out, [[400, 1]] * 13)

    def test_the_browser_keeps_the_200_chats_read_last(self) -> None:
        out = self._run(
            """
            const all = {}
            for (let i = 0; i < 200; i++) all[`old${i}#`] = { atBottom: true, updated: i + 1 }
            STORE['viewerChatPositions:ana'] = JSON.stringify(all)
            await selectChat(A)
            await scrollTo(-1200)
            const keys = Object.keys(saved())
            OUT.push(keys.length, keys.includes('old0#'), keys.includes('old1#'), keys.includes('a#'))
            """
        )
        self.assertEqual(out, [200, False, True, True])


def test_scrolling_and_leaving_the_page_save_the_position() -> None:
    html = INDEX_HTML.read_text(encoding="utf-8")
    assert "scheduleChatPositionSave()" in _setup_function(html, "const handleScroll = (e) =>")
    assert "window.addEventListener('pagehide', saveCurrentChatPosition)" in html
    assert "window.addEventListener('storage', onChatPositionsStorage)" in html
    assert "watch(messageSearchActive, onChatSearchStart, { flush: 'sync' })" in html
    assert "chatPositionsForgotten = false" in _setup_function(html, "const startSession = (data, role) =>")


if __name__ == "__main__":
    unittest.main()
