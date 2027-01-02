// SPDX-License-Identifier: GPL-3.0-or-later
use ta_web_tests::*;

mod bootstrap;
use bootstrap::code_only;

#[test]
fn forward_paging_uses_the_after_id_cursor() {
    let fetch_body = setup_slice(
        &HTML,
        "const fetchAudioQueuePage = async (chatRef, kind, cursor, direction = 'older') =>",
    );
    contains(
        fetch_body,
        &["params.set(direction === 'newer' ? 'after_id' : 'before_id', cursor)"],
    );
    assert_eq!(fetch_body.matches("params.set(").count(), 1);
}

#[test]
fn forward_cursor_is_armed_without_a_request() {
    let play_body = setup_slice(&HTML, "const playAudioMessage = (msg) =>");
    contains(
        play_body,
        &[
            "(audioQueueSeedIsContiguous() && audioQueueEdgeMediaId(true)) || track.mediaId",
            "audioQueueHasNewer = !!audioQueueCursorNewer",
        ],
    );
    let close_body = setup_slice(&HTML, "const closeAudioPlayer = () =>");
    contains(
        close_body,
        &["audioQueueCursorNewer = null", "audioQueueHasNewer = false"],
    );
}

#[test]
fn no_page_cap_gates_the_forward_extension() {
    let newer_body = &code_only(setup_slice(
        &HTML,
        "const extendAudioQueueNewer = async () =>",
    ));
    excludes(newer_body, &["AUDIO_QUEUE_MAX_PAGES", "page++", "attempts"]);
}

#[test]
fn forward_extension_executed() {
    let out = run_setup_program(
        &HTML,
        &[
            "const AUDIO_QUEUE_MAX_PAGES = ",
            "const audioTrackFromMediaItem = (item, kind, chatName, chatRef) =>",
            "const audioTracksFromMediaItems = (items, track) =>",
            "const audioTrackTime = (track) =>",
            "const mergeAudioQueue = (tracks) =>",
            "const audioQueueBelongsToTrack = (track) =>",
            "const audioQueueEdgeTrack = (newest) =>",
            "const audioQueueEdgeMediaId = (newest) =>",
            "const extendAudioQueueNewer = async () =>",
        ],
        PRELUDE,
        r#"
const scenario = async (pages, repeat) => {
    PAGES = pages.slice()
    REPEAT = repeat ?? null
    REQUESTED.length = 0
    audioQueueCursor = null
    audioQueueHasOlder = false
    audioQueue.value = [seedTrack(10)]
    audioTrack.value = { chatId: 7, chatRef: 'r7', kind: 'voice', id: 10, chatName: 'c', mediaId: 'm10' }
    audioQueueCursorNewer = audioQueueEdgeMediaId(true)
    audioQueueHasNewer = true
    const outcome = await extendAudioQueueNewer()
    return {
        outcome,
        cursor: audioQueueCursorNewer,
        hasNewer: audioQueueHasNewer,
        ids: audioQueue.value.map(t => t.id),
        requested: REQUESTED.slice(),
    }
};
(async () => {
    // 1. The ordinary case: one page forward, appended in date order.
    const extended = await scenario([
        { items: [mediaItem(11), mediaItem(12)], has_more: true },
    ]);
    // 2. Nothing newer: the forward walk really is finished.
    const empty = await scenario([{ items: [], has_more: false }]);
    // 3. A page that adds nothing usable is NOT the end — keep going. A stop
    //    here would be #266 all over again, just one page further along.
    const skipped = await scenario([
        { items: [unplayableItem(11), unplayableItem(12)], has_more: true },
        { items: [mediaItem(13)], has_more: true },
    ]);
    // 4. Runaway: a server that keeps handing back the SAME page while
    //    promising more. Terminates on "the cursor did not move", never on a
    //    page count, and must not spin.
    const stuck = await scenario([], { items: [unplayableItem(11)], has_more: true });
    console.log(JSON.stringify({ extended, empty, skipped, stuck }));
})();
"#,
    );
    assert_eq!(out["extended"]["requested"], json!([["m10", "newer"]]));
    assert_eq!(out["extended"]["outcome"], "extended");
    assert_eq!(out["extended"]["ids"], json!([10, 11, 12]));
    assert_eq!(out["extended"]["cursor"], "m12");
    assert_eq!(out["extended"]["hasNewer"], true);
    assert_eq!(out["empty"]["outcome"], "exhausted");
    assert_eq!(out["empty"]["ids"], json!([10]));
    assert_eq!(out["empty"]["hasNewer"], false);
    assert_eq!(out["skipped"]["outcome"], "extended");
    assert_eq!(out["skipped"]["ids"], json!([10, 13]));
    assert_eq!(
        out["skipped"]["requested"],
        json!([["m10", "newer"], ["m12", "newer"]])
    );
    assert_eq!(out["stuck"]["outcome"], "exhausted");
    assert_eq!(out["stuck"]["ids"], json!([10]));
    assert_eq!(out["stuck"]["hasNewer"], false);
    assert_eq!(
        out["stuck"]["requested"],
        json!([["m10", "newer"], ["m11", "newer"]])
    );
}

#[test]
fn seeding_is_anchored_on_the_playing_track_executed() {
    let out = run_setup_program(
        &HTML,
        &[
            "const AUDIO_QUEUE_MAX_PAGES = ",
            "const audioTrackFromMediaItem = (item, kind, chatName, chatRef) =>",
            "const audioTracksFromMediaItems = (items, track) =>",
            "const audioTrackTime = (track) =>",
            "const mergeAudioQueue = (tracks) =>",
            "const audioQueueBelongsToTrack = (track) =>",
            "const audioQueueEdgeTrack = (newest) =>",
            "const audioQueueEdgeMediaId = (newest) =>",
            "const seedAudioQueueAroundTrack = async (track) =>",
            "const extendAudioQueueFromMedia = async (track) =>",
        ],
        PRELUDE,
        r"
const scenario = async (track, pages) => {
    PAGES = pages.slice()
    REPEAT = null
    REQUESTED.length = 0
    audioQueueCursor = null
    audioQueueHasOlder = false
    audioQueueCursorNewer = null
    audioQueueHasNewer = false
    audioQueue.value = [seedTrack(500)]
    audioTrack.value = { chatId: 7, chatRef: 'r7', kind: 'voice', id: 500, chatName: 'c' }
    await extendAudioQueueFromMedia(track)
    return {
        cursor: audioQueueCursor,
        hasOlder: audioQueueHasOlder,
        cursorNewer: audioQueueCursorNewer,
        hasNewer: audioQueueHasNewer,
        ids: audioQueue.value.map(t => t.id),
        requested: REQUESTED.slice(),
    }
};
(async () => {
    const anchored = { chatId: 7, chatRef: 'r7', kind: 'voice', id: 500, chatName: 'c', mediaId: 'm500' };
    // The endpoint answers a backward page newest-first.
    const seeded = await scenario(anchored, [
        { items: [mediaItem(499), mediaItem(498)], has_more: true },
    ]);
    // #268: an empty backward page is settled with ONE anchored probe forward.
    // Empty both ways = an id shape this archive does not use, which only the
    // unanchored walk can settle.
    const unresolvable = await scenario(anchored, [
        { items: [], has_more: false },
        { items: [], has_more: false },
        { items: [mediaItem(501), mediaItem(500), mediaItem(499)], has_more: false },
    ]);
    // ...but items forward mean the anchor RESOLVES and the track really is the
    // oldest of its kind. That must stay on the anchored path.
    const oldestOfItsKind = await scenario(anchored, [
        { items: [], has_more: false },
        { items: [mediaItem(501), mediaItem(502)], has_more: true },
    ]);
    // No id to anchor on at all -> straight to the walk.
    const noAnchor = await scenario({ chatId: 7, chatRef: 'r7', kind: 'voice', id: 500, chatName: 'c' }, [
        { items: [mediaItem(501), mediaItem(500)], has_more: false },
    ]);
    console.log(JSON.stringify({ seeded, unresolvable, oldestOfItsKind, noAnchor }));
})();
",
    );
    assert_eq!(out["seeded"]["requested"], json!([["m500", "older"]]));
    assert_eq!(out["seeded"]["ids"], json!([498, 499, 500]));
    assert_eq!(out["seeded"]["cursor"], "m498");
    assert_eq!(out["seeded"]["hasOlder"], true);
    assert_eq!(
        out["unresolvable"]["requested"],
        json!([["m500", "older"], ["m500", "newer"], [null, "older"]])
    );
    assert_eq!(out["unresolvable"]["ids"], json!([499, 500, 501]));
    assert_eq!(
        out["oldestOfItsKind"]["requested"],
        json!([["m500", "older"], ["m500", "newer"]])
    );
    assert_eq!(out["oldestOfItsKind"]["ids"], json!([500, 501, 502]));
    assert!(out["oldestOfItsKind"].get("cursor").unwrap().is_null());
    assert_eq!(out["oldestOfItsKind"]["hasOlder"], false);
    assert_eq!(out["oldestOfItsKind"]["cursorNewer"], "m502");
    assert_eq!(out["oldestOfItsKind"]["hasNewer"], true);
    assert_eq!(out["noAnchor"]["requested"], json!([[null, "older"]]));
    assert_eq!(out["noAnchor"]["ids"], json!([500, 501]));
}

#[test]
fn media_id_is_carried_on_every_descriptor() {
    let item_body = setup_slice(
        &HTML,
        "const audioTrackFromMediaItem = (item, kind, chatName, chatRef) =>",
    );
    contains(item_body, &["mediaId: item.id ?? null,"]);
    let msg_body = setup_slice(&HTML, "const audioTrackFromMessage = (msg) =>");
    contains(msg_body, &["mediaId: audioMessageMediaId(msg),"]);
    let built = setup_slice(&HTML, "const audioMessageMediaId = (msg) =>");
    contains(built, &["const delivered = msg?.media?.id"]);
    before(built, "msg?.media?.id", "`${msg.id}_${type}`");
    contains(
        built,
        &[
            "return `${msg.id}_${type}`",
            "if (msg?.id == null || !type) return null",
        ],
    );
}

#[test]
fn rebuilt_media_id_executed() {
    let out = run_setup_helpers(
        &HTML,
        &[
            "const audioMessageChatId = (msg) =>",
            "const audioMessageMediaId = (msg) =>",
        ],
        "cases.map(audioMessageMediaId)",
        r"
const selectedChat = { value: null }
const t = (key, params) => key.replace(/\{(\w+)\}/g, (match, name) => params && params[name] != null ? String(params[name]) : match);
const cases = [
    { id: 12, chat_id: -100, media: { type: 'voice' } },
    { id: 12, chat_id: -100, media: {} },
    // v8.0: the rebuilt cursor is chat-free, so a missing chat_id no longer
    // matters — the ref in the request path is what scopes it.
    { id: 12, media: { type: 'voice' } },
]
",
    );
    assert_eq!(out, json!(["12_voice", null, "12_voice"]));
}

#[test]
fn delivered_media_id_wins_over_the_rebuild_executed() {
    let out = run_setup_helpers(
        &HTML,
        &[
            "const audioMessageChatId = (msg) =>",
            "const audioMessageMediaId = (msg) =>",
        ],
        "cases.map(audioMessageMediaId)",
        r#"
const selectedChat = { value: null }
const cases = [
    // Imported archive: the rebuild would have produced "12_voice".
    { id: 12, chat_id: -100, media: { id: 'import_-100_12', type: 'voice' } },
    // A payload predating the v8.0 chat-free rewrite: delivered verbatim, and
    // the server answers the empty page it answers for any unresolvable cursor.
    { id: 12, chat_id: -100, media: { id: '-100_12_voice', type: 'voice' } },
    // Numeric ids survive the trip as cursor strings.
    { id: 12, chat_id: -100, media: { id: 4242, type: 'voice' } },
    // No id delivered -> the documented best-effort (chat-free) rebuild.
    { id: 12, chat_id: -100, media: { type: 'voice' } },
]
"#,
    );
    assert_eq!(
        out,
        json!(["import_-100_12", "-100_12_voice", "4242", "12_voice"])
    );
}

#[test]
fn forward_walk_stops_on_a_cursor_it_has_already_asked_from() {
    let out = run_setup_program(
        &HTML,
        &[
            "const AUDIO_QUEUE_MAX_PAGES = ",
            "const audioTrackFromMediaItem = (item, kind, chatName, chatRef) =>",
            "const audioTracksFromMediaItems = (items, track) =>",
            "const audioTrackTime = (track) =>",
            "const mergeAudioQueue = (tracks) =>",
            "const audioQueueBelongsToTrack = (track) =>",
            "const extendAudioQueueNewer = async () =>",
        ],
        r#"
const noDownload = { value: false }
const audioError = { value: '' }
const audioQueue = { value: [] }
const audioTrack = { value: { chatId: 7, chatRef: 'r7', kind: 'voice', id: 10 } }
const REQUESTED = []
let CALLS = 0
// Downloaded but unplayable for this viewer, so no page ever adds a track and
// the loop is never allowed to exit on "extended".
const unplayableItem = (n) => ({
    id: `m${n}`, message_id: n, chat_id: 7, media_url: '',
    message_date: `2026-07-01T00:00:${String(n).padStart(2, '0')}`,
})
const fetchAudioQueuePage = async (chatId, kind, cursor, direction = 'newer') => {
    REQUESTED.push([cursor ?? null, direction])
    if (++CALLS > 20) throw new Error('forward walk never terminated')
    // Always promises more, and swings the cursor back and forth between two
    // values it has already handed out.
    return { items: [unplayableItem(cursor === 'm11' ? 12 : 11)], has_more: true }
}
"#,
        r"
(async () => {
    audioQueueCursorNewer = 'm10'
    audioQueueHasNewer = true
    const outcome = await extendAudioQueueNewer()
    console.log(JSON.stringify({ outcome, requested: REQUESTED, hasNewer: audioQueueHasNewer }))
})();
",
    );
    assert_eq!(out["outcome"], "exhausted");
    assert_eq!(
        out["requested"],
        json!([["m10", "newer"], ["m11", "newer"], ["m12", "newer"]])
    );
    assert_eq!(out["hasNewer"], false);
}

const PRELUDE: &str = r"
const noDownload = { value: false }
const audioError = { value: '' }
const audioQueue = { value: [] }
const audioTrack = { value: null }
let PAGES = []
let REPEAT = null
const REQUESTED = []
const fetchAudioQueuePage = async (chatRef, kind, cursor, direction = 'older') => {
    REQUESTED.push([cursor ?? null, direction])
    return PAGES.shift() ?? REPEAT ?? { items: [], has_more: false }
}
// Ascending ids double as ascending dates, so mergeAudioQueue's sort is stable
// and the queue's first/last entries really are its oldest/newest.
const mediaItem = (n) => ({
    id: `m${n}`, message_id: n, chat_id: 7,
    media_url: `/media/${n}.ogg`, message_date: `2026-07-01T00:00:${String(n).padStart(2, '0')}`,
})
// Downloaded, but with no URL this viewer can play: the queue drops it, so a
// page of these adds NOTHING even though it was a perfectly successful fetch.
const unplayableItem = (n) => ({ ...mediaItem(n), media_url: '' })
const seedTrack = (n) => ({
    id: n, chatId: 7, chatRef: 'r7', kind: 'voice', mediaId: `m${n}`,
    date: `2026-07-01T00:00:${String(n).padStart(2, '0')}`, url: `/media/${n}.ogg`,
})
";
