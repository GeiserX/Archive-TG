
const messages = { value: [] }
const page = { value: 0 }
const hasMore = { value: true }
const loading = { value: false }
const hasMoreNewer = { value: false }
const loadingNewer = { value: false }
const newerLoadError = { value: '' }
const messagesLoadError = { value: false }
const viewingPinnedWindow = { value: false }
const unseenMessageCount = { value: 0 }
const messageHighlight = { value: null }
const selectedMessage = { value: null }
const previewFallback = { value: {} }
const hidePendingMedia = { value: false }
const hideServiceMessages = { value: false }
const explicitJumpRows = new WeakSet()
const viewerFilterParams = () => ''
const resetPendingMediaNotice = () => {}
const syncPendingMediaNotice = () => {}
const messageWindowIsContiguous = { value: false }
const isAuthenticated = { value: true }
const messageSearchQuery = { value: '' }
const messageSearchTotal = { value: 0 }
const messageSearchTotalCapped = { value: false }
const messageSearchTotalLoading = { value: false }
const messageSearchCountError = { value: false }
const messageSearchIndex = { value: 0 }
let messageSearchNavSeq = 0
const deletedOnly = { value: false }
const editedOnly = { value: false }
const selectedChat = { value: { id: 7, ref: 'r7', title: 'chat' } }
let oldestMessageCursor = null
let newestMessageId = null
let newerLoadRequestSeq = 0
let chatVersion = 0
let viewEpoch = 0
let messagesScrollObserver = null
const loadMoreSentinel = { value: null }
let TOPIC = null
const activeTopicId = () => TOPIC
const resetCalendarAvailability = () => {}
const updateOldestMessageCursor = () => {}
const oldestMessageFrom = () => null
const moment = { utc: date => ({ isValid: () => true, valueOf: () => Date.parse(date) }) }
const compareMessagesDesc = (a, b) => Date.parse(b.date) - Date.parse(a.date)
const showToast = () => {}
const nextTick = async () => {}
const stamp = (n) => `2026-07-01T00:00:${String(n).padStart(2, '0')}`
const messageRow = (n) => ({
    id: n, chat_id: 7, date: stamp(n),
    media: { id: `m${n}`, type: 'voice', duration: 1 },
})
let PANE_ROWS = []
const URLS = []
const fetch = async (url) => {
    URLS.push(url)
    // The after-context half of a jump window comes back SHORT, so the window
    // counts as tail-inclusive instead of a detached jump window.
    return { ok: true, status: 200, json: async () => url.includes('after_id=') ? [] : PANE_ROWS }
}
