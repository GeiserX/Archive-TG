use crate::env::csv;

/// Case-insensitive globs over chat titles: `*` is any run of characters and
/// `?` is exactly one. Matching takes at most title length times pattern
/// length steps, so no pattern can stall a run.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct TitlePatterns(Vec<Vec<char>>);

/// Titles are private, so only the count is ever printed.
impl std::fmt::Debug for TitlePatterns {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "TitlePatterns({})", self.0.len())
    }
}

impl TitlePatterns {
    /// Commas and line breaks separate patterns. Spaces inside one are kept.
    pub fn parse(raw: &str) -> Self {
        Self(raw.lines().flat_map(csv).map(fold).collect())
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// A chat without a title matches nothing, not even `*`.
    pub fn matches(&self, title: Option<&str>) -> bool {
        let Some(title) = title.map(str::trim).filter(|t| !t.is_empty()) else {
            return false;
        };
        if self.is_empty() {
            return false;
        }
        let title = fold(title);
        self.0.iter().any(|pattern| glob(pattern, &title))
    }
}

/// One character in, one out, so `?` always stands for one title character.
fn fold(text: &str) -> Vec<char> {
    text.chars().map(fold_char).collect()
}

/// Two characters get the same answer exactly when Unicode's simple case
/// folding (the C and S lines of `CaseFolding.txt`) makes them equal. The way
/// through the upper case joins the letters with several small forms, such as
/// `s` and `ſ`, or `σ` and `ς`. A mapping to more than one character is no
/// simple folding, so `ß` is not `ss`.
fn fold_char(c: char) -> char {
    fn simple(c: char, mut mapped: impl ExactSizeIterator<Item = char>) -> char {
        match (mapped.len(), mapped.next()) {
            (1, Some(one)) => one,
            _ => c,
        }
    }
    match c {
        // `I` and `i` are the same letter. The dotless small one, and the
        // dotted capital `İ`, each match only themselves: which `i` they
        // belong to depends on the language.
        '\u{131}' => c,
        // Pairs whose upper case forms have more than one character.
        '\u{1fd3}' => '\u{390}',
        '\u{1fe3}' => '\u{3b0}',
        '\u{fb05}' => '\u{fb06}',
        '\u{1df95}' => 'ß',
        _ => {
            let upper = simple(c, c.to_uppercase());
            simple(upper, upper.to_lowercase())
        }
    }
}

/// Only the latest `*` can need to grow, so one saved position is enough.
fn glob(pattern: &[char], title: &[char]) -> bool {
    let (mut p, mut t) = (0, 0);
    let mut star = None;
    while t < title.len() {
        match pattern.get(p) {
            Some('*') => {
                star = Some((p, t));
                p += 1;
            }
            Some(&c) if c == '?' || c == title[t] => {
                p += 1;
                t += 1;
            }
            _ => match &mut star {
                Some((at, taken)) => {
                    *taken += 1;
                    (p, t) = (*at + 1, *taken);
                }
                None => return false,
            },
        }
    }
    pattern[p..].iter().all(|&c| c == '*')
}

/// The name title patterns are matched against: the title of a group or
/// channel, or the first and last name of a user or bot.
pub fn chat_match_name(
    title: Option<&str>,
    first_name: Option<&str>,
    last_name: Option<&str>,
) -> Option<String> {
    let clean = |s: Option<&str>| {
        s.map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    };
    clean(title).or_else(|| {
        let names: Vec<_> = [first_name, last_name]
            .into_iter()
            .filter_map(clean)
            .collect();
        (!names.is_empty()).then(|| names.join(" "))
    })
}

/// [chat_match_name] of a chat as the archive stores it. A person is known by
/// name, as on Telegram: an imported Saved Messages chat has a title too.
pub fn stored_match_name(
    kind: &str,
    title: Option<&str>,
    first_name: Option<&str>,
    last_name: Option<&str>,
) -> Option<String> {
    let person = matches!(kind, "private" | "bot");
    chat_match_name(title.filter(|_| !person), first_name, last_name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(pattern: &str, title: &str) -> bool {
        TitlePatterns::parse(pattern).matches(Some(title))
    }

    #[test]
    fn stars_match_any_run_at_any_position() {
        for (pattern, title, expected) in [
            ("Gallery-DL*", "Gallery-DL uploads", true),
            ("Gallery-DL*", "Gallery-DL", true),
            ("Gallery-DL*", "My Gallery-DL", false),
            ("*archive", "Old Archive", true),
            ("*archive", "Archives", false),
            ("*gifs input*", "Cat GIFs input 2", true),
            ("*gifs input*", "Cat gifsinput", false),
            ("a*c", "abbbc", true),
            ("a*c", "abbbcd", false),
            ("*a*b*c*", "xxaxxbxxcxx", true),
            ("*a*b*c*", "xxaxxcxxbxx", false),
            ("*ab", "aab", true),
            ("*aab*", "aaab", true),
            ("***", "x", true),
            ("exact name", "Exact Name", true),
            ("exact name", "Exact Names", false),
        ] {
            assert_eq!(hit(pattern, title), expected, "{pattern} / {title}");
        }
    }

    #[test]
    fn a_question_mark_is_exactly_one_character() {
        for (pattern, title, expected) in [
            ("room ?", "Room 1", true),
            ("room ?", "Room", false),
            ("room ?", "Room 12", false),
            ("room ??", "Room 12", true),
            ("?", "\u{1f600}", true),
            ("?", "\u{130}", true),
            ("?", "\u{1e9e}", true),
            ("?", "\u{fb03}", true),
            ("??", "\u{1f600}", false),
            ("*?", "x", true),
            ("?*?", "x", false),
        ] {
            assert_eq!(hit(pattern, title), expected, "{pattern} / {title}");
        }
    }

    #[test]
    fn case_is_ignored_beyond_ascii() {
        for (pattern, title) in [
            ("*ESPAÑA*", "Viajes por España 2024"),
            ("новости*", "НОВОСТИ дня"),
            ("ΟΔΟΣ", "οδος"),
            ("οδός*", "ΟΔΌΣ ένα"),
            ("STRAẞE", "straße"),
        ] {
            assert!(hit(pattern, title), "{pattern} / {title}");
        }
        assert!(!hit("espana", "España"), "accents are significant");
        assert!(!hit("a.c", "abc"), "a dot is a dot");
        assert!(hit("[x]*", "[X] files"), "brackets are literal");
    }

    #[test]
    fn every_simple_case_variant_is_the_same_character() {
        let mut wrong = Vec::new();
        for (a, b) in [
            // One letter with more than two forms.
            ('\u{17f}', 'S'),
            ('\u{212a}', 'k'),
            ('\u{212b}', 'å'),
            ('\u{b5}', 'Μ'),
            ('ς', 'Σ'),
            ('\u{3d0}', 'β'),
            ('\u{3d1}', 'θ'),
            ('\u{3f4}', 'ϑ'),
            ('\u{3d5}', 'φ'),
            ('\u{3d6}', 'π'),
            ('\u{3f0}', 'κ'),
            ('\u{3f1}', 'ρ'),
            ('\u{3f5}', 'ε'),
            ('\u{345}', 'ι'),
            ('\u{1fbe}', 'Ι'),
            ('\u{2126}', 'ω'),
            ('\u{1e9b}', 'Ṡ'),
            ('\u{1c5}', 'Ǆ'),
            ('\u{1c80}', 'В'),
            // Pairs with no one-character upper case form in common.
            ('ẞ', 'ß'),
            ('\u{1df95}', 'ẞ'),
            ('\u{1fbc}', '\u{1fb3}'),
            ('\u{1fd3}', '\u{390}'),
            ('\u{1fe3}', '\u{3b0}'),
            ('\u{fb05}', '\u{fb06}'),
            // Georgian and Cherokee.
            ('\u{1c90}', '\u{10d0}'),
            ('\u{13a0}', '\u{ab70}'),
            ('\u{13f0}', '\u{13f8}'),
        ] {
            let (a, b) = (a.to_string(), b.to_string());
            if !hit(&a, &b) || !hit(&b, &a) {
                wrong.push((a, b));
            }
        }
        assert!(wrong.is_empty(), "{wrong:?}");
    }

    /// Unicode gives the dotted capital and the dotless small I no simple
    /// folding, because their other form depends on the language.
    #[test]
    fn dotted_and_dotless_i_are_letters_of_their_own() {
        for (pattern, title, expected) in [
            ("i", "I", true),
            ("\u{130}", "\u{130}", true),
            ("\u{131}", "\u{131}", true),
            ("i", "\u{130}", false),
            ("i", "\u{131}", false),
            ("\u{130}", "\u{131}", false),
            ("?stanbul", "\u{130}stanbul", true),
        ] {
            assert_eq!(hit(pattern, title), expected, "{pattern} / {title}");
            if pattern.chars().count() == 1 {
                assert_eq!(hit(title, pattern), expected, "{title} / {pattern}");
            }
        }
    }

    #[test]
    fn empty_patterns_and_unnamed_chats_match_nothing() {
        for raw in ["", " ", ",,", " , \n\r\n ,"] {
            let none = TitlePatterns::parse(raw);
            assert!(none.is_empty(), "{raw:?}");
            assert!(!none.matches(Some("anything")) && !none.matches(None));
        }
        let all = TitlePatterns::parse("*");
        assert!(all.matches(Some("x")));
        assert!(!all.matches(None) && !all.matches(Some("")) && !all.matches(Some("  ")));
    }

    #[test]
    fn commas_and_line_breaks_separate_and_inner_spaces_stay() {
        for raw in [
            "Gallery-DL*, *gifs input* ,",
            "Gallery-DL*\n*gifs input*\n",
            "Gallery-DL*\r\n\r\n  *gifs input*",
        ] {
            let patterns = TitlePatterns::parse(raw);
            assert_eq!(patterns.len(), 2, "{raw:?}");
            assert!(patterns.matches(Some("gallery-dl 1")));
            assert!(patterns.matches(Some("my GIFs input")));
            assert!(!patterns.matches(Some("my GIFs  input")));
        }
    }

    #[test]
    fn a_hostile_pattern_finishes_at_once() {
        let title = "a".repeat(20_000);
        let started = std::time::Instant::now();
        assert!(!hit("*a*a*a*a*a*a*a*a*b", &title));
        assert!(!hit(&format!("{}b", "*a?".repeat(40)), &title));
        assert!(hit(&"*a".repeat(40), &title));
        assert!(started.elapsed() < std::time::Duration::from_secs(5));
    }

    #[test]
    fn debug_output_holds_no_title() {
        assert_eq!(
            format!("{:?}", TitlePatterns::parse("secret*,other")),
            "TitlePatterns(2)"
        );
    }

    #[test]
    fn the_match_name_prefers_the_title() {
        for (title, first, last, expected) in [
            (Some(" Group "), Some("Ann"), None, Some("Group")),
            (Some("  "), Some(" Ann "), Some(" Lee "), Some("Ann Lee")),
            (None, Some("Ann"), Some(""), Some("Ann")),
            (None, None, Some("Lee"), Some("Lee")),
            (None, Some(" "), None, None),
            (None, None, None, None),
        ] {
            assert_eq!(chat_match_name(title, first, last).as_deref(), expected);
        }
    }
}
