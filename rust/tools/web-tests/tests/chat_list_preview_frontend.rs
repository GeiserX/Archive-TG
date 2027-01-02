// SPDX-License-Identifier: GPL-3.0-or-later
use ta_web_tests::*;

fn words(previews: Value) -> Value {
    run_setup_helpers(
        &HTML,
        &[
            "const SERVICE_PREDICATES = {",
            "const SERVICE_TITLE_PREDICATES = {",
            "const SERVICE_UNKNOWN_SUBJECT = {",
            "const serviceRawData = (msg) =>",
            "const serviceActionType = (msg) =>",
            "const serviceActorIsSender = (msg) =>",
            "const serviceMessagePredicate = (msg) =>",
            "const serviceMessageView = (msg) =>",
            "const CHAT_PREVIEW_WORDS = {",
            "const chatPreviewText = (preview) =>",
        ],
        &format!("{}.map(chatPreviewText)", dumps(&previews)),
        r"const getSenderName = () => { throw new Error('a preview has no sender to look up') }
const t = (key, params) => key.replace(/\{(\w+)\}/g, (match, name) => params && params[name] != null ? String(params[name]) : match)
",
    )
}

#[test]
fn text_shows_as_sent() {
    assert_eq!(
        words(json!([{"kind":"text","text":"See you at seven"}])),
        json!(["See you at seven"])
    );
}

#[test]
fn caption_wins_over_media_word() {
    assert_eq!(
        words(json!([{"kind":"photo","text":"Top of the pass"}])),
        json!(["Top of the pass"])
    );
}

#[test]
fn media_without_text_has_a_name() {
    let kinds = [
        "photo",
        "video",
        "voice",
        "video_note",
        "document",
        "sticker",
        "geo",
        "contact",
        "venue",
    ];
    assert_eq!(
        words(json!(kinds.map(|kind| json!({"kind":kind,"text":null})))),
        json!([
            "Photo",
            "Video",
            "Voice message",
            "Video message",
            "File",
            "Sticker",
            "Location",
            "Contact",
            "Location"
        ])
    );
}

#[test]
fn poll_shows_question_after_chart_mark() {
    assert_eq!(
        words(json!([{"kind":"poll","text":"Which trail next?"},{"kind":"poll","text":null}])),
        json!(["📊 Which trail next?", "Poll"])
    );
}

#[test]
fn service_row_without_a_sentence_uses_its_action() {
    let previews = json!([
        {"kind":"service","text":null,"action":"chat_edit_photo"},
        {"kind":"service","text":null,"action":"chat_edit_title","action_title":"Trail Crew"},
        {"kind":"service","text":null,"action":"something_new"},
        {"kind":"service","text":"Esme left the group"}
    ]);
    assert_eq!(
        words(previews),
        json!([
            "Someone changed the group photo",
            "Someone changed the group name to \"Trail Crew\"",
            "Service message",
            "Esme left the group"
        ])
    );
}

#[test]
fn unknown_or_hostile_kinds_never_read_the_prototype() {
    assert_eq!(
        words(json!([{"kind":"constructor","text":null},{"kind":"message","text":null},null])),
        json!(["Message", "Message", ""])
    );
}
