// SPDX-License-Identifier: GPL-3.0-or-later
//! Size media before it loads, then keep that size across jumps and redraws.
use std::sync::LazyLock;
use ta_web_tests::*;

const BOX: &[&str] = &[
    "const MEDIA_MAX_SIZE = ",
    "const GIF_MAX_SIZE = ",
    "const MEDIA_MIN_SIZE = ",
    "const MEDIA_BUBBLE_MIN_WIDTH = ",
    "const mediaBox = (width, height,",
    "const mediaCapFor = (viewport) =>",
];
const CAP: &[&str] = &[
    "const viewportWidth = ref(",
    "const bubbleRoom = ref(",
    "const BUBBLE_PADDING_X = ",
    "const mediaCap = computed(",
    "const mediaNaturalSizes = ref(",
];

fn boxes(calls: &[(&str, &str)]) -> Value {
    let rows = calls
        .iter()
        .map(|(key, call)| format!("{}: {call}", json!(key)))
        .collect::<Vec<_>>()
        .join(",");
    let drive = format!("const out = {{{rows}}};\nconsole.log(JSON.stringify(out))");
    run_setup_program(&HTML, BOX, "", &drive)
}

fn dimensions(item: &Value) -> Value {
    json!([item["width"], item["height"], item["fit"], item["known"]])
}

fn frame(drive: &str) -> Value {
    let declarations = [
        BOX,
        CAP,
        &[
            "const mediaFrame = (msg, index) =>",
            "const mediaFrameStyle = (msg, index) =>",
            "const MEDIA_COMPACT_HEIGHT = ",
            "const mediaFrameCompact = (msg, index) =>",
            "const bubbleMediaStyle = (msg, index) =>",
            "const noteNaturalSize = (msg, width, height) =>",
        ],
    ]
    .concat();
    run_setup_program(
        &HTML,
        &declarations,
        r"
const computed = (fn) => ({ get value() { return fn() } })
const ref = (value) => ({ value })
const window = { innerWidth: 1280, addEventListener() {} }
const requestAnimationFrame = (fn) => fn()
let mediaOnly = false
const isMediaOnlyMessage = () => mediaOnly
const isImageDocument = (msg) => (msg.media?.mime_type || '').startsWith('image/')
const getMediaUrl = (msg) => msg.media?.url || ''
",
        drive,
    )
}

fn placeholder(drive: &str) -> Value {
    let declarations = [
        &[
            "const METADATA_ONLY_TYPES = new Set([",
            "const MEDIA_TYPE_WORDS = {",
            "const VISUAL_MEDIA_TYPES = ",
            "const FRAMELESS_MEDIA_TYPES = ",
            "const rendersAsPicture = (msg) =>",
            "const isMediaOnlyMessage = (msg, index) =>",
            "const mediaUnavailable = (msg) =>",
            "const STICKER_REASONS = {",
            "const MISSING_REASONS = {",
            "const mediaMissingReason = (msg) =>",
        ],
        BOX,
        CAP,
        &[
            "const mediaFrame = (msg, index) =>",
            "const mediaFrameStyle = (msg, index) =>",
            "const MEDIA_COMPACT_HEIGHT = ",
            "const mediaFrameCompact = (msg, index) =>",
            "const mediaPlaceholder = (msg) =>",
        ],
    ]
    .concat();
    run_setup_program(
        &HTML,
        &declarations,
        r"
const computed = (fn) => ({ get value() { return fn() } })
const ref = (value) => ({ value })
const window = { innerWidth: 1280, addEventListener() {} }
const requestAnimationFrame = (fn) => fn()
const isImageDocument = (msg) => (msg.media?.mime_type || '').startsWith('image/')
const getMediaUrl = (msg) => msg.media?.url || ''
const isAlbumPicture = (m) => m.media?.type === 'photo' || m.media?.type === 'video'
const canPlaySticker = () => true
const hasTranscriptButton = () => false
const isTranscriptExpanded = () => false
const transcriptStatus = () => null
const currentPreview = () => null
const hasReactionRow = () => false
const isEditedMessage = () => false
const hasForwardHeader = () => false
const isGroup = ref(false)
const isOwnMessage = () => false
const showNameAt = () => false
const showSenderName = () => false
const bubbleAccountLabel = () => ''
const getAlbumCaptionMessage = () => null
const getExtendedMediaChip = () => null
const isLockedAudio = () => false
const formatBytes = (n) => `${n} B`
const getMediaDisplayName = (m) => m.file_name
const sessionWord = { value: 'login' }
const t = (key, params) => key.replace(/\{(\w+)\}/g, (match, name) => params && params[name] != null ? String(params[name]) : match)
",
        drive,
    )
}

#[test]
fn a_picture_is_scaled_down_to_430_and_never_up() {
    let out = boxes(&[
        ("portrait", "mediaBox(720, 1280)"),
        ("landscape", "mediaBox(1280, 853)"),
        ("square100", "mediaBox(100, 100)"),
        ("small", "mediaBox(300, 200)"),
        ("video", "mediaBox(640, 360)"),
    ]);
    assert_eq!(
        dimensions(&out["portrait"]),
        json!([242, 430, "cover", true])
    );
    assert_eq!(
        dimensions(&out["landscape"]),
        json!([430, 287, "cover", true])
    );
    assert_eq!(
        dimensions(&out["square100"]),
        json!([100, 100, "cover", true])
    );
    assert_eq!(dimensions(&out["small"]), json!([300, 200, "cover", true]));
    assert_eq!(dimensions(&out["video"]), json!([430, 242, "cover", true]));
}

#[test]
fn a_tiny_picture_gets_the_100px_minimum() {
    let out = boxes(&[("tiny", "mediaBox(50, 50)"), ("thin", "mediaBox(30, 600)")]);
    assert_eq!(dimensions(&out["tiny"]), json!([100, 100, "cover", true]));
    assert_eq!(dimensions(&out["thin"]), json!([100, 430, "contain", true]));
}

#[test]
fn a_panorama_is_drawn_whole_in_a_430_by_100_box() {
    let out = boxes(&[("panorama", "mediaBox(4000, 200)")]);
    assert_eq!(
        dimensions(&out["panorama"]),
        json!([430, 100, "contain", true])
    );
}

#[test]
fn a_picture_in_a_bubble_is_at_least_200_wide() {
    let out = boxes(&[
        ("square", "mediaBox(100, 100, { framed: true })"),
        ("portrait", "mediaBox(720, 1280, { framed: true })"),
        ("alone", "mediaBox(100, 100, { framed: false })"),
    ]);
    assert_eq!(
        dimensions(&out["square"]),
        json!([200, 100, "contain", true])
    );
    assert_eq!(
        dimensions(&out["portrait"]),
        json!([242, 430, "cover", true])
    );
    assert_eq!(dimensions(&out["alone"]), json!([100, 100, "cover", true]));
}

#[test]
fn the_3_4_rule_cuts_a_little_and_draws_the_rest_whole() {
    let out = boxes(&[
        ("cut", "mediaBox(160, 180, { framed: true })"),
        ("edge", "mediaBox(150, 180, { framed: true })"),
        ("whole", "mediaBox(140, 180, { framed: true })"),
    ]);
    assert_eq!(dimensions(&out["cut"]), json!([200, 180, "cover", true]));
    assert_eq!(dimensions(&out["edge"]), json!([200, 180, "cover", true]));
    assert_eq!(
        dimensions(&out["whole"]),
        json!([200, 180, "contain", true])
    );
}

// One execution produces all six rows, including the narrower phone cap.
static UNKNOWN: LazyLock<Value> = LazyLock::new(|| {
    boxes(&[
        ("none", "mediaBox(undefined, undefined)"),
        ("nulls", "mediaBox(null, null)"),
        ("zero", "mediaBox(0, 0)"),
        ("text", "mediaBox('abc', 'abc')"),
        ("negative", "mediaBox(-5, 10)"),
        ("phone", "mediaBox(null, null, { cap: 292 })"),
    ])
});
fn unknown_size(key: &str, width: u64, height: u64) {
    assert_eq!(
        dimensions(&UNKNOWN[key]),
        json!([width, height, "cover", false])
    );
}
cases!(
    unknown_size,
    absent("none", 430, 323),
    nulls("nulls", 430, 323),
    zero("zero", 430, 323),
    text("text", 430, 323),
    negative("negative", 430, 323),
    phone("phone", 292, 219),
);

#[test]
fn the_phone_cap_and_the_gif_cap() {
    let out = boxes(&[
        ("phonePortrait", "mediaBox(720, 1280, { cap: 292 })"),
        ("gif", "mediaBox(480, 270, { cap: 320 })"),
        ("gifSmall", "mediaBox(200, 150, { cap: 320 })"),
    ]);
    assert_eq!(
        dimensions(&out["phonePortrait"]),
        json!([164, 292, "cover", true])
    );
    assert_eq!(dimensions(&out["gif"]), json!([320, 180, "cover", true]));
    assert_eq!(
        dimensions(&out["gifSmall"]),
        json!([200, 150, "cover", true])
    );
}

#[test]
fn the_cap_follows_the_viewport() {
    let out = boxes(&[
        ("desktop", "mediaCapFor(1280)"),
        ("edge", "mediaCapFor(768)"),
        ("tablet", "mediaCapFor(767)"),
        ("phone", "mediaCapFor(390)"),
        ("small", "mediaCapFor(320)"),
    ]);
    assert_eq!(
        out,
        json!({"desktop": 430, "edge": 430, "tablet": 430, "phone": 292, "small": 240})
    );
}

#[test]
fn the_style_carries_the_width_the_shape_and_the_fit() {
    let out = frame(
        "console.log(JSON.stringify(mediaFrameStyle({ media: { type: 'photo', width: 720, height: 1280, file_path: 'a.jpg' } }, 0)))",
    );
    assert_eq!(
        out,
        json!({"width": "242px", "aspectRatio": "242 / 430", "--media-fit": "cover"})
    );
}

#[test]
fn a_picture_with_a_name_or_caption_is_framed_and_one_alone_is_not() {
    let out = frame(
        r"
const msg = { media: { type: 'photo', width: 100, height: 100, file_path: 'a.jpg' } }
mediaOnly = true
const alone = mediaFrame(msg, 0)
mediaOnly = false
const framed = mediaFrame(msg, 0)
console.log(JSON.stringify({ alone: alone.width, framed: framed.width }))
",
    );
    assert_eq!(out, json!({"alone": 100, "framed": 200}));
}

#[test]
fn an_image_sent_as_a_file_is_always_framed() {
    let out = frame(
        r"
mediaOnly = true
const box = mediaFrame({ media: { type: 'document', mime_type: 'image/png', width: 120, height: 90, file_path: 'a.png' } }, 0)
console.log(JSON.stringify(box.width))
",
    );
    assert_eq!(out, json!(200));
}

#[test]
fn a_gif_takes_the_320_cap_and_a_video_the_430_cap() {
    let out = frame(
        r"
const gif = mediaFrame({ media: { type: 'animation', width: 480, height: 270, file_path: 'a.mp4' } }, 0)
const video = mediaFrame({ media: { type: 'video', width: 640, height: 360, file_path: 'b.mp4' } }, 0)
console.log(JSON.stringify({ gif: [gif.width, gif.height], video: [video.width, video.height] }))
",
    );
    assert_eq!(out, json!({"gif": [320, 180], "video": [430, 242]}));
}

#[test]
fn a_phone_viewport_lowers_the_cap() {
    let out = frame(
        r"
mediaOnly = true
viewportWidth.value = 390
const box = mediaFrame({ media: { type: 'photo', width: 720, height: 1280, file_path: 'a.jpg' } }, 0)
viewportWidth.value = 1280
console.log(JSON.stringify([box.width, box.height]))
",
    );
    assert_eq!(out, json!([164, 292]));
}

#[test]
fn a_stand_in_too_short_for_the_ring_above_its_words_is_compact() {
    let out = frame(
        r"
const short = mediaFrameCompact({ media: { type: 'photo', width: 1280, height: 300 } }, 0)
const tall = mediaFrameCompact({ media: { type: 'photo', width: 1280, height: 853 } }, 0)
console.log(JSON.stringify({ short, tall }))
",
    );
    assert_eq!(out, json!({"short": true, "tall": false}));
}

#[test]
fn a_row_with_no_size_learns_it_from_the_file_once() {
    let out = frame(
        r"
const msg = { id: 7, media: { type: 'photo', width: null, height: null, file_path: 'a.jpg', url: '/media/c1/7_photo' } }
const before = mediaFrame(msg, 0)
noteNaturalSize(msg, 900, 1200)
const after = mediaFrame(msg, 0)
const stored = { id: 8, media: { type: 'photo', width: 1280, height: 853, file_path: 'b.jpg', url: '/media/c1/8_photo' } }
noteNaturalSize(stored, 10, 10)
noteNaturalSize(msg, 0, 0)
console.log(JSON.stringify({
    before: [before.width, before.height, before.known],
    after: [after.width, after.height, after.known],
    storedKept: !mediaNaturalSizes.value.has('/media/c1/8_photo') && mediaFrame(stored, 0).width === 430,
    natural: mediaNaturalSizes.value.get('/media/c1/7_photo'),
    onRow: 'mediaNaturalSize' in msg,
}))
",
    );
    assert_eq!(out["before"], json!([430, 323, false]));
    assert_eq!(out["after"], json!([323, 430, true]));
    assert_eq!(out["storedKept"], true);
    assert_eq!(out["natural"], json!({"w": 900, "h": 1200}));
    assert_eq!(out["onRow"], false);
}

#[test]
fn a_jump_that_replaces_the_row_keeps_the_learned_size() {
    let out = frame(
        r"
const media = () => ({ type: 'photo', width: null, height: null, file_path: 'a.jpg', url: '/media/c1/7_photo' })
const old = { id: 7, media: media() }
noteNaturalSize(old, 720, 1280)
const fresh = { id: 7, media: media() }
const other = { id: 9, media: { ...media(), url: '/media/c1/9_photo' } }
const a = mediaFrame(old, 0)
const b = mediaFrame(fresh, 0)
const c = mediaFrame(other, 0)
console.log(JSON.stringify({ old: [a.width, a.height], fresh: [b.width, b.height], other: [c.width, c.height] }))
",
    );
    assert_eq!(out["old"], json!([242, 430]));
    assert_eq!(out["fresh"], out["old"]);
    assert_eq!(out["other"], json!([430, 323]));
}

#[test]
fn a_narrow_column_lowers_the_cap_to_the_bubble_room() {
    let out = frame(
        r"
mediaOnly = true
bubbleRoom.value = 298
const panorama = mediaFrame({ media: { type: 'photo', width: 4000, height: 200 } }, 0)
const portrait = mediaFrame({ media: { type: 'photo', width: 720, height: 1280 } }, 0)
const doc = mediaFrame({ media: { type: 'document', mime_type: 'image/png', width: 800, height: 600 } }, 0)
const compact = mediaFrameCompact({ media: { type: 'photo', width: 1280, height: 853 } }, 0)
bubbleRoom.value = 600
const wide = mediaFrame({ media: { type: 'photo', width: 720, height: 1280 } }, 0)
bubbleRoom.value = 0
const unmeasured = mediaFrame({ media: { type: 'photo', width: 4000, height: 200 } }, 0)
console.log(JSON.stringify({
    panorama: [panorama.width, panorama.height, panorama.fit],
    portrait: [portrait.width, portrait.height],
    doc: [doc.width, doc.height],
    compact,
    wide: [wide.width, wide.height],
    unmeasured: [unmeasured.width, unmeasured.height],
}))
",
    );
    assert_eq!(out["panorama"], json!([298, 100, "contain"]));
    assert_eq!(out["portrait"], json!([168, 298]));
    assert_eq!(out["doc"], json!([276, 207]));
    assert_eq!(out["compact"], false);
    assert_eq!(out["wide"], json!([242, 430]));
    assert_eq!(out["unmeasured"], json!([430, 100]));
}

#[test]
fn the_bubble_carries_the_picture_width_and_an_album_does_not() {
    let out = frame(
        r"
console.log(JSON.stringify({
    photo: bubbleMediaStyle({ media: { type: 'photo', width: 720, height: 1280, file_path: 'a.jpg' } }, 0),
    gif: bubbleMediaStyle({ media: { type: 'animation', width: 480, height: 270, file_path: 'a.mp4' } }, 0),
    doc: bubbleMediaStyle({ media: { type: 'document', mime_type: 'image/png', width: 800, height: 600, file_path: 'a.png' } }, 0),
    album: bubbleMediaStyle({ media: { type: 'photo', width: 720, height: 1280, file_path: 'a.jpg' }, raw_data: { grouped_id: 5 } }, 0),
    file: bubbleMediaStyle({ media: { type: 'document', mime_type: 'application/pdf', file_path: 'a.pdf' } }, 0),
    text: bubbleMediaStyle({ text: 'hello' }, 0),
}))
",
    );
    assert_eq!(out["photo"], json!({"--media-w": "242px"}));
    assert_eq!(out["gif"], json!({"--media-w": "320px"}));
    assert_eq!(out["doc"], json!({"--media-w": "430px"}));
    assert_eq!(out.get("album").unwrap(), &Value::Null);
    assert_eq!(out.get("file").unwrap(), &Value::Null);
    assert_eq!(out.get("text").unwrap(), &Value::Null);
}

#[test]
fn a_hidden_photo_gives_its_stand_in_the_shown_photos_box() {
    let out = placeholder(
        r"
const photo = (extra) => ({ id: 1, media: { type: 'photo', file_size: 2048, ...extra } })
const big = { width: 1600, height: 1200 }
const small = { width: 120, height: 90 }
const shownBig = photo({ ...big, file_path: '1/a.jpg', url: '/media/c1/1_photo' })
const hiddenBig = photo({ ...big, no_download: true })
const missingBig = photo({ ...big, file_path: '1/a.jpg', url: '/media/c1/1_photo', downloaded: false })
const shownSmall = photo({ ...small, file_path: '1/a.jpg', url: '/media/c1/1_photo' })
const hiddenSmall = photo({ ...small, no_download: true })
const captioned = { ...photo({ ...small, no_download: true }), text: 'A caption' }
console.log(JSON.stringify({
    placeholders: [shownBig, hiddenBig, missingBig].map((m) => mediaPlaceholder(m)?.shape || null),
    shownBig: mediaFrameStyle(shownBig, 0),
    hiddenBig: mediaFrameStyle(hiddenBig, 0),
    missingBig: mediaFrameStyle(missingBig, 0),
    shownSmall: mediaFrameStyle(shownSmall, 0),
    hiddenSmall: mediaFrameStyle(hiddenSmall, 0),
    hiddenAlone: isMediaOnlyMessage(hiddenSmall, 0),
    captioned: mediaFrameStyle(captioned, 0),
}))
",
    );
    assert_eq!(out["placeholders"], json!([null, "picture", "picture"]));
    assert_eq!(
        out["shownBig"],
        json!({"width": "430px", "aspectRatio": "430 / 323", "--media-fit": "cover"})
    );
    assert_eq!(out["hiddenBig"], out["shownBig"]);
    assert_eq!(out["missingBig"], out["shownBig"]);
    assert_eq!(out["hiddenAlone"], true);
    assert_eq!(out["hiddenSmall"], out["shownSmall"]);
    assert_eq!(out["shownSmall"]["width"], json!("120px"));
    assert_eq!(out["captioned"]["width"], json!("200px"));
}

#[test]
fn the_compact_stand_in_says_the_reason_without_the_size() {
    let out = placeholder(
        r"
const ph = mediaPlaceholder({ id: 1, media: { type: 'photo', width: 4000, height: 200, file_size: 1024, file_path: '1/a.jpg', downloaded: false } })
const plain = mediaPlaceholder({ id: 2, media: { type: 'photo', width: 4000, height: 200, no_download: true } })
console.log(JSON.stringify({ line: ph.line, why: ph.why, plainLine: plain.line, plainWhy: plain.why }))
",
    );
    assert_eq!(out["line"], json!("1024 B · not downloaded yet"));
    assert_eq!(out["why"], json!("Not downloaded yet"));
    assert_eq!(out["plainLine"], json!("Hidden for this login"));
    assert_eq!(out["plainWhy"], json!("Hidden for this login"));
}

fn tag(marker: &str) -> &'static str {
    let at = HTML
        .find(marker)
        .unwrap_or_else(|| panic!("missing {marker}"));
    let start = HTML[..at].rfind('<').unwrap();
    &HTML[start..=at + HTML[at..].find('>').unwrap()]
}

fn binds_frame_style(marker: &str) {
    assert_eq!(HTML.matches(marker).count(), 1, "{marker}");
    contains(tag(marker), &["mediaFrameStyle(msg, index)", "media-frame"]);
}

cases!(
    binds_frame_style,
    photo(
        r#"<button v-else-if="msg.media?.type === 'photo' && !msg.raw_data?.grouped_id && !msg.mediaPreviewFailed""#
    ),
    gif(r#"<button v-else-if="msg.media?.type === 'animation' && !msg.mediaPreviewFailed""#),
    video(r#"<div class="relative group media-frame""#),
    document(r#":aria-label="t('Open image')""#),
    placeholder(r#"<div v-if="ph.shape !== 'file'" class="media-placeholder""#),
);

const GIF: &str = r#"class="gif-video" loop muted playsinline"#;

fn no_fixed_height(marker: &str) {
    assert!(!re(r"max-h-|rounded-lg|w-full").is_match(tag(marker)));
}

cases!(
    no_fixed_height,
    video(r#"class="pointer-events-none""#),
    gif(GIF)
);

#[test]
fn only_the_link_preview_keeps_a_fixed_height() {
    excludes(&HTML, &["max-h-64", "max-height: 320px;"]);
    assert_eq!(HTML.matches("max-h-48").count(), 1);
    assert!(HTML.contains(r#"class="mt-1 rounded max-h-48 max-w-full object-cover""#));
}

#[test]
fn a_file_without_a_size_reports_its_own() {
    assert_eq!(HTML.matches(r#"@load="noteNaturalSize(msg, $event.target.naturalWidth, $event.target.naturalHeight)""#).count(),3);
    assert_eq!(HTML.matches(r#"@loadedmetadata="noteNaturalSize(msg, $event.target.videoWidth, $event.target.videoHeight)""#).count(),1);
}

#[test]
fn the_bubble_carries_the_picture_width() {
    assert!(HTML.contains(r#":style="[getSenderStyle(msg), bubbleMediaStyle(msg, index)]""#));
    assert!(re(r"\.message-bubble:has\(> \.media-block\.is-edge \.media-frame\) \{\s*max-width: min\(var\(--tg-bubble-max\), var\(--media-w, 100%\)\);").is_match(&HTML));
    assert!(re(r"\.message-bubble:has\(> \.media-block:not\(\.is-edge\) \.media-frame\) \{\s*max-width: min\(var\(--tg-bubble-max\), calc\(var\(--media-w, 100%\) \+ 2 \* var\(--tg-bubble-pad-x\)\)\);").is_match(&HTML));
}

fn rule(selector: &str) -> String {
    one(
        &format!(r"\n        {} \{{([^}}]*)\}}", regex::escape(selector)),
        &HTML,
    )
}

#[test]
fn the_file_fills_its_box() {
    let body = one(
        r"\.message-bubble \.media-frame > img,\s*\.message-bubble \.media-frame > video \{([^}]*)\}",
        &HTML,
    );
    contains(
        &body,
        &[
            "position: absolute;",
            "inset: 0;",
            "width: 100%;",
            "height: 100%;",
            "object-fit: var(--media-fit, cover);",
        ],
    );
    assert!(rule(".media-frame").contains("max-width: 100%;"));
}

#[test]
fn an_album_has_its_own_width() {
    contains(&rule(".album-grid"), &["width: 400px;", "max-width: 100%;"]);
}

#[test]
fn the_stand_in_no_longer_sizes_itself() {
    excludes(
        &rule(".media-placeholder"),
        &["min-width: 100%", "max-height: 260px", "min-height: 132px"],
    );
    assert!(!HTML.contains("Math.min(320, 260 * ratio)"));
    assert!(rule(".media-placeholder.is-compact").contains("flex-direction: row;"));
    assert!(!re(r"\.is-compact[^{]*\{[^}]*display: none").is_match(&HTML));
}

#[test]
fn a_gif_that_fails_to_load_shows_the_stand_in() {
    assert!(tag(GIF).contains(r#"@error="handleMediaError($event, msg)""#));
}

#[test]
fn the_bubble_room_probe_sits_in_the_message_list() {
    let probe = r#"<div ref="bubbleRoomProbe" class="bubble-room-probe" aria-hidden="true"></div>"#;
    before(&HTML, r#"<div ref="messagesContainer""#, probe);
    before(
        &HTML,
        probe,
        r#"<template v-for="(msg, index) in sortedMessages" :key="msg.id">"#,
    );
    contains(
        &rule(".bubble-room-probe"),
        &[
            "width: 100%;",
            "max-width: var(--tg-bubble-max);",
            "height: 0;",
        ],
    );
    assert!(excerpt(&HTML, "mediaFrameCompact,\n", 400).contains("bubbleRoomProbe,"));
}

#[test]
fn compact_stand_in_wraps_the_reason_instead_of_cutting_it() {
    assert!(HTML.contains(
        "{{ ph.shape === 'picture' && mediaFrameCompact(msg, index) ? ph.why : ph.line }}"
    ));
    let body = rule(".media-placeholder.is-compact .media-placeholder-text > span");
    assert!(!body.contains("nowrap"));
    assert!(body.contains("-webkit-line-clamp: 2;"));
}

#[test]
fn the_frame_is_never_computed_inside_the_placeholder() {
    // A call back to mediaFrame would recurse through isMediaOnlyMessage.
    let code = without_comments(setup_slice(&HTML, "const mediaPlaceholder = (msg) => {"));
    assert!(!re("mediaFrame|mediaBox|isMediaOnlyMessage").is_match(&code));
}
