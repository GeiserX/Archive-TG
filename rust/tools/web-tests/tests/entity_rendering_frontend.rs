// SPDX-License-Identifier: GPL-3.0-or-later
use ta_web_tests::*;

fn render(body: &str) {
    run_node(
        &[
            r#""use strict";"#,
            "const assert = require('node:assert/strict');",
            &renderer_bundle(&HTML),
            "const R = (text, ents) => renderMessageHtml({ text, raw_data: { entities: ents } });",
            body,
        ]
        .join("\n"),
        None,
    );
}

cases!(
    render,
    entity_text_is_escaped_before_markup(
        r"
const html = R('<img src=x onerror=alert(1)> hi', [{type: 'bold', offset: 0, length: 27}])
assert.ok(!html.includes('<img'), html)
assert.ok(html.includes('&lt;img'), html)
assert.ok(html.startsWith('<strong>'), html)
"
    ),
    nested_entities_render_as_nested_tags(
        r"
assert.equal(
    R('hola mundo', [{type: 'bold', offset: 0, length: 10}, {type: 'italic', offset: 5, length: 5}]),
    '<strong>hola <em>mundo</em></strong>')
"
    ),
    spoiler_is_one_span_and_blurred_by_default(
        r#"
const html = R('el secreto grande', [{type: 'spoiler', offset: 3, length: 14}])
assert.equal((html.match(/tg-spoiler/g) || []).length, 1, html)
assert.ok(html.includes('role="button"'), html)
assert.ok(!html.includes('tg-spoiler-revealed'), html)
// Its name lives in one element of the template, so the v-html string never
// changes with the language and a revealed spoiler stays revealed.
assert.ok(html.includes('aria-labelledby="spoiler-reveal-label"'), html)
assert.ok(!html.includes('aria-label='), html)
"#
    ),
    code_keeps_characters_literal_and_untagged(
        r#"
const html = R('run #test <now>', [{type: 'code', offset: 4, length: 11}])
assert.ok(html.includes('<code class="tg-code">#test &lt;now&gt;</code>'), html)
assert.ok(!html.includes('tag-link'), html)
"#
    ),
    text_url_rejects_javascript_scheme(
        r#"
assert.equal(R('click', [{type: 'text_url', offset: 0, length: 5, url: 'javascript:alert(1)'}]), 'click')
const ok = R('click', [{type: 'text_url', offset: 0, length: 5, url: 'https://ok.example'}])
assert.ok(ok.includes('href="https://ok.example"'), ok)
assert.ok(ok.includes('rel="noopener noreferrer"'), ok)
"#
    ),
    url_entity_anchors_once_without_double_linkify(
        r#"
const html = R('see https://x.example/a now', [{type: 'url', offset: 4, length: 19}])
assert.equal((html.match(/<a /g) || []).length, 1, html)
assert.ok(html.includes('href="https://x.example/a"'), html)
"#
    ),
    no_entities_falls_back_to_linkify(
        r#"
const plain = R('plain https://y.example #tag', null)
assert.ok(plain.includes('href="https://y.example"'), plain)
assert.ok(plain.includes('tag-link'), plain)
assert.equal(R('x', []), 'x')
assert.equal(R('short', [{type: 'bold', offset: 99, length: 4}]), 'short')
"#
    ),
    utf16_offsets_apply_natively(
        r"
assert.equal(
    R('X \u{1F3B2} bold', [{type: 'bold', offset: 5, length: 4}]),
    'X \u{1F3B2} <strong>bold</strong>')
"
    ),
    blockquote_and_pre_wrap_as_blocks(
        r#"
assert.equal(
    R('quoted', [{type: 'blockquote', offset: 0, length: 6}]),
    '<blockquote class="tg-blockquote">quoted</blockquote>')
const pre = R('x = 1', [{type: 'pre', offset: 0, length: 5, language: 'py'}])
assert.equal(pre, '<pre class="tg-pre"><code>x = 1</code></pre>')
"#
    ),
);

#[test]
fn spoiler_name_is_hidden_from_reading_order() {
    assert!(HTML.contains(r#"<span id="spoiler-reveal-label" hidden>"#));
}

#[test]
fn template_uses_entity_renderer_for_message_text() {
    assert!(HTML.contains(r#"v-html="renderMessageHtml(getAlbumCaptionMessage(msg) || msg)""#));
    assert!(!HTML.contains(r#"v-html="linkifyText(getAlbumCaption(msg) || msg.text)""#));
}

#[test]
fn spoiler_reveal_does_not_hijack_revealed_links() {
    let start = HTML.find("const toggleSpoiler").unwrap();
    let end = start + HTML[start..].find("spoiler.classList.add").unwrap();
    let toggle = HTML[start..=end + HTML[end..].find('}').unwrap()]
        .replace("const toggleSpoiler", "globalThis.toggleSpoiler");
    run_node(
        &[
            r#""use strict";"#,
            "const assert = require('node:assert/strict');",
            &toggle,
            r"
const mkEvent = (revealed) => {
    const cls = new Set(revealed ? ['tg-spoiler', 'tg-spoiler-revealed'] : ['tg-spoiler'])
    const spoiler = { classList: { contains: (c) => cls.has(c), add: (c) => cls.add(c) } }
    let prevented = false
    return {
        ev: { target: { closest: (sel) => sel === '.tg-spoiler' ? spoiler : null }, preventDefault: () => { prevented = true } },
        cls,
        wasPrevented: () => prevented,
    }
}
const concealed = mkEvent(false)
toggleSpoiler(concealed.ev)
assert.ok(concealed.cls.has('tg-spoiler-revealed'))
assert.ok(concealed.wasPrevented())
const revealed = mkEvent(true)
toggleSpoiler(revealed.ev)
assert.ok(!revealed.wasPrevented())
",
        ]
        .join("\n"),
        None,
    );
    assert!(HTML.contains(".tg-spoiler:not(.tg-spoiler-revealed)"));
}

#[test]
fn rich_text_editor_output_renders_through_the_same_path() {
    render(
        r#"
assert.equal(
    R("Plan\nsee docs\nquoted\nx = 1", [{"type": "bold", "offset": 0, "length": 4}, {"type": "text_url", "offset": 9, "length": 4, "url": "https://example.com/x"}, {"type": "blockquote", "offset": 14, "length": 6}, {"type": "pre", "offset": 21, "length": 5, "language": "py"}]),
    '<strong>Plan</strong>\nsee <a href="https://example.com/x" target="_blank" rel="noopener noreferrer">docs</a>\n'
    + '<blockquote class="tg-blockquote">quoted</blockquote>\n<pre class="tg-pre"><code>x = 1</code></pre>')
"#,
    );
}
