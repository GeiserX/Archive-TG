// SPDX-License-Identifier: GPL-3.0-or-later
use std::sync::LazyLock;
use ta_web_tests::*;

#[test]
fn the_flag_defaults_to_sparse() {
    contains(&HTML, &["const messageWindowIsContiguous = ref(false)"]);
    let reset = setup_slice(&HTML, "const resetMessagePagination = () =>");
    contains(reset, &["messageWindowIsContiguous.value = false"]);
}

#[test]
fn load_messages_declares_only_the_unfiltered_chat_page() {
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
    const shape = async (search, topic, deleted = false) => {
        TOPIC = topic
        messageSearchQuery.value = search
        deletedOnly.value = deleted
        messages.value = []
        loading.value = false
        URLS.length = 0
        resetMessagePagination()
        const afterReset = messageWindowIsContiguous.value
        await loadMessages()
        return { afterReset, contiguous: messageWindowIsContiguous.value, url: URLS[0] }
    }
    console.log(JSON.stringify({
        plain: await shape('', null),
        search: await shape('needle', null),
        topic: await shape('', 4),
        searchInTopic: await shape('needle', 4),
        filtered: await shape('needle', null, true),
    }))
})();
",
    );
    let results = out.as_object().unwrap();
    assert!(!results.is_empty());
    for (name, result) in results {
        assert_eq!(result["afterReset"], false, "{name}");
    }
    assert_eq!(out["plain"]["contiguous"], true);
    assert_eq!(out["search"]["contiguous"], true);
    assert_eq!(out["topic"]["contiguous"], false);
    assert_eq!(out["searchInTopic"]["contiguous"], false);
    assert!(!out["plain"]["url"].as_str().unwrap().contains("search="));
    assert!(!out["plain"]["url"].as_str().unwrap().contains("topic_id="));
    assert!(!out["search"]["url"].as_str().unwrap().contains("search="));
    assert_eq!(out["filtered"]["contiguous"], false);
    assert!(
        out["filtered"]["url"]
            .as_str()
            .unwrap()
            .contains("search=needle")
    );
    assert!(
        out["filtered"]["url"]
            .as_str()
            .unwrap()
            .contains("deleted_only=true")
    );
    assert!(out["topic"]["url"].as_str().unwrap().contains("topic_id=4"));
}

#[test]
fn a_jump_window_is_contiguous_unless_it_is_topic_scoped() {
    let out = run_setup_program(
        &HTML,
        &["const messageIdKey = (msg) =>", "const upsertMessages = (incomingMessages, ", "const resetMessagePagination = () =>"],
        &[
            &producer_prelude(&HTML),
            r"
const newestLoadedMessageId = () => 9
const setupMessagesScrollObserver = () => {}
const scrollToMessage = () => true
const startMessageRefresh = () => {}
let messagesNewerObserver = null
const loadNewerSentinel = { value: null }
",
            setup_function(
                &HTML,
                "const loadMessagesAroundId = async (messageId, externalGuard = null, instant = false, hold = false, land = null) =>",
            ),
        ]
        .concat(),
        r"
(async () => {
    const jump = async (topic) => {
        TOPIC = topic
        messageSearchQuery.value = ''
        messages.value = []
        loading.value = false
        URLS.length = 0
        await loadMessagesAroundId(5)
        return { contiguous: messageWindowIsContiguous.value, urls: URLS.slice() }
    }
    console.log(JSON.stringify({ plain: await jump(null), topic: await jump(4) }))
})();
",
    );
    assert_eq!(out["plain"]["contiguous"], true);
    assert_eq!(out["topic"]["contiguous"], false);
    assert_eq!(out["plain"]["urls"].as_array().unwrap().len(), 2);
    let urls = out["topic"]["urls"].as_array().unwrap();
    assert!(!urls.is_empty());
    for url in urls {
        assert!(url.as_str().unwrap().contains("topic_id=4"));
    }
}

#[test]
fn the_gate_asks_a_positive_question_instead_of_listing_views() {
    let contiguous = setup_slice(&HTML, "const audioQueueSeedIsContiguous = () =>");
    contains(contiguous, &["messageView.value.contiguous"]);
    for view in [
        "showPinnedOnly",
        "messageSearchQuery",
        "activeTopicId",
        "selectedPaneTopic",
    ] {
        excludes(contiguous, &[view]);
    }
    let build_body = setup_slice(&HTML, "const buildAudioQueue = (msg) =>");
    contains(
        build_body,
        &["if (!audioQueueSeedIsContiguous()) return [audioTrackFromMessage(msg)]"],
    );
    before(
        build_body,
        "audioQueueSeedIsContiguous()",
        "sortedMessages.value",
    );
}

#[test]
fn rows_and_their_contiguity_cannot_diverge() {
    let view = setup_slice(&HTML, "const messageView = computed(() =>");
    contains(
        view,
        &[
            "rows: pinnedMessages.value, contiguous: false",
            "contiguous: messageWindowIsContiguous.value",
        ],
    );
    contains(
        &HTML,
        &["const sortedMessages = computed(() => messageView.value.rows)"],
    );
}

static PLAYBACK: LazyLock<Value> = LazyLock::new(|| {
    run_setup_program(
        &HTML,
        &[
            "const messageIdKey = (msg) =>",
            "const upsertMessages = (incomingMessages, ",
            "const resetMessagePagination = () =>",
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
            &producer_prelude(&HTML),
            r"
const computed = (fn) => ({ get value() { return fn() } })
const pinnedMessages = { value: [] }
const showPinnedOnly = { value: false }
// Stand-in for the date sort: in this fixture message ids ascend with time.
const sortedLoadedMessages = computed(() => [...messages.value].sort((a, b) => Number(b.id) - Number(a.id)))

const noDownload = { value: false }
const audioError = { value: '' }
const audioQueue = { value: [] }
const audioTrack = { value: null }
const audioAutoAdvanceHalted = { value: false }
let audioConsecutiveFailures = 0
const getChatName = (chat) => chat.title
const getMediaUrl = (msg) => `/media/${msg.id}.ogg`
const getSenderName = () => 'someone'
const isAudioFile = (msg) => msg.media?.type === 'voice'
const isCurrentAudioMessage = () => false
const toggleAudioPlayback = () => {}
const PLAYED = []
const loadAudioTrack = (track) => { audioTrack.value = track; PLAYED.push(track.id) }
// A small page size so the forward walk really pages instead of getting the
// whole chat in one answer.
const PAGE = 3
const mediaRow = (n) => ({
    id: `m${n}`, message_id: n, chat_id: 7,
    media_url: `/media/${n}.ogg`, message_date: stamp(n),
})
// The chat's real audio timeline, oldest -> newest. Contiguous by definition:
// any gap in what gets PLAYED is a gap the client invented.
const MEDIA = Array.from({ length: 12 }, (_, i) => mediaRow(i + 1))
const REQUESTED = []
// A faithful stand-in for get_media_paginated: an opaque cursor resolved
// against the table, paged away from it in the requested direction, answering
// an unresolvable cursor with an empty page in EITHER direction.
const fetchAudioQueuePage = async (chatRef, kind, cursor, direction = 'older') => {
    REQUESTED.push([cursor ?? null, direction])
    const at = cursor ? MEDIA.findIndex(m => m.id === cursor) : -1
    if (cursor && at < 0) return { items: [], has_more: false }
    const rest = direction === 'newer'
        ? MEDIA.slice(at + 1)
        : (at < 0 ? MEDIA.slice() : MEDIA.slice(0, at)).reverse()
    return { items: rest.slice(0, PAGE), has_more: rest.length > PAGE }
}
// playAudioMessage deliberately does NOT await the queue growth (the click
// gesture has to reach play() first), so drain the microtask/timer queues.
const flush = async () => { for (let i = 0; i < 8; i++) await new Promise(r => setImmediate(r)) }
",
        ]
        .concat(),
        r"
const run = async ({ search = '', deleted = false, topic = null, pinnedIds = null, rowIds }, clickedId) => {
    REQUESTED.length = 0
    PLAYED.length = 0
    audioQueue.value = []
    audioTrack.value = null
    audioQueueCursor = null
    audioQueueHasOlder = false
    audioQueueCursorNewer = null
    audioQueueHasNewer = false
    audioQueueFetching = false
    // The REAL producer fills the pane and declares what it wrote. The message
    // pane renders newest-first.
    PANE_ROWS = rowIds.slice().sort((a, b) => b - a).map(messageRow)
    TOPIC = topic
    messageSearchQuery.value = search
    deletedOnly.value = deleted
    messages.value = []
    loading.value = false
    resetMessagePagination()
    await loadMessages()
    // The pinned-only view is entered on top of whatever the producer wrote —
    // here a genuinely contiguous window, so only the view branch can catch it.
    showPinnedOnly.value = pinnedIds != null
    pinnedMessages.value = (pinnedIds || []).slice().sort((a, b) => b - a).map(messageRow)

    playAudioMessage(messageRow(clickedId))
    await flush()
    const seeded = { queue: audioQueue.value.map(t => t.id), requested: REQUESTED.slice() }
    for (let i = 0; i < 40; i++) {
        if (!await playNextAudio()) break
    }
    return {
        visible: sortedMessages.value.map(m => m.id),
        contiguous: messageView.value.contiguous,
        played: PLAYED.slice(), seeded, requested: REQUESTED.slice(),
    }
};
(async () => {
    // Two pinned voice notes nine tracks apart, over a contiguous window.
    const pinned = await run({ rowIds: [1, 2, 3, 4, 5], pinnedIds: [2, 11] }, 2)
    // A deleted-only search: only the matching deleted rows survive.
    const search = await run({ search: 'needle', deleted: true, rowIds: [2, 11] }, 2)
    // A forum topic: this topic's rows, scattered through a chat-wide timeline.
    const topic = await run({ topic: 4, rowIds: [2, 6, 11] }, 2)
    // The ordinary view: a contiguous window of the same chat.
    const window = await run({ rowIds: [1, 2, 3, 4, 5] }, 2)
    console.log(JSON.stringify({ pinned, search, topic, window }))
})();
",
    )
});
fn first_forward(view: &Value) -> &Value {
    view["requested"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r[1] == "newer")
        .unwrap()
}

fn sparse_views_are_marked_as_such(name: &str, visible: &[u64]) {
    let view = &PLAYBACK[name];
    assert_eq!(view["visible"], json!(visible));
    assert_eq!(view["contiguous"], false);
}

cases!(
    sparse_views_are_marked_as_such,
    pinned("pinned", &[11, 2]),
    search("search", &[11, 2]),
    topic("topic", &[11, 6, 2]),
);

fn playback_never_skips_a_track_from_any_sparse_view(name: &str) {
    let view = &PLAYBACK[name];
    assert_eq!(view["played"], json!([2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]));
    assert_eq!(view["seeded"]["queue"], json!([1, 2]));
    assert_eq!(view["seeded"]["requested"], json!([["m2", "older"]]));
    assert_eq!(first_forward(view), &json!(["m2", "newer"]));
}

cases!(
    playback_never_skips_a_track_from_any_sparse_view,
    pinned("pinned"),
    search("search"),
    topic("topic"),
);

#[test]
fn contiguous_window_pages_from_its_edge() {
    let view = &PLAYBACK["window"];
    assert_eq!(view["contiguous"], true);
    assert_eq!(view["played"], json!([2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]));
    assert_eq!(view["seeded"]["queue"], json!([1, 2, 3, 4, 5]));
    assert_eq!(first_forward(view), &json!(["m5", "newer"]));
}
