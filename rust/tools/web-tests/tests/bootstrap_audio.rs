// SPDX-License-Identifier: GPL-3.0-or-later
use ta_web_tests::*;

#[test]
fn audio_playback_uses_a_single_shared_element() {
    assert_eq!(HTML.matches("<audio").count(), 0);
    excludes(&HTML, &["<audio controls"]);
    assert_eq!(HTML.matches("new Audio()").count(), 1);
    let audio_branch = excerpt(&HTML, r#"v-else-if="isAudioFile(msg)""#, 2500);
    contains(
        audio_branch,
        &[r#"type="button""#, "playAudioMessage(msg)", ":aria-label="],
    );
}

#[test]
fn audio_engine_and_playbar_live_outside_the_message_loop() {
    let engine_index = HTML.find("const audioEngine = new Audio()").unwrap();
    assert!(engine_index > HTML.find("createApp({").unwrap());
    assert_eq!(HTML.matches(r#"class="audio-playbar"#).count(), 1);
    assert!(
        HTML.find(r#"class="audio-playbar"#).unwrap()
            > HTML.find(r#"<div ref="scrollAnchor">"#).unwrap()
    );
    let playbar_css =
        &HTML[HTML.find(".audio-playbar {").unwrap()..HTML.find(".audio-playbar input").unwrap()];
    let z_index: i32 = between(playbar_css, "z-index:", ";")
        .trim()
        .parse()
        .unwrap();
    assert!((41..=49).contains(&z_index));
    excludes(&HTML, &[r#":class="{ 'audio-player-open'"#]);
    contains(
        &HTML,
        &["document.body.classList.toggle('audio-player-open'"],
    );
}

#[test]
fn audio_playback_rate_survives_a_track_change() {
    let load_body = setup_slice(&HTML, "const loadAudioTrack = (track) =>");
    before(
        load_body,
        "audioEngine.defaultPlaybackRate = rate",
        "audioEngine.src = track.url",
    );
    let meta_body = cut(
        &HTML,
        "audioEngine.addEventListener('loadedmetadata'",
        "audioEngine.addEventListener('timeupdate'",
    );
    contains(meta_body, &["audioEngine.playbackRate = audioTrack.value"]);
}

#[test]
fn audio_ended_advances_and_errors_halt_after_repeated_failures() {
    let ended_body = cut(
        &HTML,
        "audioEngine.addEventListener('ended'",
        "audioEngine.addEventListener('error'",
    );
    contains(
        ended_body,
        &["playNextAudio()", "audioAutoAdvanceHalted.value"],
    );
    let error_body = cut(
        &HTML,
        "audioEngine.addEventListener('error'",
        "const audioMediaSessionActions",
    );
    contains(
        error_body,
        &[
            "handleAudioLoadFailure()",
            "if (!audioAutoAdvanceHalted.value) playNextAudio()",
        ],
    );
    contains(&HTML, &["const AUDIO_MAX_FAILURES = 2"]);
    let failure_body = setup_slice(&HTML, "const handleAudioLoadFailure = () =>");
    contains(
        failure_body,
        &[
            "audioConsecutiveFailures += 1",
            "audioConsecutiveFailures >= AUDIO_MAX_FAILURES",
            "audioAutoAdvanceHalted.value = true",
        ],
    );
}

#[test]
fn audio_play_rejection_distinguishes_blocked_from_aborted() {
    let body = setup_slice(&HTML, "const startAudioPlayback = () =>");
    contains(
        body,
        &[
            "if (name === 'AbortError') return",
            "name === 'NotAllowedError'",
            "audioBlocked.value = true",
            "handleAudioLoadFailure()",
        ],
    );
    contains(&HTML, &["audioStatusMessage"]);
}

#[test]
fn audio_speed_is_persisted_per_media_type() {
    contains(&HTML, &["const audioSpeeds = [0.5, 1, 1.5, 2]"]);
    let key_body = setup_slice(&HTML, "const audioSpeedStorageKey = (kind) =>");
    contains(key_body, &["'audio_speed_voice'", "'audio_speed_music'"]);
    let restore_body = setup_slice(&HTML, "const readStoredAudioSpeed = (kind) =>");
    contains(
        restore_body,
        &["localStorage.getItem(audioSpeedStorageKey(kind))"],
    );
    let set_body = setup_slice(&HTML, "const setAudioSpeed = (rate) =>");
    contains(
        set_body,
        &[
            "localStorage.setItem(audioSpeedStorageKey(kind), String(rate))",
            "audioTrack.value ? audioTrack.value.kind : 'voice'",
        ],
    );
}

#[test]
fn audio_player_is_gated_on_no_download() {
    contains(&HTML, &[r#"v-if="audioTrack && !noDownload""#]);
    let play_body = setup_slice(&HTML, "const playAudioMessage = (msg) =>");
    contains(play_body, &["if (noDownload.value) return"]);
    let load_body = setup_slice(&HTML, "const loadAudioTrack = (track) =>");
    contains(load_body, &["noDownload.value"]);
    let audio_branch = excerpt(&HTML, r#"v-else-if="isAudioFile(msg)""#, 2500);
    contains(audio_branch, &[r#":disabled="noDownload""#]);
}

#[test]
fn audio_media_session_is_feature_detected() {
    contains(
        &HTML,
        &[
            "'mediaSession' in navigator",
            "typeof MediaMetadata !== 'function'",
            "new MediaMetadata(",
        ],
    );
    let actions_body = cut(
        &HTML,
        "const audioMediaSessionActions = {",
        "if ('mediaSession' in navigator) {",
    );
    for action in ["play:", "pause:", "previoustrack:", "nexttrack:"] {
        contains(actions_body, &[action]);
    }
    contains(
        &HTML,
        &[
            "navigator.mediaSession.setActionHandler(action, handler)",
            "navigator.mediaSession.playbackState",
        ],
    );
}

#[test]
fn audio_auto_advance_does_not_drive_pagination() {
    let advance_body = setup_slice(&HTML, "const playAdjacentAudio = (step) =>");
    excludes(advance_body, &["loadMessages", "loadNewerMessages"]);
    contains(advance_body, &["audioQueue.value[index + step]"]);
    let ended_body = cut(
        &HTML,
        "audioEngine.addEventListener('ended'",
        "audioEngine.addEventListener('error'",
    );
    excludes(ended_body, &["loadMessages", "loadNewerMessages"]);
    let queue_body = setup_slice(&HTML, "const buildAudioQueue = (msg) =>");
    contains(
        queue_body,
        &["audioTrackFromMessage(m)", "audioMediaKind(m) === kind"],
    );
}
