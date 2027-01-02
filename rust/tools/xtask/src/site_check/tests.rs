// SPDX-License-Identifier: GPL-3.0-or-later
//! One small site that passes, and one change for each rule that must fail it.

use std::fs;

use tempfile::TempDir;

use super::*;

const CONFIG: &str = r#"
[project]
site_url = "https://example.org/Demo/"

[project.theme]
features = ["navigation.top"]
"#;

const NAV: &str = r#"<nav>
<a class="md-nav__link" href="/Demo/">Home</a>
<a class="md-tabs__link" href="/Demo/guide/">Guide</a>
</nav>"#;

/// A page of the theme, with `article` as its text.
fn page(article: &str) -> String {
    format!(
        r#"<!doctype html><html><head><title>Demo</title>
<link rel="canonical" href="https://example.org/Demo/">
<link rel="stylesheet" href="/Demo/assets/stylesheets/modern/main.css">
<link rel="alternate" type="text/markdown" href="./index.md"></head>
<body>{NAV}<div class="md-content"><article>{article}</article></div></body></html>"#
    )
}

fn stub(target: &str) -> String {
    format!(
        r#"<html><head><title>Redirecting...</title><link rel="canonical" href="{target}">
</head><body><a href="{target}">here</a></body></html>"#
    )
}

struct Demo {
    folder: TempDir,
    config: String,
}

impl Demo {
    fn new() -> Self {
        let demo = Self {
            folder: tempfile::tempdir().unwrap(),
            config: CONFIG.into(),
        };
        demo.write("index.html", &page("<h1 id=\"top-title\">Home</h1>"))
            .write("index.md", "# Home\n")
            .write("guide/index.html", &page("<h1 id=\"guide\">Guide</h1>"))
            .write("guide/index.md", "# Guide\n")
            .write(
                "404.html",
                &page("Not found").replace("./index.md", "/Demo/index.md"),
            )
            .write("assets/stylesheets/modern/main.css", "");
        demo
    }

    /// The home page holds `article`; the rest of the site is as it was.
    fn home(article: &str) -> Self {
        let demo = Self::new();
        demo.write("index.html", &page(article));
        demo
    }

    /// The site is as it was, with another configuration.
    fn configured(config: &str) -> Self {
        let mut demo = Self::new();
        demo.config = config.into();
        demo
    }

    fn write(&self, name: &str, text: &str) -> &Self {
        let path = self.root().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
        self
    }

    fn remove(&self, name: &str) -> &Self {
        fs::remove_file(self.root().join(name)).unwrap();
        self
    }

    fn root(&self) -> PathBuf {
        self.folder.path().join("site")
    }

    fn report(&self) -> Report {
        let config = self.folder.path().join("zensical.toml");
        fs::write(&config, &self.config).unwrap();
        check(&self.root(), &config).unwrap()
    }

    #[track_caller]
    fn passes(&self) {
        self.fails(&[]);
    }

    #[track_caller]
    fn fails(&self, expected: &[&str]) {
        assert_eq!(self.report().errors.iter().collect::<Vec<_>>(), expected);
    }
}

/// The problems of a home page that holds `article`.
#[track_caller]
fn home_fails(article: &str, expected: &[&str]) {
    Demo::home(article).fails(expected);
}

/// A configuration with more lines in `[project]`, and its theme table.
fn project(lines: &str) -> String {
    CONFIG.replace("[project]\n", &format!("[project]\n{lines}\n"))
}

#[test]
fn a_correct_site_passes() {
    let report = Demo::new().report();
    assert_eq!(report.errors, Errors::new());
    assert_eq!((report.pages, report.prefix.as_str()), (2, "/Demo/"));
}

#[test]
fn the_exit_status_follows_the_problems() {
    let demo = Demo::new();
    demo.report();
    let config = demo.folder.path().join("zensical.toml");
    assert!(main(&demo.root(), &config).unwrap());
    demo.remove("guide/index.md").write("x.py", "");
    assert!(!main(&demo.root(), &config).unwrap());
    demo.remove("index.html");
    assert!(!main(&demo.root(), &config).unwrap());
}

mod links {
    use super::*;

    #[test]
    fn a_link_or_an_image_needs_its_target() {
        home_fails(
            r#"<a href="gone/">x</a><img src='img/gone.png'><a href=/Demo/gone.html>x</a>"#,
            &[
                "index.html: /Demo/gone.html -> missing gone.html",
                "index.html: gone/ -> missing gone/index.html",
                "index.html: img/gone.png -> missing img/gone.png",
            ],
        );
        let demo = Demo::home(r#"<a href="guide">x</a><img src="a%20b&amp;c.png">"#);
        demo.write("a b&c.png", "").passes();
    }

    #[test]
    fn a_navigation_entry_needs_its_page() {
        let demo = Demo::new();
        demo.remove("guide/index.html").fails(&[
            "404.html: /Demo/guide/ -> missing guide/index.html",
            "index.html: /Demo/guide/ -> missing guide/index.html",
        ]);
    }

    #[test]
    fn a_full_address_of_the_site_itself_is_checked() {
        home_fails(
            r#"<a href="https://example.org/Demo/gone/">x</a><a href="//EXAMPLE.org:443/Demo/no/">x</a>"#,
            &[
                "index.html: //EXAMPLE.org:443/Demo/no/ -> missing no/index.html",
                "index.html: https://example.org/Demo/gone/ -> missing gone/index.html",
            ],
        );
        // Other hosts, other sites on this host and other schemes are not ours to check.
        home_fails(
            r#"<a href="https://example.com/Demo/gone/">x</a><a href="https://example.org/Other/">x</a>
            <a href="https://example.org">x</a><a href="https://example.org:8443/Demo/gone/">x</a>
            <a href="mailto:a@example.org">x</a><img src="data:image/png;base64,AA==">
            <a href="javascript:void(0)">x</a><a href="https:gone/">x</a>"#,
            &[],
        );
    }

    #[test]
    fn a_redirect_stub_has_its_links_checked() {
        let demo = Demo::new();
        demo.write("old/index.html", &stub("../gone/"));
        demo.fails(&["old/index.html: ../gone/ -> missing gone/index.html"]);
        demo.write("old/index.html", &stub("../guide/#no-id-check"))
            .fails(&[
                "old/index.html: ../guide/#no-id-check -> no id 'no-id-check' on guide/index.html",
            ]);
        demo.write("old/index.html", &stub("../guide/")).passes();
    }

    #[test]
    fn a_fragment_needs_its_id() {
        home_fails(
            r##"<a href="guide/#no">x</a><a href="#no">x</a><area href="?q#no">"##,
            &[
                "index.html: #no -> no id 'no' on index.html",
                "index.html: ?q#no -> no id 'no' on index.html",
                "index.html: guide/#no -> no id 'no' on guide/index.html",
            ],
        );
        home_fails(
            r##"<a name="old-anchor"></a><p id="caf&eacute;">x</p>
            <a href="guide/#guide">x</a><a href="#old-anchor">x</a><a href="#caf%C3%A9">x</a>
            <a href="#">x</a><a href="#TOP">x</a><a href="guide/#guide:~:text=Guide">x</a>
            <a href="#:~:text=Home">x</a><img src="guide/#no">"##,
            &[],
        );
        // An id inside <template> is not in the document.
        home_fails(
            r##"<template><p id="a"></p></template><a href="#a">x</a>"##,
            &["index.html: #a -> no id 'a' on index.html"],
        );
        // A browser follows a redirect stub, so its ids do not count.
        let demo = Demo::home(r#"<a href="old/#guide">x</a>"#);
        demo.write("old/index.html", &stub("../guide/")).passes();
    }

    #[test]
    fn a_page_link_must_not_open_the_markdown_copy() {
        home_fails(
            r#"<a href="guide/index.md">x</a>"#,
            &[
                "index.html: guide/index.md links a Markdown source, not a page URL (raw HTML link?)",
            ],
        );
    }

    #[test]
    fn a_rooted_link_must_stay_under_the_prefix() {
        home_fails(
            r#"<a href="/guide/">x</a><a href="/Demonstration/">x</a>"#,
            &[
                "index.html: absolute link /Demonstration/ (outside /Demo/)",
                "index.html: absolute link /guide/ (outside /Demo/)",
            ],
        );
        home_fails(r#"<a href="/Demo">x</a>"#, &[]);
    }

    #[test]
    fn a_link_must_not_leave_the_site() {
        let demo = Demo::home(r#"<a href="../LICENSE">x</a>"#);
        let license = resolved(demo.folder.path()).join("LICENSE");
        fs::write(&license, "").unwrap();
        let shown = license.display();
        demo.fails(&[&format!(
            "index.html: ../LICENSE leaves the built site (resolves to {shown})"
        )]);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_of_the_file_system_is_followed() {
        let demo = Demo::home(r#"<a href="out/">x</a>"#);
        let outside = resolved(demo.folder.path()).join("outside");
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join("index.html"), "").unwrap();
        std::os::unix::fs::symlink(&outside, demo.root().join("out")).unwrap();
        let shown = outside.join("index.html");
        demo.fails(&[&format!(
            "index.html: out/ leaves the built site (resolves to {})",
            shown.display()
        )]);
    }

    #[test]
    fn a_link_through_a_parent_folder_finds_its_page() {
        home_fails(r#"<a href="no-folder/../guide">x</a>"#, &[]);
    }

    #[test]
    fn an_address_that_names_no_file_is_refused() {
        home_fails(
            r#"<a href="a%00b">x</a><a href="http://[::1/">x</a><a href="https://example.org:x/">x</a>"#,
            &[
                "index.html: 'a%00b' is not a valid URL",
                "index.html: 'http://[::1/' is not a valid URL",
                "index.html: 'https://example.org:x/' is not a valid URL",
            ],
        );
    }

    #[test]
    fn text_that_only_looks_like_a_link_is_not_read() {
        home_fails(
            r#"<pre>&lt;a href="gone/"&gt;</pre><!-- <a href="gone/"> -->
            <script>x = '<a href="gone/">'; y = '</b>'</script>
            <style>a::after { content: '<img src="gone.png">' }</style>"#,
            &[],
        );
    }
}

mod pages {
    use super::*;

    #[test]
    fn a_page_needs_a_navigation_entry() {
        let demo = Demo::new();
        demo.write(
            "stray/index.html",
            &page("x").replace("./index.md", "../index.md"),
        );
        demo.fails(&["stray/index.html: page is in no navigation entry (stray page)"]);
        // A heading link in the contents list does not make a page reachable.
        let toc = r##"<a class="md-nav__link" href="#a"><i id="a"></i></a>"##;
        demo.write(
            "stray/index.html",
            &page(toc).replace("./index.md", "../index.md"),
        );
        demo.fails(&["stray/index.html: page is in no navigation entry (stray page)"]);
        // An asset without the theme is no page, and neither is a file with another name.
        demo.write("stray/index.html", "<p>x</p>");
        demo.write(
            "stray/other.html",
            &page("x").replace("./index.md", "../index.md"),
        );
        demo.passes();
    }

    #[test]
    fn without_directory_addresses_every_file_is_a_page() {
        for lines in ["use_directory_urls = false", "plugins = [\"offline\"]"] {
            let demo = Demo::configured(&project(lines));
            demo.passes();
            demo.write("other.html", &page("x"));
            demo.fails(&["other.html: page is in no navigation entry (stray page)"]);
        }
        let off = "plugins = [{ offline = { enabled = false } }]";
        let demo = Demo::configured(&project(off));
        demo.write("other.html", &page("x")).passes();
    }

    #[test]
    fn the_home_page_must_be_a_content_page() {
        let message = "index.html is not a content page (no md-content block, or a redirect stub)";
        let sheet = r#"<link rel="stylesheet" href="assets/stylesheets/modern/main.css">"#;
        let demo = Demo::new();
        demo.write("index.html", sheet).fails(&[message]);
        let redirect = page("x").replace("<title>Demo<", "<title> Redirecting... <");
        demo.write("index.html", &redirect).fails(&[message]);
    }

    #[test]
    fn a_source_file_must_not_be_published() {
        let demo = Demo::new();
        demo.write("hooks/a.py", "")
            .write("hooks/__pycache__/a.pyc", "");
        demo.fails(
            &["hooks/__pycache__/a.pyc", "hooks/__pycache__", "hooks/a.py"]
                .map(|name| {
                    format!("{name}: source file published (add its directory to exclude_docs)")
                })
                .each_ref()
                .map(String::as_str),
        );
    }

    #[test]
    fn a_count_token_must_be_filled_in() {
        home_fails(
            "<!-- n:proyectos --><!--n:categorias--><!-- n:retirados --><!-- n:other --><!-- x -->",
            &[
                "<!-- n:proyectos -->",
                "<!-- n:retirados -->",
                "<!--n:categorias-->",
            ]
            .map(|token| {
                format!("index.html: build token {token} was not filled in (extension not loaded?)")
            })
            .each_ref()
            .map(String::as_str),
        );
    }

    #[test]
    fn a_raw_tag_must_not_hide_the_rest_of_the_page() {
        let hides = |tag: &str| {
            format!(
                "index.html: raw <{tag}> in the page body hides everything after it in a browser"
            )
        };
        for (article, tag) in [
            ("<title>x</title>", "title"),
            ("<title/>", "title"),
            ("<plaintext>", "plaintext"),
            ("<textarea>x", "textarea"),
            ("<textarea/>", "textarea"),
            ("<xmp>x", "xmp"),
            ("<noembed>x", "noembed"),
            ("<noframes>x", "noframes"),
            (
                "<svg><foreignObject><title>x</title></foreignObject></svg>",
                "title",
            ),
        ] {
            home_fails(article, &[&hides(tag)]);
        }
        home_fails(
            "<textarea>x</textarea><xmp>x</xmp><svg><title>x</title></svg><math><title>x</title></math>
            <svg><textarea/></svg><svg/><code>&lt;title&gt;</code>",
            &[],
        );
        // Only the article counts: the theme uses these tags itself.
        let demo = Demo::new();
        demo.write(
            "index.html",
            &page("x").replace("<nav>", "<nav><textarea>x"),
        )
        .passes();
    }

    #[test]
    fn a_list_item_must_not_be_left_as_text() {
        let left = |item: &str| {
            format!(
                "index.html: list item left as text, add a blank line before the list: '{item}'"
            )
        };
        home_fails(
            "<p>Text:\n- one\n  * two</p>",
            &[&left("one"), &left("two")],
        );
        // The text goes on after an entity, and the message stays short.
        let long = "a &amp; ".repeat(20);
        home_fails(
            &format!("<p>Text:\n- {long}</p>"),
            &[&left(&"a & ".repeat(10))],
        );
        home_fails(
            "<pre>a\n- one</pre><p>a\n-one</p><p>a - b</p><script>a\n- b</script><style>a\n* b</style>",
            &[],
        );
    }

    #[test]
    fn a_copy_button_needs_its_markdown_copy() {
        let message = "index.html: Copy as Markdown points at '{}', which is not a Markdown copy in the site (llmstxt sections?)";
        for target in [
            "gone.md",
            "guide/",
            "https://example.com/a.md",
            "/index.md",
            "../a.md",
        ] {
            let button = format!(r#"<button data-md-copy-url="{target}"></button>"#);
            home_fails(&button, &[&message.replace("{}", target)]);
        }
        home_fails(
            r#"<button data-md-copy-url="guide/index.md"></button>"#,
            &[],
        );
    }
}

mod config {
    use super::*;

    #[test]
    fn a_missing_or_broken_configuration_is_an_error() {
        let demo = Demo::new();
        let gone = demo.folder.path().join("gone.toml");
        let errors = check(&demo.root(), &gone).unwrap().errors;
        let shown = gone.display();
        let expected = format!(
            "{shown}: config file not found (run from the repository root, or pass its path)"
        );
        assert_eq!(errors, [expected].into());
        for (text, message) in [
            ("[project\n", ": not valid TOML: "),
            ("", ": no [project] table, so no config check can run"),
            (
                "[project]\n",
                ": no [project] table, so no config check can run",
            ),
            (
                "project = 1\n",
                ": no [project] table, so no config check can run",
            ),
        ] {
            let errors = Demo::configured(text).report().errors;
            assert_eq!(errors.len(), 1, "{errors:?}");
            let error = errors.first().unwrap();
            assert!(error.contains(message) && !error.contains('\n'), "{error}");
        }
    }

    #[test]
    fn the_prefix_comes_from_site_url_or_the_canonical_link() {
        let without = CONFIG.replace(
            "site_url = \"https://example.org/Demo/\"",
            "site_name = \"x\"",
        );
        let demo = Demo::configured(&without);
        demo.passes();
        let canonical = r#"<link rel="canonical" href="https://example.org/Demo/">"#;
        let named = canonical.replace("Demo/", "Demo/index.html");
        demo.write("index.html", &page("x").replace(canonical, &named))
            .passes();
        assert_eq!(demo.report().prefix, "/Demo/");
        demo.write("index.html", &page("x").replace(canonical, ""));
        let errors = demo.report().errors;
        let missing = "no site_url in zensical.toml and no canonical link in index.html: the \
                       root-absolute link check has no prefix to check against";
        assert!(errors.contains(missing), "{errors:?}");
    }

    #[test]
    fn the_site_address_must_be_absolute() {
        for (url, message) in [
            ("/Demo/", "site_url '/Demo/' is not an absolute http(s) URL"),
            (
                "ftp://example.org/Demo/",
                "site_url 'ftp://example.org/Demo/' is not an absolute http(s) URL",
            ),
            (
                "https://example.org:x/",
                "site_url 'https://example.org:x/' is not a valid URL",
            ),
        ] {
            let demo = Demo::configured(&CONFIG.replace("https://example.org/Demo/", url));
            let errors = demo.report().errors;
            assert!(errors.contains(message), "{errors:?}");
        }
    }

    #[test]
    fn a_plugin_must_be_known_in_every_form() {
        let unknown =
            "zensical.toml: plugin 'redirect' is unknown to Zensical and silently ignored";
        for lines in [
            "plugins = [\"search\", \"redirect\"]",
            "plugins = [{ redirect = {} }]",
            "plugins = { search = {}, redirect = {} }",
        ] {
            Demo::configured(&project(lines)).fails(&[unknown]);
        }
        let known =
            "plugins = [\"material/search\", \"social/cards\", { \"privacy/x\" = {} }, \"tags\"]";
        Demo::configured(&project(known)).passes();
        for (value, message) in [
            (
                "[1]",
                "plugins entry 1 is neither a name nor a one-entry table",
            ),
            (
                "[{}]",
                "plugins entry {} is neither a name nor a one-entry table",
            ),
            ("\"search\"", "plugins is a str, not a table or a list"),
            ("true", "plugins is a bool, not a table or a list"),
            ("7", "plugins is a int, not a table or a list"),
        ] {
            let demo = Demo::configured(&project(&format!("plugins = {value}")));
            demo.fails(&[&format!("zensical.toml: {message}")]);
        }
    }

    #[test]
    fn a_feature_must_be_known() {
        let features =
            |value: &str| Demo::configured(&CONFIG.replace("[\"navigation.top\"]", value));
        features("[\"search.suggest\"]").fails(&[
            "zensical.toml: feature 'search.suggest' is unknown to the Zensical UI and silently ignored",
        ]);
        features("\"navigation.top\"").fails(&[
            "zensical.toml: theme.features must be a list of strings, got 'navigation.top'",
        ]);
        features("[1]")
            .fails(&["zensical.toml: theme.features must be a list of strings, got [1]"]);
        features("[]").passes();
    }

    #[test]
    fn a_copy_button_is_on_every_page_when_its_feature_is() {
        let on = CONFIG.replace("navigation.top", "content.action.copy");
        let demo = Demo::configured(&on);
        let message = "content.action.copy is on but the page has no Copy as Markdown button";
        let button = page(r#"<button data-md-copy-url="index.md"></button>"#);
        demo.write("index.html", &button);
        demo.fails(&[&format!("guide/index.html: {message}")]);
        demo.write("guide/index.html", &button).passes();
    }

    #[test]
    fn the_theme_variant_must_be_known_and_loaded() {
        let variant = |name: &str| format!("{CONFIG}variant = \"{name}\"\n");
        Demo::configured(&variant("modren")).fails(&[
            "zensical.toml: theme.variant 'modren' is not modern or classic (Zensical falls back to classic silently)",
        ]);
        let plain = page("x").replace("stylesheets/modern", "stylesheets/classic");
        for (config, expected) in [
            (variant("classic"), &[][..]),
            (
                variant("modern"),
                &[
                    "index.html does not load the modern stylesheet although theme.variant is modern",
                ],
            ),
            (
                CONFIG.into(),
                &[
                    "index.html does not load the modern stylesheet although theme.variant is modern",
                ],
            ),
            (
                "[project]\nsite_url = \"https://example.org/Demo/\"\ntheme = \"x\"\n".into(),
                &[
                    "index.html does not load the modern stylesheet although theme.variant is modern",
                ],
            ),
        ] {
            let demo = Demo::configured(&config);
            demo.write("assets/stylesheets/classic/main.css", "");
            demo.write("index.html", &plain).fails(expected);
        }
    }

    #[test]
    fn a_redirect_needs_its_stub() {
        let redirects = |maps: &str| {
            project(&format!(
                "plugins = [{{ \"material/redirects\" = {{ redirect_maps = {maps} }} }}]"
            ))
        };
        let maps =
            r#"{ "old.md" = "guide.md", "a/README.md" = "guide.md", "/b/index.md" = "guide.md" }"#;
        let demo = Demo::configured(&redirects(maps));
        demo.fails(&[
            "redirect_maps '/b/index.md': no redirect stub at b/index.html",
            "redirect_maps 'a/README.md': no redirect stub at a/index.html",
            "redirect_maps 'old.md': no redirect stub at old/index.html",
        ]);
        for name in ["old", "a", "b"] {
            demo.write(&format!("{name}/index.html"), &stub("../guide/"));
        }
        demo.passes();
        // A file that is there but does not redirect is no stub.
        demo.write("old/index.html", "<p>x</p>");
        demo.fails(&["redirect_maps 'old.md': no redirect stub at old/index.html"]);

        Demo::configured(&redirects("[\"old.md\"]"))
            .fails(&["zensical.toml: redirects redirect_maps must be a table, got ['old.md']"]);
        let off = redirects(maps).replace("redirect_maps", "enabled = false, redirect_maps");
        Demo::configured(&off).passes();
        let files = redirects(r#"{ "old.md" = "guide.md" }"#);
        let demo =
            Demo::configured(&files.replace("[project]", "[project]\nuse_directory_urls = false"));
        demo.fails(&["redirect_maps 'old.md': no redirect stub at old.html"]);
        demo.write("old.html", &stub("guide/")).passes();
    }

    #[test]
    fn the_llmstxt_plugin_must_write_its_file() {
        let demo = Demo::configured(&project("plugins = [\"llmstxt\"]"));
        demo.fails(&["llmstxt plugin is configured but site/llms.txt was not written"]);
        demo.write("llms.txt", "").passes();
    }
}

/// A link of the file system must not bring a file from outside the site into the check.
#[cfg(unix)]
mod escapes {
    use std::os::unix::fs::symlink;

    use super::*;

    impl Demo {
        /// Write a file beside the site and put a link to it at `name`. Returns its path.
        fn link_out(&self, name: &str, text: &str) -> String {
            let outside = resolved(self.folder.path()).join("outside");
            fs::write(&outside, text).unwrap();
            let link = self.root().join(name);
            fs::create_dir_all(link.parent().unwrap()).unwrap();
            let _ = fs::remove_file(&link);
            symlink(&outside, link).unwrap();
            format!("leaves the built site (resolves to {})", outside.display())
        }

        fn link(&self, target: &str, name: &str) -> &Self {
            symlink(target, self.root().join(name)).unwrap();
            self
        }
    }

    #[test]
    fn a_page_from_outside_is_not_read() {
        let demo = Demo::new();
        // Its own problem would show if it were read.
        let leaves = demo.link_out("other.html", &page("<title>x"));
        demo.fails(&[&format!("other.html {leaves}")]);
    }

    #[test]
    fn a_page_link_that_leads_nowhere_is_refused() {
        let demo = Demo::new();
        demo.link("gone", "dangling.html")
            .link("loop.html", "loop.html")
            .link("guide", "folder.html");
        demo.fails(&[
            "dangling.html -> missing dangling.html",
            "folder.html -> missing guide",
            "loop.html -> missing loop.html",
        ]);
    }

    #[test]
    fn a_link_to_a_page_of_the_site_is_read() {
        let demo = Demo::home(r#"<a href="same.html">x</a>"#);
        demo.link("guide/index.html", "same.html").passes();
        // A browser resolves its links from its own address, not from the file behind it.
        fs::create_dir(demo.root().join("sub")).unwrap();
        demo.link("../guide/index.html", "sub/same.html")
            .fails(&["sub/same.html: ./index.md -> missing sub/index.md"]);
    }

    #[test]
    fn the_home_page_from_outside_stops_the_check() {
        let demo = Demo::new();
        demo.report(); // Writes the configuration.
        let leaves = demo.link_out("index.html", &page("x"));
        let config = demo.folder.path().join("zensical.toml");
        let error = main(&demo.root(), &config).unwrap_err().to_string();
        assert_eq!(error, format!("index.html {leaves}"));
    }

    #[test]
    fn a_redirect_stub_from_outside_is_refused() {
        let redirects = |source: &str| {
            project(&format!(
                "plugins = [{{ redirects = {{ redirect_maps = {{ \"{source}\" = \"guide.md\" }} }} }}]"
            ))
        };
        let demo = Demo::configured(&redirects("old.md"));
        let leaves = demo.link_out("old/index.html", &stub("../guide/"));
        demo.fails(&[
            &format!("old/index.html {leaves}"),
            "redirect_maps 'old.md': no redirect stub at old/index.html",
        ]);
        // No link is needed to leave the site.
        let demo = Demo::configured(&redirects("../old.md"));
        fs::create_dir(demo.folder.path().join("old")).unwrap();
        fs::write(demo.folder.path().join("old/index.html"), stub("x")).unwrap();
        demo.fails(&["redirect_maps '../old.md': no redirect stub at ../old/index.html"]);
    }

    #[test]
    fn an_llms_txt_from_outside_is_refused() {
        let demo = Demo::configured(&project("plugins = [\"llmstxt\"]"));
        let leaves = demo.link_out("llms.txt", "");
        demo.fails(&[&format!("llms.txt {leaves}")]);
        fs::remove_file(demo.folder.path().join("outside")).unwrap();
        demo.fails(&["llmstxt plugin is configured but site/llms.txt was not written"]);
    }

    #[test]
    fn a_linked_file_and_a_markdown_copy_from_outside_are_refused() {
        let demo = Demo::home(r#"<img src="a.png"><a data-md-copy-url="copy.md">x</a>"#);
        let leaves = demo.link_out("a.png", "");
        demo.link_out("copy.md", "");
        demo.fails(&[
            "index.html: Copy as Markdown points at 'copy.md', which is not a Markdown copy in the site (llmstxt sections?)",
            &format!("index.html: a.png {leaves}"),
        ]);
    }

    #[test]
    fn a_link_to_something_else_than_a_file_is_refused() {
        let demo = Demo::home(r#"<img src="socket"><a href="folder/">x</a>"#);
        let _socket = std::os::unix::net::UnixListener::bind(demo.root().join("socket")).unwrap();
        fs::create_dir_all(demo.root().join("folder/index.html")).unwrap();
        demo.fails(&[
            "index.html: folder/ -> missing folder/index.html",
            "index.html: socket -> missing socket",
        ]);
    }
}
