// SPDX-License-Identifier: GPL-3.0-or-later
use ta_web_tests::*;

use html5gum::{Error, Token, Tokenizer};
use std::collections::BTreeMap;
use std::sync::LazyLock;

fn render(drive: &str) -> Value {
    let mut parts = vec![
        r#""use strict";"#,
        r"
const document = {
    createElement: () => ({
        set textContent(value) { this.value = String(value) },
        get innerHTML() {
            return this.value
                .replace(/&/g, '&amp;')
                .replace(/</g, '&lt;')
                .replace(/>/g, '&gt;')
                .replace(/ /g, '&nbsp;')
        },
    }),
}
",
    ];
    for decl in [
        "const escapeHtml = (text) =>",
        "const escapeUrlForAttr = (url) =>",
        "const TAG_TOKEN_RE = ",
        "const isTagToken = (sigil, body) =>",
        "const tagifyText = (raw) =>",
        "const linkifyText = (text) =>",
    ] {
        parts.push(setup_slice(&HTML, decl));
    }
    parts.push(drive);
    parse_json(&node_file(&parts.join("\n")))
}
fn render_cases(name: &str, inputs: &Value) -> Value {
    render(&format!(
        "const {name} = {};\nconst rendered = {{}};\nfor (const name of Object.keys({name})) rendered[name] = linkifyText({name}[name]);\nconsole.log(JSON.stringify(rendered));",
        dumps(inputs)
    ))
}

static PAYLOADS: LazyLock<Value> = LazyLock::new(|| {
    json!({
    "plain_url_with_query":"see https://good.example/a?x=1&y=2 ok",
    "http_scheme":"http://good.example/x",
    "raw_double_quote":r#"https://good.example/"onmouseover="alert(1)"#,
    "raw_single_quote":"https://good.example/'onmouseover='alert(1)",
    "raw_angle_brackets":"https://good.example/<img/src=x/onerror=alert(1)>",
    "entity_quote_breakout":"https://good.example/&quot;onmouseover=&quot;alert(1)",
    "entity_tag_injection":"https://good.example/&quot;&gt;&lt;img/src=x/onerror=alert(1)&gt;",
    "double_entity_tag_injection":"https://good.example/&amp;quot;&amp;gt;&amp;lt;script&amp;gt;alert(1)&amp;lt;/script&amp;gt;",
    "hex_entity_userinfo":"https://good.example&#x40;evil.example/",
    "decimal_entity_userinfo":"https://good.example&#64;evil.example/",
    "named_entity_userinfo":"https://good.example&commat;evil.example/",
    "entity_userinfo_in_a_sentence":"Sign in at https://good.example&#x40;evil.example/ now",
    "entity_userinfo_with_colon":"https://good.example&#x3A;x&#x40;evil.example/",
    "entity_newline_in_host":"https://good.example&#10;evil.example/",
    "entity_tab_in_path":"https://good.example/&#9;x",
    "entity_slashes":"https://good.example&#47;&#47;evil.example/",
    "legacy_entity_without_semicolon":"https://good.example/&quot",
    "already_escaped_ampersand":"https://good.example/?a=1&amp;b=2",
    "trailing_punctuation":"visit https://good.example/page. now",
    "unicode_idn":"https://münchen.example/straße?q=ü",
    "non_breaking_space":"https://good.example/ next",
    "very_long_url":format!("https://good.example/{}","a".repeat(5000))
    })
});

macro_rules! payloads {
    ($check:ident) => {
        cases!(
            $check,
            plain_url_with_query("plain_url_with_query"),
            http_scheme("http_scheme"),
            raw_double_quote("raw_double_quote"),
            raw_single_quote("raw_single_quote"),
            raw_angle_brackets("raw_angle_brackets"),
            entity_quote_breakout("entity_quote_breakout"),
            entity_tag_injection("entity_tag_injection"),
            double_entity_tag_injection("double_entity_tag_injection"),
            hex_entity_userinfo("hex_entity_userinfo"),
            decimal_entity_userinfo("decimal_entity_userinfo"),
            named_entity_userinfo("named_entity_userinfo"),
            entity_userinfo_in_a_sentence("entity_userinfo_in_a_sentence"),
            entity_userinfo_with_colon("entity_userinfo_with_colon"),
            entity_newline_in_host("entity_newline_in_host"),
            entity_tab_in_path("entity_tab_in_path"),
            entity_slashes("entity_slashes"),
            legacy_entity_without_semicolon("legacy_entity_without_semicolon"),
            already_escaped_ampersand("already_escaped_ampersand"),
            trailing_punctuation("trailing_punctuation"),
            unicode_idn("unicode_idn"),
            non_breaking_space("non_breaking_space"),
            very_long_url("very_long_url")
        );
    };
}

static RENDERED: LazyLock<Value> = LazyLock::new(|| render_cases("payloads", &PAYLOADS));
#[derive(Default)]
struct Markup {
    tags: Vec<String>,
    attrs: BTreeMap<String, String>,
    text: String,
    link: String,
}
fn parse(source: &str) -> Markup {
    let mut markup = Markup::default();
    let mut open = false;
    for token in Tokenizer::new(source) {
        match token.unwrap() {
            Token::StartTag(tag) => {
                let name = std::str::from_utf8(&tag.name).unwrap();
                assert_eq!(name, "a");
                assert!(markup.tags.is_empty());
                markup.tags.push(name.to_string());
                for (k, v) in &tag.attributes {
                    markup.attrs.insert(
                        std::str::from_utf8(k).unwrap().into(),
                        std::str::from_utf8(v).unwrap().into(),
                    );
                }
                open = true;
            }
            Token::EndTag(tag) => {
                assert!(open);
                assert_eq!(&tag.name[..], b"a");
                open = false;
            }
            Token::String(part) => {
                let text = std::str::from_utf8(&part).unwrap();
                markup.text.push_str(text);
                if open {
                    markup.link.push_str(text);
                }
            }
            Token::Error(e) if e.value == Error::DuplicateAttribute => {
                panic!("duplicate attribute")
            }
            _ => {}
        }
    }
    assert!(!open);
    markup
}
fn anchor(name: &str) -> Markup {
    let parsed = parse(RENDERED[name].as_str().unwrap());
    assert_eq!(parsed.tags, ["a"]);
    assert!(!parsed.link.is_empty());
    parsed
}
fn authority(url: &str) -> &str {
    let (scheme, rest) = url.split_once("://").unwrap();
    assert!(matches!(scheme, "http" | "https"));
    assert!(!rest.contains(['\t', '\n', '\r']));
    let netloc = rest.split(['/', '?', '#']).next().unwrap();
    assert!(!netloc.is_empty());
    netloc
}
fn visible_host(text: &str) -> Option<String> {
    re(r"^https?://([A-Za-z0-9.-]+)")
        .captures(text)
        .map(|c| c[1].to_owned())
}
fn href_is_the_visible_link_text_and_nothing_else(name: &str) {
    let a = anchor(name);
    let expected = a
        .link
        .replace('<', "%3C")
        .replace('>', "%3E")
        .replace('"', "%22")
        .replace('\'', "%27");
    assert_eq!(a.attrs["href"], expected);
}
payloads!(href_is_the_visible_link_text_and_nothing_else);
fn link_navigates_to_the_host_it_displays(name: &str) {
    let a = anchor(name);
    assert_eq!(authority(&a.attrs["href"]), authority(&a.link));
}
payloads!(link_navigates_to_the_host_it_displays);
fn entity_smuggling_cannot_retarget_a_link(name: &str) {
    let a = anchor(name);
    assert_eq!(visible_host(&a.link).as_deref(), Some("good.example"));
    let host = authority(&a.attrs["href"])
        .rsplit('@')
        .next()
        .unwrap()
        .split(':')
        .next()
        .unwrap();
    assert!(!host.eq_ignore_ascii_case("evil.example"));
}

cases!(
    entity_smuggling_cannot_retarget_a_link,
    hex_entity_userinfo("hex_entity_userinfo"),
    decimal_entity_userinfo("decimal_entity_userinfo"),
    named_entity_userinfo("named_entity_userinfo"),
    entity_userinfo_in_a_sentence("entity_userinfo_in_a_sentence"),
    entity_userinfo_with_colon("entity_userinfo_with_colon"),
    entity_newline_in_host("entity_newline_in_host"),
    entity_slashes("entity_slashes")
);

#[test]
fn visible_host_reads_the_whole_hostname() {
    for (url, host) in [
        ("https://good.example/x", "good.example"),
        (
            "https://good.example.evil.example/",
            "good.example.evil.example",
        ),
        ("https://good.example&#x40;evil.example/", "good.example"),
        ("https://good.example@evil.example/", "good.example"),
    ] {
        assert_eq!(visible_host(url).as_deref(), Some(host));
    }
    assert!(visible_host("not a link").is_none());
}

fn payloads_render_as_an_inert_anchor(name: &str) {
    let markup = RENDERED[name].as_str().unwrap().to_lowercase();
    let a = anchor(name);
    assert_eq!(
        a.attrs.keys().map(String::as_str).collect::<Vec<_>>(),
        ["href", "rel", "target"]
    );
    assert!(!a.attrs.keys().any(|attr| attr.starts_with("on")));
    excludes(&markup, &["<script", "javascript:"]);
}
payloads!(payloads_render_as_an_inert_anchor);
fn href_keeps_an_http_scheme(name: &str) {
    authority(&anchor(name).attrs["href"]);
}
payloads!(href_keeps_an_http_scheme);
fn rendered_text_is_the_message_verbatim(name: &str) {
    assert_eq!(PAYLOADS[name], anchor(name).text);
}
payloads!(rendered_text_is_the_message_verbatim);

#[test]
fn ordinary_link_resolves_exactly_as_before() {
    let name = "plain_url_with_query";
    assert_eq!(
        RENDERED[name],
        r#"see <a href="https://good.example/a?x=1&amp;y=2" target="_blank" rel="noopener noreferrer">https://good.example/a?x=1&amp;y=2</a> ok"#
    );
    let a = anchor(name);
    assert_eq!(a.attrs["href"], "https://good.example/a?x=1&y=2");
    assert_eq!(a.attrs["target"], "_blank");
    assert_eq!(a.attrs["rel"], "noopener noreferrer");
}

#[test]
fn message_without_a_url_is_plain_escaped_text() {
    let out = render(
        r#"console.log(JSON.stringify([linkifyText('a <b>bold</b> & "quoted" claim'),linkifyText(''),linkifyText(null),]));"#,
    );
    assert_eq!(
        out,
        json!([r#"a &lt;b&gt;bold&lt;/b&gt; &amp; "quoted" claim"#, "", ""])
    );
    let plain = parse(out[0].as_str().unwrap());
    assert!(plain.tags.is_empty());
    assert_eq!(plain.text, r#"a <b>bold</b> & "quoted" claim"#);
}

#[test]
fn linkifier_never_decodes_what_it_escaped() {
    let linkify = setup_slice(&HTML, "const linkifyText = (text) =>");
    for source in [
        linkify,
        setup_slice(&HTML, "const escapeUrlForAttr = (url) =>"),
    ] {
        excludes(source, &["&amp;/g, '&'", "&lt;/g", "&gt;/g"]);
    }
    contains(
        linkify,
        &[
            "escapeUrlForAttr(part)",
            "escapeHtml(part)",
            "tagifyText(part)",
        ],
    );
}

#[test]
fn tags_become_anchors_without_breaking_escaping() {
    let rendered = render_cases(
        "cases",
        &json!({
        "plain_hashtag": "launch day #news arrived",
        "cashtag": "buy $TSLA now",
        "digit_hashtag": "issue #123 stays plain",
        "lowercase_cashtag": "$usd stays plain",
        "mid_word": "word#glued stays plain",
        "url_fragment": "see https://good.example/page#frag ok",
        "markup_around_tag": "<b>#x</b>",
        "unicode_digit_hashtag": "arabic digits #١٢٣ stay plain",
        "overlong_hashtag": "#aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa no partial anchor"
        }),
    );
    assert!(
        rendered["plain_hashtag"]
            .as_str()
            .unwrap()
            .contains(r##"<a href="#" class="tag-link" data-tag="#news">#news</a>"##)
    );
    assert!(
        rendered["cashtag"]
            .as_str()
            .unwrap()
            .contains(r#"data-tag="$TSLA""#)
    );
    for plain in [
        "digit_hashtag",
        "lowercase_cashtag",
        "mid_word",
        "url_fragment",
        "unicode_digit_hashtag",
        "overlong_hashtag",
    ] {
        assert!(
            !rendered[plain].as_str().unwrap().contains("tag-link"),
            "{plain}"
        );
    }
    assert_eq!(
        rendered["markup_around_tag"],
        r##"&lt;b&gt;<a href="#" class="tag-link" data-tag="#x">#x</a>&lt;/b&gt;"##
    );
}
