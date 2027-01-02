// SPDX-License-Identifier: GPL-3.0-or-later
//! Ask one viewer over HTTP, and write down each answer so that two viewers can be compared.

use std::collections::BTreeMap;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use ureq::http::{Response, header::HeaderMap};
use ureq::{Agent, Body};

use crate::files::hex;
use crate::json;

/// These change with every answer or belong to the connection.
const IGNORED: [&str; 4] = ["date", "server", "connection", "transfer-encoding"];
const SESSION: &str = "viewer_auth=";

pub struct Peer {
    agent: Agent,
    base: String,
    cookie: Option<String>,
    sessions: Vec<String>,
}

impl Peer {
    pub fn new(base: &str) -> Self {
        let config = Agent::config_builder()
            .proxy(None)
            .max_redirects(0)
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_secs(60)));
        Self {
            agent: config.build().into(),
            base: base.to_owned(),
            cookie: None,
            sessions: Vec::new(),
        }
    }

    /// One GET. Its status is part of the answer, never an error.
    pub fn get(&mut self, url: &str) -> Result<Value> {
        let request = self.agent.get(format!("{}{url}", self.base));
        let request = request
            .header("host", "viewer.invalid")
            .header("accept-encoding", "identity");
        let request = match &self.cookie {
            Some(cookie) => request.header("cookie", cookie),
            None => request,
        };
        let response = request.call().context("the request failed")?;
        self.answer(response)
    }

    pub fn login(&mut self, user: &str, password: &str) -> Result<Value> {
        let body = json!({"username": user, "password": password}).to_string();
        let request = self.agent.post(format!("{}/api/login", self.base));
        let request = request
            .header("host", "viewer.invalid")
            .header("accept-encoding", "identity");
        let response = request
            .header("content-type", "application/json")
            .send(body)
            .context("the request failed")?;
        let answer = self.answer(response)?;
        if answer["status"] != 200 || self.cookie.is_none() {
            bail!("the sign-in was refused");
        }
        Ok(answer)
    }

    fn answer(&mut self, mut response: Response<Body>) -> Result<Value> {
        let data = response
            .body_mut()
            .with_config()
            .limit(1 << 30)
            .read_to_vec()
            .context("the answer broke off")?;
        let headers = self.headers(response.headers())?;
        let kind = headers
            .get("content-type")
            .and_then(|values| values.first())
            .map_or("", String::as_str);
        let is_json = kind.split(';').next() == Some("application/json");
        // A body that is no JSON, only `null`, or that would lose digits, is compared by its bytes.
        let body = if is_json {
            json::exact(&data).ok().filter(|body| !body.is_null())
        } else {
            None
        };
        let body = body
            .unwrap_or_else(|| json!({"sha256": hex(&Sha256::digest(&data)), "size": data.len()}));
        Ok(json!({"status": response.status().as_u16(), "body": body, "headers": headers}))
    }

    /// The headers with a number in place of each session value.
    fn headers(&mut self, headers: &HeaderMap) -> Result<BTreeMap<String, Vec<String>>> {
        let mut out = BTreeMap::<_, Vec<_>>::new();
        for (name, value) in headers
            .iter()
            .filter(|(name, _)| !IGNORED.contains(&name.as_str()))
        {
            let mut value = value.to_str().context("a header is not ASCII")?.to_owned();
            if let Some(cookie) = value.strip_prefix(SESSION).filter(|_| name == "set-cookie") {
                let end = cookie.find(';').unwrap_or(cookie.len());
                let (token, flags) = cookie.split_at(end);
                if !matches!(token, "" | "\"\"") {
                    let good = |b: u8| b.is_ascii_alphanumeric() || b == b'_' || b == b'-';
                    if token.len() != 43 || !token.bytes().all(good) {
                        bail!("a session value has the wrong form");
                    }
                    let number = self
                        .sessions
                        .iter()
                        .position(|known| known == token)
                        .unwrap_or_else(|| {
                            self.sessions.push(token.to_owned());
                            self.sessions.len() - 1
                        });
                    self.cookie = Some(format!("{SESSION}{token}"));
                    value = format!("{SESSION}<session-{number}>{flags}");
                }
            }
            out.entry(name.as_str().to_owned()).or_default().push(value);
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;

    /// Serve each answer to one connection, and return the requests.
    fn serve(answers: &[&str]) -> (String, thread::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let answers: Vec<_> = answers.iter().map(|text| (*text).to_owned()).collect();
        let thread = thread::spawn(move || {
            let one = |answer: String| {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = Vec::new();
                let mut block = [0; 4096];
                while !request.windows(4).any(|end| end == b"\r\n\r\n") {
                    let size = stream.read(&mut block).unwrap();
                    request.extend(&block[..size]);
                }
                stream.write_all(answer.as_bytes()).unwrap();
                String::from_utf8(request).unwrap()
            };
            answers.into_iter().map(one).collect()
        });
        (base, thread)
    }

    fn http(status: &str, kind: &str, more: &str, body: &str) -> String {
        let length = body.len();
        format!(
            "HTTP/1.1 {status}\r\ncontent-type: {kind}\r\ncontent-length: {length}\r\ndate: now\r\nconnection: close\r\n{more}\r\n{body}"
        )
    }

    #[test]
    fn an_answer_keeps_json_and_hashes_everything_else() {
        let (base, server) = serve(&[
            &http(
                "404 Not Found",
                "application/json; charset=utf-8",
                "",
                r#"{"id":9007199254740993}"#,
            ),
            &http(
                "200 OK",
                "text/plain",
                "x-a: 1\r\nx-a: 2\r\n",
                "sample archive\n",
            ),
            &http("200 OK", "application/json", "", "{"),
            &http("200 OK", "application/json", "", "99999999999999999999999"),
            &http("200 OK", "application/json", "", "null "),
            &http("302 Found", "text/plain", "location: /login\r\n", ""),
        ]);
        let mut peer = Peer::new(&base);
        let mut get = || peer.get("/x?a=1").unwrap();
        let found = get();
        assert_eq!(
            (&found["status"], found["body"]["id"].to_string()),
            (&json!(404), "9007199254740993".into())
        );
        let found = get();
        let hash = hex(&Sha256::digest(b"sample archive\n"));
        assert_eq!(found["body"], json!({"sha256": hash, "size": 15}));
        assert_eq!(
            found["headers"],
            json!({"content-length": ["15"], "content-type": ["text/plain"], "x-a": ["1", "2"]})
        );
        assert_eq!(get()["body"]["size"], 1);
        assert_eq!(get()["body"]["size"], 23);
        assert_eq!(get()["body"]["size"], 5);
        assert_eq!(get()["headers"]["location"], json!(["/login"]));
        for request in server.join().unwrap() {
            let request = request.to_lowercase();
            assert!(
                request.starts_with("get /x?a=1 http/1.1\r\n")
                    && request.contains("host: viewer.invalid\r\n")
            );
            assert_eq!(request.matches("host:").count(), 1, "{request}");
            assert!(request.contains("accept-encoding: identity\r\n"));
        }
    }

    #[test]
    fn a_session_is_used_and_never_shown() {
        let token = "t".repeat(43);
        let cookie = format!("set-cookie: viewer_auth={token}; HttpOnly; Path=/\r\n");
        let (base, server) = serve(&[
            &http("200 OK", "application/json", &cookie, "{}"),
            &http("200 OK", "application/json", &cookie, "{}"),
        ]);
        let mut peer = Peer::new(&base);
        let wanted = json!(["viewer_auth=<session-0>; HttpOnly; Path=/"]);
        assert_eq!(
            peer.login("user", "word").unwrap()["headers"]["set-cookie"],
            wanted
        );
        assert_eq!(peer.get("/").unwrap()["headers"]["set-cookie"], wanted);
        let requests = server.join().unwrap();
        assert!(
            requests[1]
                .to_lowercase()
                .contains(&format!("cookie: viewer_auth={token}\r\n"))
        );

        let bad = "set-cookie: viewer_auth=short; Path=/\r\n";
        for (status, cookie) in [("401 Unauthorized", ""), ("200 OK", ""), ("200 OK", bad)] {
            let (base, server) = serve(&[&http(status, "application/json", cookie, "{}")]);
            assert!(
                Peer::new(&base).login("user", "word").is_err(),
                "{status} {cookie}"
            );
            server.join().unwrap();
        }
    }
}
