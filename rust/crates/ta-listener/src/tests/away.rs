// SPDX-License-Identifier: GPL-3.0-or-later
//! Telegram does not repeat the reactions that came while the listener was
//! away, so its start leaves a mark for the next backup.
use super::*;
use cluster::run;

const MARKS: &str =
    "SELECT COALESCE(max(value),'none') FROM metadata WHERE key LIKE 'listener_away_since%'
    AND key=";

async fn a_start_after_an_absence_leaves_a_mark(db: Database) {
    let mark = async |owner: i64, number: usize, pairs: &[(&str, &str)]| {
        let cfg = config(pairs);
        let account = cfg.for_account(1).unwrap();
        let l = Listener::open(db.clone(), account, owner).await.unwrap();
        let key = ta_backup::listener_away_key(l.account_id());
        assert_eq!(l.account_id() as usize, number);
        drop(l);
        let rows = format!("{MARKS}'{key}'");
        let rows = sqlx::AssertSqlSafe(rows);
        match &db {
            Database::Sqlite(p) => sqlx::query_scalar::<_, String>(rows).fetch_one(p).await,
            Database::Postgres(p) => sqlx::query_scalar::<_, String>(rows).fetch_one(p).await,
        }
        .unwrap()
    };
    let beat = async |key: &str, value: &str| {
        let sql = format!(
            "DELETE FROM metadata WHERE key LIKE 'listener_away%' OR key='{key}';
             INSERT INTO metadata(key,value) VALUES('{key}','{value}')"
        );
        let sql = sqlx::AssertSqlSafe(sql);
        match &db {
            Database::Sqlite(p) => sqlx::raw_sql(sql).execute(p).await.map(drop),
            Database::Postgres(p) => sqlx::raw_sql(sql).execute(p).await.map(drop),
        }
        .unwrap();
    };
    let ago = |seconds| (Utc::now() - chrono::TimeDelta::seconds(seconds)).to_rfc3339();
    // The first start of all missed nothing.
    assert_eq!(mark(100, 1, &[]).await, "none");
    beat("listener_heartbeat", &ago(60)).await;
    assert_eq!(mark(100, 1, &[]).await, "none");
    let long = ago(3600);
    beat("listener_heartbeat", &long).await;
    assert_eq!(mark(100, 1, &[("LISTEN_REACTIONS", "false")]).await, "none");
    let both = |mark: String| {
        let (since, back) = mark.split_once(' ').unwrap();
        (
            since.to_owned(),
            DateTime::parse_from_rfc3339(back).unwrap(),
        )
    };
    let (since, back) = both(mark(100, 1, &[]).await);
    assert_eq!(since, long);
    assert!((Utc::now().signed_duration_since(back)).num_seconds() < 60);
    // The next absence does not hide the first one, but it is another one.
    let later = ago(1800);
    run(&db, "DELETE FROM metadata WHERE key='listener_heartbeat'").await;
    let sql = format!("INSERT INTO metadata(key,value) VALUES('listener_heartbeat','{later}')");
    let sql = sqlx::AssertSqlSafe(sql);
    match &db {
        Database::Sqlite(p) => sqlx::raw_sql(sql).execute(p).await.map(drop),
        Database::Postgres(p) => sqlx::raw_sql(sql).execute(p).await.map(drop),
    }
    .unwrap();
    let (since, again) = both(mark(100, 1, &[]).await);
    assert_eq!(since, long);
    assert!(again > back);
    // 9.x wrote no zone. A value that is no time tells nothing.
    beat("listener_heartbeat", "2026-01-15T07:26:59.999999").await;
    let (since, _) = both(mark(100, 1, &[]).await);
    assert_eq!(since, "2026-01-15T07:26:59.999999+00:00");
    beat("listener_heartbeat", "now").await;
    assert_eq!(mark(100, 1, &[]).await, "none");
    // Each account has its own.
    beat("listener_heartbeat", &long).await;
    assert_eq!(mark(200, 2, &[]).await, "none");
    beat("listener_heartbeat_account_2", &long).await;
    assert_eq!(both(mark(200, 2, &[]).await).0, long);
}

#[tokio::test]
async fn a_start_after_an_absence_leaves_a_mark_for_the_backup() {
    a_start_after_an_absence_leaves_a_mark(sqlite().await).await;
}

#[tokio::test]
#[ignore = "needs initdb, pg_ctl and pg_trgm"]
async fn a_start_after_an_absence_leaves_a_mark_for_the_backup_on_postgres() {
    let cluster = Cluster::new();
    let db = cluster.database("away").await;
    a_start_after_an_absence_leaves_a_mark(db.clone()).await;
    db.close().await;
}
