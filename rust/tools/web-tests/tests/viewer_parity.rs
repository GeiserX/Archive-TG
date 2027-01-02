// SPDX-License-Identifier: GPL-3.0-or-later
use ta_web_tests::*;

const COMMON: &str = r#"
"use strict";
const assert = require('node:assert/strict');
const ref = value => ({ value });
const computed = getter => ({ get value() { return getter(); } });
const watchers = [];
const watch = (source, cb) => watchers.push({ source, cb, last: source() });
const runWatchers = () => {
    for (const w of watchers) {
        const next = w.source();
        if (next !== w.last) { const prev = w.last; w.last = next; w.cb(next, prev); }
    }
};
const ticks = [];
const nextTick = (fn) => { if (fn) ticks.push(fn); return Promise.resolve(); };
const flushTicks = () => { while (ticks.length) ticks.shift()(); };
let now = 100000;
Date.now = () => now;
const timers = [];
const setTimeout = (fn, ms) => { const t = { fn, at: now + ms }; timers.push(t); return t; };
const clearTimeout = (t) => { const i = timers.indexOf(t); if (i >= 0) timers.splice(i, 1); };
const advance = (ms) => {
    now += ms;
    for (const t of [...timers]) if (t.at <= now) { clearTimeout(t); t.fn(); }
};
const mediaListeners = [];
let selection = { isCollapsed: true, toString: () => '', containsNode: () => false };
const window = {
    innerWidth: 1280,
    innerHeight: 800,
    matchMedia(query) {
        const max = Number(/max-width:\s*(\d+)px/.exec(query)[1]);
        return {
            get matches() { return window.innerWidth <= max; },
            addEventListener(type, fn) { mediaListeners.push(fn); },
        };
    },
    getSelection: () => selection,
    listeners: {},
    addEventListener(type, fn) { (window.listeners[type] ||= []).push(fn); },
    dispatch(type) { for (const fn of window.listeners[type] || []) fn(makeEvent(type)); },
};
const docListeners = {};
const makeEvent = (type, extra = {}) => ({
    type,
    defaultPrevented: false,
    stopped: false,
    preventDefault() { this.defaultPrevented = true; },
    stopPropagation() { this.stopped = true; },
    ...extra,
});
let openDialog = null;
const document = {
    addEventListener(type, fn) { (docListeners[type] ||= []).push(fn); },
    removeEventListener(type, fn) { docListeners[type] = (docListeners[type] || []).filter(f => f !== fn); },
    dispatch(type, extra) {
        const event = makeEvent(type, extra);
        for (const fn of [...(docListeners[type] || [])]) fn(event);
        return event;
    },
    createElement: () => ({ click() {}, remove() {} }),
    body: { appendChild() {} },
    querySelector: () => openDialog,
};
"#;
const COVERS: &str = "const infoPanelCoversChat = ";

#[test]
fn info_panel_actions_close_the_overlay_below_desktop_width() {
    let helper = if HTML.contains(COVERS) {
        setup_slice(&HTML, COVERS)
    } else {
        ""
    };
    let functions = [
        "const openSharedMedia = ",
        "const openDeletedOnlyFromInfo = ",
        "const openEditedOnlyFromInfo = ",
    ]
    .map(|name| setup_function(&HTML, name))
    .join("\n");
    run_node(
        &[
            COMMON,
            r"
const showMediaGallery = ref(false);
const mediaGalleryTab = ref(null);
const switchMediaTab = () => {};
let closed = 0;
const closeInfoPanel = () => { closed += 1; };
const openDeletedOnly = () => {};
const openEditedOnly = () => {};
",
            helper,
            "\n",
            &functions,
            r"
const runAll = () => {
    closed = 0;
    showMediaGallery.value = false;
    openSharedMedia('media');
    openDeletedOnlyFromInfo();
    openEditedOnlyFromInfo();
    return closed;
};
window.innerWidth = 820;
assert.equal(runAll(), 3, 'at tablet width the overlay would hide the gallery and the filter chip');
window.innerWidth = 1023;
assert.equal(runAll(), 3);
window.innerWidth = 390;
assert.equal(runAll(), 3);
window.innerWidth = 1024;
assert.equal(runAll(), 0, 'from 1024 px the panel is a column beside the chat');
",
        ]
        .concat(),
        None,
    );
}

#[test]
fn the_tablet_scrim_is_for_touch_only() {
    for query in matches(
        r"@media ([^{]*)\{\s*\.info-panel-scrim \{\s*display: block;",
        &HTML,
    ) {
        assert!(query.contains("(pointer: coarse)"), "{query}");
    }
    assert!(HTML.contains("@media (min-width: 768px) and (max-width: 1023px)"));
    assert_eq!(
        HTML.matches(r#"class="pane-resize-handle hidden lg:block""#)
            .count(),
        2
    );
}

fn lightbox(body: &str) {
    let section = cut(
        &HTML,
        "                const lightboxZoom = ref(1)",
        "                // The caption of the picture's message",
    );
    run_node(
        &[
            COMMON,
            r"
const lightboxFailed = ref('');
const lightboxMedia = ref({ id: 1 });
const isLightboxImage = () => true;
const lightboxImage = ref(null);
const pointer = (extra = {}) => ({
    pointerId: 1, pointerType: 'mouse', button: 0, clientX: 0, clientY: 0,
    currentTarget: { setPointerCapture() {}, releasePointerCapture() {} },
    preventDefault() {},
    ...extra,
});
",
            section,
            "\n",
            body,
        ]
        .concat(),
        None,
    );
}

cases!(
    lightbox,
    a_zoomed_picture_pans_only_to_its_own_edges(
        r"
lightboxImage.value = { offsetWidth: 400, offsetHeight: 300 };
toggleLightboxZoom();
assert.equal(lightboxZoom.value, 2);
onLightboxPointerDown(pointer());
onLightboxPointerMove(pointer({ clientX: 4000, clientY: 2000 }));
assert.equal(lightboxPanX.value, 200, 'half of the 400 px overhang');
assert.equal(lightboxPanY.value, 150);
onLightboxPointerUp(pointer());
lightboxZoomOut();
assert.equal(lightboxZoom.value, 1.5);
assert.equal(lightboxPanX.value, 100, 'zooming out pulls the picture back in');
assert.equal(lightboxPanY.value, 75);
"
    ),
    wheel_zoom_follows_the_distance_scrolled(
        r"
const wheel = (deltaY, deltaMode = 0) => ({ deltaY, deltaMode, preventDefault() {} });
for (let i = 0; i < 8; i += 1) onLightboxWheel(wheel(-4));
assert.ok(lightboxZoom.value > 1 && lightboxZoom.value < 1.2,
    `eight small trackpad steps stay a small zoom, got ${lightboxZoom.value}`);
resetLightboxZoom();
onLightboxWheel(wheel(-100));
assert.ok(lightboxZoom.value > 1.15, 'one mouse-wheel notch still zooms visibly');
resetLightboxZoom();
onLightboxWheel(wheel(-3, 1));
assert.ok(lightboxZoom.value > 1.05, 'a wheel that counts in lines zooms too');
onLightboxWheel(wheel(100000));
assert.equal(lightboxZoom.value, 1, 'never below 100%');
"
    ),
);

#[test]
fn the_template_keeps_tap_zones_off_a_zoomed_picture_and_the_mouse_drag_ours() {
    let image = cut(
        &HTML,
        r#"<img v-if="lightboxMedia && isLightboxImage(lightboxMedia)"#,
        ">",
    );
    contains(
        image,
        &[
            r#"draggable="false""#,
            "@dragstart.prevent",
            r#"ref="lightboxImage""#,
        ],
    );
    let zones = matches(
        r#"(?s)(<div v-if="[^"]*" class="lightbox-tap .*?></div>)"#,
        &HTML,
    );
    assert_eq!(zones.len(), 2);
    for zone in zones {
        contains(
            &zone,
            &[
                r#":class="{ 'is-zoomed': lightboxZoom > 1 }""#,
                r#"@pointerdown="onLightboxPointerDown""#,
                r#"@pointermove="onLightboxPointerMove""#,
                r#"@pointerup="onLightboxPointerUp""#,
                r#"@pointercancel="onLightboxPointerCancel""#,
            ],
        );
    }
    assert!(re(r"\.lightbox-tap\.is-zoomed \{\s*pointer-events: none;").is_match(&HTML));
    assert!(
        cut(
            &HTML,
            "            .lightbox-tap {\n                display: block;",
            "}"
        )
        .contains("touch-action: none;")
    );
}

fn menu(body: &str) {
    let section = cut(
        &HTML,
        "                // ---- Read-only message actions",
        "                // Global audio player (#250)",
    );
    run_node(
        &[
            COMMON,
            r#"
const chatMenuOpen = ref(false);
const mainMenuOpen = ref(false);
const closeMainMenu = () => { mainMenuOpen.value = false; };
const selectedChat = ref({ ref: 'chat-a' });
const messages = ref([]);
const showInfoPanel = ref(false);
const closeInfoPanel = () => { showInfoPanel.value = false; };
const showToast = () => {};
const copyText = () => {};
const copyMessageLink = () => {};
const getMediaUrl = () => null;
const isVideoMedia = () => false;
const t = key => key;
const openMedia = () => {};
const noDownload = ref(false);
const mediaDownloadUrl = url => url;
const jumpToReply = () => {};
const getForwardName = msg => msg.raw_data?.forward_from_name || null;
const hasForwardHeader = msg => Boolean(msg.forward_from_id || getForwardName(msg) || msg.raw_data?.forward_origin);
// The origin chat resolves in the background: until then the action is absent.
let originResolved = true;
const getForwardOriginChat = msg => (msg.raw_data?.forward_origin && originResolved ? { ref: 'origin-chat' } : null);
const openForwardOrigin = () => {};
const toggleMessageVersions = () => {};
const openSenderInfo = () => {};
const openMessageInfo = () => {};
const showPinnedOnly = ref(false);
const jumps = [];
const startViewJump = () => jumps.push('jump');
const closePinnedView = () => { showPinnedOnly.value = false; };
const loadMessagesAroundDate = async (id, date) => { jumps.push([id, date, showPinnedOnly.value]); };
const row = { isConnected: true, focus() {} };
const otherRow = { isConnected: true, focus() {} };
// An element with a tag, attributes and a parent; closest() matches a tag
// name or an [attr="value"] part of a selector list, as the browser does.
const el = (tag, attrs = {}, parent = null) => ({
    tag, attrs, parent,
    closest(selector) {
        const parts = selector.split(',').map(s => s.trim());
        for (let node = this; node; node = node.parent) {
            for (const part of parts) {
                const attr = /^\[([\w-]+)="([^"]*)"\]$/.exec(part);
                if (attr ? node.attrs[attr[1]] === attr[2] : node.tag === part) return node;
            }
        }
        return null;
    },
});
const bubble = el('div', { class: 'message-row' });
const plain = el('span', {}, el('div', { class: 'message-text' }, bubble));
const link = el('span', {}, el('a', { href: 'https://example.com' }, bubble));
const rightClick = (extra = {}) => makeEvent('contextmenu', {
    target: plain, currentTarget: row, clientX: 120, clientY: 700, shiftKey: false, ...extra,
});
const msgA = { id: 1, text: 'Trail log', sender_id: 5, date: '2026-01-02T10:00:00' };
const msgB = { id: 2, text: 'Second', sender_id: 6, date: '2026-01-02T10:01:00' };
"#,
            section,
            "\n",
            body,
        ]
        .concat(),
        None,
    );
}

cases!(
    menu,
    right_click_on_a_link_a_selection_or_with_shift_keeps_the_browser_menu(
        r"
let event = rightClick({ target: link });
openMessageMenu(msgA, event);
assert.equal(event.defaultPrevented, false, 'a link keeps Open in new tab and Copy link address');
assert.equal(messageMenu.value, null);

now += 2000;
selection = { isCollapsed: false, toString: () => 'more notes', containsNode: el => el === row };
event = rightClick();
openMessageMenu(msgA, event);
assert.equal(event.defaultPrevented, false, 'text selected in this message keeps the native Copy');
assert.equal(messageMenu.value, null);

now += 2000;
selection = { isCollapsed: false, toString: () => 'elsewhere', containsNode: el => el === otherRow };
event = rightClick();
openMessageMenu(msgA, event);
assert.equal(event.defaultPrevented, true, 'a selection in another message does not stop this menu');
assert.equal(messageMenu.value.msg, msgA);
closeMessageMenu(false);

now += 2000;
selection = { isCollapsed: true, toString: () => '', containsNode: () => false };
event = rightClick({ shiftKey: true });
openMessageMenu(msgA, event);
assert.equal(event.defaultPrevented, false, 'Shift+right-click is always the browser menu');
assert.equal(messageMenu.value, null);
"
    ),
    a_quick_second_right_click_opens_the_menu_again(
        r"
openMessageMenu(msgA, rightClick());
assert.equal(messageMenu.value.msg, msgA);
closeMessageMenu(false);
now += 150;
const event = rightClick({ currentTarget: otherRow });
openMessageMenu(msgB, event);
assert.equal(event.defaultPrevented, true);
assert.ok(messageMenu.value, 'the long-press guard must not swallow a mouse right-click');
assert.equal(messageMenu.value.msg, msgB);
"
    ),
    forwarded_from_is_offered_only_when_the_origin_chat_can_open(
        r"
const ids = () => messageMenuActions.value.map(a => a.id);
openMessageMenu({ ...msgA, forward_from_id: 7100003, raw_data: { forward_from_name: 'Sender A' } }, rightClick());
assert.ok(!ids().includes('forward'), 'a forward from a user has no origin chat to open');
closeMessageMenu(false);
now += 2000;
openMessageMenu({ ...msgA, raw_data: { forward_origin: { chat_id: 9, message_id: 3 } } }, rightClick());
assert.ok(ids().includes('forward'));
"
    ),
    the_menu_closes_when_the_chat_changes_or_the_window_crosses_the_phone_width(
        r"
openMessageMenu(msgA, rightClick());
assert.ok(messageMenu.value);
selectedChat.value = { ref: 'chat-b' };
runWatchers();
assert.equal(messageMenu.value, null, 'a link copied from it would name the new chat with the old message');

now += 2000;
openMessageMenu(msgA, rightClick());
assert.ok(messageMenu.value);
assert.equal(messageMenu.value.sheet, false);
window.innerWidth = 700;
assert.ok(mediaListeners.length > 0, 'the phone breakpoint is watched');
mediaListeners.forEach(fn => fn({ matches: true }));
assert.equal(messageMenu.value, null, 'a popover never turns into a 60 px sheet');
"
    ),
    the_popover_stays_inside_the_window_by_its_measured_height(
        r"
openMessageMenu(msgA, rightClick({ clientX: 1250, clientY: 760 }));
messageMenuEl.value = { offsetWidth: 260, offsetHeight: 400, querySelector: () => ({ focus() {} }) };
flushTicks();
const style = messageMenuStyle.value;
assert.equal(style.top, `${800 - 400 - 8}px`, 'an eight-item menu ends above the bottom edge');
assert.equal(style.left, `${1280 - 260 - 8}px`);
"
    ),
    lifting_the_finger_after_a_long_press_does_not_run_a_menu_item(
        r"
window.innerWidth = 390;
const press = { pointerType: 'touch', target: plain, currentTarget: row, clientX: 60, clientY: 400 };
startMessageLongPress(msgA, press);
advance(500);
assert.ok(messageMenu.value, 'a 500 ms hold opens the sheet');
assert.equal(messageMenu.value.sheet, true);

// The same press may also fire a contextmenu: no second menu, no native one.
const late = rightClick({ currentTarget: row });
openMessageMenu(msgA, late);
assert.equal(late.defaultPrevented, true);
assert.equal(messageMenu.value.msg, msgA);

document.dispatch('pointerup');
const lift = document.dispatch('click');
assert.equal(lift.defaultPrevented, true, 'the click under the lifted finger is swallowed');
assert.equal(lift.stopped, true);

advance(600);
const tap = document.dispatch('click');
assert.equal(tap.defaultPrevented, false, 'a later, real tap on an item works');
"
    ),
    a_cancelled_long_press_or_one_that_selected_text_leaves_clicks_alone(
        r"
window.innerWidth = 390;
const press = { pointerType: 'touch', target: plain, currentTarget: row, clientX: 60, clientY: 400 };
startMessageLongPress(msgA, press);
advance(500);
assert.ok(messageMenu.value);
document.dispatch('pointercancel');
advance(10);
assert.equal(document.dispatch('click').defaultPrevented, false, 'no click follows a cancel, so none is swallowed');
closeMessageMenu(false);

now += 5000;
startMessageLongPress(msgA, press);
selection = { isCollapsed: false, toString: () => 'Trail', containsNode: el => el === row };
advance(500);
assert.equal(messageMenu.value, null, 'the system selection handles own a press that selected text');
"
    ),
    pictures_players_and_controls_keep_the_browser_menu_and_text_does_not(
        r"
// Each target sits inside the message; only the plain text opens our menu.
const inside = (tag, attrs) => el('span', {}, el(tag, attrs, bubble));
const native = {
    'a link': inside('a', { href: '#' }),
    'a picture (photo, sticker, custom emoji, link preview)': el('img', {}, bubble),
    'a button': inside('button'),
    'a video': el('video', {}, bubble),
    'a voice note': el('audio', {}, bubble),
    'a field': el('input', {}, bubble),
    'a list': el('select', {}, bubble),
    'a text box': el('textarea', {}, bubble),
    'a role=button': inside('div', { role: 'button' }),
};
for (const [name, target] of Object.entries(native)) {
    now += 2000;
    const event = rightClick({ target });
    openMessageMenu(msgA, event);
    assert.equal(event.defaultPrevented, false, `${name} keeps the browser menu`);
    assert.equal(messageMenu.value, null, `${name} opens no message menu`);
}
now += 2000;
const event = rightClick({ target: plain });
openMessageMenu(msgA, event);
assert.equal(event.defaultPrevented, true, 'the message text opens the message menu');
assert.equal(messageMenu.value.msg, msgA);
"
    ),
    a_long_press_on_a_link_or_a_picture_is_left_to_the_system(
        r"
window.innerWidth = 390;
for (const target of [link, el('img', {}, bubble)]) {
    startMessageLongPress(msgA, { pointerType: 'touch', target, currentTarget: row, clientX: 60, clientY: 400 });
    advance(500);
    assert.equal(messageMenu.value, null, 'the system menu of a link or picture owns the press');
}
"
    ),
    a_pending_hold_dies_with_a_chat_switch_or_a_breakpoint_crossing(
        r"
window.innerWidth = 390;
const press = { pointerType: 'touch', target: plain, currentTarget: row, clientX: 60, clientY: 400 };
startMessageLongPress(msgA, press);
advance(200);
selectedChat.value = { ref: 'chat-b' };
runWatchers();
advance(400);
assert.equal(messageMenu.value, null, 'a menu for the old message would copy a link with the new chat');

startMessageLongPress(msgA, press);
advance(200);
window.innerWidth = 820;
mediaListeners.forEach(fn => fn({ matches: false }));
advance(400);
assert.equal(messageMenu.value, null, 'a hold begun on a phone does not open after a rotation');
"
    ),
    the_popover_re_measures_when_an_action_arrives_or_the_window_resizes(
        r"
const menuEl = { offsetWidth: 260, offsetHeight: 360, querySelector: () => ({ focus() {} }) };
messageMenuEl.value = menuEl;
originResolved = false;
const forwarded = { ...msgA, raw_data: { forward_origin: { chat_id: 9, message_id: 3 } } };
openMessageMenu(forwarded, rightClick({ clientX: 200, clientY: 790 }));
flushTicks();
assert.equal(messageMenuStyle.value.top, `${800 - 360 - 8}px`);

// The origin chat resolves: one more row, 40 px taller.
originResolved = true;
menuEl.offsetHeight = 400;
runWatchers();
flushTicks();
assert.equal(messageMenuStyle.value.top, `${800 - 400 - 8}px`, 'the new row stays inside the window');

// A shorter window caps the menu at 70vh: it is measured again.
window.innerHeight = 500;
window.innerWidth = 900;
menuEl.offsetHeight = 350;
window.dispatch('resize');
assert.equal(messageMenuStyle.value.top, `${500 - 350 - 8}px`, 'the whole menu stays in a resized window');
assert.equal(messageMenuStyle.value.left, '200px');
"
    ),
    a_contextmenu_that_follows_a_long_press_moves_nothing(
        r"
// At tablet width the long press opens a popover where the finger was.
window.innerWidth = 900;
startMessageLongPress(msgA, { pointerType: 'touch', target: plain, currentTarget: row, clientX: 60, clientY: 400 });
advance(500);
const first = messageMenu.value;
assert.equal(first.x, 60);
const late = rightClick({ clientX: 300, clientY: 120 });
openMessageMenu(msgA, late);
assert.equal(late.defaultPrevented, true, 'no system menu over ours');
assert.equal(messageMenu.value, first, 'the same press does not open the menu a second time somewhere else');
"
    ),
    a_contextmenu_during_the_hold_wins_over_the_timer(
        r"
// Some browsers fire contextmenu for a touch hold before our 500 ms.
window.innerWidth = 900;
startMessageLongPress(msgA, { pointerType: 'touch', target: plain, currentTarget: row, clientX: 60, clientY: 400 });
advance(300);
openMessageMenu(msgA, rightClick({ clientX: 300, clientY: 120 }));
const opened = messageMenu.value;
assert.equal(opened.x, 300);
advance(300);
assert.equal(messageMenu.value, opened, 'the hold timer does not open a second menu');
"
    ),
    only_the_first_click_after_the_finger_lifts_is_swallowed(
        r"
window.innerWidth = 390;
startMessageLongPress(msgA, { pointerType: 'touch', target: plain, currentTarget: row, clientX: 60, clientY: 400 });
advance(500);
document.dispatch('pointerup');
assert.equal(document.dispatch('click').defaultPrevented, true);
advance(50);
assert.equal(document.dispatch('click').defaultPrevented, false, 'a quick real tap on an item still works');
"
    ),
);

#[test]
fn the_template_lets_the_native_menu_through_and_names_the_full_date() {
    let head = cut(&HTML, r#"<div class="message-menu-head">"#, "</div>");
    assert!(HTML.contains(r#"@contextmenu="openMessageMenu(msg, $event)""#));
    assert!(!HTML.contains(r#"@contextmenu.prevent="openMessageMenu"#));
    assert!(head.contains("formatDateTitle(messageMenu.msg.date)"));
    assert!(HTML.contains(r#"role="menu" :aria-label="t('Message actions')""#));
    assert!(HTML.contains("[() => messageMenu.value, () => closeMessageMenu()]"));
}

#[test]
fn a_right_press_beside_the_popover_reaches_what_lies_under_it() {
    menu(
        r"
openMessageMenu(msgA, rightClick());
const scrim = { style: {} };
letPressThroughMessageMenuScrim(makeEvent('pointerdown', { button: 0, ctrlKey: false, currentTarget: scrim }));
assert.ok(messageMenu.value, 'a plain click is the scrim click, which only closes the menu');
assert.equal(scrim.style.pointerEvents, undefined);

letPressThroughMessageMenuScrim(makeEvent('pointerdown', { button: 2, ctrlKey: false, currentTarget: scrim }));
assert.equal(messageMenu.value, null, 'a right press closes the menu at once');
assert.equal(scrim.style.pointerEvents, 'none', 'so the contextmenu that follows lands on the message under it');

// That contextmenu then opens the other message's menu, or the browser's with Shift.
const next = rightClick({ currentTarget: otherRow });
openMessageMenu(msgB, next);
assert.equal(next.defaultPrevented, true);
assert.equal(messageMenu.value.msg, msgB);

// On a Mac, Control-click is the right press: it reaches the message under the scrim too.
const macScrim = { style: {} };
letPressThroughMessageMenuScrim(makeEvent('pointerdown', { button: 0, ctrlKey: true, currentTarget: macScrim }));
assert.equal(messageMenu.value, null, 'Control-click closes the menu like a right press');
assert.equal(macScrim.style.pointerEvents, 'none', 'and lets its contextmenu reach the message under it');
",
    );
    let scrim = cut(
        &HTML,
        r#"<div v-if="messageMenu" class="message-menu-scrim""#,
        "</div>",
    );
    assert!(scrim.contains(r#"@pointerdown="letPressThroughMessageMenuScrim""#));
    assert!(scrim.contains(r#"@contextmenu.prevent="closeMessageMenu()""#));
}

fn shortcut(body: &str) {
    let section = cut(
        &HTML,
        "                const shortcutIsTyping = ",
        "                window.addEventListener('keydown', handleViewerShortcut)",
    );
    run_node(
        &[
            COMMON,
            r"
const isAuthenticated = ref(true);
const searchInput = ref({ focus() {}, select() {} });
const selectedChat = ref(null);
const filteredChats = ref([{ ref: 'a' }, { ref: 'b' }, { ref: 'c' }]);
const selectChat = chat => { selectedChat.value = chat; };
let searchOpened = 0;
const openChatSearch = () => { searchOpened += 1; };
const lightboxOpen = ref(false);
const messageMenu = ref(null);
const confirmState = ref(null);
const mainMenuOpen = ref(false);
const chatMenuOpen = ref(false);
const showInfoPanel = ref(false);
const showChangesFeed = ref(false);
const field = { closest: sel => (sel.includes('input') ? {} : null) };
const page = { closest: () => null };
const key = (k, extra = {}) => makeEvent('keydown', {
    key: k, ctrlKey: false, metaKey: false, altKey: false, shiftKey: false, target: page, ...extra,
});
",
            setup_slice(&HTML, COVERS),
            "\n",
            section,
            "\n",
            body,
        ]
        .concat(),
        None,
    );
}

cases!(
    shortcut,
    ctrl_f_opens_the_chat_search_only_with_a_chat_open(
        r"
let event = key('f', { ctrlKey: true });
handleViewerShortcut(event);
assert.equal(event.defaultPrevented, false, 'with no chat the browser keeps find in page');

selectedChat.value = { ref: 'b' };
event = key('f', { metaKey: true });
handleViewerShortcut(event);
assert.equal(event.defaultPrevented, true);
assert.equal(searchOpened, 1);

lightboxOpen.value = true;
event = key('f', { ctrlKey: true });
handleViewerShortcut(event);
assert.equal(event.defaultPrevented, false, 'focus must not move behind the lightbox');
assert.equal(searchOpened, 1);

lightboxOpen.value = false;
for (const k of ['k', '/']) {
    event = key(k, { ctrlKey: k === 'k' });
    handleViewerShortcut(event);
    assert.equal(event.defaultPrevented, false, `${k} stays the browser's`);
}
"
    ),
    ctrl_f_stays_the_browsers_while_what_changed_replaces_the_chat(
        r"
selectedChat.value = { ref: 'b' };
showChangesFeed.value = true;
for (const mod of [{ metaKey: true }, { ctrlKey: true }]) {
    const find = key('f', mod);
    handleViewerShortcut(find);
    assert.equal(find.defaultPrevented, false, 'no chat search is on screen, so find in page stays');
}
assert.equal(searchOpened, 0);
showChangesFeed.value = false;
const find = key('f', { ctrlKey: true });
handleViewerShortcut(find);
assert.equal(find.defaultPrevented, true, 'back in the chat, Ctrl+F opens its search');
assert.equal(searchOpened, 1);
"
    ),
    alt_arrows_switch_chats_only_outside_fields_and_overlays(
        r"
selectedChat.value = { ref: 'b' };
let event = key('ArrowDown', { altKey: true, target: field });
handleViewerShortcut(event);
assert.equal(event.defaultPrevented, false, 'Option+Down moves the caret in a field');
assert.equal(selectedChat.value.ref, 'b');

messageMenu.value = { msg: { id: 1 } };
event = key('ArrowDown', { altKey: true });
handleViewerShortcut(event);
assert.equal(selectedChat.value.ref, 'b', 'the chat under an open menu stays');
messageMenu.value = null;

lightboxOpen.value = true;
handleViewerShortcut(key('ArrowUp', { altKey: true }));
assert.equal(selectedChat.value.ref, 'b', 'the chat under the lightbox stays');
lightboxOpen.value = false;

openDialog = {};
handleViewerShortcut(key('ArrowUp', { altKey: true }));
assert.equal(selectedChat.value.ref, 'b', 'a dialog owns the keys');
openDialog = null;

event = key('ArrowDown', { altKey: true });
handleViewerShortcut(event);
assert.equal(selectedChat.value.ref, 'c');
assert.equal(event.defaultPrevented, true);

event = key('ArrowDown', { altKey: true });
handleViewerShortcut(event);
assert.equal(selectedChat.value.ref, 'c', 'the last chat has no next');
assert.equal(event.defaultPrevented, false);
"
    ),
    a_handled_key_modifier_combinations_and_open_menus_leave_the_shortcuts_alone(
        r"
selectedChat.value = { ref: 'b' };
const tryKeys = (label) => {
    const find = key('f', { ctrlKey: true });
    handleViewerShortcut(find);
    const down = key('ArrowDown', { altKey: true });
    handleViewerShortcut(down);
    assert.equal(find.defaultPrevented, false, `${label}: Ctrl+F stays the browser's`);
    assert.equal(down.defaultPrevented, false, `${label}: Alt+Down does nothing`);
    assert.equal(searchOpened, 0, label);
    assert.equal(selectedChat.value.ref, 'b', label);
};
for (const [label, open, close] of [
    ['the main menu', () => { mainMenuOpen.value = true; }, () => { mainMenuOpen.value = false; }],
    ['the chat menu', () => { chatMenuOpen.value = true; }, () => { chatMenuOpen.value = false; }],
    ['a confirmation', () => { confirmState.value = { action: 'Delete' }; }, () => { confirmState.value = null; }],
]) {
    open();
    tryKeys(label);
    close();
}

// Someone else (a field, a dialog) already handled the key.
for (const extra of [{ ctrlKey: true, key: 'f' }, { altKey: true, key: 'ArrowDown' }]) {
    const event = key(extra.key, extra);
    event.defaultPrevented = true;
    handleViewerShortcut(event);
}
assert.equal(searchOpened, 0, 'a handled Ctrl+F is not handled twice');
assert.equal(selectedChat.value.ref, 'b', 'a handled Alt+Down is not handled twice');

for (const extra of [{ ctrlKey: true, altKey: true }, { ctrlKey: true, shiftKey: true }, { metaKey: true, shiftKey: true }]) {
    const event = key('f', extra);
    handleViewerShortcut(event);
    assert.equal(event.defaultPrevented, false, `Ctrl/Cmd+F with ${JSON.stringify(extra)} is another shortcut`);
}
assert.equal(searchOpened, 0);
for (const extra of [{ ctrlKey: true }, { metaKey: true }, { shiftKey: true }]) {
    const event = key('ArrowDown', { altKey: true, ...extra });
    handleViewerShortcut(event);
    assert.equal(event.defaultPrevented, false, `Alt+Down with ${JSON.stringify(extra)} is another shortcut`);
}
assert.equal(selectedChat.value.ref, 'b');
"
    ),
    alt_arrows_need_an_open_chat_in_the_list(
        r"
let event = key('ArrowDown', { altKey: true });
handleViewerShortcut(event);
assert.equal(selectedChat.value, null, 'no chat open: nothing to step from');
assert.equal(event.defaultPrevented, false);

selectedChat.value = { ref: 'z' };
event = key('ArrowDown', { altKey: true });
handleViewerShortcut(event);
assert.equal(selectedChat.value.ref, 'z', 'a chat the filter hides has no neighbours, so the first chat does not open');
assert.equal(event.defaultPrevented, false);
"
    ),
    the_tablet_info_overlay_owns_the_keys_and_the_desktop_column_does_not(
        r"
selectedChat.value = { ref: 'b' };
showInfoPanel.value = true;
for (const width of [900, 390]) {
    window.innerWidth = width;
    const find = key('f', { ctrlKey: true });
    handleViewerShortcut(find);
    assert.equal(find.defaultPrevented, false, `at ${width} px the search would open under the panel`);
    handleViewerShortcut(key('ArrowDown', { altKey: true }));
    assert.equal(selectedChat.value.ref, 'b', `at ${width} px the chat under the panel stays`);
}
window.innerWidth = 1280;
const find = key('f', { ctrlKey: true });
handleViewerShortcut(find);
assert.equal(find.defaultPrevented, true, 'beside the chat the panel covers nothing');
assert.equal(searchOpened, 1);
"
    ),
);

#[test]
fn the_info_panel_moves_its_message_on_plain_arrows_only() {
    let handler = cut(
        &HTML,
        "                const handleInfoPanelKeydown = ",
        "                // Closing hands focus back",
    );
    run_node(
        &[
            COMMON,
            r"
const lightboxOpen = ref(false);
let moved = [];
const moveMessageSelection = (direction) => { moved.push(direction); return true; };
const closeInfoPanel = () => {};
const page = { closest: () => null };
const key = (k, extra = {}) => makeEvent('keydown', {
    key: k, ctrlKey: false, metaKey: false, altKey: false, shiftKey: false, target: page, ...extra,
});
",
            handler,
            r"
let event = key('ArrowDown');
handleInfoPanelKeydown(event);
assert.deepEqual(moved, [1], 'a plain arrow moves the message the panel shows');
assert.equal(event.defaultPrevented, true);

for (const mod of ['altKey', 'ctrlKey', 'metaKey', 'shiftKey']) {
    moved = [];
    event = key('ArrowDown', { [mod]: true });
    handleInfoPanelKeydown(event);
    assert.deepEqual(moved, [], `${mod}+Down is not the panel's`);
    assert.equal(event.defaultPrevented, false, `${mod}+Down reaches the chat shortcut and the browser`);
}
",
        ]
        .concat(),
        None,
    );
}

#[test]
fn archive_history_surfaces_stay_in_the_message_renderer() {
    contains(
        &HTML,
        &[
            "isDeletedFolded(msg)",
            "version_count",
            "messageVersions",
            "reaction",
            "transcript",
            "getMediaUrl(msg)",
        ],
    );
}

#[test]
fn a_pinned_row_leads_to_its_message_in_the_chat() {
    menu(
        r"
const action = () => messageMenuActions.value.find(a => a.id === 'showInChat');
openMessageMenu(msgA, rightClick());
assert.equal(action(), undefined, 'the timeline is already the chat');
closeMessageMenu(false);
now += 2000;
showPinnedOnly.value = true;
openMessageMenu(msgA, rightClick());
assert.ok(action(), 'the pinned list has no way to the message in the chat');
assert.equal(action().label, 'Show in chat');
action().run();
assert.equal(showPinnedOnly.value, false, 'the pinned list stayed open over the chat');
assert.deepEqual(jumps, ['jump', [msgA.id, msgA.date, false]]);
",
    );
    let row = cut(
        &HTML,
        r#"class="message-row flex items-end""#,
        "<!-- The message body: the text, the link card",
    );
    for button in matches(r"(<button[^>]*showPinnedInChat\(msg\)[^>]*>)", row) {
        contains(
            &button,
            &["showPinnedOnly", r#":aria-label="t('Show in chat')""#],
        );
    }
}
