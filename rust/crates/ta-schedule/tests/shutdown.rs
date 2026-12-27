// SPDX-License-Identifier: GPL-3.0-or-later
//! The end of the scheduler has one limit for all accounts.
use async_trait::async_trait;
use chrono::Utc;
use std::{
    future::{Future, pending},
    sync::Mutex,
    time::Duration,
};
use ta_schedule::{Tz, cron::Cron, runtime::*};
use tokio::time::{Instant, sleep};

const fn seconds(n: u64) -> Duration {
    Duration::from_secs(n)
}

/// The time that each step of the end takes, by account.
#[derive(Default)]
struct Slow {
    close: Vec<Duration>,
    disconnect: Vec<Duration>,
    drain: Duration,
    done: Mutex<Vec<String>>,
}

impl Slow {
    async fn step(&self, name: String, takes: Option<&Duration>) -> JobResult {
        sleep(takes.copied().unwrap_or_default()).await;
        self.done.lock().unwrap().push(name);
        Ok(())
    }

    /// The end after a stop request: how long it took, the steps that ended,
    /// and those that did not.
    async fn end(&self, again: impl Future<Output = ()>) -> (Duration, Vec<String>, Vec<Event>) {
        let accounts = self.close.len().max(self.disconnect.len());
        let settings = Settings {
            accounts: accounts.try_into().unwrap(),
            cron: Cron::parse("0 0 1 1 *", Tz::UTC).unwrap(),
            listener: true,
            fill_gaps: false,
            drain: Some(seconds(3600)),
        };
        let mut stop = Instant::now();
        let shutdown = async {
            sleep(seconds(20)).await;
            stop = Instant::now();
        };
        let (result, unfinished) =
            run_forever_until(self, &settings, Utc::now, shutdown, again).await;
        assert_eq!(result, Ok(()));
        (
            stop.elapsed(),
            self.done.lock().unwrap().clone(),
            unfinished,
        )
    }
}

#[async_trait]
impl BackupJobs for Slow {
    fn event(&self, event: Event) {
        panic!("{event:?}");
    }
    async fn heartbeat(&self, _: i64) -> JobResult {
        Ok(())
    }
    fn connection(&self, _: usize) -> Connection {
        Connection {
            generation: Some(1),
            connected: true,
            identified: true,
        }
    }
    async fn connect(&self, _: usize) -> JobResult {
        Ok(())
    }
    async fn ensure_connected(&self, _: usize) -> JobResult {
        Ok(())
    }
    async fn resolve_row(&self, index: usize) -> JobResult<i64> {
        Ok(index as i64)
    }
    async fn backup(&self, _: Account) -> JobResult {
        Ok(())
    }
    async fn fill_gaps(&self, _: Account) -> JobResult<u64> {
        Ok(0)
    }
    fn listener(&self, _: usize) -> Listener {
        Listener::Running
    }
    async fn attach(&self, _: Account) -> JobResult {
        Ok(())
    }
    async fn start_listener(&self, _: Account) -> JobResult {
        Ok(())
    }
    async fn reload_tracked_chats(&self, _: Account) -> JobResult {
        Ok(())
    }
    async fn close_listener(&self, i: usize) -> JobResult {
        self.step(format!("close{i}"), self.close.get(i - 1)).await
    }
    async fn open_drain(&self) -> JobResult {
        Ok(())
    }
    async fn drain_if_waiting(&self, _: Account) -> JobResult<DrainStats> {
        Ok(DrainStats::default())
    }
    async fn close_drain(&self) -> JobResult {
        self.step("drain".into(), Some(&self.drain)).await
    }
    async fn disconnect(&self, i: usize) -> JobResult {
        self.step(format!("disconnect{i}"), self.disconnect.get(i - 1))
            .await
    }
}

#[tokio::test(start_paused = true)]
async fn all_accounts_end_at_the_same_time() {
    let jobs = Slow {
        close: vec![seconds(2); 4],
        disconnect: vec![seconds(1); 4],
        ..Default::default()
    };
    let (took, done, unfinished) = jobs.end(pending()).await;
    // The timer of a paused clock can add a millisecond.
    assert!(took < seconds(3) + Duration::from_millis(10), "{took:?}");
    assert_eq!((done.len(), unfinished), (9, vec![]));
}

#[tokio::test(start_paused = true)]
async fn a_step_that_hangs_ends_at_the_limit_and_is_named() {
    let hour = seconds(3600);
    let jobs = Slow {
        close: vec![hour, seconds(1), Duration::ZERO],
        disconnect: vec![Duration::ZERO, Duration::ZERO, hour],
        ..Default::default()
    };
    let (took, done, unfinished) = jobs.end(pending()).await;
    assert!(took < TEARDOWN + Duration::from_millis(10), "{took:?}");
    assert_eq!(done, ["drain", "close3", "close2", "disconnect2"]);
    let expected = [
        Event::CloseListenerFailed(1),
        Event::DisconnectFailed(1),
        Event::DisconnectFailed(3),
    ];
    assert_eq!(unfinished, expected);
    // The drain holds back no account.
    let jobs = Slow {
        close: vec![Duration::ZERO],
        drain: hour,
        ..Default::default()
    };
    let (_, done, unfinished) = jobs.end(pending()).await;
    assert_eq!(done, ["close1", "disconnect1"]);
    assert_eq!(unfinished, [Event::CloseDrainFailed]);
}

#[tokio::test(start_paused = true)]
async fn a_second_signal_ends_the_wait() {
    let jobs = Slow {
        close: vec![seconds(3600), Duration::ZERO],
        ..Default::default()
    };
    // Its time starts with the end, not with the scheduler.
    let again = async { sleep(seconds(1)).await };
    let (took, done, unfinished) = jobs.end(again).await;
    assert!(took < seconds(1) + Duration::from_millis(10), "{took:?}");
    assert_eq!(done, ["drain", "close2", "disconnect2"]);
    assert_eq!(unfinished.len(), 2);
}
