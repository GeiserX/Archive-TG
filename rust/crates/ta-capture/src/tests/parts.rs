// SPDX-License-Identifier: GPL-3.0-or-later
//! Telegram gives only the start of a long text, and not the rest of it. The
//! archive then remembers the message, so that a later backup can ask again.
use super::people;
use super::*;

async fn a_part_waits_for_its_rest(db: Database) {
    let temp = tempfile::tempdir().unwrap();
    let archive = Archive::open(db.clone(), temp.path().into(), OWNER, 1, "A")
        .await
        .unwrap();
    let config = Config::from_map([("BATCH_SIZE", "50")]).unwrap();
    let long = |id, part| {
        let mut m = raw(id);
        m.message.clear();
        m.rich_message = Some(rich("start", part));
        e::Message::from(m)
    };
    let source = Fake {
        refuses: vec![("rich", || ta_telegram::Error::Flood {
            seconds: 40,
            premium: false,
        })],
        ..scripted(vec![long(4, true), long(5, false), raw(6).into()])
    };
    let mut client = client(source, &db, archive.account_id(), &config);
    client.run(&archive).await.unwrap();
    let count = "SELECT count(*) FROM messages";
    assert_eq!(people::count(&db, count).await, 3);
    let waiting = "SELECT count(*) FROM metadata WHERE key LIKE 'rich_part:1:%'";
    assert_eq!(people::count(&db, waiting).await, 1);
    let this = format!("{waiting} AND key LIKE '%:4' AND value<>''");
    assert_eq!(people::count(&db, &this).await, 1);
}

#[tokio::test]
async fn a_text_in_part_is_remembered() {
    a_part_waits_for_its_rest(people::sqlite().await).await;
}

#[cfg(unix)]
#[tokio::test]
#[ignore = "needs initdb, pg_ctl and pg_trgm"]
async fn a_text_in_part_is_remembered_on_postgres() {
    let (_cluster, db) = people::postgres().await;
    a_part_waits_for_its_rest(db).await;
}
