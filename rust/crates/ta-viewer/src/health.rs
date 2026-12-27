use std::{path::PathBuf, time::Duration};

use axum::{
    Json,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};
use sqlx::{
    PgPool, SqlitePool,
    postgres::{PgConnectOptions, PgPoolOptions},
    sqlite::{SqliteConnectOptions, SqlitePoolOptions},
};
use tokio::time::Instant;

use crate::Shared;

const TIMEOUT: Duration = Duration::from_secs(5);
const WEBHOOK_TIMEOUT: Duration = Duration::from_secs(1);
/// The image's health check waits 5 seconds for the whole answer. The optional
/// totals end before that, however long the check of the database took.
const WEBHOOK_BY: Duration = Duration::from_secs(4);
const COUNT: &str = "SELECT COUNT(id) FROM chats";
/// One row for each account whose backup sends event webhooks. ta-notify
/// writes them.
const WEBHOOK: &str =
    "SELECT value FROM app_settings WHERE substr(key,1,21)='event_webhook.totals.'";

/// Reuse an archive pool, or open a lazy pool solely for the public health probe.
pub enum DatabaseProbe {
    Sqlite(SqlitePool),
    Postgres(PgPool),
}

impl DatabaseProbe {
    fn from_sqlite(options: SqliteConnectOptions) -> Self {
        Self::Sqlite(
            SqlitePoolOptions::new()
                .max_connections(1)
                .acquire_timeout(TIMEOUT)
                .connect_lazy_with(options.create_if_missing(false).read_only(true)),
        )
    }

    pub fn sqlite(path: impl Into<PathBuf>) -> Self {
        Self::from_sqlite(SqliteConnectOptions::new().filename(path.into()))
    }

    fn postgres(options: PgConnectOptions) -> Self {
        Self::Postgres(
            PgPoolOptions::new()
                .max_connections(1)
                .acquire_timeout(TIMEOUT)
                .connect_lazy_with(options),
        )
    }

    /// Accept SQLAlchemy URLs, where three slashes precede a relative SQLite path.
    pub fn from_url(url: &str) -> Result<Self, &'static str> {
        const INVALID: &str = "Invalid DATABASE_URL (percent-encode @ / ? # in the password)";
        if let Some((scheme, rest)) = url.split_once(':')
            && matches!(scheme, "sqlite" | "sqlite+aiosqlite")
        {
            let target = rest
                .strip_prefix("///")
                .or_else(|| rest.strip_prefix("//"))
                .unwrap_or(rest);
            if target.is_empty() {
                return Err(INVALID);
            }
            let options = format!("sqlite://{target}").parse().map_err(|_| INVALID)?;
            return Ok(Self::from_sqlite(options));
        }
        ta_db::postgres_options(url)
            .map(Self::postgres)
            .map_err(|_| INVALID)
    }

    pub(crate) fn from_env() -> Result<Option<Self>, &'static str> {
        if let Ok(url) = ta_config::environment::var("DATABASE_URL")
            && !url.trim().is_empty()
        {
            return Self::from_url(url.trim()).map(Some);
        }
        let setting = |key, default: &str| {
            ta_config::environment::var(key).unwrap_or_else(|_| default.into())
        };
        let backend = setting("DB_TYPE", "").to_lowercase();
        if matches!(backend.as_str(), "postgres" | "postgresql") {
            let port = setting("POSTGRES_PORT", "5432")
                .parse()
                .map_err(|_| "Invalid POSTGRES_PORT")?;
            let options = PgConnectOptions::new()
                .host(&setting("POSTGRES_HOST", "localhost"))
                .port(port)
                .username(&setting("POSTGRES_USER", "telegram"))
                .password(&setting("POSTGRES_PASSWORD", ""))
                .database(&setting("POSTGRES_DB", "telegram_backup"))
                .extra_float_digits(None);
            return Ok(Some(Self::postgres(options)));
        }
        let path = |key| {
            ta_config::environment::var_os(key)
                .filter(|p| !p.is_empty())
                .map(PathBuf::from)
        };
        let in_dir = |dir: PathBuf| dir.join("telegram_backup.db");
        let file = path("DATABASE_PATH")
            .or_else(|| path("DATABASE_DIR").map(in_dir))
            .or_else(|| path("DB_PATH"))
            .or_else(|| path("BACKUP_PATH").map(in_dir));
        Ok(file.map(Self::sqlite))
    }

    async fn count(&self) -> sqlx::Result<i64> {
        match self {
            Self::Sqlite(pool) => sqlx::query_scalar(COUNT).fetch_one(pool).await,
            Self::Postgres(pool) => sqlx::query_scalar(COUNT).fetch_one(pool).await,
        }
    }
}

impl DatabaseProbe {
    /// The event webhook totals of all accounts. None when no backup sends
    /// events, and when they cannot be read: they never fail the check.
    async fn webhook(&self) -> Option<Value> {
        let rows: Vec<String> = match self {
            Self::Sqlite(pool) => sqlx::query_scalar(WEBHOOK).fetch_all(pool).await,
            Self::Postgres(pool) => sqlx::query_scalar(WEBHOOK).fetch_all(pool).await,
        }
        .ok()?;
        let rows: Vec<Value> = rows
            .iter()
            .filter_map(|row| serde_json::from_str(row).ok())
            .collect();
        let total = |name: &str| {
            let counts = rows.iter().filter_map(|row| row[name].as_u64());
            counts.fold(0, u64::saturating_add)
        };
        (!rows.is_empty()).then(|| {
            json!({
                "pending": total("pending"),
                "failed": total("failed"),
                "dropped": total("dropped"),
            })
        })
    }
}

/// What an optional read gives, if it ends in the time that is left for it.
async fn in_time<T>(began: Instant, read: impl Future<Output = Option<T>>) -> Option<T> {
    let left = WEBHOOK_BY.saturating_sub(began.elapsed());
    let read = tokio::time::timeout(left.min(WEBHOOK_TIMEOUT), read);
    read.await.ok().flatten()
}

pub(super) async fn check(State(config): State<Shared>) -> Response {
    let Some(probe) = &config.database else {
        return Json(json!({"status":"ok"})).into_response();
    };
    let began = Instant::now();
    match tokio::time::timeout(TIMEOUT, probe.count()).await {
        Ok(Ok(_)) => {
            let mut answer = json!({"status":"ok","database":"connected"});
            if let Some(webhook) = in_time(began, probe.webhook()).await {
                answer["event_webhook"] = webhook;
            }
            Json(answer).into_response()
        }
        _ => (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({"status":"degraded","database":"unreachable"})),
        )
            .into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_database_url_includes_percent_encode_advice() {
        assert_eq!(
            DatabaseProbe::from_url("not-a-url").err(),
            Some("Invalid DATABASE_URL (percent-encode @ / ? # in the password)")
        );
    }

    /// The check of the database takes this long, and then the totals hang.
    #[tokio::test(start_paused = true)]
    async fn slow_totals_never_delay_the_answer_past_the_container_check() {
        for (check, end) in [(0, 1000), (2500, 3500), (3500, 4000), (4500, 4500)] {
            let began = Instant::now();
            tokio::time::sleep(Duration::from_millis(check)).await;
            let totals = in_time(began, std::future::pending::<Option<()>>()).await;
            assert_eq!(totals, None);
            let took = began.elapsed().as_millis();
            assert!((end..end + 10).contains(&took), "{check}: {took}");
        }
        let read = async { Some(5) };
        assert_eq!(in_time(Instant::now(), read).await, Some(5));
    }

    async fn answer(database: DatabaseProbe) -> (StatusCode, Value) {
        let mut config = crate::ViewerConfig::new("web");
        config.database = Some(database);
        let answer = check(State(config.into())).await;
        let status = answer.status();
        let body = axum::body::to_bytes(answer.into_body(), 4096)
            .await
            .unwrap();
        (status, serde_json::from_slice(&body).unwrap())
    }

    /// The counts of all accounts, and nothing else of the webhook.
    #[tokio::test]
    async fn health_adds_up_the_webhook_totals_and_never_fails_for_them() {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        let run = async |sql: &'static str| {
            sqlx::raw_sql(sql).execute(&pool).await.unwrap();
        };
        let plain = json!({"status":"ok","database":"connected"});
        let probe = || answer(DatabaseProbe::Sqlite(pool.clone()));
        run("CREATE TABLE chats (id INTEGER)").await;
        assert_eq!(probe().await, (StatusCode::OK, plain.clone()));
        run(
            "CREATE TABLE app_settings (key TEXT PRIMARY KEY, value TEXT);
             INSERT INTO app_settings VALUES
             ('event_webhook.queue.1.-7.3', '{\"pending\":100}'),
             ('event_webhook.totals', '{\"pending\":100}')",
        )
        .await;
        assert_eq!(probe().await, (StatusCode::OK, plain));
        run("INSERT INTO app_settings VALUES
             ('event_webhook.totals.1', '{\"failed\":2,\"dropped\":0,\"pending\":5}'),
             ('event_webhook.totals.2', '{\"failed\":1,\"dropped\":4,\"pending\":0}'),
             ('event_webhook.totals.3', 'not json')")
        .await;
        let totals = json!({
            "status":"ok", "database":"connected",
            "event_webhook":{"pending":5,"failed":3,"dropped":4},
        });
        assert_eq!(probe().await, (StatusCode::OK, totals));
    }
}
