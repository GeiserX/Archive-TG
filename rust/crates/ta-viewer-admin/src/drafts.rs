// SPDX-License-Identifier: GPL-3.0-or-later
//! Drafts that the listener keeps. They are private, so only an administrator
//! can read them. No share link and no viewer account ever can.
use axum::{
    Extension, Json,
    extract::Query,
    http::{HeaderMap, StatusCode},
};
use chrono::NaiveDateTime;
use serde_json::{Value, json};
use ta_db::{Database, begin_viewer_write};
use ta_scope::Principal;

use crate::{Admin, Error, Params, Result, now, overview::display_title, timestamp};

#[derive(sqlx::FromRow)]
struct Draft {
    account_id: i64,
    chat_id: i64,
    chat_ref: Option<String>,
    title: Option<String>,
    username: Option<String>,
    first_name: Option<String>,
    last_name: Option<String>,
    top_msg_id: i64,
    saved_peer_id: i64,
    status: String,
    latest_text: String,
    reply_to_json: Option<String>,
    updated_at: NaiveDateTime,
    cleared_at: Option<NaiveDateTime>,
    expires_at: Option<NaiveDateTime>,
    version_count: i64,
}

fn parsed(json: Option<&str>) -> Value {
    json.and_then(|json| serde_json::from_str(json).ok())
        .unwrap_or_default()
}

impl Draft {
    fn response(self) -> Value {
        // Without a date from Telegram, a draft was cleared when the listener
        // heard of it.
        let heard = (self.status == "cleared").then_some(self.updated_at);
        let cleared_at = self.cleared_at.or(heard);
        let name = display_title(
            self.title.as_deref(),
            self.first_name.as_deref(),
            self.last_name.as_deref(),
            self.username.as_deref(),
            self.chat_id,
        );
        json!({"account_id":self.account_id,"chat_id":self.chat_id,"chat_ref":self.chat_ref,
            "chat_name":name,"top_msg_id":self.top_msg_id,"saved_peer_id":self.saved_peer_id,
            "status":self.status,"char_count":self.latest_text.chars().count(),
            "latest_text":self.latest_text,"version_count":self.version_count,
            "reply_to_json":parsed(self.reply_to_json.as_deref()),
            "updated_at":timestamp(self.updated_at),"cleared_at":cleared_at.map(timestamp),
            "expires_at":self.expires_at.map(timestamp)})
    }
}

#[derive(sqlx::FromRow)]
struct Version {
    id: i64,
    text: String,
    char_count: i64,
    reply_to_json: Option<String>,
    reason: String,
    captured_at: NaiveDateTime,
    expires_at: NaiveDateTime,
}

/// One input field of one chat of one account.
#[derive(Clone, Copy)]
struct Slot {
    account: i64,
    chat: i64,
    top: i64,
    peer: i64,
}

impl Slot {
    fn find(self) -> [Option<i64>; 4] {
        [self.account, self.chat, self.top, self.peer].map(Some)
    }
}

fn numbers<const N: usize>(params: &Params, names: [&str; N]) -> Result<[Option<i64>; N]> {
    let mut errors = Vec::new();
    let found = names.map(|name| ta_scope::query::number(params, name, None, None, &mut errors));
    if !errors.is_empty() {
        return Err(Error::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            Value::Array(errors),
        ));
    }
    Ok(found)
}

fn slot(params: &Params) -> Result<Slot> {
    let names = ["account_id", "chat_id", "top_msg_id", "saved_peer_id"];
    let [account, chat, top, peer] = numbers(params, names)?;
    let required = |value: Option<i64>, name| {
        value.ok_or_else(|| crate::invalid("query", name, "missing", "Field required"))
    };
    Ok(Slot {
        account: required(account, "account_id")?,
        chat: required(chat, "chat_id")?,
        top: top.unwrap_or(0),
        peer: peer.unwrap_or(0),
    })
}

/// The drafts of all chats, newest first. A chat name comes only from the same
/// account's own copy of the chat.
macro_rules! drafts {
    ($find:expr, $from:expr) => {{
        let [account, chat, top, peer]: [Option<i64>; 4] = $find;
        sqlx::query_as::<_, Draft>(
            "SELECT CAST(d.account_id AS BIGINT) AS account_id,d.chat_id,c.ref AS chat_ref,c.title,
                    c.username,c.first_name,c.last_name,d.top_msg_id,d.saved_peer_id,d.status,
                    d.latest_text,d.reply_to_json,d.updated_at,d.cleared_at,d.expires_at,
                    (SELECT COUNT(*) FROM draft_versions v WHERE v.account_id=d.account_id
                        AND v.chat_id=d.chat_id AND v.top_msg_id=d.top_msg_id
                        AND v.saved_peer_id=d.saved_peer_id) AS version_count
                 FROM drafts d LEFT JOIN chats c ON c.account_id=d.account_id AND c.id=d.chat_id
                 WHERE ($1 IS NULL OR d.account_id=$1) AND ($2 IS NULL OR d.chat_id=$2)
                    AND ($3 IS NULL OR d.top_msg_id=$3) AND ($4 IS NULL OR d.saved_peer_id=$4)
                 ORDER BY d.updated_at DESC,d.account_id,d.chat_id,d.top_msg_id,d.saved_peer_id",
        )
        .bind(account)
        .bind(chat)
        .bind(top)
        .bind(peer)
        .fetch_all($from)
    }};
}

/// Whether DISPLAY_CHAT_IDS shows the chat of this draft.
fn shown(user: &Principal, d: &Draft) -> bool {
    let name = d.chat_ref.as_deref().unwrap_or_default();
    user.scope.allows(d.account_id, d.chat_id, name)
}

async fn read(db: &Database, user: &Principal, find: [Option<i64>; 4]) -> Result<Vec<Draft>> {
    let rows = with_pool!(*db, pool, { crate::retry(|| drafts!(find, pool)).await? });
    Ok(rows.into_iter().filter(|d| shown(user, d)).collect())
}

fn not_found() -> Error {
    Error::new(StatusCode::NOT_FOUND, json!("Draft not found"))
}

async fn one(db: &Database, user: &Principal, s: Slot) -> Result<Draft> {
    read(db, user, s.find()).await?.pop().ok_or_else(not_found)
}

pub async fn list(
    admin: Admin,
    Extension(user): Extension<Principal>,
    Query(params): Query<Params>,
) -> Result {
    let [account, chat] = numbers(&params, ["account_id", "chat_id"])?;
    let rows = read(&admin.db, &user, [account, chat, None, None]).await?;
    let drafts: Vec<_> = rows.into_iter().map(Draft::response).collect();
    Ok(Json(json!({"drafts":drafts})))
}

pub async fn versions(
    admin: Admin,
    Extension(user): Extension<Principal>,
    Query(params): Query<Params>,
) -> Result {
    let s = slot(&params)?;
    // The listener can store a version between the two reads, so both see the
    // archive as it is at the first one.
    macro_rules! both {
        ($pool:ident, $begin:literal) => {
            crate::retry(|| async {
                let mut tx = $pool.begin_with($begin).await?;
                let drafts = drafts!(s.find(), &mut *tx).await?;
                let versions: Vec<Version> = sqlx::query_as(
                    "SELECT CAST(id AS BIGINT) AS id,text,CAST(char_count AS BIGINT) AS char_count,
                        reply_to_json,reason,captured_at,expires_at FROM draft_versions
                     WHERE account_id=$1 AND chat_id=$2 AND top_msg_id=$3 AND saved_peer_id=$4
                     ORDER BY captured_at DESC,id DESC",
                )
                .bind(s.account)
                .bind(s.chat)
                .bind(s.top)
                .bind(s.peer)
                .fetch_all(&mut *tx)
                .await?;
                tx.commit().await?;
                Ok((drafts, versions))
            })
            .await?
        };
    }
    let (drafts, rows) = match &admin.db {
        Database::Sqlite(pool) => both!(pool, "BEGIN DEFERRED"),
        Database::Postgres(pool) => {
            both!(pool, "BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY")
        }
    };
    let mut drafts = drafts.into_iter().filter(|d| shown(&user, d));
    let draft = drafts.next().ok_or_else(not_found)?;
    // The newest one of equal lengths.
    let peak = rows.iter().rev().max_by_key(|v| v.char_count).map(|v| v.id);
    let versions: Vec<_> = rows
        .iter()
        .map(|v| {
            json!({"id":v.id,"text":v.text,"char_count":v.char_count,"reason":v.reason,
                "is_peak":Some(v.id) == peak,"reply_to_json":parsed(v.reply_to_json.as_deref()),
                "captured_at":timestamp(v.captured_at),"expires_at":timestamp(v.expires_at)})
        })
        .collect();
    Ok(Json(json!({"draft":draft.response(),"versions":versions})))
}

pub async fn discard(
    admin: Admin,
    Extension(user): Extension<Principal>,
    headers: HeaderMap,
    Query(params): Query<Params>,
) -> Result {
    // The session cookie is SameSite=lax, so a browser does not send it here
    // from another site. A proxy login has no such cookie: refuse it by origin.
    let site = headers.get("sec-fetch-site").map(|site| site.as_bytes());
    if site.is_some_and(|site| !matches!(site, b"same-origin" | b"none")) {
        return Err(Error::new(
            StatusCode::FORBIDDEN,
            json!("Cross-site request refused"),
        ));
    }
    let s = slot(&params)?;
    one(&admin.db, &user, s).await?;
    macro_rules! remove {
        ($tx:ident) => {{
            let mut deleted = 0;
            for sql in [
                "DELETE FROM draft_versions WHERE account_id=$1 AND chat_id=$2 AND top_msg_id=$3 AND saved_peer_id=$4",
                "DELETE FROM drafts WHERE account_id=$1 AND chat_id=$2 AND top_msg_id=$3 AND saved_peer_id=$4",
            ] {
                deleted = sqlx::query(sql)
                    .bind(s.account)
                    .bind(s.chat)
                    .bind(s.top)
                    .bind(s.peer)
                    .execute(&mut *$tx)
                    .await?
                    .rows_affected();
            }
            // The draft went away after the check above: another discard or its
            // message took it. This request then did nothing to record.
            if deleted == 0 {
                return Err(not_found());
            }
            // The draft and its audit row commit together, or both stay.
            audit!(admin, "draft_discarded", "/api/drafts")
                .execute(&mut *$tx)
                .await?;
            $tx.commit().await?;
        }};
    }
    match &admin.db {
        Database::Sqlite(pool) => {
            let mut tx = begin_viewer_write(pool).await?;
            remove!(tx);
        }
        Database::Postgres(pool) => {
            let mut tx = begin_viewer_write(pool).await?;
            // The lock of ta-listener's `writer`: a discard and a change of the
            // same draft run one after the other.
            sqlx::query("SELECT id FROM accounts WHERE id=$1 FOR UPDATE")
                .bind(s.account)
                .execute(&mut *tx)
                .await?;
            remove!(tx);
        }
    }
    Ok(Json(json!({"success":true})))
}
