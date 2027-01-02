// SPDX-License-Identifier: GPL-3.0-or-later
use ta_web_tests::*;

fn chat_header_info_button() -> &'static str {
    let header = &HTML[HTML.find("<!-- Chat Header -->").unwrap()
        ..HTML
            .find(r#"<div class="flex items-center gap-0.5 min-w-0">"#)
            .unwrap()];
    cut(
        header,
        r#"<button type="button" @click="openChatInfo($event)""#,
        "</button>",
    )
}

#[test]
fn sender_details_dialog_shows_a_large_avatar() {
    let body = cut(&HTML, r#"<section ref="senderInfoDialog""#, "</section>");
    contains(body, &["w-20 h-20 rounded-full"]);
    before(
        body,
        "w-20 h-20 rounded-full",
        r#"<div class="tg-dialog-body mt-2">"#,
    );
    contains(
        body,
        &[
            r#"v-if="senderInfoMessage.sender_avatar_url""#,
            r#"@error="senderInfoMessage.sender_avatar_url = null""#,
            "getSenderInitials(senderInfoMessage)",
            "getAvatarFill(senderInfoMessage)",
        ],
    );
    let avatar = &body[body.find("w-20 h-20 rounded-full").unwrap()
        ..body.find(r#"<div class="tg-dialog-body mt-2">"#).unwrap()];
    excludes(avatar, &["<button", "<a "]);
}

#[test]
fn chat_header_avatar_is_decoration_inside_the_info_button() {
    let body = chat_header_info_button();
    let avatar =
        &body[body.find(r#"<span aria-hidden="true""#).unwrap()..body.find("</span>").unwrap()];
    contains(
        avatar,
        &[
            "md:hidden avatar-initials",
            r#"alt="""#,
            "getChatAvatarFill(selectedChat)",
        ],
    );
    excludes(&body[1..], &["<button"]);
    excludes(&HTML, &["Show details for"]);
    contains(&HTML, &[r#"@click="openSenderInfo(msg, $event)""#]);
}

#[test]
fn chat_header_avatar_button_is_not_a_tap_target() {
    let body = chat_header_info_button();
    let avatar =
        &body[body.find(r#"<span aria-hidden="true""#).unwrap()..body.find("</span>").unwrap()];
    excludes(avatar, &["tap-target"]);
    contains(avatar, &["aspect-square"]);
}
