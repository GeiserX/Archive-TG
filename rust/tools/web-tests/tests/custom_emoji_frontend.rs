// SPDX-License-Identifier: GPL-3.0-or-later
use ta_web_tests::*;

const BUILDER: &[&str] = &[
    "const CUSTOM_EMOJI_ID_RE = /^",
    "const escapeEmojiText = (text) =>",
    "const customEmojiHtml = (id, fallbackText, options = {}) =>",
];

const STRIP: &str = r#"const strip = (html) => html.replace(/<[^>]*>/g, '').replace(/&lt;/g, '<').replace(/&gt;/g, '>').replace(/&quot;/g, '"').replace(/&#39;/g, "'").replace(/&amp;/g, '&')
"#;

const FAKE_DOM: &str = r"
const makeBox = () => {
  const set = new Set()
  return { set, classList: { add: (c) => set.add(c), remove: (c) => set.delete(c), contains: (c) => set.has(c) } }
}
const makeEl = (box, classes, tagName = 'SPAN', attrs = {}) => {
  const own = new Set(classes)
  const el = {
    tagName, attrs, dataset: {}, loads: 0, paused: 0, preload: 'none',
    classList: { contains: (c) => own.has(c) },
    closest: (selector) => (selector === '.custom-emoji' ? box : null),
    getAttribute: (name) => (name in attrs ? attrs[name] : null),
    removeAttribute: (name) => { delete attrs[name] },
    load: () => { el.loads += 1 },
    pause: () => { el.paused += 1 },
    play: () => Promise.resolve(),
  }
  Object.defineProperty(el, 'src', { get: () => (attrs.src ? 'http://viewer' + attrs.src : ''), set: (v) => { attrs.src = v } })
  return el
}
const state = (box) => [...box.set].sort().join(' ')
const listeners = []
const document = { addEventListener: (type, fn, capture) => listeners.push([type, capture]) }
";

#[test]
fn each_kind_draws_its_picture_over_the_character() {
    let out = run_setup_program(
        &HTML,
        BUILDER,
        EACH_KIND_DRAWS_ITS_PICTURE_OVER_THE_CHARACTER_SETUP,
        &[
            STRIP,
            r"console.log(JSON.stringify([customEmojiHtml('5000000000000000001', '☀️'), customEmojiHtml('5000000000000000002', '🌞'), customEmojiHtml('5000000000000000003', '⭐')]))",
        ]
        .concat(),
    );
    assert_eq!(out.as_array().unwrap().len(), 3);
    assert_eq!(
        out[0],
        r#"<span class="custom-emoji" data-emoji-id="5000000000000000001"><span class="custom-emoji-text">☀️</span><img class="custom-emoji-picture" src="/media/emoji/5000000000000000001" alt="" aria-hidden="true" draggable="false" decoding="async"></span>"#
    );
    assert!(out[1].as_str().unwrap().contains(r#"<span class="custom-emoji-picture tgs-sticker tgs-emoji" data-src="/media/emoji/5000000000000000002" aria-hidden="true"></span>"#));
    assert!(
        out[1]
            .as_str()
            .unwrap()
            .contains(r#"<span class="custom-emoji-text">🌞</span>"#)
    );
    assert!(out[2].as_str().unwrap().contains(
        r#"class="custom-emoji-picture emoji-video" data-src="/media/emoji/5000000000000000003""#
    ));
    assert!(
        out[2]
            .as_str()
            .unwrap()
            .contains(" muted loop playsinline ")
    );
    assert!(
        !out.as_array()
            .unwrap()
            .iter()
            .map(|s| s.as_str().unwrap())
            .collect::<String>()
            .contains("data-still")
    );
}

#[test]
fn the_character_alone_when_the_picture_cannot_be_drawn() {
    let out = run_setup_program(
        &HTML,
        BUILDER,
        EACH_KIND_DRAWS_ITS_PICTURE_OVER_THE_CHARACTER_SETUP,
        &[STRIP, r"console.log(JSON.stringify([customEmojiHtml('5000000000000000004', '🏔️'), customEmojiHtml('5000000000000000005', '🎨'), customEmojiHtml('5000000000000000099', '🎭'), customEmojiHtml('5e18', '🎭'), customEmojiHtml(5, '🎭')]))"].concat(),
    );
    assert_eq!(out, json!(["🏔️", "🎨", "🎭", "🎭", "🎭"]));
}

#[test]
fn an_id_that_is_not_digits_never_reaches_the_markup() {
    let out = run_setup_program(
        &HTML,
        BUILDER,
        r#"const ref = (value) => ({ value })
const customEmojiInfo = ref({"1\" onmouseover=\"alert(1)": {"kind": "image", "alt": "x", "text_color": false, "ready": true}})
const stickerSupport = {"tgs": true, "webm": true}
"#,
        &[
            STRIP,
            r#"console.log(JSON.stringify(customEmojiHtml("1\" onmouseover=\"alert(1)", '🎭')))"#,
        ]
        .concat(),
    );
    assert_eq!(out, "🎭");
}

#[test]
fn a_kind_this_browser_cannot_play_keeps_the_character() {
    let out = run_setup_program(
        &HTML,
        BUILDER,
        r#"const ref = (value) => ({ value })
const customEmojiInfo = ref({"5000000000000000001": {"kind": "image", "alt": "\u2600\ufe0f", "text_color": false, "ready": true}, "5000000000000000002": {"kind": "tgs", "alt": "\ud83c\udf1e", "text_color": false, "ready": true}, "5000000000000000003": {"kind": "webm", "alt": "\u2b50", "text_color": false, "ready": true}, "5000000000000000004": {"kind": null, "alt": "\ud83c\udfd4\ufe0f", "text_color": false, "ready": false}, "5000000000000000005": {"kind": "image", "alt": "\ud83c\udfa8", "text_color": true, "ready": true}})
const stickerSupport = {"tgs": false, "webm": false}
"#,
        &[
            STRIP,
            r"console.log(JSON.stringify([customEmojiHtml('5000000000000000002', '🌞'), customEmojiHtml('5000000000000000003', '⭐'), customEmojiHtml('5000000000000000001', '☀️').includes('<img')]))",
        ]
        .concat(),
    );
    assert_eq!(out, json!(["🌞", "⭐", true]));
}

#[test]
fn still_marks_the_moving_kinds_for_the_first_frame_only() {
    let out = run_setup_program(
        &HTML,
        BUILDER,
        EACH_KIND_DRAWS_ITS_PICTURE_OVER_THE_CHARACTER_SETUP,
        &[STRIP, r"console.log(JSON.stringify([customEmojiHtml('5000000000000000002', '🌞', { still: true }), customEmojiHtml('5000000000000000003', '⭐', { still: true })]))"].concat(),
    );
    assert_eq!(out.as_array().unwrap().len(), 2);
    assert!(
        out.as_array()
            .unwrap()
            .iter()
            .all(|s| s.as_str().unwrap().contains(r#" data-still="1""#))
    );
}

#[test]
fn the_fallback_is_escaped_and_the_text_is_the_fallback() {
    let out = run_setup_program(
        &HTML,
        BUILDER,
        r#"const ref = (value) => ({ value })
const customEmojiInfo = ref({"5000000000000000001": {"kind": "image", "alt": "<img src=x onerror=\"alert(1)\">&", "text_color": false, "ready": true}})
const stickerSupport = {"tgs": true, "webm": true}
"#,
        &[STRIP, r#"console.log(JSON.stringify([customEmojiHtml('5000000000000000001', "<img src=x onerror=\"alert(1)\">&"), strip(customEmojiHtml('5000000000000000001', "<img src=x onerror=\"alert(1)\">&")), customEmojiHtml('9', "<img src=x onerror=\"alert(1)\">&")]))"#].concat(),
    );
    assert_eq!(out.as_array().unwrap().len(), 3);
    assert!(!out[0].as_str().unwrap().contains("<img src=x"));
    assert!(
        out[0]
            .as_str()
            .unwrap()
            .contains("&lt;img src=x onerror=&quot;alert(1)&quot;&gt;&amp;")
    );
    assert_eq!(out[1], r#"<img src=x onerror="alert(1)">&"#);
    assert_eq!(
        out[2],
        "&lt;img src=x onerror=&quot;alert(1)&quot;&gt;&amp;"
    );
}

#[test]
fn each_id_is_asked_once_and_a_hundred_per_request() {
    let out = run_setup_program(
        &HTML,
        &[
            "const CUSTOM_EMOJI_BATCH = 100",
            "const CUSTOM_EMOJI_ID_RE = /^",
            "const createCustomEmojiBatcher = (",
        ],
        "",
        r"const sent = []
let pending = null
const batcher = createCustomEmojiBatcher({ request: (ids) => sent.push(ids), schedule: (fn) => { pending = fn } })
for (let i = 0; i < 250; i++) batcher.note(String(5000000000000000000n + BigInt(i)))
batcher.note('5000000000000000001'); batcher.note('abc'); batcher.note('12345678901234567890'); batcher.note(7)
const before = sent.length
pending()
batcher.note('5000000000000000001')
batcher.forget('5000000000000000002'); batcher.note('5000000000000000002'); pending()
console.log(JSON.stringify({ before, sizes: sent.map(ids => ids.length), first: sent[0][1], last: sent[3] }))",
    );
    assert_eq!(out["before"], 0);
    assert_eq!(out["sizes"], json!([100, 100, 50, 1]));
    assert_eq!(out["first"], "5000000000000000001");
    assert_eq!(out["last"], json!(["5000000000000000002"]));
}

#[test]
fn the_chip_draws_a_custom_emoji_and_escapes_any_other() {
    let out = run_setup_program(
        &HTML,
        &[
            "const CUSTOM_EMOJI_ID_RE = /^",
            "const escapeEmojiText = (text) =>",
            "const customEmojiHtml = (id, fallbackText, options = {}) =>",
            "const formatReactionEmoji = (emoji) =>",
            "const reactionEmojiHtml = (emoji, options = {}) =>",
        ],
        r#"const ref = (value) => ({ value })
const customEmojiInfo = ref({"5000000000000000001": {"kind": "image", "alt": "\u2600\ufe0f", "text_color": false, "ready": true}})
const stickerSupport = { tgs: true, webm: true }
const noted = []
const noteCustomEmoji = (id) => noted.push(id)
"#,
        r"const chips = [reactionEmojiHtml('custom_5000000000000000001'), reactionEmojiHtml('custom_5000000000000000009'), reactionEmojiHtml('<b>'), reactionEmojiHtml(null)]
const labels = [formatReactionEmoji('custom_5000000000000000001'), formatReactionEmoji('custom_5000000000000000009'), formatReactionEmoji('🔥')]
console.log(JSON.stringify({ chips, labels, noted }))",
    );
    assert!(
        out["chips"][0].as_str().unwrap().contains(
            r#"<span class="custom-emoji-text">☀️</span><img class="custom-emoji-picture""#
        )
    );
    assert_eq!(
        json!(out["chips"].as_array().unwrap()[1..]),
        json!(["🎭", "&lt;b&gt;", "👍"])
    );
    assert_eq!(out["labels"], json!(["☀️", "🎭", "🔥"]));
    assert_eq!(
        out["noted"],
        json!(["5000000000000000001", "5000000000000000009"])
    );
}

#[test]
fn twenty_emoji_play_three_and_leave_the_stickers_their_four() {
    let out = run_setup_program(
        &HTML,
        &[
            "const STICKER_MAX_PLAYING = 4",
            "const EMOJI_MAX_PLAYING = 3",
            "const createStickerBudget = (",
            "const isMovingEmoji = (el) =>",
            "const budgetFor = (el) =>",
        ],
        r"const el = (kind, n) => ({ n, kind, classList: { contains: (c) => (kind === 'emoji' ? c === 'tgs-emoji' : kind === 'video' ? c === 'emoji-video' : c === 'tgs-sticker') } })
const playing = new Set()
const tgsState = {}
",
        r"const play = (item) => playing.add(item)
const hold = (item) => playing.delete(item)
tgsState.budget = createStickerBudget({ max: STICKER_MAX_PLAYING, reducedMotion: () => false, play, hold })
tgsState.emojiBudget = createStickerBudget({ max: EMOJI_MAX_PLAYING, reducedMotion: () => false, play, hold })
const stickers = [0, 1, 2, 3].map(n => el('sticker', n))
const emoji = [...Array(20).keys()].map(n => el(n % 2 ? 'video' : 'emoji', n))
stickers.forEach(s => budgetFor(s).enter(s))
emoji.forEach(e => budgetFor(e).enter(e))
const kinds = [...playing].map(p => p.kind)
emoji.slice(17).forEach(e => budgetFor(e).leave(e))
console.log(JSON.stringify({
  stickers: kinds.filter(k => k === 'sticker').length,
  emoji: kinds.filter(k => k !== 'sticker').length,
  newest: tgsState.emojiBudget.playing().map(p => p.n),
  after: tgsState.emojiBudget.playing().map(p => p.n).sort((a, b) => a - b),
  stickersAfter: tgsState.budget.playing().length,
}))",
    );
    assert_eq!(out["stickers"], 4);
    assert_eq!(out["emoji"], 3);
    assert_eq!(out["after"], json!([14, 15, 16]));
    assert_eq!(out["stickersAfter"], 4);
}

#[test]
fn a_known_id_is_drawn_and_an_unknown_keeps_its_character() {
    let out = run_setup_program(
        &HTML,
        BUILDER,
        &[A_KNOWN_ID_IS_DRAWN_AND_AN_UNKNOWN_KEEPS_ITS_CHARACTER_SETUP_SETUP, &renderer_bundle(&HTML)].concat(),
        &[STRIP, r"const R = (text, ents) => renderMessageHtml({ text, raw_data: { entities: ents } })
const drawn = R('Look 🌞 up', [{ type: 'bold', offset: 0, length: 4 }, { type: 'custom_emoji', offset: 5, length: 2, document_id: '5000000000000000002' }])
const pending = R('Look 🌙 up', [{ type: 'custom_emoji', offset: 5, length: 2, document_id: '5000000000000000003' }])
const unknown = R('Look ⭐ up', [{ type: 'custom_emoji', offset: 5, length: 1, document_id: '5000000000000000009' }])
const rounded = R('Look 🌞 up', [{ type: 'custom_emoji', offset: 5, length: 2, document_id: 5000000000000000002 }])
console.log(JSON.stringify({ drawn, pending, unknown, rounded, text: strip(drawn), noted }))"].concat(),
    );
    assert!(out["drawn"].as_str().unwrap().starts_with(
        r#"<strong>Look</strong> <span class="custom-emoji" data-emoji-id="5000000000000000002">"#
    ));
    assert!(out["drawn"].as_str().unwrap().contains(r#"<span class="custom-emoji-text">🌞</span><span class="custom-emoji-picture tgs-sticker tgs-emoji""#));
    assert!(out["drawn"].as_str().unwrap().ends_with("</span> up"));
    assert_eq!(out["pending"], "Look 🌙 up");
    assert_eq!(out["unknown"], "Look ⭐ up");
    assert_eq!(out["rounded"], "Look 🌞 up");
    assert_eq!(out["text"], "Look 🌞 up");
    assert!(!out["drawn"].as_str().unwrap().contains("data-still"));
    assert_eq!(
        json!(out["noted"].as_array().unwrap()[..3]),
        json!([
            "5000000000000000002",
            "5000000000000000003",
            "5000000000000000009"
        ])
    );
}

#[test]
fn still_reaches_the_custom_emoji_of_a_text() {
    let out = run_setup_program(
        &HTML,
        BUILDER,
        &[A_KNOWN_ID_IS_DRAWN_AND_AN_UNKNOWN_KEEPS_ITS_CHARACTER_SETUP_SETUP, &renderer_bundle(&HTML)].concat(),
        &[STRIP, r"const ents = [{ type: 'custom_emoji', offset: 5, length: 2, document_id: '5000000000000000002' }]
console.log(JSON.stringify(renderEntityHtml('Look 🌞 up', ents, { still: true })))"].concat(),
    );
    assert!(out.as_str().unwrap().contains(r#"class="custom-emoji-picture tgs-sticker tgs-emoji" data-src="/media/emoji/5000000000000000002" data-still="1""#));
}

#[test]
fn load_shows_the_picture_and_a_failure_keeps_the_character_for_good() {
    let out = run_setup_program(
        &HTML,
        &[
            "const markCustomEmoji = (el, ready) =>",
            "const unmarkCustomEmoji = (el) =>",
            "const onCustomEmojiEvent = (event) =>",
        ],
        FAKE_DOM,
        r"const fire = (el, type) => onCustomEmojiEvent({ target: el, type })
const out = {}
let box = makeBox(); let img = makeEl(box, ['custom-emoji-picture'], 'IMG', { src: '/media/emoji/1' })
fire(img, 'load'); out.load = state(box)
fire(img, 'error'); out.error = state(box)
fire(img, 'load'); out.loadAfterError = state(box)
box = makeBox(); let video = makeEl(box, ['custom-emoji-picture', 'emoji-video'], 'VIDEO', { src: '/media/emoji/2' })
fire(video, 'loadeddata'); out.loadeddata = state(box)
unmarkCustomEmoji(video); out.unmarked = state(box)
box = makeBox(); let tgs = makeEl(box, ['custom-emoji-picture', 'tgs-emoji'])
fire(tgs, 'load'); fire(tgs, 'stickerfail'); out.stickerfail = state(box)
box = makeBox(); video = makeEl(box, ['custom-emoji-picture', 'emoji-video'], 'VIDEO')
fire(video, 'error'); out.freed = state(box)
box = makeBox(); const other = makeEl(box, ['message-photo'], 'IMG', { src: '/x' })
fire(other, 'load'); fire(other, 'error'); out.other = state(box)
fire(makeEl(null, ['custom-emoji-picture'], 'IMG'), 'load')
console.log(JSON.stringify({ out, listeners }))",
    );
    assert_eq!(
        out["out"],
        json!({"load":"is-ready","error":"is-failed","loadAfterError":"is-failed","loadeddata":"is-ready","unmarked":"","stickerfail":"is-failed","freed":"","other":""})
    );
    assert_eq!(
        out["listeners"],
        json!([
            ["load", true],
            ["loadeddata", true],
            ["error", true],
            ["stickerfail", true]
        ])
    );
}

#[test]
fn a_tgs_emoji_shows_on_its_first_frame_and_its_character_comes_back_when_freed() {
    let out = run_setup_program(
        &HTML,
        &[
            "const markCustomEmoji = (el, ready) =>",
            "const unmarkCustomEmoji = (el) =>",
            "const onCustomEmojiEvent = (event) =>",
            "const tgsPlayer = (el) =>",
            "const applyTgsWant = (player) =>",
            "const mountTgs = (el) =>",
            "const unmountTgs = (el) =>",
        ],
        &[
            FAKE_DOM,
            r"
const tgsState = { players: new Map() }
const anims = []
let loadedAtOnce = true
const loadLottie = async () => ({
  loadAnimation: () => {
    const handlers = {}
    const anim = {
      isLoaded: loadedAtOnce, destroyed: false, handlers,
      addEventListener: (type, fn) => { (handlers[type] ||= []).push(fn) },
      setSubframe() {}, pause() {}, play() {}, setLoop() {}, goToAndPlay() {},
      destroy() { anim.destroyed = true },
    }
    anims.push(anim)
    return anim
  },
})
const fetchTgsText = async () => '{}'
const sanitizeLottie = (data) => data
const budgetFor = () => null
class CustomEvent { constructor(type) { this.type = type } }
const settle = () => new Promise((resolve) => setTimeout(resolve, 5))
",
        ]
        .concat(),
        r"(async () => {
  const out = {}
  const box = makeBox(); const emoji = makeEl(box, ['tgs-sticker', 'tgs-emoji', 'custom-emoji-picture'])
  mountTgs(emoji); await settle(); out.atOnce = state(box)
  unmountTgs(emoji); out.freed = state(box); out.destroyed = anims[0].destroyed
  loadedAtOnce = false
  mountTgs(emoji); await settle(); out.beforeFrame = state(box)
  anims[1].handlers.DOMLoaded.forEach((fn) => fn()); out.afterFrame = state(box)
  const stickerBox = makeBox(); const sticker = makeEl(stickerBox, ['tgs-sticker'])
  loadedAtOnce = true; mountTgs(sticker); await settle()
  out.sticker = state(stickerBox); out.stickerHooks = Object.keys(anims[2].handlers).sort()
  unmountTgs(sticker); out.stickerFreed = state(stickerBox)
  console.log(JSON.stringify(out))
})()",
    );
    assert_eq!(out["atOnce"], "is-ready");
    assert_eq!(out["freed"], "");
    assert_eq!(out["destroyed"], true);
    assert_eq!(out["beforeFrame"], "");
    assert_eq!(out["afterFrame"], "is-ready");
    assert_eq!(out["sticker"], "");
    assert!(
        !out["stickerHooks"]
            .as_array()
            .unwrap()
            .contains(&json!("DOMLoaded"))
    );
    assert_eq!(out["stickerFreed"], "");
}

#[test]
fn a_video_emoji_gives_its_file_back_off_screen_and_loads_it_again() {
    let out = run_setup_program(
        &HTML,
        &[
            "const markCustomEmoji = (el, ready) =>",
            "const unmarkCustomEmoji = (el) =>",
            "const onCustomEmojiEvent = (event) =>",
            "const mountMoving = (el) =>",
            "const unmountMoving = (el) =>",
        ],
        &[
            FAKE_DOM,
            "const mountTgs = () => {}\nconst unmountTgs = () => {}\n",
        ]
        .concat(),
        r"const fire = (el, type) => onCustomEmojiEvent({ target: el, type })
const out = {}
const box = makeBox(); const video = makeEl(box, ['custom-emoji-picture', 'emoji-video'], 'VIDEO')
video.dataset.src = '/media/emoji/3'
mountMoving(video); out.mounted = [video.getAttribute('src'), video.preload]
fire(video, 'loadeddata'); out.drawn = state(box)
unmountMoving(video); out.freed = [video.getAttribute('src'), video.loads, video.paused, state(box)]
fire(video, 'error'); out.afterError = state(box)
unmountMoving(video); out.loadsAgain = video.loads
mountMoving(video); fire(video, 'loadeddata'); out.back = [video.getAttribute('src'), state(box)]
console.log(JSON.stringify(out))",
    );
    assert_eq!(out["mounted"], json!(["/media/emoji/3", "auto"]));
    assert_eq!(out["drawn"], "is-ready");
    assert_eq!(out["freed"], json!([null, 1, 1, ""]));
    assert_eq!(out["afterError"], "");
    assert_eq!(out["loadsAgain"], 1);
    assert_eq!(out["back"], json!(["/media/emoji/3", "is-ready"]));
}

#[test]
fn ids_of_a_failed_request_are_asked_again_on_the_next_chat() {
    let out = run_setup_program(
        &HTML,
        &[
            "const customEmojiInfo = ref({})",
            "const CUSTOM_EMOJI_BATCH = 100",
            "const CUSTOM_EMOJI_ID_RE = /^",
            "const createCustomEmojiBatcher = (",
            "const failedCustomEmoji = new Set()",
            "const requestCustomEmoji = async (ids) =>",
            "const customEmojiBatcher = createCustomEmojiBatcher(",
            "const noteCustomEmoji = (id) =>",
            "const forgetUnreadyCustomEmoji = () =>",
        ],
        r"const ref = (value) => ({ value })
const sent = []
const answers = [{ ok: false, status: 503 }, 'throw', { ok: true, json: async () => ({ '5000000000000000001': { kind: 'image', alt: 'x', text_color: false, ready: true } }) }]
const fetch = async (url) => {
  sent.push(url.split('ids=')[1])
  const answer = answers.shift()
  if (answer === 'throw') throw new TypeError('network')
  return answer
}
",
        r"const settle = () => new Promise((resolve) => setTimeout(resolve, 5))
;(async () => {
  const id = '5000000000000000001'
  noteCustomEmoji(id); await settle()
  noteCustomEmoji(id); await settle()
  const sameChat = sent.length
  forgetUnreadyCustomEmoji(); noteCustomEmoji(id); await settle()
  forgetUnreadyCustomEmoji(); noteCustomEmoji(id); await settle()
  forgetUnreadyCustomEmoji(); noteCustomEmoji(id); await settle()
  console.log(JSON.stringify({ sent, sameChat, info: customEmojiInfo.value }))
})()",
    );
    assert_eq!(out["sameChat"], 1);
    assert_eq!(
        out["sent"],
        json!([
            "5000000000000000001",
            "5000000000000000001",
            "5000000000000000001"
        ])
    );
    assert_eq!(out["info"]["5000000000000000001"]["ready"], true);
}

#[test]
fn emoji_outside_the_list_load_on_their_own_observer() {
    let out = run_setup_program(
        &HTML,
        &["const forgetTgs = (el) =>", "const syncStickers = () =>"],
        r"
const ref = (value) => ({ value })
const observers = []
class IntersectionObserver {
  constructor(callback, options) { this.options = options; this.seen = []; observers.push(this) }
  observe(el) { this.seen.push(el.n) }
  unobserve() {}
  disconnect() {}
}
const list = { contains: (el) => el.inList }
const messagesContainer = ref(list)
const tgsState = { players: new Map(), observed: new Set(), load: null, view: null }
const createStickerBudget = () => ({ leave() {} })
const STICKER_MAX_PLAYING = 4, EMOJI_MAX_PLAYING = 3
const prefersReducedMotion = () => false
const playTgs = () => {}, holdTgs = () => {}, playEmoji = () => {}, holdEmoji = () => {}
const mountMoving = () => {}, unmountMoving = () => {}, budgetFor = () => null
let gifObserver = { observe() {} }
const setupGifObserver = () => {}
const el = (n, inList, still) => ({ n, inList, isConnected: true, dataset: still ? { still: '1' } : {}, tagName: 'SPAN' })
const els = [el('playing', true, false), el('faded', true, true), el('history', false, true)]
const document = { querySelectorAll: (selector) => (selector === '.tgs-sticker, .emoji-video' ? els : []) }
",
        r"syncStickers(); syncStickers()
console.log(JSON.stringify(observers.map((o) => ({ root: o.options.root === list ? 'list' : o.options.root, threshold: o.options.threshold || null, seen: o.seen }))))",
    );
    assert_eq!(
        out,
        json!([{"root":"list","threshold":null,"seen":["playing","faded"]},{"root":null,"threshold":null,"seen":["history"]},{"root":"list","threshold":0.1,"seen":["playing"]}])
    );
}

#[test]
fn the_templates_draw_the_chips_through_the_builder() {
    assert!(HTML.contains(
        r#"<span class="reaction-emoji" v-html="reactionEmojiHtml(reaction.emoji)"></span>"#
    ));
    assert_eq!(
        HTML.matches("reactionEmojiHtml(removed.emoji, { still: true })")
            .count(),
        1
    );
    assert_eq!(
        HTML.matches("reactionEmojiHtml(card.emoji, { still: true })")
            .count(),
        1
    );
    assert!(!HTML.contains("{{ formatReactionEmoji("));
}

#[test]
fn the_sticker_sync_observes_moving_emoji_and_skips_still_ones_in_the_budget() {
    let sync = setup_slice(&HTML, "const syncStickers = () =>");
    assert!(sync.contains("document.querySelectorAll('.tgs-sticker, .emoji-video')"));
    assert!(sync.contains("if (!el.dataset.still) tgsState.view.observe(el)"));
    assert!(sync.contains("max: EMOJI_MAX_PLAYING"));
    assert!(re(r#"watch\(\[sortedMessages, mediaRevision, showMediaGallery, customEmojiInfo, openRemovedReactions, showChangesFeed, changeCards\]"#).is_match(&HTML));
}

#[test]
fn the_css_hides_the_picture_until_ready_and_drops_it_on_failure() {
    let rule = cut(
        &HTML,
        ".message-bubble .custom-emoji > .custom-emoji-picture {",
        "}",
    );
    assert!(rule.contains("opacity: 0;"));
    assert!(
        HTML.contains(".custom-emoji.is-ready > .custom-emoji-text {\n            opacity: 0;")
    );
    assert!(
        HTML.contains(".custom-emoji.is-ready > .custom-emoji-picture {\n            opacity: 1;")
    );
    assert!(
        HTML.contains(
            ".custom-emoji.is-failed > .custom-emoji-picture {\n            display: none;"
        )
    );
}

#[test]
fn the_history_draws_moving_emoji_on_their_first_frame_and_syncs() {
    assert!(HTML.contains("return renderEntityHtml(slice, local, { still: true })"));
    assert!(HTML.contains("watch(versionEntries, () => nextTick(syncStickers))"));
    before(
        &HTML,
        "const versionEntries = computed(",
        "watch(versionEntries,",
    );
}

const EACH_KIND_DRAWS_ITS_PICTURE_OVER_THE_CHARACTER_SETUP: &str = r#"const ref = (value) => ({ value })
const customEmojiInfo = ref({"5000000000000000001": {"kind": "image", "alt": "\u2600\ufe0f", "text_color": false, "ready": true}, "5000000000000000002": {"kind": "tgs", "alt": "\ud83c\udf1e", "text_color": false, "ready": true}, "5000000000000000003": {"kind": "webm", "alt": "\u2b50", "text_color": false, "ready": true}, "5000000000000000004": {"kind": null, "alt": "\ud83c\udfd4\ufe0f", "text_color": false, "ready": false}, "5000000000000000005": {"kind": "image", "alt": "\ud83c\udfa8", "text_color": true, "ready": true}})
const stickerSupport = {"tgs": true, "webm": true}
"#;

const A_KNOWN_ID_IS_DRAWN_AND_AN_UNKNOWN_KEEPS_ITS_CHARACTER_SETUP_SETUP: &str = r#"const ref = (value) => ({ value })
const customEmojiInfo = ref({"5000000000000000002": {"kind": "tgs", "alt": "\ud83c\udf1e", "text_color": false, "ready": true}, "5000000000000000003": {"kind": null, "alt": "\ud83c\udf19", "text_color": false, "ready": false}})
const stickerSupport = { tgs: true, webm: true }
const noted = []
const noteCustomEmoji = (id) => noted.push(id)
"#;
