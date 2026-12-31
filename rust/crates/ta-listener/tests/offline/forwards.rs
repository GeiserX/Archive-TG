// SPDX-License-Identifier: GPL-3.0-or-later
//! Where a live message was forwarded from: what is stored and what an open page gets.
use super::*;
use serde_json::json;
use ta_telegram::tl::{Deserializable, Serializable};

const GROUP: i64 = -9;
const CHANNEL: i64 = -1_000_000_000_025;

fn person(id: i64, first: &str) -> e::User {
    names::user(id, first).into()
}

fn channel(title: &str) -> e::Chat {
    // Flags (broadcast), flags2, id, title, photo and date.
    let mut bytes = (1i32 << 5).to_bytes();
    bytes.extend(0i32.to_bytes());
    bytes.extend(25i64.to_bytes());
    bytes.extend(title.to_owned().to_bytes());
    bytes.extend(e::ChatPhoto::Empty.to_bytes());
    bytes.extend(0i32.to_bytes());
    t::Channel::from_bytes(&bytes).unwrap().into()
}

fn peer(id: i64) -> e::Peer {
    PeerId::from_bot_api_dialog_id(id).unwrap().into()
}

fn header(from: Option<i64>, name: Option<&str>) -> t::MessageFwdHeader {
    let mut header = t::MessageFwdHeader::from_bytes(&[0; 8]).unwrap();
    header.from_id = from.map(peer);
    header.from_name = name.map(str::to_owned);
    header
}

fn sent(id: i32, header: t::MessageFwdHeader) -> t::Message {
    let mut m = msg(GROUP, id, "passed on");
    m.from_id = Some(peer(9));
    m.fwd_from = Some(header.into());
    m
}

fn with(updates: Vec<e::Update>, users: Vec<e::User>, chats: Vec<e::Chat>) -> UpdateAndPeers {
    (batch(updates).0, users, chats)
}

async fn run(db: &Database, sql: String) {
    let sql = sqlx::AssertSqlSafe(sql);
    match db {
        Database::Sqlite(p) => sqlx::raw_sql(sql).execute(p).await.map(drop),
        Database::Postgres(p) => sqlx::raw_sql(sql).execute(p).await.map(drop),
    }
    .unwrap()
}

/// Message id, origin id, origin name and origin message.
fn shown(id: i64, from: Option<i64>, raw: &Value) -> Value {
    json!([id, from, raw["forward_from_name"], raw["forward_origin"]])
}

async fn stored(db: &Database, account: i32) -> Vec<Value> {
    const ROWS: &str = "SELECT id,forward_from_id,raw_data FROM messages
        WHERE account_id=$1 ORDER BY id";
    let rows: Vec<(i64, Option<i64>, String)> = match db {
        Database::Sqlite(p) => sqlx::query_as(ROWS).bind(account).fetch_all(p).await,
        Database::Postgres(p) => sqlx::query_as(ROWS).bind(account).fetch_all(p).await,
    }
    .unwrap();
    rows.iter()
        .map(|(id, from, raw)| shown(*id, *from, &serde_json::from_str(raw).unwrap()))
        .collect()
}

fn pushed(rx: &mut tokio::sync::broadcast::Receiver<Value>) -> Vec<Value> {
    std::iter::from_fn(|| rx.try_recv().ok())
        .filter(|event| event["type"] == "new_message")
        .map(|event| {
            let row = &event["data"]["message"];
            let from = row["forward_from_id"].as_i64();
            shown(row["id"].as_i64().unwrap(), from, &row["raw_data"])
        })
        .collect()
}

/// One account stores and announces `expected` for this envelope.
async fn arrives(db: Database, envelope: UpdateAndPeers, expected: Value) {
    let cfg = config(&[]);
    let mut l = Listener::open(db.clone(), cfg.for_account(1).unwrap(), 100)
        .await
        .unwrap();
    let mut rx = l.subscribe();
    l.apply(&mut Offline, &envelope).await.unwrap();
    assert_eq!(json!(stored(&db, l.account_id()).await), expected, "stored");
    assert_eq!(json!(pushed(&mut rx)), expected, "announced");
}

async fn a_person_in_the_update(db: Database) {
    let forward = new(sent(1, header(Some(7), None)));
    let envelope = with(vec![forward], vec![person(7, "Test Author")], vec![]);
    arrives(db, envelope, json!([[1, 7, "Test Author", null]])).await;
}

async fn a_hidden_person(db: Database) {
    let forward = new(sent(1, header(None, Some("Hidden Sender"))));
    let expected = json!([[1, null, "Hidden Sender", null]]);
    arrives(db, batch(vec![forward]), expected).await;
}

async fn a_blank_hidden_name(db: Database) {
    let forward = new(sent(1, header(Some(7), Some("   "))));
    let envelope = with(vec![forward], vec![person(7, "Test Author")], vec![]);
    arrives(db, envelope, json!([[1, 7, "Test Author", null]])).await;
}

async fn a_channel_post(db: Database) {
    let mut fwd = header(Some(CHANNEL), None);
    fwd.channel_post = Some(42);
    let origin = json!({"chat_id":CHANNEL,"message_id":42});
    let envelope = with(
        vec![new(sent(1, fwd))],
        vec![],
        vec![channel("Test Channel")],
    );
    arrives(db, envelope, json!([[1, CHANNEL, "Test Channel", origin]])).await;
}

async fn a_closed_channel(db: Database) {
    let closed = t::ChannelForbidden {
        broadcast: true,
        megagroup: false,
        monoforum: false,
        id: 25,
        access_hash: 1,
        title: "Closed Channel".into(),
        until_date: None,
    };
    let forward = new(sent(1, header(Some(CHANNEL), None)));
    let envelope = with(vec![forward], vec![], vec![closed.into()]);
    arrives(db, envelope, json!([[1, CHANNEL, "Closed Channel", null]])).await;
}

async fn a_saved_message(db: Database) {
    let mut fwd = header(Some(7), None);
    fwd.saved_from_peer = Some(peer(8));
    fwd.saved_from_msg_id = Some(77);
    let origin = json!({"chat_id":8,"message_id":77});
    let envelope = with(
        vec![new(sent(1, fwd))],
        vec![person(7, "Test Author")],
        vec![],
    );
    arrives(db, envelope, json!([[1, 7, "Test Author", origin]])).await;
}

/// PostgreSQL refuses a NUL in JSON. The name is stored without it.
async fn a_name_with_a_nul(db: Database) {
    let name = if db.is_postgres() {
        "T\u{fffd}A"
    } else {
        "T\0A"
    };
    let updates = [
        header(None, Some("T\0A")),
        header(Some(7), None),
        header(Some(CHANNEL), None),
    ];
    let updates = (1..).zip(updates).map(|(id, h)| new(sent(id, h))).collect();
    let envelope = with(updates, vec![person(7, "T\0A")], vec![channel("T\0A")]);
    let expected = json!([
        [1, null, name, null],
        [2, 7, name, null],
        [3, CHANNEL, name, null]
    ]);
    arrives(db, envelope, expected).await;
}

/// The writer for plain private messages cannot store an origin.
async fn an_unnamed_forward_in_a_plain_private_chat(db: Database) {
    let mut m = msg(7, 1, "passed on");
    m.from_id = Some(peer(7));
    m.fwd_from = Some(header(Some(8), None).into());
    let envelope = with(vec![new(m)], vec![person(7, "Test Author")], vec![]);
    arrives(db, envelope, json!([[1, 8, null, null]])).await;
}

const USERS: &str = "INSERT INTO users(id,first_name,is_bot) VALUES
    (21,'Shared',0),(22,'Shared',0),(23,'Shared',0),(24,'Shared',0)";

fn chats(account: i32) -> String {
    format!(
        "INSERT INTO chats(account_id,id,ref,type,title,first_name,last_name,username,last_synced_message_id) VALUES
         ({account},21,'fwd-a','private',NULL,'Own','Contact','own_contact',0),
         ({account},22,'fwd-b','private',NULL,NULL,NULL,'only_username',0),
         ({account},-11,'fwd-c','group','Own Group',NULL,NULL,NULL,0),
         ({account},{CHANNEL},'fwd-d','channel','Own Channel',NULL,NULL,NULL,0)"
    )
}

/// The origins that no update names: two people, a group and a channel.
fn unnamed(first: i32) -> Vec<e::Update> {
    (first..)
        .zip([21, 22, -11, CHANNEL])
        .map(|(id, from)| new(sent(id, header(Some(from), None))))
        .collect()
}

/// One account has chats with the origins. The other one shares the archive,
/// and gets the ids alone.
async fn only_the_own_chats_name_an_origin(db: Database) {
    let cfg = config(&[]);
    let scope = || cfg.for_account(1).unwrap();
    let mut own = Listener::open(db.clone(), scope(), 100).await.unwrap();
    let mut other = Listener::open(db.clone(), scope(), 200).await.unwrap();
    assert_ne!(own.account_id(), other.account_id());
    run(&db, USERS.into()).await;
    run(&db, chats(own.account_id())).await;
    for (l, names) in [
        (
            &mut own,
            json!(["Own Contact", "only_username", "Own Group", "Own Channel"]),
        ),
        (&mut other, json!([null, null, null, null])),
    ] {
        let mut rx = l.subscribe();
        let updates = batch(unnamed(1));
        l.apply(&mut Offline, &updates).await.unwrap();
        let expected = json!([
            [1, 21, names[0], null],
            [2, 22, names[1], null],
            [3, -11, names[2], null],
            [4, CHANNEL, names[3], null]
        ]);
        assert_eq!(json!(stored(&db, l.account_id()).await), expected, "stored");
        assert_eq!(json!(pushed(&mut rx)), expected, "announced");
    }
}

fn edited(m: &t::Message, stamp: i32) -> e::Update {
    let mut m = m.clone();
    m.message = format!("edited at {stamp}");
    edit(m, stamp)
}

/// No edit removes or replaces an origin. It adds what the row lacks.
async fn an_edit_keeps_and_completes_the_origin(db: Database) {
    let cfg = config(&[]);
    let mut l = Listener::open(db.clone(), cfg.for_account(1).unwrap(), 100)
        .await
        .unwrap();
    let account = l.account_id();
    let mut post = header(Some(CHANNEL), None);
    post.channel_post = Some(42);
    let origin = json!({"chat_id":CHANNEL,"message_id":42});
    let messages = [
        sent(1, header(Some(7), None)),
        sent(2, header(None, Some("Hidden Sender"))),
        sent(3, post),
        // Nothing names this one until later.
        sent(4, header(Some(21), None)),
        sent(5, header(Some(22), None)),
    ];
    let people = vec![person(7, "Test Author")];
    let first = messages.iter().cloned().map(new).collect();
    l.apply(
        &mut Offline,
        &with(first, people, vec![channel("Test Channel")]),
    )
    .await
    .unwrap();
    let rows = |fourth: Value, fifth: Value| {
        json!([
            [1, 7, "Test Author", null],
            [2, null, "Hidden Sender", null],
            [3, CHANNEL, "Test Channel", origin],
            [4, 21, fourth, null],
            [5, 22, fifth, null]
        ])
    };
    let before = rows(Value::Null, Value::Null);
    assert_eq!(json!(stored(&db, account).await), before);

    // The edits carry no person and no chat.
    let edits = |stamp| messages.iter().map(|m| edited(m, stamp)).collect();
    l.apply(&mut Offline, &batch(edits(50))).await.unwrap();
    assert_eq!(l.stats().edits_applied, 5);
    assert_eq!(json!(stored(&db, account).await), before);

    // This account has a chat with one of them now, and an update names the
    // other one. The names that were stored first stay.
    run(&db, chats(account)).await;
    let renamed = vec![person(7, "New Name"), person(22, "Named Later")];
    let again = with(edits(60), renamed, vec![channel("New Title")]);
    l.apply(&mut Offline, &again).await.unwrap();
    let after = rows(json!("Own Contact"), json!("Named Later"));
    assert_eq!(json!(stored(&db, account).await), after);

    // An earlier release stored neither the id nor the names.
    run(
        &db,
        "UPDATE messages SET forward_from_id=NULL,raw_data='{\"entities\": []}'".into(),
    )
    .await;
    let known = with(
        edits(70),
        vec![person(7, "Test Author"), person(22, "Named Later")],
        vec![channel("Test Channel")],
    );
    l.apply(&mut Offline, &known).await.unwrap();
    assert_eq!(json!(stored(&db, account).await), after);

    // The same new message again changes no name, also when the chat has another one.
    let same = messages.iter().cloned().map(new).collect();
    l.apply(
        &mut Offline,
        &with(same, vec![person(7, "New Name")], vec![]),
    )
    .await
    .unwrap();
    assert_eq!(json!(stored(&db, account).await), after);
}

macro_rules! on_both {
    ($($scenario:ident)*) => {
        mod sqlite {
            use super::*;
            $(#[tokio::test]
            async fn $scenario() {
                let db = Database::connect("sqlite::memory:").await.unwrap();
                db.migrate().await.unwrap();
                super::$scenario(db).await;
            })*
        }
        #[cfg(unix)]
        mod postgres_forwards {
            use super::*;
            $(#[tokio::test]
            #[ignore = "needs initdb, pg_ctl and pg_trgm"]
            async fn $scenario() {
                let (_cluster, db) = postgres::cluster().await;
                super::$scenario(db).await;
            })*
        }
    };
}
on_both! {
    a_person_in_the_update
    a_hidden_person
    a_blank_hidden_name
    a_channel_post
    a_closed_channel
    a_saved_message
    a_name_with_a_nul
    an_unnamed_forward_in_a_plain_private_chat
    only_the_own_chats_name_an_origin
    an_edit_keeps_and_completes_the_origin
}
