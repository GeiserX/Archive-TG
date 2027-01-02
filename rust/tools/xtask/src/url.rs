// SPDX-License-Identifier: GPL-3.0-or-later
//! The parts of a link as written in a page, split without changing them.

use std::net::Ipv6Addr;

/// A port that is no number makes the whole link invalid where the port matters.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct BadPort;

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Url {
    pub scheme: String,
    /// `None` without a `//host` part.
    pub authority: Option<String>,
    pub host: String,
    pub port: Result<Option<u16>, BadPort>,
    pub path: String,
    pub fragment: String,
}

fn split(text: &str, at: char) -> (&str, &str) {
    text.split_once(at).unwrap_or((text, ""))
}

/// Split a link, or `None` when its host is not valid.
pub fn parse(text: &str) -> Option<Url> {
    let text = text.trim_matches(|c: char| c <= ' ');
    let text = text.replace(['\t', '\r', '\n'], "");
    let mut rest = text.as_str();
    let mut scheme = String::new();
    if let Some((start, after)) = text.split_once(':')
        && start.starts_with(|c: char| c.is_ascii_alphabetic())
        && start
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
    {
        scheme = start.to_ascii_lowercase();
        rest = after;
    }
    let mut authority = None;
    if let Some(after) = rest.strip_prefix("//") {
        let end = after.find(['/', '?', '#']).unwrap_or(after.len());
        authority = Some(after[..end].to_owned()).filter(|name| !name.is_empty());
        rest = &after[end..];
    }
    let (host, port) = address(authority.as_deref().unwrap_or_default())?;
    let (rest, fragment) = split(rest, '#');
    let (path, _query) = split(rest, '?');
    // Parameters after the last part of the path are not part of it.
    let last = path.rfind('/').unwrap_or(0);
    let end = path[last..].find(';').map_or(path.len(), |at| last + at);
    Some(Url {
        scheme,
        authority,
        host,
        port,
        path: path[..end].to_owned(),
        fragment: fragment.to_owned(),
    })
}

/// The host in lower case and the port of `user:password@host:port`.
fn address(authority: &str) -> Option<(String, Result<Option<u16>, BadPort>)> {
    let name = authority.rsplit('@').next().unwrap_or_default();
    let (host, port) = match name.split_once('[') {
        Some((_, rest)) => {
            let (host, port) = rest.split_once(']')?;
            host.parse::<Ipv6Addr>().ok()?;
            (host, port.strip_prefix(':').unwrap_or(port))
        }
        None if name.contains(']') => return None,
        None => split(name, ':'),
    };
    let port = match port {
        "" => Ok(None),
        port if port.bytes().all(|b| b.is_ascii_digit()) => {
            port.parse().map(Some).map_err(|_| BadPort)
        }
        _ => Err(BadPort),
    };
    Some((host.to_lowercase(), port))
}

/// `text` with its %XX parts decoded.
pub fn unquote(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let hex = bytes.get(at + 1..at + 3).filter(|_| bytes[at] == b'%');
        let digits = hex.filter(|hex| hex.iter().all(u8::is_ascii_hexdigit));
        let digits = digits.and_then(|hex| std::str::from_utf8(hex).ok());
        match digits.and_then(|hex| u8::from_str_radix(hex, 16).ok()) {
            Some(byte) => {
                out.push(byte);
                at += 3;
            }
            None => {
                out.push(bytes[at]);
                at += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_splits_into_its_parts() {
        let url = parse(" HTTPS://User@Example.org:8080/a/b;p=1?q#f#g ").unwrap();
        assert_eq!(
            (url.scheme.as_str(), url.host.as_str()),
            ("https", "example.org")
        );
        assert_eq!((url.port, url.path.as_str()), (Ok(Some(8080)), "/a/b"));
        assert_eq!(url.fragment, "f#g");
        for (link, scheme, path) in [
            ("mailto:a@example.org", "mailto", "a@example.org"),
            ("a/b:c", "", "a/b:c"),
            ("1x:y", "", "1x:y"),
            ("//example.org", "", ""),
            ("a;b/c;d", "", "a;b/c"),
        ] {
            let url = parse(link).unwrap();
            assert_eq!(
                (url.scheme.as_str(), url.path.as_str()),
                (scheme, path),
                "{link}"
            );
        }
    }

    #[test]
    fn a_bad_host_or_port_is_found() {
        for link in ["http://[::1/x", "http://::1]/x", "http://[no]/x"] {
            assert_eq!(parse(link), None, "{link}");
        }
        assert_eq!(parse("http://[::1]:80/x").unwrap().port, Ok(Some(80)));
        assert_eq!(parse("http://a:/x").unwrap().port, Ok(None));
        for link in ["http://a:b/x", "http://a:65536/x", "http://a:-1/x"] {
            assert_eq!(parse(link).unwrap().port, Err(BadPort), "{link}");
        }
    }

    #[test]
    fn percent_signs_are_decoded_once() {
        assert_eq!(unquote("a%20b%C3%A9%2525%zz%"), "a bé%25%zz%");
        assert_eq!(unquote("%00%ff"), "\0\u{fffd}");
    }
}
