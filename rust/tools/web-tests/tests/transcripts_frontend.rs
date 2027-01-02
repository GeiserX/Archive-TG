// SPDX-License-Identifier: GPL-3.0-or-later
use ta_web_tests::*;

fn audio() -> &'static str {
    cut(
        &HTML,
        r#"<div v-else-if="isAudioFile(msg)""#,
        "<!-- GIFs / Animations",
    )
}
fn accessible_toggle(block: &str) {
    let button = cut(block, "<button v-if=", "</button>");
    let id = r#":id="transcriptRegionId(msg)""#;
    let region = after(block, id);
    assert!(button.contains("hasTranscriptButton(msg)"));
    assert!(button.contains(r#"type="button""#));
    assert!(button.contains(r#"@click.stop="pressTranscript(msg)""#));
    assert!(button.contains(r#":aria-expanded="isTranscriptExpanded(msg) ? 'true' : 'false'""#));
    assert!(button.contains(r#":aria-controls="transcriptRegionId(msg)""#));
    assert!(
        button.contains(r#":aria-busy="transcriptStatus(msg) === 'loading' ? 'true' : 'false'""#)
    );
    assert!(button.contains("t('Hide transcript') : t('Show transcript')"));
    assert!(button.contains(r#"class="transcript-loop""#));
    assert!(region.contains(r#"<p class="transcript-text"#));
    assert!(region.contains("transcriptErrorText(msg)"));
    assert!(region.contains(r#"@click.stop="nextTranscript(msg)""#));
    assert_eq!(block.matches(id).count(), 1);
}

#[test]
fn the_audio_bubble_button_is_an_accessible_toggle() {
    let button = cut(
        audio(),
        r#"<button v-if="hasTranscriptButton(msg)""#,
        "</button>",
    );
    assert!(button.contains(r#"type="button""#));
    assert!(button.contains(r#"class="transcript-btn hit-40""#));
    assert!(button.contains(r#":aria-expanded="isTranscriptExpanded(msg) ? 'true' : 'false'""#));
    assert!(button.contains(r#":aria-controls="transcriptRegionId(msg)""#));
    assert!(
        button.contains(r#":aria-busy="transcriptStatus(msg) === 'loading' ? 'true' : 'false'""#)
    );
    assert!(button.contains("t('Hide transcript') : t('Show transcript')"));
    assert!(button.contains(r#"<svg v-else class="transcript-icon""#));
    assert!(button.contains(r#"<svg v-if="isTranscriptExpanded(msg) && transcriptStatus(msg) === 'done'" class="transcript-icon""#));
    assert!(
        button.contains(r#"<span v-if="transcriptStatus(msg) === 'error'" class="transcript-dot""#)
    );
    assert!(!button.contains("A→"));
    assert!(button.contains(r#"class="transcript-loop""#));
    assert!(button.contains(r#"pathLength="100""#));
}

#[test]
fn the_button_sits_on_the_waveform_row_and_the_text_under_it() {
    let bubble = audio();
    let marker = "<!-- The transcript under the row";
    before(bubble, r#"<button v-if="hasTranscriptButton(msg)""#, marker);
    let region = after(bubble, marker);
    excludes(
        cut(region, r#"<p class="transcript-text"#, "</p>"),
        &["line-clamp", "truncate", "max-h-", "Show more"],
    );
    assert!(region.contains(r#":id="transcriptRegionId(msg)""#));
    assert!(region.contains(r#"<p class="transcript-text"#));
    assert!(region.contains("whitespace-pre-wrap"));
    assert!(region.contains("transcriptErrorText(msg)"));
    assert!(!region.contains("<select"));
    assert!(!region.contains(">Transcript</span>"));
    assert!(region.contains(r#"class="transcript-version hit-40""#));
    assert!(
        region.contains("{{ t('Version {version}', { version: transcriptVersionLabel(msg) }) }}")
    );
    assert!(region.contains(r#"class="transcript-body" dir="auto""#));
    assert!(!HTML.contains(r#"<p dir="auto" class="transcript-text"#));
    assert!(!HTML.contains(r#"<p dir="auto" class="transcript-note"#));
}

#[test]
fn the_time_does_not_ride_a_right_to_left_transcript() {
    let rides = cut(
        &HTML,
        "const metaRidesTranscript = (msg) => {",
        "\n                }\n",
    );
    assert!(rides.contains("if (transcriptIsRtl(msg)) return false"));
}

#[test]
fn the_round_video_keeps_its_circle_and_the_button_sits_on_the_corner() {
    let block = cut(
        &HTML,
        r#"<div v-else-if="msg.media?.type === 'video_note' && !msg.mediaPreviewFailed">"#,
        "<!-- Videos - click to open",
    );
    let overlay = cut(block, "transcript-btn--overlay", "</button>");
    assert!(block.contains(r#"v-show="!isTranscriptExpanded(msg)""#));
    assert!(block.contains(r#"class="round-video gif-video cursor-pointer""#));
    assert!(overlay.contains(r#":class="isOwnMessage(msg) ? 'left-1' : 'right-1'""#));
    assert!(overlay.contains(r#":aria-controls="transcriptRegionId(msg)""#));
    assert!(block.contains(r#"v-for="(h, i) in transcriptPlaceholderBars""#));
    assert!(block.contains(r#"<p class="transcript-text"#));
    assert_eq!(block.matches(r#":id="transcriptRegionId(msg)""#).count(), 1);
}

#[test]
fn a_video_carries_the_button_over_the_corner_and_the_text_under_the_player() {
    let block = cut(
        &HTML,
        "<!-- Videos - click to open in lightbox -->",
        "<!-- Stickers",
    );
    accessible_toggle(block);
    let overlay = cut(block, "<button v-if=", "</button>");
    let opener = block
        .find(r#"<button type="button" class="video-open"#)
        .unwrap();
    let opener_end = opener + block[opener..].find("</button>").unwrap();
    let toggle = block.find("<button v-if=").unwrap();
    assert!(opener_end < toggle);
    assert!(
        toggle + block[toggle..].find("</button>").unwrap()
            < block.find(r#":id="transcriptRegionId(msg)""#).unwrap()
    );
    assert!(overlay.contains(r#"class="transcript-btn transcript-btn--overlay hit-40""#));
    assert!(overlay.contains(r#":class="isOwnMessage(msg) ? 'left-1' : 'right-1'""#));
    assert!(block[opener..opener_end].contains(r#"@click="openMedia(msg)""#));
    assert_eq!(block.matches("openMedia(msg)").count(), 1);
}

#[test]
fn a_file_carries_the_button_beside_its_name_and_the_text_under_it() {
    let block = cut(
        &HTML,
        "<!-- Other documents / files -->",
        "<!-- Text with clickable links",
    );
    accessible_toggle(block);
    let link = cut(block, "<a :href=", "</a>");
    assert!(block.contains(r#"<button v-if="hasTranscriptButton(msg)" type="button""#));
    assert!(!link.contains("<button"));
    before(block, "</a>", "<button v-if=");
}

#[test]
fn a_done_transcript_with_no_text_says_no_speech_detected() {
    let count = re(r#"<p class="transcript-text[^\n]*v-if="selectedTranscript\(msg\)\.text"></p>\n *<p v-else class=\"transcript-note italic\">\{\{ t\('No speech detected'\) \}\}</p>"#).find_iter(&HTML).count();
    assert_eq!(count, 4);
    assert_eq!(
        count,
        HTML.matches(r#"class="transcript-text text-sm"#).count()
    );
    assert!(HTML.contains(r#"class="transcript-note">{{ transcriptErrorText(msg) }}</p>"#));
}

#[test]
fn a_polite_live_region_announces_the_result() {
    assert!(HTML.contains(r#"<div class="sr-only" role="status" aria-live="polite" aria-atomic="true">{{ transcriptAnnouncement }}</div>"#));
}

#[test]
fn the_nudge_names_the_variable_and_links_akou() {
    let banner = cut(
        &HTML,
        r#"<div v-if="transcriptNudgeVisible""#,
        "<!-- Pinned Message Banner",
    );
    assert!(banner.contains("Voice messages can be transcribed automatically."));
    assert!(banner.contains("TRANSCRIPTION_URL"));
    assert!(banner.contains(r#"href="https://github.com/GeiserX/akou""#));
    assert!(banner.contains(r#"@click="dismissTranscriptNudge""#));
}

#[test]
fn the_header_toggle_and_the_settings_row() {
    let toggle = cut(
        &HTML,
        r#"<button v-if="transcriptionState.enabled""#,
        "</button>",
    );
    assert!(toggle.contains(r#"@click="toggleExpandAllTranscripts""#));
    assert!(toggle.contains(":aria-pressed="));
    assert!(toggle.contains("t('Collapse all transcripts') : t('Expand all transcripts')"));
    assert!(
        HTML.contains(r#"<span v-else class="tg-row-value">{{ transcriptionSettingText }}</span>"#)
    );
    assert!(HTML.contains(r#"class="tg-row-value text-tg-accent-soft hover:underline">{{ transcriptionSettingText }}</a>"#));
    assert!(HTML.contains(r#":href="TRANSCRIPTION_DOCS_URL""#));
}

#[test]
fn the_button_styles_read_theme_tokens() {
    let css = cut(
        &HTML,
        ".transcript-btn {",
        "@media (prefers-reduced-motion: reduce)",
    );
    assert!(!re(r"#[0-9a-fA-F]{3,6}\b").is_match(css));
    assert!(css.contains("color: rgb(var(--tg-quote));"));
    assert!(css.contains("background: var(--tg-quote-bg);"));
    assert!(css.contains("color: var(--tg-media-meta-fg);"));
    assert!(css.contains("background: var(--tg-media-meta-bg);"));
}

fn exported(names: &[&str]) {
    let returned = HTML.rsplit_once("return {").unwrap().1;
    for name in names {
        assert!(
            returned.contains(&format!("                    {name},\n")),
            "{name}"
        );
    }
}
fn stored(body: &str, store: Value) {
    let prelude =
        r#"
"use strict";
const assert = require('node:assert/strict');
const ref = value => ({ value });
const computed = getter => ({ get value() { return getter(); } });
const stored = new Map(Object.entries(__STORED__));
const localStorage = { getItem: k => stored.has(k) ? stored.get(k) : null, setItem: (k, v) => stored.set(k, String(v)) };
const messages = ref([]);
const messageHighlight = ref(null);
const mediaGalleryItems = ref([]);
const selectedChat = ref({ ref: 'refA' });
const userRole = ref('master');
const toasts = [];
const showToast = message => toasts.push(message);
const t = (key, params) => key.replace(/\{(\w+)\}/g, (match, name) => params && params[name] != null ? String(params[name]) : match);
const requests = [];
let respond = () => ({ ok: true, json: async () => ({}) });
const fetch = async (url, init) => { requests.push([url, (init && init.method) || 'GET']); return respond(url, init); };
const sleep = ms => new Promise(resolve => setTimeout(resolve, ms));
const done = (id, extra = {}) => ({ id, status: 'done', text: `text ${id}`, source: 'akou', engine_name: 'akou',
    models: ['parakeet-v3'], preset: 'auto', language: 'es', completed_at: '2026-01-02T03:04:05', ...extra });
const voice = (id, transcripts) => ({ id, media: { id: `${id}_voice`, type: 'voice', transcripts } });
"#.replace("__STORED__", &dumps(&store));
    let block = cut(
        &HTML,
        "                // Voice transcripts (docs/TRANSCRIPTION.md",
        "                // End of the voice transcript block.\n",
    );
    let drive = format!(
        ";(async () => {{\n{body}\n}})().catch(e => {{ console.error(e); process.exit(1); }});"
    );
    run_node(&[prelude.as_str(), block, &drive].join("\n"), None);
}
fn transcript(body: &str) {
    stored(body, json!({}));
}

#[test]
fn the_setup_returns_what_the_markup_uses() {
    exported(&[
        "transcriptionState",
        "transcriptionSettingText",
        "transcriptPlaceholderBars",
        "transcriptAnnouncement",
        "transcriptRegionId",
        "hasTranscriptButton",
        "transcriptStatus",
        "isTranscriptExpanded",
        "showTranscriptText",
        "selectedTranscript",
        "doneTranscripts",
        "pickTranscript",
        "transcriptCaption",
        "transcriptTitle",
        "transcriptErrorText",
        "transcriptHtml",
        "pressTranscript",
        "transcriptsExpandedForChat",
        "toggleExpandAllTranscripts",
        "transcriptNudgeVisible",
        "dismissTranscriptNudge",
    ]);
}

cases!(
    transcript,
    the_states_follow_the_design_table(concat!(
        r"
            const none = voice(1, [])
            assert.equal(hasTranscriptButton(none), false, 'feature off: no button')
            transcriptionState.value = { enabled: true, configured: false }
            assert.equal(hasTranscriptButton(none), true)
            assert.equal(transcriptStatus(none), 'unconfigured')
            transcriptionState.value = { enabled: true, configured: true }
            assert.equal(transcriptStatus(none), 'none')
            transcriptionState.value = { enabled: true, configured: false }
            const stuck = voice(11, [{ id: 12, status: 'queued' }])
            assert.equal(transcriptStatus(stuck), 'unconfigured', 'no stroke on a row that cannot move')
            assert.equal(transcriptStatus(voice(12, [{ id: 13, status: 'queued' }, done(4)])), 'done')
            transcriptionState.value = { enabled: true, configured: true }
            assert.equal(transcriptStatus(stuck), 'loading')
            assert.equal(transcriptStatus(voice(2, [{ id: 5, status: 'queued' }])), 'loading')
            assert.equal(transcriptStatus(voice(3, [{ id: 5, status: 'running' }, done(4)])), 'loading')
            assert.equal(transcriptStatus(voice(4, [done(4)])), 'done')
            assert.equal(transcriptStatus(voice(5, [{ id: 6, status: 'failed', error: 'submit_failed' }, done(4)])), 'done')
            const skipped = voice(6, [{ id: 7, status: 'skipped', error: 'longer than the 1800 second limit' }])
            assert.equal(transcriptStatus(skipped), 'error')
            assert.equal(transcriptErrorText(skipped), 'Longer than the 30 minute limit')
            assert.equal(transcriptErrorText(voice(7, [{ id: 8, status: 'failed', error: 'file_missing' }])), 'The audio file is missing')
            // Every media with sound shows the button before any row exists.
            assert.equal(hasTranscriptButton({ id: 8, media: { id: '8_audio', type: 'audio' } }), true)
            assert.equal(hasTranscriptButton({ id: 9, media: { id: '9_video', type: 'video' } }), true)
            assert.equal(hasTranscriptButton({ id: 14, media: { id: '14_document', type: 'document', mime_type: 'audio/flac' } }), true)
            assert.equal(hasTranscriptButton({ id: 15, media: { id: '15_document', type: 'document', mime_type: 'Video/x-matroska' } }), true)
            // No sound, no button: a PDF, a document with no mime type, a GIF-style clip.
            assert.equal(hasTranscriptButton({ id: 16, media: { id: '16_document', type: 'document', mime_type: 'application/pdf' } }), false)
            assert.equal(hasTranscriptButton({ id: 17, media: { id: '17_document', type: 'document' } }), false)
            assert.equal(hasTranscriptButton({ id: 18, media: { id: '18_animation', type: 'animation' } }), false)
            // A row found another way still shows, whatever the type.
            assert.equal(hasTranscriptButton({ id: 19, media: { id: '19_photo', type: 'photo', transcripts: [done(1)] } }), true)
            assert.equal(hasTranscriptButton({ id: 10, media: { id: '10_video_note', type: 'video_note' } }), true)
            // A no-download login reads no transcript; the routes would answer 403.
            assert.equal(hasTranscriptButton({ id: 13, media: { id: '13_voice', type: 'voice', no_download: true } }), false)
",
        "            "
    )),
    a_right_to_left_transcript_is_told_apart_by_its_first_letter(concat!(
        r"
            assert.equal(transcriptIsRtl(voice(1, [done(1, { text: 'مرحبا، الخريطة على الثلاجة 12' })])), true)
            assert.equal(transcriptIsRtl(voice(2, [done(2, { text: '12 שלום עולם' })])), true, 'digits carry no direction')
            assert.equal(transcriptIsRtl(voice(3, [done(3, { text: 'The trail map is on the fridge' })])), false)
            assert.equal(transcriptIsRtl(voice(4, [done(4, { text: '— ¿Dónde está? مرحبا' })])), false, 'the first letter decides')
            assert.equal(transcriptIsRtl(voice(5, [done(5, { text: '' })])), false)
            assert.equal(transcriptIsRtl(voice(6, [])), false)
",
        "            "
    )),
    two_speakers_read_as_turns_and_the_text_stays_escaped(concat!(
        r#"
            transcriptionState.value = { enabled: true, configured: true }
            const turns = [{ speaker: 1, text: 'hola <b>tú</b>' }, { speaker: 2, text: "qué tal & 'bien'" },
                { speaker: 1, text: 'vale' }]
            const two = voice(1, [done(4, { text: 'hola <b>tú</b> qué tal vale', turns })])
            assert.equal(transcriptHtml(two), [
                '<span class="text-xs font-bold">Speaker 1:</span> hola &lt;b&gt;tú&lt;/b&gt;',
                '<span class="text-xs font-bold">Speaker 2:</span> qué tal &amp; &#39;bien&#39;',
                '<span class="text-xs font-bold">Speaker 1:</span> vale',
            ].join('\n'))
            // One speaker, or no turns at all: the plain text, escaped, as before.
            const one = voice(2, [done(5, { text: 'solo <i>yo</i>', turns: null })])
            assert.equal(transcriptHtml(one), 'solo &lt;i&gt;yo&lt;/i&gt;')
            // A leading turn with no speaker carries no label.
            const unlabelled = voice(3, [done(6, { turns: [{ speaker: null, text: 'eh' }, { speaker: 1, text: 'sí' },
                { speaker: 2, text: 'no' }] })])
            assert.ok(transcriptHtml(unlabelled).startsWith('eh\n<span class="text-xs font-bold">Speaker 1:</span> sí'))
"#,
        "            "
    )),
    expand_all_is_per_chat_remembered_and_wins_over_hand_set_states(concat!(
        r"
            transcriptionState.value = { enabled: true, configured: true }
            const a = voice(1, [done(4)]), b = voice(2, [done(5)])
            await pressTranscript(a)
            await pressTranscript(a)
            assert.equal(isTranscriptExpanded(a), false)
            toggleExpandAllTranscripts()
            assert.equal(transcriptsExpandedForChat(), true)
            assert.equal(isTranscriptExpanded(a), true, 'the toggle clears the hand-set close')
            assert.equal(isTranscriptExpanded(b), true)
            assert.deepEqual(JSON.parse(stored.get('transcriptExpandAll')), { refA: true })
            await pressTranscript(b)
            assert.equal(isTranscriptExpanded(b), false, 'one message can still be closed by hand')
            selectedChat.value = { ref: 'refB' }
            assert.equal(transcriptsExpandedForChat(), false)
            assert.equal(isTranscriptExpanded(a), false)
",
        "            "
    )),
    asking_now_posts_once_holds_loading_and_opens_when_the_row_is_done(concat!(
        r"
            transcriptionState.value = { enabled: true, configured: true }
            const msg = voice(3, [])
            messages.value = [msg]
            respond = (url, init) => ({ ok: true, json: async () => (init && init.method === 'POST')
                ? { id: 11, status: 'queued' } : [done(11)] })
            const started = Date.now()
            const pressing = pressTranscript(msg)
            assert.equal(transcriptStatus(msg), 'loading', 'loading shows at once')
            await pressing
            assert.ok(Date.now() - started >= 340, 'loading lasts at least 350 ms')
            assert.deepEqual(requests, [['/api/chats/refA/media/3_voice/transcripts', 'POST']])
            assert.equal(transcriptStatus(msg), 'loading', 'the queued row keeps the stroke')
            assert.equal(msg.media.transcripts[0].id, 11)
            await pressTranscript(msg)
            assert.equal(requests.length, 1, 'no second ask while one is open')
            // The realtime frame refetches the rows; the bubble opens and says so.
            await refreshTranscripts(msg)
            assert.equal(transcriptStatus(msg), 'done')
            assert.equal(isTranscriptExpanded(msg), true)
            assert.equal(msg.media.transcript.id, 11)
            await sleep(80)
            assert.equal(transcriptAnnouncement.value, 'Transcript ready')
",
        "            "
    )),
    a_failed_ask_says_so_and_leaves_the_bubble_as_it_was(concat!(
        r"
            transcriptionState.value = { enabled: true, configured: true }
            const msg = voice(3, [])
            respond = () => ({ ok: false, status: 404, json: async () => ({}) })
            await pressTranscript(msg)
            assert.deepEqual(toasts, ['Could not ask for a transcript'])
            assert.equal(transcriptStatus(msg), 'none')
",
        "            "
    )),
    attribution_picker_and_settings_row(concat!(
        r"
            transcriptionState.value = { enabled: true, configured: true }
            const msg = voice(1, [done(9), { id: 8, status: 'failed' },
                done(7, { source: 'openai', engine_name: 'speaches', models: ['whisper-1'], language: 'en', completed_at: '2026-01-01T00:00:00' })])
            assert.deepEqual(doneTranscripts(msg).map(r => r.id), [9, 7])
            assert.equal(selectedTranscript(msg).id, 9, 'the newest done row is the default')
            assert.deepEqual(transcriptCaption(msg),
                { engine: 'akou', link: 'https://github.com/GeiserX/akou', rest: ['parakeet-v3', 'es', '2026-01-02'] })
            assert.equal(transcriptTitle(msg), 'Transcribed by akou · parakeet-v3 · es · 2026-01-02')
            pickTranscript(msg, '7')
            assert.equal(selectedTranscript(msg).id, 7)
            assert.deepEqual(transcriptCaption(msg), { engine: 'speaches', link: null, rest: ['whisper-1', 'en', '2026-01-01'] })

            assert.equal(transcriptionSettingText.value, 'Server not found yet')
            transcriptionState.value = { enabled: true, configured: true, server_name: 'akou', server_version: '0.2.0' }
            assert.equal(transcriptionSettingText.value, 'akou 0.2.0')
            transcriptionState.value = { enabled: true, configured: false }
            assert.equal(transcriptionSettingText.value, 'No server set')
            transcriptionState.value = { enabled: false, configured: false }
            assert.equal(transcriptionSettingText.value, 'Off')
",
        "            "
    )),
    a_chat_switch_during_a_request_never_writes_into_the_other_chat(concat!(
        r"
            transcriptionState.value = { enabled: true, configured: true }
            const inA = voice(7, []), inB = voice(7, [])
            let release
            const held = body => new Promise(resolve => { release = () => resolve({ ok: true, json: async () => body }) })
            const switchChat = () => { selectedChat.value = { ref: 'refB' }; messages.value = [inB] }

            messages.value = [inA]
            respond = () => held([done(21, { text: 'chat A words' })])
            const refreshing = refreshTranscripts(inA)
            switchChat()
            release()
            await refreshing
            assert.deepEqual(inB.media.transcripts, [])
            assert.equal(inB.media.transcript, undefined)

            selectedChat.value = { ref: 'refA' }
            messages.value = [inA]
            respond = () => held({ id: 22, status: 'queued' })
            const pressing = pressTranscript(inA)
            switchChat()
            release()
            await pressing
            assert.deepEqual(inB.media.transcripts, [])
            assert.equal(transcriptStatus(inB), 'none')
            assert.deepEqual(toasts, [])
",
        "            "
    )),
    a_refused_ask_shows_the_servers_reason(concat!(
        r"
            transcriptionState.value = { enabled: true, configured: true }
            const msg = voice(3, [])
            messages.value = [msg]
            respond = () => ({ ok: false, status: 409, json: async () => ({ detail: 'Not downloaded yet' }) })
            await pressTranscript(msg)
            assert.deepEqual(toasts, ['Not downloaded yet'])
            assert.equal(transcriptStatus(msg), 'none', 'no row, no stroke')
            respond = () => ({ ok: false, status: 500, json: async () => ({ detail: 'Internal server error' }) })
            await pressTranscript(msg)
            assert.deepEqual(toasts, ['Not downloaded yet', 'Could not ask for a transcript'])
            // Past the ask limits: the server's polite reason, not the generic line.
            const slow = 'Too many transcript requests. Try again in 4 minutes.'
            respond = () => ({ ok: false, status: 429, json: async () => ({ detail: slow }) })
            await pressTranscript(msg)
            assert.deepEqual(toasts.slice(-1), [slow])
            assert.equal(transcriptStatus(msg), 'none', 'a refused press leaves the bubble as it was')
",
        "            "
    )),
    the_voice_tab_shows_the_first_line_and_filters_by_transcript(concat!(
        r"
            const item = (id, file_name, transcripts) => ({ id, file_name, transcripts,
                transcript: transcripts.find(row => row.status === 'done') || null })
            const a = item('1_voice', 'a.ogg', [done(3, { text: '\n  Harbour at nine  \nsecond line' })])
            const b = item('2_voice', 'Harbour.ogg', [])
            const c = item('3_voice', 'c.ogg', [{ id: 4, status: 'failed', text: 'harbour' }, done(2, { text: 'older NINE take' })])
            const d = item('4_voice', 'd.ogg', [done(5, { text: 'unrelated' })])
            assert.equal(galleryTranscriptLine(a), 'Harbour at nine')
            assert.equal(galleryTranscriptLine(b), '')
            mediaGalleryItems.value = [a, b, c, d]
            assert.deepEqual(galleryVoiceItems.value.map(i => i.id), ['1_voice', '2_voice', '3_voice', '4_voice'])
            // File name or a finished transcript; a failed row's text is not a transcript.
            mediaGalleryFilter.value = '  harbour '
            assert.deepEqual(galleryVoiceItems.value.map(i => i.id), ['1_voice', '2_voice'])
            // Any finished row counts, not only the newest.
            mediaGalleryFilter.value = 'nine'
            assert.deepEqual(galleryVoiceItems.value.map(i => i.id), ['1_voice', '3_voice'])
",
        "            "
    )),
    a_transcript_hit_opens_the_bubble_until_pressed(concat!(
        r"
            transcriptionState.value = { enabled: true, configured: true }
            const hit = voice(1, [done(4)]), other = voice(2, [done(5)])
            assert.equal(isTranscriptExpanded(hit), false)
            // A global hit found in the transcript opens only the row it landed on.
            messageHighlight.value = { query: 'harbour', messageId: 1, transcript: true }
            assert.equal(isTranscriptExpanded(hit), true)
            assert.equal(isTranscriptExpanded(other), false)
            // A global hit found in the message text opens nothing.
            messageHighlight.value = { query: 'harbour', messageId: 1 }
            assert.equal(isTranscriptExpanded(hit), false)
            // The in-chat filter opens every row the server marked.
            messageHighlight.value = { query: 'harbour', messageId: null }
            hit.matched_in = 'transcript'
            other.matched_in = 'message'
            assert.equal(isTranscriptExpanded(hit), true)
            assert.equal(isTranscriptExpanded(other), false)
            // A press closes it for this search; the next search opens it again.
            await pressTranscript(hit)
            assert.equal(isTranscriptExpanded(hit), false)
            messageHighlight.value = { query: 'harbou', messageId: null }
            assert.equal(isTranscriptExpanded(hit), true)
            // No search: the remembered state rules again.
            messageHighlight.value = null
            assert.equal(isTranscriptExpanded(hit), false)
            assert.equal(requests.length, 0)
",
        "            "
    )),
);

#[test]
fn the_bubble_rule_is_the_drains_rule() {
    let always = ["voice", "video_note", "audio", "video"];
    assert_eq!(
        rust_strings("ta-transcription/src/contract.rs", "TRANSCRIBABLE_TYPES"),
        ["voice", "video_note", "audio", "video", "document"]
    );
    let mut media = Vec::new();
    let mut expected = Vec::new();
    for kind in always
        .into_iter()
        .chain(["document", "animation", "photo", "sticker"])
    {
        for mime in [
            None,
            Some("audio/ogg"),
            Some("Audio/FLAC"),
            Some("video/x-matroska"),
            Some("application/pdf"),
            Some("image/png"),
            Some(""),
        ] {
            let id = media.len();
            media.push(
                json!({"id":id,"media":{"id":format!("{id}_x"),"type":kind,"mime_type":mime}}),
            );
            expected.push(
                always.contains(&kind)
                    || (kind == "document"
                        && matches!(mime, Some("audio/ogg" | "Audio/FLAC" | "video/x-matroska"))),
            );
        }
    }
    assert!(expected.contains(&true) && expected.contains(&false));
    transcript(&format!(
        "\n            transcriptionState.value = {{ enabled: true, configured: true }}\n            const media = {}\n            assert.deepEqual(media.map(hasTranscriptButton), {})\n            ",
        dumps(&json!(media)),
        dumps(&json!(expected))
    ));
}

#[test]
fn open_state_is_remembered_per_message_and_survives_a_reload() {
    transcript(concat!(
        r"
            transcriptionState.value = { enabled: true, configured: true }
            const a = voice(1, [done(4)]), b = voice(2, [done(5)])
            assert.equal(isTranscriptExpanded(a), false)
            await pressTranscript(a)
            assert.equal(isTranscriptExpanded(a), true)
            assert.equal(isTranscriptExpanded(b), false)
            assert.equal(showTranscriptText(a), true)
            assert.deepEqual(JSON.parse(stored.get('transcriptOpen')), { 'refA:1': true })
            await pressTranscript(a)
            assert.equal(isTranscriptExpanded(a), false)
            assert.equal(requests.length, 0, 'a done bubble toggles without a request')
            // The same message id in another chat is another message.
            await pressTranscript(a)
            selectedChat.value = { ref: 'refB' }
            assert.equal(isTranscriptExpanded(a), false)
",
        "            "
    ));
    stored(
        concat!(
            r"
            transcriptionState.value = { enabled: true, configured: true }
            assert.equal(isTranscriptExpanded(voice(1, [done(4)])), true, 'restored from localStorage')
            assert.equal(isTranscriptExpanded(voice(1, [])), false, 'nothing to show without a done row')
",
            "            "
        ),
        json!({"transcriptOpen":dumps(&json!({"refA:1":true}))}),
    );
}

#[test]
fn the_open_state_map_keeps_the_most_recent_500_entries() {
    let mut old = json!({});
    for n in 0..600 {
        old[format!("refA:{n}")] = json!(true);
    }
    stored(
        concat!(
            r"
            transcriptionState.value = { enabled: true, configured: true }
            // Pressing an old entry again makes it the newest one.
            await pressTranscript(voice(5, [done(4)]))
            const kept = JSON.parse(stored.get('transcriptOpen'))
            const keys = Object.keys(kept)
            assert.equal(keys.length, 500)
            assert.equal(keys[keys.length - 1], 'refA:5')
            assert.equal(kept['refA:5'], false)
            assert.equal(keys[0], 'refA:101', 'the oldest entries went first')
            assert.equal('refA:100' in kept, false)
            assert.equal(Object.keys(transcriptOpen.value).length, 500)
",
            "            "
        ),
        json!({"transcriptOpen":dumps(&old)}),
    );
}

#[test]
fn the_nudge_shows_for_a_voice_message_and_the_button_reopens_it() {
    transcript(concat!(
        r"
            transcriptionState.value = { enabled: true, configured: false }
            assert.equal(transcriptNudgeVisible.value, false, 'no voice message on screen')
            messages.value = [{ id: 7, media: { id: '7_video_note', type: 'video_note' } }, { id: 8, media: { id: '8_video', type: 'video' } }]
            assert.equal(transcriptNudgeVisible.value, false, 'only a voice message, the default type, shows it')
            messages.value = [voice(1, [])]
            assert.equal(transcriptNudgeVisible.value, true)
            dismissTranscriptNudge()
            assert.equal(transcriptNudgeVisible.value, false)
            assert.equal(stored.get('transcriptNudgeDismissed'), '1')
            await pressTranscript(messages.value[0])
            assert.equal(transcriptNudgeVisible.value, true, 'the unconfigured button opens the nudge')
            assert.equal(requests.length, 0, 'and asks nothing')
            dismissTranscriptNudge()
            const failed = voice(2, [{ id: 3, status: 'failed', error: 'submit_failed' }, { id: 2, status: 'queued' }])
            await pressTranscript(failed)
            assert.equal(transcriptNudgeVisible.value, true, 'a failed or stuck bubble opens it too')
            assert.equal(requests.length, 0)
            transcriptionState.value = { enabled: true, configured: true }
            assert.equal(transcriptNudgeVisible.value, false)
            transcriptionState.value = { enabled: false, configured: false }
            assert.equal(transcriptNudgeVisible.value, false)
",
        "            "
    ));
    stored(
        concat!(
            r"
            transcriptionState.value = { enabled: true, configured: false }
            messages.value = [voice(1, [])]
            assert.equal(transcriptNudgeVisible.value, false, 'dismissed stays dismissed')
",
            "            "
        ),
        json!({"transcriptNudgeDismissed":"1"}),
    );
}

#[test]
fn only_the_owner_is_told_how_to_set_transcription_up() {
    for role in ["viewer", "token", ""] {
        transcript(
            &[
                "\n                userRole.value = ",
                &dumps(&json!(role)),
                concat!(
                    r"
                transcriptionState.value = { enabled: true, configured: false }
                messages.value = [voice(1, [])]
                assert.equal(transcriptNudgeVisible.value, false, 'the setup banner is for the owner')
                await pressTranscript(messages.value[0])
                assert.equal(transcriptNudgeVisible.value, false, 'a press opened the setup banner')
                assert.deepEqual(toasts, ['Transcription is not set up on this archive.'])
                assert.equal(requests.length, 0)
",
                    "                "
                ),
            ]
            .concat(),
        );
    }
}

#[test]
fn the_voice_filter_starts_empty_when_the_gallery_opens_in_another_chat() {
    transcript(concat!(
        r"
            resetGalleryFilterForChat('refA')
            mediaGalleryFilter.value = 'harbour'
            resetGalleryFilterForChat('refA')
            assert.equal(mediaGalleryFilter.value, 'harbour', 'reopened in the same chat: kept')
            resetGalleryFilterForChat('refB')
            assert.equal(mediaGalleryFilter.value, '', 'opened in another chat: cleared')
",
        "            "
    ));
    let opened = cut(
        &HTML,
        "watch(showMediaGallery, async (val) => {",
        "} else {",
    );
    assert!(opened.contains("resetGalleryFilterForChat(selectedChat.value?.ref ?? null)"));
}

#[test]
fn the_markup_uses_what_the_setup_returns() {
    let voice_tab = cut(
        &HTML,
        r#"<template v-else-if="mediaGalleryTab === 'voice'">"#,
        "</template>",
    );
    exported(&[
        "mediaGalleryFilter",
        "galleryVoiceItems",
        "galleryTranscriptLine",
    ]);
    assert!(voice_tab.contains(r#"v-for="item in galleryVoiceItems""#));
    assert!(voice_tab.contains(r#"v-model="mediaGalleryFilter""#));
    assert!(voice_tab.contains("galleryTranscriptLine(item)"));
    assert!(HTML.contains("const CHANGE_PILL_WORDS = { deleted: 'Deleted', edited: 'Edited', transcript: 'Transcribed', reaction: 'Reaction taken back' }"));
    assert!(HTML.contains(
        r#"<div v-if="card.kind === 'transcript'" class="flex items-center gap-2.5 mb-1.5">"#
    ));
}

#[test]
fn the_marks_reach_the_transcript_text() {
    let opener = cut(
        &HTML,
        "const openMessageSearchResult",
        "\n                }\n",
    );
    assert_eq!(HTML.matches(r#"class="transcript-text text-sm text-tg-ink whitespace-pre-wrap" v-html="transcriptHtml(msg)""#).count(),4);
    assert!(!HTML.contains("{{ selectedTranscript(msg).text }}"));
    assert_eq!(
        HTML.matches("querySelectorAll('.message-text, .transcript-text')")
            .count(),
        2
    );
    assert!(opener.contains("row.matched_in === 'transcript'"));
    assert!(opener.contains("{ query, messageId: row.id, transcript: true }"));
}

#[test]
fn a_transcript_hit_says_why_it_matched_in_the_sidebar() {
    let row = cut(
        &HTML,
        r#"<span dir="auto" v-html="searchSnippetHtml(row.text)"></span>"#,
        "</p>",
    );
    assert!(row.contains(r#"<span v-if="row.matched_in === 'transcript'""#));
    assert!(row.contains("Matched in the transcript"));
}

#[test]
fn the_template_fetches_the_rows_on_a_transcript_frame() {
    before(&HTML, "case 'reaction':", "case 'transcript':");
    let block = cut(&HTML, "case 'transcript':", "case 'delete':");
    contains(block, &["refreshTranscripts(transcriptMsg)"]);
    assert!(!block.contains("data.media_id"));
    let helper = cut(&HTML, "const transcriptsUrl = ", "const pressTranscript = ");
    assert!(
        helper
            .contains("/api/chats/\x24{encodeURIComponent(selectedChat.value?.ref || '')}/media/")
    );
    assert!(
        after(&HTML, "const storeTranscriptRows = ").contains("target.media.transcripts = rows")
    );
}
