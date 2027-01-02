// SPDX-License-Identifier: GPL-3.0-or-later
use ta_web_tests::*;

fn audio_bubble() -> &'static str {
    cut(
        &HTML,
        r#"<div v-else-if="isAudioFile(msg)""#,
        "<!-- GIFs / Animations",
    )
}

fn bubble_media_rule() -> &'static str {
    cut(&HTML, ".message-bubble img,", "}")
}

fn download_anchor_tag() -> &'static str {
    let bubble = audio_bubble();
    let start = bubble
        .find(r#"<a v-if="!noDownload && getMediaUrl(msg)""#)
        .unwrap();
    &bubble[start..=start + bubble[start..].find('>').unwrap()]
}

#[test]
fn compact_date_helper_reads_the_timestamp_as_utc() {
    let body = setup_slice(&HTML, "const formatShortDate = (dateStr) =>");
    contains(body, &["intlDate(dateStr"]);
    let helper = setup_slice(&HTML, "const intlDate = (dateStr,");
    contains(helper, &["moment.utc(dateStr).tz(viewerTimezone.value)"]);
    excludes(
        &[body, helper].concat(),
        &["Date.parse", "new Date(", "toLocaleDateString"],
    );
}

#[test]
fn helper_is_registered_and_used_in_the_playbar() {
    contains(
        &HTML,
        &[
            "\n                    formatShortDate,\n",
            "{{ formatShortDate(audioTrack.date) }} {{ formatTime(audioTrack.date) }}",
        ],
    );
}

#[test]
fn download_is_a_real_anchor_gated_on_no_download() {
    let bubble = audio_bubble();
    contains(
        bubble,
        &[
            r#"v-if="!noDownload && getMediaUrl(msg)""#,
            r#":href="mediaDownloadUrl(getMediaUrl(msg))""#,
            r#":download="getDocumentDisplayName(msg)""#,
        ],
    );
}

#[test]
fn the_download_flag_joins_a_url_that_has_a_query() {
    let joined = run_setup_helpers(
        &HTML,
        &["const mediaDownloadUrl = (url) =>"],
        r#"["/media/audioChatRef07AB/3_voice", "/media/audioChatRef07AB/3_voice?v=1", ""].map(mediaDownloadUrl)"#,
        "",
    );
    assert_eq!(
        joined,
        json!([
            "/media/audioChatRef07AB/3_voice?download=1",
            "/media/audioChatRef07AB/3_voice?v=1&download=1",
            ""
        ])
    );
}

#[test]
fn the_url_term_of_the_guard_is_load_bearing() {
    let verdicts = run_setup_helpers(
        &HTML,
        &[
            "const getMediaUrl = (msg) =>",
            "const getMediaDisplayName = (media) =>",
            "const getDocumentDisplayName = (msg) =>",
            "const isAudioFile = (msg) =>",
        ],
        r#"[{"id": 1, "media": {"id": "1_voice", "type": "voice", "url": null}}, {"id": 2, "media": {"id": "2_audio", "type": "audio", "file_name": "note.ogg", "url": null}}, {"id": 3, "media": {"id": "3_voice", "type": "voice", "url": "/media/audioChatRef07AB/3_voice"}}].map(m => [isAudioFile(m), getMediaUrl(m)])"#,
        "",
    );
    assert_eq!(
        verdicts,
        json!([
            [true, ""],
            [true, ""],
            [true, "/media/audioChatRef07AB/3_voice"]
        ])
    );
}

#[test]
fn download_is_not_inside_the_sm_only_playbar_group() {
    let bubble = audio_bubble();
    excludes(bubble, &["hidden sm:flex"]);
    let speed_start = HTML
        .find(r#"role="group" :aria-label="t('Playback speed')""#)
        .unwrap();
    let controls = &HTML[speed_start..];
    let button_end = controls.find("</button>").unwrap();
    let speed_body = &controls[..button_end + controls[button_end..].find("</div>").unwrap()];
    excludes(speed_body, &["download"]);
}

#[test]
fn duration_is_rendered_once() {
    let bubble = audio_bubble();
    assert_eq!(
        bubble.matches("formatDuration(msg.media.duration)").count(),
        1
    );
}

#[test]
fn the_anchor_arm_of_the_stretch_rule_excludes_icon_actions() {
    let rule = bubble_media_rule();
    contains(rule, &[".message-bubble a:not(.bubble-icon-action) {"]);
}

#[test]
fn the_download_anchor_opts_out_via_the_icon_action_class() {
    let anchor = download_anchor_tag();
    contains(anchor, &["bubble-icon-action", "w-8", "h-8", "shrink-0"]);
}

#[test]
fn the_player_row_has_no_note_emoji_and_names_only_music() {
    let bubble = cut(
        &HTML,
        r#"<div v-else-if="isAudioFile(msg)""#,
        "<!-- GIFs / Animations",
    );
    excludes(bubble, &["🎵", "from-tg-n800", "shadow-lg"]);
    contains(
        bubble,
        &[
            r#"<div class="voice-title truncate">{{ msg.media?.type === 'voice' ? t('Voice message') : getDocumentDisplayName(msg) }}</div>"#,
            "{{ formatBytes(msg.media.file_size) }}",
        ],
    );
}
