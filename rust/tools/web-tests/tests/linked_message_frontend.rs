// SPDX-License-Identifier: GPL-3.0-or-later
use ta_web_tests::*;

fn link_state() -> String {
    [
        r"
const STORE = {}
const sessionStorage = {
    getItem: (key) => STORE[key] ?? null,
    setItem: (key, value) => { STORE[key] = String(value) },
    removeItem: (key) => { delete STORE[key] },
}
",
        setup_slice(&HTML, "const heldLinkKey = "),
        setup_slice(&HTML, "const holdLink = (link) =>"),
        setup_function(&HTML, "const takeLinkFromUrl = () =>"),
        "",
        "const reload = (url) => { location = new URL(url); heldLink = null; takeLinkFromUrl() }",
    ]
    .join("\n")
}

fn jump_state(reference: &str) -> String {
    [
        "const ref = ",
        reference,
        "\n",
        setup_slice(&HTML, "const JUMP_OUTLINE_MS = "),
        "\n",
        setup_slice(&HTML, "const jumpTarget = ref(null)"),
        "\n",
        setup_slice(&HTML, "const markJumpTarget = (msgId) =>"),
        "\n",
        setup_slice(&HTML, "const isJumpTarget = (msgId) =>"),
        "\n",
    ]
    .concat()
}

fn initial_view(setup: &str, drive: &str) -> Value {
    run_setup_program(
        &HTML,
        &[
            "const linkedMessageMissing = async (chatRef, messageId) =>",
            "const openLinkedMessage = async () =>",
        ],
        &[
            r"
const print = console.log
console.log = () => {}
let location = new URL('https://archive.example/?chat=target&msg=42&keep=1')
const history = { state: { tab: 1 }, replaceState(state, _, url) { this.state = state; location = new URL(url) } }
const EVENTS = []
const TOASTS = []
const showToast = (message) => { TOASTS.push(message) }
const t = (key, params) => key.replace(/\{(\w+)\}/g, (match, name) => params && params[name] != null ? String(params[name]) : match)
const selectedChat = { value: null }
const currentNav = { value: { type: 'chatList' } }
const later = (name) => new Promise((resolve) => setTimeout(() => { EVENTS.push(name); resolve() }, 5))
const loadAccounts = () => later('accounts')
const loadTranscriptionState = () => later('transcription')
const loadStats = () => later('stats')
let CHATS_LOAD = async () => {}
const loadChats = async () => { EVENTS.push('chats'); await CHATS_LOAD() }
let FOLDERS_LOAD = async () => {}
const loadFolders = async () => { EVENTS.push('folders'); await FOLDERS_LOAD() }
const loadArchivedCount = async () => { EVENTS.push('archived') }
const checkNewChanges = () => { EVENTS.push('changes') }
const setupInfiniteScroll = () => { EVENTS.push('scroll') }
let TARGET = async () => true
const openNotificationTarget = (ref, id) => { EVENTS.push(['target', ref, id]); return TARGET(ref, id) }
let PROBE = async () => ({ ok: true, json: async () => [] })
const fetch = (url) => { EVENTS.push(['probe', url]); return PROBE(url) }
// What an older template's link closed over.
let appGuardSuppressed = false
const syncAppGuard = () => {}
// The reader changes no view here: every jump stays current.
const startViewJump = () => ({ current: () => true, pick: (open) => open() })
",
            setup,
            &link_state(),
            "takeLinkFromUrl()",
            "",
            setup_function(&HTML, "const openInitialView = async () =>"),
        ]
        .join("\n"),
        &[
            "(async () => {\n",
            drive,
            r"
print(JSON.stringify({ events: EVENTS, toasts: TOASTS, url: location.search, held: heldLink }))
})().catch((e) => { console.error(e); process.exit(1) })",
        ]
        .concat(),
    )
}

fn auth_check(setup: &str, drive: &str) -> Value {
    run_setup_program(
        &HTML,
        &[],
        &[
            r"
const print = console.log
console.log = () => {}
console.warn = () => {}
console.error = () => {}
const ref = (value) => ({ value })
let MOUNT = null
const onMounted = (fn) => { MOUNT = fn }
const navigator = {}
let notificationClickReady = false
let pendingNotificationClick = null
const openNotificationTarget = async () => {}
const authRequired = ref(false)
const oidcEnabled = ref(false)
const isAuthenticated = ref(false)
const userRole = ref('')
const currentUsername = ref('')
const noDownload = ref(false)
const loginError = ref('')
let authChecked = false;
const authCheckFailed = ref(false)
const loadingAuth = ref(true)
const checkingSession = ref(true)
const window = { location: new URL('https://archive.example/?chat=target&msg=42'), addEventListener() {} }
const history = { replaceState() {} }
const signInWithLinkToken = async () => {}
const takeSessionEndedNotice = () => false
const onLinkTokenHashChange = async () => {}
const SEEN = []
let VIEW = async () => {}
const openInitialView = () => { SEEN.push(checkingSession.value); return VIEW() }
const initNotifications = async () => {}
const initWebSocket = () => {}
const flushPendingNotificationClick = async () => {}
const finishInitialization = () => {}
let AUTH = async () => ({ ok: true, json: async () => ({ authenticated: true }) })
const fetch = (url) => AUTH(url)
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms))
",
            setup,
            "\n",
            setup_function(
                after(&HTML, "// Auth check on mount"),
                "onMounted(async () =>",
            ),
            ");\n",
        ]
        .concat(),
        &[
            "(async () => {\n",
            drive,
            r"
print(JSON.stringify({ checking: checkingSession.value, failed: authCheckFailed.value, loading: loadingAuth.value, seen: SEEN }))
process.exit(0)
})()",
        ]
        .concat(),
    )
}

fn session(drive: &str) -> Value {
    run_setup_program(
        &HTML,
        &[],
        &[
            r"
let location = new URL('https://archive.example/?chat=held&msg=7')
const history = { state: null, replaceState(state, _, url) { location = new URL(url) } }
",
            &link_state(),
            r"
const ref = (value) => ({ value })
const isAuthenticated = ref(true)
const loginError = ref('')
let signingOut = false
const SESSION_ENDED_NOTICE_KEY = 'session_ended_notice'
const userRole = ref('master')
const currentUsername = ref('a')
const showAdminPanel = ref(false)
const localStorage = { removeItem: () => {} }
const forgetChatPositions = () => {}
const unsubscribeFromPush = async () => {}
let LOGOUT_URL = null
const fetch = async () => ({ json: async () => ({ logout_url: LOGOUT_URL }) })
const RELOADS = []
const window = { location: {
    assign: (url) => RELOADS.push(['assign', url]),
    reload: () => RELOADS.push(['reload']),
} }
takeLinkFromUrl()
// What a view pick closes over.
let viewEpoch = 0
let jumpPicking = false
const jumpTarget = ref(null)
const stopHoldingJumpTarget = () => {}
",
            setup_slice(&HTML, "const noteViewPick = () =>"),
            "\n",
            setup_slice(&HTML, "const SESSION_END_RELOAD_KEY = "),
            "\n",
            setup_slice(&HTML, "const SESSION_END_RELOAD_GUARD_MS = "),
            "\n",
            setup_function(&HTML, "const reloadWhenSessionEnds = (now, before) =>"),
            "\n",
            setup_function(&HTML, "const performLogout = async () =>"),
        ]
        .concat(),
        &[
            "(async () => {\n",
            drive,
            "\n})().catch((e) => { console.error(e); process.exit(1) })",
        ]
        .concat(),
    )
}

fn view_pick(setup: &str, drive: &str) -> Value {
    run_setup_program(
        &HTML,
        &[
            "const reloadViewAfterFailedJump = async (chat) =>",
            "const openForumTopics = async (chat) =>",
            "const selectTopic = async (chat, topic, options = {}) =>",
            "const selectChat = async (chat, options = {}) =>",
            "const navigateBackToChats = () =>",
            "const openNotificationTarget = async (chatRef, messageId, { jump = null, guard = null, hold = false } = {}) =>",
            "const linkedMessageMissing = async (chatRef, messageId) =>",
            "const openLinkedMessage = async () =>",
        ],
        &[
            r#"
const print = console.log
console.log = () => {}
console.error = () => {}
let location = new URL('https://archive.example/?chat=target&msg=42&keep=1#frag')
const history = { state: null, replaceState(state, _, url) { location = new URL(url) } }
// What an older template's link closed over.
let appGuardSuppressed = false
const syncAppGuard = () => {}
const ref = (value) => ({ value })
const selectedChat = ref(null)
const selectedPaneTopic = ref(null)
const messages = ref([])
const messageSearchQuery = ref('')
const deletedOnly = ref(false)
const editedOnly = ref(false)
const chatStats = ref(null)
const pinnedMessages = ref([])
const currentPinnedIndex = ref(0)
const showPinnedOnly = ref(false)
const showMediaGallery = ref(false)
const loading = ref(false)
const navStack = ref([{ type: 'chatList', filter: 'all' }])
const currentNav = { get value() { return navStack.value[navStack.value.length - 1] } }
const topics = ref([])
let chatVersion = 0
let viewPickSeq = 0
let viewEpoch = 0
let galleryReturnState = null
const GENERAL_TOPIC_ID = 1
const TOASTS = []
const showToast = (m) => { TOASTS.push(m) }
const t = (key, params) => key.replace(/\{(\w+)\}/g, (match, name) => params && params[name] != null ? String(params[name]) : match)
// What the pane's own load does once it lands: poll, observe, scroll.
const VIEW_CALLS = []
const stopMessageRefresh = () => {}
const startMessageRefresh = () => { VIEW_CALLS.push('refresh') }
const resetMessagePagination = () => {}
const setupMessagesScrollObserver = () => { VIEW_CALLS.push('observe') }
const scrollToBottom = () => { VIEW_CALLS.push('bottom') }
// Every wait of the code under test waits on AT_AWAIT first. ON_WAIT runs
// inside that wait, never in the code's synchronous run, as a reader's input
// would: a test can change the view at exactly that wait.
let ON_WAIT = () => {}
const AT_AWAIT = () => Promise.resolve().then(() => ON_WAIT())
const nextTick = (fn) => AT_AWAIT().then(fn)
// A newest page. Message ids repeat across chats, so every chat has a 42.
const loadMessages = async () => { VIEW_CALLS.push('load'); messages.value = [{ id: 43 }, { id: 42 }] }
const loadChatStats = async () => {}
const loadPinnedMessages = async () => {}
const getChatName = (chat) => chat.ref
const navigateTo = (entry) => { navStack.value.push(entry) }
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms))
const CHATS = { target: { ref: 'target', id: 100 }, other: { ref: 'other', id: 300 }, forum: { ref: 'forum', id: 200, is_forum: true } }
// The sidebar's page of chats: empty, so a lookup asks the server.
const chats = ref([])
// LOOKUP_FAILS fails every lookup before a jump's window: the chat list, the
// date's message.
let LOOKUP_FAILS = false
const TOPICS = { forum: [{ id: 1, title: 'General' }, { id: 7, title: 'Topic 7' }] }
const loadTopics = async (chatRef) => { await AT_AWAIT(); topics.value = TOPICS[chatRef] || [] }
const loadChats = () => {}
const hold = () => {
    let enter, release
    const entered = new Promise((resolve) => { enter = resolve })
    const done = new Promise((resolve) => { release = resolve })
    let armed = true
    const wait = async () => { if (!armed) return; armed = false; enter(); await done }
    return { entered, release, wait }
}
const GATE = hold()
let HOLD_LOOKUP = false
const resolveChatById = async (chatRef) => { await AT_AWAIT(); if (HOLD_LOOKUP) await GATE.wait(); return CHATS[chatRef] || null }
let HOLD_PROBE = false
let PROBE = () => ({ ok: true, json: async () => [{ id: 42, reply_to_top_id: 7 }] })
const WINDOWS = []
const WINDOW_URLS = []
const messageHighlight = ref(null)
let HOLD_WINDOW = false
let WINDOW = () => ({ ok: true, json: async () => [{ id: 42 }, { id: 41 }, { id: 40 }] })
const fetch = async (url) => {
    await AT_AWAIT()
    if (url.startsWith('/api/chats?')) {
        return LOOKUP_FAILS ? { ok: false, status: 500 } : { ok: true, json: async () => ({ chats: Object.values(CHATS) }) }
    }
    if (url.includes('/messages/by-date')) {
        return LOOKUP_FAILS ? { ok: false, status: 404 } : { ok: true, json: async () => ({ id: 42, date: '2026-01-02T00:00:00Z' }) }
    }
    WINDOW_URLS.push(url)
    const before = /before_id=(\d+)/.exec(url)
    if (before) {
        const topic = /topic_id=(\d+)/.exec(url)
        WINDOWS.push([selectedChat.value?.ref, topic ? Number(topic[1]) : null, Number(before[1]) - 1])
        if (HOLD_WINDOW) await GATE.wait()
        return WINDOW()
    }
    // The newer half of a window: the target is the newest message.
    if (url.includes('&limit=50')) return { ok: true, json: async () => [] }
    if (HOLD_PROBE) await GATE.wait()
    return PROBE()
}
// What the message window closes over.
const activeTopicId = () => {
    const topicId = selectedPaneTopic.value?.id
    return !topicId || topicId === 'all' ? null : topicId
}
const resetPendingMediaNotice = () => {}
const explicitJumpRows = new WeakSet()
const viewerFilterParams = () => '&hide_pending_media=1&hide_service=1'
const messageWindowIsContiguous = ref(false)
let newestMessageId = null
const messagesLoadError = ref(false)
const newestLoadedMessageId = () => null
const hasMoreNewer = ref(false)
const viewingPinnedWindow = ref(false)
let messagesScrollObserver = null
let messagesNewerObserver = null
const loadMoreSentinel = ref(null)
const loadNewerSentinel = ref(null)
// One pane with one row, for message 42 of whichever chat is open. relayout()
// is a late size change: every live observer of the hold sees it.
const SMOOTH = []
const pane = {
    scrollTop: 0, clientHeight: 400, children: [], contains: () => true,
    getBoundingClientRect: () => ({ top: 0, bottom: 400 }), querySelectorAll: () => pane.children,
}
const row42 = {
    offset: 1000, height: 100, dataset: { msgId: '42' }, querySelector: () => null,
    getBoundingClientRect() {
        const top = this.offset - pane.scrollTop
        return { top, height: this.height, bottom: top + this.height }
    },
    scrollIntoView: (options) => SMOOTH.push(options),
}
pane.children.push(row42)
const messagesContainer = ref(pane)
const findMessageElement = (msgId) => (messages.value.some((m) => Number(m.id) === Number(msgId)) ? row42 : null)
const sortedMessages = { get value() { return messages.value } }
const openDeletedMessages = ref({})
const isDeletedFolded = () => false
const deletedKey = () => ''
const OBSERVERS = new Set()
class ResizeObserver {
    constructor(cb) { this.cb = cb; OBSERVERS.add(this) }
    observe() {}
    disconnect() { OBSERVERS.delete(this) }
}
class MutationObserver {
    constructor(cb) { this.cb = cb; OBSERVERS.add(this) }
    observe() {}
    disconnect() { OBSERVERS.delete(this) }
}
const relayout = () => { for (const o of [...OBSERVERS]) o.cb([]) }
const window = { matchMedia: () => ({ matches: false }), addEventListener: () => {} }
const SEEN = {}
// The chat search. HITS is what the archive finds for any query.
let messageSearchDebounceTimer = null
let chatSearchHitsSeq = 0
let messageSearchNavSeq = 0
let messageSearchCountSeq = 0
const chatSearchHits = ref([])
let chatSearchHitsOffset = 0
const chatSearchTag = ref(null)
const chatSearchTagTab = ref('chat')
const chatSearchListOpen = ref(false)
const chatSearchTagTruncated = ref(false)
const chatSearchHitsHasMore = ref(false)
const chatSearchHitsLoading = ref(false)
const chatSearchHitsError = ref(false)
const messageSearchIndex = ref(0)
const messageSearchTotal = ref(0)
const messageSearchTotalCapped = ref(false)
const messageSearchCountError = ref(false)
const messageSearchTotalFromHits = ref(false)
const messageSearchTotalLoading = ref(false)
const chatSearchButton = ref(null)
const messageFilterOn = () => deletedOnly.value || editedOnly.value
const messageSearchActive = () => Boolean(messageSearchQuery.value.trim())
const chatSearchPanelOn = () => messageSearchActive() || messageFilterOn()
const messageSearchLastIndex = () => Math.max(0, messageSearchTotal.value - 1)
const messageBelongsToCurrentTopic = () => true
const chatSearchTagForQuery = () => null
let HITS = []
const loadMessageSearchTotal = async () => {
    await AT_AWAIT()
    messageSearchTotal.value = HITS.length
    messageSearchTotalLoading.value = false
}
const loadChatSearchHitsPage = async () => {
    await AT_AWAIT()
    chatSearchHits.value = HITS.slice()
    chatSearchHitsHasMore.value = false
    return HITS.length > 0
}
const searchFilteredMessages = async () => { throw new Error('no filter') }
const hasMore = ref(false)
const loadMoreMessages = async () => {}
const loadNewerMessages = async () => {}
const waitForMessagesIdle = async () => {}
const waitForNewerIdle = async () => {}
// The sidebar search: its second hit is not loaded yet.
const searchQuery = ref('')
const searchActiveIndex = ref(-1)
const filteredChats = ref([])
const MESSAGE_SEARCH_MAX_OFFSET = 5000
const messageSearch = ref({ results: [], offset: 0, loading: false, hasMore: false, error: '', total: 0, index: 0 })
const searchGeneration = 0
const messageRowsGeneration = 0
let globalSearchNavSeq = 0
const runMessageSearch = async () => {
    await AT_AWAIT()
    const state = messageSearch.value
    if (LOOKUP_FAILS) state.error = 'failed'
    else state.offset = state.results.push({ chat: CHATS.target, id: 42 })
    state.hasMore = false
}
// The date picker: the day has a message, 42.
const selectedDate = ref(null)
const calendarAvailableDates = ref(new Set(['2026-01-02']))
let dateJumpRequestSeq = 0
const viewerTimezone = ref('UTC')
const closeDatePicker = () => {}
const compareMessagesDesc = (a, b) => Date.parse(b.date) - Date.parse(a.date)
const moment = { utc: (date) => ({ isValid: () => true, valueOf: () => Date.parse(date), tz: () => ({ locale: () => ({ format: () => String(date).slice(0, 10) }) }) }) }
// The playbar.
const audioTrack = ref(null)
const audioError = ref('')
// The lightbox's "Show in chat": it focuses the row it lands on.
const lightboxMedia = ref(null)
const closeLightbox = () => { lightboxMedia.value = null }
let FOCUSES = 0
row42.hasAttribute = () => true
row42.focus = () => { FOCUSES++ }
// The pane's own controls: back to the newest messages, the list of hits.
const showScrollToBottom = ref(false)
const unseenMessageCount = ref(0)
const searchInput = ref(null)
const chatSearchResults = ref(null)
const chatSearchListRows = { get value() { return messageFilterOn() ? messages.value : chatSearchHits.value } }
const chatSearchScopeIsCrossChat = () => false
// The signed-in reader, whose reading positions this browser keeps.
const isAuthenticated = ref(true)
const currentUsername = ref('reader')
let signingOut = false
const POSITIONS = {}
const localStorage = {
    getItem: (key) => POSITIONS[key] ?? null,
    setItem: (key, value) => { POSITIONS[key] = String(value) },
    removeItem: (key) => { delete POSITIONS[key] },
}
const requestAnimationFrame = (fn) => setTimeout(fn, 1)
"#,
            setup_slice(&HTML, "const STICK_TO_BOTTOM_PX = "),
            setup_function(&HTML, "const isNearMessageBottom = (container) =>"),
            reading_position_js(),
            setup,
            &link_state(),
            "takeLinkFromUrl()",
            setup_slice(&HTML, "const JUMP_OUTLINE_MS = "),
            setup_slice(&HTML, "const jumpTarget = ref(null)"),
            setup_slice(&HTML, "const markJumpTarget = (msgId) =>"),
            setup_slice(&HTML, "const isJumpTarget = (msgId) =>"),
            "",
            setup_slice(&HTML, "const findJumpTarget = (msgId) =>"),
            setup_slice(&HTML, "const centerJumpTarget = (msgId) =>"),
            setup_slice(&HTML, "const JUMP_HOLD_MS = "),
            setup_slice(&HTML, "const holdJumpTarget = (msgId) =>"),
            setup_slice(&HTML, "const scrollToMessage = (msgId, instant = false, hold = false) =>"),
            &window_cursors(&HTML),
            setup_slice(&HTML, "const loadMessagesAroundDate = ("),
            setup_function(
                &HTML,
                "const loadMessagesAroundId = async (messageId, externalGuard = null, instant = false, hold = false, land = null) =>",
            ),
            "",
            setup_slice(&HTML, "let jumpPicking = false"),
            setup_slice(&HTML, "const noteViewPick = () =>"),
            setup_slice(&HTML, "const viewTicket = () =>"),
            setup_slice(&HTML, "const startViewJump = ("),
            "",
            "const showInfoPanel = ref(false)",
            "const closeInfoPanel = () => { showInfoPanel.value = false }",
            "const closePinnedView = () => { showPinnedOnly.value = false }",
            "const chatSearchOpen = ref(false)",
            "const selectedMessage = ref(null)",
            "",
            setup_function(&HTML, "const closeChatSearch = async () =>"),
            setup_slice(&HTML, "const dropChatSearch = () =>"),
            setup_function(&HTML, "const resetChatSearchResults = (options) =>"),
            setup_function(&HTML, "const resetChatSearchState = () =>"),
            setup_function(&HTML, "const clearChatSearchView = async ("),
            setup_function(&HTML, "const searchMessages = async () =>"),
            setup_function(&HTML, "const onMessageSearchInput = () =>"),
            setup_slice(&HTML, "const keepChatSearch = () =>"),
            setup_slice(&HTML, "const armChatSearch = () =>"),
            setup_function(&HTML, "const startChatSearch = async () =>"),
            setup_function(&HTML, "const goToSearchResult = async (index, ticket = null) =>"),
            setup_function(&HTML, "const openTagResultInChat = async (row) =>"),
            setup_function(&HTML, "const resolveChatForLink = async (parsed) =>"),
            setup_function(&HTML, "const openTelegramLink = async (parsed) =>"),
            setup_slice(&HTML, "const forwardOriginChats = ref({})"),
            setup_slice(&HTML, "const _forwardOriginResolves = new Map()"),
            setup_function(&HTML, "const _fetchAllChatsOnce = () =>"),
            setup_function(&HTML, "const _resolveForwardOrigin = (chatId) =>"),
            setup_function(&HTML, "const getForwardOriginChat = (msg) =>"),
            setup_function(&HTML, "const openForwardOrigin = async (msg) =>"),
            setup_function(&HTML, "const openGlobalMessageAt = async (index) =>"),
            setup_function(&HTML, "const openMessageSearchResult = async (row, externalGuard = null, ticket = null) =>"),
            setup_function(&HTML, "const jumpToDate = async () =>"),
            setup_function(&HTML, "const focusAudioTrackMessage = async () =>"),
            setup_function(&HTML, "const jumpToMessage = async ("),
            setup_function(&HTML, "const showDeletedInChat = async (msg) =>"),
            setup_function(&HTML, "const jumpToReply = async ("),
            setup_function(&HTML, "const lightboxShowInChat = async () =>"),
            setup_function(&HTML, "const scrollToLatest = async () =>"),
            setup_function(&HTML, "const refreshTimelineAfterViewerFilter = async () =>"),
            setup_function(&HTML, "const openChatTagSearch = async (tag) =>"),
            setup_function(&HTML, "const toggleChatSearchList = async () =>"),
            setup_function(&HTML, "const selectChatSearchListResult = async (index) =>"),
            setup_slice(&HTML, "const closeChat = () =>"),
        ]
        .join("\n"),
        &["(async () => {\n", drive, r"
// A late toast or reopened chat must still show.
await sleep(20)
print(JSON.stringify({ chat: selectedChat.value?.ref ?? null, topic: selectedPaneTopic.value?.id ?? null, windows: WINDOWS, toasts: TOASTS, url: location.search + location.hash, outlined: isJumpTarget(42), held: OBSERVERS.size > 0, rows: messages.value.length, nav: currentNav.value.type, link: heldLink, seen: SEEN }))
process.exit(0)
})().catch((e) => { console.error(e); process.exit(1) })"].concat(),
    )
}

fn center(drive: &str) -> Value {
    run_setup_program(
        &HTML,
        &["const scrollToMessage = (msgId, instant = false, hold = false) =>"],
        &[
            r"
const print = console.log
const ref = (value) => ({ value })
const selectedChat = ref({ ref: 'r7' })
let viewEpoch = 0
const sortedMessages = { value: [{ id: 42 }] }
const openDeletedMessages = { value: {} }
const isDeletedFolded = () => false
const deletedKey = () => ''
const nextTick = (fn) => Promise.resolve().then(fn)
const SMOOTH = []
const makeNode = (offset, height) => ({
    offset, height, dataset: { msgId: '42' }, querySelector: () => null,
    getBoundingClientRect() {
        const top = this.offset - pane.scrollTop
        return { top, height: this.height, bottom: top + this.height }
    },
    scrollIntoView: (options) => SMOOTH.push(options),
})
let node = makeNode(1000, 100)
const below = makeNode(1200, 80)
const rows = [below, node]
const pane = {
    scrollTop: 0, clientHeight: 400, children: rows,
    getBoundingClientRect: () => ({ top: 0 }),
    contains: () => true,
}
const messagesContainer = { value: pane }
const findMessageElement = () => node
const OBSERVED = new Set()
let RESIZE = null
let MUTATE = null
// A size change reaches the hold only for an element it observes.
const resize = (el) => { if (RESIZE && OBSERVED.has(el)) RESIZE([]) }
class ResizeObserver {
    constructor(cb) { RESIZE = cb }
    observe(el) { OBSERVED.add(el) }
    disconnect() { RESIZE = null }
}
class MutationObserver {
    constructor(cb) { MUTATE = cb }
    observe() {}
    disconnect() { MUTATE = null }
}
let REDUCED = false
const LISTENERS = []
const window = {
    matchMedia: () => ({ matches: REDUCED }),
    addEventListener: (name, fn, options) => { LISTENERS.push({ name, fn, options }) },
}
const input = (name) => {
    for (const l of LISTENERS) if (l.name === name && !l.options.signal.aborted) l.fn()
}
// An input that a handler on the way stopped (Escape in the date picker): it
// reaches window only in the capture phase.
const stoppedInput = (name) => {
    for (const l of LISTENERS) if (l.name === name && l.options.capture && !l.options.signal.aborted) l.fn()
}
const TIMERS = []
const setTimeout = (fn, ms) => { TIMERS.push({ fn, ms }); return TIMERS.length }
const clearTimeout = () => {}
",
            setup_slice(&HTML, "const JUMP_OUTLINE_MS = "),
            setup_slice(&HTML, "const jumpTarget = ref(null)"),
            setup_slice(&HTML, "const markJumpTarget = (msgId) =>"),
            setup_slice(&HTML, "const isJumpTarget = (msgId) =>"),
            setup_slice(&HTML, "const findJumpTarget = (msgId) =>"),
            setup_slice(&HTML, "const centerJumpTarget = (msgId) =>"),
            setup_slice(&HTML, "const JUMP_HOLD_MS = "),
            setup_slice(&HTML, "const holdJumpTarget = (msgId) =>"),
        ]
        .join("\n"),
        &[
            "(async () => {\nconst seen = {}\n",
            drive,
            r"
print(JSON.stringify(seen))
process.exit(0)
})().catch((e) => { console.error(e); process.exit(1) })",
        ]
        .concat(),
    )
}

fn opening_tag<'a>(html: &'a str, marker: &str) -> &'a str {
    let at = html.find(marker).unwrap();
    let start = html[..at].rfind('<').unwrap();
    let end = at + html[at..].find('>').unwrap();
    &html[start..=end]
}

fn gate() -> String {
    let app = after(&HTML, r#"<div id="app""#);
    let loading = &app[app.find("<div").unwrap()..];
    let main = after(after(app, "<!-- Main App -->"), "\n");
    let tags = [
        ("loading", loading.split_once('>').unwrap().0),
        ("login", opening_tag(app, r#"class="login-page"#)),
        ("main", main.split_once('>').unwrap().0),
    ];
    let mut gate = String::from("<div>");
    let condition = re(r#"\b(?:v-if|v-else-if)="[^"]*""#);
    let otherwise = re(r"\bv-else\b");
    for (name, tag) in tags {
        let directive = condition
            .find(tag)
            .or_else(|| otherwise.find(tag))
            .unwrap()
            .as_str();
        gate.push_str(&format!(r#"<div {directive} id="{name}"></div>"#));
    }
    gate + "</div>"
}

fn event_names(out: &Value) -> Vec<&str> {
    let events = out["events"].as_array().unwrap();
    assert!(!events.is_empty());
    events
        .iter()
        .map(|e| e.as_str().unwrap_or_else(|| e[0].as_str().unwrap()))
        .collect()
}

fn probes(out: &Value) -> Vec<&Value> {
    out["events"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e.is_array() && e[0] == "probe")
        .collect()
}

#[test]
fn a_wrong_password_keeps_the_same_form_on_screen() {
    let template = dumps(&json!(gate()));
    let out = run_setup_program(
        &HTML,
        &[],
        &[
            &VUE_RUNTIME,
            r"
const { ref } = Vue
const isAuthenticated = ref(false)
const loadingAuth = ref(true)
const checkingSession = ref(true)
const openingLink = ref(false)
const loginMode = ref('password')
const loginForm = ref({ username: 'reader', password: 'wrong' })
const tokenInput = ref('')
const loginError = ref('')
const userRole = ref('')
const currentUsername = ref('')
const noDownload = ref(false)
const openInitialView = async () => {}
const initNotifications = async () => {}
let answer
const fetch = () => new Promise((resolve) => { answer = resolve })
",
            setup_function(&HTML, "const startSession = (data, role) =>"),
            "\n",
            setup_slice(&HTML, "const performLogin = async () =>"),
            "\nconst root = mount(",
            &template,
            r", () => ({ isAuthenticated, loadingAuth, checkingSession, openingLink }))
const shown = () => walk(root).filter((n) => n.props.id).map((n) => n.props.id)
const findLogin = () => walk(root).find((n) => n.props.id === 'login')
const seen = {}
;(async () => {
    seen.checking = shown()
    // The first session check ends: no session.
    loadingAuth.value = false
    checkingSession.value = false
    await Vue.nextTick()
    seen.signedOut = shown()
    const form = findLogin()
    const attempt = performLogin()
    await Vue.nextTick()
    seen.during = shown()
    seen.sameFormDuring = findLogin() === form
    answer({ ok: false, status: 401 })
    await attempt
    await Vue.nextTick()
    seen.after = shown()
    seen.sameFormAfter = findLogin() === form
    seen.formRemoved = REMOVED.includes(form)
    seen.error = loginError.value
    console.log(JSON.stringify(seen))
})()
",
        ]
        .concat(),
        "",
    );
    assert_eq!(out["checking"], json!(["loading"]));
    assert_eq!(out["signedOut"], json!(["login"]));
    assert_eq!(out["during"], json!(["login"]));
    assert_eq!(out["after"], json!(["login"]));
    assert_eq!(out["sameFormDuring"], true);
    assert_eq!(out["sameFormAfter"], true);
    assert_eq!(out["formRemoved"], false);
    assert_eq!(out["error"], "Invalid username or password");
}

#[test]
fn a_successful_sign_in_opens_the_initial_view() {
    let out = run_setup_program(
        &HTML,
        &["const performLogin = async () =>"],
        &[
            setup_function(&HTML, "const startSession = (data, role) =>"),
            r"
const ref = (value) => ({ value })
const isAuthenticated = ref(false)
const loadingAuth = ref(false)
const loginMode = ref('password')
const loginForm = ref({ username: 'reader', password: 'right' })
const tokenInput = ref('')
const loginError = ref('')
const userRole = ref('')
const currentUsername = ref('')
const noDownload = ref(false)
const CALLS = []
const openInitialView = async () => { CALLS.push(['view', isAuthenticated.value]) }
const initNotifications = async () => { CALLS.push(['notifications']) }
const fetch = async () => ({ ok: true, json: async () => ({ success: true, role: 'viewer' }) })
",
        ]
        .concat(),
        "performLogin().then(() => console.log(JSON.stringify(CALLS)))",
    );
    assert_eq!(out, json!([["view", true], ["notifications"]]));
}

#[test]
fn a_reply_jump_to_an_album_member_outlines_and_centers_that_picture() {
    let out = run_setup_program(
        &HTML,
        &["const scrollToMessage = (msgId, instant = false, hold = false) =>"],
        &[
            r#"
const selectedChat = { value: { id: 7, ref: 'r7' } }
const openingLink = { value: false }
const sortedMessages = { value: [{ id: 11 }, { id: 12 }] }
const openDeletedMessages = { value: {} }
const isDeletedFolded = () => false
const deletedKey = () => ''
const SCROLLED = []
const picture = { name: 'picture 12', scrollIntoView: (o) => SCROLLED.push(['picture', o.block]) }
const row = {
    name: 'row 11',
    dataset: { msgId: '11' },
    querySelector: (selector) => (selector === '[data-album-message-id="12"]' ? picture : null),
    scrollIntoView: (o) => SCROLLED.push(['row', o.block]),
    classList: { add: () => {}, remove: () => {} },
    offsetWidth: 0,
}
const findMessageElement = () => row
const nextTick = (fn) => Promise.resolve().then(fn)
const window = { matchMedia: () => ({ matches: true }) }
let viewEpoch = 0
"#,
            &jump_state("(value) => ({ value })"),
        ]
        .concat(),
        r"scrollToMessage(12).then((found) => {
    console.log(JSON.stringify({ found, scrolled: SCROLLED, marked: [isJumpTarget(11), isJumpTarget(12)] }))
    process.exit(0)
})",
    );
    assert_eq!(
        out,
        json!({"found": true, "scrolled": [["picture", "center"]], "marked": [false, true]})
    );
}

#[test]
fn the_outline_ends_and_belongs_to_one_chat() {
    let out = run_setup_program(
        &HTML,
        &[],
        &[
            r"const selectedChat = { value: { ref: 'r7' } }
const TIMERS = []
const setTimeout = (fn, ms) => { TIMERS.push([fn, ms]); return TIMERS.length }
const clearTimeout = () => {}
",
            &jump_state("(value) => ({ value })"),
        ]
        .concat(),
        r"markJumpTarget(5)
const seen = { marked: isJumpTarget(5), other: isJumpTarget(6) }
selectedChat.value = { ref: 'r8' }
seen.otherChat = isJumpTarget(5)
selectedChat.value = { ref: 'r7' }
TIMERS.at(-1)[0]()
seen.afterTimer = isJumpTarget(5)
seen.ms = TIMERS.at(-1)[1]
console.log(JSON.stringify(seen))",
    );
    assert_eq!(
        out,
        json!({"marked": true, "other": false, "otherChat": false, "afterTimer": false, "ms": 5000})
    );
}

#[test]
fn the_outline_survives_an_album_picture_that_fails_to_load() {
    let block = format!(
        "{}</template>",
        cut(
            &HTML,
            r#"<template v-for="albumMsg in getAlbumForMessage(msg)""#,
            "</template>"
        )
    );
    assert!(!block[1..].contains("<template"));
    let template = dumps(&json!(format!("<div>{block}</div>")));
    let out = run_setup_program(
        &HTML,
        &[],
        &[
            &VUE_RUNTIME,
            "const selectedChat = Vue.ref({ ref: 'r7' })\n",
            &jump_state("Vue.ref"),
            r"
const album = [
    { id: 11, media: { type: 'photo', file_path: 'a.jpg' } },
    { id: 12, media: { type: 'photo', file_path: 'b.jpg' } },
]
const broken = Vue.reactive({})
const ctx = {
    msg: album[0],
    getAlbumForMessage: () => album,
    mediaUnavailable: (m) => Boolean(broken[m.id]),
    mediaMissingReason: () => 'missing',
    mediaMissingWords: () => 'Not downloaded',
    MISSING_GLYPHS: { missing: [] },
    getMediaUrl: (m) => `/media/${m.id}`,
    handleImageError: () => {},
    videoStillFailed: () => false,
    videoStillUrl: () => '',
    failVideoStill: () => {},
    openMedia: () => {},
    isJumpTarget,
    t: key => key,
}
const root = mount(",
            &template,
            r", () => ctx)

const item = (id) => walk(root).find((n) => String(n.props['data-album-message-id']) === String(id))
const describe = (id) => ({ tag: item(id).tag, cls: String(item(id).props.class || '') })
;(async () => {
    markJumpTarget(12)
    await Vue.nextTick()
    const before = describe(12)
    broken[12] = true
    await Vue.nextTick()
    const after = describe(12)
    console.log(JSON.stringify({ before, after, neighbour: describe(11) }))
    process.exit(0)
})()
",
        ]
        .concat(),
        "",
    );
    assert_eq!(out["before"]["tag"], "button");
    assert!(
        out["before"]["cls"]
            .as_str()
            .unwrap()
            .split_whitespace()
            .any(|class| class == "jump-target")
    );
    assert_eq!(out["after"]["tag"], "div");
    assert!(
        out["after"]["cls"]
            .as_str()
            .unwrap()
            .split_whitespace()
            .any(|class| class == "album-missing")
    );
    assert!(
        out["after"]["cls"]
            .as_str()
            .unwrap()
            .split_whitespace()
            .any(|class| class == "jump-target")
    );
    assert!(
        !out["neighbour"]["cls"]
            .as_str()
            .unwrap()
            .split_whitespace()
            .any(|class| class == "jump-target")
    );
}

#[test]
fn a_window_without_its_target_returns_false_quietly() {
    let out = run_setup_program(
        &HTML,
        &[
            "const messageIdKey = (msg) =>",
            "const upsertMessages = (incomingMessages, ",
            "const resetMessagePagination = () =>",
        ],
        &[
            &producer_prelude(&HTML).replace("const showToast = () => {}", "const TOASTS = []\nconst showToast = (m) => { TOASTS.push(m) }"),
            r"
const t = (key, params) => key.replace(/\{(\w+)\}/g, (match, name) => params && params[name] != null ? String(params[name]) : match)
const newestLoadedMessageId = () => 9
const setupMessagesScrollObserver = () => {}
const scrollToMessage = async () => false
const startMessageRefresh = () => {}
let messagesNewerObserver = null
const loadNewerSentinel = { value: null }
PANE_ROWS = [messageRow(4)]
",
            setup_function(
                &HTML,
                "const loadMessagesAroundId = async (messageId, externalGuard = null, instant = false, hold = false, land = null) =>",
            ),
        ]
        .concat(),
        r"loadMessagesAroundId(5).then((found) => console.log(JSON.stringify({ found, toasts: TOASTS })))",
    );
    assert_eq!(out, json!({"found": false, "toasts": []}));
}

#[test]
fn a_forum_jump_names_a_failure_and_stays_quiet_on_a_missing_message() {
    let out = run_setup_program(
        &HTML,
        &[
            "const openNotificationTarget = async (chatRef, messageId, { jump = null, guard = null, hold = false } = {}) =>",
        ],
        r"
const ref = (value) => ({ value })
const chats = ref([{ id: 2, ref: 'forumRef', is_forum: true }])
const resolveChatById = async (chatRef) => chats.value.find((c) => c.ref === chatRef) || null
const selectChat = async () => {}
const selectTopic = async () => {}
const loadMessagesAroundId = async () => true
const reloadViewAfterFailedJump = async () => {}
const startViewJump = () => ({ current: () => true, pick: (open) => open() })
const GENERAL_TOPIC_ID = 1
const topics = { value: [{ id: 1, title: 'General' }] }
const nextTick = async () => {}
const TOASTS = []
const showToast = (m) => { TOASTS.push(m) }
const t = (key, params) => key.replace(/\{(\w+)\}/g, (match, name) => params && params[name] != null ? String(params[name]) : match)
let ANSWER = null
const fetch = async () => ANSWER
",
        r"(async () => {
    const seen = {}
    ANSWER = { ok: false, status: 502, json: async () => ({ detail: 'busy' }) }
    seen.serverError = [await openNotificationTarget('forumRef', 9), TOASTS.splice(0)]
    ANSWER = { ok: true, json: async () => [{ id: 10 }] }
    seen.missing = [await openNotificationTarget('forumRef', 9), TOASTS.splice(0)]
    ANSWER = { ok: true, json: async () => [{ id: 9 }] }
    seen.found = [await openNotificationTarget('forumRef', 9), TOASTS.splice(0)]
    console.log(JSON.stringify(seen))
})()",
    );
    assert_eq!(
        out["serverError"],
        json!([false, ["Could not locate that topic"]])
    );
    assert_eq!(out["missing"], json!([false, []]));
    assert_eq!(out["found"], json!([true, []]));
}

#[test]
fn the_record_carries_only_a_link_still_held() {
    let out = run_setup_program(
        &HTML,
        &[],
        &[
            r"
let location = new URL('https://archive.example/?chat=held&msg=7&keep=1#frag')
const history = { state: { tab: 1 }, replaceState(state, _, url) { this.state = state; location = new URL(url) } }
",
            &link_state(),
            r"
const seen = {}
takeLinkFromUrl()
seen.loaded = [location.href, history.state, heldLink]
// The single sign-on returns to the site root.
reload('https://archive.example/')
seen.signedOn = heldLink
// A new link in the address bar replaces the held one.
reload('https://archive.example/?chat=new')
seen.newLink = [location.search, heldLink]
// The link opened: nothing is carried.
holdLink(null)
reload('https://archive.example/')
seen.opened = heldLink
// Without session storage the link still opens on this page.
sessionStorage.setItem = () => { throw new Error('quota') }
reload('https://archive.example/?chat=bare&msg=3')
seen.noStorage = [location.search, heldLink]
console.log(JSON.stringify(seen))
",
        ]
        .concat(),
        "",
    );
    assert_eq!(
        out,
        json!({
            "loaded": ["https://archive.example/?keep=1#frag", {"tab": 1}, {"chat": "held", "msg": "7"}],
            "signedOn": {"chat": "held", "msg": "7"},
            "newLink": ["", {"chat": "new", "msg": null}],
            "opened": null,
            "noStorage": ["", {"chat": "bare", "msg": "3"}]
        })
    );
}

#[test]
fn a_stored_record_without_a_chat_is_dropped() {
    let records = json!([
        "{\"chat\":\"\",\"msg\":\"3\"}",
        "{\"msg\":\"3\"}",
        "{\"chat\":5}",
        "\"held\"",
        "not json",
        "[]"
    ]);
    let out = run_setup_program(
        &HTML,
        &[],
        &[
            r"
let location = new URL('https://archive.example/')
const history = { state: null, replaceState(state, _, url) { location = new URL(url) } }
",
            &link_state(),
        ]
        .concat(),
        &[
            "const seen = []\nfor (const record of ",
            &dumps(&records),
            r") {

    STORE[heldLinkKey] = record
    reload('https://archive.example/')
    seen.push([heldLink, heldLinkKey in STORE])
}
STORE[heldLinkKey] = JSON.stringify({ chat: 'held', msg: 7 })
reload('https://archive.example/')
seen.push([heldLink, heldLinkKey in STORE])
console.log(JSON.stringify(seen))
",
        ]
        .concat(),
    );
    let mut expected = vec![json!([null, false]); records.as_array().unwrap().len()];
    expected.push(json!([{"chat":"held","msg":null},true]));
    assert_eq!(out, json!(expected));
}

#[test]
fn a_row_outlines_its_bubble_unless_its_album_holds_the_target() {
    let row = opening_tag(&HTML, r#"class="message-row flex items-end""#);
    let service = opening_tag(
        &HTML,
        r#":data-msg-id="msg.id" class="flex justify-center my-2""#,
    );
    assert!(
        row.contains("isJumpTarget(msg.id) && !isFirstInAlbum(msg, index) ? 'jump-target' : ''")
    );
    assert!(service.contains("'jump-target': isJumpTarget(msg.id)"));
    let css = cut(&HTML, ".jump-target > .message-bubble,", "}");
    contains(
        css,
        &[
            ".album-item.jump-target",
            "outline: 3px solid rgb(var(--tg-accent));",
        ],
    );
    assert!(!HTML.contains("message-flash"));
}

#[test]
fn the_back_button_leaves_through_close_chat() {
    let tag = opening_tag(
        &HTML,
        r#":aria-label="t('Back')" @click="closeChatFromHeader()""#,
    );
    assert!(tag.starts_with("<button"));
    let template = dumps(&json!(format!("<div>{tag}</button></div>")));
    let out = run_setup_program(
        &HTML,
        &[],
        &[
            &VUE_RUNTIME,
            r"
const CALLS = []
const clicks = {}
const currentNav = { value: null }
const showMediaGallery = { value: false }
const navigateBack = () => CALLS.push('navigateBack')
const closeTopic = () => CALLS.push('closeTopic')
const closeChat = () => CALLS.push('closeChat')
",
            setup_slice(&HTML, "const closeChatFromHeader = () =>"),
            r"
for (const [name, nav] of [['in a topic', { type: 'chat', topicId: 7 }], ['in a chat', { type: 'chat' }]]) {
    CALLS.length = 0
    currentNav.value = nav
    const root = mount(",
            &template,
            r", () => ({ closeChatFromHeader, t: key => key }))
    walk(root).find((n) => n.tag === 'button').props.onClick()
    clicks[name] = [...CALLS]
}
console.log(JSON.stringify(clicks))
",
        ]
        .concat(),
        "",
    );
    assert_eq!(
        out,
        json!({"in a topic": ["closeTopic"], "in a chat": ["closeChat"]})
    );
}

#[test]
fn the_page_takes_the_link_out_of_the_url_as_it_loads() {
    let out = initial_view("", "EVENTS.push(['state', history.state])");
    assert_eq!(out["url"], "?keep=1");
    assert_eq!(out["held"], json!({"chat": "target", "msg": "42"}));
    assert_eq!(out["events"], json!([["state", {"tab": 1}]]));
}

#[test]
fn a_stalled_link_does_not_hold_the_sidebar() {
    let out = initial_view(
        "TARGET = () => new Promise(() => {})  // the message window never answers",
        "openInitialView(); await new Promise((r) => setTimeout(r, 50))",
    );
    let names = event_names(&out);
    for name in ["chats", "folders", "changes", "scroll"] {
        assert!(names.contains(&name), "{name}");
    }
}

#[test]
fn a_stalled_sidebar_does_not_hold_the_link() {
    let out = initial_view(
        "CHATS_LOAD = () => new Promise(() => {})  // the chat list never answers",
        "openInitialView(); await new Promise((r) => setTimeout(r, 50))",
    );
    assert!(
        out["events"]
            .as_array()
            .unwrap()
            .contains(&json!(["target", "target", 42]))
    );
    assert_eq!(out["url"], "?keep=1");
}

#[test]
fn viewer_settings_load_before_the_link_and_the_sidebar() {
    let out = initial_view("", "await openInitialView()");
    let names = event_names(&out);
    let index = |name: &str| names.iter().position(|n| *n == name).unwrap();
    let first_view = index("target").min(index("chats"));
    for name in ["accounts", "transcription", "stats"] {
        assert!(index(name) < first_view, "{name}");
    }
}

#[test]
fn an_opened_link_drops_its_record_and_keeps_the_rest_of_the_url() {
    let out = initial_view("", "await openInitialView()");
    assert!(
        out["events"]
            .as_array()
            .unwrap()
            .contains(&json!(["target", "target", 42]))
    );
    assert_eq!(out["url"], "?keep=1");
    assert!(out.get("held").unwrap().is_null());
    assert_eq!(out["toasts"], json!([]));
}

fn a_malformed_message_id_opens_the_chat_at_its_newest_page(raw: &str) {
    let out = initial_view(
        &[
            "location = new URL('https://archive.example/?chat=target&msg=",
            raw,
            "&keep=1')",
        ]
        .concat(),
        "await openInitialView()",
    );
    assert!(
        out["events"]
            .as_array()
            .unwrap()
            .contains(&json!(["target", "target", null]))
    );
    assert_eq!(out["url"], "?keep=1");
    assert!(out.get("held").unwrap().is_null());
}

cases!(
    a_malformed_message_id_opens_the_chat_at_its_newest_page,
    letters("abc"),
    zero("0"),
    negative("-3"),
    exponent("1e3"),
);

#[test]
fn a_malformed_id_is_dropped_even_when_the_chat_fails_to_open() {
    let out = initial_view(
        r"location = new URL('https://archive.example/?chat=target&msg=abc')
TARGET = async () => false",
        "await openInitialView()",
    );
    assert_eq!(out["held"], json!({"chat": "target", "msg": null}));
}

fn a_message_the_archive_lacks_says_so_once_and_cleans_the_url(rows: &str) {
    let out = initial_view(
        &[
            concat!(
                r"TARGET = async (ref) => { selectedChat.value = { ref }; return false }
PROBE = async () => ({ ok: true, json: async () =>",
                " "
            ),
            rows,
            " })",
        ]
        .concat(),
        "await openInitialView()",
    );
    assert_eq!(out["toasts"], json!(["Linked message unavailable"]));
    assert_eq!(out["url"], "?keep=1");
    assert!(out.get("held").unwrap().is_null());
    assert_eq!(
        json!(probes(&out)),
        json!([["probe", "/api/chats/target/messages?after_id=41&limit=1"]])
    );
}

cases!(
    a_message_the_archive_lacks_says_so_once_and_cleans_the_url,
    past_the_newest_message("[]"),
    inside_a_gap("[{ id: 43 }]"),
);

fn a_failure_on_the_way_keeps_the_link_for_a_refresh(probe: &str) {
    let out = initial_view(
        &[
            "TARGET = async (ref) => { selectedChat.value = { ref }; return false }\n",
            probe,
        ]
        .concat(),
        "await openInitialView()",
    );
    assert_eq!(out["held"], json!({"chat": "target", "msg": "42"}));
    assert_eq!(out["toasts"], json!([]));
}

cases!(
    a_failure_on_the_way_keeps_the_link_for_a_refresh,
    server_error("PROBE = async () => ({ ok: false, status: 502 })"),
    network_error("PROBE = async () => { throw new TypeError('offline') }"),
    message_is_there("PROBE = async () => ({ ok: true, json: async () => [{ id: 42 }] })"),
);

#[test]
fn a_chat_that_is_not_visible_keeps_the_link() {
    let out = initial_view("TARGET = async () => false", "await openInitialView()");
    assert_eq!(out["held"], json!({"chat": "target", "msg": "42"}));
    assert!(probes(&out).is_empty());
}

#[test]
fn no_link_opens_nothing() {
    let out = initial_view(
        "location = new URL('https://archive.example/?keep=1')",
        "await openInitialView()",
    );
    assert!(
        !out["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(Value::is_array)
    );
    assert!(out["events"].as_array().unwrap().contains(&json!("chats")));
    assert!(out.get("held").unwrap().is_null());
}

fn a_failed_session_check_shows_the_sign_in_form(setup: &str) {
    let out = auth_check(setup, "await MOUNT()");
    assert_eq!(
        out,
        json!({"checking": false, "failed": true, "loading": false, "seen": []})
    );
}

cases!(
    a_failed_session_check_shows_the_sign_in_form,
    server_error("AUTH = async () => ({ ok: false, status: 502 })"),
    network_error("AUTH = async () => { throw new TypeError('offline') }"),
);

#[test]
fn a_signed_in_boot_drops_the_loading_screen_before_the_first_view_loads() {
    let out = auth_check(
        "VIEW = () => new Promise(() => {})",
        "MOUNT()\nawait sleep(20)",
    );
    assert_eq!(out["seen"], json!([false]));
    assert_eq!(out["checking"], false);
}

#[test]
fn a_signed_out_answer_shows_the_form_without_loading_a_view() {
    let out = auth_check(
        r"AUTH = async () => ({ ok: true, json: async () => ({ authenticated: false, auth_required: true }) })",
        "await MOUNT()",
    );
    assert_eq!(
        out,
        json!({"checking": false, "failed": false, "loading": false, "seen": []})
    );
}

#[test]
fn signing_out_drops_the_record_and_an_expired_session_keeps_it() {
    let out = session(
        r"
const seen = {}
// A password or token session: the logout reloads the page.
await performLogout()
reloadWhenSessionEnds(isAuthenticated.value, true)
reload('https://archive.example/')
seen.password = [heldLink, RELOADS.splice(0).map((r) => r[0])]
// A single sign-on: the provider returns the browser to the site root.
reload('https://archive.example/?chat=held&msg=7')
LOGOUT_URL = 'https://idp.example/logout'
await performLogout()
reload('https://archive.example/')
seen.sso = [heldLink, RELOADS.splice(0).map((r) => r[0])]
// The session expires while the link is held.
reload('https://archive.example/?chat=held&msg=7')
sessionStorage.removeItem(SESSION_END_RELOAD_KEY)
reloadWhenSessionEnds(false, true)
reload('https://archive.example/')
seen.expired = [heldLink, RELOADS.splice(0).map((r) => r[0])]
console.log(JSON.stringify(seen))
",
    );
    assert_eq!(
        out,
        json!({"password": [null, ["reload"]], "sso": [null, ["assign"]], "expired": [{"chat": "held", "msg": "7"}, ["reload"]]})
    );
}

#[test]
fn a_chat_the_reader_opens_while_the_lookup_runs_stays_open() {
    let out = view_pick(
        "HOLD_LOOKUP = true",
        CHAT_THE_READER_OPENS_WHILE_THE_LOOKUP_RUNS_STAYS_OPEN,
    );
    assert_eq!(out["chat"], "other");
    assert_eq!(out["windows"], json!([]));
    assert_eq!(out["toasts"], json!([]));
    assert!(out.get("link").unwrap().is_null());
    assert_eq!(out["url"], "?keep=1#frag");
}

#[test]
fn a_topic_the_reader_opens_while_the_forum_probe_runs_stays_open() {
    let out = view_pick(
        "location = new URL('https://archive.example/?chat=forum&msg=42&keep=1#frag')\nHOLD_PROBE = true",
        TOPIC_THE_READER_OPENS_WHILE_THE_FORUM_PROBE_RUNS_STAYS_OPEN,
    );
    assert_eq!(json!([out["chat"], out["topic"]]), json!(["forum", 1]));
    assert_eq!(out["windows"], json!([]));
    assert!(out.get("link").unwrap().is_null());
}

fn the_links_own_picks_do_not_abandon_it(url: &str, window: Value) {
    let out = view_pick(
        &["location = new URL('https://archive.example/", url, "')"].concat(),
        "await openLinkedMessage()",
    );
    assert_eq!(out["windows"], json!([window]));
    assert_eq!(out["outlined"], true);
    assert_eq!(out["url"], "?keep=1#frag");
    assert!(out.get("link").unwrap().is_null());
    assert_eq!(out["toasts"], json!([]));
}

cases!(
    the_links_own_picks_do_not_abandon_it,
    plain_chat(
        "?chat=target&msg=42&keep=1#frag",
        json!(["target", null, 42])
    ),
    forum_topic("?chat=forum&msg=42&keep=1#frag", json!(["forum", 7, 42])),
);

#[test]
fn a_link_kept_for_a_retry_is_dropped_when_the_reader_moves_on() {
    let out = view_pick(
        "location = new URL('https://archive.example/?chat=gone&msg=42&keep=1#frag')",
        "await openLinkedMessage()\nSEEN.kept = heldLink\nawait selectChat(CHATS.other)",
    );
    assert_eq!(out["toasts"], json!(["Could not open that chat"]));
    assert_eq!(out["seen"], json!({"kept": {"chat": "gone", "msg": "42"}}));
    assert!(out.get("link").unwrap().is_null());
    assert_eq!(out["url"], "?keep=1#frag");
}

#[test]
fn a_reader_who_scrolls_up_while_the_chat_loads_keeps_their_place() {
    let out = view_pick(
        "",
        r"pane.scrollTop = 0
await selectChat(CHATS.other)
SEEN.still = VIEW_CALLS.includes('bottom')
VIEW_CALLS.length = 0
ON_WAIT = () => { pane.scrollTop = -1000 }
await selectChat(CHATS.target)
ON_WAIT = () => {}
SEEN.up = [VIEW_CALLS.includes('load'), VIEW_CALLS.includes('bottom'), pane.scrollTop]",
    );
    assert_eq!(
        out["seen"],
        json!({"still": true, "up": [true, false, -1000]})
    );
}

#[test]
fn a_chat_switch_ends_the_outline_and_the_centering() {
    let out = view_pick(
        "",
        r"await openLinkedMessage()
SEEN.before = [isJumpTarget(42), OBSERVERS.size > 0, pane.scrollTop]
await selectChat(CHATS.other)
pane.scrollTop = 0
row42.offset = 1600
relayout()
SEEN.after = [isJumpTarget(42), pane.scrollTop]",
    );
    assert_eq!(
        out["seen"],
        json!({"before": [true, true, 850], "after": [false, 0]})
    );
    assert_eq!(out["chat"], "other");
    assert_eq!(out["held"], false);
}

#[test]
fn a_forum_list_the_reader_opens_while_the_window_loads_does_not_empty_the_pane() {
    let out = view_pick(
        "HOLD_WINDOW = true",
        r"const link = openLinkedMessage()
await GATE.entered
await selectChat(CHATS.forum)
GATE.release()
await link
SEEN.loading = loading.value",
    );
    assert_eq!(
        json!([out["chat"], out["nav"]]),
        json!(["target", "topics"])
    );
    assert_eq!(out["rows"], 3);
    assert_eq!(out["seen"], json!({"loading": false}));
    assert_eq!(out["url"], "?keep=1#frag");
    assert_eq!(out["toasts"], json!([]));
}

fn a_chat_search_with_no_hits_ends_the_jump_into_the_window(search: &str) {
    let out = view_pick(
        "HOLD_WINDOW = true",
        &[
            "const link = openLinkedMessage()\nawait GATE.entered\n",
            search,
            r"
GATE.release()
await link
await sleep(350)
SEEN.smooth = SMOOTH.length
SEEN.scrollTop = pane.scrollTop
SEEN.query = messageSearchQuery.value",
        ]
        .concat(),
    );
    assert_eq!(out["chat"], "target");
    assert_eq!(out["rows"], 3);
    assert_eq!(out["outlined"], false);
    assert_eq!(out["held"], false);
    assert_eq!(
        out["seen"],
        json!({"smooth": 0, "scrollTop": 0, "query": "lantern"})
    );
    assert!(out.get("link").unwrap().is_null());
    assert_eq!(out["toasts"], json!([]));
}

cases!(
    a_chat_search_with_no_hits_ends_the_jump_into_the_window,
    started("messageSearchQuery.value = 'lantern'\nawait startChatSearch()"),
    typed("messageSearchQuery.value = 'lantern'\nonMessageSearchInput()"),
);

fn closing_a_chat_with_a_search_runs_no_search_on_the_closed_pane(search: &str) {
    let out = view_pick(
        "",
        &[
            "selectedChat.value = CHATS.target\nchatSearchOpen.value = true\n",
            search,
            r"
closeChat()
await sleep(350)
SEEN.calls = VIEW_CALLS
SEEN.search = [messageSearchQuery.value, deletedOnly.value, editedOnly.value]",
        ]
        .concat(),
    );
    assert!(out.get("chat").unwrap().is_null());
    assert_eq!(out["rows"], 0);
    assert_eq!(
        out["seen"],
        json!({"calls": [], "search": ["", false, false]})
    );
}

cases!(
    closing_a_chat_with_a_search_runs_no_search_on_the_closed_pane,
    query("messageSearchQuery.value = 'lantern'"),
    query_being_typed("messageSearchQuery.value = 'lantern'\nonMessageSearchInput()"),
    deleted_filter("deletedOnly.value = true"),
    edited_filter("editedOnly.value = true"),
);

#[test]
fn a_search_waits_for_its_own_chat() {
    let out = view_pick(
        "",
        r"selectedChat.value = CHATS.target
messageSearchQuery.value = ''
onMessageSearchInput()
selectedChat.value = null
await sleep(350)
await clearChatSearchView()
SEEN.calls = VIEW_CALLS",
    );
    assert_eq!(out["seen"], json!({"calls": []}));
    assert_eq!(out["rows"], 0);
}

#[test]
fn a_date_jump_abandons_a_link_still_opening() {
    let out = view_pick(
        "HOLD_WINDOW = true",
        r"const link = openLinkedMessage()
await GATE.entered
selectedDate.value = '2026-01-02'
await jumpToDate()
GATE.release()
await link",
    );
    assert!(out.get("link").unwrap().is_null());
    assert_eq!(out["chat"], "target");
}

#[test]
fn a_jump_to_a_chat_left_on_its_way_reports_no_success() {
    let out = view_pick(
        "",
        r"let waits = 0
ON_WAIT = () => { if (waits++ === 1) noteViewPick() }
SEEN.opened = await openNotificationTarget('target', null)",
    );
    assert_eq!(out["seen"], json!({"opened": false}));
}

#[test]
fn a_jump_ends_a_chat_search_still_waiting_for_its_debounce() {
    let out = view_pick(
        "",
        r"selectedChat.value = CHATS.target
messages.value = [{ id: 43 }, { id: 42 }]
chats.value = Object.values(CHATS)
chatSearchOpen.value = true
messageSearchQuery.value = 'first'
HITS = [{ id: 7 }]
chatSearchHits.value = HITS.slice()
messageSearchTotal.value = 1
messageSearchQuery.value = 'second'
onMessageSearchInput()
audioTrack.value = { chatId: 100, id: 42, topicId: null }
await focusAudioTrackMessage()
await sleep(350)
SEEN.search = [messageSearchQuery.value, chatSearchHits.value.length, messageSearchTotal.value]",
    );
    assert_eq!(out["seen"], json!({"search": ["", 0, 0]}));
    assert_eq!(out["outlined"], true);
}

fn a_jump_that_ends_a_filtered_search_returns_the_pane_to_its_timeline(jump: &str, flag: &str) {
    let out = view_pick(
        "",
        &[
            "selectedChat.value = CHATS.target\nchatSearchOpen.value = true\n",
            flag,
            r".value = true
messages.value = [{ id: 42, filtered: true }]
messageSearchQuery.value = 'lantern'
onMessageSearchInput()
",
            jump,
            r"
await sleep(350)
SEEN.search = [deletedOnly.value, editedOnly.value, messageSearchQuery.value]
SEEN.filteredRows = messages.value.filter((m) => m.filtered).length
SEEN.bottom = VIEW_CALLS.includes('bottom')",
        ]
        .concat(),
    );
    assert_eq!(out["seen"]["search"], json!([false, false, ""]));
    assert_eq!(out["seen"]["filteredRows"], 0);
    assert_eq!(out["seen"]["bottom"], false);
    assert_eq!(out["chat"], "target");
    assert_eq!(out["outlined"], true);
}

cases!(
    a_jump_that_ends_a_filtered_search_returns_the_pane_to_its_timeline,
    playbar_deletedonly(
        "chats.value = Object.values(CHATS)\naudioTrack.value = { chatId: 100, id: 42, topicId: null }\nawait focusAudioTrackMessage()",
        "deletedOnly"
    ),
    playbar_editedonly(
        "chats.value = Object.values(CHATS)\naudioTrack.value = { chatId: 100, id: 42, topicId: null }\nawait focusAudioTrackMessage()",
        "editedOnly"
    ),
    date_jump_deletedonly(
        "selectedDate.value = '2026-01-02'\nawait jumpToDate()",
        "deletedOnly"
    ),
    date_jump_editedonly(
        "selectedDate.value = '2026-01-02'\nawait jumpToDate()",
        "editedOnly"
    ),
);

fn a_view_change_that_keeps_the_pane_keeps_the_search_typed_in_it(change: &str) {
    let out = view_pick(
        "",
        &[
            r"selectedChat.value = CHATS.target
messages.value = [{ id: 43 }, { id: 42 }]
navStack.value.push({ type: 'topics', chatRef: 'forum' })
chatSearchOpen.value = true
HITS = [{ id: 42 }]
messageSearchQuery.value = 'lantern'
onMessageSearchInput()
",
            change,
            r"
await sleep(350)
SEEN.search = [messageSearchQuery.value, chatSearchHits.value.length, messageSearchTotal.value]",
        ]
        .concat(),
    );
    assert_eq!(out["chat"], "target");
    assert_eq!(out["seen"], json!({"search": ["lantern", 1, 1]}));
}

cases!(
    a_view_change_that_keeps_the_pane_keeps_the_search_typed_in_it,
    topics_back("navigateBackToChats()"),
    a_forum_s_topic_list("void selectChat(CHATS.forum)"),
);

fn leaving_for_the_chat_list_abandons_the_link(window: &str) {
    let out = view_pick(
        &["HOLD_WINDOW = true\n", window].concat(),
        r"const link = openLinkedMessage()
await GATE.entered
closeChat()
GATE.release()
await link",
    );
    assert!(out.get("chat").unwrap().is_null());
    assert!(out.get("link").unwrap().is_null());
    assert_eq!(out["held"], false);
    assert_eq!(out["rows"], 0);
    assert_eq!(out["toasts"], json!([]));
}

cases!(
    leaving_for_the_chat_list_abandons_the_link,
    window_answers(""),
    window_fails("WINDOW = () => ({ ok: false, status: 500 })"),
);

#[test]
fn leaving_a_link_from_its_guard_entry_drops_it() {
    let out = view_pick(
        "HOLD_WINDOW = true",
        r"const link = openLinkedMessage()
await GATE.entered
location = new URL('https://archive.example/?keep=1#frag')  // the guard entry
await selectChat(CHATS.other)
GATE.release()
await link",
    );
    assert!(out.get("link").unwrap().is_null());
    assert_eq!(out["chat"], "other");
}

fn leaving_a_link_kept_for_a_retry_from_its_guard_entry_drops_it(
    url: &str,
    setup: &str,
    leave: &str,
    chat: &str,
) {
    let out = view_pick(
        &[
            "location = new URL('https://archive.example/",
            url,
            "')\n",
            setup,
        ]
        .concat(),
        &[
            r"await openLinkedMessage()
SEEN.kept = heldLink
location = new URL('https://archive.example/?keep=1#frag')  // the guard entry
",
            leave,
        ]
        .concat(),
    );
    assert_eq!(out["seen"], json!({"kept": {"chat": chat, "msg": "42"}}));
    assert!(out.get("link").unwrap().is_null());
    assert_eq!(out["url"], "?keep=1#frag");
}

cases!(
    leaving_a_link_kept_for_a_retry_from_its_guard_entry_drops_it,
    header_back_on_a_chat(
        "?chat=target&msg=42&keep=1#frag",
        "WINDOW = () => ({ ok: false, status: 500 })\nPROBE = () => ({ ok: false, status: 502 })",
        "closeChat()",
        "target"
    ),
    topic_list_back_on_a_forum(
        "?chat=forum&msg=42&keep=1#frag",
        "PROBE = () => ({ ok: false, status: 502 })",
        "navigateBackToChats()",
        "forum"
    ),
);

#[test]
fn leaving_a_linked_forum_topic_list_abandons_the_link() {
    let out = view_pick(
        "location = new URL('https://archive.example/?chat=forum&msg=42&keep=1#frag')\nHOLD_PROBE = true",
        r"const link = openLinkedMessage()
await GATE.entered
navigateBackToChats()
GATE.release()
await link",
    );
    assert_eq!(out["nav"], "chatList");
    assert!(out.get("topic").unwrap().is_null());
    assert_eq!(out["windows"], json!([]));
    assert_eq!(out["toasts"], json!([]));
    assert!(out.get("link").unwrap().is_null());
}

#[test]
fn a_failed_window_reloads_the_chat_and_keeps_the_link() {
    let out = view_pick(
        "WINDOW = () => ({ ok: false, status: 500 })",
        "await openLinkedMessage()",
    );
    assert_eq!(out["chat"], "target");
    assert_eq!(out["rows"], 2);
    assert_eq!(out["link"], json!({"chat": "target", "msg": "42"}));
    assert_eq!(
        out["toasts"],
        json!(["Could not load messages around that message"])
    );
}

#[test]
fn a_missing_message_answer_after_the_reader_left_stays_quiet() {
    let out = view_pick(
        r"WINDOW = () => ({ ok: false, status: 500 })
HOLD_PROBE = true
PROBE = () => ({ ok: true, json: async () => [] })",
        CHAT_THE_READER_OPENS_WHILE_THE_LOOKUP_RUNS_STAYS_OPEN,
    );
    assert_eq!(out["chat"], "other");
    assert_eq!(
        out["toasts"],
        json!(["Could not load messages around that message"])
    );
    assert!(out.get("link").unwrap().is_null());
}

#[test]
fn a_forum_probe_failure_after_the_reader_left_stays_quiet() {
    let out = view_pick(
        r"location = new URL('https://archive.example/?chat=forum&msg=42&keep=1#frag')
HOLD_PROBE = true
PROBE = () => { throw new TypeError('offline') }",
        TOPIC_THE_READER_OPENS_WHILE_THE_FORUM_PROBE_RUNS_STAYS_OPEN,
    );
    assert_eq!(json!([out["chat"], out["topic"]]), json!(["forum", 1]));
    assert_eq!(out["toasts"], json!([]));
    assert!(out.get("link").unwrap().is_null());
}

#[test]
fn a_forum_probe_server_error_after_the_reader_left_stays_quiet() {
    let out = view_pick(
        r"location = new URL('https://archive.example/?chat=forum&msg=42&keep=1#frag')
HOLD_PROBE = true
PROBE = () => ({ ok: false, status: 502 })",
        TOPIC_THE_READER_OPENS_WHILE_THE_FORUM_PROBE_RUNS_STAYS_OPEN,
    );
    assert_eq!(json!([out["chat"], out["topic"]]), json!(["forum", 1]));
    assert_eq!(out["toasts"], json!([]));
    assert!(out.get("link").unwrap().is_null());
}

#[test]
fn a_forum_probe_answer_read_after_the_reader_left_opens_no_topic() {
    let out = view_pick(
        r"location = new URL('https://archive.example/?chat=forum&msg=42&keep=1#frag')
PROBE = () => ({ ok: true, json: async () => { await GATE.wait(); return [{ id: 42, reply_to_top_id: 7 }] } })",
        CHAT_THE_READER_OPENS_WHILE_THE_LOOKUP_RUNS_STAYS_OPEN,
    );
    assert_eq!(out["chat"], "other");
    assert!(out.get("topic").unwrap().is_null());
    assert_eq!(out["windows"], json!([]));
    assert!(out.get("link").unwrap().is_null());
}

#[test]
fn a_chat_link_the_reader_leaves_is_dropped() {
    let out = view_pick(
        "location = new URL('https://archive.example/?chat=target&keep=1#frag')\nHOLD_LOOKUP = true",
        CHAT_THE_READER_OPENS_WHILE_THE_LOOKUP_RUNS_STAYS_OPEN,
    );
    assert_eq!(out["chat"], "other");
    assert!(out.get("link").unwrap().is_null());
    assert_eq!(out["url"], "?keep=1#frag");
}

#[test]
fn picking_the_linked_chat_again_ends_the_outline() {
    let out = view_pick(
        "",
        "await openLinkedMessage()\nSEEN.before = isJumpTarget(42)\nawait selectChat(CHATS.target)",
    );
    assert_eq!(
        json!([out["seen"]["before"], out["outlined"]]),
        json!([true, false])
    );
}

#[test]
fn a_later_jump_to_the_same_message_is_an_ordinary_jump() {
    let out = view_pick(
        "",
        r"await openLinkedMessage()
const held = OBSERVERS.size > 0
stopHoldingJumpTarget()  // the reader scrolls
await scrollToMessage(42)
SEEN.smooth = SMOOTH
SEEN.held = [held, OBSERVERS.size > 0]",
    );
    assert_eq!(
        out["seen"],
        json!({"smooth": [{"behavior": "smooth", "block": "center"}], "held": [true, false]})
    );
}

#[test]
fn a_forum_link_to_a_message_the_archive_lacks_says_so_once() {
    let out = view_pick(
        r"location = new URL('https://archive.example/?chat=forum&msg=99999&keep=1#frag')
PROBE = () => ({ ok: true, json: async () => [] })",
        "await openLinkedMessage()",
    );
    assert_eq!(out["toasts"], json!(["Linked message unavailable"]));
    assert!(out.get("link").unwrap().is_null());
    assert_eq!(out["windows"], json!([]));
}

#[test]
fn a_forum_link_stays_held_after_a_server_error() {
    let out = view_pick(
        r"location = new URL('https://archive.example/?chat=forum&msg=42&keep=1#frag')
PROBE = () => ({ ok: false, status: 502 })",
        "await openLinkedMessage()",
    );
    assert_eq!(out["toasts"], json!(["Could not locate that topic"]));
    assert_eq!(out["link"], json!({"chat": "forum", "msg": "42"}));
}

fn a_reload_never_reopens_a_link_the_reader_left(
    landing: &str,
    before_wait: &str,
    after_wait: &str,
) {
    let out = view_pick(
        "HOLD_WINDOW = true",
        &[
            r"const link = openLinkedMessage()
await GATE.entered
const underGuard = location.href
const guardEntry = 'https://archive.example/?keep=1#frag'
location = new URL(guardEntry)
",
            before_wait,
            "GATE.release()\nawait link\n",
            after_wait,
            r"SEEN.before = [selectedChat.value.ref, WINDOWS.length]
selectedChat.value = null  // a new page
reload(",
            landing,
            ")\nawait openLinkedMessage()",
        ]
        .concat(),
    );
    assert_eq!(out["seen"]["before"], json!(["other", 1]));
    assert!(out.get("chat").unwrap().is_null());
    assert_eq!(out["windows"].as_array().unwrap().len(), 1);
    assert!(out.get("link").unwrap().is_null());
}

cases!(
    a_reload_never_reopens_a_link_the_reader_left,
    after_it_opened_the_entry_under_the_guard("underGuard", "", "await selectChat(CHATS.other)\n"),
    after_it_opened_the_guard_entry("guardEntry", "", "await selectChat(CHATS.other)\n"),
    while_it_loaded_the_entry_under_the_guard("underGuard", "await selectChat(CHATS.other)\n", ""),
    while_it_loaded_the_guard_entry("guardEntry", "await selectChat(CHATS.other)\n", ""),
);

fn a_reload_retries_a_link_kept_for_a_retry(landing: &str) {
    let out = view_pick(
        "WINDOW = () => ({ ok: false, status: 500 })\nPROBE = () => ({ ok: false, status: 502 })",
        &[
            r"const underGuard = location.href
const guardEntry = 'https://archive.example/?keep=1#frag'
await openLinkedMessage()
SEEN.kept = heldLink
selectedChat.value = null  // a new page
WINDOW = () => ({ ok: true, json: async () => [{ id: 42 }, { id: 41 }, { id: 40 }] })
reload(",
            landing,
            ")\nawait openLinkedMessage()",
        ]
        .concat(),
    );
    assert_eq!(out["chat"], "target");
    assert_eq!(
        out["windows"],
        json!([["target", null, 42], ["target", null, 42]])
    );
    assert_eq!(
        out["seen"],
        json!({"kept": {"chat": "target", "msg": "42"}})
    );
    assert_eq!(out["outlined"], true);
    assert!(out.get("link").unwrap().is_null());
}

cases!(
    a_reload_retries_a_link_kept_for_a_retry,
    the_entry_under_the_guard("underGuard"),
    the_guard_entry("guardEntry"),
);

fn late_layout_keeps_the_target_centered_until_the_reader_scrolls(reduced: &str) {
    let out = center(
        &[
            "REDUCED = ",
            reduced,
            r"
seen.found = await scrollToMessage(42, false, true)
seen.smooth = SMOOTH.length
seen.landed = pane.scrollTop
// A picture in a row below the target gets its size and pushes the target.
node.offset = 1300
below.offset = 1500
resize(below)
seen.afterRowResize = pane.scrollTop
// Vue draws the target anew: a new node, found by its id. Then the pane gets
// shorter (a bar opens above it).
node = makeNode(1500, 100)
rows[1] = node
pane.clientHeight = 300
resize(pane)
seen.afterPaneResize = pane.scrollTop
// The reader scrolls: the hold ends at once.
input('wheel')
seen.live = RESIZE !== null
seen.outlined = isJumpTarget(42)",
        ]
        .concat(),
    );
    assert_eq!(
        out,
        json!({"found": true, "smooth": 0, "landed": 850, "afterRowResize": 1150, "afterPaneResize": 1400, "live": false, "outlined": true})
    );
}

cases!(
    late_layout_keeps_the_target_centered_until_the_reader_scrolls,
    normal("false"),
    reduced_motion("true"),
);

#[test]
fn a_link_to_an_album_member_centers_its_picture() {
    let out = center(
        r#"const picture = { getBoundingClientRect: () => ({ top: 1100 - pane.scrollTop, height: 50 }) }
node.querySelector = (selector) => (selector === '[data-album-message-id="42"]' ? picture : null)
await scrollToMessage(42, false, true)
seen.pictureTop = picture.getBoundingClientRect().top"#,
    );
    assert_eq!(out, json!({"pictureTop": 175}));
}

#[test]
fn a_target_taller_than_the_pane_lands_with_its_top_at_the_top() {
    let out = center(
        r"node = makeNode(1000, 1000)
rows[1] = node
await scrollToMessage(42, false, true)
seen.top = node.getBoundingClientRect().top",
    );
    assert_eq!(out, json!({"top": 0}));
}

fn every_kind_of_reader_input_and_the_time_limit_end_the_hold(stop: &str) {
    let out = center(
        &[
            "await scrollToMessage(42, false, true)\nseen.before = RESIZE !== null\n",
            stop,
            "\nseen.after = RESIZE !== null",
        ]
        .concat(),
    );
    assert_eq!(out, json!({"before": true, "after": false}));
}

cases!(
    every_kind_of_reader_input_and_the_time_limit_end_the_hold,
    touchstart("input('touchstart')"),
    pointerdown("input('pointerdown')"),
    keydown("input('keydown')"),
    timer("TIMERS.find((t) => t.ms === 8000).fn()"),
);

#[test]
fn a_key_stopped_on_its_way_still_ends_the_hold() {
    let out = center(
        r"await scrollToMessage(42, false, true)
seen.before = RESIZE !== null
stoppedInput('keydown')
seen.after = RESIZE !== null",
    );
    assert_eq!(out, json!({"before": true, "after": false}));
}

#[test]
fn other_jumps_keep_their_smooth_scroll() {
    let out = center(
        r"seen.found = await scrollToMessage(42)
seen.smooth = SMOOTH
seen.scrollTop = pane.scrollTop
seen.held = RESIZE !== null",
    );
    assert_eq!(
        out,
        json!({"found": true, "smooth": [{"behavior": "smooth", "block": "center"}], "scrollTop": 0, "held": false})
    );
}

#[test]
fn search_windows_keep_filters_but_direct_links_reach_hidden_messages() {
    for instant in [true, false] {
        let drive = format!(
            "selectedChat.value = CHATS.target\nawait loadMessagesAroundId(42, null, {instant})\nSEEN.urls = WINDOW_URLS\nSEEN.contiguous = messageWindowIsContiguous.value"
        );
        let out = view_pick("", &drive);
        let urls = out["seen"]["urls"].as_array().unwrap();
        assert_eq!(urls.len(), 2);
        for url in urls {
            for flag in ["hide_service=1", "hide_pending_media=1"] {
                assert_eq!(url.as_str().unwrap().contains(flag), instant);
            }
        }
        assert_eq!(out["seen"]["contiguous"], !instant);
    }
}

fn in_chat_jump_ends_link(jump: &str) {
    let out = view_pick(
        "HOLD_WINDOW = true",
        &[
            "const link = openLinkedMessage()\nawait GATE.entered\nawait ",
            jump,
            "\nGATE.release()\nawait link",
        ]
        .concat(),
    );
    assert!(out.get("link").unwrap().is_null());
    assert_eq!(out["chat"], "target");
}

cases!(
    in_chat_jump_ends_link,
    reply("jumpToReply(41)"),
    gallery("jumpToMessage({ message_id: 41 })"),
    deleted_row("showDeletedInChat({ id: 41 })"),
    lightbox("(lightboxMedia.value = { id: 41 }, lightboxShowInChat())"),
);

fn in_chat_jump_ends_typed_search(jump: &str) {
    let out = view_pick(
        "",
        &[
            concat!(r"selectedChat.value = CHATS.target
messages.value = [{ id: 43 }]
chatSearchOpen.value = true
HITS = [{ id: 42 }]
messageSearchQuery.value = 'lantern'
onMessageSearchInput()
await", " "),
            jump,
            "\nawait sleep(350)\nSEEN.search = [messageSearchQuery.value, chatSearchHits.value.length]",
        ]
        .concat(),
    );
    assert_eq!(out["seen"], json!({"search": ["", 0]}));
}

cases!(
    in_chat_jump_ends_typed_search,
    reply("jumpToReply(41)"),
    gallery("jumpToMessage({ message_id: 41 })"),
    deleted_row("showDeletedInChat({ id: 41 })"),
    lightbox("(lightboxMedia.value = { id: 41 }, lightboxShowInChat())"),
);

fn check_waits(seen: &Value, minimum: impl Fn(&str) -> u64) {
    let acted = seen["acted"].as_object().unwrap();
    assert!(!acted.is_empty());
    for (name, actions) in acted {
        assert_eq!(actions, &json!([]), "{name} acted after the view changed");
        assert!(
            seen["waits"][name].as_u64().unwrap() >= minimum(name),
            "{name}"
        );
    }
}

fn no_jump_acts_after_a_view_change_at_any_wait(setup: &str, change: &str, lookup_fails: bool) {
    let drive = [
        r#"
const fromChat = (chat, rows = []) => { selectedChat.value = chat; messages.value = rows }
const JUMPS = {
    'link to a chat': () => { reload('https://archive.example/?chat=target&msg=42'); return openLinkedMessage() },
    'link to a forum topic': () => { reload('https://archive.example/?chat=forum&msg=42'); return openLinkedMessage() },
    'notification to a chat': () => openNotificationTarget('target', 42),
    'notification to a forum topic': () => openNotificationTarget('forum', 42),
    't.me link': () => { chats.value = []; return openTelegramLink({ markedId: 100, username: null, messageId: 42 }) },
    'forward origin': () => {
        chats.value = []
        forwardOriginChats.value = {}
        _forwardOriginResolves.clear()
        _forwardOriginListPromise = null
        return openForwardOrigin({ raw_data: { forward_origin: { chat_id: 100, message_id: 42 } } })
    },
    'sidebar search step': () => {
        searchQuery.value = 'lantern'
        messageSearch.value = { results: [{ chat: CHATS.other, id: 7 }], loading: false, hasMore: true, error: '', total: 2, index: 0 }
        return openGlobalMessageAt(1)
    },
    'tag result': () => {
        fromChat(CHATS.other, [{ id: 7 }])
        messageSearchQuery.value = '#lantern'
        chatSearchTag.value = '#lantern'
        return openTagResultInChat({ chat_ref: 'target', id: 42 })
    },
    'date jump': () => { fromChat(CHATS.target); selectedDate.value = '2026-01-02'; return jumpToDate() },
    'playbar to a chat': () => {
        chats.value = Object.values(CHATS)
        audioTrack.value = { chatId: 100, id: 42, topicId: null }
        return focusAudioTrackMessage()
    },
    'playbar to a forum topic': () => {
        chats.value = Object.values(CHATS)
        audioTrack.value = { chatId: 200, id: 42, topicId: 7 }
        return focusAudioTrackMessage()
    },
    'chat search': () => {
        fromChat(CHATS.target, [{ id: 43 }])
        HITS = [{ id: 42 }]
        messageSearchQuery.value = 'lantern'
        return startChatSearch()
    },
    // The jumps inside the open chat: a reply, the gallery, a deleted row's
    // "Show in chat", the lightbox's "Show in chat".
    'reply jump': () => { fromChat(CHATS.target, [{ id: 43 }]); return jumpToReply(42) },
    'gallery jump': () => {
        fromChat(CHATS.target, [{ id: 43 }])
        showMediaGallery.value = true
        return jumpToMessage({ message_id: 42 })
    },
    'deleted row in chat': () => {
        fromChat(CHATS.target, [{ id: 43 }])
        deletedOnly.value = true
        return showDeletedInChat({ id: 42 })
    },
    'lightbox in chat': () => {
        fromChat(CHATS.target, [{ id: 43 }])
        lightboxMedia.value = { id: 42 }
        return lightboxShowInChat()
    },
}
"#,
        &format!("const CHANGE = {}\n", dumps(&json!(change))),
        r"
const view = () => JSON.stringify([selectedChat.value?.ref ?? null, selectedPaneTopic.value?.id ?? null,
    navStack.value.map((entry) => entry.type)])
SEEN.waits = {}
SEEN.acted = {}
SEEN.control = {}
for (const [name, start] of Object.entries(JUMPS)) {
    SEEN.acted[name] = []
    for (let k = 0; ; k++) {
        selectedChat.value = null
        selectedPaneTopic.value = null
        navStack.value = [{ type: 'chatList', filter: 'all' }]
        messages.value = []
        messageSearchQuery.value = ''
        searchQuery.value = ''
        resetChatSearchState()
        HITS = []
        messageHighlight.value = null
        noteViewPick()
        SMOOTH.length = 0
        TOASTS.length = 0
        pane.scrollTop = 0
        let waits = 0
        let after = null
        ON_WAIT = () => {
            if (waits++ !== k) return
            // A typed chat search, or a view change that keeps the query and
            // the pane (a forum's topic list, the topics' Back).
            noteViewPick()
            if (CHANGE === 'typed search') messageSearchQuery.value = 'typed'
            after = { view: view(), query: messageSearchQuery.value, highlight: JSON.stringify(messageHighlight.value),
                smooth: SMOOTH.length, scrollTop: pane.scrollTop, toasts: TOASTS.length, focuses: FOCUSES }
        }
        await start()
        await sleep(20)
        ON_WAIT = () => {}
        if (after === null) {
            SEEN.waits[name] = waits
            SEEN.control[name] = { outlined: isJumpTarget(42), held: OBSERVERS.size > 0,
                chat: selectedChat.value?.ref ?? null, toasts: [...TOASTS] }
            break
        }
        const acts = []
        if (view() !== after.view) acts.push('picked ' + view())
        if (messageSearchQuery.value !== after.query) acts.push('changed the query')
        if (JSON.stringify(messageHighlight.value) !== after.highlight) acts.push('highlighted')
        if (isJumpTarget(42)) acts.push('outlined')
        if (SMOOTH.length !== after.smooth || pane.scrollTop !== after.scrollTop) acts.push('scrolled')
        if (OBSERVERS.size) acts.push('held')
        if (TOASTS.length !== after.toasts) acts.push('toasted ' + TOASTS.slice(after.toasts).join())
        if (FOCUSES !== after.focuses) acts.push('focused')
        if (acts.length) SEEN.acted[name].push([k, acts])
    }
}
",
    ]
    .concat();
    let out = view_pick(setup, &drive);
    let seen = &out["seen"];
    check_waits(seen, |name| {
        if lookup_fails {
            1
        } else if [
            "reply jump",
            "gallery jump",
            "deleted row in chat",
            "lightbox in chat",
        ]
        .contains(&name)
        {
            3
        } else {
            4
        }
    });
    let control = seen["control"].as_object().unwrap();
    assert!(!control.is_empty());
    if lookup_fails {
        assert_eq!(
            control["t.me link"]["toasts"],
            json!(["That link points at a chat this archive does not hold"])
        );
        assert_eq!(
            control["date jump"]["toasts"],
            json!(["No messages found for this date"])
        );
    } else {
        for (name, done) in control {
            if setup.is_empty() {
                let chat = if name.contains("forum") {
                    "forum"
                } else {
                    "target"
                };
                assert_eq!(done["chat"], chat, "{name}");
                assert_eq!(done["outlined"], true, "{name}");
                assert_eq!(done["toasts"], json!([]), "{name}");
                let holds = name == "sidebar search step"
                    || (name.contains("link") && !name.contains("t.me"));
                assert_eq!(done["held"], holds, "{name}");
            } else {
                assert_eq!(
                    done["toasts"],
                    json!(["Could not load messages around that message"]),
                    "{name}"
                );
            }
        }
    }
}

cases!(
    no_jump_acts_after_a_view_change_at_any_wait,
    ok_typed_search("", "typed search", false),
    ok_kept_query("", "kept query", false),
    window_fails_typed_search(
        "WINDOW = () => ({ ok: false, status: 500 })",
        "typed search",
        false
    ),
    window_fails_kept_query(
        "WINDOW = () => ({ ok: false, status: 500 })",
        "kept query",
        false
    ),
    lookup_fails_typed_search("LOOKUP_FAILS = true", "typed search", true),
    lookup_fails_kept_query("LOOKUP_FAILS = true", "kept query", true),
);

fn no_pane_loader_acts_after_a_view_change_at_any_wait(setup: &str) {
    let out = view_pick(
        setup,
        r"
const fromChat = (chat, rows = [{ id: 43 }]) => { selectedChat.value = chat; messages.value = rows }
const LOADERS = {
    'chat pick': () => selectChat(CHATS.target),
    'topic pick': () => selectTopic(CHATS.forum, { id: 7, title: 'Topic 7' }),
    'cleared search': () => { fromChat(CHATS.target); return clearChatSearchView() },
    'back to the newest': () => { fromChat(CHATS.target); viewingPinnedWindow.value = true; return scrollToLatest() },
    'viewer switch': () => {
        fromChat(CHATS.target)
        HITS = [{ id: 42 }]
        messageSearchQuery.value = 'lantern'
        return refreshTimelineAfterViewerFilter()
    },
    'tag in the chat': () => { fromChat(CHATS.target); HITS = [{ id: 42 }]; return openChatTagSearch('#lantern') },
    'hit list row': () => {
        fromChat(CHATS.target)
        HITS = [{ id: 42 }]
        messageSearchQuery.value = 'lantern'
        chatSearchHits.value = HITS.slice()
        messageSearchTotal.value = 1
        chatSearchListOpen.value = true
        return selectChatSearchListResult(0)
    },
    'show as chat': () => {
        fromChat(CHATS.target)
        HITS = [{ id: 42 }]
        messageSearchQuery.value = '#lantern'
        chatSearchTag.value = '#lantern'
        chatSearchHits.value = HITS.slice()
        messageSearchTotal.value = 1
        chatSearchListOpen.value = true
        return toggleChatSearchList()
    },
}

SEEN.waits = {}
SEEN.acted = {}
SEEN.control = {}
const searched = () => [chatSearchHitsSeq, messageSearchNavSeq].join()
for (const [name, start] of Object.entries(LOADERS)) {
    SEEN.acted[name] = []
    for (let k = 0; ; k++) {
        selectedChat.value = null
        selectedPaneTopic.value = null
        navStack.value = [{ type: 'chatList', filter: 'all' }]
        messages.value = []
        messageSearchQuery.value = ''
        resetChatSearchState()
        chatSearchTag.value = null
        chatSearchListOpen.value = false
        viewingPinnedWindow.value = false
        HITS = []
        noteViewPick()
        VIEW_CALLS.length = 0
        TOASTS.length = 0
        let waits = 0
        let after = null
        ON_WAIT = () => {
            if (waits++ !== k) return
            noteViewPick()
            after = { bottom: VIEW_CALLS.filter((c) => c === 'bottom').length, searched: searched(), toasts: TOASTS.length }
        }
        await start()
        await sleep(20)
        ON_WAIT = () => {}
        if (after === null) {
            SEEN.waits[name] = waits
            SEEN.control[name] = { bottom: VIEW_CALLS.includes('bottom'), hits: chatSearchHits.value.length,
                outlined: isJumpTarget(42) }
            break
        }
        const acts = []
        if (VIEW_CALLS.filter((c) => c === 'bottom').length !== after.bottom) acts.push('scrolled to the bottom')
        if (searched() !== after.searched) acts.push('searched')
        if (isJumpTarget(42)) acts.push('outlined')
        if (TOASTS.length !== after.toasts) acts.push('toasted ' + TOASTS.slice(after.toasts).join())
        if (acts.length) SEEN.acted[name].push([k, acts])
    }
}
",
    );
    let seen = &out["seen"];
    check_waits(seen, |_| 1);
    let control = seen["control"].as_object().unwrap();
    assert!(!control.is_empty());
    if setup.is_empty() {
        for name in [
            "chat pick",
            "topic pick",
            "cleared search",
            "back to the newest",
            "viewer switch",
        ] {
            assert_eq!(control[name]["bottom"], true, "{name}");
        }
        for name in ["viewer switch", "tag in the chat"] {
            assert_eq!(control[name]["hits"], 1, "{name}");
        }
        for name in ["hit list row", "show as chat"] {
            assert_eq!(control[name]["outlined"], true, "{name}");
        }
    }
}

cases!(
    no_pane_loader_acts_after_a_view_change_at_any_wait,
    ok(""),
    window_fails("WINDOW = () => ({ ok: false, status: 500 })"),
);

const CHAT_THE_READER_OPENS_WHILE_THE_LOOKUP_RUNS_STAYS_OPEN: &str = r"const link = openLinkedMessage()
await GATE.entered
await selectChat(CHATS.other)
GATE.release()
await link";

const TOPIC_THE_READER_OPENS_WHILE_THE_FORUM_PROBE_RUNS_STAYS_OPEN: &str = r"const link = openLinkedMessage()
await GATE.entered
await selectTopic(CHATS.forum, TOPICS.forum[0])
GATE.release()
await link";
