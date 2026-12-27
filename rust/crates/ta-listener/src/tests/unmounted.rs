// SPDX-License-Identifier: GPL-3.0-or-later
//! A live file while the volume of the media folder is not mounted. A file in
//! the empty folder would make it look healthy to the next backup.
use super::*;

fn sent(id: i32) -> UpdateAndPeers {
    let mut m = message(PeerId::user(20).unwrap().into(), id, None);
    let name = format!("scan{id}.bin");
    let kind = "application/octet-stream";
    m.media = Some(values::file(900 + i64::from(id), kind, &name, 3, None));
    batch(vec![new(m)], vec![values::user(20, "").into()], vec![])
}

async fn a_live_file_waits_for_the_volume(db: Database) {
    let dir = tempfile::tempdir().unwrap();
    let (root, away) = (dir.path().join("media"), dir.path().join("away"));
    let mut cfg = config(&[]);
    cfg.media_path = root.clone();
    let account = cfg.for_account(1).unwrap();
    let mut l = Listener::open(db.clone(), account, 100).await.unwrap();
    let marks = "SELECT CAST(downloaded AS TEXT) FROM media ORDER BY message_id";
    l.apply(&mut Files, &sent(1)).await.unwrap();
    let first = list(&db, marks).await;
    assert!(first.contains('1') && root.exists(), "{first}");
    std::fs::rename(&root, &away).unwrap();
    std::fs::create_dir(&root).unwrap();
    let log = ta_say::capture();
    for id in [2, 3] {
        l.apply(&mut Files, &sent(id)).await.unwrap();
    }
    let mut lines = log.take();
    lines.retain(|line| line.contains("The media folder"));
    assert_eq!(lines.len(), 1, "{lines:?}");
    // The messages are there. Without a row, a backup reads their files.
    let messages = "SELECT CAST(count(*) AS TEXT) FROM messages";
    assert_eq!(list(&db, messages).await, "3");
    assert_eq!(list(&db, marks).await, "1");
    assert_eq!(std::fs::read_dir(&root).unwrap().count(), 0);
    std::fs::remove_dir(&root).unwrap();
    std::fs::rename(&away, &root).unwrap();
    l.apply(&mut Files, &sent(4)).await.unwrap();
    assert_eq!(list(&db, marks).await.matches('1').count(), 2);
    // With downloads beside the updates, the row waits for the retry pass.
    let _held = l.file_downloads();
    std::fs::rename(&root, &away).unwrap();
    l.apply(&mut Files, &sent(5)).await.unwrap();
    let after = list(&db, marks).await;
    let count = |mark| after.matches(mark).count();
    assert_eq!((count('1'), count('0')), (2, 1), "{after}");
    assert!(!root.exists());
}

#[tokio::test]
async fn a_live_file_waits_for_the_media_volume() {
    a_live_file_waits_for_the_volume(sqlite().await).await;
}

#[tokio::test]
#[ignore = "needs initdb, pg_ctl and pg_trgm"]
async fn a_live_file_waits_for_the_media_volume_on_postgres() {
    let cluster = Cluster::new();
    let db = cluster.database("unmounted").await;
    a_live_file_waits_for_the_volume(db.clone()).await;
    db.close().await;
}
