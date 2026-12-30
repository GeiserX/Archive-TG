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
    catalog.names = ta_db::chat_names(&db, 1)
        .await
        .unwrap()
        .into_iter()
        .collect();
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
