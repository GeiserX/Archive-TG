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
    for list in [
        "GLOBAL_EXCLUDE_CHAT_IDS",
        "GROUPS_EXCLUDE_CHAT_IDS",
        "CHANNELS_EXCLUDE_CHAT_IDS",
    ] {
        let cfg = config(&[
            ("CHAT_IDS", ID),
            ("FOLLOW_CHAT_MIGRATIONS", "true"),
            (list, ID),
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
        if found != (1, 0) {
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
/// entry wins over the same number in an exclude list, as in the backup.
pub(super) async fn a_corrected_entry_wins_over_the_exclusions(db: Database) {
    run(&db, FOLLOWED).await;
    run(
        &db,
        "INSERT INTO chats(account_id,id,type,ref,last_synced_message_id)
         VALUES(1,-1000000000008,'supergroup','b',0)",
    )
    .await;
    let mut wrong = Vec::new();
    for list in ["GLOBAL_EXCLUDE_CHAT_IDS", "GROUPS_EXCLUDE_CHAT_IDS"] {
        let cfg = config(&[
            ("CHAT_IDS", "8"),
            ("FOLLOW_CHAT_MIGRATIONS", "true"),
            (list, "8"),
        ]);
        run(&db, "DELETE FROM messages").await;
        let mut l = Listener::open(db.clone(), cfg.for_account(1).unwrap(), 100)
            .await
            .unwrap();
        let updates = batch(vec![new(msg(-1_000_000_000_008, 1, "listed"))]);
        l.apply(&mut Offline, &updates).await.unwrap();
        let found = count(
            &db,
            "SELECT count(*) FROM messages WHERE chat_id=-1000000000008",
        )
        .await;
        if found != 1 {
            wrong.push((list, found));
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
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
