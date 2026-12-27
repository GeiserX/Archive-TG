use std::collections::BTreeMap;
use std::sync::{LazyLock, OnceLock};
use std::{env, fs, io};

use regex::{Captures, Regex};

use crate::{ConfigError, Ids, Result};

#[derive(Clone, Default)]
pub(crate) struct Env(pub BTreeMap<String, String>);

static FILE: OnceLock<Result<(Env, Vec<&'static str>)>> = OnceLock::new();

/// Process overrides take priority over startup defaults. No process-wide
/// mutation is required when starting the async runtime or loading routes.
pub fn var_os(key: &str) -> Option<std::ffi::OsString> {
    if let Some(loaded) = crate::v10::startup() {
        return loaded.get(key).map(Into::into);
    }
    env::var_os(key).or_else(|| {
        let (file, _) = FILE.get()?.as_ref().ok()?;
        file.get(key).map(Into::into)
    })
}

/// The value of the first of `keys` that is set, such as both spellings of a
/// proxy variable. A set but empty value means none and hides the later
/// keys, as in Python's urllib. Every process value wins over every `.env`
/// value, so a file's other spelling never replaces an explicit process setting.
pub fn first_var(keys: &[&str]) -> Option<String> {
    let set = |v: String| (!v.is_empty()).then_some(v);
    if let Some(loaded) = crate::v10::startup() {
        return keys
            .iter()
            .find_map(|k| loaded.get(k))
            .cloned()
            .and_then(set);
    }
    // As in the snapshot: any process spelling, even empty, hides the file's.
    if let Some(value) = keys.iter().find_map(env::var_os) {
        return value.into_string().ok().and_then(set);
    }
    let (file, _) = FILE.get()?.as_ref().ok()?;
    keys.iter()
        .find_map(|k| file.get(k))
        .map(str::to_owned)
        .and_then(set)
}

pub fn var(key: &str) -> std::result::Result<String, env::VarError> {
    let mut value = var_os(key)
        .ok_or(env::VarError::NotPresent)?
        .into_string()
        .map_err(env::VarError::NotUnicode)?;
    if crate::v10::startup().is_none() {
        // The standalone viewer has no installed snapshot. Leave malformed
        // inputs intact for validation, especially a restrictive chat list.
        let _ = normalize_number(key, &mut value);
    }
    Ok(value)
}

/// String consumers use Rust's decimal syntax. Normalize only settings
/// they parse again, preserving the order and duplicates in the chat list.
pub(crate) fn normalize_number(key: &str, value: &mut String) -> Result<()> {
    match key {
        "DISPLAY_CHAT_IDS" => {
            if let Ok(ids) = csv(value)
                .map(|id| integer(key, id).map(|n| n.to_string()))
                .collect::<Result<Vec<_>>>()
            {
                *value = ids.join(",");
            }
        }
        "VIEWER_PORT"
        | "POSTGRES_PORT"
        | "AUTH_SESSION_DAYS"
        | "MAX_WS_CONNECTIONS"
        | "MAX_WS_SUBSCRIPTIONS_PER_CONNECTION"
        | "STATS_CALCULATION_HOUR"
        | "MEDIA_MAX_DOWNLOAD_ATTEMPTS"
        | "HEARTBEAT_MAX_AGE_SECONDS"
        | "MAX_FLOOD_RETRIES"
        | "MAX_FLOOD_WAIT_SECONDS"
        | "FLOOD_WAIT_LOG_THRESHOLD"
        | "MEDIA_REFRESH_MAX_ATTEMPTS"
        | "MEDIA_REFRESH_TIMEOUT_SECONDS"
        | "DATABASE_TIMEOUT"
        | "BACKOFF_MIN_SECONDS"
        | "BACKOFF_MAX_SECONDS" => {
            match number(value.trim()) {
                Some(number) => *value = number,
                None if key == "POSTGRES_PORT" => {} // Only checked when selected.
                None => {
                    return Err(ConfigError::invalid(
                        key,
                        "use underscores only between digits",
                    ));
                }
            }
        }
        _ => {}
    }
    Ok(())
}

impl Env {
    pub fn process() -> Result<(Self, Vec<&'static str>)> {
        if let Some(loaded) = crate::v10::startup() {
            return Ok((Self(loaded.report.values.clone()), vec![]));
        }
        // Rust processes can already be multithreaded when configuration is
        // requested. Keep dotenv defaults local instead of mutating environ.
        let process = Self(
            env::vars_os()
                .filter_map(|(key, value)| {
                    Some((
                        key.into_string().ok()?,
                        value.to_string_lossy().into_owned(),
                    ))
                })
                .collect(),
        );
        let (mut merged, warnings) = FILE.get_or_init(|| process.discover()).clone()?;
        merged.0.extend(process.0);
        Ok((merged, warnings))
    }

    fn discover(&self) -> Result<(Self, Vec<&'static str>)> {
        if !dotenv_disabled(self.raw("PYTHON_DOTENV_DISABLED")) {
            // In source and packaged installs, start beside the configuration
            // module even when the caller has another working directory.
            let exe = env::current_exe()?;
            let start = module_dir(&exe).unwrap_or(env::current_dir()?);
            for dir in start.ancestors() {
                let path = dir.join(".env");
                match fs::metadata(&path) {
                    Ok(m) if m.is_file() => return Ok(self.dotenv(&fs::read_to_string(path)?)),
                    Ok(_) => continue,
                    Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                    Err(e) => return Err(e.into()),
                }
            }
        }
        Ok((Self::default(), vec![]))
    }

    pub(crate) fn dotenv(&self, input: &str) -> (Self, Vec<&'static str>) {
        static KEY: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"^(?:export[^\S\n]+)?(?:'([^']+)'|([^'=#\s][^=#\s]*))[^\S\n]*").unwrap()
        });
        static VAR: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"\$\{([^}:]*)(?::-([^}]*))?\}").unwrap());
        let mut file = Self::default();
        let mut bare = std::collections::BTreeSet::new();
        let mut warnings = vec![];
        let text = input
            .trim_start_matches('\u{feff}')
            .replace("\r\n", "\n")
            .replace('\r', "\n");
        let mut rest = text.trim_start();
        while !rest.is_empty() {
            let line = rest;
            rest = line
                .split_once('\n')
                .map_or("", |(_, tail)| tail.trim_start());
            if line.starts_with('#') {
                continue;
            }
            let Some(key) = KEY.captures(line) else {
                warnings.push("Ignored malformed .env entry");
                continue;
            };
            let name = key.get(1).or_else(|| key.get(2)).unwrap().as_str();
            let tail = &line[key[0].len()..];
            let Some(rhs) = tail.strip_prefix('=') else {
                if tail.starts_with(['\n', '#']) || tail.is_empty() {
                    bare.insert(name);
                    file.0.insert(name.into(), String::new());
                } else {
                    warnings.push("Ignored malformed .env entry");
                }
                continue;
            };
            let Some((value, next)) = dotenv_value(rhs) else {
                warnings.push("Ignored malformed .env entry");
                continue;
            };
            rest = next.trim_start();
            let value = VAR.replace_all(&value, |m: &Captures<'_>| {
                self.0
                    .get(&m[1])
                    .or_else(|| file.0.get(&m[1]))
                    .cloned()
                    .unwrap_or_else(|| m.get(2).map_or("", |v| v.as_str()).to_owned())
            });
            bare.remove(name);
            if !self.0.contains_key(name) {
                file.0.insert(name.to_owned(), value.into_owned());
            }
        }
        for name in bare {
            file.0.remove(name);
        }
        (file, warnings)
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.0.get(key).map(String::as_str)
    }
    pub fn raw(&self, key: &str) -> &str {
        self.get(key).unwrap_or_default()
    }
    pub fn trimmed(&self, key: &str) -> &str {
        self.raw(key).trim()
    }
    pub fn flag(&self, key: &str, default: bool) -> Result<bool> {
        boolean(key, self.raw(key), default)
    }
    pub fn int(&self, key: &str, default: i64) -> Result<i64> {
        match self.trimmed(key) {
            "" => Ok(default),
            value => integer(key, value),
        }
    }
    pub fn float(&self, key: &str, default: f64) -> Result<f64> {
        let raw = self.trimmed(key);
        if raw.is_empty() {
            return Ok(default);
        }
        let value = number(raw)
            .and_then(|s| s.parse::<f64>().ok())
            .ok_or_else(|| ConfigError::invalid(key, "expected a number"))?;
        if !value.is_finite() {
            return Err(ConfigError::invalid(key, "expected a finite number"));
        }
        Ok(value)
    }
    pub fn ids(&self, key: &str) -> Result<Ids> {
        ids(key, self.raw(key))
    }
}

fn dotenv_value(rhs: &str) -> Option<(String, &str)> {
    let trimmed = rhs.trim_start_matches([' ', '\t']);
    let Some(quote @ ('\'' | '"')) = trimmed.chars().next() else {
        let (line, rest) = rhs.split_once('\n').unwrap_or((rhs, ""));
        let end = line
            .match_indices('#')
            .find(|(i, _)| line[..*i].ends_with(char::is_whitespace))
            .map_or(line.len(), |(i, _)| i);
        return Some((line[..end].trim().to_owned(), rest));
    };
    let mut chars = trimmed[1..].chars();
    let mut out = String::new();
    while let Some(ch) = chars.next() {
        if ch == quote {
            let (comment, rest) = chars
                .as_str()
                .split_once('\n')
                .unwrap_or((chars.as_str(), ""));
            return (comment.trim().is_empty() || comment.trim_start().starts_with('#'))
                .then_some((out, rest));
        }
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        let escaped = chars.next()?;
        let decoded = match (quote, escaped) {
            (_, '\\' | '\'') | ('"', '"') => escaped,
            ('"', 'a') => '\x07',
            ('"', 'b') => '\x08',
            ('"', 'f') => '\x0c',
            ('"', 'n') => '\n',
            ('"', 'r') => '\r',
            ('"', 't') => '\t',
            ('"', 'v') => '\x0b',
            _ => {
                out.push('\\');
                escaped
            }
        };
        out.push(decoded);
    }
    None
}

/// Parse a boolean setting, using the default for an empty value.
pub fn boolean(key: &str, raw: &str, default: bool) -> Result<bool> {
    if raw.is_empty() {
        return Ok(default);
    }
    match raw.trim().to_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Ok(true),
        "0" | "false" | "no" | "off" => Ok(false),
        _ => Err(ConfigError::invalid(key, "expected a boolean")),
    }
}

pub(crate) fn number(raw: &str) -> Option<String> {
    let raw: String = raw.chars().map(crate::decimal::ascii).collect();
    let bytes = raw.as_bytes();
    for (i, _) in raw.match_indices('_') {
        if i == 0
            || !bytes[i - 1].is_ascii_digit()
            || !bytes.get(i + 1).is_some_and(u8::is_ascii_digit)
        {
            return None;
        }
    }
    Some(raw.replace('_', ""))
}

/// A placeholder left in an API ID is a common first mistake.
pub(crate) fn not_a_number(key: &str) -> &'static str {
    if key.ends_with("_API_ID") {
        "expected the numeric API ID from https://my.telegram.org/apps"
    } else {
        "expected an integer"
    }
}

/// Parse a decimal setting, allowing single underscores between digits.
pub fn integer(key: &str, raw: &str) -> Result<i64> {
    number(raw.trim())
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| ConfigError::invalid(key, not_a_number(key)))
}

pub(crate) fn csv(raw: &str) -> impl Iterator<Item = &str> {
    raw.split(',').map(str::trim).filter(|s| !s.is_empty())
}

pub(crate) fn ids(key: &str, raw: &str) -> Result<Ids> {
    csv(raw).map(|v| integer(key, v)).collect()
}

fn module_dir(exe: &std::path::Path) -> Option<std::path::PathBuf> {
    exe.parent()?
        .ancestors()
        .map(|dir| dir.join("telegram_archive"))
        .find(|dir| dir.join("config.py").is_file())
}

#[test]
fn module_location_and_bare_keys() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("telegram_archive");
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("config.py"), "").unwrap();
    assert_eq!(module_dir(&temp.path().join("bin/backup")), Some(dir));
    let (env, _) = Env::default().dotenv(
        "ROOT
FIRST=${ROOT:-fallback}
ROOT=ok
SECOND=${ROOT}
ROOT
",
    );
    assert_eq!(env.get("FIRST"), Some(""));
    assert_eq!(env.get("SECOND"), Some("ok"));
    assert_eq!(env.get("ROOT"), None);
}

pub fn dotenv_disabled(value: &str) -> bool {
    matches!(
        value.to_lowercase().as_str(),
        "1" | "true" | "t" | "yes" | "y"
    )
}

#[test]
fn standalone_viewer_reads_normalized_numbers_without_an_installed_snapshot() {
    const NAME: &str =
        "env::standalone_viewer_reads_normalized_numbers_without_an_installed_snapshot";
    if std::env::var_os("TA_TEST_STANDALONE_NUMBERS").is_some() {
        assert_eq!(var("DISPLAY_CHAT_IDS").unwrap(), "-1000,2000");
        assert_eq!(var("MAX_WS_CONNECTIONS").unwrap(), "1000");
        assert_eq!(var("STATS_CALCULATION_HOUR").unwrap(), "10");
        assert_eq!(var("VIEWER_USERNAME").unwrap(), "1_000");
        return;
    }
    let result = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", NAME])
        .env("TA_TEST_STANDALONE_NUMBERS", "1")
        .env("DISPLAY_CHAT_IDS", "-1_000,2_000")
        .env("MAX_WS_CONNECTIONS", "1_000")
        .env("STATS_CALCULATION_HOUR", "1_0")
        .env("VIEWER_USERNAME", "1_000")
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stdout)
    );
    assert!(String::from_utf8_lossy(&result.stdout).contains("1 passed"));
}
