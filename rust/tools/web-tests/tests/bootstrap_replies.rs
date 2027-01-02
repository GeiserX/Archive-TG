// SPDX-License-Identifier: GPL-3.0-or-later
use ta_web_tests::*;

mod bootstrap;
use bootstrap::code_only;

#[test]
fn markup_delegates_to_the_helpers() {
    let block = cut(
        &HTML,
        r#"v-if="msg.reply_to_msg_id""#,
        "Forwarded Message Info",
    );
    contains(
        block,
        &["{{ replyToLabel(msg) }}", "{{ replyToSnippet(msg) }}"],
    );
    excludes(
        block,
        &["msg.reply_to_text || 'Message'", ">Reply to</div>"],
    );
    contains(
        block,
        &[
            r#"class="font-semibold text-tg-quote truncate""#,
            "{{ t('Reply to') }}",
            "border-s-[3px] border-tg-quote ",
        ],
    );
    excludes(block, &["border-tg-quote/50"]);
}

#[test]
fn helpers_are_exported_to_the_template() {
    contains(
        &HTML,
        &[
            "\n                    replyToLabel,\n",
            "\n                    replyToSnippet,\n",
        ],
    );
}

#[test]
fn label_and_snippet_executed() {
    let out = run_setup_helpers(
        &HTML,
        &[
            "const replyMediaLabels = {",
            "const replyToLabel = (msg) =>",
            "const replyToSnippet = (msg) =>",
        ],
        "cases.map(msg => [replyToLabel(msg), replyToSnippet(msg)])",
        r"
const t = (key, params) => key.replace(/\{(\w+)\}/g, (match, name) => params && params[name] != null ? String(params[name]) : match);
const cases = [
    { reply_to_msg_id: 1, reply_to_sender_name: 'Ada L', reply_to_text: 'see below', reply_to_media_type: null },
    { reply_to_msg_id: 1, reply_to_sender_name: 'Ada L', reply_to_text: null, reply_to_media_type: 'photo' },
    { reply_to_msg_id: 1, reply_to_sender_name: 'Ada L', reply_to_text: null, reply_to_media_type: 'voice' },
    { reply_to_msg_id: 1, reply_to_sender_name: null, reply_to_text: null, reply_to_media_type: null },
    { reply_to_msg_id: 1, reply_to_sender_name: 'Ada L', reply_to_text: null, reply_to_media_type: 'venue' },
    { reply_to_msg_id: 1, reply_to_sender_name: 'Ada L', reply_to_text: null, reply_to_media_type: 'dice' },
    { reply_to_msg_id: 1 },
    {},
    undefined,
]
",
    );
    assert_eq!(
        out,
        json!([
            ["Ada L", "see below"],
            ["Ada L", "Photo"],
            ["Ada L", "Voice message"],
            ["Reply", "Message"],
            ["Ada L", "Location"],
            ["Ada L", "dice"],
            ["Reply", "Message"],
            ["Reply", "Message"],
            ["Reply", "Message"]
        ])
    );
}

#[test]
fn get_media_url_returns_the_server_url_verbatim() {
    let body = setup_slice(&HTML, "const getMediaUrl = (msg) =>");
    contains(body, &["return msg.media?.url || ''"]);
    excludes(&code_only(body), &["file_path"]);
    excludes(body, &["`/media/${"]);
}

#[test]
fn server_provided_urls_are_not_encoded_again() {
    excludes(
        &HTML,
        &[
            "encodeURIComponent(item.media_url",
            "encodeURIComponent(msg.sender_avatar_url",
        ],
    );
}
