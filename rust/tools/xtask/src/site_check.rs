// SPDX-License-Identifier: GPL-3.0-or-later
//! Post-build check of a Zensical site: the rules `zensical build --strict` does not enforce.
//!
//! Run from the repository root (the workflow does): the config is read from
//! ./zensical.toml unless its path is given. No config file is an error, never a skipped
//! pass.
//!
//! Exit 1 on any of these, each printed as one ERROR line:
//! - a link or image whose target is not in the built site: a nav entry whose page does not
//!   exist, a missing image, any other dangling href or src, in any quoting and with HTML
//!   entities decoded (Zensical validates Markdown page links; it does not validate images,
//!   nav entries or raw HTML links). A full URL into the site itself
//!   (`https://geiserx.github.io/<repo>/...`) is checked the same way. A redirect stub's own
//!   links (canonical and body) are checked too;
//! - a link whose #fragment is not an id on the target page, including links that come in
//!   through a snippet include (Zensical 0.1.0 does not check those; MkDocs strict did);
//! - an href ending in .md: a correct page link is rewritten to a directory URL, so a .md left
//!   in the HTML is a raw-HTML or unprocessed link, and it opens the llmstxt Markdown copy;
//! - a root-absolute link (/getting-started/) outside the site's own path prefix: it breaks
//!   under `https://geiserx.github.io/<repo>/` (MkDocs' `absolute_links: warn`, which Zensical
//!   ignores). The prefix comes from site_url, else the home page's canonical link; with
//!   neither, that is an error rather than a check that cannot fire;
//! - a page that no navigation entry links to: a stray file under docs/ published at a public
//!   URL that nothing reaches (MkDocs' `nav.omitted_files: warn`, which Zensical ignores);
//! - a .py, .pyc or __pycache__ entry in the site: the awesome lists keep their Markdown
//!   extension under docs/hooks/, and Zensical publishes every file not in exclude_docs;
//! - an awesome list's count token left in a page (`<!-- n:proyectos -->`, `n:categorias`,
//!   `n:retirados`): the Markdown extension that fills them in did not run. Only those three
//!   names: other pages write `<!-- n:... -->` comments of their own;
//! - a raw `<title>`, or an unclosed `<textarea>`, `<xmp>`, `<noembed>`, `<noframes>` (a
//!   self-closed `<textarea/>` counts as unclosed: HTML ignores that slash), or any
//!   `<plaintext>`, in a page's article outside inline SVG and MathML: a browser's HTML parser
//!   treats everything after it as text, so the rest of the page disappears (Markdown passes
//!   `<title>` written in prose through as a real tag; Archive-TG shipped that way);
//! - a list item left as text: a line in a page's article, outside `<pre>`, that starts with
//!   "- " or "* ". Markdown needs a blank line before a list that follows an indented
//!   paragraph; without it, the items run into one paragraph with the marks showing;
//! - a "Copy as Markdown" button (data-md-copy-url) whose Markdown copy does not exist in the
//!   site: the llmstxt plugin writes the copies, and only for pages its `sections` globs match;
//! - a link that cannot be resolved to a file (a %00 in its path);
//! - a page, redirect stub, llms.txt or link target that is no regular file inside the site:
//!   a file system link that leads out of it, or nowhere, is never read or accepted;
//! - an index.html that is not a content page (no md-content block, or a redirect stub);
//! - a site_url, or the canonical link standing in for it, that is not an absolute http(s) URL.
//!
//! And, from zensical.toml (Zensical drops what it does not know without a word; under MkDocs
//! strict an unknown plugin aborted the build):
//! - a plugin name Zensical 0.1.3 does not know (`redirect` for `redirects`, `llmstxtt`): the
//!   plugin's whole output silently vanishes otherwise;
//! - a theme feature name the Zensical UI 0.0.43 does not know (the list below is what its
//!   templates and bundle test for; `search.suggest` and `search.share` are not in it);
//! - `theme.variant` other than "modern" or "classic" (anything else is classic, silently),
//!   and a modern config (the default) whose index.html does not load the modern stylesheet;
//! - a `redirect_maps` entry whose stub was not written, a `redirect_maps` that is not a
//!   table, and `theme.features` that is not a list of strings;
//! - an enabled llmstxt plugin with no site/llms.txt, or `content.action.copy` in the
//!   features with a page that carries no copy button.
//!
//! Plugins are read in every form Zensical accepts (a table, or a list of names and one-entry
//! tables; `material/redirects` is `redirects`), and a plugin with `enabled = false` is treated
//! as off. With directory URLs off (the offline plugin turns them off) every .html file is a
//! page.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};
use std::rc::Rc;

use anyhow::{Result, anyhow};
use serde_json::{Map, Value, json};

use crate::files::{self, lf, slashed, walk};
use crate::html::Page;
use crate::process::{canonical, resolved};
use crate::py;
use crate::url::{self, Url, unquote};

/// Keys of _PLUGIN_UNSUPPORTED_OPTIONS in zensical/config.py (0.1.3): every other name is
/// dropped by `_convert_plugins` without a message. `material/` prefixes and `social/<x>`,
/// `privacy/<x>`, `optimize/<x>` instance names canonicalise the same way Zensical does.
#[rustfmt::skip]
const KNOWN_PLUGINS: [&str; 33] = [
    "api-autonav", "autorefs", "awesome-nav", "blog", "callouts", "exclude", "gh-admonitions",
    "git-revision-date-localized", "glightbox", "include-markdown", "literate-nav", "llmstxt",
    "macros", "markdown-exec", "markdownextradata", "meta", "meta-descriptions", "mike",
    "minify", "mkdocs-audio", "mkdocs-autoapi", "mkdocs-nav-weight", "mkdocs-video",
    "mkdocstrings", "offline", "optimize", "privacy", "redirects", "rss", "search", "social",
    "table-reader", "tags",
];
/// Feature names the shipped UI tests for (zensical_ui 0.0.43, read from its templates and
/// bundle.*.min.js). Regenerate after a bump with:
///   grep -rhoE '"[a-z]+(\.[a-z]+)+" in features' <site-packages>/zensical_ui/templates | sort -u
///   grep -oE '"(navigation|content|search|toc|header|announce)\.[a-z.]+"' .../bundle.*.min.js | sort -u
#[rustfmt::skip]
const KNOWN_FEATURES: [&str; 29] = [
    "announce.dismiss", "content.action.copy", "content.action.edit", "content.action.view",
    "content.code.annotate", "content.code.copy", "content.code.select",
    "content.footnote.tooltips", "content.lazy", "content.tabs.link", "content.tooltips",
    "header.autohide", "navigation.expand", "navigation.footer", "navigation.indexes",
    "navigation.instant", "navigation.instant.prefetch", "navigation.instant.preview",
    "navigation.instant.progress", "navigation.path", "navigation.prune", "navigation.sections",
    "navigation.tabs", "navigation.tabs.sticky", "navigation.top", "navigation.tracking",
    "search.highlight", "toc.follow", "toc.integrate",
];

type Errors = BTreeSet<String>;

/// The plugin name Zensical resolves a config key to (`material/search` is `search`).
fn canonical_plugin(name: &str) -> &str {
    let name = name.strip_prefix("material/").unwrap_or(name);
    match name.split_once('/') {
        Some((plugin @ ("social" | "privacy" | "optimize"), _)) => plugin,
        _ => name,
    }
}

/// The plugins in the order and with the names as written, keyed by name.
struct Plugins(Map<String, Value>);

impl Plugins {
    /// `plugins` in any form Zensical accepts: a table, or a list of names and one-entry
    /// tables.
    fn read(raw: &Value, errors: &mut Errors) -> Self {
        let mut table = Map::new();
        let kind = match raw {
            Value::Null => "",
            Value::Object(raw) => {
                table = raw.clone();
                ""
            }
            Value::Array(items) => {
                for item in items {
                    match item {
                        Value::String(name) => {
                            table.insert(name.clone(), json!({}));
                        }
                        Value::Object(entry) if entry.len() == 1 => table.extend(entry.clone()),
                        _ => {
                            errors.insert(format!(
                                "zensical.toml: plugins entry {} is neither a name nor a one-entry table",
                                py::value(item)
                            ));
                        }
                    }
                }
                ""
            }
            Value::Bool(_) => "bool",
            Value::Number(number) if number.is_f64() => "float",
            Value::Number(_) => "int",
            Value::String(_) => "str",
        };
        if !kind.is_empty() {
            errors.insert(format!(
                "zensical.toml: plugins is a {kind}, not a table or a list"
            ));
        }
        Self(table)
    }

    fn spelled<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Value> {
        let same = move |(key, _): &(&String, _)| canonical_plugin(key) == name;
        self.0.iter().filter(same).map(|(_, options)| options)
    }

    /// Whether the plugin is configured under any of its key spellings and not `enabled = false`.
    fn on(&self, name: &str) -> bool {
        self.spelled(name)
            .next()
            .is_some_and(|options| options["enabled"] != false)
    }

    /// The plugin's option table, under whichever key spelling the config uses.
    fn options<'a>(&'a self, name: &'a str) -> &'a Value {
        self.spelled(name)
            .find(|options| options.is_object())
            .unwrap_or(&Value::Null)
    }
}

/// The [project] table of zensical.toml; an unreadable or empty config is an error.
fn read_config(path: &Path, errors: &mut Errors) -> Value {
    let shown = path.display();
    if !path.is_file() {
        errors.insert(format!(
            "{shown}: config file not found (run from the repository root, or pass its path)"
        ));
        return Value::Null;
    }
    let mut config = match files::read_toml(path) {
        Ok(config) => config,
        Err(error) => {
            // The parser shows the line in question over several lines of its own.
            let error = error.root_cause().to_string();
            let error: Vec<_> = error.split_whitespace().collect();
            errors.insert(format!("{shown}: not valid TOML: {}", error.join(" ")));
            return Value::Null;
        }
    };
    // Every config check reads [project]: without it they would all pass by skipping.
    let project = config["project"].take();
    if !project
        .as_object()
        .is_some_and(|project| !project.is_empty())
    {
        errors.insert(format!(
            "{shown}: no [project] table, so no config check can run"
        ));
        return Value::Null;
    }
    project
}

/// `path` without links and "..", also when the file does not exist.
fn real(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            part => {
                out.push(part);
                if out.is_symlink() {
                    out = resolved(&out);
                }
            }
        }
    }
    out
}

/// Where a link leads.
enum Target {
    /// Not in this site.
    Outside,
    /// A rooted path outside the site's prefix.
    Rooted,
    Invalid,
    /// What [`Site::file`] says about it.
    File(Result<PathBuf, String>),
}

/// The built site, with each page parsed once.
struct Site {
    root: PathBuf,
    /// The scheme, host and port the site is published at.
    origin: Option<Url>,
    prefix: String,
    parsed: RefCell<BTreeMap<PathBuf, Rc<Page>>>,
}

impl Site {
    /// The canonical path of a regular file inside the site, or what is wrong with `path`, to
    /// follow its name in a message. Every file that is read or accepted comes through here.
    fn file(&self, path: &Path) -> Result<PathBuf, String> {
        // A file that is missing has no canonical path, but it can still lie outside.
        let target = real(path);
        let found = canonical(&target);
        let shown = found.as_ref().unwrap_or(&target);
        if !shown.starts_with(&self.root) {
            // ../LICENSE from the top page: the file exists in the checkout, not on Pages.
            let shown = shown.display();
            return Err(format!("leaves the built site (resolves to {shown})"));
        }
        match found {
            Ok(found) if found.is_file() => Ok(found),
            _ => Err(format!("-> missing {}", self.relative(&target))),
        }
    }

    /// The page in a file that [`Site::file`] returned.
    fn parse(&self, path: &Path) -> Result<Rc<Page>> {
        if let Some(page) = self.parsed.borrow().get(path) {
            return Ok(Rc::clone(page));
        }
        let page = Rc::new(Page::new(&lf(&String::from_utf8_lossy(&files::read(
            path,
        )?))));
        self.parsed
            .borrow_mut()
            .insert(path.to_owned(), Rc::clone(&page));
        Ok(page)
    }

    fn inside(&self, path: &str) -> bool {
        path.starts_with(&self.prefix) || format!("{path}/") == self.prefix
    }

    fn relative(&self, path: &Path) -> String {
        match path.strip_prefix(&self.root) {
            Ok(path) => slashed(path),
            Err(_) => path.display().to_string(),
        }
    }

    /// The file that a link on `page` lands on.
    fn resolve(&self, page: &Path, link: &str) -> Target {
        let Some(url) = url::parse(link) else {
            return Target::Invalid;
        };
        let Ok(port) = url.port else {
            return Target::Invalid;
        };
        let mut path = unquote(&url.path);
        if !["", "http", "https"].contains(&url.scheme.as_str()) {
            return Target::Outside; // mailto:, data:, javascript:
        }
        if url.authority.is_some() {
            // https://host/... or //host/...: in this site only on its own host and prefix
            let host = self.origin.as_ref().map_or("", |origin| &origin.host);
            let own = self
                .origin
                .as_ref()
                .and_then(|origin| origin.port.ok().flatten());
            if url.host != host || !(port == own || [None, Some(80), Some(443)].contains(&port)) {
                return Target::Outside;
            }
            if path.is_empty() {
                path = "/".into();
            }
            if !self.inside(&path) {
                return Target::Outside; // another site on the same host
            }
        } else if !url.scheme.is_empty() {
            return Target::Outside;
        } else if path.is_empty() {
            return Target::File(self.file(page)); // "", "#x", "?q#x": the page itself
        }
        if path.contains('\0') {
            return Target::Invalid;
        }
        let target = if path.starts_with('/') {
            if !self.inside(&path) {
                return Target::Rooted;
            }
            self.root
                .join(path.get(self.prefix.len()..).unwrap_or_default())
        } else {
            page.parent().unwrap_or(page).join(&path)
        };
        let mut target = real(&target);
        if path.ends_with('/') || target.is_dir() {
            target.push("index.html");
        }
        Target::File(self.file(&target))
    }
}

pub struct Report {
    pub pages: usize,
    pub errors: Errors,
    pub prefix: String,
}

/// Run every check over the built site and its config.
pub fn check(root: &Path, config: &Path) -> Result<Report> {
    let mut errors = Errors::new();
    let mut add = |error: String| {
        errors.insert(error);
    };
    let root = resolved(root);
    let mut found = Errors::new();
    let config = read_config(config, &mut found);
    let plugins = Plugins::read(&config["plugins"], &mut found);
    found.into_iter().for_each(&mut add);
    let theme = match &config["theme"] {
        Value::String(name) => json!({ "name": name }),
        theme => theme.clone(),
    };
    // The offline plugin turns directory URLs off (zensical/config.py, _apply_offline_plugin).
    let directory_urls = config["use_directory_urls"] != false && !plugins.on("offline");

    let mut site = Site {
        root,
        origin: None,
        prefix: "/".into(),
        parsed: RefCell::default(),
    };
    let index = site.file(&site.root.join("index.html"));
    let home = site.parse(&index.map_err(|problem| anyhow!("index.html {problem}"))?)?;
    let from_canonical = !py::truthy(&config["site_url"]);
    let site_url = match &config["site_url"] {
        _ if from_canonical => home.canonical.clone().unwrap_or_default(),
        Value::String(url) => url.clone(),
        other => py::value(other),
    };
    let origin = url::parse(&site_url).filter(|url| url.port.is_ok());
    match &origin {
        None => add(format!(
            "site_url {} is not a valid URL",
            py::string(&site_url)
        )),
        Some(url)
            if site_url.is_empty()
                || (["http", "https"].contains(&url.scheme.as_str()) && !url.host.is_empty()) => {}
        Some(_) => add(format!(
            "site_url {} is not an absolute http(s) URL",
            py::string(&site_url)
        )),
    }
    if let Some(url) = origin.as_ref().filter(|_| !site_url.is_empty()) {
        let mut prefix = unquote(&url.path);
        if from_canonical && prefix.ends_with(".html") {
            // canonical .../index.html: its directory
            prefix.truncate(prefix.rfind('/').unwrap_or(prefix.len()));
        }
        if !prefix.ends_with('/') {
            prefix.push('/');
        }
        site.prefix = prefix;
    } else {
        add(
            "no site_url in zensical.toml and no canonical link in index.html: the \
             root-absolute link check has no prefix to check against"
                .into(),
        );
    }
    site.origin = origin;
    let site = site;

    let entries = walk(&site.root)?;
    for path in &entries {
        let source = path
            .extension()
            .is_some_and(|extension| extension == "py" || extension == "pyc");
        if source || path.iter().any(|part| part == "__pycache__") {
            add(format!(
                "{}: source file published (add its directory to exclude_docs)",
                slashed(path)
            ));
        }
    }

    let mut features = Vec::new();
    if py::truthy(&theme["features"]) {
        let given = theme["features"].as_array();
        match given.and_then(|list| list.iter().map(Value::as_str).collect()) {
            Some(names) => features = names,
            None => add(format!(
                "zensical.toml: theme.features must be a list of strings, got {}",
                py::value(&theme["features"])
            )),
        }
    }
    let copy_on = features.contains(&"content.action.copy");

    let mut nav_targets = BTreeSet::new();
    let mut pages = Vec::new();
    for relative in &entries {
        let path = site.root.join(relative);
        if relative
            .extension()
            .is_none_or(|extension| extension != "html")
            || (path.is_dir() && !path.is_symlink())
        {
            continue;
        }
        let rel = slashed(relative);
        let file = match site.file(&path) {
            Ok(file) => file,
            Err(problem) => {
                add(format!("{rel} {problem}"));
                continue;
            }
        };
        let doc = site.parse(&file)?;
        let named = if directory_urls {
            relative
                .file_name()
                .is_some_and(|name| name == "index.html")
        } else {
            rel != "404.html"
        };
        let is_page = named && doc.content && !doc.stub;
        for tag in &doc.swallowed {
            add(format!(
                "{rel}: raw <{tag}> in the page body hides everything after it in a browser"
            ));
        }
        for item in &doc.glued {
            add(format!(
                "{rel}: list item left as text, add a blank line before the list: {}",
                py::string(item)
            ));
        }
        for token in &doc.tokens {
            add(format!(
                "{rel}: build token {token} was not filled in (extension not loaded?)"
            ));
        }
        for link in &doc.urls {
            let url = &link.url;
            let target = match site.resolve(&path, url) {
                Target::Outside => continue,
                Target::Invalid => {
                    add(format!("{rel}: {} is not a valid URL", py::string(url)));
                    continue;
                }
                Target::Rooted => {
                    add(format!(
                        "{rel}: absolute link {url} (outside {})",
                        site.prefix
                    ));
                    continue;
                }
                Target::File(Ok(target)) => target,
                Target::File(Err(problem)) => {
                    add(format!("{rel}: {url} {problem}"));
                    continue;
                }
            };
            let Some(parts) = url::parse(url) else {
                continue;
            };
            // <head> holds <link rel="alternate" type="text/markdown" href="./index.md">
            // from the llmstxt plugin, a legitimate .md href; this rule reads the body only.
            if !link.in_head && unquote(&parts.path).ends_with(".md") {
                add(format!(
                    "{rel}: {url} links a Markdown source, not a page URL (raw HTML link?)"
                ));
            }
            // A text directive (#id:~:text=...) is not part of the id; #top needs no id. A
            // redirect stub's ids are not checked: the browser lands on the stub's target.
            let fragment = unquote(&parts.fragment);
            let fragment = fragment.split(":~:").next().unwrap_or_default();
            if ["a", "area"].contains(&link.tag.as_str())
                && !fragment.is_empty()
                && fragment.to_lowercase() != "top"
                && target
                    .extension()
                    .is_some_and(|extension| extension == "html")
            {
                let landing = site.parse(&target)?;
                if !landing.stub && !landing.ids.contains(fragment) {
                    add(format!(
                        "{rel}: {url} -> no id {} on {}",
                        py::string(fragment),
                        site.relative(&target)
                    ));
                }
            }
        }
        for url in &doc.copies {
            let copy = match site.resolve(&path, url) {
                Target::File(Ok(target)) => target
                    .extension()
                    .is_some_and(|extension| extension == "md"),
                _ => false,
            };
            if !copy {
                add(format!(
                    "{rel}: Copy as Markdown points at {}, which is not a Markdown copy in the site (llmstxt sections?)",
                    py::string(url)
                ));
            }
        }
        if is_page && copy_on && doc.copies.is_empty() {
            add(format!(
                "{rel}: content.action.copy is on but the page has no Copy as Markdown button"
            ));
        }
        for url in &doc.nav {
            if let Target::File(Ok(target)) = site.resolve(&path, url) {
                nav_targets.insert(target);
            }
        }
        if is_page {
            pages.push((rel, file));
        }
    }

    if !pages.iter().any(|(rel, _)| rel == "index.html") {
        add("index.html is not a content page (no md-content block, or a redirect stub)".into());
    }
    for (rel, file) in &pages {
        if !nav_targets.contains(file) {
            add(format!(
                "{rel}: page is in no navigation entry (stray page)"
            ));
        }
    }

    if !config.is_null() {
        for name in plugins.0.keys() {
            let plugin = canonical_plugin(name);
            if !KNOWN_PLUGINS.contains(&plugin) {
                add(format!(
                    "zensical.toml: plugin {} is unknown to Zensical and silently ignored",
                    py::string(name)
                ));
            }
        }
        for name in features
            .iter()
            .filter(|name| !KNOWN_FEATURES.contains(name))
        {
            add(format!(
                "zensical.toml: feature {} is unknown to the Zensical UI and silently ignored",
                py::string(name)
            ));
        }
        // "modern" is Zensical's default (config.py, set_default).
        let modern = theme
            .get("variant")
            .is_none_or(|variant| variant == "modern");
        if !modern && theme["variant"] != "classic" {
            add(format!(
                "zensical.toml: theme.variant {} is not modern or classic (Zensical falls back to classic silently)",
                py::value(&theme["variant"])
            ));
        }
        if modern
            && !home
                .styles
                .iter()
                .any(|href| href.contains("assets/stylesheets/modern/"))
        {
            add(
                "index.html does not load the modern stylesheet although theme.variant is modern"
                    .into(),
            );
        }
        if plugins.on("redirects") {
            let maps = &plugins.options("redirects")["redirect_maps"];
            if py::truthy(maps) && !maps.is_object() {
                add(format!(
                    "zensical.toml: redirects redirect_maps must be a table, got {}",
                    py::value(maps)
                ));
            }
            for source in maps.as_object().into_iter().flat_map(Map::keys) {
                let stub = stub_path(source, directory_urls);
                let redirects = match site.file(&site.root.join(&stub)) {
                    Ok(file) => site.parse(&file)?.stub,
                    Err(_) => false,
                };
                if !redirects {
                    add(format!(
                        "redirect_maps {}: no redirect stub at {stub}",
                        py::string(source)
                    ));
                }
            }
        }
        let llms = site.root.join("llms.txt");
        if plugins.on("llmstxt") {
            if !llms.is_file() {
                add("llmstxt plugin is configured but site/llms.txt was not written".into());
            } else if let Err(problem) = site.file(&llms) {
                add(format!("llms.txt {problem}"));
            }
        }
    }
    Ok(Report {
        pages: pages.len(),
        errors,
        prefix: site.prefix,
    })
}

/// The file that a redirect from the page `source` is written to.
fn stub_path(source: &str, directory_urls: bool) -> String {
    let page = source.trim_start_matches('/');
    let mut page = page.strip_suffix(".md").unwrap_or(page).to_owned();
    let named = |page: &str, name: &str| page == name || page.ends_with(&format!("/{name}"));
    // A README page is its folder's index: sub/README.md -> sub/index.html in every mode.
    if named(&page, "README") {
        page.truncate(page.len() - "README".len());
        page.push_str("index");
    }
    if !directory_urls || named(&page, "index") {
        format!("{page}.html")
    } else {
        format!("{page}/index.html")
    }
}

/// Print one ERROR line for each problem. Returns whether there is none.
pub fn main(root: &Path, config: &Path) -> Result<bool> {
    if !root.join("index.html").is_file() {
        println!(
            "ERROR {}: no index.html (did the build run?)",
            root.display()
        );
        return Ok(false);
    }
    let report = check(root, config)?;
    for error in &report.errors {
        println!("ERROR {error}");
    }
    println!(
        "site-check: {} pages, {} errors, prefix {}",
        report.pages,
        report.errors.len(),
        report.prefix
    );
    Ok(report.errors.is_empty())
}

#[cfg(test)]
mod tests;
