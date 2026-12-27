//! #1112: a login with many quiet chats, or one limited to a small account,
//! reads its own chats instead of every event of the archive.
use axum::{
    Extension, Router,
    body::{Body, to_bytes},
    http::Request,
};
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, Connection, PgConnection, postgres::PgConnectOptions};
use std::time::Duration;
use ta_db::Database;
use ta_scope::{ChatScope, Principal};
use tower::ServiceExt;

/// `FEW_ROWS` in src/changes.rs.
const FEW_ROWS: i64 = 10_000;
/// Events of each kind in the busy chat.
const BUSY: i64 = 20_000;

/// The index that each stream walks when it does not start from the chats.
const WALKS: [(&str, &str); 4] = [
    ("deleted", "idx_messages_deleted_at"),
    ("edited", "idx_message_versions_captured_at"),
    ("transcript", "ix_media_transcripts_event_at"),
    ("reaction", "ix_reaction_history_(taken_back|observed_at)"),
];

macro_rules! run {
    ($db:expr, $sql:expr) => {
        match $db {
            Database::Sqlite(pool) => sqlx::raw_sql(AssertSqlSafe($sql))
                .execute(pool)
                .await
                .map(drop),
            Database::Postgres(pool) => sqlx::raw_sql(AssertSqlSafe($sql))
                .execute(pool)
                .await
                .map(drop),
        }
        .unwrap()
    };
}

/// One message with an event of every kind. Even ids keep their file, odd ids
/// had it replaced. Returns the statements for both databases.
fn events(account: i64, chat: i64, id: i64, minute: i64) -> String {
    let at = format!("'2026-02-01 12:{minute:02}:00'");
    let file = format!("'f{chat}_{id}'");
    let media = if id % 2 == 0 {
        format!(
            "INSERT INTO media(account_id,chat_id,message_id,id,downloaded)
             VALUES({account},{chat},{id},{file},0);"
        )
    } else {
        format!(
            "INSERT INTO media_versions(account_id,chat_id,message_id,media_id,downloaded,date,captured_at)
             VALUES({account},{chat},{id},{file},0,{at},{at});"
        )
    };
    format!(
        "INSERT INTO messages(account_id,chat_id,id,date,is_outgoing,is_pinned,is_deleted,deleted_at,text)
         VALUES({account},{chat},{id},{at},0,0,1,{at},'now');
         {media}
         INSERT INTO media_transcripts(account_id,media_id,status,created_at,requested_at,completed_at,text)
         VALUES({account},{file},'done',{at},{at},{at},'spoken');
         INSERT INTO message_versions(account_id,chat_id,message_id,date,captured_at,change_hash,text)
         VALUES({account},{chat},{id},{at},{at},'h{account}{file2}','before');
         INSERT INTO reaction_history(account_id,chat_id,message_id,emoji,count,previous_count,observed_at)
         VALUES({account},{chat},{id},'+',1,2,{at});",
        file2 = file.trim_matches('\'')
    )
}

/// 101 quiet channels of account 1, and a small account 2 that also has its
/// own copy of the first channel.
async fn archive(db: &Database) {
    db.migrate().await.unwrap();
    let mut sql = String::from("INSERT INTO accounts(id) VALUES (2);");
    let mut chat = |account: i64, id: i64, name: &str| {
        sql.push_str(&format!(
            "INSERT INTO chats(account_id,id,ref,type,last_synced_message_id)
             VALUES({account},{id},'{name}','channel',0);"
        ))
    };
    for n in 1..=101 {
        chat(1, -n, &format!("quiet{n}"));
    }
    chat(1, -900, "busy");
    chat(2, -1, "copy1");
    chat(2, -500, "small");
    for (account, chat, id, minute) in [
        (1, -1, 1, 10),
        (1, -1, 2, 9),
        (1, -101, 1, 8),
        (2, -1, 7, 7),
        (2, -500, 1, 6),
        (2, -500, 2, 5),
    ] {
        sql.push_str(&events(account, chat, id, minute));
    }
    run!(db, sql);
}

fn viewer(db: &Database, accounts: Option<&str>, refs: Option<&str>) -> Router {
    ta_viewer_stats::router(db.clone()).layer(Extension(Principal {
        username: "sample".into(),
        role: "viewer".into(),
        scope: ChatScope::from_columns([], accounts, refs, false),
        no_download: false,
    }))
}

async fn page(app: &Router, cursor: Option<&str>, limit: usize) -> Value {
    let cursor = cursor.map_or(String::new(), |c| format!("&cursor={c}"));
    let uri = format!("/api/changes?reactions=true&limit={limit}{cursor}");
    let request = Request::get(&uri).body(Body::empty()).unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), 200, "{uri}");
    serde_json::from_slice(&to_bytes(response.into_body(), 1 << 20).await.unwrap()).unwrap()
}

fn keys(page: &Value) -> Vec<Value> {
    let changes = page["changes"].as_array().unwrap();
    changes
        .iter()
        .map(|c| json!([c["chat"]["ref"], c["message_id"], c["kind"]]))
        .collect()
}

fn quiet_list(more: &[&str]) -> String {
    let refs = (1..=101).map(|n| format!("quiet{n}"));
    let refs: Vec<_> = refs.chain(more.iter().map(|r| r.to_string())).collect();
    json!(refs).to_string()
}

/// Every login sees exactly its own events, newest first, on one page and
/// through the cursor.
async fn every_login_sees_its_events(db: &Database) {
    let all = quiet_list(&[]);
    let crossed = quiet_list(&["small"]);
    let own = [("quiet1", 1), ("quiet1", 2), ("quiet101", 1)];
    let second = [("copy1", 7), ("small", 1), ("small", 2)];
    for (name, accounts, refs, messages) in [
        ("long list", None, Some(all.as_str()), own.to_vec()),
        ("small account", Some("[2]"), None, second.to_vec()),
        // The key lists also name the first channel of account 2.
        (
            "list of two accounts",
            None,
            Some(crossed.as_str()),
            [&own[..], &second[1..]].concat(),
        ),
        (
            "account and list",
            Some("[2]"),
            Some(crossed.as_str()),
            second[1..].to_vec(),
        ),
        ("no account", Some("[]"), None, vec![]),
        ("unknown account", Some("[9]"), Some(all.as_str()), vec![]),
    ] {
        let expected: Vec<_> = messages
            .iter()
            .flat_map(|(chat, id)| WALKS.map(|(kind, _)| json!([chat, id, kind])))
            .collect();
        let app = viewer(db, accounts, refs);
        assert_eq!(keys(&page(&app, None, 100).await), expected, "{name}");
        let (mut paged, mut cursor) = (Vec::new(), None::<String>);
        loop {
            let next = page(&app, cursor.as_deref(), 3).await;
            paged.extend(keys(&next));
            assert!(paged.len() <= expected.len(), "{name}");
            match next["next_cursor"].as_str() {
                Some(token) => cursor = Some(token.into()),
                None => break,
            }
        }
        assert_eq!(paged, expected, "{name}, by cursor");
    }
}

#[tokio::test]
async fn sqlite_quiet_logins_see_their_own_events() {
    let db = Database::connect("sqlite::memory:").await.unwrap();
    archive(&db).await;
    every_login_sees_its_events(&db).await;
}

/// The entries that one page read from the index of each walk, then from all
/// indexes. PostgreSQL adds
/// a session's counts when it ends, so the request gets its own connections.
async fn walked(
    (url, options): (&str, &PgConnectOptions),
    accounts: Option<&str>,
    refs: Option<&str>,
) -> [i64; 5] {
    let mut watch = PgConnection::connect_with(options).await.unwrap();
    let before = reads(&mut watch).await;
    let db = Database::connect(url).await.unwrap();
    page(&viewer(&db, accounts, refs), None, 100).await;
    db.close().await;
    for _ in 0..200 {
        let open: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM pg_stat_activity WHERE datname=current_database()
             AND backend_start>(SELECT backend_start FROM pg_stat_activity WHERE pid=pg_backend_pid())
             AND backend_type='client backend'",
        )
        .fetch_one(&mut watch)
        .await
        .unwrap();
        if open == 0 {
            let after = reads(&mut watch).await;
            return std::array::from_fn(|i| after[i] - before[i]);
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("the connections of the request are still open");
}

async fn reads(watch: &mut PgConnection) -> [i64; 5] {
    let mut reads = [0; 5];
    let indexes = WALKS.map(|(_, index)| index).into_iter().chain(["."]);
    for (read, index) in reads.iter_mut().zip(indexes) {
        *read = sqlx::query_scalar(
            "SELECT SUM(idx_tup_read)::bigint FROM pg_stat_user_indexes WHERE indexrelname ~ $1",
        )
        .bind(index)
        .fetch_one(&mut *watch)
        .await
        .unwrap();
    }
    reads
}

#[tokio::test]
#[ignore = "requires PostgreSQL from ci/integration.sh"]
async fn postgres_quiet_logins_do_not_walk_the_archive() {
    let url = std::env::var("TA_VIEWER_STATS_TEST_POSTGRES").unwrap();
    // The unit tests fill the database that the URL names, so use another one.
    const NAME: &str = "stats_changes_perf";
    let (base, options) = url.split_once('?').unwrap_or((&url, ""));
    let (server, _) = base.rsplit_once('/').unwrap();
    let own = format!("{server}/{NAME}?{options}");
    let main = Database::connect(&url).await.unwrap();
    run!(&main, format!("DROP DATABASE IF EXISTS {NAME}"));
    run!(&main, format!("CREATE DATABASE {NAME}"));

    let db = Database::connect(&own).await.unwrap();
    archive(&db).await;
    run!(
        &db,
        format!(
            "INSERT INTO messages(account_id,chat_id,id,date,is_outgoing,is_pinned,is_deleted,deleted_at)
             SELECT 1,-900,n,d,0,0,1,d
             FROM (SELECT n,timestamp '2026-01-01'+n*interval '1 second' d FROM generate_series(1,{BUSY}) n) e;
             -- Without statistics each foreign key check would read the whole chat.
             ANALYZE messages;
             INSERT INTO media(account_id,chat_id,message_id,id,downloaded)
             SELECT 1,-900,id,'busy'||id,0 FROM messages WHERE chat_id=-900;
             INSERT INTO media_transcripts(account_id,media_id,status,created_at,requested_at,completed_at,text)
             SELECT 1,'busy'||id,'done',date,date,date,'Test' FROM messages WHERE chat_id=-900;
             INSERT INTO message_versions(account_id,chat_id,message_id,date,captured_at,change_hash)
             SELECT 1,-900,id,date,date,'busy'||id FROM messages WHERE chat_id=-900;
             INSERT INTO reaction_history(account_id,chat_id,message_id,emoji,count,previous_count,observed_at)
             SELECT 1,-900,id,'+',1,2,date FROM messages WHERE chat_id=-900;
             ANALYZE;"
        )
    );
    every_login_sees_its_events(&db).await;

    let Database::Postgres(pool) = &db else {
        panic!("expected PostgreSQL");
    };
    let options = pool.connect_options();
    let own = (own.as_str(), &*options);
    let list = quiet_list(&[]);
    let busy = quiet_list(&["busy"]);
    let quiet = |reads: [i64; 5], name: &str| {
        for (read, (kind, _)) in reads.into_iter().zip(WALKS) {
            assert!(read < 1000, "{name}: {kind} read {read} events");
        }
    };
    quiet(walked(own, None, Some(&list)).await, "101 quiet chats");
    quiet(walked(own, Some("[2]"), None).await, "small account");
    quiet(
        walked(own, Some("[2]"), Some(&list)).await,
        "account and list",
    );
    // A list with a busy chat fills its page from the newest events. So does
    // the large account. Neither reads all of its chats first.
    for (accounts, refs) in [(None, Some(busy.as_str())), (Some("[1]"), None)] {
        let [walks @ .., every] = walked(own, accounts, refs).await;
        assert!(walks.iter().all(|n| (1..1000).contains(n)), "{walks:?}");
        // The counts stop at the limit too. They do not read the busy chat.
        assert!(every < 5 * FEW_ROWS, "{every}");
    }

    // Up to the limit the transcripts start from the chats, with the replaced
    // files counted. One file more, and only the transcripts walk the archive.
    let held: i64 = 3;
    run!(
        &db,
        format!(
            "INSERT INTO media_versions(account_id,chat_id,message_id,media_id,downloaded,date,captured_at)
             SELECT 1,-1,1,'old'||n,0,now(),now() FROM generate_series(1,{half}) n;
             INSERT INTO media(account_id,chat_id,message_id,id,downloaded)
             SELECT 1,-1,1,'new'||n,0 FROM generate_series(1,{rest}) n;
             ANALYZE media, media_versions;",
            half = FEW_ROWS / 2,
            rest = FEW_ROWS - FEW_ROWS / 2 - held
        )
    );
    quiet(walked(own, None, Some(&list)).await, "at the limit");
    run!(
        &db,
        "INSERT INTO media_versions(account_id,chat_id,message_id,media_id,downloaded,date,captured_at)
         VALUES(1,-1,1,'over',0,now(),now())"
            .to_owned()
    );
    let [deleted, edited, transcript, reaction, every] = walked(own, None, Some(&list)).await;
    assert!(transcript >= BUSY, "{transcript}");
    quiet([deleted, edited, 0, reaction, every], "over the limit");
    every_login_sees_its_events(&db).await;

    db.close().await;
    run!(&main, format!("DROP DATABASE {NAME}"));
}
