
"use strict";
const assert = require('node:assert/strict');
const ref = value => ({ value });
const computed = getter => ({ get value() { return getter(); } });
const nextTick = fn => { if (fn) fn(); };
const toasts = [];
const showToast = (message, ms) => toasts.push(message);
const listeners = { keydown: [], pointermove: [], pointerup: [], pointercancel: [] };
let dialogOpen = false;
const bodyClasses = new Set();
const document = {
    addEventListener: (type, fn) => listeners[type].push(fn),
    removeEventListener: (type, fn) => { listeners[type] = listeners[type].filter(f => f !== fn); },
    querySelector: () => dialogOpen ? {} : null,
    body: { classList: { add: c => bodyClasses.add(c), remove: c => bodyClasses.delete(c), contains: c => bodyClasses.has(c) } },
    documentElement: { dir: 'ltr' },
};
const window = {
    innerWidth: 1400,
    // A media query answers from the same width the test sets.
    matchMedia: (query) => ({ get matches() { return window.innerWidth <= parseInt(query.split('max-width:')[1], 10); } }),
};
const stored = new Map();
const localStorage = { getItem: k => stored.has(k) ? stored.get(k) : null, setItem: (k, v) => stored.set(k, String(v)) };
const messages = ref([]);
const messagesContainer = ref(null);
const selectedChat = ref({ ref: 'c1', type: 'group', id: -100123 });
const userRole = ref('master');
const albums = new Map();
const getAlbumForMessage = msg => albums.get(msg.id) || null;
const formatBytes = bytes => `${bytes} B`;
const formatCount = n => Number(n || 0).toLocaleString('en-US');
const t = key => key;
const plural = (count, one, many) => (Number(count) === 1 ? one : many).replace('{count}', formatCount(count));
const isDeletedChat = chat => !!chat.deleted;
const getMediaUrl = msg => msg.media?.url || '';
const formatDuration = s => `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`;
const mediaGalleryTab = ref('photos');
const showMediaGallery = ref(false);
const tabSwitches = [];
const switchMediaTab = id => { mediaGalleryTab.value = id; tabSwitches.push(id); };
const lightboxOpen = ref(false);
const watchers = [];
const watch = (source, fn) => watchers.push({ source, fn });
const windowListeners = [];
window.addEventListener = (type, fn) => windowListeners.push([type, fn]);
const requests = [];
let fetchOk = true;
const fetch = async (url, init) => { requests.push([url, init && init.method]); return { ok: fetchOk, status: fetchOk ? 200 : 500 }; };
let clipboardOk = true;
const navigator = { clipboard: { writeText: async text => { if (!clipboardOk) throw new Error('denied'); navigator.written = text; } } };
const noEvent = { target: { closest: () => null } };
const messageSearchQuery = ref('');
const chatSearchHits = ref([]);
const deletedOnly = ref(false);
const editedOnly = ref(false);
let messageSearchNavSeq = 0;
const messageSearchIndex = ref(0);
const messageHighlight = ref(null);
const rowsIn = ids => ({ querySelectorAll: () => ids.map(id => ({ dataset: { msgId: String(id) }, scrollIntoView() { scrolled.push(id); } })) });
const scrolled = [];
