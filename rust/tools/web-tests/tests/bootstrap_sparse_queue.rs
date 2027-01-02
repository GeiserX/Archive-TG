// SPDX-License-Identifier: GPL-3.0-or-later
use ta_web_tests::*;

#[test]
fn a_track_that_fails_while_its_seed_is_in_flight_still_auto_advances() {
    let out = run_setup_program(
        &HTML,
        &[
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
            PRELUDE,
            r"
const MEDIA = Array.from({ length: 12 }, (_, i) => mediaRow(i + 1))
// The seed page is held until RELEASE is called: everything that happens in
// between happens while the fetch is genuinely in flight.
let RELEASE = null
const fetchAudioQueuePage = async (chatRef, kind, cursor, direction = 'older') => {
    REQUESTED.push([cursor ?? null, direction])
    if (direction === 'older' && !RELEASE) {
        return new Promise(resolve => { RELEASE = () => resolve(answerPage(MEDIA, cursor, direction)) })
    }
    return answerPage(MEDIA, cursor, direction)
}
",
        ]
        .concat(),
        r"
const scenario = async (duringHold) => {
    REQUESTED.length = 0
    PLAYED.length = 0
    RELEASE = null
    audioQueue.value = []
    audioTrack.value = null
    audioAutoAdvanceHalted.value = false
    audioQueueCursor = null
    audioQueueHasOlder = false
    audioQueueCursorNewer = null
    audioQueueHasNewer = false
    audioQueueFetching = false
    audioQueueSeeding = null

    playAudioMessage(messageRow(2))
    await flush()
    const seeded = audioQueue.value.map(t => t.id)
    // What the real 'error'/'ended' handlers do: call playNextAudio without
    // awaiting it, while the seed is still in flight.
    const advancing = playNextAudio()
    await flush()
    const beforeRelease = PLAYED.slice()
    if (duringHold) duringHold()
    RELEASE()
    const advanced = await advancing
    await flush()
    return { seeded, beforeRelease, advanced, played: PLAYED.slice(), requested: REQUESTED.slice() }
};
(async () => {
    // 1. Nothing else happens: the page lands and the advance goes through.
    const landsLate = await scenario(null)
    // 2. The user tapped ANOTHER voice note while the page was in flight — one
    //    the landing page puts in the queue, so a re-attempt would walk from
    //    THAT track and replay 2.
    const switched = await scenario(() => {
        audioTrack.value = {
            id: 1, chatId: 7, chatRef: 'r7', kind: 'voice', chatName: 'chat',
            mediaId: 'm1', url: '/media/1.ogg', date: stamp(1),
        }
    })
    // 3. Auto-advance was halted while we waited (a second failed file).
    const halted = await scenario(() => { audioAutoAdvanceHalted.value = true })
    console.log(JSON.stringify({ landsLate, switched, halted }))
})();
",
    );
    assert_eq!(out["landsLate"]["seeded"], json!([2]));
    assert_eq!(out["landsLate"]["beforeRelease"], json!([2]));
    assert_eq!(out["landsLate"]["advanced"], true);
    assert_eq!(out["landsLate"]["played"], json!([2, 3]));
    assert_eq!(
        out["landsLate"]["requested"],
        json!([["m2", "older"], ["m2", "newer"]])
    );
    assert_eq!(out["switched"]["advanced"], false);
    assert_eq!(out["switched"]["played"], json!([2]));
    assert_eq!(out["switched"]["requested"], json!([["m2", "older"]]));
    assert_eq!(out["halted"]["advanced"], false);
    assert_eq!(out["halted"]["played"], json!([2]));
    assert_eq!(out["halted"]["requested"], json!([["m2", "older"]]));
}

#[test]
fn an_unplayable_seed_page_does_not_park_the_cursor_on_the_playing_track() {
    let out = run_setup_program(
        &HTML,
        &[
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
            "const extendAudioQueueOlder = async () =>",
            "const currentAudioQueueIndex = () =>",
            "const playAdjacentAudio = (step) =>",
            "const playPrevAudio = async () =>",
            "const playAudioMessage = (msg) =>",
        ],
        &[
            PRELUDE,
            r"
// Tracks 9-11 are downloaded but outside the media root, so the endpoint hands
// back rows with no media_url and the queue can play none of them. With PAGE=3
// they are exactly the page the seed fetches from track 12.
const MEDIA = Array.from({ length: 12 }, (_, i) => {
    const row = mediaRow(i + 1)
    return (i + 1 >= 9 && i + 1 <= 11) ? { ...row, media_url: '' } : row
})
const fetchAudioQueuePage = async (chatRef, kind, cursor, direction = 'older') => {
    REQUESTED.push([cursor ?? null, direction])
    return answerPage(MEDIA, cursor, direction)
}
",
        ]
        .concat(),
        r"
const scenario = async ({ contiguous, visible, clicked }) => {
    REQUESTED.length = 0
    PLAYED.length = 0
    SEEKS.length = 0
    audioQueue.value = []
    audioTrack.value = null
    audioQueueCursor = null
    audioQueueHasOlder = false
    audioQueueCursorNewer = null
    audioQueueHasNewer = false
    audioQueueFetching = false
    audioQueueSeeding = null
    // Reset the auto-advance state too, so a later scenario cannot inherit a
    // halt raised by an earlier one and fail in the wrong place.
    audioAutoAdvanceHalted.value = false
    audioConsecutiveFailures = 0
    messageView.value = { contiguous }
    // The pane renders newest-first.
    sortedMessages.value = visible.slice().sort((a, b) => b - a).map(messageRow)

    playAudioMessage(messageRow(clicked))
    await flush()
    const seeded = {
        queue: audioQueue.value.map(t => t.id),
        cursor: audioQueueCursor,
        hasOlder: audioQueueHasOlder,
        requested: REQUESTED.slice(),
    }
    await playPrevAudio()
    return { seeded, played: PLAYED.slice(), seeks: SEEKS.slice(), requested: REQUESTED.slice() }
};
(async () => {
    // Sparse view: the queue is the clicked track alone, and the page anchored
    // on it is wholly unplayable.
    const unplayable = await scenario({ contiguous: false, visible: [12], clicked: 12 })
    // The case the fixup exists for: a contiguous window holding MORE than one
    // page of audio older than the playing track. Its own oldest entry really
    // is older than the page's last item, so the cursor must still follow it.
    const deepWindow = await scenario({ contiguous: true, visible: [1, 2, 3, 4, 5], clicked: 5 })
    console.log(JSON.stringify({ unplayable, deepWindow }));
})();
",
    );
    assert_eq!(out["unplayable"]["seeded"]["queue"], json!([12]));
    assert_eq!(
        out["unplayable"]["seeded"]["requested"],
        json!([["m12", "older"]])
    );
    assert_eq!(out["unplayable"]["seeded"]["hasOlder"], true);
    assert_eq!(out["unplayable"]["seeded"]["cursor"], "m9");
    assert_eq!(
        out["unplayable"]["requested"],
        json!([["m12", "older"], ["m9", "older"]])
    );
    assert_eq!(out["unplayable"]["played"], json!([12, 8]));
    assert_eq!(out["unplayable"]["seeks"], json!([]));
    assert_eq!(out["deepWindow"]["seeded"]["queue"], json!([1, 2, 3, 4, 5]));
    assert_eq!(out["deepWindow"]["seeded"]["cursor"], "m1");
    assert_eq!(out["deepWindow"]["requested"], json!([["m5", "older"]]));
    assert_eq!(out["deepWindow"]["played"], json!([5, 4]));
}

const PRELUDE: &str = r"
const noDownload = { value: false }
const audioError = { value: '' }
const audioQueue = { value: [] }
const audioTrack = { value: null }
const audioAutoAdvanceHalted = { value: false }
let audioConsecutiveFailures = 0
const selectedChat = { value: { id: 7, ref: 'r7', title: 'chat' } }
// The clicked row comes from a SPARSE view (search results), which is what
// leaves the queue one entry long until the anchored seed lands.
const messageView = { value: { contiguous: false } }
const sortedMessages = { value: [] }
const getChatName = (chat) => chat.title
const getMediaUrl = (msg) => `/media/${msg.id}.ogg`
const getSenderName = () => 'someone'
const isAudioFile = (msg) => msg.media?.type === 'voice'
const isCurrentAudioMessage = () => false
const toggleAudioPlayback = () => {}
const PLAYED = []
const loadAudioTrack = (track) => { audioTrack.value = track; PLAYED.push(track.id) }
const SEEKS = []
const seekAudioTo = (seconds) => { SEEKS.push(seconds) }
const stamp = (n) => `2026-07-01T00:00:${String(n).padStart(2, '0')}`
const messageRow = (n) => ({
    id: n, chat_id: 7, date: stamp(n),
    media: { id: `m${n}`, type: 'voice', duration: 1 },
})
// Small pages, so the walk really pages instead of getting the whole chat back
// in one answer.
const PAGE = 3
const mediaRow = (n) => ({
    id: `m${n}`, message_id: n, chat_id: 7,
    media_url: `/media/${n}.ogg`, message_date: stamp(n),
})
const REQUESTED = []
const answerPage = (table, cursor, direction) => {
    const at = cursor ? table.findIndex(m => m.id === cursor) : -1
    if (cursor && at < 0) return { items: [], has_more: false }
    const rest = direction === 'newer'
        ? table.slice(at + 1)
        : (at < 0 ? table.slice() : table.slice(0, at)).reverse()
    return { items: rest.slice(0, PAGE), has_more: rest.length > PAGE }
}
// playAudioMessage deliberately does NOT await the queue growth (the click
// gesture has to reach play() first), so drain the microtask/timer queues.
const flush = async () => { for (let i = 0; i < 8; i++) await new Promise(r => setImmediate(r)) }
";
