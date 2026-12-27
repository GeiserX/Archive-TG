// SPDX-License-Identifier: GPL-3.0-or-later
//! A backup while the volume of the media folder is not mounted.
use super::*;
use cluster::{Cluster, list, run, sqlite};

#[path = "../tests/refused/cluster.rs"]
mod cluster;

const CHAT: i64 = 44;

fn time() -> NaiveDateTime {
    "2024-02-03T04:05:06".parse().unwrap()
}

/// One chat. Every message has a file, and each download can fail.
#[derive(Default)]
struct Feed {
    queue: Vec<i64>,
    last: i64,
    fails: bool,
    asked: usize,
}

impl Client for Feed {
    async fn dialogs(&mut self, archived: bool) -> Result<Vec<User>> {
        let chat = User {
            id: CHAT,
            first_name: "S".into(),
        };
        Ok(if archived { vec![] } else { vec![chat] })
    }
    async fn history(&mut self, _: i64, after: i64) -> Result<()> {
        self.queue = (after + 1..=self.last).collect();
        Ok(())
    }
    async fn next_message(&mut self) -> Result<Option<Message>> {
        if self.queue.is_empty() {
            return Ok(None);
        }
        let id = self.queue.remove(0);
        Ok(Some(Message {
            id,
            date: time(),
            sender: User {
                id: 20,
                first_name: "S".into(),
            },
            text: String::new(),
            reply_to: None,
            edit_date: None,
            document: Some(Document {
                id: 900 + id,
                name: "scan.bin".into(),
                size: 3,
                mime_type: "application/octet-stream".into(),
            }),
            reactions: None,
        }))
    }
    fn history_observed_at(&self) -> NaiveDateTime {
        time()
    }
    async fn download(&mut self, _: i64, message: i64, _: &Document) -> Result<Vec<u8>> {
        self.asked += 1;
        if self.fails {
            return Err(Error::Client);
        }
        Ok(vec![1, 2, message as u8])
    }
    async fn pinned(&mut self, _: i64, _: usize) -> Result<Vec<i64>> {
        Ok(vec![])
    }
    async fn folders(&mut self) -> Result<Vec<Folder>> {
        Ok(vec![])
    }
}

/// Read all messages again, up to `last`. The files, then the warnings.
async fn backup(db: &Database, root: &Path, last: i64, fails: bool) -> (usize, Vec<String>) {
    run(db, "UPDATE sync_status SET last_message_id=0").await;
    let archive = Archive::open(db.clone(), root.into(), 100, 1, "a");
    // Without links into `_shared`, only a download can bring a file back.
    let archive = archive.await.unwrap().deduplicate_media(false);
    let mut feed = Feed {
        last,
        fails,
        ..Feed::default()
    };
    let log = ta_say::capture();
    let batch = NonZeroUsize::new(2).unwrap();
    archive.sweep(&mut feed, time(), batch).await.unwrap();
    let mut lines = log.take();
    lines.retain(|line| line.contains("The media folder"));
    (feed.asked, lines)
}

async fn marks(db: &Database) -> String {
    list(
        db,
        "SELECT CAST(downloaded AS TEXT) FROM media ORDER BY message_id",
    )
    .await
}

async fn a_backup_without_its_volume_changes_no_mark(db: Database) {
    let dir = tempfile::tempdir().unwrap();
    let (root, away) = (dir.path().join("media"), dir.path().join("away"));
    // A new archive has no folder and no files. It downloads as ever.
    assert_eq!(backup(&db, &root, 3, false).await, (3, vec![]));
    let whole = marks(&db).await;
    assert_eq!(whole.matches('1').count(), 3);
    let row = "SELECT file_path||' '||content_hash||' '||CAST(downloaded AS TEXT) FROM media
        WHERE message_id<4 ORDER BY message_id";
    let rows = list(&db, row).await;
    std::fs::rename(&root, &away).unwrap();
    for empty in [false, true] {
        for fails in [true, false] {
            if empty {
                std::fs::create_dir_all(&root).unwrap();
            }
            let (asked, lines) = backup(&db, &root, 4, fails).await;
            assert_eq!(asked, 0);
            assert_eq!(lines.len(), 1, "{lines:?}");
            assert!(lines[0].starts_with("WARNING - "));
            assert!(lines[0].contains(root.to_str().unwrap()));
            assert!(lines[0].contains("archive-tg check-media --repair"));
            assert_eq!(list(&db, row).await, rows);
            // The new message is there, and its file waits.
            assert_eq!(marks(&db).await.matches('1').count(), 3);
            let new = "SELECT CAST(downloaded AS TEXT)||CAST(download_attempts AS TEXT)
                FROM media WHERE message_id=4";
            assert_eq!(list(&db, new).await, "00");
            // Nothing was written: neither folders nor files.
            let entries = std::fs::read_dir(&root).map_or(0, Iterator::count);
            assert_eq!((root.exists(), entries), (empty, 0));
        }
    }
    // The volume is back. Its files are used again, and the new one comes.
    std::fs::remove_dir(&root).unwrap();
    std::fs::rename(&away, &root).unwrap();
    assert_eq!(backup(&db, &root, 4, false).await, (1, vec![]));
    assert_eq!(marks(&db).await.matches('1').count(), 4);
    assert_eq!(list(&db, row).await, rows);
    // One file that is really gone from a healthy folder is marked, as before.
    let gone = root.join("44/902_scan.bin");
    std::fs::remove_file(gone).unwrap();
    let (asked, lines) = backup(&db, &root, 4, true).await;
    assert_eq!((asked, lines.len()), (1, 0));
    let two = "SELECT CAST(downloaded AS TEXT) FROM media WHERE message_id=2";
    assert_eq!(list(&db, two).await, "0");
    assert_eq!(marks(&db).await.matches('1').count(), 3);
}

#[tokio::test]
async fn a_backup_without_its_media_volume_changes_no_mark() {
    a_backup_without_its_volume_changes_no_mark(sqlite().await).await;
}

#[tokio::test]
#[ignore = "needs initdb, pg_ctl and pg_trgm"]
async fn a_backup_without_its_media_volume_changes_no_mark_on_postgres() {
    let cluster = Cluster::new();
    let db = cluster.database("unmounted").await;
    a_backup_without_its_volume_changes_no_mark(db.clone()).await;
    db.close().await;
}
