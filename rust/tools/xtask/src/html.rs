// SPDX-License-Identifier: GPL-3.0-or-later
//! The parts of one built HTML file that the site check reads.

use std::collections::{BTreeMap, BTreeSet};
use std::mem::take;
use std::sync::LazyLock;

use html5gum::{State, Token, Tokenizer};
use regex::Regex;

use crate::url;

/// Raw tags after which a browser takes the rest of the page as text.
const SWALLOW: [&str; 6] = [
    "title",
    "textarea",
    "xmp",
    "plaintext",
    "noembed",
    "noframes",
];
/// HTML ignores the slash in <x/> except on these and in SVG/MathML: <textarea/> opens a textarea.
const VOID: [&str; 14] = [
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source",
    "track", "wbr",
];
/// The <title> of a Zensical redirect stub.
const STUB: &str = "Redirecting...";

static TOKEN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^<!--\s*n:(?:proyectos|categorias|retirados)\s*-->$").expect("a valid pattern")
});
static GLUED: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\n[ \t]*[-*] +(.{0,40})").expect("a valid pattern"));

pub struct Link {
    pub tag: String,
    pub url: String,
    pub in_head: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Context {
    Html,
    /// Inside <svg> or <math>.
    Foreign,
}

/// The parts the checks read, from a real HTML tokenizer: any quoting, entities decoded,
/// nothing taken from <script>/<style> text, comments or escaped code.
pub struct Page {
    pub urls: Vec<Link>,
    pub ids: BTreeSet<String>,
    /// The targets of the "Copy as Markdown" buttons.
    pub copies: Vec<String>,
    pub nav: Vec<String>,
    pub styles: Vec<String>,
    pub canonical: Option<String>,
    /// Carries the theme's md-content block: a page, not a copied asset.
    pub content: bool,
    /// Raw tags that hide the rest of the page.
    pub swallowed: Vec<String>,
    /// Count tokens that were not filled in.
    pub tokens: Vec<String>,
    /// List items that Markdown left as text.
    pub glued: Vec<String>,
    /// A redirect stub: its links are checked, but it is not a page.
    pub stub: bool,

    title: Option<String>,
    in_title: bool,
    in_head: bool,
    /// Inside <pre>, <script> or <style>, where a "- " line is content.
    verbatim: usize,
    article: usize,
    template: usize,
    context: Vec<Context>,
    /// Swallowing tags waiting for their end tag.
    open: Vec<String>,
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

impl Page {
    pub fn new(source: &str) -> Self {
        let mut page = Self {
            urls: Vec::new(),
            ids: BTreeSet::new(),
            copies: Vec::new(),
            nav: Vec::new(),
            styles: Vec::new(),
            canonical: None,
            content: false,
            swallowed: Vec::new(),
            tokens: Vec::new(),
            glued: Vec::new(),
            stub: false,
            title: None,
            in_title: false,
            in_head: true,
            verbatim: 0,
            article: 0,
            template: 0,
            context: vec![Context::Html],
            open: Vec::new(),
        };
        let mut tokens = Tokenizer::new(source);
        let mut data = String::new();
        while let Some(Ok(token)) = tokens.next() {
            match token {
                Token::String(part) => {
                    data.push_str(&text(&part));
                    continue;
                }
                Token::Error(_) => continue,
                token => {
                    page.data(&take(&mut data));
                    match token {
                        Token::StartTag(tag) => {
                            let name = text(&tag.name);
                            let attributes = tag.attributes.iter();
                            let attributes = attributes
                                .map(|(key, value)| (text(key), text(value).trim().to_owned()))
                                .collect();
                            page.start(&name, &attributes, tag.self_closing);
                            if !tag.self_closing {
                                match name.as_str() {
                                    "script" => tokens.set_state(State::ScriptData),
                                    "style" => tokens.set_state(State::RawText),
                                    _ => {}
                                }
                            }
                        }
                        Token::EndTag(tag) => page.end(&text(&tag.name)),
                        Token::Comment(comment) => page.comment(&text(&comment)),
                        _ => {}
                    }
                }
            }
        }
        page.data(&data);
        let open = take(&mut page.open);
        page.swallowed.extend(open);
        page.stub = page
            .title
            .as_deref()
            .is_some_and(|title| title.trim() == STUB);
        page
    }

    fn here(&self) -> Context {
        self.context.last().copied().unwrap_or(Context::Html)
    }

    /// Record ids, URLs, copy targets, nav links and the canonical link of one tag.
    fn start(&mut self, tag: &str, attributes: &BTreeMap<String, String>, slash: bool) {
        let drawing = matches!(tag, "svg" | "math");
        let foreign = self.here() == Context::Foreign || drawing;
        let empty = slash && (VOID.contains(&tag) || foreign);
        if tag == "body" {
            self.in_head = false;
        }
        if tag == "title" && self.in_head && self.title.is_none() && !empty {
            self.title = Some(String::new());
            self.in_title = true;
        }
        if !empty {
            match tag {
                "article" => self.article += 1,
                "template" => self.template += 1,
                "pre" | "script" | "style" => self.verbatim += 1,
                "svg" | "math" => self.context.push(Context::Foreign),
                "foreignobject" if foreign => self.context.push(Context::Html),
                _ => {}
            }
        }
        let get = |key: &str| attributes.get(key).map(String::as_str);
        let named = |key: &str| get(key).filter(|value| !value.is_empty());
        if self.template == 0 {
            // Ids inside <template> are not in the document.
            self.ids.extend(named("id").map(str::to_owned));
            if tag == "a" {
                self.ids.extend(named("name").map(str::to_owned));
            }
        }
        for url in ["href", "src"].into_iter().filter_map(get) {
            self.urls.push(Link {
                tag: tag.to_owned(),
                url: url.to_owned(),
                in_head: self.in_head,
            });
        }
        self.copies
            .extend(get("data-md-copy-url").map(str::to_owned));
        let has = |key: &str, word: &str| {
            get(key).is_some_and(|value| value.split_whitespace().any(|other| other == word))
        };
        let href = get("href");
        if tag == "link" && has("rel", "canonical") {
            self.canonical = href.map(str::to_owned);
        }
        if tag == "link" && has("rel", "stylesheet") {
            self.styles.push(href.unwrap_or_default().to_owned());
        }
        self.content |= has("class", "md-content");
        // The toc's #heading entries carry md-nav__link too: they point at the page itself,
        // so only links with a path count toward reachability.
        if let Some(href) = href
            && tag == "a"
            && (has("class", "md-nav__link") || has("class", "md-tabs__link"))
            && url::parse(href).is_some_and(|url| !url.path.is_empty())
        {
            self.nav.push(href.to_owned());
        }
        // In an article and in HTML context (an SVG <title> is the drawing's name), a raw
        // <title> or <plaintext> always hides text; the others only when never closed.
        if self.article > 0 && self.here() == Context::Html && SWALLOW.contains(&tag) {
            if matches!(tag, "title" | "plaintext") {
                self.swallowed.push(tag.to_owned());
            } else if !empty {
                self.open.push(tag.to_owned());
            }
        }
    }

    /// Collect the <head> title text, and list items left as text in the article.
    fn data(&mut self, data: &str) {
        if self.in_title
            && let Some(title) = &mut self.title
        {
            title.push_str(data);
        }
        if self.article > 0 && self.verbatim == 0 {
            let items = GLUED.captures_iter(data).map(|item| item[1].to_owned());
            self.glued.extend(items);
        }
    }

    /// Close what the matching start tag opened.
    fn end(&mut self, tag: &str) {
        let opened = match tag {
            "svg" | "math" => Some(Context::Foreign),
            "foreignobject" => Some(Context::Html),
            _ => None,
        };
        match tag {
            "title" => self.in_title = false,
            "article" => self.article = self.article.saturating_sub(1),
            "template" => self.template = self.template.saturating_sub(1),
            "pre" | "script" | "style" => self.verbatim = self.verbatim.saturating_sub(1),
            _ if self.context.len() > 1 && opened == Some(self.here()) => {
                self.context.pop();
            }
            _ => {}
        }
        if let Some(index) = self.open.iter().position(|open| open == tag) {
            self.open.remove(index);
        }
    }

    /// An awesome list's count token is a comment: report one left in an article.
    fn comment(&mut self, data: &str) {
        let token = format!("<!--{data}-->");
        if self.article > 0 && TOKEN.is_match(&token) {
            self.tokens.push(token);
        }
    }
}
