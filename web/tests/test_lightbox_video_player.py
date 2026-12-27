"""Regressions for the custom lightbox video player.

The viewer ships as one template, so the player's real helpers are lifted out
of it and run under node. The static checks cover the wiring that cannot be
observed through those helpers: the stage must receive pointer events over the
black bars, hidden controls stay reachable by Tab, and no dead video zoom/pan
leftovers remain.
"""

import json
import re

from test_frontend_audit_fixes import INDEX_HTML, _const_line, _extract_const_arrow_function, _run_node

HTML = INDEX_HTML.read_text(encoding="utf-8")
I18N_ROOT = INDEX_HTML.parent.parent / "static" / "i18n"
LANGUAGES = ("en", "ar", "es", "zh-hans", "zh-hant")


def _computed_or_const_block(name: str) -> str:
    """A setup-scope ``const name = ...`` that is not a block arrow function."""
    start = HTML.index(f"const {name} = ")
    match = re.search(r"\n {16}(?:const|let|var|watch|return)\b", HTML[start + len(name) + 10 :])
    assert match, name
    return HTML[start : start + len(name) + 10 + match.start()].rstrip()


def _node(script: str) -> None:
    _run_node('"use strict";\nconst assert = require("node:assert/strict");\n' + script)


def test_video_zoom_pan_and_dead_leftovers_are_gone() -> None:
    for dead in (
        "lightboxVideoZoom",
        "lightboxVideoPan",
        "lightboxVideoStyle",
        "resetLightboxVideoZoom",
        "toggleLightboxVideoZoom",
        "lightboxPhotoControlsVisible",
        "showLightboxPhotoControls",
        "toggleLightboxPhotoControls",
        "LIGHTBOX_DOUBLE_TAP_ZOOM",
    ):
        assert dead not in HTML, dead
    assert ".lightbox-zoom-control.is-hidden" not in HTML
    assert ".lightbox-arrow.is-hidden" not in HTML
    assert ".lightbox-segments.is-hidden" not in HTML
    for code in LANGUAGES:
        dictionary = json.loads((I18N_ROOT / f"{code}.json").read_text(encoding="utf-8"))
        assert "Share" not in dictionary, code
        for key in (
            "Exit fullscreen",
            "Fullscreen",
            "Loop video",
            "Mute",
            "Pause",
            "Picture in picture",
            "Play",
            "Playback position",
            "The file is missing or its format is not supported.",
            "Unable to play",
            "Unmute",
            "Video player",
            "Volume",
        ):
            assert dictionary.get(key, "").strip(), f"{code}: {key}"


def test_stage_hit_testing_and_keyboard_accessible_controls() -> None:
    stage_start = HTML.index(".lightbox-video-stage {")
    stage_rule = HTML[stage_start : HTML.index("}", stage_start)]
    assert "pointer-events: auto" in stage_rule
    assert '@click.self="lightboxBackdropClick"' in HTML
    assert '@lostpointercapture="onLightboxVideoPointerLost"' in HTML
    # Hidden controls remain focusable so Tab can reach and restore them. They
    # must not be made inert/aria-hidden while still in the tab order.
    assert ':inert="!lightboxVideoControlsVisible"' not in HTML
    assert ':aria-hidden="lightboxVideoControlsVisible' not in HTML
    assert '@focusin="onLightboxVideoControlsFocusIn"' in HTML
    assert '@focusout="onLightboxVideoControlsFocusOut"' in HTML


def test_lightbox_predicates_are_null_safe_and_keep_round_video() -> None:
    _node(
        """
const isImageDocument = () => false;
"""
        + _extract_const_arrow_function(HTML, "isLightboxImage", asynchronous=False)
        + "\n"
        + _extract_const_arrow_function(HTML, "isLightboxVideo", asynchronous=False)
        + """
assert.equal(isLightboxImage(null), false);
assert.equal(isLightboxVideo(null), false);
assert.equal(isLightboxVideo({ media: { type: 'video' } }), true);
assert.equal(isLightboxVideo({ media: { type: 'animation' } }), true);
assert.equal(isLightboxVideo({ media: { type: 'video_note' } }), true);
assert.equal(isLightboxVideo({ media: { type: 'photo' } }), false);
assert.equal(isLightboxImage({ media: { type: 'photo' } }), true);
"""
    )


def test_duration_must_be_positive_and_finite_to_autoloop() -> None:
    _node(
        """
const ref = value => ({ value });
const lightboxVideo = ref(null);
const lightboxVideoVolume = ref(0.7);
const lightboxVideoMuted = ref(false);
const lightboxVideoLoopExplicit = ref(null);
const lightboxVideoPlaybackRate = ref(1);
const lightboxMedia = ref({ media: { type: 'video' } });
const lightboxVideoLoading = ref(true);
const lightboxVideoStage = ref(null);
const document = { fullscreenElement: null };
const applyLightboxVideoSpeed = () => {};
let loopValue = null;
const applyLightboxVideoLoop = loop => { loopValue = loop; lightboxVideo.value.loop = loop; };
const refreshLightboxVideoPipSupport = () => {};
const syncLightboxVideoState = () => {};
const showLightboxVideoControls = () => {};
const lockFullscreenOrientation = async () => {};
"""
        + _const_line(HTML, "isLightboxGif")
        + "\n"
        + _extract_const_arrow_function(HTML, "onLightboxVideoLoadedMetadata", asynchronous=False)
        + """
const load = (duration, type = 'video', explicit = null) => {
    lightboxMedia.value = { media: { type } };
    lightboxVideo.value = { duration, muted: false, volume: 1, loop: false };
    lightboxVideoLoopExplicit.value = explicit;
    onLightboxVideoLoadedMetadata();
    return loopValue;
};
assert.equal(load(Infinity), false, 'Infinity must not be treated as <= 30 s');
assert.equal(load(NaN), false, 'NaN must not be treated as <= 30 s');
assert.equal(load(0), false, '0 is not a short finite clip');
assert.equal(load(5), true);
assert.equal(load(30), true);
assert.equal(load(30.1), false);
assert.equal(load(120, 'video', true), true);
assert.equal(load(5, 'video', false), false);
assert.equal(load(Infinity, 'animation'), true, 'GIFs always loop');
assert.equal(lightboxVideo.value.muted, true, 'GIFs stay muted');
"""
    )


def test_gif_forced_mute_keeps_the_users_mute_preference() -> None:
    _node(
        """
const ref = value => ({ value });
const lightboxVideo = ref(null);
const lightboxMedia = ref({ media: { type: 'video' } });
const lightboxVideoCurrent = ref(0);
const lightboxVideoDuration = ref(0);
const lightboxVideoBufferedEnd = ref(0);
const lightboxVideoVolume = ref(0.4);
const lightboxVideoMuted = ref(false);
const lightboxVideoPlaying = ref(false);
"""
        + _const_line(HTML, "isLightboxGif")
        + "\n"
        + _extract_const_arrow_function(HTML, "syncLightboxVideoState", asynchronous=False)
        + """
const play = (type, muted, volume = 1) => {
    lightboxMedia.value = { media: { type } };
    lightboxVideo.value = {
        currentTime: 1, duration: 20, volume, muted,
        paused: false, ended: false, buffered: [],
    };
    syncLightboxVideoState();
};
play('video', false, 0.4);
assert.equal(lightboxVideoVolume.value, 0.4);
assert.equal(lightboxVideoMuted.value, false);
play('animation', true, 1);
assert.equal(lightboxVideoMuted.value, false, 'GIF forced mute must not overwrite the preference');
assert.equal(lightboxVideoVolume.value, 0.4, 'GIF volume must not overwrite the preference');
play('video', true, 0);
assert.equal(lightboxVideoMuted.value, true, 'normal video still remembers the chosen mute');
"""
    )


def test_gif_center_play_shows_only_when_autoplay_is_blocked() -> None:
    _node(
        """
const ref = value => ({ value });
const computed = get => ({ get value() { return get(); } });
const lightboxVideoPlaying = ref(false);
const lightboxVideoError = ref(false);
const lightboxVideoLoading = ref(false);
const lightboxVideoControlsVisible = ref(true);
const lightboxVideoAutoplayBlocked = ref(false);
const lightboxMedia = ref({ media: { type: 'animation' } });
const isLightboxGif = msg => msg?.media?.type === 'animation';
"""
        + _computed_or_const_block("lightboxVideoCenterHidden")
        + """
assert.equal(lightboxVideoCenterHidden.value, true, 'a GIF that has not started has no centre disc');
lightboxVideoAutoplayBlocked.value = true;
lightboxVideoControlsVisible.value = false;
assert.equal(lightboxVideoCenterHidden.value, false, 'blocked GIF must show Play even with the bar hidden');
lightboxVideoLoading.value = true;
assert.equal(lightboxVideoCenterHidden.value, true);
lightboxVideoLoading.value = false;
lightboxVideoPlaying.value = true;
assert.equal(lightboxVideoCenterHidden.value, true);
lightboxMedia.value = { media: { type: 'video' } };
lightboxVideoPlaying.value = false;
lightboxVideoAutoplayBlocked.value = false;
lightboxVideoControlsVisible.value = false;
assert.equal(lightboxVideoCenterHidden.value, true, 'ordinary video centre follows bar visibility');
lightboxVideoControlsVisible.value = true;
assert.equal(lightboxVideoCenterHidden.value, false);
"""
    )


def test_abort_error_is_not_an_autoplay_block() -> None:
    _node(
        """
const ref = value => ({ value });
const lightboxVideoAutoplayBlocked = ref(false);
const lightboxVideoLoading = ref(true);
let shown = 0;
const showLightboxVideoControls = () => { shown += 1; };
"""
        + _extract_const_arrow_function(HTML, "handleLightboxVideoPlayRejection", asynchronous=False)
        + """
handleLightboxVideoPlayRejection({ name: 'AbortError' });
assert.equal(lightboxVideoAutoplayBlocked.value, false);
assert.equal(lightboxVideoLoading.value, false);
assert.equal(shown, 0);
handleLightboxVideoPlayRejection({ name: 'NotAllowedError' });
assert.equal(lightboxVideoAutoplayBlocked.value, true);
assert.equal(shown, 1);
"""
    )
    assert HTML.count("attempt.catch(handleLightboxVideoPlayRejection)") == 3


def test_pointer_loss_and_window_blur_clear_stuck_pointers_and_long_press() -> None:
    _node(
        """
const ref = value => ({ value });
const lightboxVideo = ref(null);
const lightboxMedia = ref({ media: { type: 'video' } });
const lightboxVideoPlaying = ref(true);
const lightboxVideoError = ref(false);
const lightboxVideoPlaybackRate = ref(1);
const lightboxVideoSpeedBoost = ref(false);
let lightboxLongPressTimer = null;
let lightboxVideoPointers = new Map();
let lightboxVideoGestureStart = null;
let lightboxTapSuppressedUntil = 0;
let lightboxTapTimer = null;
let lightboxLastTap = null;
let lightboxTapDown = null;
const cancelLightboxTap = () => {};
const performance = { now: () => 1000 };
const setTimeout = (fn, ms) => { lightboxLongPressTimer = { fn, ms }; return lightboxLongPressTimer; };
let cleared = 0;
const clearTimeout = timer => { if (timer === lightboxLongPressTimer) { lightboxLongPressTimer = null; cleared += 1; } };
const isLightboxGif = msg => msg?.media?.type === 'animation';
"""
        + _extract_const_arrow_function(HTML, "clearLightboxLongPress", asynchronous=False)
        + "\n"
        + _extract_const_arrow_function(HTML, "endLightboxVideoSpeedBoost", asynchronous=False)
        + "\n"
        + _extract_const_arrow_function(HTML, "onLightboxVideoPointerLost", asynchronous=False)
        + "\n"
        + _extract_const_arrow_function(HTML, "onLightboxVideoWindowBlur", asynchronous=False)
        + """
lightboxVideoPointers.set(7, { x: 10, y: 10 });
lightboxLongPressTimer = setTimeout(() => { throw new Error('long press must not fire'); }, 350);
onLightboxVideoPointerLost({ pointerId: 7 });
assert.equal(lightboxVideoPointers.size, 0);
assert.equal(lightboxLongPressTimer, null);
assert.equal(cleared, 1);
lightboxVideoPointers.set(1, { x: 0, y: 0 });
lightboxVideoPointers.set(2, { x: 10, y: 10 });
lightboxLongPressTimer = setTimeout(() => {}, 350);
onLightboxVideoWindowBlur();
assert.equal(lightboxVideoPointers.size, 0);
assert.equal(lightboxLongPressTimer, null);
assert.equal(lightboxVideoGestureStart, null);
"""
    )


def test_keyboard_shortcuts_work_after_focusing_a_range_slider() -> None:
    _node(
        """
class HTMLElement {}
const ref = value => ({ value });
const makeTarget = type => {
    const target = new HTMLElement();
    target.closest = selector => {
        if (selector === 'input[type="range"]') return type === 'range' ? target : null;
        if (selector === 'input, textarea, select, [contenteditable="true"]') {
            return ['range', 'text', 'textarea', 'select', 'editable'].includes(type) ? target : null;
        }
        if (selector === 'button, a') return type === 'button' ? target : null;
        return null;
    };
    return target;
};
"""
        + _extract_const_arrow_function(HTML, "lightboxKeyTargetOwnsKeys", asynchronous=False)
        + "\n"
        + _extract_const_arrow_function(HTML, "handleLightboxKeydown", asynchronous=False)
        + """
const range = makeTarget('range');
const text = makeTarget('text');
assert.equal(lightboxKeyTargetOwnsKeys(range), false);
assert.equal(lightboxKeyTargetOwnsKeys(text), true);
assert.equal(lightboxKeyTargetOwnsKeys(makeTarget('textarea')), true);
assert.equal(lightboxKeyTargetOwnsKeys(makeTarget('select')), true);
assert.equal(lightboxKeyTargetOwnsKeys(makeTarget('editable')), true);
assert.equal(lightboxKeyTargetOwnsKeys(makeTarget('button')), false);

const lightboxOpen = ref(true);
let lightboxVideoKeyboardMode = false;
const lightboxVideoMenuOpen = ref(false);
const lightboxMedia = ref({ media: { type: 'video' } });
const lightboxVideo = ref({ duration: 100, currentTime: 0 });
const document = { fullscreenElement: null };
let toggles = 0;
const toggleLightboxVideoPlayback = () => { toggles += 1; };
const closeLightbox = () => {};
const cycleTabWithin = () => {};
const isLightboxGif = () => false;
const isLightboxVideo = () => true;
const seekLightboxVideoBy = () => {};
const toggleLightboxVideoMute = () => {};
const toggleLightboxVideoFullscreen = () => {};
const syncLightboxVideoState = () => {};
const showLightboxVideoControls = () => {};
const lightboxNext = () => {};
const lightboxPrev = () => {};
const lightboxCanZoom = ref(false);
const lightboxZoomIn = () => {};
const lightboxZoomOut = () => {};
const resetLightboxZoom = () => {};
const makeKey = (key, target) => ({
    key, target,
    ctrlKey: false, metaKey: false, altKey: false, shiftKey: false,
    prevented: false,
    preventDefault() { this.prevented = true; },
});
const rangeSpace = makeKey(' ', range);
handleLightboxKeydown(rangeSpace);
assert.equal(toggles, 1, 'Space on a focused seek slider must still toggle playback');
assert.equal(rangeSpace.prevented, true);
const textSpace = makeKey(' ', text);
handleLightboxKeydown(textSpace);
assert.equal(toggles, 1, 'typing keys in a text field must not trigger player shortcuts');
assert.equal(textSpace.prevented, false);
"""
    )


def test_speed_menu_close_clears_hover_and_rearms_auto_hide() -> None:
    _node(
        """
const ref = value => ({ value });
const lightboxVideoMenuOpen = ref(true);
const lightboxVideoHovering = ref(true);
const lightboxVideoPlaybackRate = ref(1);
const lightboxVideoControlsVisible = ref(true);
const lightboxVideoPlaying = ref(true);
const lightboxVideoError = ref(false);
const lightboxVideoSeeking = ref(false);
const lightboxVideoInPip = ref(false);
const lightboxMedia = ref({ media: { type: 'video' } });
let lightboxVideoHideTimer = null;
let lightboxVideoKeyboardMode = false;
const document = { activeElement: null };
let timers = [];
const setTimeout = (fn, ms) => { timers.push({ fn, ms }); return timers.length; };
const clearTimeout = () => {};
const isLightboxGif = msg => msg?.media?.type === 'animation';
let hides = 0;
const hideLightboxVideoControls = () => { hides += 1; };
const applyLightboxVideoSpeed = rate => { lightboxVideoPlaybackRate.value = rate; };
"""
        + _extract_const_arrow_function(HTML, "lightboxVideoChromeHasFocus", asynchronous=False)
        + "\n"
        + _extract_const_arrow_function(HTML, "closeLightboxVideoMenu", asynchronous=False)
        + "\n"
        + _extract_const_arrow_function(HTML, "clearLightboxVideoHideTimer", asynchronous=False)
        + "\n"
        + _extract_const_arrow_function(HTML, "scheduleLightboxVideoControlsHide", asynchronous=False)
        + "\n"
        + _extract_const_arrow_function(HTML, "setLightboxVideoSpeed", asynchronous=False)
        + """
let shown = 0;
const showLightboxVideoControls = () => {
    shown += 1;
    lightboxVideoControlsVisible.value = true;
    scheduleLightboxVideoControlsHide();
};
setLightboxVideoSpeed(1.5);
assert.equal(lightboxVideoPlaybackRate.value, 1.5);
assert.equal(lightboxVideoMenuOpen.value, false);
assert.equal(lightboxVideoHovering.value, false, 'closing the menu must clear the stale hover flag');
assert.equal(shown, 1);
assert.equal(timers.length, 1, 'auto-hide must be scheduled again after choosing a speed');
assert.equal(timers[0].ms, 3000);

timers = [];
document.activeElement = { closest: () => ({ tagName: 'INPUT' }) };
lightboxVideoKeyboardMode = false;
scheduleLightboxVideoControlsHide();
assert.equal(timers.length, 1, 'a mouse-click focus must still let the controls auto-hide');
timers = [];
lightboxVideoKeyboardMode = true;
scheduleLightboxVideoControlsHide();
assert.equal(timers.length, 0, 'keyboard focus inside the controls must keep them visible');
document.activeElement = { closest: () => null };
scheduleLightboxVideoControlsHide();
assert.equal(timers.length, 1);
timers[0].fn();
assert.equal(hides, 1);
"""
    )


def test_desktop_click_pauses_touch_tap_toggles_and_backdrop_closes() -> None:
    _node(
        """
const ref = value => ({ value });
const lightboxVideoMenuOpen = ref(false);
const lightboxVideoAutoplayBlocked = ref(false);
const lightboxMedia = ref({ media: { type: 'video' } });
const lightboxVideoPlaying = ref(true);
const lightboxVideoControlsVisible = ref(true);
const lightboxVideoCenterHidden = ref(true);
const lightboxVideoStage = ref({});
const lightboxVideo = ref({ paused: false });
let lightboxTapPointerType = 'mouse';
let lightboxTapStartedHidden = false;
const isLightboxGif = msg => msg?.media?.type === 'animation';
const isLightboxVideo = msg => ['video', 'animation', 'video_note'].includes(msg?.media?.type);
let playback = 0;
let controls = 0;
let shown = 0;
let closed = 0;
let menuCloses = 0;
const toggleLightboxVideoPlayback = () => { playback += 1; };
const toggleLightboxVideoControls = () => { controls += 1; };
const showLightboxVideoControls = () => { shown += 1; };
const closeLightbox = () => { closed += 1; };
const closeLightboxVideoMenu = () => { lightboxVideoMenuOpen.value = false; menuCloses += 1; };
const lightboxVideoCentreTap = () => false;
let backdropAction = null;
const handleLightboxTap = (event, surface, action) => { backdropAction = action; action(); };
"""
        + _extract_const_arrow_function(HTML, "onLightboxVideoClick", asynchronous=False)
        + "\n"
        + _extract_const_arrow_function(HTML, "lightboxBackdropClick", asynchronous=False)
        + """
const click = {};
onLightboxVideoClick(click);
assert.equal(playback, 1, 'desktop mouse click pauses/resumes the clip');
assert.equal(controls, 0);

lightboxTapPointerType = 'touch';
onLightboxVideoClick(click);
assert.equal(playback, 1);
assert.equal(controls, 1, 'a touch tap toggles the bars');

lightboxTapStartedHidden = true;
onLightboxVideoClick(click);
assert.equal(shown, 1, 'a touch tap that started hidden brings the bars back');
assert.equal(controls, 1);

lightboxTapStartedHidden = false;
lightboxMedia.value = { media: { type: 'animation' } };
lightboxVideoAutoplayBlocked.value = true;
onLightboxVideoClick(click);
assert.equal(playback, 2, 'tapping a blocked GIF starts its loop');
lightboxVideoAutoplayBlocked.value = false;
onLightboxVideoClick(click);
assert.equal(controls, 2);

// A dark backdrop click outside a windowed video closes the lightbox.
lightboxMedia.value = { media: { type: 'video' } };
const document = { fullscreenElement: null };
lightboxBackdropClick(click);
assert.equal(closed, 1);
assert.equal(controls, 2);

// In fullscreen, black-bar clicks always reveal the controls and never close.
document.fullscreenElement = lightboxVideoStage.value;
lightboxBackdropClick(click);
assert.equal(shown, 2, 'a fullscreen black-bar click reveals the controls');
assert.equal(closed, 1);
lightboxBackdropClick(click);
assert.equal(shown, 3);
assert.equal(controls, 2);
assert.equal(closed, 1);
"""
    )


def test_double_tap_seeks_only_edges_and_never_zooms() -> None:
    _node(
        """
const ref = value => ({ value });
const lightboxVideo = ref({ duration: 120, currentTime: 50 });
const lightboxDialog = ref({ clientWidth: 900 });
const lightboxVideoError = ref(false);
const lightboxVideoControlsVisible = ref(true);
const lightboxVideoReadyAt = 0;
const performance = { now: () => 10000 };
let syncs = 0;
const syncLightboxVideoState = () => { syncs += 1; };
const toasts = [];
const showLightboxVideoSeekToast = forward => { toasts.push(forward); };
"""
        + _extract_const_arrow_function(HTML, "lightboxDoubleTapSeekDirection", asynchronous=False)
        + "\n"
        + _extract_const_arrow_function(HTML, "seekLightboxVideoOnDoubleTap", asynchronous=False)
        + """
seekLightboxVideoOnDoubleTap(450);
assert.equal(lightboxVideo.value.currentTime, 50, 'middle double tap must not zoom or seek');
assert.equal(syncs, 0);
seekLightboxVideoOnDoubleTap(150);
assert.equal(lightboxVideo.value.currentTime, 40);
assert.deepEqual(toasts, [false]);
seekLightboxVideoOnDoubleTap(750);
assert.equal(lightboxVideo.value.currentTime, 50);
assert.deepEqual(toasts, [false, true]);
lightboxVideo.value.currentTime = 115;
seekLightboxVideoOnDoubleTap(750);
assert.equal(lightboxVideo.value.currentTime, 115, 'forward seek refused with 5 s left');
lightboxVideo.value.currentTime = 0.5;
seekLightboxVideoOnDoubleTap(150);
assert.equal(lightboxVideo.value.currentTime, 0.5, 'backward seek refused in the first second');
lightboxVideoControlsVisible.value = false;
lightboxVideo.value.currentTime = 50;
seekLightboxVideoOnDoubleTap(750);
assert.equal(lightboxVideo.value.currentTime, 50, 'hidden bars cannot seek on double tap');
"""
    )


def test_fullscreen_orientation_follows_aspect_ratio() -> None:
    _node(
        """
const ref = value => ({ value });
const lightboxVideo = ref(null);
const lightboxVideoStage = ref({});
const document = { fullscreenElement: lightboxVideoStage.value };
const fullscreenAllowsOrientationLock = () => true;
const screen = {
    orientation: {
        lock: async desired => { lockCalls.push(desired); },
        unlock: () => { unlockCalls += 1; },
    },
};
const lockCalls = [];
let unlockCalls = 0;
let fullscreenOrientationLockedTo = null;
let fullscreenOrientationPending = null;
let fullscreenOrientationRequest = 0;
"""
        + _extract_const_arrow_function(HTML, "fullscreenOrientationForVideo", asynchronous=False)
        + "\n"
        + _extract_const_arrow_function(HTML, "unlockFullscreenOrientation", asynchronous=False)
        + "\n"
        + _extract_const_arrow_function(HTML, "lockFullscreenOrientation", asynchronous=True)
        + """
(async () => {
    lightboxVideo.value = { videoWidth: 1920, videoHeight: 1080 };
    assert.equal(fullscreenOrientationForVideo(), 'landscape');
    lightboxVideo.value = { videoWidth: 1080, videoHeight: 1920 };
    assert.equal(fullscreenOrientationForVideo(), 'portrait');
    lightboxVideo.value = { videoWidth: 1080, videoHeight: 1080 };
    assert.equal(fullscreenOrientationForVideo(), null);
    lightboxVideo.value = { videoWidth: 0, videoHeight: 1080 };
    assert.equal(fullscreenOrientationForVideo(), null);
    lightboxVideo.value = { videoWidth: 1920, videoHeight: 0 };
    assert.equal(fullscreenOrientationForVideo(), null);
    lightboxVideo.value = null;
    assert.equal(fullscreenOrientationForVideo(), null);

    lightboxVideo.value = { videoWidth: 1920, videoHeight: 1080 };
    await lockFullscreenOrientation();
    assert.deepEqual(lockCalls, ['landscape']);
    assert.equal(fullscreenOrientationLockedTo, 'landscape');
    await lockFullscreenOrientation();
    assert.deepEqual(lockCalls, ['landscape'], 'same aspect ratio is not locked twice');

    lightboxVideo.value = { videoWidth: 1080, videoHeight: 1920 };
    await lockFullscreenOrientation();
    assert.deepEqual(lockCalls, ['landscape', 'portrait']);
    assert.equal(unlockCalls, 1, 'changing orientation releases the old lock first');
    assert.equal(fullscreenOrientationLockedTo, 'portrait');

    lightboxVideo.value = { videoWidth: 1080, videoHeight: 1080 };
    await lockFullscreenOrientation();
    assert.equal(fullscreenOrientationLockedTo, null);
    assert.equal(unlockCalls, 2, 'square video releases the previous lock and leaves orientation alone');
})().catch(error => { console.error(error); process.exit(1); });
"""
    )
    assert "orientation.lock(desired)" in HTML
    assert "fullscreenOrientationForVideo() !== desired" in HTML
    assert "document.fullscreenElement !== stage" in HTML
