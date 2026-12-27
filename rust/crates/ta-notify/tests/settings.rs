//! The program reads settings only through the startup snapshot, which holds
//! registered names alone. The snapshot belongs to one process, so this file
//! has one test.
use std::time::Duration;
use ta_config::v10::{Loaded, Role};
use ta_notify::event_webhook::RetryPolicy;

#[test]
fn the_retry_settings_reach_the_sender_through_the_startup_snapshot() {
    let vars = [
        ("EVENT_WEBHOOK_RETRY_HOURS", "72"),
        ("EVENT_WEBHOOK_RETRY_MAX_SECONDS", "3_600"),
    ]
    .map(|(key, value)| (key.to_owned(), value.to_owned()));
    Loaded::from_values(Role::Backup, vars.into(), false)
        .install()
        .unwrap();
    let policy = RetryPolicy::from_env();
    assert_eq!(policy.keep, Duration::from_secs(72 * 3600));
    assert_eq!(policy.max_delay, Duration::from_secs(3600));
}
