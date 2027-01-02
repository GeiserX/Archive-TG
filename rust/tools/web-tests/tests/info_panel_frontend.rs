// SPDX-License-Identifier: GPL-3.0-or-later
use ta_web_tests::*;

fn panel(body: &str, file: bool) {
    run_node(
        &[
            PANEL_PRELUDE,
            &search_predicates(&HTML),
            &panel_block(&HTML, &json!({"file":file,"path":false})),
            extract_const_arrow_function(&HTML, "isVideoMedia", false),
            body,
        ]
        .join("\n"),
        None,
    );
}

#[test]
fn labels_read_like_the_apps() {
    panel(
        r"
assert.equal(getChatTypeLabel({ type: 'private' }), 'private chat');
assert.equal(getChatTypeLabel({ type: 'private', deleted: true }), 'deleted account');
assert.equal(getChatTypeLabel({ type: 'group' }), 'private group');
assert.equal(getChatTypeLabel({ type: 'group', username: 'g', is_forum: 1 }), 'public group with topics');
assert.equal(getChatTypeLabel({ type: 'channel', username: 'c' }), 'public channel');
assert.equal(getChatTypeLabel({ type: 'channel' }), 'private channel');
assert.equal(getChatTypeLabel({ type: 'supergroup', username: 's' }), 'public group', 'an imported supergroup is a group');
assert.equal(getChatTypeLabel(null), '');
assert.equal(chatStatusLine({ type: 'group', participants_count: 1234 }), '1,234 members');
assert.equal(chatStatusLine({ type: 'group', participants_count: 1 }), '1 member');
assert.equal(chatStatusLine({ type: 'channel', participants_count: 20000 }), '20,000 subscribers');
assert.equal(chatStatusLine({ type: 'channel', participants_count: null }), 'private channel');
assert.equal(chatStatusLine({ type: 'private', username: 'x' }), 'private chat');
selectedChat.value = { type: 'private' }; assert.equal(infoPanelTitle.value, 'User info');
selectedChat.value = { type: 'group' }; assert.equal(infoPanelTitle.value, 'Group info');
selectedChat.value = { type: 'supergroup' }; assert.equal(infoPanelTitle.value, 'Group info');
selectedChat.value = { type: 'channel' }; assert.equal(infoPanelTitle.value, 'Channel info');
selectedChat.value = { type: 'weird' }; assert.equal(infoPanelTitle.value, 'Chat info');
assert.equal(mediaSummaryLine({ mime_type: 'image/jpeg', file_size: 10, width: 4, height: 3 }), 'image/jpeg · 10 B · 4 × 3');
assert.equal(mediaSummaryLine({ type: 'photo' }), 'Photo', 'the type in words');
assert.equal(mediaSummaryLine({ type: 'video', file_size: 0 }), 'Video · 0 B');
assert.equal(mediaSummaryLine({ type: 'video', duration: 754, file_size: 9 }), 'Video · 12:34 · 9 B', 'duration leads, as the apps show it');
assert.equal(mediaSummaryLine({ type: 'document', mime_type: 'application/pdf', file_size: 9 }), 'application/pdf · 9 B', 'the MIME type for a document only');

// Long descriptions fold; the fold resets with the chat.
selectedChat.value = { ref: 'a', type: 'group', description: 'short' };
assert.equal(descriptionIsLong.value, false);
selectedChat.value = { ref: 'a', type: 'group', description: 'x'.repeat(241) };
assert.equal(descriptionIsLong.value, true);
selectedChat.value = { ref: 'a', type: 'group', description: 'a\nb\nc\nd\ne' };
assert.equal(descriptionIsLong.value, true);
descriptionExpanded.value = true;
watchers[0].fn();
assert.equal(descriptionExpanded.value, false);

showInfoPanel.value = true;
openSharedMedia('files');
assert.equal(mediaGalleryTab.value, 'files');
assert.equal(showMediaGallery.value, true);
assert.deepEqual(tabSwitches, [], 'opening the gallery lets its watcher load the tab');
assert.equal(showInfoPanel.value, true, 'on a desktop the panel stays beside the gallery');
openSharedMedia('voice');
assert.deepEqual(tabSwitches, ['voice'], 'an already-open gallery loads the tab itself');
window.innerWidth = 375;
openSharedMedia('photos');
assert.equal(showInfoPanel.value, false, 'on a phone the panel makes way for the gallery');
window.innerWidth = 1400;

const pic = { id: 4, media: { url: '/media/c1/4_photo' } };
assert.equal(previewSrc(pic), '/media/thumb/320/c1/4_photo', 'the thumbnail lane first');
markPreviewFailed(4);
assert.equal(previewSrc(pic), '/media/c1/4_photo', 'then the original');
assert.equal(previewHidden(4), false);
markPreviewFailed(4);
assert.equal(previewHidden(4), true, 'then the icon');
assert.equal(previewHidden(5), false, 'one file at a time');
userRole.value = 'viewer'; assert.equal(showArchivePath.value, false, 'the disk path belongs to the operator');
userRole.value = 'master'; assert.equal(showArchivePath.value, true);
",
        false,
    );
}

#[test]
fn selection_needs_the_panel_and_ignores_the_rows_own_controls() {
    panel(
        r"
const msg = { id: 7, chat_id: -100123 };
selectMessage(msg, noEvent);
assert.equal(selectedMessage.value, null, 'closed panel: a click selects nothing');
assert.equal(isSelectedMessage(msg), false);

toggleInfoPanel();
assert.equal(showInfoPanel.value, true);
assert.equal(listeners.keydown.length, 1, 'the panel listens for keys while open');
selectMessage(msg, { target: { closest: sel => sel.includes('button') ? {} : null } });
assert.equal(selectedMessage.value, null, 'a click on a control inside the row is not a selection');
window.getSelection = () => ({ toString: () => 'some copied words' });
selectMessage(msg, noEvent);
assert.equal(selectedMessage.value, null, 'the click that ends a text selection is not a choice');
window.getSelection = () => ({ toString: () => '' });
selectMessage(msg, noEvent);
assert.equal(selectedMessage.value, msg);
assert.equal(isSelectedMessage({ id: 7, chat_id: -100123 }), true);
assert.equal(isSelectedMessage({ id: 7, chat_id: -100999 }), false, 'same id in another chat is another message');

// The panel reads the live row with that id once the list is refreshed.
messages.value = [{ id: 7, chat_id: -100123, edit_date: '2026-09-07 10:00:00' }];
assert.equal(infoPanelMessage.value.edit_date, '2026-09-07 10:00:00');
messages.value = [];
assert.equal(infoPanelMessage.value, msg, 'no live row: the clicked object still describes the message');

toggleInfoPanel();
assert.equal(showInfoPanel.value, false);
assert.equal(selectedMessage.value, null, 'closing the panel drops the selection');
assert.equal(listeners.keydown.length, 0, 'and its key listener');
assert.equal(isSelectedMessage(msg), false);
",
        false,
    );
}

#[test]
fn arrow_keys_walk_the_rendered_rows_and_escape_closes() {
    panel(
        r"
// DOM order is newest first (flex-col-reverse), so ids 30, 20, 10 read bottom to top.
messagesContainer.value = rowsIn([30, 20, 10]);
messages.value = [{ id: 30 }, { id: 20 }, { id: 10 }];
toggleInfoPanel();
const press = (key, extra = {}) => { const e = { key, target: { closest: () => null }, prevented: false, preventDefault() { this.prevented = true; }, ...extra }; listeners.keydown[0](e); return e; };

assert.equal(press('ArrowUp').prevented, true);
assert.equal(selectedMessage.value.id, 10, 'nothing selected: Up starts from the top row');
assert.equal(press('ArrowUp').prevented, false, 'no row above the top: the key is left alone');
assert.equal(selectedMessage.value.id, 10);
press('ArrowDown');
assert.equal(selectedMessage.value.id, 20);
press('ArrowDown');
assert.equal(selectedMessage.value.id, 30);
assert.equal(press('ArrowDown').prevented, false);
assert.deepEqual(scrolled, [10, 20, 30]);

press('ArrowUp', { target: { closest: () => ({}) } });
assert.equal(selectedMessage.value.id, 30, 'keys typed into a field are not navigation');

dialogOpen = true;
press('Escape');
assert.equal(showInfoPanel.value, true, 'a dialog on top owns Escape');
dialogOpen = false;
lightboxOpen.value = true;
press('Escape');
assert.equal(showInfoPanel.value, true, 'so does the lightbox, which is not a dialog');
lightboxOpen.value = false;
assert.equal(press('Escape').prevented, true);
assert.equal(showInfoPanel.value, false);

selectedMessage.value = null; showInfoPanel.value = true;
messagesContainer.value = null;
assert.equal(moveMessageSelection(1), false, 'no pane, no move');
",
        false,
    );
}

#[test]
fn closing_returns_focus_to_what_opened_the_panel() {
    panel(
        r#"
const focused = [];
const toggle = { focus() { focused.push('toggle'); } };
infoPanelToggleBtn.value = toggle;
const title = { isConnected: true, focus() { focused.push('title'); } };
const time = { isConnected: true, focus() { focused.push('time'); } };

openInfoPanel({ currentTarget: title });
assert.equal(showInfoPanel.value, true);
openInfoPanel({ currentTarget: toggle });
closeInfoPanel();
assert.deepEqual(focused, ['title'], 'the name opened it, and a second open while open is not an opener');

toggleInfoPanel();
toggleInfoPanel();
assert.deepEqual(focused, ['title', 'toggle'], 'the "i" button gets focus back as before');

openInfoPanel({ currentTarget: title });
title.isConnected = false;
closeInfoPanel();
assert.deepEqual(focused, ['title', 'toggle', 'toggle'], 'a name gone from the page gives way to the toggle');
title.isConnected = true;

openMessageInfo({ id: 3 }, { currentTarget: time });
closeInfoPanel();
assert.deepEqual(focused.slice(3), ['time'], "a message's time that opened the panel gets focus back");

openMessageInfo({ id: 3 });
closeInfoPanel();
assert.deepEqual(focused.slice(4), ['toggle'], 'without an event the toggle gets it');

openInfoPanel({ currentTarget: title });
toggleInfoPanel();
assert.equal(showInfoPanel.value, false);
assert.deepEqual(focused.slice(5), ['toggle'], 'closing with the "i" button keeps focus on it, whoever opened the panel');
"#,
        false,
    );
}

#[test]
fn the_name_brings_the_chat_forward_in_an_open_panel() {
    panel(
        r"
const focused = [];
infoPanelCloseBtn.value = { focus() { focused.push('close'); } };
const scrolls = [];
infoPanelScroller.value = { scrollTo(options) { scrolls.push(options); } };
const title = { isConnected: true, focus() { focused.push('title'); } };

openChatInfo({ currentTarget: title });
assert.equal(showInfoPanel.value, true, 'a closed panel opens');
assert.deepEqual(focused, ['close']);
assert.deepEqual(scrolls, [], 'a panel that just opened is at its top already');

const msg = { id: 7 };
openMessageInfo(msg);
openChatInfo({ currentTarget: title });
assert.equal(showInfoPanel.value, true, 'the name never closes the panel');
assert.deepEqual(scrolls, [{ top: 0 }], 'the panel scrolls up to the chat');
assert.deepEqual(focused, ['close', 'close'], 'focus moves into the panel');
assert.equal(selectedMessage.value, msg, 'the selected message stays selected');

closeInfoPanel();
assert.equal(focused.at(-1), 'title', 'the name that first opened the panel gets focus back');
",
        false,
    );
}

#[test]
fn files_come_from_the_album_and_the_row_alike() {
    panel(
        r"
showInfoPanel.value = true;
assert.deepEqual(infoPanelMedia.value, []);
const single = { id: 1, media: { type: 'photo', url: '/media/c1/1_photo' } };
selectedMessage.value = single;
assert.deepEqual(infoPanelMedia.value.map(m => m.id), [1]);
selectedMessage.value = { id: 2, text: 'no media' };
assert.deepEqual(infoPanelMedia.value, []);
const a = { id: 3, media: { type: 'photo' } }, b = { id: 4, media: { type: 'video' } }, c = { id: 5 };
albums.set(3, [a, b, c]);
selectedMessage.value = a;
assert.deepEqual(infoPanelMedia.value.map(m => m.id), [3, 4], 'every album item that has media, in album order');
for (const type of ['geo', 'contact', 'poll', 'venue', 'geo_live']) {
    selectedMessage.value = { id: 6, media: { type, file_path: '1/6.bin', file_name: '6.bin' } };
    assert.deepEqual(infoPanelMedia.value, [], `a ${type} row lists no file, whatever an older release left in file_path`);
}
selectedMessage.value = { id: 7, media: { type: 'document', file_path: '1/7.bin' } };
assert.deepEqual(infoPanelMedia.value.map(m => m.id), [7], 'a real file is still listed');

assert.equal(isVideoMedia({ media: { type: 'video_note' } }), true, 'round videos are videos here too');
assert.equal(isVideoMedia({ media: { type: 'animation' } }), true);
assert.equal(isVideoMedia({ media: { type: 'document', mime_type: 'video/mp4' } }), true);
assert.equal(isVideoMedia({ media: { type: 'document', file_name: 'clip.mp4' } }), false, 'a name is not a type');
assert.equal(isVideoMedia({ media: { type: 'photo' } }), false);
",
        false,
    );
}

#[test]
fn pane_widths_are_validated_clamped_to_the_viewport_and_persisted() {
    panel(
        r"
assert.equal(chatListWidth.value, 350, 'nothing stored: a quarter of the 1400px window, as the layout always was');
assert.equal(infoPanelWidth.value, 320);
stored.set('chatListWidth', 'garbage'); stored.set('infoPanelWidth', '9999');
assert.equal(readStoredPaneWidth('chatList'), 350, 'garbage is not a width');
window.innerWidth = 3000; assert.equal(defaultPaneWidth('chatList'), 750, 'a quarter, as the old layout gave'); window.innerWidth = 4400; assert.equal(defaultPaneWidth('chatList'), 960, 'and capped'); window.innerWidth = 1400;

// A width saved on a wide window is re-clamped when the window shrinks.
assert.deepEqual(windowListeners.map(l => l[0]), ['resize'], 'the window resize is watched from setup');
chatListWidth.value = 600; showInfoPanel.value = true; infoPanelWidth.value = 640;
window.innerWidth = 1000;
windowListeners[0][1]();
assert.equal(chatListWidth.value, 300, 'shrunk to what the window leaves');
assert.equal(infoPanelWidth.value, 340, 'the info panel gives way after the chat list has');
window.innerWidth = 1400; showInfoPanel.value = false;
assert.equal(readStoredPaneWidth('info'), 320, 'out of range is not a width');
stored.set('chatListWidth', '450');
assert.equal(readStoredPaneWidth('chatList'), 450);

setPaneWidth('chatList', 5000);
assert.equal(chatListWidth.value, 960, 'the pane never exceeds its own maximum (a quarter of a 4K window)');
setPaneWidth('chatList', 10);
assert.equal(chatListWidth.value, 300, 'nor shrinks below its minimum');

// 1400px viewport: chat list 600 + messages 360 leaves 440 for the info panel.
showInfoPanel.value = true;
chatListWidth.value = 600;
setPaneWidth('info', 640);
assert.equal(infoPanelWidth.value, 440, 'the messages pane keeps its minimum width');
window.innerWidth = 700;
setPaneWidth('info', 640);
assert.equal(infoPanelWidth.value, 260, 'a tiny viewport still honours the pane minimum');
window.innerWidth = 1400;

// Drag: the info panel grows to the left; the chat list to the right.
infoPanelWidth.value = 320;
startPaneResize('info', { button: 0, clientX: 1000, preventDefault() {} });
assert.equal(bodyClasses.has('pane-resizing'), true);
assert.deepEqual([listeners.pointermove.length, listeners.pointerup.length, listeners.pointercancel.length], [1, 1, 1]);
listeners.pointermove[0]({ clientX: 900 });
assert.equal(infoPanelWidth.value, 420);
listeners.pointercancel[0]();
assert.equal(bodyClasses.has('pane-resizing'), false);
assert.deepEqual([listeners.pointermove.length, listeners.pointerup.length, listeners.pointercancel.length], [0, 0, 0], 'every listener is gone after a cancel too');
assert.equal(stored.get('infoPanelWidth'), '420', 'the width the drag ended on is what the next visit restores');

startPaneResize('chatList', { button: 2, clientX: 0, preventDefault() {} });
assert.equal(listeners.pointermove.length, 0, 'a right-button press is not a drag');
chatListWidth.value = 320;
startPaneResize('chatList', { button: 0, clientX: 300, preventDefault() {} });
listeners.pointermove[0]({ clientX: 350 });
listeners.pointerup[0]();
assert.equal(chatListWidth.value, 370);
assert.equal(stored.get('chatListWidth'), '370');

const key = k => ({ key: k, preventDefault() {} });
resizePaneByKey('chatList', key('ArrowRight'));
assert.equal(chatListWidth.value, 386);
resizePaneByKey('info', key('ArrowRight'));
assert.equal(infoPanelWidth.value, 404, 'for the info panel, right means narrower');
resizePaneByKey('info', key('Enter'));
assert.equal(infoPanelWidth.value, 404);
assert.equal(stored.get('infoPanelWidth'), '404');

// Right to left (Arabic, Hebrew...): the panes are mirrored, so are the drags and the arrow keys.
document.documentElement.dir = 'rtl';
chatListWidth.value = 320;
startPaneResize('chatList', { button: 0, clientX: 1000, preventDefault() {} });
listeners.pointermove[0]({ clientX: 960 });
listeners.pointerup[0]();
assert.equal(chatListWidth.value, 360, 'in RTL the chat list is on the right and grows to the left');
infoPanelWidth.value = 320;
startPaneResize('info', { button: 0, clientX: 300, preventDefault() {} });
listeners.pointermove[0]({ clientX: 350 });
listeners.pointerup[0]();
assert.equal(infoPanelWidth.value, 370, 'in RTL the info panel is on the left and grows to the right');
resizePaneByKey('chatList', key('ArrowLeft'));
assert.equal(chatListWidth.value, 376, 'in RTL, left widens the chat list');
resizePaneByKey('info', key('ArrowLeft'));
assert.equal(infoPanelWidth.value, 354, 'and narrows the info panel');
document.documentElement.dir = 'ltr';
",
        false,
    );
}

#[test]
fn open_buttons_post_to_the_command_routes_and_report_failure() {
    panel(
        r"
(async () => {
    assert.deepEqual(canOpenMedia.value, { file: true, path: false }, 'a button per configured command');
    userRole.value = 'viewer';
    assert.deepEqual(canOpenMedia.value, { file: false, path: false }, 'and only for the master account');
    userRole.value = 'master';

    const msg = { id: 12, media: { url: '/media/c1/12_photo' } };
    await launchMedia(msg, 'open');
    await launchMedia(msg, 'open-path');
    assert.deepEqual(requests, [['/media/open/c1/12_photo', 'POST'], ['/media/open-path/c1/12_photo', 'POST']]);
    assert.deepEqual(toasts, ['Opening the file', 'Showing the folder']);
    fetchOk = false;
    await launchMedia(msg, 'open');
    assert.equal(toasts[toasts.length - 1], 'Could not open the file', 'a failed launch is said, not swallowed');
    await launchMedia({ id: 13, media: {} }, 'open');
    assert.equal(requests.length, 3, 'no URL, no request');

    await copyText('/data/x.jpg', 'Path copied');
    assert.equal(navigator.written, '/data/x.jpg');
    assert.equal(toasts[toasts.length - 1], 'Path copied');
    clipboardOk = false;
    await copyText('/data/y.jpg', 'Path copied');
    assert.equal(toasts[toasts.length - 1], '/data/y.jpg', 'no clipboard: the value itself is shown');
    await copyText('', 'never');
    assert.notEqual(toasts[toasts.length - 1], 'never');
})().catch(error => { process.stderr.write(`${error.stack}\n`); process.exitCode = 1; });
",
        true,
    );
}

#[test]
fn header_name_is_one_button_that_opens_the_info_panel() {
    let header = cut(
        &HTML,
        "<!-- Chat Header -->",
        r#"<div class="flex items-center gap-0.5 min-w-0">"#,
    );
    let marker = r#"<button type="button" @click="openChatInfo($event)""#;
    let button = cut(header, marker, "</button>");
    let start = header.find(marker).unwrap();
    assert!(re(r#"<h2 class="[^"]*">\s*$"#).is_match(&header[..start]));
    assert!(re(r"</button>\s*</h2>").is_match(&header[start..]));
    assert!(!re(r"<(?:h[1-6]|p|div)[\s>]").is_match(button));
    assert!(!header.contains("selectedChat?.type === 'private'"));
    assert!(button.contains(r#"aria-controls="info-panel""#));
    assert!(button.contains(r#":aria-expanded="showInfoPanel ? 'true' : 'false'""#));
    assert!(button.contains(r#":title="infoPanelTitle""#));
    assert!(button.contains("focus-visible:ring-2 focus-visible:ring-tg-focus"));
    assert!(button.contains("text-start"));
    assert!(!button.contains("text-left"));
    assert!(button.contains(r#"class="chat-header-title block truncate""#));
    assert!(button.contains(r#"class="chat-header-status flex items-center"#));
    assert!(!header.contains(r#"role="button""#));
    assert!(!HTML.contains("openSenderInfoFromChat"));
    assert!(HTML.contains("openChatInfo,"));
    assert!(HTML.contains(r#"@click.stop="openMessageInfo(msg, $event)""#));
}

#[test]
fn the_template_wires_the_panel_the_way_the_functions_expect() {
    let aside = cut(
        &HTML,
        r#"<aside v-if="showInfoPanel && selectedChat" id="info-panel""#,
        "</aside>",
    );
    assert!(!re(r#"\b(?:text|bg|border|ring|from|via|to)-(?:slate|gray|zinc|neutral|stone|red|orange|amber|yellow|lime|green|emerald|teal|cyan|sky|blue|indigo|violet|purple|fuchsia|pink|rose)-\d{2,3}\b"#).is_match(aside));
    let reset = cut(
        &HTML,
        "const resetMessagePagination = () => {",
        "\n                }\n",
    );
    assert!(aside.contains(r#"role="complementary""#));
    assert!(aside.contains(r#"class="info-panel fixed inset-0 z-40 md:relative"#));
    assert!(aside.contains("getChatAvatarFill(selectedChat)"));
    assert_eq!(
        aside
            .matches(r#"class="pane-resize-handle hidden lg:block""#)
            .count(),
        1
    );
    assert!(aside.contains(r#"ref="infoPanelCloseBtn""#));
    assert!(aside.contains("formatDateFull(infoPanelMessage.date)"));
    assert!(aside.contains("formatTime(infoPanelMessage.date)"));
    assert!(!aside.contains("selectedMessage.date"));
    assert!(aside.contains(r#"v-if="canOpenMedia.file"#));
    assert!(aside.contains(r#"v-if="canOpenMedia.path"#));
    assert_eq!(
        aside
            .matches(r#"@error="markPreviewFailed(mediaMsg.id)""#)
            .count(),
        1
    );
    assert_eq!(
        aside
            .matches(r#"@error="failVideoStill(mediaMsg)""#)
            .count(),
        1
    );
    assert!(aside.contains(r#"v-if="showArchivePath && mediaMsg.media.file_path""#));
    assert!(aside.contains("toggleMessageVersions(infoPanelMessage)"));
    assert!(aside.contains("openForwardOrigin(infoPanelMessage)"));
    assert!(aside.contains("getForwardName(infoPanelMessage)"));
    assert!(aside.contains(r#":src="previewSrc(mediaMsg)""#));
    assert!(aside.contains(r#"aria-live="polite""#));
    assert!(HTML.contains(".message-info-selected::before"));
    assert!(aside.contains("line-clamp-4"));
    assert!(aside.contains("openSharedMedia(tab.id)"));
    assert!(aside.contains(r#"@click="launchMedia(mediaMsg, 'open')""#));
    assert!(aside.contains(r#"@click="launchMedia(mediaMsg, 'open-path')""#));
    assert_eq!(
        HTML.matches(r#"class="pane-resize-handle hidden lg:block""#)
            .count(),
        2
    );
    assert!(HTML.contains(".chat-list-pane > .pane-resize-handle { inset-inline-end: -5px; }"));
    assert!(HTML.contains(".info-panel > .pane-resize-handle { inset-inline-start: -5px; }"));
    assert!(HTML.contains(r#"class="chat-list-pane relative bg-tg-sidebar"#));
    assert!(HTML.contains("'--chat-list-width': chatListWidth + 'px'"));
    assert!(HTML.contains(r#"@click="selectMessage(msg, $event)""#));
    assert!(HTML.contains(r#"class="message-row flex items-end""#));
    assert!(HTML.contains("querySelectorAll('.message-row[data-msg-id]')"));
    assert!(HTML.contains(
        "isSelectedMessage(msg) || isVersionsPanelOpenFor(msg) ? 'message-info-selected' : ''"
    ));
    assert!(HTML.contains(r#"aria-controls="info-panel""#));
    assert!(reset.contains("selectedMessage.value = null"));
    assert!(!HTML.contains("showCopyToast"));
    assert!(!HTML.contains("Ziehen"));
}
