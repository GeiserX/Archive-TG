// SPDX-License-Identifier: GPL-3.0-or-later
//! The writes of the viewer while the database refuses them for a moment.
use sqlx::{Database, Error, Pool, Transaction};
use std::{future::Future, time::Duration};
use tokio::time::Instant;

/// How long the viewer tries again while the database refuses a write. A person
/// or another server waits for the answer. One wait for a lock lasts
/// DATABASE_TIMEOUT: with the default of 60 s, the first wait is also the last.
pub const WRITE_RETRY: Duration = Duration::from_secs(10);

/// The database refused before it did anything, so a repeat is safe. Another
/// program holds the lock of the SQLite file (5 and 6, also as the low byte of
/// a longer code), or PostgreSQL accepts no connection to this database
/// (55000). While PostgreSQL is stopped or starts, the pool itself tries again.
pub fn is_refused_code(code: &str) -> bool {
    // Each SQLSTATE has five characters. A SQLite code has fewer.
    code == "55000"
        || code.len() < 5
            && code
                .parse::<i32>()
                .is_ok_and(|code| matches!(code & 0xff, 5 | 6))
}

/// [`is_refused_code`] for an error of SQLx.
pub fn is_refused_sqlx_error(error: &Error) -> bool {
    matches!(error, Error::Database(e) if e.code().is_some_and(|code| is_refused_code(&code)))
}

/// Repeat `work` while the database refuses it, for about `limit`. It runs at
/// least once. Only for a read, one statement, the start of a transaction, or
/// work that changes nothing an earlier try stored.
pub async fn retry_refused<T, E, W: Future<Output = Result<T, E>>>(
    limit: Duration,
    refused: impl Fn(&E) -> bool,
    work: impl Fn() -> W,
) -> Result<T, E> {
    let begun = Instant::now();
    let mut pause = Duration::from_millis(100);
    loop {
        let done = work().await;
        if !matches!(&done, Err(e) if refused(e)) || begun.elapsed() + pause > limit {
            return done;
        }
        tokio::time::sleep(pause).await;
        pause = (pause * 2).min(Duration::from_secs(1));
    }
}

/// Start a write of the viewer. On SQLite it takes the write lock at once: a
/// transaction that reads first can fail when it wants the lock later. The
/// backup and the listener use [`crate::begin_write`].
pub async fn begin_viewer_write<D: Database>(
    pool: &Pool<D>,
) -> Result<Transaction<'static, D>, Error> {
    retry_refused(WRITE_RETRY, is_refused_sqlx_error, || async {
        if D::NAME == "SQLite" {
            pool.begin_with("BEGIN IMMEDIATE").await
        } else {
            pool.begin().await
        }
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn only_a_refusal_before_any_work_is_repeated() {
        for code in ["5", "6", "261", "262", "517", "55000"] {
            assert!(is_refused_code(code), "{code}");
        }
        // As a number, 22021 has the low byte 5.
        for code in [
            "", "8", "14", "19", "2067", "22021", "40001", "55P03", "57P01",
        ] {
            assert!(!is_refused_code(code), "{code}");
        }
        assert!(!is_refused_sqlx_error(&Error::PoolTimedOut));
    }

    #[tokio::test]
    async fn work_runs_once_or_until_it_is_accepted_or_the_time_is_over() {
        for (refusals, limit, runs, accepted) in [
            (0, 10_000, 1, true),
            (2, 10_000, 3, true),
            (9, 0, 1, false),
            // Tries at 0, 100 and 300 ms. The next pause ends after the limit.
            (9, 600, 3, false),
        ] {
            let ran = Cell::new(0);
            let done = retry_refused(
                Duration::from_millis(limit),
                |refused| *refused,
                || {
                    ran.set(ran.get() + 1);
                    std::future::ready(if ran.get() > refusals {
                        Ok(())
                    } else {
                        Err(true)
                    })
                },
            )
            .await;
            assert_eq!((ran.get(), done.is_ok()), (runs, accepted), "{refusals}");
        }
        let ran = Cell::new(0);
        let work = || {
            ran.set(ran.get() + 1);
            std::future::ready(Err::<(), _>(false))
        };
        assert!(
            retry_refused(WRITE_RETRY, |refused| *refused, work)
                .await
                .is_err()
        );
        assert_eq!(ran.get(), 1, "another error is not repeated");
    }

    /// Another program holds the lock longer than one wait of this pool.
    #[tokio::test]
    async fn a_write_starts_once_a_long_lock_ends() {
        let dir = tempfile::tempdir().unwrap();
        let url = format!("sqlite:///{}/archive.db", dir.path().display());
        let crate::Database::Sqlite(other) = crate::Database::connect(&url).await.unwrap() else {
            unreachable!()
        };
        let options = other.connect_options().as_ref().clone();
        let pool = sqlx::SqlitePool::connect_with(options.busy_timeout(Duration::from_millis(100)))
            .await
            .unwrap();
        let held = other.begin_with("BEGIN IMMEDIATE").await.unwrap();
        let (started, ()) = tokio::join!(begin_viewer_write(&pool), async {
            tokio::time::sleep(Duration::from_millis(600)).await;
            held.rollback().await.unwrap();
        });
        // It holds the write lock itself now, before its first statement.
        let started = started.unwrap();
        let error = pool.begin_with("BEGIN IMMEDIATE").await.unwrap_err();
        assert!(is_refused_sqlx_error(&error), "{error}");
        started.commit().await.unwrap();
    }
}
