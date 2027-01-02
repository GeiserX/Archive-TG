// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

const STUBS: &[(&str, &str)] = &[
    (
        "t",
        r"const t = (key, params) => String(key).replace(/\{(\w+)\}/g, (match, name) => params && params[name] != null ? String(params[name]) : match);",
    ),
    (
        "plural",
        "const plural = (count, one, many) => t(Number(count) === 1 ? one : many, { count: Number(count || 0).toLocaleString('en-US') });",
    ),
    (
        "viewTicket",
        "const viewTicket = () => ({ current: () => true, pick: (open) => open() });",
    ),
    (
        "startViewJump",
        "const startViewJump = () => ({ current: () => true, pick: (open) => open() });",
    ),
    ("noteViewPick", "const noteViewPick = () => {};"),
    ("keepChatSearch", "const keepChatSearch = () => {};"),
];

pub fn with_i18n_stubs(script: &str) -> String {
    let mut stubs = String::new();
    for (name, code) in STUBS {
        if re(&format!(r"\b{name}\(")).is_match(script)
            && !re(&format!(r"\b(?:const|let|var|function)\s+{name}\b")).is_match(script)
        {
            stubs.push_str(code);
            stubs.push('\n');
        }
    }
    // Inserting before the prologue would disable strict mode.
    let head = re(r#"^\s*(?:"use strict"|'use strict');?[ \t]*\n?"#)
        .find(script)
        .map_or(0, |m| m.end());
    let mut program = script.to_owned();
    program.insert_str(head, &stubs);
    program
}

pub fn producer_prelude(html: &str) -> String {
    [
        include_str!("producer.js"),
        &window_cursors(html),
        "\n",
        &search_predicates(html),
        "\n",
    ]
    .concat()
}

pub fn vendor_path(name: &str) -> String {
    dumps(&json!(repo_root().join(VENDOR).join(name)))
}

pub static VUE_RUNTIME: LazyLock<String> = LazyLock::new(|| {
    include_str!("vue.js").replace("VUE_PATH", &vendor_path("vue-3.5.41.global.prod.js"))
});

pub static MOMENT: LazyLock<String> = LazyLock::new(|| {
    include_str!("moment.js")
        .replace("MOMENT_PATH", &vendor_path("moment-2.29.4.min.js"))
        .replace(
            "TIMEZONE_PATH",
            &vendor_path("moment-timezone-with-data-1970-2030-0.5.43.min.js"),
        )
});

pub const PANEL_PRELUDE: &str = include_str!("panel.js");

pub fn panel_block(html: &str, capabilities: &Value) -> String {
    let panel = cut(
        html,
        "                const selectedMessage = ref(null)\n",
        "                const selectedPaneTopic = ref(null)\n",
    );
    assert!(panel.contains("__VIEWER_MEDIA_OPEN__"));
    panel.replace("__VIEWER_MEDIA_OPEN__", &dumps(capabilities))
}

pub fn renderer_bundle(html: &str) -> String {
    let markers = [
        "const isHttpUrl",
        "const TAG_TOKEN_RE",
        "const safeEntityUrl",
        "const renderMessageHtml",
        "// Resolve the rendered row",
    ];
    let code = markers
        .windows(2)
        .map(|pair| cut(html, pair[0], pair[1]))
        .collect::<Vec<_>>()
        .join("\n");
    let names = re(
        r"\bconst (isHttpUrl|escapeUrlForAttr|TAG_TOKEN_RE|isTagToken|tagifyText|linkifyText|safeEntityUrl|wrapEntity|ESCAPE_ONLY_ENTITY_TYPES|renderEntityHtml|renderMessageHtml)",
    );
    assert!(names.is_match(&code));
    let stub = r#"globalThis.escapeHtml = (t) => String(t).replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;').replace(/'/g, '&#39;');
"#;
    format!("{stub}{}", names.replace_all(&code, "globalThis.$1"))
}

pub const LIGHTBOX_PRELUDE: &str = include_str!("lightbox.js");

#[track_caller]
pub fn run_lightbox(body: &str) {
    let mut parts = vec![LIGHTBOX_PRELUDE, "const lightboxVideo = ref(video);"];
    for name in ["focusLightbox", "toggleLightboxVideo"] {
        if HTML.contains(&format!("const {name} = ")) {
            parts.push(extract_const_arrow_function(&HTML, name, false));
        }
    }
    for name in ["showLightbox", "lightboxTouchStart", "lightboxTouchEnd"] {
        parts.push(extract_const_arrow_function(&HTML, name, false));
    }
    parts.push(cut(
        &HTML,
        "const handleLightboxKeydown = (e) => {",
        "const escapeHtml = (text) => {",
    ));
    let drive = [
        "(async () => {\nshowLightbox(); await nextTick(() => {}); await nextTick(() => {});\n",
        body,
        "\n})().catch((e) => { process.stderr.write(String(e && e.stack || e)); process.exit(1); });",
    ].concat();
    parts.push(&drive);
    run_node(&parts.join("\n"), None);
}
