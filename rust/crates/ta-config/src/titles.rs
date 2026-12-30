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
    text.chars()
        .map(|c| match c.to_lowercase().next().unwrap_or(c) {
            // The Greek capital sigma has two lowercase forms.
            '\u{3c2}' => '\u{3c3}',
            lower => lower,
        })
        .collect()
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
            ("istanbul", "\u{130}stanbul"),
            ("STRAẞE", "straße"),
        ] {
            assert!(hit(pattern, title), "{pattern} / {title}");
        }
        assert!(!hit("espana", "España"), "accents are significant");
        assert!(!hit("a.c", "abc"), "a dot is a dot");
        assert!(hit("[x]*", "[X] files"), "brackets are literal");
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
