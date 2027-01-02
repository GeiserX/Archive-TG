// SPDX-License-Identifier: GPL-3.0-or-later
use ta_web_tests::*;

const PLAYBACK: &[&str] = &["const stickerPlayback = (env) =>"];

const TGS: &[&str] = &[
    "const TGS_MAX_PACKED = ",
    "const TGS_MAX_UNPACKED = ",
    "const readTgsText = async (response) =>",
];

const SANITIZE: &[&str] = &[
    "const LOTTIE_REFUSED_LAYERS = ",
    "const sanitizeLottie = (data) =>",
];

const BUDGET: &[&str] = &["const createStickerBudget = ({ max, reducedMotion, play, hold }) =>"];

const BUDGET_PRELUDE: &str = r"
const log = [];
let reduced = false;
const budget = createStickerBudget({
  max: 4,
  reducedMotion: () => reduced,
  play: (item, once) => log.push((once ? 'once ' : 'play ') + item),
  hold: (item) => log.push('hold ' + item),
});
const step = (fn) => { log.length = 0; fn(); return { log: log.slice(), playing: budget.playing() } };
";

#[test]
fn the_kind_follows_the_mime_type_and_then_the_name() {
    let out = run_setup_program(
        &HTML,
        &[
            "const getMediaDisplayName = (media) =>",
            "const getDocumentDisplayName = (msg) =>",
            "const stickerKind = (msg) =>",
        ],
        "",
        r#"const cases = {tgsByMime: {"media": {"type": "sticker", "mime_type": "application/x-tgsticker", "file_name": "5550001_AnimatedSticker.tgs"}},tgsNullMime: {"media": {"type": "sticker", "mime_type": null, "file_name": "5550001_AnimatedSticker.tgs"}},tgsPathOnly: {"media": {"type": "sticker", "file_path": "-1001/5550001_AnimatedSticker.tgs"}},webmByMime: {"media": {"type": "sticker", "mime_type": "video/webm", "file_name": "5550002_sticker.webm"}},webmNullMime: {"media": {"type": "sticker", "mime_type": null, "file_name": "5550002_sticker.webm"}},webpByMime: {"media": {"type": "sticker", "mime_type": "image/webp", "file_name": "5550003_sticker.webp"}},webpNullMime: {"media": {"type": "sticker", "file_name": "5550003_sticker.webp"}},pngByMime: {"media": {"type": "sticker", "mime_type": "image/png", "file_name": "5550005_sticker.png"}},mp4Mime: {"media": {"type": "sticker", "mime_type": "video/mp4", "file_name": "5550009_funny.mp4"}},mp4NullMime: {"media": {"type": "sticker", "file_name": "5550009_funny.mp4"}},noName: {"media": {"type": "sticker"}},notSticker: {"media": {"type": "video", "file_name": "5550004_sticker.webm"}}};
console.log(JSON.stringify(Object.fromEntries(Object.entries(cases).map(([k, m]) => [k, stickerKind(m)]))))"#,
    );
    assert_eq!(
        out,
        json!({"tgsByMime":"tgs","tgsNullMime":"tgs","tgsPathOnly":"tgs","webmByMime":"webm","webmNullMime":"webm","webpByMime":"image","webpNullMime":"image","pngByMime":"image","mp4Mime":"other","mp4NullMime":"other","noName":"other","notSticker":null})
    );
}

#[test]
fn a_kind_the_browser_cannot_play_keeps_the_label() {
    let out = run_setup_program(
        &HTML,
        &[
            "const getMediaDisplayName = (media) =>",
            "const getDocumentDisplayName = (msg) =>",
            "const stickerKind = (msg) =>",
            "const stickerLabel = (msg) =>",
            "const canPlaySticker = (msg) =>",
        ],
        "const t = (key) => key;\n",
        r"const stickerSupport = { tgs: false, webm: false };
const tgs = { media: { type: 'sticker', file_name: '1_AnimatedSticker.tgs' } };
const webm = { media: { type: 'sticker', file_name: '1_sticker.webm' } };
const webp = { media: { type: 'sticker', file_name: '1_sticker.webp' } };
const mp4 = { media: { type: 'sticker', mime_type: 'video/mp4', file_name: '1_funny.mp4' } };
const all = [tgs, webm, webp, mp4];
const before = all.map(canPlaySticker);
const labels = all.map(stickerLabel);
stickerSupport.tgs = true; stickerSupport.webm = true;
console.log(JSON.stringify({ before, after: all.map(canPlaySticker), labels }))",
    );
    assert_eq!(
        out,
        json!({"before":[false,false,true,false],"after":[true,true,true,false],"labels":["Animated sticker","Video sticker","Sticker","Sticker"]})
    );
}

#[test]
fn chrome_firefox_and_android_play_both_kinds() {
    let out = run_setup_helpers(
        &HTML,
        PLAYBACK,
        r#"stickerPlayback({"platform": "", "maxTouchPoints": 0, "decompression": true, "webm": true, "userAgent": "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/141.0.0.0 Safari/537.36"})"#,
        "",
    );
    assert_eq!(out, json!({"tgs":true,"webm":true}));
    let out = run_setup_helpers(
        &HTML,
        PLAYBACK,
        r#"stickerPlayback({"platform": "", "maxTouchPoints": 0, "decompression": true, "webm": true, "userAgent": "Mozilla/5.0 (X11; Linux x86_64; rv:143.0) Gecko/20100101 Firefox/143.0"})"#,
        "",
    );
    assert_eq!(out, json!({"tgs":true,"webm":true}));
    let out = run_setup_helpers(
        &HTML,
        PLAYBACK,
        r#"stickerPlayback({"platform": "", "maxTouchPoints": 0, "decompression": true, "webm": true, "userAgent": "Mozilla/5.0 (Linux; Android 15) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/141.0.0.0 Mobile Safari/537.36"})"#,
        "",
    );
    assert_eq!(out, json!({"tgs":true,"webm":true}));
}

#[test]
fn safari_and_ios_keep_video_stickers_as_a_label() {
    let out = run_setup_helpers(
        &HTML,
        PLAYBACK,
        r#"stickerPlayback({"platform": "", "maxTouchPoints": 0, "decompression": true, "webm": true, "userAgent": "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15"})"#,
        "",
    );
    assert_eq!(out, json!({"tgs":true,"webm":false}));
    let out = run_setup_helpers(
        &HTML,
        PLAYBACK,
        r#"stickerPlayback({"platform": "", "maxTouchPoints": 0, "decompression": true, "webm": true, "userAgent": "Mozilla/5.0 (iPhone; CPU iPhone OS 26_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) CriOS/141.0 Mobile/15E148 Safari/604.1"})"#,
        "",
    );
    assert_eq!(out, json!({"tgs":true,"webm":false}));
    let out = run_setup_helpers(
        &HTML,
        PLAYBACK,
        r#"stickerPlayback({"platform": "MacIntel", "maxTouchPoints": 5, "decompression": true, "webm": true, "userAgent": "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Safari/605.1.15"})"#,
        "",
    );
    assert_eq!(out, json!({"tgs":true,"webm":false}));
}

#[test]
fn no_decompression_stream_means_no_tgs() {
    let out = run_setup_helpers(
        &HTML,
        PLAYBACK,
        r#"stickerPlayback({"platform": "", "maxTouchPoints": 0, "decompression": false, "webm": true, "userAgent": "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/141.0.0.0 Safari/537.36"})"#,
        "",
    );
    assert_eq!(out, json!({"tgs":false,"webm":true}));
}

#[test]
fn no_webm_decoder_means_no_video_stickers() {
    let out = run_setup_helpers(
        &HTML,
        PLAYBACK,
        r#"stickerPlayback({"platform": "", "maxTouchPoints": 0, "decompression": true, "webm": false, "userAgent": "Mozilla/5.0 (X11; Linux x86_64; rv:143.0) Gecko/20100101 Firefox/143.0"})"#,
        "",
    );
    assert_eq!(out, json!({"tgs":true,"webm":false}));
}

#[test]
fn the_box_fits_the_file_into_200_by_192() {
    let out = run_setup_helpers(
        &HTML,
        &[
            "const STICKER_BOX_WIDTH = ",
            "const STICKER_BOX_HEIGHT = ",
            "const stickerBoxStyle = (msg) =>",
        ],
        r"[
  stickerBoxStyle({ media: { type: 'sticker' } }),
  stickerBoxStyle({ media: { type: 'sticker', width: 512, height: 512 } }),
  stickerBoxStyle({ media: { type: 'sticker', width: 512, height: 256 } }),
  stickerBoxStyle({ media: { type: 'sticker', width: 300, height: 512 } }),
]",
        "",
    );
    assert_eq!(
        out,
        json!([{"width":"192px","height":"192px"},{"width":"192px","height":"192px"},{"width":"200px","height":"100px"},{"width":"113px","height":"192px"}])
    );
}

#[test]
fn a_gzipped_lottie_file_is_read() {
    let out = run_setup_program(
        &HTML,
        TGS,
        "",
        r"const zlib = require('zlib'); const crypto = require('crypto');
(async () => {
  const bytes = zlib.gzipSync(Buffer.from(JSON.stringify({ v: '5.5.2', fr: 60, w: 512, h: 512 })));
  try {
    const text = await readTgsText(new Response(bytes));
    console.log(JSON.stringify({ ok: true, value: JSON.parse(text) }));
  } catch (error) {
    console.log(JSON.stringify({ ok: false, error: String(error.message || error) }));
  }
})()",
    );
    assert_eq!(
        out,
        json!({"ok":true,"value":{"v":"5.5.2","fr":60,"w":512,"h":512}})
    );
}

#[test]
fn a_file_that_unpacks_past_2_mb_is_refused() {
    let out = run_setup_program(
        &HTML,
        TGS,
        "",
        r"const zlib = require('zlib'); const crypto = require('crypto');
(async () => {
  const bytes = zlib.gzipSync(Buffer.alloc(3 * 1024 * 1024, 32));
  try {
    const text = await readTgsText(new Response(bytes));
    console.log(JSON.stringify({ ok: true, value: JSON.parse(text) }));
  } catch (error) {
    console.log(JSON.stringify({ ok: false, error: String(error.message || error) }));
  }
})()",
    );
    assert_eq!(
        out,
        json!({"ok":false,"error":"sticker animation too large"})
    );
}

#[test]
fn a_file_past_256_kb_packed_is_refused() {
    let out = run_setup_program(
        &HTML,
        TGS,
        "",
        r"const zlib = require('zlib'); const crypto = require('crypto');
(async () => {
  const bytes = zlib.gzipSync(crypto.randomBytes(256 * 1024 + 4096));
  try {
    const text = await readTgsText(new Response(bytes));
    console.log(JSON.stringify({ ok: true, value: JSON.parse(text) }));
  } catch (error) {
    console.log(JSON.stringify({ ok: false, error: String(error.message || error) }));
  }
})()",
    );
    assert_eq!(out["ok"], false);
    assert!(out["error"].as_str().unwrap().contains("too large"));
}

#[test]
fn a_file_just_under_both_caps_is_read() {
    let out = run_setup_program(
        &HTML,
        TGS,
        "",
        r"const zlib = require('zlib'); const crypto = require('crypto');
(async () => {
  const bytes = zlib.gzipSync(Buffer.from(JSON.stringify({ pad: crypto.randomBytes(100 * 1024).toString('hex') })));
  try {
    const text = await readTgsText(new Response(bytes));
    console.log(JSON.stringify({ ok: true, value: JSON.parse(text) }));
  } catch (error) {
    console.log(JSON.stringify({ ok: false, error: String(error.message || error) }));
  }
})()",
    );
    assert_eq!(out["ok"], true);
}

#[test]
fn bytes_that_are_not_gzip_are_refused() {
    let out = run_setup_program(
        &HTML,
        TGS,
        "",
        r"const zlib = require('zlib'); const crypto = require('crypto');
(async () => {
  const bytes = Buffer.from(JSON.stringify({ v: '5.5.2' }));
  try {
    const text = await readTgsText(new Response(bytes));
    console.log(JSON.stringify({ ok: true, value: JSON.parse(text) }));
  } catch (error) {
    console.log(JSON.stringify({ ok: false, error: String(error.message || error) }));
  }
})()",
    );
    assert_eq!(out["ok"], false);
}

#[test]
fn fonts_glyphs_and_image_assets_are_dropped() {
    let out = run_setup_program(
        &HTML,
        SANITIZE,
        "",
        r#"const data = {"v": "5.5.2", "fonts": {"list": [{"fFamily": "x", "fOrigin": "t", "fPath": "/static/evil.js"}]}, "chars": [{"ch": "a"}], "assets": [{"id": "image_0", "w": 1, "h": 1, "u": "/media/", "p": "secret.png"}, {"id": "image_1", "p": "data:image/png;base64,AAAA"}, {"id": "comp_0", "layers": [{"ty": 4, "ind": 1, "shapes": []}]}], "layers": [{"ty": 4, "ind": 1, "shapes": []}, {"ty": 0, "refId": "comp_0"}]};
try {
  console.log(JSON.stringify({ ok: true, value: sanitizeLottie(data) }));
} catch (error) {
  console.log(JSON.stringify({ ok: false, error: String(error.message || error) }));
}"#,
    );
    assert_eq!(out["ok"], true);
    assert!(!out["value"].as_object().unwrap().contains_key("fonts"));
    assert!(!out["value"].as_object().unwrap().contains_key("chars"));
    assert_eq!(
        out["value"]["assets"],
        json!([{"id":"comp_0","layers":[{"ty":4,"ind":1,"shapes":[]}]}])
    );
    assert_eq!(out["value"]["layers"].as_array().unwrap().len(), 2);
}

#[test]
fn an_image_or_text_layer_refuses_the_sticker() {
    let out = run_setup_program(
        &HTML,
        SANITIZE,
        "",
        r#"const data = {"layers": [{"ty": 4, "ind": 1, "shapes": []}, {"ty": 2, "refId": "image_0"}]};
try {
  console.log(JSON.stringify({ ok: true, value: sanitizeLottie(data) }));
} catch (error) {
  console.log(JSON.stringify({ ok: false, error: String(error.message || error) }));
}"#,
    );
    assert_eq!(out, json!({"ok":false,"error":"unsupported sticker"}));
    let out = run_setup_program(
        &HTML,
        SANITIZE,
        "",
        r#"const data = {"assets": [{"id": "comp_0", "layers": [{"ty": 4, "ind": 1, "shapes": []}, {"ty": 2, "refId": "image_0"}]}], "layers": [{"ty": 0, "refId": "comp_0"}]};
try {
  console.log(JSON.stringify({ ok: true, value: sanitizeLottie(data) }));
} catch (error) {
  console.log(JSON.stringify({ ok: false, error: String(error.message || error) }));
}"#,
    );
    assert_eq!(out, json!({"ok":false,"error":"unsupported sticker"}));
    let out = run_setup_program(
        &HTML,
        SANITIZE,
        "",
        r#"const data = {"layers": [{"ty": 4, "ind": 1, "shapes": []}, {"ty": 5, "refId": "image_0"}]};
try {
  console.log(JSON.stringify({ ok: true, value: sanitizeLottie(data) }));
} catch (error) {
  console.log(JSON.stringify({ ok: false, error: String(error.message || error) }));
}"#,
    );
    assert_eq!(out, json!({"ok":false,"error":"unsupported sticker"}));
    let out = run_setup_program(
        &HTML,
        SANITIZE,
        "",
        r#"const data = {"assets": [{"id": "comp_0", "layers": [{"ty": 4, "ind": 1, "shapes": []}, {"ty": 5, "refId": "image_0"}]}], "layers": [{"ty": 0, "refId": "comp_0"}]};
try {
  console.log(JSON.stringify({ ok: true, value: sanitizeLottie(data) }));
} catch (error) {
  console.log(JSON.stringify({ ok: false, error: String(error.message || error) }));
}"#,
    );
    assert_eq!(out, json!({"ok":false,"error":"unsupported sticker"}));
}

#[test]
fn a_plain_sticker_passes_untouched() {
    let out = run_setup_program(
        &HTML,
        SANITIZE,
        "",
        r#"const data = {"v": "5.5.2", "fr": 60, "ip": 0, "op": 180, "w": 512, "h": 512, "layers": [{"ty": 4, "ind": 1, "shapes": []}]};
try {
  console.log(JSON.stringify({ ok: true, value: sanitizeLottie(data) }));
} catch (error) {
  console.log(JSON.stringify({ ok: false, error: String(error.message || error) }));
}"#,
    );
    assert_eq!(
        out,
        json!({"ok":true,"value":{"v":"5.5.2","fr":60,"ip":0,"op":180,"w":512,"h":512,"layers":[{"ty":4,"ind":1,"shapes":[]}]}})
    );
}

#[test]
fn json_that_is_not_an_object_is_refused() {
    let out = run_setup_program(
        &HTML,
        SANITIZE,
        "",
        r"const out = [null, [], 'x', 3].map(value => {
  try { sanitizeLottie(value); return 'kept' } catch (error) { return 'refused' }
});
console.log(JSON.stringify(out))",
    );
    assert_eq!(out, json!(["refused", "refused", "refused", "refused"]));
}

#[test]
fn the_cache_stays_under_its_byte_budget() {
    let out = run_setup_program(
        &HTML,
        &["const createTgsCache = (maxBytes) =>"],
        "",
        r"(async () => {
  const cache = createTgsCache(100);
  const text = (n) => () => Promise.resolve('x'.repeat(n));
  await cache.add('a', text(40));
  await cache.add('b', text(40));
  cache.get('a');
  await cache.add('c', text(40));
  const afterC = { urls: cache.urls(), bytes: cache.bytes() };
  await cache.add('d', text(90));
  const afterD = { urls: cache.urls(), bytes: cache.bytes() };
  await cache.add('e', () => Promise.reject(new Error('gone'))).catch(() => {});
  await new Promise(resolve => setTimeout(resolve, 0));
  const hit = await cache.get('d');
  console.log(JSON.stringify({ afterC, afterD, afterE: cache.urls(), hit: hit.length }));
})()",
    );
    assert_eq!(out["afterC"], json!({"urls":["a","c"],"bytes":80}));
    assert_eq!(out["afterD"], json!({"urls":["d"],"bytes":90}));
    assert_eq!(out["afterE"], json!(["d"]));
    assert_eq!(out["hit"], 90);
}

#[test]
fn at_most_four_play_and_the_newest_take_the_slots() {
    let out = run_setup_program(
        &HTML,
        BUDGET,
        "",
        &[
            BUDGET_PRELUDE,
            r"const entered = step(() => ['a', 'b', 'c', 'd', 'e', 'f'].forEach(item => budget.enter(item)));
const left = step(() => budget.leave('c'));
const pressed = step(() => budget.press('a'));
console.log(JSON.stringify({ entered, left, pressed }))",
        ]
        .concat(),
    );
    assert_eq!(out["entered"]["playing"], json!(["c", "d", "e", "f"]));
    assert_eq!(
        out["entered"]["log"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|v| *v == "hold a")
            .count(),
        1
    );
    assert_eq!(
        out["entered"]["log"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|v| *v == "hold b")
            .count(),
        1
    );
    assert_eq!(
        out["left"],
        json!({"log":["hold c","play b"],"playing":["d","e","f","b"]})
    );
    assert_eq!(
        out["pressed"],
        json!({"log":["hold d","play a"],"playing":["e","f","b","a"]})
    );
}

#[test]
fn a_hover_plays_a_held_sticker_and_leaves_a_playing_one_alone() {
    let out = run_setup_program(
        &HTML,
        BUDGET,
        "",
        &[
            BUDGET_PRELUDE,
            r"['a', 'b', 'c', 'd', 'e'].forEach(item => budget.enter(item));
const held = step(() => budget.hover('a'));
const again = step(() => budget.hover('a'));
const away = step(() => budget.hover('zz'));
console.log(JSON.stringify({ held, again, away }))",
        ]
        .concat(),
    );
    assert_eq!(
        out["held"],
        json!({"log":["hold b","play a"],"playing":["c","d","e","a"]})
    );
    assert_eq!(out["again"]["log"], json!([]));
    assert_eq!(out["away"]["log"], json!([]));
}

#[test]
fn reduced_motion_plays_nothing_and_a_press_plays_once() {
    let out = run_setup_program(
        &HTML,
        BUDGET,
        "",
        &[
            BUDGET_PRELUDE,
            r"reduced = true;
const entered = step(() => ['a', 'b', 'c'].forEach(item => budget.enter(item)));
const hovered = step(() => budget.hover('a'));
const pressed = step(() => budget.press('b'));
const done = step(() => budget.done('b'));
const left = step(() => budget.leave('a'));
console.log(JSON.stringify({ entered, hovered, pressed, done, left }))",
        ]
        .concat(),
    );
    assert_eq!(out["entered"], json!({"log":[],"playing":[]}));
    assert_eq!(out["hovered"], json!({"log":[],"playing":[]}));
    assert_eq!(out["pressed"], json!({"log":["once b"],"playing":["b"]}));
    assert_eq!(out["done"], json!({"log":[],"playing":[]}));
    assert_eq!(out["left"], json!({"log":[],"playing":[]}));
}

fn tag(marker: &str) -> &'static str {
    let at = HTML.find(marker).unwrap();
    let start = HTML[..at].rfind('<').unwrap();
    &HTML[start..=at + HTML[at..].find('>').unwrap()]
}

#[test]
fn a_video_sticker_is_a_muted_loop_with_no_controls() {
    let tag = tag(r#"class="gif-video sticker-video sticker-media""#);
    contains(
        tag,
        &[
            " muted",
            " loop",
            " playsinline",
            r#"preload="metadata""#,
            ":data-src=",
        ],
    );
    assert!(tag.starts_with("<video"));
    assert!(!tag.contains("controls"));
    assert!(!tag.contains(":src="));
    assert!(tag.contains(r#"@error="handleMediaError($event, msg)""#));
}

#[test]
fn the_tgs_element_is_empty_and_reports_a_failed_load() {
    let tag = tag(r#"class="tgs-sticker sticker-media""#);
    let after = after(&HTML, tag);
    assert!(tag.contains(r#"@stickerfail="handleMediaError($event, msg)""#));
    assert!(after.starts_with("</div>"));
}

#[test]
fn the_moving_kinds_are_a_named_button_and_a_picture_has_alt_text() {
    let button = tag(r#"class="sticker-box sticker-play""#);
    let image = tag(r#":alt="t('Sticker')""#);
    assert!(button.starts_with(r#"<button v-else-if="canPlaySticker(msg)" type="button""#));
    assert!(button.contains(r#":aria-label="t('Play sticker')""#));
    assert!(button.contains(r#"@click.stop="pressSticker($event)""#));
    assert!(HTML.contains(".message-bubble .sticker-play:focus-visible {"));
    assert!(image.starts_with("<img"));
}

#[test]
fn the_label_only_stays_as_the_fallback_and_downloads_when_allowed() {
    let branch = cut(
        &HTML,
        r#"<div v-else-if="msg.media?.type === 'sticker' "#,
        "<!-- Documents that are actually images",
    );
    let link = tag(r#"class="sticker-fallback "#);
    assert!(!branch.contains("Animated sticker"));
    assert_eq!(branch.matches("{{ stickerLabel(msg) }}").count(), 2);
    before(branch, "canPlaySticker(msg)", "stickerLabel(msg)");
    assert!(link.starts_with(r#"<a v-else-if="!noDownload && getMediaUrl(msg)""#));
    assert!(link.contains(r#":href="mediaDownloadUrl(getMediaUrl(msg))" download"#));
    assert!(link.contains(r#":aria-label="t('{name}, download', { name: stickerLabel(msg) })""#));
}

#[test]
fn a_lottie_error_event_fails_the_sticker_like_a_failed_load() {
    let body = cut(
        &HTML,
        "const mountTgs = (el) => {",
        "const unmountTgs = (el) => {",
    );
    assert!(body.contains("animationData: sanitizeLottie(JSON.parse(text))"));
    assert!(body.contains("anim.addEventListener('data_failed', fail)"));
    assert!(body.contains("anim.addEventListener('error', () => {"));
}

#[test]
fn reduced_motion_holds_a_video_sticker_in_the_gif_observer() {
    let body = cut(
        &HTML,
        "const setupGifObserver = () => {",
        "}, { threshold: 0.1 })",
    );
    let guard = "if (video.classList.contains('sticker-video') && prefersReducedMotion()) return";
    assert!(body.contains(guard));
    before(body, "video.src = video.dataset.src", guard);
    before(body, guard, "video.play()");
}

#[test]
fn the_player_is_wired_to_every_render_and_the_gallery() {
    assert!(HTML.contains("watch([sortedMessages, mediaRevision, showMediaGallery, "));
    assert!(HTML.contains("nextTick(syncStickers)"));
    assert!(re(r#"anim\.setSubframe\(false\)"#).is_match(&HTML));
    assert!(HTML.contains("anim?.destroy()"));
}
