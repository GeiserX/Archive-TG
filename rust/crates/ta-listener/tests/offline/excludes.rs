// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[path = "../../../../ci/capture_exclusions.rs"]
mod capture_exclusions;

async fn count(db: &Database, sql: &'static str) -> i64 {
    match db {
        Database::Sqlite(p) => sqlx::query_scalar(sql).fetch_one(p).await.unwrap(),
        Database::Postgres(p) => sqlx::query_scalar(sql).fetch_one(p).await.unwrap(),
    }
}

async fn run(db: &Database, sql: &'static str) {
    match db {
        Database::Sqlite(p) => sqlx::query(sql).execute(p).await.map(drop),
        Database::Postgres(p) => sqlx::query(sql).execute(p).await.map(drop),
    }
    .unwrap();
}

const FOLLOWED: &str =
    "INSERT INTO metadata(key,value) VALUES('followed_migrations','[-1000000000008]')";

pub(super) async fn stored_exclusions(db: Database) {
    let base = config(&[]);
    Listener::open(db.clone(), base.for_account(1).unwrap(), 100)
        .await
        .unwrap();
    capture_exclusions::seed(&db).await;
    let mut mismatches = Vec::new();
    for (i, (cfg, chat, expected, label)) in capture_exclusions::cases().into_iter().enumerate() {
        let mut listener = Listener::open(db.clone(), cfg.for_account(1).unwrap(), 100)
            .await
            .unwrap();
        listener
            .apply(
                &mut Offline,
                &batch(vec![new(msg(chat, 100 + i as i32, "live"))]),
            )
            .await
            .unwrap();
        if (listener.stats().new_messages_saved == 1) != expected {
            mismatches.push(label);
        }
    }
    assert!(
        mismatches.is_empty(),
        "listener differs from backup for {} cases: {:?}",
        mismatches.len(),
        mismatches.first()
    );
    assert_eq!(
        count(&db, "SELECT count(*) FROM messages WHERE text='original'").await,
        8
    );

    // A channel update with no peer info and even an exact include must
    // respect the archived type. An edit must not backfill a missing row.
    let channel = -1_000_000_000_009;
    let cfg = config(&[
        ("CHANNELS_EXCLUDE_CHAT_IDS", "-1000000000009"),
        ("GLOBAL_INCLUDE_CHAT_IDS", "-1000000000009"),
        ("LISTEN_DELETIONS", "true"),
        ("DELETION_MODE", "hard"),
        ("EXCLUDE_DELETE_EXISTING", "true"),
    ]);
    let mut listener = Listener::open(db.clone(), cfg.for_account(1).unwrap(), 100)
        .await
        .unwrap();
    let deletion = t::UpdateDeleteChannelMessages {
        channel_id: 9,
        messages: vec![5],
        pts: 4,
        pts_count: 1,
    };
    listener
        .apply(
            &mut Offline,
            &batch(vec![
                edit(msg(channel, 1, "changed"), 100),
                edit(msg(channel, 3, "missing"), 100),
                deletion.into(),
            ]),
        )
        .await
        .unwrap();
    assert_eq!(listener.stats().edits_received, 0);
    assert_eq!(listener.stats().deletions_applied, 0);
    assert_eq!(
        count(&db, "SELECT count(*) FROM messages WHERE text='original'").await,
        8
    );
    assert_eq!(
        count(&db, "SELECT count(*) FROM messages WHERE id=3").await,
        0
    );
}

#[tokio::test]
async fn stored_exclusions_sqlite() {
    let db = Database::connect("sqlite::memory:").await.unwrap();
    db.migrate().await.unwrap();
    stored_exclusions(db).await;
}

#[tokio::test]
async fn stored_exclusions_reload_from_original_lists_and_keep_other_stored_chats() {
    let cfg = config(&[
        ("CHAT_TYPES", "channels"),
        ("GROUPS_INCLUDE_CHAT_IDS", "-12"),
        ("GLOBAL_EXCLUDE_CHAT_IDS", "7"),
    ]);
    let (mut listener, pool) = setup(&cfg).await;
    sqlx::query("INSERT INTO chats(account_id,id,type,ref,last_synced_message_id) VALUES(1,-7,'group','a',0),(1,-8,'group','b',0),(1,8,'private','c',0)").execute(&pool).await.unwrap();
    listener.reload_scope().await.unwrap();
    listener
        .apply(
            &mut Offline,
            &batch(vec![
                new(msg(-7, 1, "excluded")),
                new(msg(-8, 2, "other group")),
                new(msg(8, 3, "private")),
            ]),
        )
        .await
        .unwrap();
    assert_eq!(
        scalar(&pool, "SELECT COUNT(*) FROM messages WHERE chat_id=-7").await,
        0
    );
    assert_eq!(scalar(&pool, "SELECT COUNT(*) FROM messages").await, 2);

    // The exact id now exists. The formerly unique alias must be released.
    sqlx::query("INSERT INTO chats(account_id,id,type,ref,last_synced_message_id) VALUES(1,7,'private','d',0)").execute(&pool).await.unwrap();
    listener.reload_scope().await.unwrap();
    listener
        .apply(
            &mut Offline,
            &batch(vec![new(msg(-7, 4, "allowed")), new(msg(7, 5, "excluded"))]),
        )
        .await
        .unwrap();
    assert_eq!(
        scalar(&pool, "SELECT COUNT(*) FROM messages WHERE chat_id=-7").await,
        1
    );
    assert_eq!(
        scalar(&pool, "SELECT COUNT(*) FROM messages WHERE chat_id=7").await,
        0
    );
}

#[tokio::test]
async fn first_contact_keeps_the_written_include_after_reload() {
    for list in ["GLOBAL_INCLUDE_CHAT_IDS", "PRIVATE_INCLUDE_CHAT_IDS"] {
        let cfg = config(&[(list, "7")]);
        let (mut listener, pool) = setup(&cfg).await;
        sqlx::query("INSERT INTO chats(account_id,id,type,ref,last_synced_message_id) VALUES(1,-7,'group','existing',0)").execute(&pool).await.unwrap();
        listener.reload_scope().await.unwrap();
        listener
            .apply(&mut Offline, &batch(vec![new(msg(7, 1, "first contact"))]))
            .await
            .unwrap();
        assert_eq!(
            scalar(&pool, "SELECT count(*) FROM messages WHERE chat_id=7").await,
            1,
            "{list} must still admit user 7"
        );
    }
}

#[tokio::test]
async fn first_contact_service_cannot_create_an_excluded_chat_from_a_folder() {
    let cfg = config(&[
        ("GLOBAL_INCLUDE_FOLDER_IDS", "1"),
        ("GLOBAL_EXCLUDE_CHAT_IDS", "-11"),
    ]);
    cfg.for_account(1)
        .unwrap()
        .update_folder_resolved_chat_ids(ta_config::FolderIncludeSnapshot {
            global_ids: [-11].into(),
            ..Default::default()
        });
    let (mut listener, pool) = setup(&cfg).await;
    let mut service = rename_and_pin();
    service.0.truncate(1);
    listener.apply(&mut Offline, &service).await.unwrap();
    assert_eq!(
        (
            scalar(&pool, "SELECT count(*) FROM chats").await,
            scalar(&pool, "SELECT count(*) FROM messages").await
        ),
        (0, 0)
    );
}

fn room(id: i64, title: &str) -> e::Chat {
    t::Chat {
        creator: false,
        left: false,
        deactivated: false,
        call_active: false,
        call_not_empty: false,
        noforwards: false,
        id,
        title: title.into(),
        photo: e::ChatPhoto::Empty,
        participants_count: 7,
        date: 3,
        version: 1,
        migrated_to: None,
        admin_rights: None,
        default_banned_rights: None,
    }
    .into()
}

fn person(id: i64, first: &str, last: &str) -> e::User {
    let mut u = names::user(id, first);
    u.last_name = Some(last.into());
    u.into()
}

fn known(updates: Vec<e::Update>, users: Vec<e::User>, chats: Vec<e::Chat>) -> UpdateAndPeers {
    let (updates, ..) = batch(updates);
    (updates, users, chats)
}

async fn chats_of(p: &SqlitePool) -> Vec<i64> {
    sqlx::query_scalar("SELECT DISTINCT chat_id FROM messages ORDER BY chat_id")
        .fetch_all(p)
        .await
        .unwrap()
}

#[tokio::test]
async fn new_chats_pass_the_title_patterns() {
    for (env, expected) in [
        (
            vec![("EXCLUDE_CHAT_TITLE_PATTERNS", "gallery-dl*,ann lee")],
            vec![-12, 8],
        ),
        (
            vec![
                ("INCLUDE_CHAT_TITLE_PATTERNS", "gallery-dl*,ann lee"),
                ("CHAT_TYPES", "channels"),
            ],
            vec![-11, 7],
        ),
        (
            vec![
                ("INCLUDE_CHAT_TITLE_PATTERNS", "*"),
                ("EXCLUDE_CHAT_TITLE_PATTERNS", "ann*"),
            ],
            vec![-12, -11, 8],
        ),
        (
            vec![
                ("CHAT_IDS", "7"),
                ("INCLUDE_CHAT_TITLE_PATTERNS", "gallery*"),
                ("EXCLUDE_CHAT_TITLE_PATTERNS", "ann*"),
            ],
            vec![7],
        ),
    ] {
        let cfg = config(&env);
        let (mut l, p) = setup(&cfg).await;
        let updates = known(
            vec![
                new(msg(-11, 1, "a")),
                new(msg(-12, 2, "b")),
                new(msg(7, 3, "c")),
                new(msg(8, 4, "d")),
            ],
            vec![person(7, "Ann", "Lee"), person(8, "Bob", "Lee")],
            vec![room(11, "Gallery-DL cats"), room(12, "Room")],
        );
        l.apply(&mut Offline, &updates).await.unwrap();
        assert_eq!(chats_of(&p).await, expected, "{env:?}");
    }
}

/// A service message can be the first of a chat that only a pattern includes.
/// The chat is known from then on: a pin or a message without a title follows.
#[tokio::test]
async fn an_include_pattern_admits_a_first_service_message() {
    for (pattern, stored) in [("upd*", 1), ("other*", 0)] {
        let cfg = config(&[("INCLUDE_CHAT_TITLE_PATTERNS", pattern)]);
        let (mut l, p) = setup(&cfg).await;
        l.apply(&mut Offline, &rename_and_pin()).await.unwrap();
        l.apply(&mut Offline, &batch(vec![new(msg(-11, 89, "later"))]))
            .await
            .unwrap();
        let mut found = Vec::new();
        for sql in [
            "SELECT count(*) FROM messages WHERE id=88",
            "SELECT count(*) FROM messages WHERE id=88 AND is_pinned=1",
            "SELECT count(*) FROM messages WHERE id=89",
        ] {
            found.push(scalar(&p, sql).await);
        }
        assert_eq!(found, [stored; 3], "{pattern}: service, pin, later message");
    }
}

/// Only the rename, without the details of any peer.
fn renamed(chat: i64, title: &str) -> UpdateAndPeers {
    let mut updates = rename_and_pin();
    updates.0.truncate(1);
    let e::Update::NewMessage(update) = &mut updates.0[0].0 else {
        unreachable!()
    };
    let e::Message::Service(message) = &mut update.message else {
        unreachable!()
    };
    message.peer_id = msg(chat, 1, "").peer_id;
    message.action = t::MessageActionChatEditTitle {
        title: title.into(),
    }
    .into();
    updates
}

/// A supergroup's id does not tell its type, a basic group's does. In both,
/// the per-type lists admit nothing beside a global include, and a global
/// exclusion holds.
#[tokio::test]
async fn a_first_service_message_obeys_the_global_filters() {
    const GROUP: (&str, &str) = ("GROUPS_INCLUDE_CHAT_IDS", "-11,-1000000000011");
    let mut wrong = Vec::new();
    for (other, stored) in [
        (("INCLUDE_CHAT_TITLE_PATTERNS", "News*"), 0),
        (("GLOBAL_INCLUDE_CHAT_IDS", "-12"), 0),
        (("GLOBAL_INCLUDE_FOLDER_IDS", "1"), 0),
        (("GLOBAL_EXCLUDE_CHAT_IDS", "-11,-1000000000011"), 0),
        (("EXCLUDE_CHAT_TITLE_PATTERNS", "upd*"), 0),
        (("INCLUDE_CHAT_TITLE_PATTERNS", "upd*"), 1),
        (("GLOBAL_INCLUDE_CHAT_IDS", "-11,-1000000000011"), 1),
        (("CHAT_TYPES", "channels"), 1),
    ] {
        for chat in [-11, -1_000_000_000_011] {
            let cfg = config(&[GROUP, other]);
            let (mut l, p) = setup(&cfg).await;
            let updates = renamed(chat, "Updated");
            l.apply(&mut Offline, &updates).await.unwrap();
            let found = (
                scalar(&p, "SELECT count(*) FROM chats").await,
                scalar(&p, "SELECT count(*) FROM messages").await,
            );
            if found != (stored, stored) {
                wrong.push((other, chat, found));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

/// Only the title says whether media is skipped, so a rename is stored in both
/// directions, also when nothing else of the event is. It never adds a chat.
pub(super) async fn a_media_only_rename_is_stored(db: Database) {
    let temp = tempfile::tempdir().unwrap();
    let cfg = config(&[
        ("BACKUP_PATH", temp.path().to_str().unwrap()),
        ("SKIP_MEDIA_CHAT_TITLE_PATTERNS", "upd*"),
        ("LISTEN_CHAT_ACTIONS", "false"),
    ]);
    let open = || async {
        Listener::open(db.clone(), cfg.for_account(1).unwrap(), 100)
            .await
            .unwrap()
    };
    const DONE: &str = "SELECT count(*) FROM media WHERE chat_id=-11 AND downloaded=1";
    let mut l = open().await;
    l.apply(&mut Offline, &renamed(-11, "Updated"))
        .await
        .unwrap();
    assert_eq!(
        count(&db, "SELECT count(*) FROM chats WHERE id=-11").await,
        0,
        "a rename adds no chat"
    );
    let mut wrong = Vec::new();
    let mut id = 10;
    for (old, title, stored, downloads) in [
        (
            "Room",
            "Updated",
            "SELECT count(*) FROM chats WHERE id=-11 AND title='Updated'",
            0,
        ),
        (
            "Updated",
            "Room",
            "SELECT count(*) FROM chats WHERE id=-11 AND title='Room'",
            1,
        ),
    ] {
        let named = known(
            vec![new(msg(-11, id, "named"))],
            vec![],
            vec![room(11, old)],
        );
        l.apply(&mut Offline, &named).await.unwrap();
        id += 1;
        l.apply(&mut Offline, &renamed(-11, title)).await.unwrap();
        if count(&db, stored).await != 1 {
            wrong.push((title, "stored title"));
        }
        for step in ["same listener", "reload", "reopen"] {
            match step {
                "reload" => l.reload_scope().await.unwrap(),
                "reopen" => l = open().await,
                _ => {}
            }
            let before = count(&db, DONE).await;
            let mut m = doc(12345);
            m.id = id;
            m.peer_id = msg(-11, id, "").peer_id;
            id += 1;
            l.apply(&mut Offline, &batch(vec![new(m)])).await.unwrap();
            if count(&db, DONE).await - before != downloads {
                wrong.push((title, step));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

const DOWNLOADED: &str = "SELECT count(*) FROM media WHERE downloaded=1";

/// A message with a file, without the details of any peer.
fn file_in(chat: i64, id: i32) -> UpdateAndPeers {
    let mut m = doc(12345);
    m.id = id;
    m.peer_id = msg(chat, id, "").peer_id;
    batch(vec![new(m)])
}

/// A rename that is not stored itself can come before the chat has a row. The
/// message that creates the row stores the last title, so a restart keeps the
/// media decision. A row that another writer created keeps its own title, and
/// gets this one if it has none.
pub(super) async fn a_rename_before_the_first_row_is_kept(db: Database) {
    let temp = tempfile::tempdir().unwrap();
    let cfg = config(&[
        ("BACKUP_PATH", temp.path().to_str().unwrap()),
        ("SKIP_MEDIA_CHAT_TITLE_PATTERNS", "upd*"),
        ("LISTEN_CHAT_ACTIONS", "false"),
    ]);
    let open = || async {
        Listener::open(db.clone(), cfg.for_account(1).unwrap(), 100)
            .await
            .unwrap()
    };
    const NAMED: &str = "INSERT INTO chats(account_id,id,type,ref,title,last_synced_message_id)
        VALUES(1,-11,'group','a','Other',0)";
    const BARE: &str = "INSERT INTO chats(account_id,id,type,ref,last_synced_message_id)
        VALUES(1,-11,'group','a',0)";
    const BLANK: &str = "INSERT INTO chats(account_id,id,type,ref,title,last_synced_message_id)
        VALUES(1,-11,'group','a',' ',0)";
    let mut wrong = Vec::new();
    for (titles, backup, stored, downloads) in [
        (&["Updated"][..], None, "Updated", 0),
        (&["Updated", "Updated again"], None, "Updated again", 0),
        (&["Updated", "Room"], None, "Room", 1),
        (&["Updated"], Some(NAMED), "Other", 1),
        (&["Updated"], Some(BARE), "Updated", 0),
        (&["Updated"], Some(BLANK), "Updated", 0),
    ] {
        for table in [
            "DELETE FROM media",
            "DELETE FROM messages",
            "DELETE FROM chats",
        ] {
            run(&db, table).await;
        }
        let mut l = open().await;
        for title in titles {
            l.apply(&mut Offline, &renamed(-11, title)).await.unwrap();
        }
        assert_eq!(
            count(&db, "SELECT count(*) FROM chats").await,
            0,
            "a rename adds no chat"
        );
        if let Some(row) = backup {
            run(&db, row).await;
        }
        l.apply(&mut Offline, &file_in(-11, 1)).await.unwrap();
        let before = count(&db, DOWNLOADED).await;
        // Once stored, the title is not written again.
        let found = title_of(&db).await;
        if found.as_deref() != Some(stored) {
            wrong.push(format!("{titles:?} backup={backup:?}: stored {found:?}"));
        }
        run(&db, "UPDATE chats SET title=title || '!'").await;
        l.apply(&mut Offline, &batch(vec![new(msg(-11, 2, "text"))]))
            .await
            .unwrap();
        let found = title_of(&db).await;
        if found != Some(format!("{stored}!")) {
            wrong.push(format!("{titles:?} backup={backup:?}: then {found:?}"));
        }
        l = open().await;
        l.apply(&mut Offline, &file_in(-11, 3)).await.unwrap();
        // The same decision before and after the restart.
        let found = [before, count(&db, DOWNLOADED).await - before];
        if found != [downloads; 2] {
            wrong.push(format!("{titles:?} backup={backup:?}: {found:?} downloads"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

enum Held {
    Lite(sqlx::Transaction<'static, sqlx::Sqlite>),
    Pg(sqlx::Transaction<'static, sqlx::Postgres>),
}

impl Held {
    async fn commit(self) {
        match self {
            Held::Lite(tx) => tx.commit().await.unwrap(),
            Held::Pg(tx) => tx.commit().await.unwrap(),
        }
    }
}

/// Another writer that has added a row and not committed it yet.
async fn hold(db: &Database, sql: &'static str) -> Held {
    match db {
        Database::Sqlite(p) => {
            let mut tx = ta_db::begin_write(p).await.unwrap();
            sqlx::query(sql).execute(&mut *tx).await.unwrap();
            Held::Lite(tx)
        }
        Database::Postgres(p) => {
            let mut tx = ta_db::begin_write(p).await.unwrap();
            sqlx::query("SELECT id FROM accounts WHERE id=1 FOR UPDATE")
                .execute(&mut *tx)
                .await
                .unwrap();
            sqlx::query(sql).execute(&mut *tx).await.unwrap();
            Held::Pg(tx)
        }
    }
}

/// Apply an update while another writer adds a row. That one commits when the
/// message has read the names and asks for the write lock.
async fn apply_during(
    db: &Database,
    row: &'static str,
    l: &mut Listener<'_>,
    new: &UpdateAndPeers,
) {
    let held = hold(db, row).await;
    let probe = l.probe();
    let commit = async {
        let limit = std::time::Duration::from_secs(30);
        tokio::time::timeout(limit, probe.saving.notified())
            .await
            .expect("the message never asked for the write lock");
        held.commit().await;
    };
    let mut client = Offline;
    tokio::join!(l.apply(&mut client, new), commit).0.unwrap();
}

/// Another writer adds the row of a chat whose name only the listener knows.
/// The stored name then decides, as after a restart: about the chat and about
/// its media, in both directions, also when the row comes during the message.
pub(super) async fn a_row_of_another_writer_decides_by_its_name(db: Database) {
    let temp = tempfile::tempdir().unwrap();
    const OTHER: &str = "INSERT INTO chats(account_id,id,type,ref,title,last_synced_message_id)
        VALUES(1,-11,'group','a','Other',0)";
    const UPDATED: &str = "INSERT INTO chats(account_id,id,type,ref,title,last_synced_message_id)
        VALUES(1,-11,'group','a','Updated',0)";
    const SKIP: (&str, &str) = ("SKIP_MEDIA_CHAT_TITLE_PATTERNS", "upd*");
    const EXCLUDE: (&str, &str) = ("EXCLUDE_CHAT_TITLE_PATTERNS", "upd*");
    const LISTED: (&str, &str) = ("CHAT_IDS", "-11");
    const TO_ROOM: &[&str] = &["Updated", "Room"];
    let mut wrong = Vec::new();
    for (env, titles, row, during, expected) in [
        (&[SKIP][..], &["Updated"][..], OTHER, false, (1, 1)),
        (&[SKIP], &["Updated"], OTHER, true, (1, 1)),
        (&[SKIP], TO_ROOM, UPDATED, false, (1, 0)),
        (&[SKIP], TO_ROOM, UPDATED, true, (1, 0)),
        (&[EXCLUDE], &["Updated"], OTHER, false, (1, 1)),
        (&[EXCLUDE], TO_ROOM, UPDATED, false, (0, 0)),
        (&[EXCLUDE], TO_ROOM, UPDATED, true, (0, 0)),
        // An exact entry still wins over the pattern.
        (&[EXCLUDE, LISTED], &["Updated"], OTHER, false, (1, 1)),
        (&[EXCLUDE, LISTED], TO_ROOM, UPDATED, false, (1, 1)),
        (&[EXCLUDE, LISTED], TO_ROOM, UPDATED, true, (1, 1)),
    ] {
        for table in [
            "DELETE FROM media",
            "DELETE FROM messages",
            "DELETE FROM chats",
        ] {
            run(&db, table).await;
        }
        let mut env = env.to_vec();
        env.push(("BACKUP_PATH", temp.path().to_str().unwrap()));
        env.push(("LISTEN_CHAT_ACTIONS", "false"));
        let cfg = config(&env);
        let open = || async {
            Listener::open(db.clone(), cfg.for_account(1).unwrap(), 100)
                .await
                .unwrap()
        };
        let mut l = open().await;
        for title in titles {
            l.apply(&mut Offline, &renamed(-11, title)).await.unwrap();
        }
        let mut last = (0, 0);
        for (id, step) in [(1, "first"), (2, "same listener"), (3, "reopen")] {
            let update = file_in(-11, id);
            match step {
                "first" if during => apply_during(&db, row, &mut l, &update).await,
                _ => {
                    match step {
                        "first" => run(&db, row).await,
                        "reopen" => l = open().await,
                        _ => {}
                    }
                    l.apply(&mut Offline, &update).await.unwrap();
                }
            }
            let env = &env[..env.len() - 2];
            // Only a row that comes during the message judges it again.
            let again = l.probe().renamed.load(std::sync::atomic::Ordering::Relaxed);
            if again != usize::from(during && step != "reopen") {
                wrong.push(format!(
                    "{env:?} {titles:?} during={during}, {step}: judged again {again} times"
                ));
            }
            let now = (
                count(&db, "SELECT count(*) FROM messages").await,
                count(&db, DOWNLOADED).await,
            );
            let found = (now.0 - last.0, now.1 - last.1);
            last = now;
            if found != expected {
                wrong.push(format!(
                    "{env:?} {titles:?} during={during}, {step}: {found:?}, not {expected:?}"
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[tokio::test]
async fn a_row_of_another_writer_decides_by_its_name_sqlite() {
    // A file, so that two connections can write.
    let dir = tempfile::tempdir().unwrap();
    let url = format!("sqlite:///{}", dir.path().join("archive.db").display());
    let db = Database::connect(&format!("{url}?mode=rwc")).await.unwrap();
    db.migrate().await.unwrap();
    a_row_of_another_writer_decides_by_its_name(db).await;
}

/// A partial user fills the row that another writer adds during the message.
/// The name that results decides about that message, as after a restart.
pub(super) async fn a_partial_user_fills_the_row_of_another_writer(db: Database) {
    let temp = tempfile::tempdir().unwrap();
    const ANN: &str = "INSERT INTO chats(account_id,id,type,ref,first_name,last_synced_message_id)
        VALUES(1,7,'private','a','Ann',0)";
    const BARE: &str = "INSERT INTO chats(account_id,id,type,ref,last_synced_message_id)
        VALUES(1,7,'private','a',0)";
    const EXCLUDE: (&str, &str) = ("EXCLUDE_CHAT_TITLE_PATTERNS", "ann lee");
    const SKIP: (&str, &str) = ("SKIP_MEDIA_CHAT_TITLE_PATTERNS", "ann lee");
    const INCLUDE: (&str, &str) = ("INCLUDE_CHAT_TITLE_PATTERNS", "ann*");
    const LISTED: (&str, &str) = ("CHAT_IDS", "7");
    let mut wrong = Vec::new();
    // The settings, whether an edit told "Ann" before, the row, the messages
    // and downloads of each step, how often the first one is judged again, and
    // the stored name.
    for (env, told, row, expected, retries, name) in [
        (&[EXCLUDE][..], false, ANN, (0, 0), 1, "Ann Lee"),
        (&[SKIP], false, ANN, (1, 0), 1, "Ann Lee"),
        // An exact entry still wins over the pattern.
        (&[EXCLUDE, LISTED], false, ANN, (1, 1), 1, "Ann Lee"),
        // The name that results decides nothing else.
        (&[EXCLUDE, SKIP], false, BARE, (1, 1), 0, " Lee"),
        // The partial user has completed the waiting name before the row comes.
        (&[INCLUDE, SKIP], true, BARE, (1, 0), 0, "Ann Lee"),
        (&[INCLUDE, SKIP], true, ANN, (1, 0), 1, "Ann Lee"),
    ] {
        for table in [
            "DELETE FROM media",
            "DELETE FROM messages",
            "DELETE FROM chats",
        ] {
            run(&db, table).await;
        }
        let case = format!("{env:?} told={told} {row}");
        let mut env = env.to_vec();
        env.push(("BACKUP_PATH", temp.path().to_str().unwrap()));
        env.push(("LISTEN_EDITS", "false"));
        let cfg = config(&env);
        let open = || async {
            Listener::open(db.clone(), cfg.for_account(1).unwrap(), 100)
                .await
                .unwrap()
        };
        let mut l = open().await;
        if told {
            let users = vec![person(7, "Ann", "")];
            let told = known(vec![edit(msg(7, 9, "text"), 60)], users, vec![]);
            l.apply(&mut Offline, &told).await.unwrap();
            let rows = count(&db, "SELECT count(*) FROM chats").await;
            assert_eq!(rows, 0, "an edit that is left out adds no chat");
        }
        let mut last = (0, 0);
        for (id, step) in [(1, "first"), (2, "same listener"), (3, "reopen")] {
            let mut update = file_in(7, id);
            if step == "first" {
                let mut lee = names::user(7, "");
                (lee.min, lee.first_name, lee.last_name) = (true, None, Some("Lee".into()));
                update.1 = vec![lee.into()];
                let limit = std::time::Duration::from_secs(60);
                tokio::time::timeout(limit, apply_during(&db, row, &mut l, &update))
                    .await
                    .expect("the message is judged again without an end");
            } else {
                if step == "reopen" {
                    l = open().await;
                }
                l.apply(&mut Offline, &update).await.unwrap();
            }
            let again = l.probe().renamed.load(std::sync::atomic::Ordering::Relaxed);
            if again != if step == "reopen" { 0 } else { retries } {
                wrong.push(format!("{case}, {step}: judged again {again} times"));
            }
            let now = (
                count(&db, "SELECT count(*) FROM messages").await,
                count(&db, DOWNLOADED).await,
            );
            let found = (now.0 - last.0, now.1 - last.1);
            last = now;
            if found != expected {
                wrong.push(format!("{case}, {step}: {found:?}, not {expected:?}"));
            }
            const NAME: &str =
                "SELECT COALESCE(first_name,'') || ' ' || COALESCE(last_name,'') FROM chats";
            let stored: String = match &db {
                Database::Sqlite(p) => sqlx::query_scalar(NAME).fetch_one(p).await,
                Database::Postgres(p) => sqlx::query_scalar(NAME).fetch_one(p).await,
            }
            .unwrap();
            if stored != name {
                wrong.push(format!("{case}, {step}: stored {stored:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[tokio::test]
async fn a_partial_user_fills_the_row_of_another_writer_sqlite() {
    // A file, so that two connections can write.
    let dir = tempfile::tempdir().unwrap();
    let url = format!("sqlite:///{}", dir.path().join("archive.db").display());
    let db = Database::connect(&format!("{url}?mode=rwc")).await.unwrap();
    db.migrate().await.unwrap();
    a_partial_user_fills_the_row_of_another_writer(db).await;
}

/// Another writer commits the row of a chat just after a partial user found
/// none. The part that the user lacks stays in that row, also when the update
/// is left out, and the name that results decides.
pub(super) async fn a_partial_user_erases_no_name_of_another_writer(db: Database) {
    let temp = tempfile::tempdir().unwrap();
    const ANN: &str = "INSERT INTO chats(account_id,id,type,ref,first_name,last_synced_message_id)
        VALUES(1,7,'private','a','Ann',0)";
    const KEPT: &str = "SELECT count(*) FROM chats WHERE first_name='Ann'";
    const COMPLETE: &str = "SELECT count(*) FROM chats WHERE first_name='Ann' AND last_name='Lee'";
    let cfg = config(&[
        ("BACKUP_PATH", temp.path().to_str().unwrap()),
        ("LISTEN_EDITS", "false"),
        ("SKIP_MEDIA_CHAT_TITLE_PATTERNS", "lee"),
    ]);
    let lee = || {
        let mut lee = names::user(7, "");
        (lee.min, lee.first_name, lee.last_name) = (true, None, Some("Lee".into()));
        vec![e::User::from(lee)]
    };
    let mut wrong = Vec::new();
    for left_out in [false, true] {
        for table in [
            "DELETE FROM media",
            "DELETE FROM messages",
            "DELETE FROM chats",
        ] {
            run(&db, table).await;
        }
        let mut l = Listener::open(db.clone(), cfg.for_account(1).unwrap(), 100)
            .await
            .unwrap();
        let mut message = file_in(7, 1);
        message.1 = lee();
        let edited = known(vec![edit(msg(7, 9, "text"), 60)], lee(), vec![]);

        // The row is not visible yet, so the user finds none. A rename would
        // wait for the lock here, and then write over the committed row.
        if left_out {
            // An edit that is left out writes nothing, so it needs no lock.
            let held = hold(&db, ANN).await;
            let limit = std::time::Duration::from_secs(30);
            tokio::time::timeout(limit, l.apply(&mut Offline, &edited))
                .await
                .expect("the edit that is left out waits for the write lock")
                .unwrap();
            held.commit().await;
        } else {
            apply_during(&db, ANN, &mut l, &message).await;
        }
        if count(&db, KEPT).await != 1 {
            wrong.push(format!("left_out={left_out}: the first name is gone"));
        }
        if left_out {
            l.apply(&mut Offline, &message).await.unwrap();
        }
        let found = (
            count(&db, COMPLETE).await,
            count(&db, "SELECT count(*) FROM messages").await,
            count(&db, DOWNLOADED).await,
        );
        // "lee" matches the part alone, and not the complete name.
        if found != (1, 1, 1) {
            wrong.push(format!(
                "left_out={left_out}: {found:?} complete names, messages, downloads"
            ));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[tokio::test]
async fn a_partial_user_erases_no_name_of_another_writer_sqlite() {
    // A file, so that two connections can write.
    let dir = tempfile::tempdir().unwrap();
    let url = format!("sqlite:///{}", dir.path().join("archive.db").display());
    let db = Database::connect(&format!("{url}?mode=rwc")).await.unwrap();
    db.migrate().await.unwrap();
    a_partial_user_erases_no_name_of_another_writer(db).await;
}

/// An edit that is left out tells a part of the name before the chat has a row.
/// The first message then comes from a user without a name. It stores that part
/// and what this user tells, so a restart keeps the media decision.
pub(super) async fn a_user_without_a_name_keeps_the_part_told_before(db: Database) {
    let temp = tempfile::tempdir().unwrap();
    let cfg = config(&[
        ("BACKUP_PATH", temp.path().to_str().unwrap()),
        ("LISTEN_EDITS", "false"),
        ("SKIP_MEDIA_CHAT_TITLE_PATTERNS", "lee"),
    ]);
    let open = || async {
        Listener::open(db.clone(), cfg.for_account(1).unwrap(), 100)
            .await
            .unwrap()
    };
    let user = || {
        let mut user = names::user(7, "");
        (user.min, user.first_name) = (true, None);
        user
    };
    let mut lee = user();
    lee.last_name = Some("Lee".into());
    let mut handle = user();
    handle.username = Some("synthetic".into());
    let mut deleted = user();
    (deleted.min, deleted.deleted) = (false, true);
    let mut wrong = Vec::new();
    for (case, nameless, row) in [
        (
            "partial",
            user(),
            "SELECT count(*) FROM chats WHERE last_name='Lee' AND first_name IS NULL",
        ),
        (
            "partial with a username",
            handle,
            "SELECT count(*) FROM chats WHERE last_name='Lee' AND username='synthetic'",
        ),
        (
            "deleted",
            deleted,
            "SELECT count(*) FROM chats WHERE last_name='Lee' AND account_deleted_at IS NOT NULL",
        ),
    ] {
        for table in [
            "DELETE FROM media",
            "DELETE FROM messages",
            "DELETE FROM chats",
        ] {
            run(&db, table).await;
        }
        let mut l = open().await;
        let users = vec![lee.clone().into()];
        let told = known(vec![edit(msg(7, 9, "text"), 60)], users, vec![]);
        l.apply(&mut Offline, &told).await.unwrap();
        let rows = count(&db, "SELECT count(*) FROM chats").await;
        assert_eq!(rows, 0, "an edit that is left out adds no chat");
        for (id, step) in [(1, "first"), (2, "same listener"), (3, "reopen")] {
            if step == "reopen" {
                l = open().await;
            }
            let mut update = file_in(7, id);
            update.1 = vec![nameless.clone().into()];
            l.apply(&mut Offline, &update).await.unwrap();
            let found = (
                count(&db, row).await,
                count(&db, "SELECT count(*) FROM messages").await,
                count(&db, DOWNLOADED).await,
            );
            if found != (1, i64::from(id), 0) {
                wrong.push(format!(
                    "{case}, {step}: {found:?} complete rows, messages, downloads"
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[tokio::test]
async fn a_user_without_a_name_keeps_the_part_told_before_sqlite() {
    let db = Database::connect("sqlite::memory:").await.unwrap();
    db.migrate().await.unwrap();
    a_user_without_a_name_keeps_the_part_told_before(db).await;
}

/// An edit that is left out tells one part of a name before the chat has a row.
/// Its user can be partial, or complete with only that part.
/// The first message then comes from a partial user with the other part. The
/// complete name decides about it and is stored, so a restart agrees. The row
/// can also come from another writer during that message.
pub(super) async fn partial_users_complete_a_name_before_the_first_row(db: Database) {
    const BARE: &str = "INSERT INTO chats(account_id,id,type,ref,last_synced_message_id)
        VALUES(1,7,'private','a',0)";
    const NAME: &str = "SELECT COALESCE(min(COALESCE(first_name,'') || ' ' ||
        COALESCE(last_name,'')),'none') FROM chats";
    const SKIP: &str = "SKIP_MEDIA_CHAT_TITLE_PATTERNS";
    const EXCLUDE: &str = "EXCLUDE_CHAT_TITLE_PATTERNS";
    const INCLUDE: (&str, &str) = ("INCLUDE_CHAT_TITLE_PATTERNS", "ann*");
    // Whether the edit tells a partial user. Without an include pattern, the name
    // of any other user waits only if it decides something by itself.
    const PARTIAL: &[bool] = &[true];
    const ANY: &[bool] = &[true, false];
    let temp = tempfile::tempdir().unwrap();
    let user_of = |min, (first, last): (&str, &str)| {
        let part = |s: &str| (!s.is_empty()).then(|| s.to_owned());
        let mut u = names::user(7, "");
        (u.min, u.first_name, u.last_name) = (min, part(first), part(last));
        vec![e::User::from(u)]
    };
    let partial = |name| user_of(true, name);
    let (ann, lee, both) = (("Ann", ""), ("", "Lee"), ("Ann", "Lee"));
    let mut wrong = Vec::new();
    // The kinds of user that the edit tells, the settings, the two parts, the
    // messages and downloads of each step, and the stored name.
    for (kinds, env, told, user, expected, name) in [
        (ANY, &[(SKIP, "lee")][..], lee, ann, (1, 1), "Ann Lee"),
        (ANY, &[(SKIP, "ann")], ann, lee, (1, 1), "Ann Lee"),
        (ANY, &[(SKIP, "lee,ann lee")], lee, ann, (1, 0), "Ann Lee"),
        (PARTIAL, &[(SKIP, "ann lee")], lee, ann, (1, 0), "Ann Lee"),
        (PARTIAL, &[(SKIP, "ann lee")], ann, lee, (1, 0), "Ann Lee"),
        (
            ANY,
            &[INCLUDE, (SKIP, "ann lee")],
            ann,
            lee,
            (1, 0),
            "Ann Lee",
        ),
        (ANY, &[(EXCLUDE, "lee")], lee, ann, (1, 1), "Ann Lee"),
        (PARTIAL, &[(EXCLUDE, "ann lee")], lee, ann, (0, 0), "none"),
        (PARTIAL, &[(EXCLUDE, "ann lee")], ann, lee, (0, 0), "none"),
        (
            ANY,
            &[INCLUDE, (EXCLUDE, "ann lee")],
            ann,
            lee,
            (0, 0),
            "none",
        ),
        (
            ANY,
            &[(EXCLUDE, "ann lee"), (SKIP, "lee")],
            lee,
            ann,
            (0, 0),
            "none",
        ),
        // Nothing to complete.
        (ANY, &[(SKIP, "ann lee")], both, ann, (1, 0), "Ann Lee"),
        (ANY, &[(EXCLUDE, "ann lee")], both, ann, (0, 0), "none"),
        // The newer part replaces the same part of a partial user only.
        (PARTIAL, &[(SKIP, "ann")], ann, ("Bob", ""), (1, 1), "Bob "),
        (&[false], &[(SKIP, "ann")], ann, ("Bob", ""), (1, 0), "Ann "),
    ] {
        for (min, during) in kinds.iter().flat_map(|&min| [(min, false), (min, true)]) {
            // A message that is left out never asks for the write lock.
            if during && expected.0 == 0 {
                continue;
            }
            for table in [
                "DELETE FROM media",
                "DELETE FROM messages",
                "DELETE FROM chats",
            ] {
                run(&db, table).await;
            }
            let case = format!("{env:?} {told:?} min={min} + {user:?} during={during}");
            let mut env = env.to_vec();
            env.push(("BACKUP_PATH", temp.path().to_str().unwrap()));
            env.push(("LISTEN_EDITS", "false"));
            let cfg = config(&env);
            let open = || async {
                Listener::open(db.clone(), cfg.for_account(1).unwrap(), 100)
                    .await
                    .unwrap()
            };
            let users = user_of(min, told);
            let left_out = known(vec![edit(msg(7, 9, "text"), 60)], users, vec![]);
            let mut l = open().await;
            l.apply(&mut Offline, &left_out).await.unwrap();
            let rows = count(&db, "SELECT count(*) FROM chats").await;
            assert_eq!(rows, 0, "an edit that is left out adds no chat");
            let mut last = (0, 0);
            for (id, step) in [(1, "first"), (2, "same listener"), (3, "reopen")] {
                let mut update = file_in(7, id);
                if step == "first" {
                    update.1 = partial(user);
                }
                // A part of the name does not lift what the complete one decided.
                if step == "same listener" && expected.0 == 0 {
                    update.1 = partial(ann);
                }
                if step == "reopen" {
                    l = open().await;
                    if expected.0 == 0 {
                        // No row keeps the name, so both parts come again.
                        l.apply(&mut Offline, &left_out).await.unwrap();
                        update.1 = partial(user);
                    }
                }
                if during && step == "first" {
                    apply_during(&db, BARE, &mut l, &update).await;
                } else {
                    l.apply(&mut Offline, &update).await.unwrap();
                }
                let now = (
                    count(&db, "SELECT count(*) FROM messages").await,
                    count(&db, DOWNLOADED).await,
                );
                let found = (now.0 - last.0, now.1 - last.1);
                last = now;
                if found != expected {
                    wrong.push(format!("{case}, {step}: {found:?}, not {expected:?}"));
                }
                let stored: String = match &db {
                    Database::Sqlite(p) => sqlx::query_scalar(NAME).fetch_one(p).await,
                    Database::Postgres(p) => sqlx::query_scalar(NAME).fetch_one(p).await,
                }
                .unwrap();
                if stored != name {
                    wrong.push(format!("{case}, {step}: stored {stored:?}"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[tokio::test]
async fn partial_users_complete_a_name_before_the_first_row_sqlite() {
    // A file, so that two connections can write.
    let dir = tempfile::tempdir().unwrap();
    let url = format!("sqlite:///{}", dir.path().join("archive.db").display());
    let db = Database::connect(&format!("{url}?mode=rwc")).await.unwrap();
    db.migrate().await.unwrap();
    partial_users_complete_a_name_before_the_first_row(db).await;
}

/// A name waits for a row. Another writer adds the row without a name, and an
/// imported service message without its action. The live copy of that message
/// changes nothing and is undone as a whole, so the name still waits. The next
/// message stores it, and a restart keeps the media decision.
pub(super) async fn an_unchanged_message_keeps_the_waiting_name(db: Database) {
    const COMPLETE: &str = "SELECT count(*) FROM chats WHERE first_name='Ann' AND last_name='Lee'";
    let temp = tempfile::tempdir().unwrap();
    let cfg = config(&[
        ("BACKUP_PATH", temp.path().to_str().unwrap()),
        ("GLOBAL_INCLUDE_CHAT_IDS", "7"),
        ("SKIP_MEDIA_CHAT_TITLE_PATTERNS", "ann lee"),
        ("LISTEN_EDITS", "false"),
        ("LISTEN_CHAT_ACTIONS", "true"),
    ]);
    let open = || async {
        Listener::open(db.clone(), cfg.for_account(1).unwrap(), 100)
            .await
            .unwrap()
    };
    let mut pinned = renamed(7, "");
    let e::Update::NewMessage(update) = &mut pinned.0[0].0 else {
        unreachable!()
    };
    let e::Message::Service(message) = &mut update.message else {
        unreachable!()
    };
    message.action = e::MessageAction::PinMessage;
    let mut wrong = Vec::new();
    for min in [false, true] {
        for table in [
            "DELETE FROM media",
            "DELETE FROM messages",
            "DELETE FROM chats",
        ] {
            run(&db, table).await;
        }
        let mut l = open().await;
        let mut ann = names::user(7, "Ann");
        (ann.min, ann.last_name) = (min, Some("Lee".into()));
        let told = known(vec![edit(msg(7, 9, "text"), 60)], vec![ann.into()], vec![]);
        l.apply(&mut Offline, &told).await.unwrap();
        for row in [
            "INSERT INTO chats(account_id,id,type,ref,last_synced_message_id)
             VALUES(1,7,'private','a',0)",
            "INSERT INTO messages(account_id,chat_id,id,sender_id,date,text,raw_data,created_at,
             is_outgoing,is_pinned)
             VALUES(1,7,88,7,'2025-01-01 00:00:00','imported','{}','2025-01-01 00:00:00',0,0)",
        ] {
            run(&db, row).await;
        }
        l.apply(&mut Offline, &pinned).await.unwrap();
        let kept = "SELECT count(*) FROM messages WHERE id=88 AND CAST(raw_data AS TEXT)='{}'";
        assert_eq!(count(&db, kept).await, 1, "the live copy changes nothing");
        assert_eq!(count(&db, COMPLETE).await, 0, "the name is undone too");
        for (id, step) in [(1, "first"), (2, "same listener"), (3, "reopen")] {
            if step == "reopen" {
                l = open().await;
            }
            l.apply(&mut Offline, &file_in(7, id)).await.unwrap();
            let found = (
                count(&db, COMPLETE).await,
                count(&db, "SELECT count(*) FROM messages").await,
                count(&db, DOWNLOADED).await,
            );
            if found != (1, i64::from(id) + 1, 0) {
                wrong.push(format!(
                    "min={min}, {step}: {found:?} complete names, messages, downloads"
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[tokio::test]
async fn an_unchanged_message_keeps_the_waiting_name_sqlite() {
    let db = Database::connect("sqlite::memory:").await.unwrap();
    db.migrate().await.unwrap();
    an_unchanged_message_keeps_the_waiting_name(db).await;
}

/// With only an include pattern, no name changes a decision that is stored. A
/// complete name told before the first row still decides about a partial user
/// and about a message without the details of any peer, in every kind of chat.
pub(super) async fn an_include_pattern_keeps_the_complete_name(db: Database) {
    let mut wrong = Vec::new();
    let names = [("ann lee", "Ann", "Lee", 1), ("bob", "Bob", "Smith", 0)];
    let messages = [
        (7, true),
        (7, false),
        (-11, false),
        (-1_000_000_000_011, false),
    ];
    for ((pattern, first, last, admitted), (chat, partial)) in names
        .into_iter()
        .flat_map(|name| messages.map(|message| (name, message)))
    {
        for table in ["DELETE FROM messages", "DELETE FROM chats"] {
            run(&db, table).await;
        }
        let cfg = config(&[
            ("INCLUDE_CHAT_TITLE_PATTERNS", pattern),
            ("LISTEN_EDITS", "false"),
            ("LISTEN_CHAT_ACTIONS", "false"),
        ]);
        let mut l = Listener::open(db.clone(), cfg.for_account(1).unwrap(), 100)
            .await
            .unwrap();
        let told = if chat > 0 {
            let users = vec![person(chat, first, last)];
            known(vec![edit(msg(chat, 1, "text"), 60)], users, vec![])
        } else {
            renamed(chat, &format!("{first} {last}"))
        };
        // Told again, it is still there and still adds no row.
        for _ in 0..2 {
            l.apply(&mut Offline, &told).await.unwrap();
        }
        let rows = count(&db, "SELECT count(*) FROM chats").await;
        assert_eq!(rows, 0, "an update that is left out adds no chat");
        let mut user = names::user(7, first);
        user.min = true;
        let users = partial.then(|| e::User::from(user)).into_iter().collect();
        let new = known(vec![new(msg(chat, 2, "text"))], users, vec![]);
        l.apply(&mut Offline, &new).await.unwrap();
        let found = (
            count(&db, "SELECT count(*) FROM messages").await,
            count(&db, "SELECT count(*) FROM chats").await,
            count(
                &db,
                "SELECT count(*) FROM chats WHERE title='Ann Lee'
                 OR (id=7 AND first_name='Ann' AND last_name='Lee')",
            )
            .await,
        );
        if found != (admitted, admitted, admitted) {
            wrong.push(format!(
                "{pattern}, {chat}, partial={partial}: {found:?} messages, chats, complete names"
            ));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[tokio::test]
async fn an_include_pattern_keeps_the_complete_name_sqlite() {
    let db = Database::connect("sqlite::memory:").await.unwrap();
    db.migrate().await.unwrap();
    an_include_pattern_keeps_the_complete_name(db).await;
}

/// A partial user can lack a part of the name. It does not replace the complete
/// name of a user without a row, nor what that name decided.
pub(super) async fn a_partial_user_keeps_the_complete_name(db: Database) {
    let temp = tempfile::tempdir().unwrap();
    let ann = || vec![person(7, "Ann", "Lee")];
    let partial = |first: &str| {
        let mut u = names::user(7, first);
        u.min = true;
        vec![e::User::from(u)]
    };
    let text = |id| vec![new(msg(7, id, "text"))];
    let mut wrong = Vec::new();

    let cfg = config(&[("EXCLUDE_CHAT_TITLE_PATTERNS", "ann lee")]);
    let mut l = Listener::open(db.clone(), cfg.for_account(1).unwrap(), 100)
        .await
        .unwrap();
    for (step, users, stored) in [
        ("complete", ann(), 0),
        ("partial", partial("Ann"), 0),
        ("partial without a name", partial(""), 0),
        ("no details", vec![], 0),
        ("renamed", vec![person(7, "Bob", "Lee")], 1),
    ] {
        l.apply(&mut Offline, &known(text(1), users, vec![]))
            .await
            .unwrap();
        let found = count(&db, "SELECT count(*) FROM messages").await;
        if found != stored {
            wrong.push(format!("exclude, {step}: {found} messages"));
        }
    }
    for table in ["DELETE FROM messages", "DELETE FROM chats"] {
        run(&db, table).await;
    }

    // An edit that is left out tells the name. A partial user then brings the
    // first message, which stores the complete name, also over a restart.
    let cfg = config(&[
        ("BACKUP_PATH", temp.path().to_str().unwrap()),
        ("INCLUDE_CHAT_TITLE_PATTERNS", "ann lee"),
        ("SKIP_MEDIA_CHAT_TITLE_PATTERNS", "ann lee"),
        ("LISTEN_EDITS", "false"),
    ]);
    let open = || async {
        Listener::open(db.clone(), cfg.for_account(1).unwrap(), 100)
            .await
            .unwrap()
    };
    let mut l = open().await;
    let told = known(vec![edit(msg(7, 1, "text"), 60)], ann(), vec![]);
    l.apply(&mut Offline, &told).await.unwrap();
    let rows = count(&db, "SELECT count(*) FROM chats").await;
    assert_eq!(rows, 0, "an edit that is left out adds no chat");
    let mut first = file_in(7, 2);
    first.1 = partial("Ann");
    l.apply(&mut Offline, &first).await.unwrap();
    l = open().await;
    l.apply(&mut Offline, &file_in(7, 3)).await.unwrap();
    for (what, sql, expected) in [
        ("messages", "SELECT count(*) FROM messages", 2),
        ("downloads", DOWNLOADED, 0),
        (
            "complete names",
            "SELECT count(*) FROM chats WHERE id=7 AND first_name='Ann' AND last_name='Lee'",
            1,
        ),
    ] {
        let found = count(&db, sql).await;
        if found != expected {
            wrong.push(format!("skip media: {found} {what}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[tokio::test]
async fn a_partial_user_keeps_the_complete_name_sqlite() {
    let db = Database::connect("sqlite::memory:").await.unwrap();
    db.migrate().await.unwrap();
    a_partial_user_keeps_the_complete_name(db).await;
}

/// Another writer stores a chat and a message while the listener keeps another
/// name for the chat. The stored name then decides about every update that tells
/// no name, live as after a restart.
pub(super) async fn every_update_follows_the_name_of_another_writer(db: Database) {
    const CHANNEL: i64 = -1_000_000_000_011;
    const PINNED: &str = "SELECT count(*) FROM messages WHERE is_pinned=1";
    const REACTIONS: &str = "SELECT count(*) FROM reactions";
    const DELETED: &str = "SELECT 1-count(*) FROM messages";
    const WAITING: &str = "INSERT INTO metadata(key,value)
        VALUES('listener:reaction:1:-11:5','[1900000000000000,[[\"fixture\",3]]]')";
    let group = || e::Peer::Chat(t::PeerChat { chat_id: 11 });
    let pin = t::UpdatePinnedMessages {
        pinned: true,
        peer: group(),
        messages: vec![5],
        pts: 2,
        pts_count: 1,
    };
    let channel_pin = t::UpdatePinnedChannelMessages {
        pinned: true,
        channel_id: 11,
        messages: vec![5],
        pts: 2,
        pts_count: 1,
    };
    let channel_deletion = t::UpdateDeleteChannelMessages {
        channel_id: 11,
        messages: vec![5],
        pts: 4,
        pts_count: 1,
    };
    let reaction = t::UpdateMessageReactions {
        peer: group(),
        msg_id: 5,
        top_msg_id: None,
        saved_peer_id: None,
        reactions: aggregate(2, false),
    };
    let poll = t::UpdateMessagePoll {
        peer: None,
        msg_id: None,
        top_msg_id: None,
        poll_id: 101,
        poll: None,
        results: tally(3),
    };
    let both = ("GLOBAL_INCLUDE_CHAT_IDS", "-11,-1000000000011");
    let cfg = config(&[
        both,
        ("EXCLUDE_CHAT_TITLE_PATTERNS", "upd*"),
        ("LISTEN_CHAT_ACTIONS", "false"),
        ("LISTEN_DELETIONS", "true"),
        ("DELETION_MODE", "hard"),
    ]);
    let all = config(&[both]);
    let open = |cfg| Listener::open(db.clone(), cfg, 100);
    let mut wrong = Vec::new();
    for (what, chat, update, effect) in [
        ("deletion", -11, Some(delete(&[5])), DELETED),
        (
            "channel deletion",
            CHANNEL,
            Some(channel_deletion.into()),
            DELETED,
        ),
        ("pin", -11, Some(pin.into()), PINNED),
        ("channel pin", CHANNEL, Some(channel_pin.into()), PINNED),
        ("reaction", -11, Some(reaction.into()), REACTIONS),
        ("waiting reaction", -11, None, REACTIONS),
        (
            "poll",
            -11,
            Some(e::Update::MessagePoll(poll)),
            "SELECT count(*) FROM message_snapshots",
        ),
    ] {
        // The other name shows that the update does something when it may.
        for (stored, touched) in [
            ("UPDATE chats SET title='Updated'", 0),
            ("UPDATE chats SET title='Other'", 1),
        ] {
            for table in [
                "DELETE FROM reactions",
                "DELETE FROM messages",
                "DELETE FROM chats",
                "DELETE FROM metadata WHERE key LIKE 'listener:%'",
            ] {
                run(&db, table).await;
            }
            let mut l = open(cfg.for_account(1).unwrap()).await.unwrap();
            for title in ["Updated", "Room"] {
                l.apply(&mut Offline, &renamed(chat, title)).await.unwrap();
            }
            let mut other = open(all.for_account(1).unwrap()).await.unwrap();
            let mut m = poll_message();
            m.id = 5;
            m.peer_id = msg(chat, 5, "").peer_id;
            other
                .apply(&mut Offline, &batch(vec![new(m)]))
                .await
                .unwrap();
            run(&db, stored).await;
            assert_eq!(count(&db, "SELECT count(*) FROM messages").await, 1);
            for step in ["live", "reopen"] {
                if step == "reopen" {
                    l = open(cfg.for_account(1).unwrap()).await.unwrap();
                }
                if let Some(update) = &update {
                    let update = batch(vec![update.clone()]);
                    l.apply(&mut Offline, &update).await.unwrap();
                } else {
                    run(&db, "DELETE FROM metadata WHERE key LIKE 'listener:%'").await;
                    run(&db, WAITING).await;
                    let idle = tokio::sync::Notify::new();
                    let mut live = super::reactions::Live::new(&idle, []);
                    l.drive(&mut live, &mut Offline, std::future::ready(()))
                        .await
                        .unwrap();
                }
                let found = count(&db, effect).await;
                if found != touched {
                    wrong.push(format!("{what}, {stored}, {step}: {found}"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[tokio::test]
async fn every_update_follows_the_name_of_another_writer_sqlite() {
    let db = Database::connect("sqlite::memory:").await.unwrap();
    db.migrate().await.unwrap();
    every_update_follows_the_name_of_another_writer(db).await;
}

/// A partial user fills the empty part of a stored name. The complete name then
/// decides about that very message, the next one, and after a restart. A part
/// that the archive has already changes nothing.
pub(super) async fn a_partial_user_completes_a_stored_name(db: Database) {
    const ANN: &str = "INSERT INTO chats(account_id,id,type,ref,first_name,last_synced_message_id)
        VALUES(1,7,'private','a','Ann',0)";
    const LEE: &str = "INSERT INTO chats(account_id,id,type,ref,last_name,last_synced_message_id)
        VALUES(1,7,'private','a','Lee',0)";
    const BOTH: &str =
        "INSERT INTO chats(account_id,id,type,ref,first_name,last_name,last_synced_message_id)
        VALUES(1,7,'private','a','Ann','Lee',0)";
    const NONE: &str = "INSERT INTO chats(account_id,id,type,ref,last_synced_message_id)
        VALUES(1,7,'private','a',0)";
    const SKIP: &str = "SKIP_MEDIA_CHAT_TITLE_PATTERNS";
    const EXCLUDE: &str = "EXCLUDE_CHAT_TITLE_PATTERNS";
    let temp = tempfile::tempdir().unwrap();
    let partial = |first: &str, last: &str| {
        let mut u = names::user(7, first);
        u.last_name = (!last.is_empty()).then(|| last.into());
        u.min = true;
        vec![e::User::from(u)]
    };
    let mut wrong = Vec::new();
    for (list, pattern, row, (first, last), expected) in [
        (SKIP, "ann lee", ANN, ("", "Lee"), (1, 0)),
        (SKIP, "ann lee", LEE, ("Ann", ""), (1, 0)),
        (EXCLUDE, "ann lee", ANN, ("", "Lee"), (0, 0)),
        (EXCLUDE, "ann lee", LEE, ("Ann", ""), (0, 0)),
        // The complete name can also lift what the part decided.
        (SKIP, "ann", ANN, ("", "Lee"), (1, 1)),
        (EXCLUDE, "ann", ANN, ("", "Lee"), (1, 1)),
        // Nothing to fill.
        (SKIP, "ann lee", BOTH, ("Ann", ""), (1, 0)),
        (EXCLUDE, "ann lee", BOTH, ("Ann", ""), (0, 0)),
        (EXCLUDE, "ann", BOTH, ("Ann", ""), (1, 1)),
        (SKIP, "ann lee", BOTH, ("Bob", "Smith"), (1, 0)),
        // The waiting name comes first.
        (SKIP, "ann lee", NONE, ("Ann", ""), (1, 0)),
        (EXCLUDE, "ann lee", NONE, ("Ann", ""), (0, 0)),
    ] {
        let cfg = config(&[
            ("BACKUP_PATH", temp.path().to_str().unwrap()),
            ("LISTEN_EDITS", "false"),
            (list, pattern),
        ]);
        let open = || async {
            Listener::open(db.clone(), cfg.for_account(1).unwrap(), 100)
                .await
                .unwrap()
        };
        // The row is known at the start, comes later, or comes while the
        // complete name waits for it.
        for when in ["before", "after", "waiting"] {
            if row == NONE && when != "waiting" {
                continue;
            }
            // An edit that is left out does not write the chat itself.
            for left_out in [false, true] {
                for table in [
                    "DELETE FROM media",
                    "DELETE FROM messages",
                    "DELETE FROM chats",
                ] {
                    run(&db, table).await;
                }
                if when == "before" {
                    run(&db, row).await;
                }
                let mut l = open().await;
                if when == "waiting" {
                    let ann = vec![person(7, "Ann", "Lee")];
                    let told = known(vec![edit(msg(7, 9, "text"), 60)], ann, vec![]);
                    l.apply(&mut Offline, &told).await.unwrap();
                }
                if when != "before" {
                    run(&db, row).await;
                }
                if left_out {
                    let edits = vec![edit(msg(7, 9, "text"), 60)];
                    let update = known(edits, partial(first, last), vec![]);
                    l.apply(&mut Offline, &update).await.unwrap();
                }
                let mut before = (0, 0);
                for (id, step) in [(1, "first"), (2, "next"), (3, "reopen")] {
                    if step == "reopen" {
                        l = open().await;
                    }
                    let mut update = file_in(7, id);
                    if step == "first" && !left_out {
                        update.1 = partial(first, last);
                    }
                    l.apply(&mut Offline, &update).await.unwrap();
                    let now = (
                        count(&db, "SELECT count(*) FROM messages").await,
                        count(&db, DOWNLOADED).await,
                    );
                    let found = (now.0 - before.0, now.1 - before.1);
                    before = now;
                    if found != expected {
                        wrong.push(format!(
                            "{list}={pattern} {row} {when} left_out={left_out} \
                             + {first} {last}, {step}: {found:?}, not {expected:?}"
                        ));
                    }
                }
                let complete =
                    "SELECT count(*) FROM chats WHERE first_name='Ann' AND last_name='Lee'";
                if count(&db, complete).await != 1 {
                    wrong.push(format!("{list}={pattern} {row} {when}: not complete"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[tokio::test]
async fn a_partial_user_completes_a_stored_name_sqlite() {
    let db = Database::connect("sqlite::memory:").await.unwrap();
    db.migrate().await.unwrap();
    a_partial_user_completes_a_stored_name(db).await;
}

async fn title_of(db: &Database) -> Option<String> {
    const SQL: &str = "SELECT title FROM chats WHERE id=-11";
    match db {
        Database::Sqlite(p) => sqlx::query_scalar(SQL).fetch_one(p).await,
        Database::Postgres(p) => sqlx::query_scalar(SQL).fetch_one(p).await,
    }
    .unwrap()
}

#[tokio::test]
async fn a_rename_before_the_first_row_is_kept_sqlite() {
    let db = Database::connect("sqlite::memory:").await.unwrap();
    db.migrate().await.unwrap();
    a_rename_before_the_first_row_is_kept(db).await;
}

/// An imported Saved Messages chat has a title and is private. Its name is the
/// person's, before and after a reload or a restart.
pub(super) async fn a_private_chat_is_matched_by_the_name_of_the_person(db: Database) {
    let temp = tempfile::tempdir().unwrap();
    run(
        &db,
        "INSERT INTO chats(account_id,id,type,ref,title,first_name,last_synced_message_id)
         VALUES(1,7,'private','a','Saved Messages','Ann',0)",
    )
    .await;
    let mut wrong = Vec::new();
    let mut id = 1;
    for (pattern, downloads) in [("ann*", 0), ("saved*", 1)] {
        let cfg = config(&[
            ("BACKUP_PATH", temp.path().to_str().unwrap()),
            ("SKIP_MEDIA_CHAT_TITLE_PATTERNS", pattern),
        ]);
        let open = || async {
            Listener::open(db.clone(), cfg.for_account(1).unwrap(), 100)
                .await
                .unwrap()
        };
        let mut l = open().await;
        for step in ["start", "live name", "reload", "reopen"] {
            match step {
                "live name" => {
                    let user = names::user(7, "Ann").into();
                    let named = known(vec![new(msg(7, id, "named"))], vec![user], vec![]);
                    l.apply(&mut Offline, &named).await.unwrap();
                    id += 1;
                }
                "reload" => l.reload_scope().await.unwrap(),
                "reopen" => l = open().await,
                _ => {}
            }
            let before = count(&db, DOWNLOADED).await;
            l.apply(&mut Offline, &file_in(7, id)).await.unwrap();
            id += 1;
            if count(&db, DOWNLOADED).await - before != downloads {
                wrong.push((pattern, step));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

#[tokio::test]
async fn a_private_chat_is_matched_by_the_name_of_the_person_sqlite() {
    let db = Database::connect("sqlite::memory:").await.unwrap();
    db.migrate().await.unwrap();
    a_private_chat_is_matched_by_the_name_of_the_person(db).await;
}

#[tokio::test]
async fn a_media_only_rename_is_stored_sqlite() {
    let db = Database::connect("sqlite::memory:").await.unwrap();
    db.migrate().await.unwrap();
    a_media_only_rename_is_stored(db).await;
}

pub(super) async fn title_excluded_chat_is_left_alone(db: Database) {
    let open = config(&[]);
    let mut l = Listener::open(db.clone(), open.for_account(1).unwrap(), 100)
        .await
        .unwrap();
    let first = known(
        vec![new(msg(-11, 1, "original")), new(msg(-12, 2, "original"))],
        vec![],
        vec![room(11, "Gallery-DL cats"), room(12, "Room")],
    );
    l.apply(&mut Offline, &first).await.unwrap();
    let cfg = config(&[
        ("EXCLUDE_CHAT_TITLE_PATTERNS", "gallery-dl*"),
        ("EXCLUDE_DELETE_EXISTING", "true"),
        ("LISTEN_DELETIONS", "true"),
        ("DELETION_MODE", "hard"),
    ]);
    let log = ta_say::capture();
    let mut l = Listener::open(db.clone(), cfg.for_account(1).unwrap(), 100)
        .await
        .unwrap();
    assert_eq!(
        log.take(),
        ["INFO - telegram_archive.listener - 1 stored chat is excluded and gets no live messages"]
    );
    // None of these names the chat's title. The stored one decides.
    let updates = batch(vec![
        new(msg(-11, 3, "new")),
        edit(msg(-11, 1, "changed"), 60),
        edit(msg(-12, 2, "changed"), 60),
        delete(&[1]),
    ]);
    l.apply(&mut Offline, &updates).await.unwrap();
    assert_eq!(
        count(
            &db,
            "SELECT count(*) FROM messages WHERE chat_id=-11 AND text='original' AND is_deleted=0"
        )
        .await,
        1
    );
    assert_eq!(count(&db, "SELECT count(*) FROM messages").await, 2);
    assert_eq!(
        count(&db, "SELECT count(*) FROM messages WHERE text='changed'").await,
        1
    );

    // A rename lifts the exclusion at once, also without service messages, and
    // another one brings it back. Both survive a restart.
    let named = |id, text: &str, title: &str| {
        known(vec![new(msg(-11, id, text))], vec![], vec![room(11, title)])
    };
    l.apply(&mut Offline, &named(4, "free", "Cats"))
        .await
        .unwrap();
    l.apply(&mut Offline, &named(5, "gone", "GALLERY-DL again"))
        .await
        .unwrap();
    for reopen in [false, true] {
        if reopen {
            l = Listener::open(db.clone(), cfg.for_account(1).unwrap(), 100)
                .await
                .unwrap();
        } else {
            l.reload_scope().await.unwrap();
        }
        let more = batch(vec![new(msg(-11, 6, "gone")), delete(&[4])]);
        l.apply(&mut Offline, &more).await.unwrap();
        assert_eq!(
            count(&db, "SELECT count(*) FROM messages WHERE text='free'").await,
            1
        );
        assert_eq!(
            count(&db, "SELECT count(*) FROM messages WHERE text='gone'").await,
            0
        );
    }
}

#[tokio::test]
async fn title_excluded_chat_is_left_alone_sqlite() {
    let db = Database::connect("sqlite::memory:").await.unwrap();
    db.migrate().await.unwrap();
    title_excluded_chat_is_left_alone(db).await;
}

#[tokio::test]
async fn a_rename_event_changes_the_exclusion_even_when_actions_are_off() {
    for actions in ["true", "false"] {
        let cfg = config(&[
            ("EXCLUDE_CHAT_TITLE_PATTERNS", "upd*"),
            ("LISTEN_CHAT_ACTIONS", actions),
        ]);
        let (mut l, p) = setup(&cfg).await;
        let first = known(
            vec![new(msg(-11, 1, "before"))],
            vec![],
            vec![room(11, "Room")],
        );
        l.apply(&mut Offline, &first).await.unwrap();
        // It sets the title "Updated" and carries no peer.
        l.apply(&mut Offline, &rename_and_pin()).await.unwrap();
        l.apply(&mut Offline, &batch(vec![new(msg(-11, 2, "after"))]))
            .await
            .unwrap();
        assert_eq!(scalar(&p, "SELECT count(*) FROM messages").await, 1);
        assert_eq!(
            scalar(&p, "SELECT count(*) FROM chats WHERE title='Updated'").await,
            1
        );
    }
}

/// In whitelist mode a pattern decides only about an adopted supergroup.
#[tokio::test]
async fn a_followed_supergroup_obeys_the_title_exclusion_in_whitelist_mode() {
    let cfg = config(&[
        ("CHAT_IDS", "-11"),
        ("FOLLOW_CHAT_MIGRATIONS", "true"),
        ("EXCLUDE_CHAT_TITLE_PATTERNS", "gallery*"),
    ]);
    let (mut l, p) = setup(&cfg).await;
    sqlx::raw_sql(
        "INSERT INTO metadata(key,value) VALUES('followed_migrations','[-1000000000008]');
         INSERT INTO chats(account_id,id,type,ref,title,last_synced_message_id) VALUES
            (1,-11,'group','a','Gallery',0),(1,-1000000000008,'supergroup','b','Gallery',0)",
    )
    .execute(&p)
    .await
    .unwrap();
    l.reload_scope().await.unwrap();
    let updates = batch(vec![
        new(msg(-11, 1, "listed")),
        new(msg(-1_000_000_000_008, 2, "followed")),
    ]);
    l.apply(&mut Offline, &updates).await.unwrap();
    assert_eq!(chats_of(&p).await, [-11]);
}

/// A followed supergroup is left out by every list that stops the backup from
/// adopting it, also before it has a row and when nothing tells its type.
pub(super) async fn a_followed_supergroup_obeys_the_exclusions(db: Database) {
    const NEW: i64 = -1_000_000_000_008;
    const ID: &str = "-1000000000008";
    const ROW: &str = "INSERT INTO chats(account_id,id,type,ref,last_synced_message_id)
        VALUES(1,-1000000000008,'unknown','b',0)";
    run(&db, FOLLOWED).await;
    let mut wrong = Vec::new();
    // The last two write another form of the id, which only a row can correct.
    for (list, value, row, stored) in [
        ("GLOBAL_EXCLUDE_CHAT_IDS", ID, false, false),
        ("GROUPS_EXCLUDE_CHAT_IDS", ID, false, false),
        ("CHANNELS_EXCLUDE_CHAT_IDS", ID, false, false),
        ("EXCLUDE_CHAT_TITLE_PATTERNS", "upd*", false, false),
        ("PRIVATE_EXCLUDE_CHAT_IDS", ID, false, true),
        ("GLOBAL_EXCLUDE_CHAT_IDS", ID, true, false),
        ("GROUPS_EXCLUDE_CHAT_IDS", ID, true, false),
        ("GLOBAL_EXCLUDE_CHAT_IDS", "8", true, false),
        ("GROUPS_EXCLUDE_CHAT_IDS", "8", true, false),
    ] {
        // Type-based mode, the old group listed, and the supergroup listed.
        for (listed, stored) in [("", stored), ("-11", stored), (ID, true)] {
            let cfg = config(&[
                ("CHAT_IDS", listed),
                ("FOLLOW_CHAT_MIGRATIONS", "true"),
                (list, value),
            ]);
            run(&db, "DELETE FROM messages").await;
            run(&db, "DELETE FROM chats").await;
            if row {
                run(&db, ROW).await;
            }
            let mut l = Listener::open(db.clone(), cfg.for_account(1).unwrap(), 100)
                .await
                .unwrap();
            l.apply(&mut Offline, &renamed(NEW, "Updated"))
                .await
                .unwrap();
            l.apply(&mut Offline, &batch(vec![new(msg(NEW, 89, "later"))]))
                .await
                .unwrap();
            let found = count(&db, "SELECT count(*) FROM messages").await;
            if found != if stored { 2 } else { 0 } {
                wrong.push(format!(
                    "CHAT_IDS={listed} {list}={value} row={row}: {found}"
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[tokio::test]
async fn a_followed_supergroup_obeys_the_exclusions_sqlite() {
    let db = Database::connect("sqlite::memory:").await.unwrap();
    db.migrate().await.unwrap();
    a_followed_supergroup_obeys_the_exclusions(db).await;
}

/// An archived user can have the bare number of a followed supergroup that has
/// no row yet. The supergroup's exact entry still wins over every exclusion,
/// and the user is not admitted in its place.
pub(super) async fn an_exact_entry_wins_beside_an_archived_user_with_its_number(db: Database) {
    const NEW: i64 = -1_000_000_000_008;
    const ID: &str = "-1000000000008";
    run(&db, FOLLOWED).await;
    let mut wrong = Vec::new();
    for (list, value) in [
        ("GLOBAL_EXCLUDE_CHAT_IDS", ID),
        ("GROUPS_EXCLUDE_CHAT_IDS", ID),
        ("CHANNELS_EXCLUDE_CHAT_IDS", ID),
        ("EXCLUDE_CHAT_TITLE_PATTERNS", "upd*"),
    ] {
        let cfg = config(&[
            ("CHAT_IDS", ID),
            ("FOLLOW_CHAT_MIGRATIONS", "true"),
            (list, value),
        ]);
        run(&db, "DELETE FROM messages").await;
        run(&db, "DELETE FROM chats").await;
        run(
            &db,
            "INSERT INTO chats(account_id,id,type,ref,last_synced_message_id)
             VALUES(1,8,'private','a',0)",
        )
        .await;
        let mut l = Listener::open(db.clone(), cfg.for_account(1).unwrap(), 100)
            .await
            .unwrap();
        l.apply(&mut Offline, &renamed(NEW, "Updated"))
            .await
            .unwrap();
        let updates = batch(vec![new(msg(NEW, 1, "listed")), new(msg(8, 2, "user"))]);
        l.apply(&mut Offline, &updates).await.unwrap();
        let found = (
            count(
                &db,
                "SELECT count(*) FROM messages WHERE chat_id=-1000000000008",
            )
            .await,
            count(&db, "SELECT count(*) FROM messages WHERE chat_id=8").await,
        );
        if found != (2, 0) {
            wrong.push((list, found));
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

#[tokio::test]
async fn an_exact_entry_wins_beside_an_archived_user_with_its_number_sqlite() {
    let db = Database::connect("sqlite::memory:").await.unwrap();
    db.migrate().await.unwrap();
    an_exact_entry_wins_beside_an_archived_user_with_its_number(db).await;
}

/// CHAT_IDS can name an archived supergroup by its bare number. The corrected
/// entry wins over the same number in an exclude list and over a title
/// pattern, as in the backup, also after a rename and a reload.
pub(super) async fn a_corrected_entry_wins_over_the_exclusions(db: Database) {
    const NEW: i64 = -1_000_000_000_008;
    run(&db, FOLLOWED).await;
    run(
        &db,
        "INSERT INTO chats(account_id,id,type,ref,last_synced_message_id)
         VALUES(1,-1000000000008,'supergroup','b',0)",
    )
    .await;
    const ROOM: &str = "UPDATE chats SET title='Room'";
    const UPDATED: &str = "UPDATE chats SET title='Updated'";
    let mut wrong = Vec::new();
    for (list, value, stored) in [
        ("GLOBAL_EXCLUDE_CHAT_IDS", "8", ROOM),
        ("GROUPS_EXCLUDE_CHAT_IDS", "8", ROOM),
        ("EXCLUDE_CHAT_TITLE_PATTERNS", "upd*", ROOM),
        ("EXCLUDE_CHAT_TITLE_PATTERNS", "upd*", UPDATED),
    ] {
        let cfg = config(&[
            ("CHAT_IDS", "8"),
            ("FOLLOW_CHAT_MIGRATIONS", "true"),
            (list, value),
        ]);
        run(&db, "DELETE FROM messages").await;
        run(&db, stored).await;
        let log = ta_say::capture();
        let mut l = Listener::open(db.clone(), cfg.for_account(1).unwrap(), 100)
            .await
            .unwrap();
        for (id, updates) in [
            batch(vec![new(msg(NEW, 1, "stored title"))]),
            renamed(NEW, "Updated"),
            batch(vec![new(msg(NEW, 2, "after the rename"))]),
        ]
        .into_iter()
        .enumerate()
        {
            l.apply(&mut Offline, &updates).await.unwrap();
            let found = count(&db, "SELECT count(*) FROM messages").await;
            if found != id as i64 + 1 {
                wrong.push(format!("{list} {stored}: {found} after update {id}"));
            }
        }
        l.reload_scope().await.unwrap();
        let updates = batch(vec![new(msg(NEW, 3, "after the reload"))]);
        l.apply(&mut Offline, &updates).await.unwrap();
        let found = count(&db, "SELECT count(*) FROM messages").await;
        if found != 4 {
            wrong.push(format!("{list} {stored}: {found} after the reload"));
        }
        let said = log.take();
        if said.iter().any(|line| line.contains("excluded")) {
            wrong.push(format!("{list} {stored}: {said:?}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[tokio::test]
async fn a_corrected_entry_wins_over_the_exclusions_sqlite() {
    let db = Database::connect("sqlite::memory:").await.unwrap();
    db.migrate().await.unwrap();
    a_corrected_entry_wins_over_the_exclusions(db).await;
}

/// An exact entry wins over every exclusion, the followed supergroup does not.
#[tokio::test]
async fn an_exact_whitelist_entry_wins_beside_an_excluded_followed_supergroup() {
    for (list, value) in [
        ("GLOBAL_EXCLUDE_CHAT_IDS", "-11,-1000000000008"),
        ("GROUPS_EXCLUDE_CHAT_IDS", "-11,-1000000000008"),
        ("EXCLUDE_CHAT_TITLE_PATTERNS", "upd*"),
    ] {
        let cfg = config(&[
            ("CHAT_IDS", "-11"),
            ("FOLLOW_CHAT_MIGRATIONS", "true"),
            (list, value),
        ]);
        let (mut l, p) = setup(&cfg).await;
        sqlx::query(
            "INSERT INTO metadata(key,value) VALUES('followed_migrations','[-1000000000008]')",
        )
        .execute(&p)
        .await
        .unwrap();
        l.reload_scope().await.unwrap();
        for chat in [-11, -1_000_000_000_008] {
            l.apply(&mut Offline, &renamed(chat, "Updated"))
                .await
                .unwrap();
        }
        assert_eq!(chats_of(&p).await, [-11], "{list}");
    }
}

/// An old rename can come again after a newer one. The chat keeps the title
/// that the envelope tells, and the message keeps the one it set. Without the
/// chat's details, the rename itself is the newest title.
pub(super) async fn a_replayed_rename_keeps_the_current_title(db: Database) {
    let temp = tempfile::tempdir().unwrap();
    let cfg = config(&[
        ("BACKUP_PATH", temp.path().to_str().unwrap()),
        ("SKIP_MEDIA_CHAT_TITLE_PATTERNS", "upd*"),
        ("LISTEN_CHAT_ACTIONS", "true"),
    ]);
    let open = || async {
        Listener::open(db.clone(), cfg.for_account(1).unwrap(), 100)
            .await
            .unwrap()
    };
    const DONE: &str = "SELECT count(*) FROM media WHERE chat_id=-11 AND downloaded=1";
    let mut l = open().await;
    let first = known(
        vec![new(msg(-11, 1, "first"))],
        vec![],
        vec![room(11, "Updated")],
    );
    l.apply(&mut Offline, &first).await.unwrap();
    let mut wrong = Vec::new();
    let mut id = 100;
    for (peers, title, downloads) in [
        (
            vec![room(11, "Updated")],
            "SELECT count(*) FROM chats WHERE id=-11 AND title='Updated'",
            0,
        ),
        (
            vec![],
            "SELECT count(*) FROM chats WHERE id=-11 AND title='Allowed'",
            1,
        ),
    ] {
        let case = if peers.is_empty() {
            "alone"
        } else {
            "replayed"
        };
        let mut rename = renamed(-11, "Allowed");
        rename.2 = peers;
        l.apply(&mut Offline, &rename).await.unwrap();
        assert_eq!(
            count(
                &db,
                "SELECT count(*) FROM messages WHERE id=88 AND CAST(raw_data AS TEXT) LIKE '%\"Allowed\"%'"
            )
            .await,
            1,
            "{case}: the message keeps its own title"
        );
        if count(&db, title).await != 1 {
            wrong.push((case, "stored title"));
        }
        for step in ["same listener", "reload", "reopen"] {
            match step {
                "reload" => l.reload_scope().await.unwrap(),
                "reopen" => l = open().await,
                _ => {}
            }
            let before = count(&db, DONE).await;
            let mut m = doc(12345);
            m.id = id;
            m.peer_id = msg(-11, id, "").peer_id;
            id += 1;
            l.apply(&mut Offline, &batch(vec![new(m)])).await.unwrap();
            if count(&db, DONE).await - before != downloads {
                wrong.push((case, step));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

#[tokio::test]
async fn a_replayed_rename_keeps_the_current_title_sqlite() {
    let db = Database::connect("sqlite::memory:").await.unwrap();
    db.migrate().await.unwrap();
    a_replayed_rename_keeps_the_current_title(db).await;
}

#[tokio::test]
async fn a_title_media_skip_follows_renames_and_keeps_the_text() {
    let temp = tempfile::tempdir().unwrap();
    let cfg = config(&[
        ("BACKUP_PATH", temp.path().to_str().unwrap()),
        ("SKIP_MEDIA_CHAT_TITLE_PATTERNS", "*gifs input*"),
    ]);
    let (mut l, p) = setup(&cfg).await;
    const DONE: &str = "SELECT count(*) FROM media WHERE downloaded=1";
    for (id, name, done) in [
        (2, "My GIFs input", 0),
        (3, "Plain", 1),
        (4, "gifs input again", 1),
    ] {
        let mut m = doc(12345);
        m.id = id;
        let update = known(vec![new(m)], vec![person(7, name, "")], vec![]);
        l.apply(&mut Offline, &update).await.unwrap();
        assert_eq!(scalar(&p, DONE).await, done, "{name}");
    }
    assert_eq!(
        scalar(&p, "SELECT count(*) FROM messages WHERE text='file'").await,
        3
    );
    // A restart reads the stored name.
    let mut l = Listener::open(
        Database::Sqlite(p.clone()),
        cfg.for_account(1).unwrap(),
        100,
    )
    .await
    .unwrap();
    let mut m = doc(12345);
    m.id = 5;
    l.apply(&mut Offline, &batch(vec![new(m)])).await.unwrap();
    assert_eq!(scalar(&p, DONE).await, 1);
}
