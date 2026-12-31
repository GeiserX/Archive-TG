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

/// Every edit event, without the chat it is for.
fn edits(rx: &mut tokio::sync::broadcast::Receiver<Value>) -> Vec<Value> {
    std::iter::from_fn(|| rx.try_recv().ok())
        .filter(|event| event["type"] == "edit")
        .map(|mut event| {
            let mut data = event["data"].take();
            data.as_object_mut().unwrap().remove("chat_id");
            data
        })
        .collect()
}

async fn versions(db: &Database) -> i64 {
    const COUNT: &str = "SELECT count(*) FROM message_versions";
    match db {
        Database::Sqlite(p) => sqlx::query_scalar(COUNT).fetch_one(p).await,
        Database::Postgres(p) => sqlx::query_scalar(COUNT).fetch_one(p).await,
    }
    .unwrap()
}

fn post(message: i32) -> t::MessageFwdHeader {
    let mut header = header(Some(CHANNEL), None);
    header.channel_post = Some(message);
    header
}

/// The origin that was stored first wins over any other one that the same
/// message brings later. An open page gets the stored one too.
async fn a_duplicate_keeps_and_shows_the_first_origin(db: Database) {
    let cfg = config(&[]);
    let mut l = Listener::open(db.clone(), cfg.for_account(1).unwrap(), 100)
        .await
        .unwrap();
    let account = l.account_id();
    let first = [
        post(42),
        header(Some(7), None),
        header(Some(7), None),
        header(Some(22), None),
        header(None, Some("Hidden Sender")),
        header(Some(CHANNEL), None),
    ];
    let send = |headers: [t::MessageFwdHeader; 6]| {
        let messages = (1..).zip(headers).map(|(id, h)| new(sent(id, h)));
        messages.collect::<Vec<_>>()
    };
    let named = with(
        send(first),
        vec![person(7, "Test Author")],
        vec![channel("Test Channel")],
    );
    l.apply(&mut Offline, &named).await.unwrap();
    let origin = json!({"chat_id":CHANNEL,"message_id":42});
    let rows = |fourth: Value, sixth: Value| {
        json!([
            [1, CHANNEL, "Test Channel", origin],
            [2, 7, "Test Author", null],
            [3, 7, "Test Author", null],
            [4, 22, fourth, null],
            [5, null, "Hidden Sender", null],
            [6, CHANNEL, "Test Channel", sixth]
        ])
    };
    let before = rows(Value::Null, Value::Null);
    assert_eq!(json!(stored(&db, account).await), before);

    // Another message of the channel, a new name, another person, a first
    // name, another hidden name and a first origin.
    let again = [
        post(43),
        header(Some(7), None),
        header(Some(8), None),
        header(Some(22), None),
        header(None, Some("Other Sender")),
        post(44),
    ];
    let people = vec![
        person(7, "New Name"),
        person(8, "Another Person"),
        person(22, "Named Later"),
    ];
    let again = with(send(again), people, vec![channel("New Title")]);
    let mut rx = l.subscribe();
    l.apply(&mut Offline, &again).await.unwrap();
    let after = rows(
        json!("Named Later"),
        json!({"chat_id":CHANNEL,"message_id":44}),
    );
    assert_eq!(json!(stored(&db, account).await), after, "stored");
    assert_eq!(json!(pushed(&mut rx)), after, "announced");

    // And without any of it.
    let bare = (1..=6).map(|id| {
        let mut m = sent(id, header(None, None));
        m.fwd_from = None;
        new(m)
    });
    l.apply(&mut Offline, &batch(bare.collect())).await.unwrap();
    assert_eq!(json!(stored(&db, account).await), after, "stored");
    assert_eq!(json!(pushed(&mut rx)), after, "announced");
}

/// Forgets every source, as an earlier release stored these messages.
const NOTHING: &str = "UPDATE messages SET forward_from_id=NULL,raw_data='{\"entities\": []}'";

fn forwards() -> [t::Message; 3] {
    [
        sent(1, post(42)),
        sent(2, header(None, Some("Hidden Sender"))),
        sent(3, header(Some(7), None)),
    ]
}

/// The event of an edit that adds the source of one of [forwards].
fn adds(id: usize, text: &str, date: Value, more: Value) -> Value {
    let sources = [
        json!({"forward_from_id":CHANNEL,"forward_from_name":"Test Channel",
            "forward_origin":{"chat_id":CHANNEL,"message_id":42}}),
        json!({"forward_from_name":"Hidden Sender"}),
        json!({"forward_from_id":7,"forward_from_name":"Test Author"}),
    ];
    let mut event = json!({"message_id":id,"new_text":text,"edit_date":date,"edit_hide":0});
    let fields = event.as_object_mut().unwrap();
    fields.extend(more.as_object().unwrap().clone());
    fields.extend(sources[id - 1].as_object().unwrap().clone());
    event
}

/// The updates with the names of the sources of [forwards].
fn naming(updates: impl Iterator<Item = e::Update>) -> UpdateAndPeers {
    with(
        updates.collect(),
        vec![person(7, "Test Author")],
        vec![channel("Test Channel")],
    )
}

/// An edit that brings only the source is no edit. The event says so, and no
/// version is kept.
async fn an_origin_alone_is_shown_but_is_no_edit(db: Database) {
    let cfg = config(&[]);
    let mut l = Listener::open(db.clone(), cfg.for_account(1).unwrap(), 100)
        .await
        .unwrap();
    let account = l.account_id();
    let first = naming(forwards().into_iter().map(new));
    l.apply(&mut Offline, &first).await.unwrap();
    let complete = stored(&db, account).await;
    let mut rx = l.subscribe();

    // Telegram also sends an edit when only a counter or a button changed.
    run(&db, NOTHING.into()).await;
    let same = naming(forwards().into_iter().map(|m| edit(m, 50)));
    l.apply(&mut Offline, &same).await.unwrap();
    assert_eq!(stored(&db, account).await, complete);
    let only = |id| {
        let more = json!({"metadata_only":true});
        adds(id, "passed on", Value::Null, more)
    };
    assert_eq!(json!(edits(&mut rx)), json!([only(1), only(2), only(3)]));

    // The same again adds nothing, so nobody is told.
    l.apply(&mut Offline, &same).await.unwrap();
    assert_eq!(json!(edits(&mut rx)), json!([]));

    // One missing part is enough. The event has the others too.
    for part in [
        "forward_from_id=NULL",
        "raw_data='{\"entities\": [], \"forward_from_name\": \"Test Channel\"}'",
        "raw_data='{\"entities\": [], \"forward_origin\": {\"chat_id\": -1000000000025, \"message_id\": 42}}'",
    ] {
        run(&db, format!("UPDATE messages SET {part} WHERE id=1")).await;
        l.apply(&mut Offline, &same).await.unwrap();
        assert_eq!(stored(&db, account).await, complete, "{part}");
        assert_eq!(json!(edits(&mut rx)), json!([only(1)]), "{part}");
    }
    assert_eq!((versions(&db).await, l.stats().edits_applied), (0, 0));
}

/// One event tells the new text and the source that came with it.
async fn an_edit_shows_the_origin_it_adds(db: Database) {
    let cfg = config(&[]);
    let mut l = Listener::open(db.clone(), cfg.for_account(1).unwrap(), 100)
        .await
        .unwrap();
    let account = l.account_id();
    let first = naming(forwards().into_iter().map(new));
    l.apply(&mut Offline, &first).await.unwrap();
    let complete = stored(&db, account).await;
    let mut rx = l.subscribe();

    run(&db, NOTHING.into()).await;
    let texts = |stamp| naming(forwards().into_iter().map(move |m| edited(&m, stamp)));
    l.apply(&mut Offline, &texts(60)).await.unwrap();
    assert_eq!(stored(&db, account).await, complete);
    let both = |id| {
        let date = json!("1970-01-01T00:01:00");
        adds(id, "edited at 60", date, json!({"entities":null}))
    };
    assert_eq!(json!(edits(&mut rx)), json!([both(1), both(2), both(3)]));
    assert_eq!((versions(&db).await, l.stats().edits_applied), (3, 3));

    // An edit that adds no source says nothing about it.
    l.apply(&mut Offline, &texts(70)).await.unwrap();
    let later = edits(&mut rx);
    assert_eq!(later.len(), 3);
    for event in later {
        assert_eq!(event["new_text"], "edited at 70");
        let mut told = event.as_object().unwrap().keys();
        assert!(!told.any(|key| key.starts_with("forward") || key == "metadata_only"));
    }
    assert_eq!((versions(&db).await, l.stats().edits_applied), (6, 6));
}

/// Without a version the old text stays, but the source is stored and shown.
async fn a_held_edit_still_shows_the_origin_it_adds(db: Database) {
    let cfg = config(&[]);
    let mut l = Listener::open(db.clone(), cfg.for_account(1).unwrap(), 100)
        .await
        .unwrap();
    let m = sent(1, header(None, Some("Hidden Sender")));
    let mut plain = m.clone();
    plain.fwd_from = None;
    l.apply(&mut Offline, &batch(vec![new(plain)]))
        .await
        .unwrap();
    let mut rx = l.subscribe();
    run(&db, "ALTER TABLE message_versions RENAME TO away".into()).await;
    let update = batch(vec![edited(&m, 50)]);
    l.apply(&mut Offline, &update).await.unwrap();
    let account = l.account_id();
    assert_eq!(
        json!(stored(&db, account).await),
        json!([[1, null, "Hidden Sender", null]])
    );
    let expected = json!([{"message_id":1,"new_text":"passed on","edit_date":null,"edit_hide":0,
        "forward_from_name":"Hidden Sender","metadata_only":true}]);
    assert_eq!(json!(edits(&mut rx)), expected);
}

/// Counts what the writer for plain private messages asks its client.
#[derive(Default)]
struct Plain(std::sync::Mutex<Vec<i64>>);
impl Client for Plain {
    fn formatting(&self, message: &Message) -> ta_backup::Formatting {
        self.0.lock().unwrap().push(message.id);
        Default::default()
    }
    async fn dialogs(&mut self, _: bool) -> Result<Vec<User>> {
        panic!()
    }
    async fn history(&mut self, _: i64, _: i64) -> Result<()> {
        panic!()
    }
    fn history_observed_at(&self) -> chrono::NaiveDateTime {
        unreachable!("a listener never returns history rows")
    }
    async fn next_message(&mut self) -> Result<Option<Message>> {
        panic!()
    }
    async fn pinned(&mut self, _: i64, _: usize) -> Result<Vec<i64>> {
        panic!()
    }
    async fn folders(&mut self) -> Result<Vec<Folder>> {
        panic!()
    }
    async fn download(&mut self, _: i64, _: i64, _: &Document) -> Result<Vec<u8>> {
        panic!()
    }
}

/// A header that names no source is stored as a backup stores it: without any
/// mark. But the message is a forward, so it is not a plain one.
async fn a_forward_without_a_source_is_no_plain_message(db: Database) {
    let cfg = config(&[]);
    let mut l = Listener::open(db.clone(), cfg.for_account(1).unwrap(), 100)
        .await
        .unwrap();
    let mut rx = l.subscribe();
    let message = |id, header: Option<t::MessageFwdHeader>| {
        let mut m = msg(7, id, "passed on");
        m.from_id = Some(peer(7));
        m.fwd_from = header.map(Into::into);
        new(m)
    };
    let updates = vec![
        message(1, Some(header(None, Some("   ")))),
        message(2, Some(header(None, None))),
        // The control: this one is plain.
        message(3, None),
    ];
    let mut client = Plain::default();
    let envelope = with(updates, vec![person(7, "Test Author")], vec![]);
    l.apply(&mut client, &envelope).await.unwrap();
    let expected = json!([
        [1, null, null, null],
        [2, null, null, null],
        [3, null, null, null]
    ]);
    assert_eq!(json!(stored(&db, l.account_id()).await), expected, "stored");
    assert_eq!(json!(pushed(&mut rx)), expected, "announced");
    assert_eq!(*client.0.lock().unwrap(), [3], "plain messages");
}

/// An earlier release left a cut text without the source of its forward. The
/// rest of the text brings the source, and the open pages get it.
#[tokio::test]
async fn the_rest_of_a_cut_text_shows_the_origin_it_adds() {
    let cfg = config(&[]);
    let (mut l, p) = setup(&cfg).await;
    let forward = |text, part| {
        let mut m = files::rich(2, text, part, None);
        m.fwd_from = Some(header(None, Some("Hidden Sender")).into());
        m
    };
    let mut files = files::Slow::new(0);
    files.texts = vec![forward("The north lot", false)];
    let feed = [vec![new(forward("The north", true))]];
    files::beside(&mut l, &files, feed, files.starts(1)).await;
    drop(l);
    sqlx::query("UPDATE messages SET raw_data=json_remove(raw_data,'$.forward_from_name')")
        .execute(&p)
        .await
        .unwrap();
    files.permits.add_permits(1);
    let db = Database::Sqlite(p.clone());
    let mut l = Listener::open(db.clone(), cfg.for_account(1).unwrap(), 100)
        .await
        .unwrap();
    let mut rx = l.subscribe();
    let shown = async {
        let event = tokio::time::timeout(std::time::Duration::from_secs(10), rx.recv());
        event.await.expect("an event").unwrap()
    };
    let event = files::beside(&mut l, &files, [], shown).await;
    assert_eq!(
        event,
        json!({"type":"edit","account_id":1,"data":{"chat_id":7,"message_id":2,
            "new_text":"The north lot","edit_date":null,"edit_hide":0,
            "forward_from_name":"Hidden Sender","metadata_only":true}})
    );
    assert_eq!(
        json!(stored(&db, 1).await),
        json!([[2, null, "Hidden Sender", null]])
    );
    assert_eq!(versions(&db).await, 0);
}

/// The first of these lacks the name and the origin message of its source, the
/// second one its origin message, and the third one its name.
fn with_gaps() -> [t::Message; 3] {
    let mut saved = header(Some(7), None);
    saved.saved_from_peer = Some(peer(7));
    saved.saved_from_msg_id = Some(70);
    [
        sent(1, header(Some(7), None)),
        sent(2, header(Some(7), Some("Test Author"))),
        sent(3, saved),
    ]
}

/// The same messages, but from another person, with a name and an origin message.
fn from_another() -> [t::Message; 3] {
    [1, 2, 3].map(|id| {
        let mut other = header(Some(8), Some("Another Person"));
        other.saved_from_peer = Some(peer(8));
        other.saved_from_msg_id = Some(77);
        sent(id, other)
    })
}

/// The stored rows of [with_gaps].
fn gaps() -> Value {
    json!([
        [1, 7, null, null],
        [2, 7, "Test Author", null],
        [3, 7, null, {"chat_id":7,"message_id":70}]
    ])
}

/// What one source lacks is never filled in with a part of another one.
async fn a_duplicate_from_another_origin_fills_no_gap(db: Database) {
    let cfg = config(&[]);
    let mut l = Listener::open(db.clone(), cfg.for_account(1).unwrap(), 100)
        .await
        .unwrap();
    let account = l.account_id();
    let first = batch(with_gaps().map(new).into());
    l.apply(&mut Offline, &first).await.unwrap();
    assert_eq!(json!(stored(&db, account).await), gaps());

    let (mut rx, mut told) = (l.subscribe(), l.subscribe());
    let again = batch(from_another().map(new).into());
    l.apply(&mut Offline, &again).await.unwrap();
    assert_eq!(json!(stored(&db, account).await), gaps(), "stored");
    assert_eq!(json!(pushed(&mut rx)), gaps(), "announced");
    assert_eq!(json!(edits(&mut told)), json!([]));
}

/// An edit follows the same rule, with a new text and without one.
async fn an_edit_from_another_origin_fills_no_gap(db: Database) {
    let cfg = config(&[]);
    let mut l = Listener::open(db.clone(), cfg.for_account(1).unwrap(), 100)
        .await
        .unwrap();
    let account = l.account_id();
    let first = batch(with_gaps().map(new).into());
    l.apply(&mut Offline, &first).await.unwrap();
    let mut rx = l.subscribe();

    let same = batch(from_another().map(|m| edit(m, 50)).into());
    l.apply(&mut Offline, &same).await.unwrap();
    assert_eq!(json!(stored(&db, account).await), gaps(), "same text");
    assert_eq!(json!(edits(&mut rx)), json!([]));

    let texts = batch(from_another().map(|m| edited(&m, 60)).into());
    l.apply(&mut Offline, &texts).await.unwrap();
    assert_eq!(json!(stored(&db, account).await), gaps(), "new text");
    let expected = [1, 2, 3].map(|id| {
        json!({"message_id":id,"new_text":"edited at 60","edit_date":"1970-01-01T00:01:00",
            "edit_hide":0,"entities":null})
    });
    assert_eq!(json!(edits(&mut rx)), json!(expected));
}

/// A page ignores a new message that it shows already. So the source that a
/// duplicate adds also goes out alone, and that is no edit.
async fn a_duplicate_tells_open_pages_the_origin_it_adds(db: Database) {
    let cfg = config(&[]);
    let mut l = Listener::open(db.clone(), cfg.for_account(1).unwrap(), 100)
        .await
        .unwrap();
    let account = l.account_id();
    let same = naming(forwards().into_iter().map(new));
    l.apply(&mut Offline, &same).await.unwrap();
    let complete = stored(&db, account).await;
    let (mut rx, mut told) = (l.subscribe(), l.subscribe());
    let only = |id| {
        let more = json!({"metadata_only":true});
        adds(id, "passed on", Value::Null, more)
    };

    run(&db, NOTHING.into()).await;
    l.apply(&mut Offline, &same).await.unwrap();
    assert_eq!(stored(&db, account).await, complete);
    assert_eq!(pushed(&mut rx), complete);
    assert_eq!(json!(edits(&mut told)), json!([only(1), only(2), only(3)]));

    // The same again adds nothing.
    l.apply(&mut Offline, &same).await.unwrap();
    assert_eq!(pushed(&mut rx), complete);
    assert_eq!(json!(edits(&mut told)), json!([]));

    // One missing part is enough. The event has the others too.
    for part in [
        "forward_from_id=NULL",
        "raw_data='{\"entities\": [], \"forward_from_name\": \"Test Channel\"}'",
        "raw_data='{\"entities\": [], \"forward_origin\": {\"chat_id\": -1000000000025, \"message_id\": 42}}'",
    ] {
        run(&db, format!("UPDATE messages SET {part} WHERE id=1")).await;
        l.apply(&mut Offline, &same).await.unwrap();
        assert_eq!(stored(&db, account).await, complete, "{part}");
        assert_eq!(json!(edits(&mut told)), json!([only(1)]), "{part}");
    }
    assert_eq!((versions(&db).await, l.stats().edits_applied), (0, 0));

    // A duplicate can fill an empty text too. The event has the stored text.
    run(&db, NOTHING.into()).await;
    run(&db, "UPDATE messages SET text='' WHERE id=1".into()).await;
    l.apply(&mut Offline, &same).await.unwrap();
    assert_eq!(stored(&db, account).await, complete);
    assert_eq!(json!(edits(&mut told)), json!([only(1), only(2), only(3)]));
}

/// The rest of a cut text can also bring the id of a source that no chat of
/// this account named before.
async fn a_cut_text_gets_its_origin(db: Database, own: bool) {
    let cfg = config(&[]);
    let scope = || cfg.for_account(1).unwrap();
    let other = Listener::open(db.clone(), scope(), 200).await.unwrap();
    let mut l = Listener::open(db.clone(), scope(), 100).await.unwrap();
    let (account, stranger) = (l.account_id(), other.account_id());
    assert_ne!(account, stranger);
    let forward = |text, part| {
        let mut m = files::rich(2, text, part, None);
        m.fwd_from = Some(header(Some(21), None).into());
        m
    };
    let mut files = files::Slow::new(0);
    files.texts = vec![forward("The north lot", false)];
    let feed = [vec![new(forward("The north", true))]];
    files::beside(&mut l, &files, feed, files.starts(1)).await;
    drop(l);
    // An earlier release did not store the id.
    run(&db, "UPDATE messages SET forward_from_id=NULL".into()).await;
    run(&db, USERS.into()).await;
    run(&db, chats(if own { account } else { stranger })).await;

    files.permits.add_permits(1);
    let mut l = Listener::open(db.clone(), scope(), 100).await.unwrap();
    assert_eq!(l.account_id(), account);
    let mut rx = l.subscribe();
    let shown = async {
        let event = tokio::time::timeout(std::time::Duration::from_secs(10), rx.recv());
        event.await.expect("an event").unwrap()
    };
    let event = files::beside(&mut l, &files, [], shown).await;
    let mut data = json!({"chat_id":7,"message_id":2,"new_text":"The north lot",
        "edit_date":null,"edit_hide":0,"forward_from_id":21,"metadata_only":true});
    let mut name = Value::Null;
    if own {
        name = json!("Own Contact");
        data["forward_from_name"] = name.clone();
    }
    assert_eq!(
        event,
        json!({"type":"edit","account_id":account,"data":data})
    );
    assert_eq!(
        json!(stored(&db, account).await),
        json!([[2, 21, name, null]])
    );
}

async fn the_rest_of_a_cut_text_names_its_origin_from_the_own_chats(db: Database) {
    a_cut_text_gets_its_origin(db, true).await;
}

async fn the_rest_of_a_cut_text_takes_no_name_from_another_account(db: Database) {
    a_cut_text_gets_its_origin(db, false).await;
}

/// The media folder is looked at after the edit is committed. If that fails,
/// the next try finds nothing to change. So the events go out in the first one.
async fn an_edit_shows_its_origin_when_the_media_check_fails(db: Database) {
    // What the listener asks about downloaded files has no answer.
    let (fail, repair) = match &db {
        Database::Sqlite(_) => (
            "INSERT INTO media(account_id,id,file_path,downloaded) VALUES(1,x'ff','lost',1)",
            "DELETE FROM media WHERE downloaded=1",
        ),
        // The save needs the table, so it goes away when the save commits.
        Database::Postgres(_) => (
            "CREATE FUNCTION away() RETURNS trigger LANGUAGE plpgsql AS
             'BEGIN ALTER TABLE IF EXISTS media RENAME TO away; RETURN NULL; END';
             CREATE CONSTRAINT TRIGGER away AFTER UPDATE ON messages
             DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION away()",
            "ALTER TABLE away RENAME TO media; DROP FUNCTION away CASCADE",
        ),
    };
    let temp = tempfile::tempdir().unwrap();
    let cfg = config(&[("BACKUP_PATH", temp.path().to_str().unwrap())]);
    let mut l = Listener::open(db.clone(), cfg.for_account(1).unwrap(), 100)
        .await
        .unwrap();
    // Somebody runs the queue, so the file is not fetched in turn.
    let _downloads = l.file_downloads().unwrap();
    let forward = |file| {
        let mut m = doc(file);
        m.fwd_from = Some(header(None, Some("Hidden Sender")).into());
        m
    };
    l.apply(&mut Offline, &batch(vec![new(forward(100))]))
        .await
        .unwrap();
    run(
        &db,
        "UPDATE messages SET edit_date='1970-01-01 00:00:50.000000'".into(),
    )
    .await;
    let mut rx = l.subscribe();
    let mut told = vec![];
    // Each edit brings another file. The first one is not newer than the stored
    // message, so it changes neither the text nor the time.
    for (update, fails) in [
        (edit(forward(101), 50), true),
        (edited(&forward(102), 60), true),
        (edited(&forward(103), 70), false),
    ] {
        let update = batch(vec![update]);
        run(&db, NOTHING.into()).await;
        if fails {
            run(&db, fail.into()).await;
            assert!(l.apply(&mut Offline, &update).await.is_err());
            run(&db, repair.into()).await;
            told.push(edits(&mut rx));
        }
        l.apply(&mut Offline, &update).await.unwrap();
        told.push(edits(&mut rx));
    }
    for event in told.iter_mut().flatten() {
        event.as_object_mut().unwrap().remove("media");
    }
    let event = |text, date: &str, more| adds(2, text, json!(date), more);
    let only = event("file", "1970-01-01T00:00:50", json!({"metadata_only":true}));
    let both = |text, date| event(text, date, json!({"entities":null}));
    let expected = json!([
        [only],
        [],
        [both("edited at 60", "1970-01-01T00:01:00")],
        [],
        [both("edited at 70", "1970-01-01T00:01:10")]
    ]);
    assert_eq!(json!(told), expected);
    let source = json!([[2, null, "Hidden Sender", null]]);
    assert_eq!(json!(stored(&db, l.account_id()).await), source);
}

/// The rest of a cut text follows the same rule as an edit.
async fn the_rest_of_a_cut_text_from_another_origin_fills_no_gap(db: Database) {
    let cfg = config(&[]);
    let mut l = Listener::open(db.clone(), cfg.for_account(1).unwrap(), 100)
        .await
        .unwrap();
    let account = l.account_id();
    let forward = |text, part, header: t::MessageFwdHeader| {
        let mut m = files::rich(2, text, part, Some(50));
        m.fwd_from = Some(header.into());
        m
    };
    let mut other = header(Some(8), Some("Another Person"));
    other.saved_from_peer = Some(peer(8));
    other.saved_from_msg_id = Some(77);
    let mut files = files::Slow::new(0);
    files.texts = vec![forward("The north lot", false, other)];
    let mut first = forward("The", false, header(Some(7), None));
    first.edit_date = None;
    let cut = forward("The north", true, header(Some(7), None));
    let feed = [vec![new(first)], vec![edit(cut, 50)]];
    let mut rx = l.subscribe();
    let shown = async {
        files.starts(1).await;
        let before = (stored(&db, account).await, edits(&mut rx).len());
        files.permits.add_permits(1);
        let event = tokio::time::timeout(std::time::Duration::from_secs(10), rx.recv());
        (before, event.await.expect("an event").unwrap())
    };
    let (before, event) = files::beside(&mut l, &files, feed, shown).await;
    let row = json!([[2, 7, null, null]]);
    assert_eq!(json!(before), json!([row, 1]));
    assert_eq!(json!(stored(&db, account).await), row, "stored");
    assert_eq!(
        event,
        json!({"type":"edit","account_id":account,"data":{"chat_id":7,"message_id":2,
            "new_text":"The north lot","edit_date":"1970-01-01T00:00:50","edit_hide":0,
            "entities":null}})
    );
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
    a_duplicate_keeps_and_shows_the_first_origin
    an_origin_alone_is_shown_but_is_no_edit
    an_edit_shows_the_origin_it_adds
    a_held_edit_still_shows_the_origin_it_adds
    a_forward_without_a_source_is_no_plain_message
    a_duplicate_from_another_origin_fills_no_gap
    an_edit_from_another_origin_fills_no_gap
    a_duplicate_tells_open_pages_the_origin_it_adds
    the_rest_of_a_cut_text_names_its_origin_from_the_own_chats
    the_rest_of_a_cut_text_takes_no_name_from_another_account
    an_edit_shows_its_origin_when_the_media_check_fails
    the_rest_of_a_cut_text_from_another_origin_fills_no_gap
}
