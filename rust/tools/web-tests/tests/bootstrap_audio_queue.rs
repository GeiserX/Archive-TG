// SPDX-License-Identifier: GPL-3.0-or-later
use ta_web_tests::*;

mod bootstrap;
use bootstrap::code_only;

#[test]
fn audio_queue_pages_the_media_endpoint_with_a_capped_cursor_walk() {
    let fetch_body = setup_slice(
        &HTML,
        "const fetchAudioQueuePage = async (chatRef, kind, cursor, direction = 'older') =>",
    );
    contains(
        fetch_body,
        &[
            "`/api/chats/${encodeURIComponent(chatRef)}/media?${params}`",
            "types: audioQueueTypes(kind),",
            "limit: String(AUDIO_QUEUE_PAGE_SIZE),",
            "params.set(direction === 'newer' ? 'after_id' : 'before_id', cursor)",
            "credentials: 'include'",
        ],
    );
    contains(
        &HTML,
        &[
            "const AUDIO_QUEUE_PAGE_SIZE = 50",
            "const AUDIO_QUEUE_MAX_PAGES = 10",
        ],
    );
    let extend_body = setup_slice(&HTML, "const extendAudioQueueFromMedia = async (track) =>");
    contains(
        extend_body,
        &[
            "for (let page = 0; page < AUDIO_QUEUE_MAX_PAGES; page++)",
            "await fetchAudioQueuePage(track.chatRef, track.kind, cursor, 'older')",
            "cursor = items[items.length - 1].id",
            "items.some(item => item.message_id === track.id)",
            "if (!hasOlder) break",
            "audioQueue.value = mergeAudioQueue(audioTracksFromMediaItems(collected, track))",
        ],
    );
    let older_body = setup_slice(&HTML, "const extendAudioQueueOlder = async () =>");
    contains(
        older_body,
        &["await fetchAudioQueuePage(track.chatRef, track.kind, audioQueueCursor, 'older')"],
    );
    let prev_body = setup_slice(&HTML, "const playPrevAudio = async () =>");
    contains(
        prev_body,
        &["await extendAudioQueueOlder()", "seekAudioTo(0)"],
    );
}

#[test]
fn audio_queue_extension_never_drives_message_pagination() {
    for declaration in [
        "const fetchAudioQueuePage = async (chatRef, kind, cursor, direction = 'older') =>",
        "const seedAudioQueueAroundTrack = async (track) =>",
        "const extendAudioQueueFromMedia = async (track) =>",
        "const extendAudioQueueNewer = async () =>",
        "const extendAudioQueueOlder = async () =>",
        "const playAdjacentAudio = (step) =>",
        "const playNextAudio = async () =>",
        "const playPrevAudio = async () =>",
        "const playAudioMessage = (msg) =>",
    ] {
        let body = setup_slice(&HTML, declaration);
        excludes(
            body,
            &[
                "loadMessages",
                "loadNewerMessages",
                "messagesScrollObserver",
                "messagesNewerObserver",
            ],
        );
    }
    let ended_body = cut(
        &HTML,
        "audioEngine.addEventListener('ended'",
        "audioEngine.addEventListener('error'",
    );
    excludes(ended_body, &["loadMessages", "loadNewerMessages"]);
    contains(&HTML, &["const playNextAudio = async () =>"]);
    let next_body = setup_slice(&HTML, "const playNextAudio = async () =>");
    contains(
        next_body,
        &[
            "if (playAdjacentAudio(1)) return true",
            "const outcome = await extendAudioQueueNewer()",
            "if (outcome === 'extended' && playAdjacentAudio(1)) return true",
        ],
    );
    contains(
        ended_body,
        &["if (audioAutoAdvanceHalted.value || !(await playNextAudio())) {"],
    );
    let advance_body = setup_slice(&HTML, "const playAdjacentAudio = (step) =>");
    contains(advance_body, &["audioQueue.value[index + step]"]);
    let item_body = setup_slice(
        &HTML,
        "const audioTrackFromMediaItem = (item, kind, chatName, chatRef) =>",
    );
    contains(
        item_body,
        &[
            "id: item.message_id,",
            "chatId: item.chat_id,",
            "url: item.media_url || '',",
        ],
    );
}

#[test]
fn audio_queue_discards_results_for_a_superseded_track() {
    let guard_body = setup_slice(&HTML, "const audioQueueBelongsToTrack = (track) =>");
    contains(
        guard_body,
        &[
            "current.chatId === track.chatId",
            "current.kind === track.kind",
        ],
    );
    let extend_body = setup_slice(&HTML, "const extendAudioQueueFromMedia = async (track) =>");
    contains(
        extend_body,
        &[
            "const requestId = ++audioQueueRequestId",
            "if (requestId !== audioQueueRequestId || !audioQueueBelongsToTrack(track)) return",
        ],
    );
    before(
        extend_body,
        "!audioQueueBelongsToTrack(track)",
        "audioQueue.value = mergeAudioQueue",
    );
    let older_body = setup_slice(&HTML, "const extendAudioQueueOlder = async () =>");
    contains(
        older_body,
        &[
            "const requestId = ++audioQueueRequestId",
            "if (requestId !== audioQueueRequestId || !audioQueueBelongsToTrack(track)) return 'aborted'",
        ],
    );
    before(
        older_body,
        "!audioQueueBelongsToTrack(track)",
        "audioQueue.value = mergeAudioQueue",
    );
    let close_body = setup_slice(&HTML, "const closeAudioPlayer = () =>");
    contains(
        close_body,
        &["audioQueueRequestId += 1", "audioQueueCursor = null"],
    );
}

#[test]
fn audio_queue_fetch_failure_does_not_halt_auto_advance() {
    for declaration in [
        "const fetchAudioQueuePage = async (chatRef, kind, cursor, direction = 'older') =>",
        "const seedAudioQueueAroundTrack = async (track) =>",
        "const extendAudioQueueFromMedia = async (track) =>",
        "const extendAudioQueueNewer = async () =>",
        "const extendAudioQueueOlder = async () =>",
    ] {
        let body = &code_only(setup_slice(&HTML, declaration));
        excludes(
            body,
            &[
                "audioConsecutiveFailures",
                "audioAutoAdvanceHalted",
                "handleAudioLoadFailure",
            ],
        );
    }
    let extend_body = setup_slice(&HTML, "const extendAudioQueueFromMedia = async (track) =>");
    contains(extend_body, &["} catch (e) {"]);
    let older_body = setup_slice(&HTML, "const extendAudioQueueOlder = async () =>");
    contains(older_body, &["} catch (e) {", "return 'error'"]);
    let play_body = setup_slice(&HTML, "const playAudioMessage = (msg) =>");
    before(
        play_body,
        "audioQueue.value = buildAudioQueue(msg)",
        "extendAudioQueueFromMedia(track)",
    );
    excludes(play_body, &["await extendAudioQueueFromMedia(track)"]);
}

#[test]
fn audio_queue_keeps_voice_and_music_on_separate_types() {
    let types_body = setup_slice(&HTML, "const audioQueueTypes = (kind) =>");
    contains(types_body, &["kind === 'voice' ? 'voice' : 'audio'"]);
    excludes(types_body, &["'voice,audio'"]);
    let extend_body = setup_slice(&HTML, "const extendAudioQueueFromMedia = async (track) =>");
    contains(
        extend_body,
        &["fetchAudioQueuePage(track.chatRef, track.kind, cursor, 'older')"],
    );
    let older_body = setup_slice(&HTML, "const extendAudioQueueOlder = async () =>");
    contains(
        older_body,
        &["fetchAudioQueuePage(track.chatRef, track.kind, audioQueueCursor, 'older')"],
    );
    let seed_body = setup_slice(&HTML, "const seedAudioQueueAroundTrack = async (track) =>");
    contains(
        seed_body,
        &["fetchAudioQueuePage(track.chatRef, track.kind, track.mediaId, 'older')"],
    );
    let newer_body = setup_slice(&HTML, "const extendAudioQueueNewer = async () =>");
    contains(
        newer_body,
        &["track.chatRef, track.kind, audioQueueCursorNewer, 'newer')"],
    );
    let tracks_body = setup_slice(&HTML, "const audioTracksFromMediaItems = (items, track) =>");
    contains(
        tracks_body,
        &["audioTrackFromMediaItem(item, track.kind, track.chatName, track.chatRef)"],
    );
}

#[test]
fn audio_queue_in_flight_flag_cannot_leak() {
    contains(&HTML, &["let audioQueueFetchSeq = 0"]);
    assert_eq!(
        HTML.matches("if (fetchToken === audioQueueFetchSeq) audioQueueFetching = false")
            .count(),
        4
    );
    excludes(
        &HTML,
        &["if (requestId === audioQueueRequestId) audioQueueFetching = false"],
    );
    let close_body = setup_slice(&HTML, "const closeAudioPlayer = () =>");
    contains(close_body, &["audioQueueFetching = false"]);
}

#[test]
fn transport_failure_is_not_end_of_queue() {
    let fetch_body = setup_slice(
        &HTML,
        "const fetchAudioQueuePage = async (chatRef, kind, cursor, direction = 'older') =>",
    );
    contains(
        fetch_body,
        &[
            "error.status = res.status",
            "new AbortController()",
            "signal: controller.signal",
        ],
    );
    let older_body = setup_slice(&HTML, "const extendAudioQueueOlder = async () =>");
    contains(
        older_body,
        &[
            "return 'error'",
            "return 'exhausted'",
            "if (e?.name === 'AbortError') return 'aborted'",
        ],
    );
    excludes(older_body, &["audioConsecutiveFailures"]);
}

#[test]
fn in_flight_page_is_not_reported_as_exhausted() {
    let older_body = setup_slice(&HTML, "const extendAudioQueueOlder = async () =>");
    contains(
        older_body,
        &[
            "if (audioQueueFetching) return 'pending'",
            "if (!track) return 'aborted'",
            "if (!audioQueueHasOlder || !audioQueueCursor) return 'exhausted'",
        ],
    );
    let prev_body = setup_slice(&HTML, "const playPrevAudio = async () =>");
    contains(prev_body, &["if (outcome === 'exhausted') seekAudioTo(0)"]);
}

#[test]
fn teardown_aborts_the_in_flight_page() {
    let close_body = setup_slice(&HTML, "const closeAudioPlayer = () =>");
    contains(close_body, &["audioQueueAbort?.abort()"]);
}

#[test]
fn paged_result_is_adopted_only_when_the_playing_track_was_found() {
    let body = setup_slice(&HTML, "const extendAudioQueueFromMedia = async (track) =>");
    contains(
        body,
        &[
            "let foundPlaying = false",
            "foundPlaying = true",
            "if (!foundPlaying && hasOlder) return",
        ],
    );
    let guard = body.find("if (!foundPlaying && hasOlder) return").unwrap();
    let merge = body.find("audioQueue.value = mergeAudioQueue(").unwrap();
    assert!(guard < merge);
    let bail = &body[guard..merge];
    excludes(bail, &["audioQueue.value ="]);
}

#[test]
fn hole_guard_does_not_latch_paging_off_for_the_session() {
    let body = &code_only(setup_slice(
        &HTML,
        "const extendAudioQueueFromMedia = async (track) =>",
    ));
    let guard = body.find("if (!foundPlaying && hasOlder) return").unwrap();
    excludes(body, &["audioQueueHasOlder = false"]);
    assert_eq!(body.matches("audioQueueHasOlder").count(), 1);
    assert!(guard < body.find("audioQueueCursor = cursor").unwrap());
    assert!(guard < body.find("audioQueueHasOlder = hasOlder").unwrap());
    contains(
        setup_slice(&HTML, "const playAudioMessage = (msg) =>"),
        &["audioQueueHasOlder = false"],
    );
    contains(
        setup_slice(&HTML, "const closeAudioPlayer = () =>"),
        &["audioQueueHasOlder = false"],
    );
}

#[test]
fn an_empty_page_never_forces_exhaustion_and_always_terminates() {
    let body = &code_only(setup_slice(
        &HTML,
        "const extendAudioQueueFromMedia = async (track) =>",
    ));
    contains(body, &["let hasOlder = false"]);
    let empty = body.find("if (!items.length) {").unwrap();
    let branch = &body[empty..body.find("collected.push(...items)").unwrap()];
    excludes(branch, &["hasOlder"]);
    contains(branch, &["break"]);
}

#[test]
fn walk_outcomes_executed_against_both_kinds_of_empty_page() {
    let out = run_setup_program(
        &HTML,
        &[
            "const AUDIO_QUEUE_MAX_PAGES = ",
            "const audioTracksFromMediaItems = (items, track) =>",
            "const audioTrackTime = (track) =>",
            "const mergeAudioQueue = (tracks) =>",
            "const audioQueueBelongsToTrack = (track) =>",
            "const extendAudioQueueFromMedia = async (track) =>",
        ],
        r"
const noDownload = { value: false }
const audioQueue = { value: [] }
const audioTrack = { value: { chatId: 7, chatRef: 'r7', kind: 'voice' } }
const audioTrackFromMediaItem = (item, kind, chatName) => ({
    id: item.message_id, chatId: item.chat_id, kind, chatName,
    date: item.message_date, url: item.media_url,
})
let PAGES = []
const REQUESTED = []
const fetchAudioQueuePage = async (chatId, kind, beforeId) => {
    REQUESTED.push(beforeId ?? null)
    return PAGES.shift() ?? { items: [], has_more: false }
}
const mediaItem = (n) => ({
    id: `m${n}`, message_id: n, chat_id: 7,
    media_url: `/media/${n}.ogg`, message_date: `2026-07-0${n}T00:00:00`,
})
// NOTE: audioQueueCursor and audioQueueHasOlder are NOT declared here on
// purpose. Both are real module-scope `let`s in the template and arrive with
// the sliced declarations below; declaring them again is a duplicate-binding
// SyntaxError, so the epilogue's assignments are not implicit globals.
",
        r"
const scenario = async (pages) => {
    PAGES = pages.slice()
    REQUESTED.length = 0
    audioQueueCursor = null
    audioQueueHasOlder = false
    // The seeded window queue around the playing track, which the guard
    // protects when the walk cannot be trusted.
    audioQueue.value = [{ id: 999, chatId: 7, chatRef: 'r7', kind: 'voice', date: '2026-07-09T00:00:00' }]
    await extendAudioQueueFromMedia({ chatId: 7, chatRef: 'r7', kind: 'voice', id: 999, chatName: 'c' })
    return {
        cursor: audioQueueCursor,
        hasOlder: audioQueueHasOlder,
        ids: audioQueue.value.map(t => t.id),
        requested: REQUESTED.slice(),
    }
};
(async () => {
    const endOfChat = await scenario([
        { items: [mediaItem(3)], has_more: true },
        { items: [mediaItem(2)], has_more: false },
    ]);
    const badCursor = await scenario([
        { items: [mediaItem(3)], has_more: true },
        { items: [], has_more: false },
    ]);
    console.log(JSON.stringify({ endOfChat, badCursor }));
})();
",
    );
    assert_eq!(out["endOfChat"]["requested"], json!([null, "m3"]));
    assert_eq!(out["endOfChat"]["hasOlder"], false);
    assert_eq!(out["endOfChat"]["cursor"], "m2");
    assert_eq!(out["endOfChat"]["ids"], json!([2, 3, 999]));
    assert_eq!(out["badCursor"]["requested"], json!([null, "m3"]));
    assert_eq!(out["badCursor"]["ids"], json!([999]));
    assert!(out["badCursor"].get("cursor").unwrap().is_null());
    assert_eq!(out["badCursor"]["hasOlder"], false);
}

#[test]
fn the_guard_is_verified_without_shipping_any_observation_hook() {
    excludes(
        &HTML,
        &["window.__dbg", "\n                    audioQueue,\n"],
    );
}

#[test]
fn track_change_does_not_double_request_the_file() {
    let body = setup_slice(&HTML, "const loadAudioTrack = (track) =>");
    excludes(body, &["audioEngine.load()"]);
    before(
        body,
        "audioEngine.defaultPlaybackRate = rate",
        "audioEngine.src = track.url",
    );
    let meta_body = cut(
        &HTML,
        "audioEngine.addEventListener('loadedmetadata'",
        "audioEngine.addEventListener('timeupdate'",
    );
    contains(meta_body, &["audioEngine.playbackRate = audioTrack.value"]);
}

#[test]
fn playbar_jump_loads_the_window_when_the_row_is_absent() {
    let body = setup_slice(&HTML, "const focusAudioTrackMessage = async () =>");
    contains(
        body,
        &[
            "if (!findMessageElement(track.id)) {",
            "await loadMessagesAroundId(track.id)",
        ],
    );
    before(
        body,
        "findMessageElement(track.id)",
        "scrollToMessage(track.id)",
    );
}

#[test]
fn playbar_jump_lands_in_the_forum_tracks_own_topic() {
    let out = run_setup_program(
        &HTML,
        &[
            "const GENERAL_TOPIC_ID = ",
            "const activeTopicId = () => {",
            "const openForumTopics = async (chat) =>",
            "const selectTopic = async (chat, topic, options = {}) =>",
            "const selectChat = async (chat, options = {}) =>",
        ],
        &[
            r"
const selectedChat = { value: null }
const selectedPaneTopic = { value: null }
const messages = { value: [] }
const messageSearchQuery = { value: '' }
const messageSearchTotal = { value: 0 }
const messageSearchTotalCapped = { value: false }
const messageSearchTotalLoading = { value: false }
const messageSearchCountError = { value: false }
const messageSearchIndex = { value: 0 }
let messageSearchNavSeq = 0
const deletedOnly = { value: false }
const editedOnly = { value: false }
const chatStats = { value: null }
const pinnedMessages = { value: [] }
const currentPinnedIndex = { value: 0 }
const showPinnedOnly = { value: false }
const showMediaGallery = { value: false }
const loading = { value: false }
const navStack = { value: [] }
const chats = { value: [] }
const topics = { value: [] }
const audioTrack = { value: null }
const audioError = { value: '' }
let chatVersion = 0
let galleryReturnState = null
let TOPICS_BY_REF = {}
const WINDOW_LOADS = []
const SCROLLS = []
const stopMessageRefresh = () => {}
const startMessageRefresh = () => {}
const resetMessagePagination = () => {}
const setupMessagesScrollObserver = () => {}
const scrollToBottom = () => {}
const nextTick = async () => {}
const loadMessages = async () => {}
const loadChatStats = async () => {}
const loadPinnedMessages = async () => {}
const getChatName = (chat) => chat.title || ''
const navigateTo = (entry) => { navStack.value.push(entry) }
const noteViewPick = () => {}
const saveCurrentChatPosition = () => {}
const holdChatPosition = () => {}
const restoreChatPosition = async () => chatVersion
const messagesContainer = { value: null }
const isNearMessageBottom = () => true
const keepChatSearch = () => {}
const loadTopics = async (ref) => { topics.value = TOPICS_BY_REF[ref] || [] }
const startViewJump = () => ({ current: () => true, pick: (open) => open() })
const findMessageElement = () => null
const scrollToMessage = (id) => { SCROLLS.push(id) }
const loadMessagesAroundId = async (messageId) => {
    WINDOW_LOADS.push({
        messageId,
        chatId: selectedChat.value?.id ?? null,
        topicId: activeTopicId(),
    })
}
",
            &search_predicates(&HTML),
            "\n",
        ]
        .concat(),
        &[
            setup_function(&HTML, "const focusAudioTrackMessage = async () =>"),
            r"

(async () => {
    const forumChat = { id: -1001111, ref: 'refA', title: 'Forum A', is_forum: true }
    const plainChat = { id: -1002222, ref: 'refB', title: 'Plain B' }
    const otherChat = { id: -1003333, ref: 'refC', title: 'Plain C' }
    chats.value = [forumChat, plainChat, otherChat]

    const reset = () => {
        WINDOW_LOADS.length = 0
        navStack.value = []
        topics.value = []
        selectedPaneTopic.value = null
    }

    // 1. The bead's trigger: track from a forum topic, pane on another chat.
    reset()
    TOPICS_BY_REF = { refA: [{ id: 1, title: 'General' }, { id: 7, title: 'Topic 7' }] }
    selectedChat.value = plainChat
    audioTrack.value = { id: 4242, chatId: -1001111, topicId: 7 }
    await focusAudioTrackMessage()
    const forumJump = { loads: [...WINDOW_LOADS], paneTopic: selectedPaneTopic.value?.id ?? null }

    // 2. The track's topic no longer exists: bail on the topics list, and SAY so.
    reset()
    audioError.value = ''
    TOPICS_BY_REF = { refA: [{ id: 1, title: 'General' }] }
    selectedChat.value = plainChat
    audioTrack.value = { id: 4242, chatId: -1001111, topicId: 7 }
    await focusAudioTrackMessage()
    const vanishedTopic = { loads: [...WINDOW_LOADS], error: audioError.value }

    // 2b. A General-topic track whose captured topics lack a General row:
    // General always exists conceptually — the jump synthesizes it.
    reset()
    audioError.value = ''
    TOPICS_BY_REF = { refA: [{ id: 7, title: 'Topic 7' }] }
    selectedChat.value = plainChat
    audioTrack.value = { id: 4243, chatId: -1001111, topicId: null }
    await focusAudioTrackMessage()
    const generalSynthesized = { loads: [...WINDOW_LOADS], paneTopic: selectedPaneTopic.value?.id ?? null }

    // 3. Same forum chat, pane scoped to a different topic.
    reset()
    TOPICS_BY_REF = { refA: [{ id: 1, title: 'General' }, { id: 7, title: 'Topic 7' }] }
    selectedChat.value = forumChat
    selectedPaneTopic.value = { id: 1, title: 'General' }
    audioTrack.value = { id: 4242, chatId: -1001111, topicId: 7 }
    await focusAudioTrackMessage()
    const topicSwitch = { loads: [...WINDOW_LOADS], paneTopic: selectedPaneTopic.value?.id ?? null }

    // 4. A plain chat switch keeps working exactly as before.
    reset()
    selectedChat.value = plainChat
    audioTrack.value = { id: 99, chatId: -1003333, topicId: null }
    await focusAudioTrackMessage()
    const plainSwitch = { loads: [...WINDOW_LOADS] }

    console.log(JSON.stringify({ forumJump, vanishedTopic, generalSynthesized, topicSwitch, plainSwitch }))
})();
",
        ]
        .concat(),
    );
    assert_eq!(
        out["forumJump"]["loads"],
        json!([{"messageId": 4242, "chatId": -1001111, "topicId": 7}])
    );
    assert_eq!(out["forumJump"]["paneTopic"], 7);
    assert_eq!(out["vanishedTopic"]["loads"], json!([]));
    assert!(!out["vanishedTopic"]["error"].as_str().unwrap().is_empty());
    assert_eq!(
        out["generalSynthesized"]["loads"],
        json!([{"messageId": 4243, "chatId": -1001111, "topicId": 1}])
    );
    assert_eq!(out["generalSynthesized"]["paneTopic"], 1);
    assert_eq!(
        out["topicSwitch"]["loads"],
        json!([{"messageId": 4242, "chatId": -1001111, "topicId": 7}])
    );
    assert_eq!(out["topicSwitch"]["paneTopic"], 7);
    assert_eq!(
        out["plainSwitch"]["loads"],
        json!([{"messageId": 99, "chatId": -1003333, "topicId": null}])
    );
}
