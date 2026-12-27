use std::{
    collections::HashMap,
    num::NonZeroU32,
    time::{Duration, Instant},
};

use super::{
    Access, Auth, Failure, Identity, RequestInfo,
    store::{self, Login},
};
use axum::{
    Extension, Json,
    body::to_bytes,
    extract::{Request, State},
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use ring::{
    digest, pbkdf2,
    rand::{SecureRandom, SystemRandom},
};
use serde_json::{Value, json};
use subtle::ConstantTimeEq;
use ta_scope::Principal;

pub(super) const END: &str = "/api/admin/sessions/end-all";
const LOGIN: &str = "/api/login";
const SHARE: &str = "/auth/token";
const LOGOUT: &str = "/api/logout";
pub(super) fn expire(name: &str, path: &str) -> HeaderValue {
    let expires = ta_clock::now().format("%a, %d %b %Y %H:%M:%S GMT");
    HeaderValue::from_str(&format!(
        r#"{name}=""; expires={expires}; Max-Age=0; Path={path}; SameSite=lax"#
    ))
    .expect("constant cookie attributes and HTTP date")
}

fn clear(response: &mut Response, cache: bool) {
    let headers = response.headers_mut();
    headers.append(header::SET_COOKIE, expire("viewer_auth", "/"));
    if cache {
        headers.insert("clear-site-data", HeaderValue::from_static("\"cache\""));
    }
}

fn success(auth: &Auth, meta: &RequestInfo, key: &str, user: &Identity) -> Response {
    let body = json!({"success":true,"role":user.role,"username":user.username,
        "no_download":user.no_download});
    let mut response = Json(body).into_response();
    set_session(&mut response, auth, meta, key);
    response
        .headers_mut()
        .append(header::SET_COOKIE, expire("oidc_session", "/api/logout"));
    response
}

pub(super) fn set_session(response: &mut Response, auth: &Auth, meta: &RequestInfo, key: &str) {
    set_cookie(
        response,
        "viewer_auth",
        key,
        "/",
        auth.cfg.lifetime,
        meta.secure,
    );
}

pub(super) fn set_cookie(
    response: &mut Response,
    name: &str,
    value: &str,
    path: &str,
    age: u64,
    secure: bool,
) {
    let secure = if secure { "; Secure" } else { "" };
    let mut cookie = HeaderValue::from_str(&format!(
        "{name}={value}; HttpOnly; Max-Age={age}; Path={path}; SameSite=lax{secure}"
    ))
    .unwrap();
    cookie.set_sensitive(true);
    response.headers_mut().append(header::SET_COOKIE, cookie);
}

pub(super) fn session_key() -> Result<String, Failure> {
    let mut bytes = [0; 32];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| Failure::INTERNAL)?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

pub(super) async fn check(
    State(auth): State<Access>,
    req: Request,
) -> Result<Json<Value>, Failure> {
    let meta = RequestInfo::read(&req, &auth.cfg);
    let mut body = json!({"authenticated":false,"auth_required":true});
    match auth.resolve(&meta, false).await {
        Ok(user) => {
            body = json!({"authenticated":true,"auth_required":!auth.cfg.unconfigured(),
                "role":user.role,"username":user.username,"no_download":user.no_download});
            if meta.proxy.is_some() {
                body["proxy_auth"] = json!(true)
            }
        }
        Err(e) if e.is_db() => return Err(e),
        Err(Failure::SETUP) => body["setup_required"] = json!(true),
        Err(_) if meta.proxy.is_none() && auth.cfg.passwords() => {
            body["oidc_enabled"] = json!(auth.cfg.oidc.is_some())
        }
        Err(_) => {}
    }
    Ok(Json(body))
}

/// How many addresses the login limit remembers, and how much of each name. A
/// proxy can send any text as the address, so it is not read as an IP: `ip:port`
/// must keep its visitors apart.
const ATTEMPT_ADDRESSES: usize = 10_000;
const ADDRESS_BYTES: usize = 64;
/// Attempts one address may make within the window.
const ATTEMPT_LIMIT: usize = 15;
const ATTEMPT_WINDOW: Duration = Duration::from_secs(300);
/// How many addresses a full table forgets in one pass, so that a flood of new
/// addresses does not scan the table once for each of them.
const EVICTED_ADDRESSES: usize = 1_000;

/// The attempts per address, each list oldest first.
#[derive(Default)]
pub(super) struct Attempts {
    pub(super) times: HashMap<String, Vec<Instant>>,
    // Set when every remembered address is locked out: the first of those
    // locks ends then. No locked entry can change before that.
    full_until: Option<Instant>,
}

/// When the lock of an address ends. Old attempts leave its list only when the
/// address returns, so the length alone does not say that it is locked.
fn locked_until(times: &[Instant]) -> Option<Instant> {
    let first = times.len().checked_sub(ATTEMPT_LIMIT)?;
    Some(times[first] + ATTEMPT_WINDOW)
}

fn limited(times: &[Instant], now: Instant) -> bool {
    locked_until(times).is_some_and(|end| now < end)
}

impl Attempts {
    /// Drop what no longer counts.
    pub(super) fn sweep(&mut self, now: Instant) {
        self.times.retain(|_, times| {
            times
                .last()
                .is_some_and(|&t| now.duration_since(t) < ATTEMPT_WINDOW)
        });
    }

    /// Whether an address that is not in the table can be admitted. A full
    /// table forgets the addresses whose last attempt is the oldest, never one
    /// that is locked out. Only a real attempt may do that: the check before
    /// the body is read costs the caller nothing.
    fn room(&mut self, now: Instant, record: bool) -> bool {
        if self.times.len() < ATTEMPT_ADDRESSES {
            return true;
        }
        if self.full_until.is_some_and(|end| now < end) {
            return false;
        }
        if self.times.values().all(|times| limited(times, now)) {
            self.full_until = self.times.values().filter_map(|t| locked_until(t)).min();
            return false;
        }
        if record {
            // An address without a counted attempt has no last one, and None
            // sorts first.
            // Break ties by address so a coarse clock cannot enlarge the batch.
            let mut last: Vec<_> = self
                .times
                .iter()
                .filter(|(_, times)| !limited(times, now))
                .map(|(ip, times)| (times.last().copied(), ip.as_str()))
                .collect();
            let nth = last.len().min(EVICTED_ADDRESSES) - 1;
            let (cut, ip) = *last.select_nth_unstable(nth).1;
            let boundary = ip.to_owned();
            self.times.retain(|ip, times| {
                limited(times, now)
                    || (times.last().copied(), ip.as_str()) > (cut, boundary.as_str())
            });
        }
        true
    }
}

impl Auth {
    // Check again after reading the body, so concurrent requests cannot
    // exceed the limit. Invalid or empty JSON never consumes a slot.
    pub(super) fn attempt(&self, ip: &str, record: bool, is_share: bool) -> Result<(), Failure> {
        self.attempt_at(Instant::now, ip, record, is_share)
    }

    pub(super) fn attempt_at(
        &self,
        clock: impl FnOnce() -> Instant,
        ip: &str,
        record: bool,
        is_share: bool,
    ) -> Result<(), Failure> {
        let ip = &ip[..ip.floor_char_boundary(ADDRESS_BYTES)];
        let too_many = || {
            Failure::fixed(
                429,
                if is_share {
                    "Too many attempts. Try again later."
                } else {
                    "Too many login attempts. Try again later."
                },
            )
        };
        let mut attempts = self.attempts.lock().unwrap();
        // Keep timestamps in lock order when requests arrive together.
        let now = clock();
        if let Some(times) = attempts.times.get_mut(ip) {
            times.retain(|&t| now.duration_since(t) < ATTEMPT_WINDOW);
            if times.len() >= ATTEMPT_LIMIT {
                return Err(too_many());
            }
        } else if !attempts.room(now, record) {
            return Err(too_many());
        }
        if record {
            attempts.times.entry(ip.to_owned()).or_default().push(now)
        }
        Ok(())
    }

    async fn verify<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> Result<T, Failure> {
        let permit = self
            .hashing
            .clone()
            .acquire_owned()
            .await
            .map_err(|_| Failure::INTERNAL)?;
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            work()
        })
        .await
        .map_err(|_| Failure::INTERNAL)
    }
}

fn decode_hash(expected: &str) -> Option<[u8; 32]> {
    let mut hash = [0; 32];
    hex::decode_to_slice(expected, &mut hash).ok()?;
    Some(hash)
}

fn matches_secret(input: &str, salt: &[u8], hash: &[u8; 32]) -> bool {
    let equal = pbkdf2::verify(
        pbkdf2::PBKDF2_HMAC_SHA256,
        NonZeroU32::new(600_000).unwrap(),
        salt,
        input.as_bytes(),
        hash,
    )
    .is_ok();
    #[cfg(test)]
    super::tests::record_hash();
    equal
}

pub(super) fn same(a: &str, b: &str) -> bool {
    let hash = |s: &str| digest::digest(&digest::SHA256, s.as_bytes());
    hash(a).as_ref().ct_eq(hash(b).as_ref()).into()
}

async fn payload(req: Request) -> Result<Value, Failure> {
    let bytes = to_bytes(req.into_body(), 2 * 1024 * 1024)
        .await
        .map_err(|_| Failure::BAD)?;
    let value: Value = serde_json::from_slice(&bytes).map_err(|_| Failure::BAD)?;
    if value.is_object() {
        Ok(value)
    } else {
        Err(Failure::BAD)
    }
}

fn field<'a>(value: &'a Value, key: &str) -> Result<&'a str, Failure> {
    match value.get(key) {
        None => Ok(""),
        Some(Value::String(v)) => Ok(v.trim()),
        _ => Err(Failure::BAD),
    }
}

pub(super) async fn login(State(auth): State<Access>, req: Request) -> Result<Response, Failure> {
    if !auth.cfg.passwords() {
        if auth.cfg.anonymous {
            return Ok(
                Json(json!({"success":true,"message":"Auth disabled by explicit opt-in"}))
                    .into_response(),
            );
        }
        if auth.cfg.auth_configured() {
            return Err(Failure::NO_PASSWORD);
        }
        return Err(Failure::SETUP);
    }
    let meta = RequestInfo::read(&req, &auth.cfg);
    auth.attempt(&meta.ip, false, false)?;
    let data = payload(req).await?;
    let username = field(&data, "username")?;
    let password = field(&data, "password")?;
    if username.is_empty() || password.is_empty() {
        return Err(Failure::fixed(400, "Username and password required"));
    }
    auth.attempt(&meta.ip, true, false)?;
    let db = &auth.db;
    let mut waits = store::Waits::new(db);
    let row = waits
        .first(db, &auth.probe, || store::viewer(db, username))
        .await;
    let db_cause = row.as_ref().err().and_then(|e| e.2.clone());
    if let Some(cause) = &db_cause {
        crate::log::warn(format_args!(
            "Database unavailable during login, falling back to env credentials: {cause}"
        ));
    }
    let master = same(username, &auth.cfg.master) & same(password, &auth.cfg.password);
    let mut verified = None;
    if let Ok(Some((hash, salt, 1, ..))) = row
        && let Some(expected) = decode_hash(&hash)
    {
        let input = password.to_owned();
        verified = auth
            .verify(move || {
                matches_secret(&input, salt.as_bytes(), &expected).then_some((hash, salt))
            })
            .await?;
    } else if (master && meta.viewer_only) || (!master && db_cause.is_none()) {
        // A refusal without a usable viewer hash must cost one check too.
        // Discard the result so the dummy hash can never grant access.
        let input = password.to_owned();
        auth.verify(move || matches_secret(&input, b"", &[0; 32]))
            .await?;
    }
    let key = session_key()?;
    let user = if let Some((hash, salt)) = verified {
        auth.issue(
            &key,
            Login::Viewer {
                username,
                hash: &hash,
                salt: &salt,
            },
            &mut waits,
        )
        .await?
    } else if master {
        if meta.viewer_only {
            return Err(Failure::INVALID);
        }
        match auth.issue(&key, Login::Master(username), &mut waits).await {
            Ok(user) => user,
            Err(ref e) if e.is_db() => {
                crate::log::warn(format_args!(
                    "Failed to persist session to database: {}",
                    e.2.as_deref().unwrap_or("DatabaseError")
                ));
                auth.remember_master(key.clone());
                Identity::new(username, "master")
            }
            Err(e) => return Err(e),
        }
    } else if let Some(cause) = db_cause {
        return Err(Failure(
            503,
            "Database temporarily unavailable, please try again later",
            Some(cause),
        ));
    } else {
        waits
            .audit(db, &meta, username, "unknown", "login_failed", LOGIN)
            .await;
        return Err(Failure::INVALID);
    };
    waits
        .audit(db, &meta, username, user.role, "login_success", LOGIN)
        .await;
    Ok(success(&auth, &meta, &key, &user))
}

pub(super) async fn share(State(auth): State<Access>, req: Request) -> Result<Response, Failure> {
    if auth.cfg.lifetime == 0 {
        return Err(Failure::SETUP);
    }
    let meta = RequestInfo::read(&req, &auth.cfg);
    // The issued cookie signs in only under password authentication, and
    // only on requests without a proxy identity. Anywhere else the exchange
    // would mint a session nobody can use, so refuse it before any work.
    if !auth.cfg.passwords() || meta.proxy.is_some() {
        return Err(Failure::NO_SHARE);
    }
    auth.attempt(&meta.ip, false, true)?;
    let data = payload(req).await?;
    let input = field(&data, "token")?.to_owned();
    if input.is_empty() {
        return Err(Failure::fixed(400, "Token required"));
    }
    auth.attempt(&meta.ip, true, true)?;
    let db = &auth.db;
    let mut waits = store::Waits::new(db);
    let candidates = waits
        .first(db, &auth.probe, || store::candidates(db))
        .await?;
    let matched = auth
        .verify(move || {
            candidates.into_iter().find(|(_, salt, hash)| {
                hex::decode(salt).is_ok_and(|salt| {
                    decode_hash(hash)
                        .is_some_and(|expected| matches_secret(&input, &salt, &expected))
                })
            })
        })
        .await?;
    let key = session_key()?;
    let result = match matched {
        Some(candidate) => auth.issue(&key, Login::Share(candidate), &mut waits).await,
        None => Err(Failure::TOKEN),
    };
    match result {
        Ok(user) => {
            let event = "token_auth_success";
            waits
                .audit(db, &meta, &user.username, "token", event, SHARE)
                .await;
            Ok(success(&auth, &meta, &key, &user))
        }
        Err(Failure::TOKEN) => {
            waits
                .audit(db, &meta, "(token)", "token", "token_auth_failed", SHARE)
                .await;
            Err(Failure::TOKEN)
        }
        Err(e) => Err(e),
    }
}

pub(super) async fn logout(State(auth): State<Access>, req: Request) -> Result<Response, Failure> {
    let meta = RequestInfo::read(&req, &auth.cfg);
    // A logout reports success only after the owner's push channels are gone.
    // Otherwise a logged-out device keeps receiving alerts. On an error the
    // session stays, so the same cookie can retry.
    if let Some(key) = &meta.key {
        let temp = auth.temporary.lock().unwrap().contains_key(key);
        let owner = if temp {
            store::purge(&auth.db, &auth.cfg.master).await?;
            auth.temporary.lock().unwrap().remove(key);
            Some((auth.cfg.master.clone(), "master".into()))
        } else {
            let ended = store::end_session(&auth.db, key).await?;
            auth.forget_session(key);
            // An unknown cookie ends nothing and wakes nobody.
            if ended.is_some() {
                auth.ended.send_replace(());
            }
            ended
        };
        if let Some((username, role)) = owner {
            store::audit(&auth.db, &meta, &username, &role, "logout", LOGOUT).await;
        }
    }
    let mut body = json!({"success":true});
    if meta.key.is_some()
        && meta.marker
        && let Some(oidc) = &auth.cfg.oidc
        && let Some(url) = oidc.logout_url().await
    {
        body["logout_url"] = json!(url);
    }
    let mut response = Json(body).into_response();
    clear(&mut response, meta.key.is_some());
    if meta.marker {
        response
            .headers_mut()
            .append(header::SET_COOKIE, expire("oidc_session", "/api/logout"));
    }
    Ok(response)
}

async fn keep_current(req: Request) -> Result<bool, Response> {
    if let Some((_, value)) =
        form_urlencoded::parse(req.uri().query().unwrap_or_default().as_bytes())
            .filter(|(k, _)| k == "keep_current")
            .last()
    {
        return match value.to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" | "on" | "y" | "t" => Ok(true),
            "false" | "0" | "no" | "off" | "n" | "f" => Ok(false),
            _ => Err((
                StatusCode::UNPROCESSABLE_ENTITY,
                Json(json!({"detail":[{
                    "type":"bool_parsing","loc":["query","keep_current"],
                    "msg":"Input should be a valid boolean, unable to interpret input","input":value
                }]})),
            )
                .into_response()),
        };
    }
    let raw = to_bytes(req.into_body(), 2 * 1024 * 1024)
        .await
        .map_err(|_| Failure::BAD.into_response())?;
    if raw.trim_ascii().is_empty() {
        return Ok(false);
    }
    let body: Value = serde_json::from_slice(&raw)
        .map_err(|_| Failure::fixed(400, "Body must be JSON").into_response())?;
    let object = body
        .as_object()
        .ok_or_else(|| Failure::fixed(400, "Body must be a JSON object").into_response())?;
    match object.get("keep_current") {
        None => Ok(false),
        Some(Value::Bool(v)) => Ok(*v),
        _ => Err(Failure::fixed(400, "keep_current must be true or false").into_response()),
    }
}

pub(super) async fn end_all(
    State(auth): State<Access>,
    Extension(user): Extension<Principal>,
    req: Request,
) -> Result<Response, Response> {
    let meta = RequestInfo::read(&req, &auth.cfg);
    if user.role != "master" || meta.viewer_only {
        return Err(Failure::fixed(403, "Admin access required").into_response());
    }
    let keep = keep_current(req).await?;
    let caller = meta.key.as_deref().filter(|_| meta.proxy.is_none());
    let retained = caller.filter(|_| keep);
    // Sessions and push channels end together, or nothing changes and the
    // caller gets an error.
    let memory: Vec<String> = auth
        .temporary
        .lock()
        .unwrap()
        .keys()
        .filter(|key| Some(key.as_str()) != retained)
        .cloned()
        .collect();
    let extra = (!memory.is_empty()).then_some(auth.cfg.master.as_str());
    let in_memory = retained.is_some_and(|key| auth.temporary.lock().unwrap().contains_key(key));
    let (mut ended, kept) = store::end_all(&auth.db, retained, extra, in_memory)
        .await
        .map_err(|err| Failure::from(err).into_response())?;
    {
        auth.revoke_cached(|key, _| !(kept && Some(key) == retained));
        let mut temporary = auth.temporary.lock().unwrap();
        for key in memory {
            if temporary.remove(&key).is_some() {
                ended.push((key, auth.cfg.master.clone()));
            }
        }
    }
    let action = if kept {
        "sessions_ended_all:kept_current"
    } else {
        "sessions_ended_all"
    };
    store::audit(&auth.db, &meta, &user.username, "master", action, END).await;
    let current = caller.is_some() && !keep;
    let mut response =
        Json(json!({"success":true,"ended":ended.len(),"current_session_ended":current}))
            .into_response();
    if current {
        clear(&mut response, true)
    }
    Ok(response)
}
