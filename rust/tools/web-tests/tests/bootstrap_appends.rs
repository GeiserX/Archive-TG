// SPDX-License-Identifier: GPL-3.0-or-later
use ta_web_tests::*;

fn append(drive: &str) -> Value {
    run_setup_program(
        &HTML,
        &[
            "const STICK_TO_BOTTOM_PX = ",
            "const sortTimeCache = new WeakMap()",
            "const messageSortTime = (msg) =>",
            "const compareMessagesDesc = (a, b) =>",
            "const sortedLoadedMessages = computed(",
            "const messageWindowIsContiguous = ref(false)",
            "const messageIdKey = (msg) =>",
            "const messageCursor = (msg) =>",
            "const oldestMessageFrom = (messageList) =>",
            "const updateOldestMessageCursor = (loadedMessages) =>",
            "const newestLoadedMessageId = () =>",
            "const resetMessagePagination = () =>",
            "const messageBelongsToCurrentTopic = (msg) =>",
            "const appendKeepsWindowContiguous = (added, overlapsWindow) =>",
            "const upsertMessages = (incomingMessages, ",
            "const isNearMessageBottom = (container) =>",
            "const checkForNewMessages = async () =>",
            "const loadMessages = async () =>",
            "const messageView = computed(() =>",
            "const sortedMessages = computed(() => messageView.value.rows)",
            "const AUDIO_QUEUE_MAX_PAGES = ",
            "const audioMediaKind = (msg) =>",
            "const audioMessageChatId = (msg) =>",
            "const audioMessageMediaId = (msg) =>",
            "const audioTrackFromMessage = (msg) =>",
            "const audioQueueSeedIsContiguous = () =>",
            "const buildAudioQueue = (msg) =>",
            "const audioTrackFromMediaItem = (item, kind, chatName, chatRef) =>",
            "const audioTracksFromMediaItems = (items, track) =>",
            "const audioTrackTime = (track) =>",
            "const mergeAudioQueue = (tracks) =>",
            "const audioQueueBelongsToTrack = (track) =>",
            "const audioQueueEdgeTrack = (newest) =>",
            "const audioQueueEdgeMediaId = (newest) =>",
            "const seedAudioQueueAroundTrack = async (track) =>",
            "const extendAudioQueueFromMedia = async (track) =>",
            "const extendAudioQueueNewer = async () =>",
            "const currentAudioQueueIndex = () =>",
            "const playAdjacentAudio = (step) =>",
            "const playNextAudio = async () =>",
            "const playAudioMessage = (msg) =>",
        ],
        &[
            r"
// The real poll logs what it added; keep stdout to the one JSON line the runner
// parses, and hand the tests a private channel for it (``emit``).
const emit = console.log.bind(console)
console.log = () => {}
const ref = (v) => ({ value: v })
const computed = (fn) => ({ get value() { return fn() } })
const moment = { utc: (s) => { const t = Date.parse(/(Z|[+-]\d\d:?\d\d)$/.test(s) ? s : s + 'Z')
    return { isValid: () => !Number.isNaN(t), valueOf: () => t } } }
const messages = ref([])
const page = ref(0)
const hasMore = ref(true)
const loading = ref(false)
const hasMoreNewer = ref(false)
const loadingNewer = ref(false)
const newerLoadError = ref('')
const messagesLoadError = ref(false)
const viewingPinnedWindow = ref(false)
const unseenMessageCount = ref(0)
const messageHighlight = ref(null)
const selectedMessage = ref(null)
const previewFallback = ref({})
const hidePendingMedia = { value: false }
const hideServiceMessages = { value: false }
const explicitJumpRows = new WeakSet()
const viewerFilterParams = () => ''
const resetPendingMediaNotice = () => {}
const syncPendingMediaNotice = () => {}
const isAuthenticated = ref(true)
const messageSearchQuery = ref('')
const messageSearchTotal = { value: 0 }
const messageSearchTotalCapped = { value: false }
const messageSearchTotalLoading = { value: false }
const messageSearchCountError = { value: false }
const messageSearchIndex = { value: 0 }
let messageSearchNavSeq = 0
const deletedOnly = ref(false)
const editedOnly = ref(false)
const selectedChat = ref({ id: 7, ref: 'r7', title: 'chat' })
const selectedPaneTopic = ref(null)
const pinnedMessages = ref([])
const showPinnedOnly = ref(false)
const messagesContainer = ref({ scrollTop: 0 })
const notificationPermission = ref('denied')
const document = { hidden: false }
let newestMessageId = null
let newestMessageCursor = null
let newerLoadRequestSeq = 0
let chatVersion = 0
let isRefreshing = false
let messagesScrollObserver = null
const loadMoreSentinel = ref(null)
const GENERAL_TOPIC_ID = 1
let TOPIC = null
const activeTopicId = () => TOPIC
const resetCalendarAvailability = () => {}
const showToast = () => {}
const showNotification = () => {}
const clearMessageVersionsCache = () => {}
const isVersionsPanelOpenFor = () => false
const loadMessageVersions = () => {}
const loadPinnedMessages = () => {}
const scrollToBottom = () => {}
const nextTick = async (fn) => { if (fn) fn() }

// The archive: message ids ascending with time, every one a voice note.
const stamp = (n) => `2026-07-01T00:00:${String(n).padStart(2, '0')}`
const messageRow = (n) => ({
    id: n, chat_id: 7, date: stamp(n),
    media: { id: `m${n}`, type: 'voice', duration: 1 },
})
let SERVER = []
// Every page the endpoint returns is BOUNDED. That bound is the whole reason a
// poll can fail to reach back to the loaded window.
const PANE_PAGE = 3
const URLS = []
const fetch = async (url) => {
    URLS.push(url)
    const params = new URL(url, 'http://viewer').searchParams
    const beforeId = params.get('before_id')
    const afterId = params.get('after_id')
    let rows = SERVER.slice()
    if (afterId != null) {
        rows = rows.filter(n => n > Number(afterId)).slice(0, PANE_PAGE)
    } else {
        if (beforeId != null) rows = rows.filter(n => n < Number(beforeId))
        rows = rows.slice(-PANE_PAGE)
    }
    rows = rows.slice().reverse().map(messageRow)   // newest-first response contract
    return { ok: true, status: 200, json: async () => rows }
}

// ---- audio queue: the media endpoint, paged like the real one ----
const noDownload = ref(false)
const audioError = ref('')
const audioQueue = ref([])
const audioTrack = ref(null)
const audioAutoAdvanceHalted = ref(false)
let audioConsecutiveFailures = 0
const getChatName = (chat) => chat.title
const getMediaUrl = (msg) => `/media/${msg.id}.ogg`
const getSenderName = () => 'someone'
const isAudioFile = (msg) => msg.media?.type === 'voice'
const isCurrentAudioMessage = () => false
const toggleAudioPlayback = () => {}
const PLAYED = []
const loadAudioTrack = (track) => { audioTrack.value = track; PLAYED.push(track.id) }
const MEDIA_PAGE = 3
const REQUESTED = []
const fetchAudioQueuePage = async (chatRef, kind, cursor, direction = 'older') => {
    REQUESTED.push([cursor ?? null, direction])
    const table = SERVER.map(n => ({
        id: `m${n}`, message_id: n, chat_id: 7,
        media_url: `/media/${n}.ogg`, message_date: stamp(n),
    }))
    const at = cursor ? table.findIndex(m => m.id === cursor) : -1
    if (cursor && at < 0) return { items: [], has_more: false }
    const rest = direction === 'newer'
        ? table.slice(at + 1)
        : (at < 0 ? table.slice() : table.slice(0, at)).reverse()
    return { items: rest.slice(0, MEDIA_PAGE), has_more: rest.length > MEDIA_PAGE }
}
// playAudioMessage deliberately does NOT await the queue growth (the click
// gesture has to reach play() first), so drain the microtask/timer queues.
const flush = async () => { for (let i = 0; i < 12; i++) await new Promise(r => setImmediate(r)) }
",
            &search_predicates(&HTML),
            "\n",
            setup_function(&HTML, "const handleWebSocketMessage = (data) => {"),
        ]
        .concat(),
        &[
            r"
const openChat = async (ids) => {
    SERVER = ids.slice()
    messages.value = []
    loading.value = false
    messageSearchQuery.value = ''
    URLS.length = 0
    resetMessagePagination()
    await loadMessages()
}
const windowState = () => ({
    visible: sortedMessages.value.map(m => m.id),
    contiguous: messageView.value.contiguous,
})
const playFrom = async (clickedId) => {
    REQUESTED.length = 0
    PLAYED.length = 0
    audioQueue.value = []
    audioTrack.value = null
    audioQueueCursor = null
    audioQueueHasOlder = false
    audioQueueCursorNewer = null
    audioQueueHasNewer = false
    audioQueueFetching = false
    playAudioMessage(messageRow(clickedId))
    await flush()
    const seeded = { queue: audioQueue.value.map(t => t.id), requested: REQUESTED.slice() }
    const armedFrom = audioQueueCursorNewer
    for (let i = 0; i < 60; i++) {
        if (!await playNextAudio()) break
    }
    return { seeded, armedFrom, played: PLAYED.slice(), requested: REQUESTED.slice() }
}
",
            drive,
        ]
        .concat(),
    )
}

#[test]
fn a_burst_bigger_than_one_page_leaves_the_window_sparse() {
    let out = append(
        r"
(async () => {
    await openChat([1, 2, 3, 4, 5])
    const before = windowState()
    // Seven messages arrive between two ticks; the poll's page holds three.
    SERVER = Array.from({ length: 12 }, (_, i) => i + 1)
    await checkForNewMessages()
    const after = windowState()
    emit(JSON.stringify({ before, after, playback: await playFrom(3) }))
})();
",
    );
    assert_eq!(out["before"]["visible"], json!([5, 4, 3]));
    assert_eq!(out["before"]["contiguous"], true);
    assert_eq!(out["after"]["visible"], json!([12, 11, 10, 5, 4, 3]));
    assert_eq!(out["after"]["contiguous"], false);
    assert_eq!(
        out["playback"]["played"],
        json!([3, 4, 5, 6, 7, 8, 9, 10, 11, 12])
    );
    assert_eq!(out["playback"]["seeded"]["queue"], json!([1, 2, 3]));
    assert_eq!(out["playback"]["armedFrom"], "m3");
}

#[test]
fn a_burst_smaller_than_one_page_keeps_the_optimisation() {
    let out = append(
        r"
(async () => {
    await openChat([1, 2, 3, 4, 5])
    // Two arrivals: the latest page (7, 6, 5) still carries a row we hold.
    SERVER = [1, 2, 3, 4, 5, 6, 7]
    await checkForNewMessages()
    const after = windowState()
    emit(JSON.stringify({ after, playback: await playFrom(3) }))
})();
",
    );
    assert_eq!(out["after"]["visible"], json!([7, 6, 5, 4, 3]));
    assert_eq!(out["after"]["contiguous"], true);
    assert_eq!(
        out["playback"]["seeded"]["queue"],
        json!([1, 2, 3, 4, 5, 6, 7])
    );
    assert_eq!(
        out["playback"]["seeded"]["requested"],
        json!([["m3", "older"]])
    );
    assert_eq!(out["playback"]["armedFrom"], "m7");
    assert_eq!(out["playback"]["played"], json!([3, 4, 5, 6, 7]));
}

#[test]
fn a_removal_only_tick_leaves_the_flag_alone() {
    let out = append(
        r"
(async () => {
    await openChat([1, 2, 3])
    const before = windowState()
    SERVER = [1, 3]                       // message 2 was hard-deleted upstream
    await checkForNewMessages()
    const afterRemoval = windowState()
    SERVER = [1, 3, 4]                    // ...and now a new message arrives
    await checkForNewMessages()
    emit(JSON.stringify({ before, afterRemoval, afterArrival: windowState() }))
})();
",
    );
    assert_eq!(out["before"]["visible"], json!([3, 2, 1]));
    assert_eq!(out["before"]["contiguous"], true);
    assert_eq!(out["afterRemoval"]["visible"], json!([3, 1]));
    assert_eq!(out["afterRemoval"]["contiguous"], true);
    assert_eq!(out["afterArrival"]["visible"], json!([4, 3, 1]));
    assert_eq!(out["afterArrival"]["contiguous"], true);
}

#[test]
fn the_socket_frame_is_checked_at_the_same_chokepoint() {
    let out = append(
        r"
(async () => {
    await openChat([1, 2, 3])
    // The socket was down while 4..12 were archived; on reconnect it delivers 12.
    SERVER = Array.from({ length: 12 }, (_, i) => i + 1)
    handleWebSocketMessage({ type: 'new_message', chat_ref: 'r7', message: messageRow(12) })
    const afterGap = windowState()
    const playback = await playFrom(3)
    // The live case: the pane is the tail and the frame is the next message.
    await openChat([1, 2, 3])
    SERVER = [1, 2, 3, 4]
    handleWebSocketMessage({ type: 'new_message', chat_ref: 'r7', message: messageRow(4) })
    emit(JSON.stringify({ afterGap, playback, live: windowState() }))
})();
",
    );
    assert_eq!(out["afterGap"]["visible"], json!([12, 3, 2, 1]));
    assert_eq!(out["afterGap"]["contiguous"], false);
    assert_eq!(out["playback"]["seeded"]["queue"], json!([1, 2, 3]));
    assert_eq!(
        out["playback"]["played"],
        json!([3, 4, 5, 6, 7, 8, 9, 10, 11, 12])
    );
    assert_eq!(out["live"]["visible"], json!([4, 3, 2, 1]));
    assert_eq!(out["live"]["contiguous"], true);
}

#[test]
fn a_later_page_cannot_re_declare_a_holed_window() {
    let out = append(
        r"
(async () => {
    await openChat([1, 2, 3, 4, 5])
    SERVER = Array.from({ length: 12 }, (_, i) => i + 1)
    await checkForNewMessages()
    const afterBurst = windowState()
    // In production the first page comes back FULL (50 of 50), which is what
    // leaves the scroll-up sentinel armed; this fixture's pages are three rows
    // long, so re-arm it by hand and let the sentinel fire.
    hasMore.value = true
    await loadMessages()
    const afterOlderPage = windowState()
    emit(JSON.stringify({ afterBurst, afterOlderPage, playback: await playFrom(3) }))
})();
",
    );
    assert_eq!(out["afterBurst"]["contiguous"], false);
    assert_eq!(
        out["afterOlderPage"]["visible"],
        json!([12, 11, 10, 5, 4, 3, 2, 1])
    );
    assert_eq!(out["afterOlderPage"]["contiguous"], false);
    assert_eq!(
        out["playback"]["played"],
        json!([3, 4, 5, 6, 7, 8, 9, 10, 11, 12])
    );
}
