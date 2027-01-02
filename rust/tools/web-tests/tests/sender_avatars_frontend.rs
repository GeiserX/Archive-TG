// SPDX-License-Identifier: GPL-3.0-or-later
use ta_web_tests::*;

use std::collections::BTreeMap;
use std::sync::LazyLock;

type Rgb = [u8; 3];
fn luminance(rgb: Rgb) -> f64 {
    let [r, g, b] = rgb.map(|c| {
        let c = f64::from(c) / 255.;
        if c <= 0.03928 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    });
    0.2126 * r + 0.7152 * g + 0.0722 * b
}
fn contrast(a: Rgb, b: Rgb) -> f64 {
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}
fn triplet(value: &str) -> Rgb {
    value
        .split_whitespace()
        .map(|s| s.parse().unwrap())
        .collect::<Vec<_>>()
        .try_into()
        .unwrap()
}
fn hex(value: &str) -> Rgb {
    [1, 3, 5].map(|i| u8::from_str_radix(&value[i..i + 2], 16).unwrap())
}
fn over(colour: Rgb, alpha: f64, under: Rgb) -> Rgb {
    std::array::from_fn(|i| {
        (f64::from(colour[i]) * alpha + f64::from(under[i]) * (1. - alpha)).round_ties_even() as u8
    })
}
fn hue(rgb: Rgb) -> f64 {
    let [r, g, b] = rgb.map(|c| f64::from(c) / 255.);
    let hi = r.max(g).max(b);
    let lo = r.min(g).min(b);
    if hi == lo {
        return 0.;
    }
    let [rc, gc, bc] = [r, g, b].map(|v| (hi - v) / (hi - lo));
    let h = if r == hi {
        bc - gc
    } else if g == hi {
        2. + rc - bc
    } else {
        4. + gc - rc
    };
    (h / 6.).rem_euclid(1.) * 360.
}
struct Palette(BTreeMap<String, String>);
impl Palette {
    fn value(&self, key: &str) -> &str {
        &self.0[&format!("--tg-{key}")]
    }
    fn rgb(&self, key: &str) -> Rgb {
        triplet(self.value(key))
    }
    fn stops(&self, key: &str) -> Vec<Rgb> {
        static STOP: LazyLock<regex::Regex> = LazyLock::new(|| re("#[0-9a-fA-F]{6}"));
        STOP.find_iter(self.value(key))
            .map(|m| hex(m.as_str()))
            .collect()
    }
    fn avatar(&self, index: usize) -> [Rgb; 2] {
        self.stops(&format!("avatar-{index}")).try_into().unwrap()
    }
    fn service_fg(&self) -> Rgb {
        triplet(&one(r"^rgb\(([\d ]+)\)$", self.value("service-fg")))
    }
    fn tint(&self, key: &str) -> (Rgb, f64) {
        static TINT: LazyLock<regex::Regex> =
            LazyLock::new(|| re(r"^rgba?\(\s*(\d+)[ ,]+(\d+)[ ,]+(\d+)\s*[/,]\s*([\d.]+)\s*\)$"));
        let c = TINT.captures(self.value(key).trim()).unwrap();
        (
            [1, 2, 3].map(|i: usize| c[i].parse().unwrap()),
            c[4].parse().unwrap(),
        )
    }
    fn tinted(&self, key: &str, under: Rgb) -> Rgb {
        let (rgb, alpha) = self.tint(key);
        over(rgb, alpha, under)
    }
}
static PALETTES: LazyLock<BTreeMap<String, Palette>> = LazyLock::new(|| {
    let blocks = re(r#":root\[data-theme="([a-z]+)"\]\s*\{([^}]*)\}"#);
    let token = re(r"(--tg-[a-z0-9-]+):\s*([^;]+);");
    let mut palettes = BTreeMap::new();
    for block in blocks.captures_iter(&HTML) {
        let values = token
            .captures_iter(&block[2])
            .map(|c| (c[1].to_owned(), c[2].to_owned()))
            .collect::<BTreeMap<_, _>>();
        assert!(!values.is_empty());
        assert!(
            palettes
                .insert(block[1].to_owned(), Palette(values))
                .is_none()
        );
    }
    assert!(!palettes.is_empty());
    palettes
});

#[test]
fn initials_and_fill_helpers_exist_and_are_exported() {
    assert!(HTML.contains("const getSenderInitials = (msg) =>"));
    assert!(HTML.contains("const getAvatarFill = (msg) =>"));
    assert!(HTML.contains("getSenderInitials,"));
    assert!(HTML.contains("getAvatarFill,"));
}

#[test]
fn initials_mirror_sender_name_sources() {
    let body = excerpt(&HTML, "const getSenderInitials = (msg) =>", 700);
    assert!(body.contains("getSenderName(msg)"));
    assert!(body.contains("name === 'Deleted Account'"));
    assert!(body.contains("return '?'"));
    assert!(!body.contains("getChatName"));
}

#[test]
fn avatar_fill_and_name_colour_are_theme_tokens() {
    assert!(
        excerpt(&HTML, "const getAvatarFill = (msg) =>", 300)
            .contains("`var(--tg-avatar-${getSenderColor(msg)})`")
    );
    assert!(
        excerpt(&HTML, "const getSenderNameColor = (msg) =>", 300)
            .contains("`rgb(var(--tg-peer-${getSenderColor(msg)}))`")
    );
    assert!(
        !cut(
            &HTML,
            "const getPeerIndex",
            "const getSenderNameColor = (msg) =>"
        )
        .contains("hsl(")
    );
}

#[test]
fn peer_index_is_the_bare_telegram_id_modulo_seven() {
    let end = "\n                }\n";
    let body = cut(&HTML, "const getPeerIndex = (id) => {", end);
    run_node_output(
        &[
            body,
            end,
            r"
const assert = require('node:assert/strict');
assert.equal(getPeerIndex(7), 0);
assert.equal(getPeerIndex(15), 1);
// A basic group -<id> and a channel -100<id> take the colour of the bare id.
assert.equal(getPeerIndex(-15), 1);
assert.equal(getPeerIndex(-1001234567890), 1234567890 % 7);
assert.equal(getPeerIndex('4000000008'), 4000000008 % 7);
for (const bad of [null, undefined, 'x', NaN]) assert.equal(getPeerIndex(bad), 0);
",
        ]
        .concat(),
    );
}

macro_rules! all_themes {
    ($check:ident) => {
        cases!(
            $check,
            telegram(&PALETTES["telegram"]),
            night(&PALETTES["night"]),
            iosnight(&PALETTES["iosnight"]),
            slate(&PALETTES["slate"]),
            minimal(&PALETTES["minimal"]),
            graphite(&PALETTES["graphite"]),
            amoled(&PALETTES["amoled"]),
            forest(&PALETTES["forest"]),
            aubergine(&PALETTES["aubergine"]),
            day(&PALETTES["day"]),
            paper(&PALETTES["paper"])
        );
    };
}

macro_rules! own_gradient {
    ($check:ident) => {
        cases!($check, iosnight(&PALETTES["iosnight"]));
    };
}

macro_rules! wall_gradient {
    ($check:ident) => {
        cases!(
            $check,
            telegram(&PALETTES["telegram"]),
            iosnight(&PALETTES["iosnight"]),
            slate(&PALETTES["slate"])
        );
    };
}

macro_rules! extra_wall_stops {
    ($check:ident) => {
        cases!($check, telegram(&PALETTES["telegram"]));
    };
}

#[test]
fn every_palette_is_checked() {
    // Keep the named cases in sync when a theme or a gradient stop is added.
    let themes = [
        "telegram",
        "night",
        "iosnight",
        "slate",
        "minimal",
        "graphite",
        "amoled",
        "forest",
        "aubergine",
        "day",
        "paper",
    ];
    assert_eq!(PALETTES.len(), themes.len());
    for name in themes {
        let p = &PALETTES[name];
        assert_eq!(
            p.stops("own-image").len(),
            if name == "iosnight" { 2 } else { 0 },
            "{name}"
        );
        assert_eq!(
            p.stops("wall-gradient").len(),
            match name {
                "telegram" => 4,
                "iosnight" | "slate" => 2,
                _ => 0,
            },
            "{name}"
        );
        let first = p.value("peer-0");
        let mono = (0..7).all(|i| p.value(&format!("peer-{i}")) == first);
        assert_eq!(mono, matches!(name, "minimal" | "graphite"), "{name}");
    }
}

// Keep each foreground, background and theme independently runnable.
macro_rules! contrasts {
    ($p:ident, $themes:ident, $($name:ident($fg:expr, $bg:expr, $minimum:expr)),+ $(,)?) => {
        $(
            fn $name($p: &Palette) {
                let ratio = contrast($fg, $bg);
                let rounded = format!("{ratio:.2}").parse::<f64>().unwrap();
                assert!(rounded >= $minimum, "{ratio} below {}", $minimum);
            }
            $themes!($name);
        )+
    };
}

// Initials clear both gradient stops.

contrasts!(
    p,
    all_themes,
    avatar_0_first(p.rgb("avatar-fg"), p.avatar(0)[0], 4.5),
    avatar_0_second(p.rgb("avatar-fg"), p.avatar(0)[1], 4.5),
    avatar_0_midpoint(
        p.rgb("avatar-fg"),
        over(p.avatar(0)[0], 0.5, p.avatar(0)[1]),
        4.5
    ),
    avatar_1_first(p.rgb("avatar-fg"), p.avatar(1)[0], 4.5),
    avatar_1_second(p.rgb("avatar-fg"), p.avatar(1)[1], 4.5),
    avatar_1_midpoint(
        p.rgb("avatar-fg"),
        over(p.avatar(1)[0], 0.5, p.avatar(1)[1]),
        4.5
    ),
    avatar_2_first(p.rgb("avatar-fg"), p.avatar(2)[0], 4.5),
    avatar_2_second(p.rgb("avatar-fg"), p.avatar(2)[1], 4.5),
    avatar_2_midpoint(
        p.rgb("avatar-fg"),
        over(p.avatar(2)[0], 0.5, p.avatar(2)[1]),
        4.5
    ),
    avatar_3_first(p.rgb("avatar-fg"), p.avatar(3)[0], 4.5),
    avatar_3_second(p.rgb("avatar-fg"), p.avatar(3)[1], 4.5),
    avatar_3_midpoint(
        p.rgb("avatar-fg"),
        over(p.avatar(3)[0], 0.5, p.avatar(3)[1]),
        4.5
    ),
    avatar_4_first(p.rgb("avatar-fg"), p.avatar(4)[0], 4.5),
    avatar_4_second(p.rgb("avatar-fg"), p.avatar(4)[1], 4.5),
    avatar_4_midpoint(
        p.rgb("avatar-fg"),
        over(p.avatar(4)[0], 0.5, p.avatar(4)[1]),
        4.5
    ),
    avatar_5_first(p.rgb("avatar-fg"), p.avatar(5)[0], 4.5),
    avatar_5_second(p.rgb("avatar-fg"), p.avatar(5)[1], 4.5),
    avatar_5_midpoint(
        p.rgb("avatar-fg"),
        over(p.avatar(5)[0], 0.5, p.avatar(5)[1]),
        4.5
    ),
    avatar_6_first(p.rgb("avatar-fg"), p.avatar(6)[0], 4.5),
    avatar_6_second(p.rgb("avatar-fg"), p.avatar(6)[1], 4.5),
    avatar_6_midpoint(
        p.rgb("avatar-fg"),
        over(p.avatar(6)[0], 0.5, p.avatar(6)[1]),
        4.5
    ),
);

// Names read on the incoming bubble.

contrasts!(
    p,
    all_themes,
    peer_0(p.rgb("peer-0"), p.rgb("other"), 4.5),
    peer_1(p.rgb("peer-1"), p.rgb("other"), 4.5),
    peer_2(p.rgb("peer-2"), p.rgb("other"), 4.5),
    peer_3(p.rgb("peer-3"), p.rgb("other"), 4.5),
    peer_4(p.rgb("peer-4"), p.rgb("other"), 4.5),
    peer_5(p.rgb("peer-5"), p.rgb("other"), 4.5),
    peer_6(p.rgb("peer-6"), p.rgb("other"), 4.5),
);

// Bubble text pairs read on both sides.

contrasts!(
    p,
    all_themes,
    text_in_on_bubble(p.rgb("text-in"), p.rgb("other"), 4.5),
    quote_in_on_bubble(p.rgb("quote-in"), p.rgb("other"), 4.5),
    quote_in_on_quote_bg(
        p.rgb("quote-in"),
        p.tinted("quote-bg-in", p.rgb("other")),
        4.5
    ),
    forward_in_on_quote_bg(
        p.rgb("forward-in"),
        p.tinted("quote-bg-in", p.rgb("other")),
        4.5
    ),
    forward_in_on_bubble(p.rgb("forward-in"), p.rgb("other"), 4.5),
    meta_in_on_bubble(p.rgb("meta-in"), p.rgb("other"), 4.5),
    meta_in_on_quote_bg(
        p.rgb("meta-in"),
        p.tinted("quote-bg-in", p.rgb("other")),
        4.5
    ),
    quote_in_on_preview_bg(
        p.rgb("quote-in"),
        p.tinted("preview-bg-in", p.rgb("other")),
        4.5
    ),
    text_in_on_quote_bg(
        p.rgb("text-in"),
        p.tinted("quote-bg-in", p.rgb("other")),
        4.5
    ),
    chip_in(p.rgb("quote-in"), p.rgb("other"), 4.5),
    danger_fg_in_on_bubble(p.rgb("danger-fg"), p.rgb("other"), 4.5),
    text_out_on_bubble(p.rgb("text-out"), p.rgb("own"), 4.5),
    quote_out_on_bubble(p.rgb("quote-out"), p.rgb("own"), 4.5),
    quote_out_on_quote_bg(
        p.rgb("quote-out"),
        p.tinted("quote-bg-out", p.rgb("own")),
        4.5
    ),
    forward_out_on_quote_bg(
        p.rgb("forward-out"),
        p.tinted("quote-bg-out", p.rgb("own")),
        4.5
    ),
    forward_out_on_bubble(p.rgb("forward-out"), p.rgb("own"), 4.5),
    meta_out_on_bubble(p.rgb("meta-out"), p.rgb("own"), 4.5),
    meta_out_on_quote_bg(
        p.rgb("meta-out"),
        p.tinted("quote-bg-out", p.rgb("own")),
        4.5
    ),
    quote_out_on_preview_bg(
        p.rgb("quote-out"),
        p.tinted("preview-bg-out", p.rgb("own")),
        4.5
    ),
    text_out_on_quote_bg(
        p.rgb("text-out"),
        p.tinted("quote-bg-out", p.rgb("own")),
        4.5
    ),
    chip_out(p.rgb("quote-out"), p.rgb("own"), 4.5),
    danger_fg_out_on_bubble(p.rgb("danger-fg"), p.rgb("own"), 4.5),
);

contrasts!(
    p,
    own_gradient,
    text_out_on_bubble_stop_0(p.rgb("text-out"), p.stops("own-image")[0], 4.5),
    quote_out_on_bubble_stop_0(p.rgb("quote-out"), p.stops("own-image")[0], 4.5),
    quote_out_on_quote_bg_stop_0(
        p.rgb("quote-out"),
        p.tinted("quote-bg-out", p.stops("own-image")[0]),
        4.5
    ),
    forward_out_on_quote_bg_stop_0(
        p.rgb("forward-out"),
        p.tinted("quote-bg-out", p.stops("own-image")[0]),
        4.5
    ),
    forward_out_on_bubble_stop_0(p.rgb("forward-out"), p.stops("own-image")[0], 4.5),
    meta_out_on_bubble_stop_0(p.rgb("meta-out"), p.stops("own-image")[0], 4.5),
    meta_out_on_quote_bg_stop_0(
        p.rgb("meta-out"),
        p.tinted("quote-bg-out", p.stops("own-image")[0]),
        4.5
    ),
    quote_out_on_preview_bg_stop_0(
        p.rgb("quote-out"),
        p.tinted("preview-bg-out", p.stops("own-image")[0]),
        4.5
    ),
    text_out_on_quote_bg_stop_0(
        p.rgb("text-out"),
        p.tinted("quote-bg-out", p.stops("own-image")[0]),
        4.5
    ),
    chip_out_stop_0(p.rgb("quote-out"), p.stops("own-image")[0], 4.5),
    danger_fg_out_on_bubble_stop_0(p.rgb("danger-fg"), p.stops("own-image")[0], 4.5),
    text_out_on_bubble_stop_1(p.rgb("text-out"), p.stops("own-image")[1], 4.5),
    quote_out_on_bubble_stop_1(p.rgb("quote-out"), p.stops("own-image")[1], 4.5),
    quote_out_on_quote_bg_stop_1(
        p.rgb("quote-out"),
        p.tinted("quote-bg-out", p.stops("own-image")[1]),
        4.5
    ),
    forward_out_on_quote_bg_stop_1(
        p.rgb("forward-out"),
        p.tinted("quote-bg-out", p.stops("own-image")[1]),
        4.5
    ),
    forward_out_on_bubble_stop_1(p.rgb("forward-out"), p.stops("own-image")[1], 4.5),
    meta_out_on_bubble_stop_1(p.rgb("meta-out"), p.stops("own-image")[1], 4.5),
    meta_out_on_quote_bg_stop_1(
        p.rgb("meta-out"),
        p.tinted("quote-bg-out", p.stops("own-image")[1]),
        4.5
    ),
    quote_out_on_preview_bg_stop_1(
        p.rgb("quote-out"),
        p.tinted("preview-bg-out", p.stops("own-image")[1]),
        4.5
    ),
    text_out_on_quote_bg_stop_1(
        p.rgb("text-out"),
        p.tinted("quote-bg-out", p.stops("own-image")[1]),
        4.5
    ),
    chip_out_stop_1(p.rgb("quote-out"), p.stops("own-image")[1], 4.5),
    danger_fg_out_on_bubble_stop_1(p.rgb("danger-fg"), p.stops("own-image")[1], 4.5),
);

// The account label reads on its own backing.

contrasts!(
    p,
    all_themes,
    account_label_0_on_its_backing(
        p.rgb("tag-0"),
        over(p.rgb("tag-0"), 0.1, p.rgb("sidebar")),
        4.5
    ),
    account_label_1_on_its_backing(
        p.rgb("tag-1"),
        over(p.rgb("tag-1"), 0.1, p.rgb("sidebar")),
        4.5
    ),
    account_label_2_on_its_backing(
        p.rgb("tag-2"),
        over(p.rgb("tag-2"), 0.1, p.rgb("sidebar")),
        4.5
    ),
    account_label_3_on_its_backing(
        p.rgb("tag-3"),
        over(p.rgb("tag-3"), 0.1, p.rgb("sidebar")),
        4.5
    ),
    account_label_4_on_its_backing(
        p.rgb("tag-4"),
        over(p.rgb("tag-4"), 0.1, p.rgb("sidebar")),
        4.5
    ),
    account_label_5_on_its_backing(
        p.rgb("tag-5"),
        over(p.rgb("tag-5"), 0.1, p.rgb("sidebar")),
        4.5
    ),
    account_label_6_on_its_backing(
        p.rgb("tag-6"),
        over(p.rgb("tag-6"), 0.1, p.rgb("sidebar")),
        4.5
    ),
);

// A deleted bubble stays readable.

contrasts!(
    p,
    all_themes,
    tg_text_in_on_the_deleted_in_bubble(
        p.rgb("text-in"),
        p.tinted("deleted-wash", p.rgb("other")),
        4.5
    ),
    tg_meta_in_on_the_deleted_in_bubble(
        p.rgb("meta-in"),
        p.tinted("deleted-wash", p.rgb("other")),
        4.5
    ),
    tg_quote_in_on_the_deleted_in_bubble(
        p.rgb("quote-in"),
        p.tinted("deleted-wash", p.rgb("other")),
        4.5
    ),
    tg_deleted_fg_in_on_the_deleted_in_bubble(
        p.rgb("deleted-fg-in"),
        p.tinted("deleted-wash", p.rgb("other")),
        4.5
    ),
    text_in_on_the_reaction_tint(
        p.rgb("text-in"),
        p.tinted("reaction-bg-in", p.rgb("other")),
        4.5
    ),
    tg_text_out_on_the_deleted_out_bubble(
        p.rgb("text-out"),
        p.tinted("deleted-wash", p.rgb("own")),
        4.5
    ),
    tg_meta_out_on_the_deleted_out_bubble(
        p.rgb("meta-out"),
        p.tinted("deleted-wash", p.rgb("own")),
        4.5
    ),
    tg_quote_out_on_the_deleted_out_bubble(
        p.rgb("quote-out"),
        p.tinted("deleted-wash", p.rgb("own")),
        4.5
    ),
    tg_deleted_fg_out_on_the_deleted_out_bubble(
        p.rgb("deleted-fg-out"),
        p.tinted("deleted-wash", p.rgb("own")),
        4.5
    ),
    text_out_on_the_reaction_tint(
        p.rgb("text-out"),
        p.tinted("reaction-bg-out", p.rgb("own")),
        4.5
    ),
);

contrasts!(
    p,
    own_gradient,
    tg_text_out_on_the_deleted_out_bubble_stop_0(
        p.rgb("text-out"),
        p.tinted("deleted-wash", p.stops("own-image")[0]),
        4.5
    ),
    tg_meta_out_on_the_deleted_out_bubble_stop_0(
        p.rgb("meta-out"),
        p.tinted("deleted-wash", p.stops("own-image")[0]),
        4.5
    ),
    tg_quote_out_on_the_deleted_out_bubble_stop_0(
        p.rgb("quote-out"),
        p.tinted("deleted-wash", p.stops("own-image")[0]),
        4.5
    ),
    tg_deleted_fg_out_on_the_deleted_out_bubble_stop_0(
        p.rgb("deleted-fg-out"),
        p.tinted("deleted-wash", p.stops("own-image")[0]),
        4.5
    ),
    text_out_on_the_reaction_tint_stop_0(
        p.rgb("text-out"),
        p.tinted("reaction-bg-out", p.stops("own-image")[0]),
        4.5
    ),
    tg_text_out_on_the_deleted_out_bubble_stop_1(
        p.rgb("text-out"),
        p.tinted("deleted-wash", p.stops("own-image")[1]),
        4.5
    ),
    tg_meta_out_on_the_deleted_out_bubble_stop_1(
        p.rgb("meta-out"),
        p.tinted("deleted-wash", p.stops("own-image")[1]),
        4.5
    ),
    tg_quote_out_on_the_deleted_out_bubble_stop_1(
        p.rgb("quote-out"),
        p.tinted("deleted-wash", p.stops("own-image")[1]),
        4.5
    ),
    tg_deleted_fg_out_on_the_deleted_out_bubble_stop_1(
        p.rgb("deleted-fg-out"),
        p.tinted("deleted-wash", p.stops("own-image")[1]),
        4.5
    ),
    text_out_on_the_reaction_tint_stop_1(
        p.rgb("text-out"),
        p.tinted("reaction-bg-out", p.stops("own-image")[1]),
        4.5
    ),
);

// The folded line and the header read on the wash.

contrasts!(
    p,
    all_themes,
    deleted_label_on_the_washed_in_line(
        p.rgb("deleted-fg-in"),
        p.tinted("deleted-wash", p.rgb("other")),
        4.5
    ),
    time_and_dots_on_the_washed_in_line(
        p.rgb("meta-in"),
        p.tinted("deleted-wash", p.rgb("other")),
        4.5
    ),
    show_hide_and_show_in_chat_on_the_washed_in_line(
        p.rgb("quote-in"),
        p.tinted("deleted-wash", p.rgb("other")),
        4.5
    ),
    name_peer_0_on_the_washed_in_line(
        p.rgb("peer-0"),
        p.tinted("deleted-wash", p.rgb("other")),
        4.5
    ),
    name_peer_1_on_the_washed_in_line(
        p.rgb("peer-1"),
        p.tinted("deleted-wash", p.rgb("other")),
        4.5
    ),
    name_peer_2_on_the_washed_in_line(
        p.rgb("peer-2"),
        p.tinted("deleted-wash", p.rgb("other")),
        4.5
    ),
    name_peer_3_on_the_washed_in_line(
        p.rgb("peer-3"),
        p.tinted("deleted-wash", p.rgb("other")),
        4.5
    ),
    name_peer_4_on_the_washed_in_line(
        p.rgb("peer-4"),
        p.tinted("deleted-wash", p.rgb("other")),
        4.5
    ),
    name_peer_5_on_the_washed_in_line(
        p.rgb("peer-5"),
        p.tinted("deleted-wash", p.rgb("other")),
        4.5
    ),
    name_peer_6_on_the_washed_in_line(
        p.rgb("peer-6"),
        p.tinted("deleted-wash", p.rgb("other")),
        4.5
    ),
    deleted_label_on_the_washed_out_line(
        p.rgb("deleted-fg-out"),
        p.tinted("deleted-wash", p.rgb("own")),
        4.5
    ),
    time_and_dots_on_the_washed_out_line(
        p.rgb("meta-out"),
        p.tinted("deleted-wash", p.rgb("own")),
        4.5
    ),
    show_hide_and_show_in_chat_on_the_washed_out_line(
        p.rgb("quote-out"),
        p.tinted("deleted-wash", p.rgb("own")),
        4.5
    ),
);

contrasts!(
    p,
    own_gradient,
    deleted_label_on_the_washed_out_line_stop_0(
        p.rgb("deleted-fg-out"),
        p.tinted("deleted-wash", p.stops("own-image")[0]),
        4.5
    ),
    time_and_dots_on_the_washed_out_line_stop_0(
        p.rgb("meta-out"),
        p.tinted("deleted-wash", p.stops("own-image")[0]),
        4.5
    ),
    show_hide_and_show_in_chat_on_the_washed_out_line_stop_0(
        p.rgb("quote-out"),
        p.tinted("deleted-wash", p.stops("own-image")[0]),
        4.5
    ),
    deleted_label_on_the_washed_out_line_stop_1(
        p.rgb("deleted-fg-out"),
        p.tinted("deleted-wash", p.stops("own-image")[1]),
        4.5
    ),
    time_and_dots_on_the_washed_out_line_stop_1(
        p.rgb("meta-out"),
        p.tinted("deleted-wash", p.stops("own-image")[1]),
        4.5
    ),
    show_hide_and_show_in_chat_on_the_washed_out_line_stop_1(
        p.rgb("quote-out"),
        p.tinted("deleted-wash", p.stops("own-image")[1]),
        4.5
    ),
);

// The deleted only controls read.

contrasts!(
    p,
    all_themes,
    menu_count_on_the_menu(p.rgb("muted"), p.rgb("sidebar"), 4.5),
    menu_count_on_a_hovered_item(
        p.rgb("muted"),
        over(p.rgb("accent"), 0.08, p.rgb("sidebar")),
        4.5
    ),
    chip_on_the_accent(p.rgb("on-accent"), p.rgb("accent-strong"), 4.5),
    chip_on_the_hovered_accent(p.rgb("on-accent"), p.rgb("accent-hover"), 4.5),
    count_on_the_header(p.rgb("muted"), p.rgb("header"), 4.5),
    chip_focus_on_the_header(p.rgb("focus"), p.rgb("header"), 3.0),
);

// The switch reads on the panel.

contrasts!(
    p,
    all_themes,
    switch_off_ring_on_the_panel(p.rgb("n400"), p.rgb("sidebar"), 3.0),
    switch_on_track_on_the_panel(p.rgb("switch-on"), p.rgb("sidebar"), 3.0),
    check_mark_on_a_ticked_box(p.rgb("sidebar"), p.rgb("switch-on"), 3.0),
);

// The edit history marks stay readable.

contrasts!(
    p,
    all_themes,
    version_time_on_the_panel(p.rgb("ink"), p.rgb("sidebar"), 4.5),
    version_label_on_the_panel(p.rgb("muted"), p.rgb("sidebar"), 4.5),
    removed_sample_in_the_key(
        p.rgb("n300"),
        p.tinted("diff-del-bg", p.rgb("sidebar")),
        4.5
    ),
    text_on_the_earlier_card(p.rgb("ink"), p.rgb("field"), 4.5),
    added_words_on_the_earlier_card(p.rgb("ink"), p.tinted("diff-ins-bg", p.rgb("field")), 4.5),
    removed_words_on_the_earlier_card(p.rgb("n300"), p.tinted("diff-del-bg", p.rgb("field")), 4.5),
    added_underline_on_the_earlier_card(p.rgb("diff-ins-line"), p.rgb("field"), 3.0),
    text_on_the_current_card(p.rgb("ink"), p.rgb("accent-dim"), 4.5),
    added_words_on_the_current_card(
        p.rgb("ink"),
        p.tinted("diff-ins-bg", p.rgb("accent-dim")),
        4.5
    ),
    removed_words_on_the_current_card(
        p.rgb("n300"),
        p.tinted("diff-del-bg", p.rgb("accent-dim")),
        4.5
    ),
    added_underline_on_the_current_card(p.rgb("diff-ins-line"), p.rgb("accent-dim"), 3.0),
);

// The peek reads on the panel colour.

contrasts!(
    p,
    all_themes,
    peek_head_and_text(p.rgb("ink"), p.rgb("sidebar"), 4.5),
    peek_label(p.rgb("muted"), p.rgb("sidebar"), 4.5),
    peek_removed_words(
        p.rgb("n300"),
        p.tinted("diff-del-bg", p.rgb("sidebar")),
        4.5
    ),
    see_all_versions(p.rgb("accent-soft"), p.rgb("sidebar"), 4.5),
);

// The edit mark and the edited head read on the bubble.

contrasts!(
    p,
    all_themes,
    pencil_and_count_on_the_in_bubble(p.rgb("meta-in"), p.rgb("other"), 4.5),
    show_in_chat_on_the_in_bubble(p.rgb("quote-in"), p.rgb("other"), 4.5),
    pencil_and_count_on_the_out_bubble(p.rgb("meta-out"), p.rgb("own"), 4.5),
    show_in_chat_on_the_out_bubble(p.rgb("quote-out"), p.rgb("own"), 4.5),
);

contrasts!(
    p,
    own_gradient,
    pencil_and_count_on_the_out_bubble_stop_0(p.rgb("meta-out"), p.stops("own-image")[0], 4.5),
    show_in_chat_on_the_out_bubble_stop_0(p.rgb("quote-out"), p.stops("own-image")[0], 4.5),
    pencil_and_count_on_the_out_bubble_stop_1(p.rgb("meta-out"), p.stops("own-image")[1], 4.5),
    show_in_chat_on_the_out_bubble_stop_1(p.rgb("quote-out"), p.stops("own-image")[1], 4.5),
);

// A missing file reason reads in a deleted bubble.

contrasts!(
    p,
    all_themes,
    meta_in_on_the_placeholder(
        p.rgb("meta-in"),
        p.tinted("quote-bg-in", p.rgb("other")),
        4.5
    ),
    warning_on_the_in_placeholder(
        p.rgb("warning"),
        p.tinted("quote-bg-in", p.rgb("other")),
        4.5
    ),
    amber_disc_on_the_in_placeholder(
        p.rgb("warning"),
        p.tinted("quote-bg-in", p.rgb("other")),
        3.0
    ),
    glyph_on_the_amber_disc(p.rgb("warning-bg"), p.rgb("warning"), 3.0),
    meta_out_on_the_placeholder(
        p.rgb("meta-out"),
        p.tinted("quote-bg-out", p.rgb("own")),
        4.5
    ),
    amber_disc_on_the_out_placeholder(
        p.rgb("warning"),
        p.tinted("quote-bg-out", p.rgb("own")),
        3.0
    ),
    glyph_on_the_amber_disc_out(p.rgb("warning-bg"), p.rgb("warning"), 3.0),
);

// The floating pill reads over any content.

contrasts!(
    p,
    all_themes,
    floating_pill_text_over_0_0_0(p.service_fg(), p.tinted("float-pill-bg", [0, 0, 0]), 4.5),
    floating_pill_text_over_255_255_255(
        p.service_fg(),
        p.tinted("float-pill-bg", [255, 255, 255]),
        4.5
    ),
);

// A focus ring on the pane is seen.

contrasts!(
    p,
    all_themes,
    pane_focus_over_background(p.rgb("focus-pane"), p.rgb("bg"), 3.0),
);

contrasts!(
    p,
    wall_gradient,
    pane_focus_wallpaper_stop_0(p.rgb("focus-pane"), p.stops("wall-gradient")[0], 3.0),
    pane_focus_wallpaper_stop_1(p.rgb("focus-pane"), p.stops("wall-gradient")[1], 3.0),
);

contrasts!(
    p,
    extra_wall_stops,
    pane_focus_wallpaper_stop_2(p.rgb("focus-pane"), p.stops("wall-gradient")[2], 3.0),
    pane_focus_wallpaper_stop_3(p.rgb("focus-pane"), p.stops("wall-gradient")[3], 3.0),
);

// The panel controls and banners.

contrasts!(
    p,
    all_themes,
    accent_faint_on_the_banner(p.rgb("accent-faint"), p.rgb("accent-dim"), 4.5),
    focus_on_the_banner(p.rgb("focus"), p.rgb("accent-dim"), 3.0),
    card_text_n200_on_n950(p.rgb("n200"), p.rgb("n950"), 4.5),
    deleted_pill_on_the_card(
        p.rgb("danger-fg"),
        over(p.rgb("danger"), 0.15, p.rgb("n950")),
        4.5
    ),
    n300_on_the_popover(p.rgb("n300"), p.rgb("n800"), 4.5),
    n300_on_a_hovered_row(p.rgb("n300"), p.rgb("n700"), 4.5),
    n300_on_the_selected_row(p.rgb("n300"), over(p.rgb("n700"), 0.7, p.rgb("n800")), 4.5),
    hint_n400_on_the_selected_row(p.rgb("n400"), over(p.rgb("n700"), 0.7, p.rgb("n800")), 4.5),
    hint_n400_on_a_hovered_row(p.rgb("n400"), p.rgb("n700"), 4.5),
    bar_icon_on_the_header(p.rgb("bar-icon"), p.rgb("header"), 3.0),
    search_icon_on_the_field(p.rgb("n400"), p.rgb("field"), 3.0),
    folder_icon_on_the_archive_avatar(p.rgb("sidebar"), p.rgb("archive-avatar"), 3.0),
    ink_on_the_segment_thumb(p.rgb("ink"), p.rgb("seg-thumb"), 4.5),
);

// Sidebar and selection pairs.

contrasts!(
    p,
    all_themes,
    muted_on_tg_sidebar(p.rgb("muted"), p.rgb("sidebar"), 4.5),
    muted_on_tg_header(p.rgb("muted"), p.rgb("header"), 4.5),
    muted_on_tg_field(p.rgb("muted"), p.rgb("field"), 4.5),
    muted_on_tg_n950(p.rgb("muted"), p.rgb("n950"), 4.5),
    active_text_on_active(p.rgb("active-text"), p.rgb("active"), 4.5),
    active_muted_on_active(p.rgb("active-muted"), p.rgb("active"), 4.5),
    on_accent_on_accent_strong(p.rgb("on-accent"), p.rgb("accent-strong"), 4.5),
    on_accent_on_accent_hover(p.rgb("on-accent"), p.rgb("accent-hover"), 4.5),
    tag_0_on_tg_sidebar(
        p.rgb("tag-0"),
        over(p.rgb("tag-0"), 0.1, p.rgb("sidebar")),
        4.5
    ),
    tag_0_on_tg_hover(
        p.rgb("tag-0"),
        over(p.rgb("tag-0"), 0.1, p.rgb("hover")),
        4.5
    ),
    tag_1_on_tg_sidebar(
        p.rgb("tag-1"),
        over(p.rgb("tag-1"), 0.1, p.rgb("sidebar")),
        4.5
    ),
    tag_1_on_tg_hover(
        p.rgb("tag-1"),
        over(p.rgb("tag-1"), 0.1, p.rgb("hover")),
        4.5
    ),
    tag_2_on_tg_sidebar(
        p.rgb("tag-2"),
        over(p.rgb("tag-2"), 0.1, p.rgb("sidebar")),
        4.5
    ),
    tag_2_on_tg_hover(
        p.rgb("tag-2"),
        over(p.rgb("tag-2"), 0.1, p.rgb("hover")),
        4.5
    ),
    tag_3_on_tg_sidebar(
        p.rgb("tag-3"),
        over(p.rgb("tag-3"), 0.1, p.rgb("sidebar")),
        4.5
    ),
    tag_3_on_tg_hover(
        p.rgb("tag-3"),
        over(p.rgb("tag-3"), 0.1, p.rgb("hover")),
        4.5
    ),
    tag_4_on_tg_sidebar(
        p.rgb("tag-4"),
        over(p.rgb("tag-4"), 0.1, p.rgb("sidebar")),
        4.5
    ),
    tag_4_on_tg_hover(
        p.rgb("tag-4"),
        over(p.rgb("tag-4"), 0.1, p.rgb("hover")),
        4.5
    ),
    tag_5_on_tg_sidebar(
        p.rgb("tag-5"),
        over(p.rgb("tag-5"), 0.1, p.rgb("sidebar")),
        4.5
    ),
    tag_5_on_tg_hover(
        p.rgb("tag-5"),
        over(p.rgb("tag-5"), 0.1, p.rgb("hover")),
        4.5
    ),
    tag_6_on_tg_sidebar(
        p.rgb("tag-6"),
        over(p.rgb("tag-6"), 0.1, p.rgb("sidebar")),
        4.5
    ),
    tag_6_on_tg_hover(
        p.rgb("tag-6"),
        over(p.rgb("tag-6"), 0.1, p.rgb("hover")),
        4.5
    ),
    deleted_fg_on_tg_sidebar(p.rgb("deleted-fg"), p.rgb("sidebar"), 4.5),
    deleted_fg_on_tg_hover(p.rgb("deleted-fg"), p.rgb("hover"), 4.5),
    account_chip_on_the_selected_row(
        p.rgb("active-text"),
        p.tinted("account-chip-active-bg", p.rgb("active")),
        4.5
    ),
    text_dim_on_hover(p.rgb("text-dim"), p.rgb("hover"), 4.5),
    accent_bright_on_hover(p.rgb("accent-bright"), p.rgb("hover"), 4.5),
    field_border_on_tg_field(p.rgb("field-border"), p.rgb("field"), 3.0),
    field_border_on_tg_sidebar(p.rgb("field-border"), p.rgb("sidebar"), 3.0),
    field_border_on_tg_header(p.rgb("field-border"), p.rgb("header"), 3.0),
    focus_on_sidebar(p.rgb("focus"), p.rgb("sidebar"), 3.0),
    focus_on_header(p.rgb("focus"), p.rgb("header"), 3.0),
    accent_soft_on_tg_sidebar(p.rgb("accent-soft"), p.rgb("sidebar"), 4.5),
    accent_soft_on_tg_header(p.rgb("accent-soft"), p.rgb("header"), 4.5),
    n300_chip_text_on_n700(p.rgb("n300"), p.rgb("n700"), 4.5),
    n400_chip_text_on_n700(p.rgb("n400"), p.rgb("n700"), 4.5),
    danger_fg_on_its_tinted_box(
        p.rgb("danger-fg"),
        over(p.rgb("danger"), 0.15, p.rgb("sidebar")),
        4.5
    ),
    warning_fg_on_warning_bg(p.rgb("warning-fg"), p.rgb("warning-bg"), 4.5),
);

// The archive surfaces read.

contrasts!(
    p,
    all_themes,
    placeholder_type_on_the_in_tint(
        p.rgb("text-in"),
        p.tinted("quote-bg-in", p.rgb("other")),
        4.5
    ),
    placeholder_reason_on_the_in_tint(
        p.rgb("meta-in"),
        p.tinted("quote-bg-in", p.rgb("other")),
        4.5
    ),
    placeholder_type_on_the_out_tint(
        p.rgb("text-out"),
        p.tinted("quote-bg-out", p.rgb("own")),
        4.5
    ),
    placeholder_reason_on_the_out_tint(
        p.rgb("meta-out"),
        p.tinted("quote-bg-out", p.rgb("own")),
        4.5
    ),
    file_extension_on_its_disc(p.rgb("accent-soft"), p.rgb("accent-dim"), 4.5),
    success_fg_on_success_bg(p.rgb("success-fg"), p.rgb("success-bg"), 4.5),
);

contrasts!(
    p,
    own_gradient,
    placeholder_type_on_the_out_tint_stop_0(
        p.rgb("text-out"),
        p.tinted("quote-bg-out", p.stops("own-image")[0]),
        4.5
    ),
    placeholder_reason_on_the_out_tint_stop_0(
        p.rgb("meta-out"),
        p.tinted("quote-bg-out", p.stops("own-image")[0]),
        4.5
    ),
    placeholder_type_on_the_out_tint_stop_1(
        p.rgb("text-out"),
        p.tinted("quote-bg-out", p.stops("own-image")[1]),
        4.5
    ),
    placeholder_reason_on_the_out_tint_stop_1(
        p.rgb("meta-out"),
        p.tinted("quote-bg-out", p.stops("own-image")[1]),
        4.5
    ),
);

// Pills read over the wallpaper.

contrasts!(
    p,
    all_themes,
    pill_text_over_background(p.service_fg(), p.tinted("service-bg", p.rgb("bg")), 4.5),
);

contrasts!(
    p,
    wall_gradient,
    pill_text_wallpaper_stop_0(
        p.service_fg(),
        p.tinted("service-bg", p.stops("wall-gradient")[0]),
        4.5
    ),
    pill_text_wallpaper_stop_1(
        p.service_fg(),
        p.tinted("service-bg", p.stops("wall-gradient")[1]),
        4.5
    ),
);

contrasts!(
    p,
    extra_wall_stops,
    pill_text_wallpaper_stop_2(
        p.service_fg(),
        p.tinted("service-bg", p.stops("wall-gradient")[2]),
        4.5
    ),
    pill_text_wallpaper_stop_3(
        p.service_fg(),
        p.tinted("service-bg", p.stops("wall-gradient")[3]),
        4.5
    ),
);

#[test]
fn the_avatar_check_can_fail() {
    assert!(contrast([255; 3], hex("#6DBE4E")) < 4.5);
}

fn peer_colours_are_told_apart(p: &Palette) {
    let gap = (hue(p.rgb("peer-0")) - hue(p.rgb("peer-6"))).abs();
    assert!(gap.min(360. - gap) >= 30.);
}
cases!(
    peer_colours_are_told_apart,
    telegram(&PALETTES["telegram"]),
    night(&PALETTES["night"]),
    iosnight(&PALETTES["iosnight"]),
    slate(&PALETTES["slate"]),
    amoled(&PALETTES["amoled"]),
    forest(&PALETTES["forest"]),
    aubergine(&PALETTES["aubergine"]),
    day(&PALETTES["day"]),
    paper(&PALETTES["paper"])
);

#[test]
fn the_raw_chip_colour_would_fail_on_ios_night() {
    let p = &PALETTES["iosnight"];
    let mut fills = p.stops("own-image");
    fills.push(p.rgb("own"));
    assert!((0..7).any(|i| {
        fills
            .iter()
            .any(|fill| contrast(p.rgb(&format!("tag-{i}")), *fill) < 4.5)
    }));
}

#[test]
fn the_label_rule_is_the_chip_with_an_opaque_backing() {
    let rule = cut(&HTML, "        .meta-signature {", "}");
    let media = cut(
        &HTML,
        ".message-bubble.bubble-media-only .meta-signature {",
        "}",
    );
    assert!(rule.contains("color: rgb(var(--tag, var(--tg-tag-5)));"));
    assert!(rule.contains("linear-gradient(rgb(var(--tag, var(--tg-tag-5)) / 0.10), rgb(var(--tag, var(--tg-tag-5)) / 0.10)),"));
    assert!(rule.contains("rgb(var(--tg-sidebar));"));
    assert!(rule.contains("font-weight: 600;"));
    assert!(!HTML.contains("--tg-tag-out-mix"));
    assert!(media.contains("color: inherit;"));
    assert!(media.contains("background: none;"));
}

#[test]
fn the_brick_wash_at_the_new_strength_would_break_the_time() {
    let p = &PALETTES["telegram"];
    let fill = p.rgb("other");
    let meta = p.rgb("meta-in");
    assert!(contrast(meta, over([163, 58, 47], 0.11, fill)) < 4.5);
    assert_eq!(p.tint("deleted-wash"), ([255, 80, 72], 0.11));
    assert!(contrast(meta, p.tinted("deleted-wash", fill)) >= 4.5);
}

#[test]
fn the_wash_would_break_a_boxed_pair() {
    let p = &PALETTES["telegram"];
    let fill = p.rgb("other");
    let quote = p.rgb("quote-in");
    assert!(contrast(quote, p.tinted("quote-bg-in", fill)) >= 4.5);
    assert!(
        contrast(
            quote,
            p.tinted("quote-bg-in", p.tinted("deleted-wash", fill))
        ) < 4.5
    );
}

#[test]
fn ticked_boxes_and_radios_use_the_switch_colour() {
    for selector in [
        r#"[aria-checked="true"] > .tg-check {"#,
        r#"[aria-checked="true"] > .tg-radio {"#,
        ".admin-checkbox {",
    ] {
        let rule = cut(&HTML, selector, "}");
        assert!(rule.contains("--tg-switch-on"));
        assert!(!rule.contains("--tg-accent-strong"));
    }
}

#[test]
fn the_removed_word_colour_is_the_one_that_reads_everywhere() {
    let worst = |key: &str| {
        PALETTES
            .values()
            .flat_map(|p| {
                ["field", "accent-dim"]
                    .map(|card| contrast(p.rgb(key), p.tinted("diff-del-bg", p.rgb(card))))
            })
            .reduce(f64::min)
            .unwrap()
    };
    assert!(worst("muted") < 4.5);
    assert!(worst("n400") < 4.5);
    assert!(worst("n300") >= 4.5);
    for selector in [
        ".version-bubble .diff-del {",
        ".version-key .diff-del {",
        ".edit-peek .diff-del {",
    ] {
        assert!(
            between(&HTML, &format!("}}\n        {selector}"), "}")
                .contains("color: rgb(var(--tg-n300));")
        );
    }
}

#[test]
fn added_words_carry_a_mark_beside_the_colour() {
    for selector in [".version-bubble", ".version-key"] {
        contains(
            cut(&HTML, &format!("{selector} .diff-ins {{"), "}"),
            &[
                "text-decoration: underline;",
                "rgb(var(--tg-diff-ins-line))",
            ],
        );
        assert!(
            between(&HTML, &format!("}}\n        {selector} .diff-del {{"), "}")
                .contains("text-decoration: line-through;")
        );
    }
    assert!(HTML.contains("{{ t('Underlined') }}</span> {{ t('was added') }}"));
    assert!(!HTML.contains(">Green</span> was added"));
}

#[test]
fn a_missing_file_reason_reads_in_a_deleted_bubble() {
    assert!(
        cut(&HTML, ".message-bubble.is-deleted .media-placeholder,", "}").contains(
            "linear-gradient(var(--tg-quote-bg), var(--tg-quote-bg)), rgb(var(--tg-bubble-fill))"
        )
    );
}

#[test]
fn the_selected_row_ring_is_its_text_colour() {
    assert!(HTML.contains(".chat-row.is-active {\n            --tg-focus: var(--tg-active-text);"));
}

#[test]
fn the_check_can_fail() {
    assert!(contrast([108, 120, 131], [23, 33, 43]) < 4.5);
}

#[test]
fn banner_computed_reads_migrate_pointers() {
    let body = excerpt(&HTML, "const migrationBanner = computed(() =>", 900);
    assert!(HTML.contains("const migrationBanner = computed(() =>"));
    assert!(body.contains("raw.migrate_to_id != null"));
    assert!(body.contains("raw.migrate_from_id != null"));
    assert!(body.contains("This group continues as a supergroup →"));
    assert!(body.contains("← Migrated from "));
}

#[test]
fn banner_is_rendered_and_exported() {
    assert!(HTML.contains(r#"v-if="migrationBanner && !showPinnedOnly""#));
    assert!(HTML.contains("{{ migrationBanner.text }}"));
    assert!(HTML.contains("migrationBanner,"));
}

#[test]
fn avatar_gutter_is_group_and_non_own_only() {
    assert!(HTML.contains(r#"v-if="isGroup && !isOwnMessage(msg)""#));
}

#[test]
fn photo_falls_back_to_initials_on_error() {
    assert!(HTML.contains(r#"v-if="msg.sender_avatar_url""#));
    assert!(HTML.contains(r#"@error="msg.sender_avatar_url = null""#));
    assert!(HTML.contains("{{ getSenderInitials(msg) }}"));
}

#[test]
fn deferred_download_is_documented() {
    assert!(HTML.contains("slice 2b"));
}

#[test]
fn imported_supergroups_are_treated_as_groups() {
    let body = excerpt(&HTML, "const isGroup = computed(() =>", 400);
    assert!(body.contains("'supergroup'"));
}

#[test]
fn sender_avatar_img_is_lazy() {
    let img = excerpt(&HTML, r#"v-if="msg.sender_avatar_url""#, 300);
    assert!(img.contains(r#"loading="lazy""#));
}

#[test]
fn markup_is_in_the_info_panel() {
    let panel = cut(
        &HTML,
        r#"<aside v-if="showInfoPanel && selectedChat" id="info-panel""#,
        "</aside>",
    );
    assert!(panel.contains(r#"v-if="previousAvatars.length""#));
    assert!(panel.contains("{{ t('Earlier photos') }}"));
    assert!(panel.contains(r#"@click="openPreviousAvatar(index)""#));
    assert!(panel.contains(r#":src="entry.url""#));
}

#[test]
fn the_avatar_lightbox_offers_no_download_link() {
    assert!(HTML.contains(r#"<a v-if="lightboxMedia && !noDownload && !lightboxMedia.isAvatar""#));
}

fn avatar(body: &str) {
    let fetch = "const fetch = async (url, init) => { requests.push([url, init && init.method]); return { ok: fetchOk, status: fetchOk ? 200 : 500 }; };";
    assert!(PANEL_PRELUDE.contains(fetch));
    let prelude = PANEL_PRELUDE.replace(fetch, r"let fetchBody = [];
const fetch = async (url, init) => { requests.push([url, init && init.method]); return { ok: fetchOk, status: fetchOk ? 200 : 500, json: async () => fetchBody }; };");
    let lightbox = r"const lightboxList = ref([]); const lightboxIndex = ref(0); const lightboxMedia = ref(null); const lightboxTotal = ref(0);
const handleLightboxKeydown = () => {};
const showLightbox = () => { lightboxOpen.value = true; };";
    let drive = format!(
        "(async () => {{\n{body}\n}})().catch(e => {{ console.error(e); process.exit(1); }});"
    );
    run_node(
        &[
            prelude.as_str(),
            &panel_block(&HTML, &json!({"file":false,"path":false})),
            lightbox,
            &drive,
        ]
        .join("\n"),
        None,
    );
}

#[test]
fn entries_exclude_the_current_photo_missing_files_and_repeats() {
    avatar(
        r#"
assert.deepEqual(previousAvatarEntries([{"photo_id": 1111, "seen_at": "2026-01-02T03:04:05", "url": "/media/avatar/c1?photo_id=1111", "available": true}, {"photo_id": 2222, "seen_at": "2026-01-02T03:04:05", "url": "/media/avatar/c1?photo_id=2222", "available": true}, {"photo_id": 9999, "seen_at": "2026-01-02T03:04:05", "url": "/media/avatar/c1?photo_id=9999", "available": false}, {"photo_id": 1111, "seen_at": "2026-01-02T03:04:05", "url": "/media/avatar/c1?photo_id=1111", "available": true}, {"photo_id": 3333, "seen_at": "2026-01-02T03:04:05", "url": "/media/avatar/c1?photo_id=3333", "available": true}, {"photo_id": 2222, "seen_at": "2026-01-02T03:04:05", "url": "/media/avatar/c1?photo_id=2222", "available": true}]).map(r => r.photo_id), [2222, 3333]);
assert.deepEqual(previousAvatarEntries([{"photo_id": 1111, "seen_at": "2026-01-02T03:04:05", "url": "/media/avatar/c1?photo_id=1111", "available": true}]), [], 'only the current photo: no row');
assert.deepEqual(previousAvatarEntries([]), []);
assert.deepEqual(
    previousAvatarEntries([{"photo_id": null, "seen_at": "2026-01-02T03:04:05", "url": null, "available": true}, {"photo_id": 1111, "seen_at": "2026-01-02T03:04:05", "url": "/media/avatar/c1?photo_id=1111", "available": true}]).map(r => r.photo_id), [1111],
    'after a removal every photo still on disk is an earlier one');
"#,
    );
}

#[test]
fn opening_the_panel_loads_the_history_and_a_click_opens_the_lightbox() {
    avatar(
        r#"
const avatarWatch = watchers.find(w => String(w.source).includes('showInfoPanel'));
fetchBody = [{"photo_id": 1111, "seen_at": "2026-01-02T03:04:05", "url": "/media/avatar/c1?photo_id=1111", "available": true}, {"photo_id": 2222, "seen_at": "2026-01-02T03:04:05", "url": "/media/avatar/c1?photo_id=2222", "available": true}];
showInfoPanel.value = true;
avatarWatch.fn(avatarWatch.source());
await new Promise(r => setTimeout(r, 0));
assert.deepEqual(requests.at(-1), ['/api/chats/c1/avatars', undefined]);
assert.deepEqual(previousAvatars.value.map(r => r.photo_id), [2222]);

openPreviousAvatar(0);
assert.equal(lightboxOpen.value, true);
assert.equal(lightboxMedia.value.media.url, '/media/avatar/c1?photo_id=2222');
assert.equal(lightboxMedia.value.isAvatar, true);

// A response for a chat the viewer has since left is dropped.
fetchBody = [{"photo_id": 2222, "seen_at": "2026-01-02T03:04:05", "url": "/media/avatar/c1?photo_id=2222", "available": true}, {"photo_id": 1111, "seen_at": "2026-01-02T03:04:05", "url": "/media/avatar/c1?photo_id=1111", "available": true}];
avatarWatch.fn('c1');
selectedChat.value = { ref: 'c2', type: 'group' };
await new Promise(r => setTimeout(r, 0));
assert.deepEqual(previousAvatars.value, [], 'the stale answer never decorates the next chat');
"#,
    );
}
