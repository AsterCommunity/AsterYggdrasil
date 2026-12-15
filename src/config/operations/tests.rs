use super::RuntimeOperationsPolicy;
use crate::config::operations::{
    MAIL_OUTBOX_DISPATCH_INTERVAL_SECS, MAIL_OUTBOX_RETENTION_DAYS,
    MAINTENANCE_CLEANUP_INTERVAL_SECS, TASK_RETENTION_DAYS,
};
use crate::config::test_support::snapshot;

#[test]
fn the_operations_policy_has_the_declared_defaults() {
    let policy = RuntimeOperationsPolicy::build(&snapshot(&[])).unwrap();
    assert_eq!(
        policy,
        RuntimeOperationsPolicy {
            background_task_dispatch_interval_secs: 5,
            background_task_dispatch_idle_max_interval_secs: 60,
            background_task_max_concurrency: 4,
            task_list_max_limit: 100,
            maintenance_cleanup_interval_secs: 3600,
            mail_outbox_dispatch_interval_secs: 5,
        }
    );
}

/// The pre-adoption fixture's outbox interval (MANIFEST §13) reads back.
#[test]
fn stored_values_are_read() {
    let policy = RuntimeOperationsPolicy::build(&snapshot(&[(
        MAIL_OUTBOX_DISPATCH_INTERVAL_SECS.key(),
        "2",
    )]))
    .unwrap();
    assert_eq!(policy.mail_outbox_dispatch_interval_secs, 2);
}

#[test]
fn zero_and_out_of_range_values_are_refused() {
    for (key, value) in [
        (MAIL_OUTBOX_DISPATCH_INTERVAL_SECS.key(), "0"),
        // The interval is Forge's upkeep interval: 60 seconds to one day.
        (MAINTENANCE_CLEANUP_INTERVAL_SECS.key(), "59"),
        (MAINTENANCE_CLEANUP_INTERVAL_SECS.key(), "86401"),
    ] {
        let error = RuntimeOperationsPolicy::build(&snapshot(&[(key, value)])).unwrap_err();
        assert_eq!(error.key(), key);
    }
}

/// The interval's bounds are Forge's upkeep interval's: both ends are accepted.
#[test]
fn the_maintenance_interval_accepts_both_bounds() {
    for (stored, secs) in [("60", 60), ("86400", 86_400)] {
        let policy = RuntimeOperationsPolicy::build(&snapshot(&[(
            MAINTENANCE_CLEANUP_INTERVAL_SECS.key(),
            stored,
        )]))
        .unwrap();
        assert_eq!(policy.maintenance_cleanup_interval_secs, secs);
    }
}

/// The mail outbox retention Forge's upkeep reads: 30 days by default, 0 keeps forever, and at
/// most 100 years.
#[test]
fn the_mail_outbox_retention_is_forges_retention_days() {
    let read = |stored: &[(&str, &str)]| {
        MAIL_OUTBOX_RETENTION_DAYS
            .read(&snapshot(stored))
            .map(u64::from)
    };
    assert_eq!(read(&[]).unwrap(), 30);
    let key = MAIL_OUTBOX_RETENTION_DAYS.key();
    assert_eq!(read(&[(key, "0")]).unwrap(), 0);
    assert_eq!(read(&[(key, "36500")]).unwrap(), 36_500);
    assert!(read(&[(key, "36501")]).is_err());
    assert!(read(&[(key, "-1")]).is_err());
}

/// The finished-task retention Forge's queue upkeep reads: 1 day by default (master's 24 hours),
/// 0 keeps forever, and at most 100 years.
#[test]
fn the_task_retention_is_forges_retention_days() {
    let read = |stored: &[(&str, &str)]| TASK_RETENTION_DAYS.read(&snapshot(stored)).map(u64::from);
    assert_eq!(read(&[]).unwrap(), 1);
    let key = TASK_RETENTION_DAYS.key();
    assert_eq!(read(&[(key, "0")]).unwrap(), 0);
    assert_eq!(read(&[(key, "36500")]).unwrap(), 36_500);
    assert!(read(&[(key, "36501")]).is_err());
    assert!(read(&[(key, "-1")]).is_err());
}
