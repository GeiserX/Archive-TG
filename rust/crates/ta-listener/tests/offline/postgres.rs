// SPDX-License-Identifier: GPL-3.0-or-later
//! Hard deletion on PostgreSQL, on an isolated socket-only cluster.
//! Never read a connection URL or reuse a server.
#![cfg(unix)]
use super::*;
use std::process::Command;

pub(super) struct Cluster(tempfile::TempDir);

impl Drop for Cluster {
    fn drop(&mut self) {
        let _ = Command::new("pg_ctl")
            .arg("-D")
            .arg(self.0.path().join("data"))
            .args(["-m", "immediate", "-w", "stop"])
            .status();
    }
}

pub(super) async fn cluster() -> (Cluster, Database) {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let init = Command::new("initdb")
        .arg("-D")
        .arg(&data)
        .args([
            "--no-locale",
            "-E",
            "UTF8",
            "-U",
            "synthetic",
            "-A",
            "trust",
        ])
        .output()
        .unwrap();
    assert!(init.status.success());
    let socket = dir.path().canonicalize().unwrap();
    assert!(
        Command::new("pg_ctl")
            .arg("-D")
            .arg(&data)
            .arg("-l")
            .arg(dir.path().join("server.log"))
            .arg("-o")
            .arg(format!("-c listen_addresses='' -k '{}'", socket.display()))
            .args(["-w", "start"])
            .status()
            .unwrap()
            .success()
    );
    let cluster = Cluster(dir);
    let db = Database::connect(&format!(
        "postgresql://synthetic@localhost/postgres?host={}&sslmode=disable",
        socket.display()
    ))
    .await
    .unwrap();
    db.migrate().await.unwrap();
    (cluster, db)
}

#[tokio::test]
#[ignore = "needs initdb, pg_ctl and pg_trgm"]
async fn a_media_only_rename_is_stored_on_postgres() {
    let (_cluster, db) = cluster().await;
    excludes::a_media_only_rename_is_stored(db).await;
}

#[tokio::test]
#[ignore = "needs initdb, pg_ctl and pg_trgm"]
async fn a_replayed_rename_keeps_the_current_title_on_postgres() {
    let (_cluster, db) = cluster().await;
    excludes::a_replayed_rename_keeps_the_current_title(db).await;
}

#[tokio::test]
#[ignore = "needs initdb, pg_ctl and pg_trgm"]
async fn title_excluded_chat_is_left_alone_on_postgres() {
    let (_cluster, db) = cluster().await;
    excludes::title_excluded_chat_is_left_alone(db.clone()).await;
    db.close().await;
}

#[tokio::test]
#[ignore = "needs initdb, pg_ctl and pg_trgm"]
async fn stored_exclusions_postgres() {
    let (_cluster, db) = cluster().await;
    super::excludes::stored_exclusions(db).await;
}

#[tokio::test]
#[ignore = "needs initdb, pg_ctl and pg_trgm"]
async fn a_followed_supergroup_obeys_the_exclusions_on_postgres() {
    let (_cluster, db) = cluster().await;
    excludes::a_followed_supergroup_obeys_the_exclusions(db).await;
}

#[tokio::test]
#[ignore = "needs initdb, pg_ctl and pg_trgm"]
async fn an_exact_entry_wins_beside_an_archived_user_with_its_number_on_postgres() {
    let (_cluster, db) = cluster().await;
    excludes::an_exact_entry_wins_beside_an_archived_user_with_its_number(db).await;
}

#[tokio::test]
#[ignore = "needs initdb, pg_ctl and pg_trgm"]
async fn a_corrected_entry_wins_over_the_exclusions_on_postgres() {
    let (_cluster, db) = cluster().await;
    excludes::a_corrected_entry_wins_over_the_exclusions(db).await;
}

#[tokio::test]
#[ignore = "needs initdb, pg_ctl and pg_trgm"]
async fn a_rename_before_the_first_row_is_kept_on_postgres() {
    let (_cluster, db) = cluster().await;
    excludes::a_rename_before_the_first_row_is_kept(db).await;
}

#[tokio::test]
#[ignore = "needs initdb, pg_ctl and pg_trgm"]
async fn a_row_of_another_writer_decides_by_its_name_on_postgres() {
    let (_cluster, db) = cluster().await;
    excludes::a_row_of_another_writer_decides_by_its_name(db).await;
}

#[tokio::test]
#[ignore = "needs initdb, pg_ctl and pg_trgm"]
async fn a_partial_user_fills_the_row_of_another_writer_on_postgres() {
    let (_cluster, db) = cluster().await;
    excludes::a_partial_user_fills_the_row_of_another_writer(db).await;
}

#[tokio::test]
#[ignore = "needs initdb, pg_ctl and pg_trgm"]
async fn a_partial_user_erases_no_name_of_another_writer_on_postgres() {
    let (_cluster, db) = cluster().await;
    excludes::a_partial_user_erases_no_name_of_another_writer(db).await;
}

#[tokio::test]
#[ignore = "needs initdb, pg_ctl and pg_trgm"]
async fn an_include_pattern_keeps_the_complete_name_on_postgres() {
    let (_cluster, db) = cluster().await;
    excludes::an_include_pattern_keeps_the_complete_name(db).await;
}

#[tokio::test]
#[ignore = "needs initdb, pg_ctl and pg_trgm"]
async fn a_user_without_a_name_keeps_the_part_told_before_on_postgres() {
    let (_cluster, db) = cluster().await;
    excludes::a_user_without_a_name_keeps_the_part_told_before(db).await;
}

#[tokio::test]
#[ignore = "needs initdb, pg_ctl and pg_trgm"]
async fn partial_users_complete_a_name_before_the_first_row_on_postgres() {
    let (_cluster, db) = cluster().await;
    excludes::partial_users_complete_a_name_before_the_first_row(db).await;
}

#[tokio::test]
#[ignore = "needs initdb, pg_ctl and pg_trgm"]
async fn an_unchanged_message_keeps_the_waiting_name_on_postgres() {
    let (_cluster, db) = cluster().await;
    excludes::an_unchanged_message_keeps_the_waiting_name(db).await;
}

#[tokio::test]
#[ignore = "needs initdb, pg_ctl and pg_trgm"]
async fn a_partial_user_keeps_the_complete_name_on_postgres() {
    let (_cluster, db) = cluster().await;
    excludes::a_partial_user_keeps_the_complete_name(db).await;
}

#[tokio::test]
#[ignore = "needs initdb, pg_ctl and pg_trgm"]
async fn every_update_follows_the_name_of_another_writer_on_postgres() {
    let (_cluster, db) = cluster().await;
    excludes::every_update_follows_the_name_of_another_writer(db).await;
}

#[tokio::test]
#[ignore = "needs initdb, pg_ctl and pg_trgm"]
async fn a_partial_user_completes_a_stored_name_on_postgres() {
    let (_cluster, db) = cluster().await;
    excludes::a_partial_user_completes_a_stored_name(db).await;
}

#[tokio::test]
#[ignore = "needs initdb, pg_ctl and pg_trgm"]
async fn a_private_chat_is_matched_by_the_name_of_the_person_on_postgres() {
    let (_cluster, db) = cluster().await;
    excludes::a_private_chat_is_matched_by_the_name_of_the_person(db).await;
}

/// A chat purge locks the chat row before it deletes children. A hard
/// delete of one message must queue behind that lock before it touches any
/// child row or the message's observation key.
#[cfg(unix)]
#[tokio::test]
#[ignore = "needs initdb, pg_ctl and pg_trgm"]
async fn hard_delete_waits_for_the_chat_lock_on_postgres() {
    let (_cluster, db) = cluster().await;
    let Database::Postgres(pool) = db.clone() else {
        unreachable!()
    };
    let hard = config(&[("LISTEN_DELETIONS", "true"), ("DELETION_MODE", "hard")]);
    let mut l = Listener::open(db.clone(), hard.for_account(1).unwrap(), 100)
        .await
        .unwrap();
    l.apply(&mut Offline, &batch(vec![new(msg(7, 2, "body"))]))
        .await
        .unwrap();
    sqlx::query("INSERT INTO metadata(key,value) VALUES ('reaction_observed_us:1:7:2','3')")
        .execute(&pool)
        .await
        .unwrap();

    let mut purge = pool.begin().await.unwrap();
    sqlx::query("SELECT id FROM chats WHERE account_id=1 AND id=7 FOR UPDATE")
        .fetch_one(&mut *purge)
        .await
        .unwrap();
    let mut offline = Offline;
    let deletion = batch(vec![delete(&[2])]);
    let removal = l.apply(&mut offline, &deletion);
    tokio::pin!(removal);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        tokio::select! {
            result = &mut removal => panic!("hard delete bypassed the chat lock: {result:?}"),
            waiting = sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS (SELECT FROM pg_locks WHERE NOT granted
                 AND pg_backend_pid() = ANY(pg_blocking_pids(pid)))",
            ).fetch_one(&mut *purge) => {
                if waiting.unwrap() {
                    break;
                }
                assert!(std::time::Instant::now() < deadline, "hard delete never reached the chat lock");
            }
        }
    }
    // NOWAIT fails if the delete locked a child before waiting on the chat.
    sqlx::query("SELECT id FROM messages WHERE account_id=1 AND chat_id=7 FOR UPDATE NOWAIT")
        .fetch_all(&mut *purge)
        .await
        .unwrap();
    sqlx::query(
        "SELECT key FROM metadata WHERE key='reaction_observed_us:1:7:2' FOR UPDATE NOWAIT",
    )
    .fetch_all(&mut *purge)
    .await
    .unwrap();
    purge.commit().await.unwrap();
    removal.await.unwrap();
    let left: (i64, i64) = sqlx::query_as(
        "SELECT (SELECT COUNT(*) FROM messages),
                (SELECT COUNT(*) FROM metadata WHERE key LIKE 'reaction_observed_us:%')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(left, (0, 0));
    db.close().await;
}

/// PostgreSQL keeps microseconds. The lookup must find its row again although
/// the listener's clock is finer.
#[tokio::test]
#[ignore = "needs initdb, pg_ctl and pg_trgm"]
async fn a_row_is_found_again_by_its_creation_time_on_postgres() {
    use super::names::{Client, bare};
    let (_cluster, db) = cluster().await;
    let Database::Postgres(pool) = db.clone() else {
        unreachable!()
    };
    let cfg = config(&[]);
    let mut l = Listener::open(db.clone(), cfg.for_account(1).unwrap(), 100)
        .await
        .unwrap();
    let mut lookup = l.sender_lookup().unwrap();
    for (id, nanos) in [(1, 123_456_789), (2, 999_999_999), (3, 1_500)] {
        let _clock = ta_clock::fix(chrono::DateTime::from_timestamp(1_735_689_600, nanos).unwrap());
        l.apply(&mut Offline, &bare(id)).await.unwrap();
        lookup.settle(&Client::knows("Test User")).await;
    }
    let named: i64 =
        sqlx::query_scalar("SELECT count(*) FROM messages WHERE sender_name='Test User'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(named, 3);
    db.close().await;
}

/// Every account shares the users table, and the account lock does not cover
/// it. Another session has written a full row and not committed it yet when a
/// partial reply comes in. After the commit that row stays whole.
#[tokio::test]
#[ignore = "needs initdb, pg_ctl and pg_trgm"]
async fn a_reply_never_replaces_a_user_written_meanwhile_on_postgres() {
    use super::names::{Client, bare};
    let (_cluster, db) = cluster().await;
    let Database::Postgres(pool) = db.clone() else {
        unreachable!()
    };
    let cfg = config(&[]);
    let mut l = Listener::open(db.clone(), cfg.for_account(1).unwrap(), 100)
        .await
        .unwrap();
    l.apply(&mut Offline, &bare(1)).await.unwrap();
    let mut other = pool.begin().await.unwrap();
    sqlx::query(
        "INSERT INTO users(id,username,first_name,last_name,phone,is_bot)
         VALUES(123456789,'testname','New','Test','+10000000000',1)",
    )
    .execute(&mut *other)
    .await
    .unwrap();
    let mut lookup = l.sender_lookup().unwrap();
    let client = Client::knows("Partial");
    let reply = lookup.settle(&client);
    tokio::pin!(reply);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        tokio::select! {
            () = &mut reply => panic!("the reply did not wait for the row"),
            waiting = sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS (SELECT FROM pg_locks WHERE NOT granted
                 AND pg_backend_pid() = ANY(pg_blocking_pids(pid)))",
            ).fetch_one(&mut *other) => {
                if waiting.unwrap() {
                    break;
                }
                assert!(std::time::Instant::now() < deadline, "the reply never reached the row");
            }
        }
    }
    other.commit().await.unwrap();
    reply.await;
    let row: (String, String, String, String, i32) = sqlx::query_as(
        "SELECT username,first_name,last_name,phone,is_bot FROM users WHERE id=123456789",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let field = str::to_owned;
    assert_eq!(
        row,
        (
            field("testname"),
            field("New"),
            field("Test"),
            field("+10000000000"),
            1
        )
    );
    db.close().await;
}

#[tokio::test]
#[ignore = "needs initdb, pg_ctl and pg_trgm"]
async fn postgres_stored_texts_name_only_whom_the_update_names() {
    let (_cluster, db) = cluster().await;
    stored_texts_name_only_whom_the_update_names(db).await;
}

#[tokio::test]
#[ignore = "needs initdb, pg_ctl and pg_trgm"]
async fn chat_senders_take_the_archived_title_on_postgres() {
    let (_cluster, db) = cluster().await;
    super::names::chat_senders_take_the_archived_title(db).await;
}
