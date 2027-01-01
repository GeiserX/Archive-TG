// SPDX-License-Identifier: GPL-3.0-or-later
//! Draw the comparison pictures for the logo proposals in docs/design/logo/.
//!
//! Each proposal is one file, docs/design/logo/<key>/mark.svg: a transparent
//! 360x360 mark drawn with three colour tokens. This tool puts that mark where
//! the project shows its logo (the app icon, the home screen, a browser tab, the
//! docs header) in each colourway, and writes:
//!
//! - docs/design/logo/<key>/sheet.webp: one proposal in every place
//! - docs/design/logo/<key>/icon-<colourway>.svg: the icon on its plate
//! - docs/design/logo/overview.webp: every proposal side by side
//! - docs/design/logo/pixels.webp: every proposal at 32 and 16 real pixels
//!
//! The sheets and the overview are drawn at twice their size, so a 16 px sample
//! there covers 32 pixels. pixels.webp is the one picture at real size: each icon
//! is rendered at exactly 32 and 16 pixels, and shown again with every pixel
//! enlarged to a square.
//!
//! Needs rsvg-convert and ImageMagick (magick).

use std::collections::BTreeSet;
use std::fmt::Display;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::LazyLock;

use anyhow::{Result, bail};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use regex::Regex;

use crate::files::{self, read_text, repo_root};
use crate::process::run;
use crate::py;

const PLATE: &str = "#0E1621"; // banner and docs background
const PANEL: &str = "#17212B"; // viewer sidebar, Telegram Night
const DEEP: &str = "#070C12"; // banner side panel
const TEXT: &str = "#F2F6FA";
const DIM: &str = "#8FA3B5";

/// The marks are drawn in the first colourway; the others are text replacements.
const TOKENS: [&str; 3] = ["#2AABEE", "#C5E4F3", "#7FC1EA"];

struct Colourway {
    key: &'static str,
    title: &'static str,
    colours: [&'static str; 3],
}

const COLOURWAYS: [Colourway; 2] = [
    Colourway {
        key: "blue", // the docs accent today
        title: "Blue",
        colours: TOKENS,
    },
    Colourway {
        key: "teal", // the iOS app's own accent
        title: "Teal",
        colours: ["#2DD4BF", "#CCFBF1", "#5EEAD4"],
    },
];

fn title(key: &str) -> &str {
    match key {
        "a-stack" => "A. Stack",
        "b-chat-stack" => "B. Chat stack",
        "c-box" => "C. Kept messages",
        "d-history" => "D. History",
        "e-card-index" => "E. Card index",
        "f-pile" => "F. Pile",
        other => other,
    }
}

/// On its plate the mark is drawn at this share of the icon, as the old icon was.
const ICON_SCALE: f64 = 0.84;

const FONT: &str = "font-family='Helvetica Neue, Helvetica, Arial, sans-serif'";

fn pattern(text: &str) -> Regex {
    Regex::new(text).expect("a valid pattern")
}

static OPENING: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?s)^.*?<svg[^>]*>"));
static CLOSING: LazyLock<Regex> = LazyLock::new(|| pattern(r"</svg>\s*$"));
static ID: LazyLock<Regex> = LazyLock::new(|| pattern(r#"id="([^"]+)""#));
static COLOUR: LazyLock<Regex> = LazyLock::new(|| pattern(r"#[0-9A-Fa-f]{6}\b"));

struct Mark {
    key: String,
    body: String,
}

/// The contents of an SVG file without its outer <svg> element.
fn inner(svg: &str) -> String {
    let body = OPENING.replace(svg, "");
    CLOSING.replace(&body, "").into_owned()
}

fn recolour(body: &str, colourway: &Colourway, suffix: &str) -> String {
    let mut body = body.to_owned();
    for (token, colour) in TOKENS.iter().zip(colourway.colours) {
        body = body.replace(token, colour);
    }
    // Ids must stay unique when one page holds the same mark several times.
    let ids: BTreeSet<String> = ID.captures_iter(&body).map(|id| id[1].to_owned()).collect();
    for id in ids {
        body = body.replace(&format!("id=\"{id}\""), &format!("id=\"{id}-{suffix}\""));
        body = body.replace(&format!("url(#{id})"), &format!("url(#{id}-{suffix})"));
    }
    body
}

/// The mark in the middle of its plate, as the inside of a 360x360 drawing.
fn on_plate(body: &str, colourway: &Colourway, suffix: &str) -> String {
    let inset = 180.0 * (1.0 - ICON_SCALE);
    let mark = recolour(body, colourway, suffix);
    format!("<g transform='translate({inset:.1} {inset:.1}) scale({ICON_SCALE})'>{mark}</g>")
}

/// How a text looks. The default is the small grey label.
#[derive(Clone, Copy)]
struct Style {
    size: u32,
    fill: &'static str,
    weight: u32,
    anchor: &'static str,
}

const LABEL: Style = Style {
    size: 14,
    fill: DIM,
    weight: 400,
    anchor: "start",
};
const TITLE: Style = Style {
    fill: TEXT,
    weight: 800,
    ..LABEL
};

struct Page {
    width: u32,
    height: u32,
    body: String,
    marks: u32,
}

impl Page {
    fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            body: format!("<rect width='{width}' height='{height}' fill='{DEEP}'/>"),
            marks: 0,
        }
    }

    fn text(&mut self, x: impl Display, y: impl Display, value: &str, style: Style) {
        let Style {
            size,
            fill,
            weight,
            anchor,
        } = style;
        self.body.push_str(&format!(
            "<text x='{x}' y='{y}' {FONT} font-size='{size}' font-weight='{weight}' \
             fill='{fill}' text-anchor='{anchor}'>{value}</text>"
        ));
    }

    fn mark(&mut self, body: &str, colourway: &Colourway, [x, y]: [f64; 2], size: f64) {
        self.marks += 1;
        let scale = size / 360.0;
        let mark = recolour(body, colourway, &self.marks.to_string());
        self.body.push_str(&format!(
            "<g transform='translate({x} {y}) scale({scale})'>{mark}</g>"
        ));
    }

    /// The mark on its plate, with corners cut to `radius` of the size.
    fn icon(&mut self, body: &str, colourway: &Colourway, at: [u32; 2], size: u32, radius: f64) {
        let ([x, y], size) = (at.map(f64::from), f64::from(size));
        self.body.push_str(&format!(
            "<rect x='{x}' y='{y}' width='{size}' height='{size}' rx='{:.2}' fill='{PLATE}' \
             stroke='#243140' stroke-width='1'/>",
            size * radius
        ));
        let inset = size * (1.0 - ICON_SCALE) / 2.0;
        self.mark(body, colourway, [x + inset, y + inset], size * ICON_SCALE);
    }

    fn rect(&mut self, [x, y]: [u32; 2], [width, height]: [u32; 2], fill: &str) {
        self.body.push_str(&format!(
            "<rect x='{x}' y='{y}' width='{width}' height='{height}' rx='8' fill='{fill}'/>"
        ));
    }

    /// The icon rendered at exactly `size` pixels, each pixel drawn `enlarge` wide.
    fn pixels(
        &mut self,
        body: &str,
        colourway: &Colourway,
        [x, y]: [u32; 2],
        size: u32,
        enlarge: u32,
    ) -> Result<()> {
        let svg = format!(
            "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 360 360'>\
             <rect width='360' height='360' rx='72' fill='{PLATE}'/>{}</svg>",
            on_plate(body, colourway, "px")
        );
        let folder = tempfile::tempdir()?;
        let (source, png) = (
            folder.path().join("icon.svg"),
            folder.path().join("icon.png"),
        );
        fs::write(&source, svg)?;
        let side = size.to_string();
        let mut convert = Command::new("rsvg-convert");
        convert
            .args(["-w", &side, "-h", &side, "-o"])
            .arg(&png)
            .arg(&source);
        run(&mut convert)?;
        if enlarge > 1 {
            let percent = format!("{}%", enlarge * 100);
            let mut magick = Command::new("magick");
            magick
                .arg(&png)
                .args(["-filter", "point", "-resize", &percent]);
            run(magick.arg(&png))?;
        }
        let data = STANDARD.encode(files::read(&png)?);
        let side = size * enlarge;
        self.body.push_str(&format!(
            "<image x='{x}' y='{y}' width='{side}' height='{side}' \
             href='data:image/png;base64,{data}'/>"
        ));
        Ok(())
    }

    fn write(&self, target: &Path, zoom: u32, quality: [&str; 2]) -> Result<()> {
        let Self {
            width,
            height,
            body,
            ..
        } = self;
        let svg = format!(
            "<svg xmlns='http://www.w3.org/2000/svg' width='{width}' height='{height}' \
             viewBox='0 0 {width} {height}'>{body}</svg>"
        );
        let folder = tempfile::tempdir()?;
        let (source, png) = (
            folder.path().join("page.svg"),
            folder.path().join("page.png"),
        );
        fs::write(&source, svg)?;
        let mut convert = Command::new("rsvg-convert");
        convert
            .args(["-z", &zoom.to_string(), "-o"])
            .arg(&png)
            .arg(&source);
        run(&mut convert)?;
        run(Command::new("magick").arg(&png).args(quality).arg(target))?;
        Ok(())
    }
}

const LOSSY: [&str; 2] = ["-quality", "90"];
const LOSSLESS: [&str; 2] = ["-define", "webp:lossless=true"];

/// The corner radius of an iOS icon, and of an icon in a browser tab.
const IOS: f64 = 0.2237;
const TAB: f64 = 0.2;

fn sheet(mark: &Mark) -> Page {
    let mut page = Page::new(1200, 560);
    let body = &mark.body;
    page.text(40, 52, title(&mark.key), Style { size: 26, ..TITLE });
    for (colourway, top) in COLOURWAYS.iter().zip([84, 84 + 232]) {
        page.text(40, top + 16, colourway.title, LABEL);
        // App icon, large.
        page.icon(body, colourway, [40, top + 28], 180, IOS);
        // Home screen sizes.
        page.text(260, top + 16, "Home screen, 60 and 40 pt", LABEL);
        page.icon(body, colourway, [260, top + 28], 120, IOS);
        page.icon(body, colourway, [400, top + 28], 80, IOS);
        // Browser tabs, dark and light, at 32 and 16 px.
        page.text(520, top + 16, "Browser tab, 32 and 16 px", LABEL);
        for (tab, ink, y) in [(PANEL, TEXT, top + 28), ("#FFFFFF", "#1B1F24", top + 90)] {
            page.rect([520, y], [250, 50], tab);
            page.icon(body, colourway, [532, y + 9], 32, TAB);
            page.icon(body, colourway, [580, y + 17], 16, TAB);
            page.text(610, y + 30, "Archive-TG", Style { fill: ink, ..LABEL });
        }
        // Docs header: the bare mark beside the site name.
        page.text(810, top + 16, "Docs header and viewer sidebar", LABEL);
        for (plate, name, y) in [
            (PLATE, "Archive-TG", top + 28),
            (PANEL, "Archive TG", top + 90),
        ] {
            page.rect([810, y], [350, 50], plate);
            page.mark(body, colourway, [822.0, f64::from(y + 10)], 30.0);
            page.text(862, y + 32, name, Style { size: 17, ..TITLE });
        }
    }
    page
}

fn overview(marks: &[Mark]) -> Page {
    let (cell, pad) = (190, 40);
    let mut page = Page::new(pad + marks.len() as u32 * (cell + 24) + pad - 24, 560);
    for (colourway, top) in COLOURWAYS.iter().zip([60, 60 + 250]) {
        page.text(pad, top - 18, colourway.title, Style { size: 16, ..TITLE });
        for (column, mark) in (0..).zip(marks) {
            let x = pad + column * (cell + 24);
            page.icon(&mark.body, colourway, [x, top], cell, IOS);
            let middle = Style {
                anchor: "middle",
                ..LABEL
            };
            page.text(x + cell / 2, top + cell + 24, title(&mark.key), middle);
        }
    }
    page
}

/// Every proposal at 32 and 16 real pixels, and the same pixels enlarged.
fn pixels(marks: &[Mark]) -> Result<Page> {
    let (row, block) = (148, 330);
    let width = 40 + 150 + COLOURWAYS.len() as u32 * block;
    let mut page = Page::new(width, 60 + marks.len() as u32 * row);
    for (colourway, x) in COLOURWAYS.iter().zip([190, 190 + block]) {
        let text = format!("{}: 32 and 16 px, then enlarged", colourway.title);
        page.text(x, 36, &text, Style { size: 13, ..LABEL });
    }
    for (line, Mark { key, body }) in (0..).zip(marks) {
        let y = 56 + line * row;
        page.text(40, y + 70, title(key), TITLE);
        for (colourway, x) in COLOURWAYS.iter().zip([190, 190 + block]) {
            page.pixels(body, colourway, [x, y], 32, 1)?;
            page.pixels(body, colourway, [x, y + 48], 16, 1)?;
            page.pixels(body, colourway, [x + 48, y], 32, 4)?;
            page.pixels(body, colourway, [x + 192, y], 16, 8)?;
        }
    }
    Ok(page)
}

fn icon_file(body: &str, colourway: &Colourway) -> String {
    format!(
        "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 360 360' width='1024' height='1024'>\
         <rect width='360' height='360' fill='{PLATE}'/>{}</svg>\n",
        on_plate(body, colourway, colourway.key)
    )
}

fn load_marks(folder: &Path) -> Result<Vec<Mark>> {
    let mut marks = Vec::new();
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let path = entry.path().join("mark.svg");
        if path.is_file() {
            marks.push(Mark {
                key: entry.file_name().to_string_lossy().into_owned(),
                body: inner(&read_text(&path)?),
            });
        }
    }
    marks.sort_by(|a, b| a.key.cmp(&b.key));
    if marks.is_empty() {
        bail!(
            "no docs/design/logo/<key>/mark.svg found under {}",
            folder.display()
        );
    }
    for Mark { key, body } in &marks {
        let used: BTreeSet<_> = COLOUR
            .find_iter(body)
            .map(|colour| colour.as_str())
            .collect();
        let stray: Vec<_> = used.into_iter().filter(|c| !TOKENS.contains(c)).collect();
        if !stray.is_empty() {
            bail!(
                "{key}: colours outside the three tokens: {}",
                py::list(stray)
            );
        }
    }
    Ok(marks)
}

pub fn main() -> Result<()> {
    let folder = repo_root().join("docs/design/logo");
    let marks = load_marks(&folder)?;
    for mark in &marks {
        let folder = folder.join(&mark.key);
        sheet(mark).write(&folder.join("sheet.webp"), 2, LOSSY)?;
        for colourway in &COLOURWAYS {
            let icon = icon_file(&mark.body, colourway);
            fs::write(folder.join(format!("icon-{}.svg", colourway.key)), icon)?;
        }
    }
    overview(&marks).write(&folder.join("overview.webp"), 2, LOSSY)?;
    pixels(&marks)?.write(&folder.join("pixels.webp"), 1, LOSSLESS)?;
    let keys: Vec<_> = marks.iter().map(|mark| mark.key.as_str()).collect();
    println!("drew {} proposals: {}", marks.len(), keys.join(", "));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_committed_icon_files_are_what_the_marks_give() {
        let folder = repo_root().join("docs/design/logo");
        for Mark { key, body } in load_marks(&folder).unwrap() {
            for colourway in &COLOURWAYS {
                let path = folder
                    .join(&key)
                    .join(format!("icon-{}.svg", colourway.key));
                assert_eq!(
                    icon_file(&body, colourway),
                    read_text(&path).unwrap(),
                    "{key}"
                );
            }
        }
    }

    #[test]
    fn repeated_marks_get_their_own_ids_and_colours() {
        let body = inner(
            "<?xml version=\"1.0\"?>\n<svg viewBox=\"0 0 1 1\"><path id=\"a\" fill=\"url(#a)\" stroke=\"#2AABEE\"/></svg>\n",
        );
        assert_eq!(
            recolour(&body, &COLOURWAYS[1], "7"),
            "<path id=\"a-7\" fill=\"url(#a-7)\" stroke=\"#2DD4BF\"/>"
        );
    }

    #[test]
    fn a_mark_may_use_only_the_three_tokens() {
        let folder = tempfile::tempdir().unwrap();
        let error = |folder: &Path| format!("{:#}", load_marks(folder).err().unwrap());
        assert!(error(folder.path()).contains("mark.svg found under"));
        fs::create_dir(folder.path().join("x")).unwrap();
        fs::write(
            folder.path().join("x/mark.svg"),
            "<svg><path fill=\"#123456\"/></svg>",
        )
        .unwrap();
        assert!(error(folder.path()).contains("x: colours outside the three tokens: ['#123456']"));
    }
}
