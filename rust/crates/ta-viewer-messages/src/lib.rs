//! Authenticated, ref-addressed archive reads. Authentication middleware
//! installs a Principal before dispatching to this router.
mod calendar;
mod db;
mod history;
mod media;
mod page;
mod params;
mod versions;

use axum::{
    Extension, Json, Router,
    extract::{FromRequestParts, Path, Query},
    http::{StatusCode, request::Parts},
    response::{IntoResponse, Response},
    routing::get,
};
use chrono_tz::Tz;
use db::{Args, number};
use params::Params;
use serde_json::{Value, json};
use std::{collections::HashMap, path::PathBuf, sync::Arc};
use ta_db::Database;
use ta_scope::Principal;
use tokio::sync::OnceCell;

struct Viewer {
    db: Database,
    timezone: Tz,
    media_root: PathBuf,
    transcripts: bool,
    attempts: i64,
    indexes: OnceCell<(bool, bool)>,
    json_input_check: OnceCell<bool>,
    avatars: media::Avatars,
    chat_avatars: media::Avatars,
}

/// The process settings the message routes read. Tests pass fixed values;
/// the server reads them from the environment once.
#[derive(Clone, Debug)]
pub struct ViewerSettings {
    pub timezone: Tz,
    pub media_root: PathBuf,
    pub transcripts: bool,
    /// The lifetime download cap shared with the capture and /api/status.
    pub attempts: i64,
}

impl ViewerSettings {
    pub fn from_env() -> Self {
        Self {
            timezone: ta_config::environment::var("VIEWER_TIMEZONE")
                .unwrap_or_else(|_| "Europe/Madrid".into())
                .parse()
                .unwrap_or(Tz::UTC),
            media_root: PathBuf::from(
                ta_config::environment::var_os("BACKUP_PATH")
                    .unwrap_or_else(|| "/data/backups".into()),
            )
            .join("media"),
            transcripts: transcription_enabled(|key| ta_config::environment::var(key).ok()),
            attempts: ta_config::environment::var("MEDIA_MAX_DOWNLOAD_ATTEMPTS")
                .ok()
                .and_then(|s| s.trim().parse().ok())
                .unwrap_or(5),
        }
    }
}

pub fn router(db: Database) -> Router {
    router_with(db, ViewerSettings::from_env())
}

pub fn router_with(db: Database, settings: ViewerSettings) -> Router {
    let ViewerSettings {
        timezone,
        media_root,
        transcripts,
        attempts,
    } = settings;
    let viewer = Viewer {
        db,
        timezone,
        media_root,
        transcripts,
        attempts,
        indexes: OnceCell::new(),
        json_input_check: OnceCell::new(),
        avatars: media::Avatars::default(),
        chat_avatars: media::Avatars::default(),
    };
    Router::new()
        .route("/api/chats/{chat_ref}/messages", get(page::messages))
        .route(
            "/api/chats/{chat_ref}/messages/search-count",
            get(page::count),
        )
        .route(
            "/api/chats/{chat_ref}/messages/by-date",
            get(calendar::by_date),
        )
        .route("/api/chats/{chat_ref}/messages/dates", get(calendar::dates))
        .route(
            "/api/chats/{chat_ref}/messages/{message_id}/versions",
            get(versions::versions),
        )
        .route("/api/chats/{chat_ref}/pinned", get(page::pinned))
        .with_state(Arc::new(viewer))
}

struct Chat {
    viewer: Arc<Viewer>,
    principal: Principal,
    account: i64,
    id: i64,
    reference: String,
    params: Params,
}

impl Chat {
    fn db(&self) -> &Database {
        &self.viewer.db
    }
}

impl FromRequestParts<Arc<Viewer>> for Chat {
    type Rejection = Error;

    async fn from_request_parts(parts: &mut Parts, viewer: &Arc<Viewer>) -> Result<Self> {
        let Extension(principal) = Extension::<Principal>::from_request_parts(parts, viewer)
            .await
            .map_err(|_| Error::new(StatusCode::UNAUTHORIZED, json!("Unauthorized")))?;
        let missing = || Error::missing("Chat not found");
        let Path(mut path) = Path::<HashMap<String, String>>::from_request_parts(parts, viewer)
            .await
            .map_err(|_| missing())?;
        let reference = path.remove("chat_ref").ok_or_else(missing)?;
        let mut args = Args::default();
        args.text(&reference);
        let row = args
            .rows(&viewer.db, "SELECT account_id,id FROM chats WHERE ref=$1")
            .await?
            .pop()
            .ok_or_else(missing)?;
        let account = number(&row, "account_id")?;
        let id = number(&row, "id")?;
        if !principal.scope.allows(account, id, &reference) {
            return Err(missing());
        }
        let Query(query) = Query::from_request_parts(parts, viewer)
            .await
            .map_err(|_| Error::bad("Invalid query"))?;
        Ok(Self {
            viewer: viewer.clone(),
            principal,
            account,
            id,
            reference,
            params: Params::new(query, path.remove("message_id")),
        })
    }
}

type Result<T> = std::result::Result<T, Error>;
struct Error {
    status: StatusCode,
    detail: Value,
    cause: Option<String>,
}

impl Error {
    fn new(status: StatusCode, detail: Value) -> Self {
        Self {
            status,
            detail,
            cause: None,
        }
    }
    fn missing(detail: &str) -> Self {
        Self::new(StatusCode::NOT_FOUND, json!(detail))
    }
    fn bad(detail: &str) -> Self {
        Self::new(StatusCode::BAD_REQUEST, json!(detail))
    }
    fn internal() -> Self {
        Self::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!("Internal server error"),
        )
    }
}
impl From<sqlx::Error> for Error {
    fn from(err: sqlx::Error) -> Self {
        let cause = ta_db::describe_sqlx_error(&err);
        if ta_db::is_unavailable_sqlx_error(&err) {
            Self {
                status: StatusCode::SERVICE_UNAVAILABLE,
                detail: json!("Database temporarily unavailable"),
                cause: Some(cause),
            }
        } else {
            Self {
                status: StatusCode::INTERNAL_SERVER_ERROR,
                detail: json!("Internal server error"),
                cause: Some(cause),
            }
        }
    }
}
impl IntoResponse for Error {
    fn into_response(self) -> Response {
        let mut resp = (self.status, Json(json!({"detail": self.detail}))).into_response();
        if let Some(cause) = self.cause {
            resp.extensions_mut().insert(ta_db::ErrorCause(cause));
        }
        resp
    }
}

/// Match `ta-viewer-transcripts`'s enabled check: `TRANSCRIPTION_ENABLED`
/// defaults to on, and a non-empty `TRANSCRIPTION_URL` must be a valid
/// `http://` or `https://` URL with a host (#1058).
fn transcription_enabled(get: impl Fn(&str) -> Option<String>) -> bool {
    let flag = get("TRANSCRIPTION_ENABLED").is_none_or(|s| {
        matches!(
            s.trim().to_ascii_lowercase().as_str(),
            "" | "1" | "true" | "yes" | "on"
        )
    });
    if !flag {
        return false;
    }
    let url = get("TRANSCRIPTION_URL")
        .map(|s| s.trim().to_owned())
        .unwrap_or_default();
    url.is_empty()
        || url.parse::<axum::http::Uri>().is_ok_and(|u| {
            matches!(u.scheme_str(), Some("http" | "https"))
                && u.host().is_some_and(|h| !h.is_empty())
        })
}

#[cfg(test)]
mod transcription_tests {
    use super::transcription_enabled;

    fn eval(pairs: &[(&str, &str)]) -> bool {
        transcription_enabled(|k| {
            pairs
                .iter()
                .find(|(key, _)| *key == k)
                .map(|(_, v)| (*v).to_owned())
        })
    }

    #[test]
    fn invalid_transcription_url_disables_transcripts() {
        assert!(eval(&[]));
        assert!(eval(&[("TRANSCRIPTION_URL", "")]));
        assert!(eval(&[(
            "TRANSCRIPTION_URL",
            "https://example.invalid/api"
        )]));
        assert!(eval(&[("TRANSCRIPTION_URL", "http://127.0.0.1:9000")]));
        assert!(!eval(&[("TRANSCRIPTION_URL", "not-a-url")]));
        assert!(!eval(&[("TRANSCRIPTION_URL", "ftp://bad")]));
        assert!(!eval(&[("TRANSCRIPTION_URL", "http://")]));
        assert!(!eval(&[("TRANSCRIPTION_URL", "http://:8080")]));
        assert!(!eval(&[
            ("TRANSCRIPTION_ENABLED", "false"),
            ("TRANSCRIPTION_URL", "https://example.invalid/api"),
        ]));
    }
}
