"""Videos and GIFs in the media viewer: keys, focus, swipe down and the GIF loop.

The player is the browser's own ``<video controls>``, so a click on it pauses
without any code here. The template's own handlers run under node against a
stub ``<video>``, and its own ``v-if`` chain picks the element for each media
type. The tests lift helpers only when the template has them, so an older
template fails on the behaviour and not on a missing name.
"""

import json
import re
import subprocess

from page import INDEX_HTML
from test_frontend_audit_fixes import NODE, _extract_const_arrow_function, _run_node

HTML = INDEX_HTML.read_text(encoding="utf-8")
LIGHTBOX = HTML[HTML.index('<div v-if="lightboxOpen"') : HTML.index("<!-- Media Info -->")]

PRELUDE = r"""
"use strict";
const assert = require('node:assert/strict');
const ref = (value) => ({ value });
const nextTick = (fn) => Promise.resolve().then(fn);
const element = (name, selectors) => ({
    name,
    focus() { document.activeElement = this; },
    closest(query) { return query.split(',').some((part) => selectors.includes(part.trim())) ? this : null; },
});
const page = element('page', []);
const document = {
    activeElement: page,
    fullscreenElement: null,
    addEventListener() {},
    exitFullscreen: async () => { document.fullscreenElement = null; },
};
class HTMLElement {}
const dialog = element('dialog', []);
const closeButton = element('close', ['button', '.lightbox-control']);
const caption = element('caption', ['.lightbox-caption']);
const lightboxDialog = ref(dialog);
const lightboxCloseBtn = ref(closeButton);
const makeVideo = (controls = true) => Object.assign(element('video', controls ? ['video', 'video[controls]'] : ['video']), {
    paused: false, muted: false, currentTime: 30,
    play() { this.paused = false; return Promise.resolve(); },
    pause() { this.paused = true; },
    requestFullscreen: async function () { document.fullscreenElement = this; },
});
const video = makeVideo();
let lightboxSelectionSeq = 0;
const lightboxOpen = ref(false);
const lightboxZoom = ref(1);
const lightboxCanZoom = ref(false);
let lightboxTrigger = null;
const resetLightboxZoom = () => {};
const lightboxZoomIn = () => {};
const lightboxZoomOut = () => {};
const cycleTabWithin = () => {};
const steps = [];
const lightboxPrev = () => steps.push('prev');
const lightboxNext = () => steps.push('next');
const closeLightbox = () => { lightboxOpen.value = false; };
let lightboxTouchX = null;
let lightboxTouchY = null;
// A key press as a browser delivers it: an unhandled Space presses the focused button.
const press = (key, target = document.activeElement, modifiers = {}) => {
    const event = { key, target, ctrlKey: false, metaKey: false, altKey: false, ...modifiers,
        prevented: false, preventDefault() { this.prevented = true; } };
    handleLightboxKeydown(event);
    if (key === ' ' && !event.prevented && target === closeButton) closeLightbox();
    return event;
};
const swipe = (dx, dy, target = dialog) => {
    lightboxTouchStart({ touches: [{ clientX: 200, clientY: 200 }], target });
    lightboxTouchEnd({ changedTouches: [{ clientX: 200 + dx, clientY: 200 + dy }], target });
};
"""


def _run(body: str) -> None:
    parts = [PRELUDE]
    parts.append("const lightboxVideo = ref(video);")
    for name in ("focusLightbox", "toggleLightboxVideo"):
        if f"const {name} = " in HTML:
            parts.append(_extract_const_arrow_function(HTML, name, asynchronous=False))
    for name in ("showLightbox", "lightboxTouchStart", "lightboxTouchEnd"):
        parts.append(_extract_const_arrow_function(HTML, name, asynchronous=False))
    start = HTML.index("const handleLightboxKeydown = (e) => {")
    end = HTML.index("const escapeHtml = (text) => {", start)
    parts.append(HTML[start:end])
    parts.append(
        "(async () => {\n"
        "showLightbox(); await nextTick(() => {}); await nextTick(() => {});\n"
        + body
        + "\n})().catch((e) => { process.stderr.write(String(e && e.stack || e)); process.exit(1); });"
    )
    _run_node("\n".join(parts))


def _player_tag(media_type: str) -> str:
    """The ``<video>`` tag the lightbox's own ``v-if`` chain renders for a media type."""
    tags = re.findall(r"<(?:img|video) v-(?:else-)?if=\"[^\"]*\"[^>]*>", LIGHTBOX)
    conditions = [re.search(r'if="([^"]*)"', tag).group(1) for tag in tags]
    checks = [f"() => !!({condition})" for condition in conditions]
    script = "\n".join(
        [
            f"const lightboxMedia = {{ media: {{ type: {json.dumps(media_type)} }} }};",
            "const isImageDocument = () => false;",
            _extract_const_arrow_function(HTML, "isLightboxImage", asynchronous=False),
            _extract_const_arrow_function(HTML, "isLightboxVideo", asynchronous=False),
            f"process.stdout.write(String([{', '.join(checks)}].findIndex((check) => check())));",
        ]
    )
    result = subprocess.run([NODE, "-e", script], capture_output=True, text=True, timeout=30, check=True)
    tag = tags[int(result.stdout)]
    assert tag.startswith("<video"), tag
    return tag


def _has(tag: str, attribute: str) -> bool:
    return re.search(rf"\s{attribute}(?=[\s>])", tag) is not None


def test_space_right_after_opening_pauses_and_keeps_the_viewer_open() -> None:
    _run(
        """
        press(' ');
        assert.equal(lightboxOpen.value, true, 'Space closed the viewer');
        assert.equal(video.paused, true);
        press(' ');
        assert.equal(video.paused, false);
        """
    )


def test_a_photo_still_opens_with_close_focused() -> None:
    _run(
        """
        lightboxVideo.value = null;
        showLightbox(); await nextTick(() => {}); await nextTick(() => {});
        assert.equal(document.activeElement, closeButton);
        assert.equal(press('k').prevented, false, 'a photo has no player keys');
        """
    )


def test_going_from_a_photo_to_a_video_takes_focus_off_close() -> None:
    start = HTML.index("watch(lightboxMedia, async () => {")
    watcher = HTML[start : HTML.index("\n                })", start) + len("\n                })")]
    _run(
        "let onMedia; const lightboxMedia = ref({}); const watch = (source, run) => { onMedia = run; };\n"
        "const lightboxCaptionOpen = ref(false), lightboxCaptionClamped = ref(false), lightboxCaptionEl = ref(null);\n"
        + watcher
        + """
        closeButton.focus();
        await onMedia();
        press(' ');
        assert.equal(lightboxOpen.value, true, 'Space closed the viewer');
        assert.equal(video.paused, true);
        // Focus the reader put on another control stays there.
        caption.focus();
        await onMedia();
        assert.equal(document.activeElement, caption);
        """
    )


def test_shift_tab_from_the_dialog_stays_inside_it() -> None:
    tab = _extract_const_arrow_function(HTML, "cycleTabWithin", asynchronous=False)
    _run_node(
        """
        const assert = require('node:assert/strict');
        const document = { activeElement: null };
        const control = () => ({ focus() { document.activeElement = this; }, getClientRects: () => [{}] });
        const [first, last] = [control(), control()];
        const dialog = { querySelectorAll: () => [first, last], contains: () => true };
        """
        + tab
        + """
        document.activeElement = dialog;
        cycleTabWithin(dialog, { key: 'Tab', shiftKey: true, preventDefault() {} });
        assert.equal(document.activeElement, last, 'Shift+Tab left the viewer');
        """
    )


def test_space_is_left_to_a_focused_button_and_to_the_browser_player() -> None:
    # The browser's player toggles on its own; a second toggle would undo it.
    _run(
        """
        assert.equal(press(' ', video).prevented, false);
        assert.equal(video.paused, false, 'the viewer toggled too');
        press(' ', closeButton);
        assert.equal(lightboxOpen.value, false, 'Space on Close must close');
        """
    )


def test_k_j_l_m_and_f_drive_the_video() -> None:
    _run(
        """
        press('k'); assert.equal(video.paused, true, 'K did not pause');
        press('K'); assert.equal(video.paused, false, 'K did not play');
        press('l'); assert.equal(video.currentTime, 40, 'L did not go forward 10 seconds');
        press('j'); press('j'); assert.equal(video.currentTime, 20, 'J did not go back 10 seconds');
        press('m'); assert.equal(video.muted, true, 'M did not mute');
        press('m'); assert.equal(video.muted, false, 'M did not unmute');
        press('f'); assert.equal(document.fullscreenElement, video, 'F did not enter fullscreen');
        press('f'); assert.equal(document.fullscreenElement, null, 'F did not leave fullscreen');
        // They also work with the browser's player focused, after a click on it.
        press('k', video); assert.equal(video.paused, true);
        """
    )


def test_browser_shortcuts_and_the_viewer_keys_stay() -> None:
    _run(
        """
        for (const modifier of ['ctrlKey', 'metaKey', 'altKey']) {
            for (const key of ['k', 'j', 'l', 'm', 'f']) {
                assert.equal(press(key, dialog, { [modifier]: true }).prevented, false, modifier + ' ' + key);
            }
        }
        assert.deepEqual([video.paused, video.muted, video.currentTime, document.fullscreenElement], [false, false, 30, null]);
        press('ArrowLeft'); press('ArrowRight');
        assert.deepEqual(steps, ['prev', 'next']);
        press('Escape');
        assert.equal(lightboxOpen.value, false);
        """
    )


def test_a_swipe_down_closes_a_video() -> None:
    _run(
        """
        swipe(10, 60); assert.equal(lightboxOpen.value, true, 'a short drag closed the video');
        swipe(5, -200); assert.equal(lightboxOpen.value, true, 'a swipe up closed the video');
        swipe(0, 200, caption); assert.equal(lightboxOpen.value, true, 'scrolling the caption closed the video');
        document.fullscreenElement = video;
        swipe(0, 200); assert.equal(lightboxOpen.value, true, 'a swipe closed the fullscreen video');
        document.fullscreenElement = null;
        swipe(-120, 20); swipe(120, 20);
        assert.deepEqual(steps, ['next', 'prev'], 'a sideways swipe no longer moves');
        swipe(10, 200); assert.equal(lightboxOpen.value, false, 'a swipe down did not close the video');
        """
    )


def test_a_swipe_down_leaves_a_photo_open() -> None:
    _run("lightboxVideo.value = null; swipe(10, 200); assert.equal(lightboxOpen.value, true);")


def test_a_gif_loops_silently_without_a_player_bar() -> None:
    gif = _player_tag("animation")
    for attribute in ("autoplay", "loop", "muted", "playsinline"):
        assert _has(gif, attribute), attribute
    assert not _has(gif, "controls")


def test_a_video_after_a_gif_is_another_element_with_its_sound_on() -> None:
    # `muted` stays on an element that Vue reuses, so the GIF needs its own.
    for media_type in ("video", "video_note"):
        video = _player_tag(media_type)
        assert video != _player_tag("animation")
        assert not _has(video, "muted")
        assert not _has(video, "loop")


def test_a_click_pauses_a_video_and_a_click_beside_it_closes_the_viewer() -> None:
    # The browser's player pauses on a click. The page only keeps the click
    # from reaching the backdrop, which closes the viewer, and takes the focus
    # back: Safari does nothing on Space while the video has it.
    video = _player_tag("video")
    assert _has(video, "controls")
    assert '@click.stop="lightboxDialog.focus()"' in video
    assert '@click.stop="toggleLightboxVideo"' in _player_tag("animation")
    backdrop = LIGHTBOX[: LIGHTBOX.index(">\n")]
    assert '@click.self="closeLightbox()"' in backdrop
