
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
