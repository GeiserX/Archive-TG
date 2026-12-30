// SPDX-License-Identifier: GPL-3.0-or-later
//! Discovery stores the names that Telegram told.
use super::people;
use super::*;

async fn run(db: &Database, sql: &'static str) {
    match db {
        Database::Sqlite(p) => sqlx::query(sql).execute(p).await.map(drop),
        Database::Postgres(p) => sqlx::query(sql).execute(p).await.map(drop),
    }
    .unwrap();
}

/// The listener can store a rename while discovery asks for the dialogs. The
/// answer of discovery can be older, so it replaces only the name it saw.
async fn a_rename_during_discovery_stays(db: Database) {
    for sql in [
        "INSERT INTO chats(account_id,id,type,ref,title,last_synced_message_id)
         VALUES(1,-7,'group','a','Old',0),(1,-8,'group','b','Old',0),(1,-9,'group','c',NULL,0)",
        "INSERT INTO chats(account_id,id,type,ref,title,first_name,last_name,last_synced_message_id)
         VALUES(1,7,'private','d',NULL,'Old','Name',0),(1,8,'private','e',NULL,'Old','Name',0),
               (1,9,'private','f',NULL,'Old',NULL,0),(1,10,'private','g','Saved','Old',NULL,0)",
    ] {
        run(&db, sql).await;
    }
    let store = Store {
        db: db.clone(),
        account: 1,
    };
    let mut catalog = Catalog::default();
    let patterns = Config::from_map([("EXCLUDE_CHAT_TITLE_PATTERNS", "excluded*")]).unwrap();
    let scope = patterns.for_account(1).unwrap();
    catalog.read_names(&scope, &store).await.unwrap();
    // The live renames. In chat 9 only the last name changes.
    for sql in [
        "UPDATE chats SET title='Excluded' WHERE id=-8",
        "UPDATE chats SET first_name='Excluded',last_name=NULL WHERE id=8",
        "UPDATE chats SET last_name='Excluded' WHERE id=9",
    ] {
        run(&db, sql).await;
    }
    for id in [-7, -8, -9, 7, 8, 9, 10] {
        let mut d = if id < 0 {
            super::migration::group(-id, None)
        } else {
            let person = super::usernames::user(id);
            let peer = PeerId::user(id).unwrap().into();
            Dialog::entity(&peer, &[person.into()], &[]).unwrap()
        };
        (d.name, d.last) = ("New".into(), None);
        catalog.insert(id, d);
    }
    const SQL: &str = "SELECT id,title,first_name,last_name FROM chats ORDER BY id";
    type Row = (i64, Option<String>, Option<String>, Option<String>);
    // The names are stored again after a migration.
    for (time, name) in [("first", "New"), ("second", "Newer")] {
        for d in catalog.peers.values_mut() {
            d.name = name.into();
        }
        catalog.store_names(&store).await;
        let rows: Vec<Row> = match &db {
            Database::Sqlite(p) => sqlx::query_as(SQL).fetch_all(p).await,
            Database::Postgres(p) => sqlx::query_as(SQL).fetch_all(p).await,
        }
        .unwrap();
        let row = |id, title: Option<&str>, first: Option<&str>, last: Option<&str>| {
            let own = |s: Option<&str>| s.map(str::to_owned);
            (id, own(title), own(first), own(last))
        };
        let expected = [
            row(-9, Some(name), None, None),
            row(-8, Some("Excluded"), None, None),
            row(-7, Some(name), None, None),
            row(7, None, Some(name), None),
            row(8, None, Some("Excluded"), None),
            row(9, None, Some("Old"), Some("Excluded")),
            row(10, Some("Saved"), Some(name), None),
        ];
        assert_eq!(rows, expected, "{time}");
    }
}

#[tokio::test]
async fn a_rename_during_discovery_stays_sqlite() {
    a_rename_during_discovery_stays(people::sqlite().await).await;
}

#[cfg(unix)]
#[tokio::test]
#[ignore = "needs initdb, pg_ctl and pg_trgm"]
async fn a_rename_during_discovery_stays_on_postgres() {
    let (_cluster, db) = people::postgres().await;
    a_rename_during_discovery_stays(db).await;
}

/// The same for a whole sweep. It writes each chat long after discovery, so the
/// listener can store a rename before the sweep starts and while it runs.
async fn a_rename_stays_through_the_sweep(db: Database) {
    let dir = tempfile::tempdir().unwrap();
    let config = Config::from_map([
        ("BATCH_SIZE", "50"),
        ("EXCLUDE_CHAT_TITLE_PATTERNS", "excluded*"),
    ])
    .unwrap();
    let archive = Archive::open(db.clone(), dir.path().into(), OWNER, 1, "A")
        .await
        .unwrap();
    // Chat 11 has its whole name in the first field.
    run(
        &db,
        "INSERT INTO chats(account_id,id,type,ref,title,first_name,last_name,last_synced_message_id)
         VALUES(1,-6,'group','a','Old',NULL,NULL,0),(1,-7,'group','b','Old',NULL,NULL,0),
               (1,-8,'group','c','Old',NULL,NULL,0),(1,7,'private','d',NULL,'Old','Name',0),
               (1,8,'private','e',NULL,'Old','Name',0),(1,9,'private','f',NULL,'Old','Name',0),
               (1,10,'private','g',NULL,'Old','Name',0),(1,11,'private','h',NULL,'New Name',NULL,0)",
    )
    .await;
    let mut catalog = Catalog::default();
    let scope = config.for_account(1).unwrap();
    catalog
        .read_names(
            &scope,
            &Store {
                db: db.clone(),
                account: 1,
            },
        )
        .await
        .unwrap();
    for id in [-6, -7, -8, -9, 7, 8, 9, 10, 11] {
        let mut d = if id < 0 {
            super::migration::group(-id, None)
        } else {
            let person = super::usernames::user(id);
            let peer = PeerId::user(id).unwrap().into();
            Dialog::entity(&peer, &[person.into()], &[]).unwrap()
        };
        d.name = "New".into();
        d.last = (id > 0).then(|| "Name".into());
        d.username = Some("handle".into());
        // Group 6 comes first.
        d.date = i32::from(id == -6);
        catalog.insert(id, d);
    }
    // The live renames before the sweep. In chat 10 only the last name changes.
    for sql in [
        "UPDATE chats SET title='Excluded' WHERE id=-7",
        "UPDATE chats SET first_name='Excluded',last_name=NULL WHERE id=8",
        "UPDATE chats SET last_name='Excluded' WHERE id=10",
        // The listener adds this chat, which had no row.
        "INSERT INTO chats(account_id,id,type,ref,title,last_synced_message_id)
         VALUES(1,-9,'group','i','Excluded',0)",
    ] {
        run(&db, sql).await;
    }
    let during = "UPDATE chats SET title=CASE WHEN id<0 THEN 'Excluded' END,
        first_name=CASE WHEN id>0 THEN 'Excluded' END,last_name=NULL WHERE id IN (-8,9)";
    let report = TelegramClient::new(
        Fake {
            sweep_target: PeerId::chat(6),
            meanwhile: Mutex::new(Some((db.clone(), during))),
            ..Default::default()
        },
        Store {
            db: db.clone(),
            account: 1,
        },
        config.for_account(1).unwrap(),
        OWNER,
        catalog,
        NonZeroUsize::new(2).unwrap(),
    )
    .run(&archive)
    .await
    .unwrap();
    assert_eq!(report.completed.len(), 9);
    const SQL: &str = "SELECT id,title,first_name,last_name,username FROM chats ORDER BY id";
    type Row = (
        i64,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
    );
    let rows: Vec<Row> = match &db {
        Database::Sqlite(p) => sqlx::query_as(SQL).fetch_all(p).await,
        Database::Postgres(p) => sqlx::query_as(SQL).fetch_all(p).await,
    }
    .unwrap();
    let row = |id, title: Option<&str>, first: Option<&str>, last: Option<&str>| {
        let own = |s: Option<&str>| s.map(str::to_owned);
        // The other details of a renamed chat are still updated.
        (id, own(title), own(first), own(last), own(Some("handle")))
    };
    let expected = [
        row(-9, Some("Excluded"), None, None),
        row(-8, Some("Excluded"), None, None),
        row(-7, Some("Excluded"), None, None),
        row(-6, Some("New"), None, None),
        row(7, None, Some("New"), Some("Name")),
        row(8, None, Some("Excluded"), None),
        row(9, None, Some("Excluded"), None),
        row(10, None, Some("Old"), Some("Excluded")),
        row(11, None, Some("New"), Some("Name")),
    ];
    assert_eq!(rows, expected);
}

#[tokio::test]
async fn a_rename_stays_through_the_sweep_sqlite() {
    a_rename_stays_through_the_sweep(people::sqlite().await).await;
}

#[cfg(unix)]
#[tokio::test]
#[ignore = "needs initdb, pg_ctl and pg_trgm"]
async fn a_rename_stays_through_the_sweep_on_postgres() {
    let (_cluster, db) = people::postgres().await;
    a_rename_stays_through_the_sweep(db).await;
}

/// The same for chats that had no row when discovery began, here in an archive
/// without any chat. A name in the row is then always newer than the dialog.
async fn a_new_chat_keeps_its_live_name(db: Database) {
    let dir = tempfile::tempdir().unwrap();
    let plain = Config::from_map([("BATCH_SIZE", "50")]).unwrap();
    let config = Config::from_map([
        ("BATCH_SIZE", "50"),
        ("DOWNLOAD_CHAT_DESCRIPTION", "true"),
        ("EXCLUDE_CHAT_TITLE_PATTERNS", "excluded*"),
    ])
    .unwrap();
    let archive = Archive::open(db.clone(), dir.path().into(), OWNER, 1, "A")
        .await
        .unwrap();
    let store = Store {
        db: db.clone(),
        account: 1,
    };
    let mut catalog = Catalog::default();
    let scope = plain.for_account(1).unwrap();
    catalog.read_names(&scope, &store).await.unwrap();
    assert!(catalog.names.is_none());
    let scope = config.for_account(1).unwrap();
    catalog.read_names(&scope, &store).await.unwrap();
    let ids = [
        -1_000_000_000_009,
        -1_000_000_000_008,
        -8,
        -7,
        -6,
        10,
        11,
        12,
        13,
        14,
        15,
        16,
        17,
        18,
    ];
    for id in ids {
        let mut d = if id < 0 {
            super::migration::group(6, None)
        } else {
            let person = super::usernames::user(id);
            let peer = PeerId::user(id).unwrap().into();
            Dialog::entity(&peer, &[person.into()], &[]).unwrap()
        };
        if id < -1_000_000_000_000 {
            let bare = -id - 1_000_000_000_000;
            d.peer = PeerId::channel(bare).unwrap().to_ambient_ref();
            (d.kind.is_group, d.kind.is_channel) = (false, true);
        } else if id < 0 {
            d.peer = PeerId::chat(-id).unwrap().to_ambient_ref();
        }
        d.name = if id < 0 { "New" } else { "Alice" }.into();
        d.last = (id > 0).then(|| "Smith".into());
        d.username = Some("handle".into());
        (d.deleted, d.partial) = (id == 16 || id == 17, id == 18);
        // Chat 13 comes first.
        d.date = i32::from(id == 13);
        catalog.insert(id, d);
    }
    // The listener adds these chats after discovery read the names. The last
    // three have no name.
    run(
        &db,
        "INSERT INTO chats(account_id,id,type,ref,title,first_name,last_name,last_synced_message_id)
         VALUES(1,-7,'group','a','Excluded',NULL,NULL,0),
               (1,-1000000000008,'channel','b','Excluded',NULL,NULL,0),
               (1,11,'private','c',NULL,'Alice',NULL,0),(1,12,'private','d',NULL,'Excluded','User',0),
               (1,17,'private','e',NULL,'Excluded',NULL,0),
               (1,-8,'group','f',NULL,NULL,NULL,0),(1,14,'private','g',NULL,NULL,NULL,0),
               (1,15,'private','h',NULL,'','',0)",
    )
    .await;
    // The sweep has already added chat 13 then.
    let during = "UPDATE chats SET first_name='Excluded',last_name=NULL
        WHERE id=13 AND first_name='Alice'";
    let report = TelegramClient::new(
        Fake {
            sweep_target: PeerId::chat(6),
            described: Mutex::new(Some((db.clone(), during))),
            ..Default::default()
        },
        store,
        scope,
        OWNER,
        catalog,
        NonZeroUsize::new(2).unwrap(),
    )
    .run(&archive)
    .await
    .unwrap();
    assert_eq!(report.completed.len(), ids.len());
    const SQL: &str = "SELECT id,title,first_name,last_name FROM chats ORDER BY id";
    type Row = (i64, Option<String>, Option<String>, Option<String>);
    let rows: Vec<Row> = match &db {
        Database::Sqlite(p) => sqlx::query_as(SQL).fetch_all(p).await,
        Database::Postgres(p) => sqlx::query_as(SQL).fetch_all(p).await,
    }
    .unwrap();
    let row = |id, title: Option<&str>, first: Option<&str>, last: Option<&str>| {
        let own = |s: Option<&str>| s.map(str::to_owned);
        (id, own(title), own(first), own(last))
    };
    let expected = [
        row(-1_000_000_000_009, Some("New"), None, None),
        row(-1_000_000_000_008, Some("Excluded"), None, None),
        row(-8, Some("New"), None, None),
        row(-7, Some("Excluded"), None, None),
        row(-6, Some("New"), None, None),
        row(10, None, Some("Alice"), Some("Smith")),
        row(11, None, Some("Alice"), None),
        row(12, None, Some("Excluded"), Some("User")),
        row(13, None, Some("Excluded"), None),
        row(14, None, Some("Alice"), Some("Smith")),
        row(15, None, Some("Alice"), Some("Smith")),
        // A deleted account brings no name.
        row(16, None, Some(""), None),
        row(17, None, Some("Excluded"), None),
        row(18, None, Some("Alice"), Some("Smith")),
    ];
    assert_eq!(rows, expected);
}

#[tokio::test]
async fn a_new_chat_keeps_its_live_name_sqlite() {
    a_new_chat_keeps_its_live_name(people::sqlite().await).await;
}

#[cfg(unix)]
#[tokio::test]
#[ignore = "needs initdb, pg_ctl and pg_trgm"]
async fn a_new_chat_keeps_its_live_name_on_postgres() {
    let (_cluster, db) = people::postgres().await;
    a_new_chat_keeps_its_live_name(db).await;
}
