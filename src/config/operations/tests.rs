use super::RuntimeOperationsPolicy;
use crate::config::definitions::{
    BACKGROUND_TASK_MAX_ATTEMPTS, MAIL_OUTBOX_DISPATCH_INTERVAL_SECS, TASK_RETENTION_HOURS,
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
            background_task_max_attempts: 3,
            task_retention_hours: 24,
            task_list_max_limit: 100,
            maintenance_cleanup_interval_secs: 3600,
            mail_outbox_dispatch_interval_secs: 5,
        }
    );
}

/// The pre-adoption fixture's outbox interval (MANIFEST §13) reads back.
#[test]
fn stored_values_are_read() {
    let policy = RuntimeOperationsPolicy::build(&snapshot(&[
        (MAIL_OUTBOX_DISPATCH_INTERVAL_SECS.key(), "2"),
        (BACKGROUND_TASK_MAX_ATTEMPTS.key(), "2147483647"),
    ]))
    .unwrap();
    assert_eq!(policy.mail_outbox_dispatch_interval_secs, 2);
    assert_eq!(policy.background_task_max_attempts, i32::MAX);
}

#[test]
fn zero_and_out_of_range_values_are_refused() {
    for (key, value) in [
        (MAIL_OUTBOX_DISPATCH_INTERVAL_SECS.key(), "0"),
        (BACKGROUND_TASK_MAX_ATTEMPTS.key(), "2147483648"),
        (TASK_RETENTION_HOURS.key(), "-1"),
    ] {
        let error = RuntimeOperationsPolicy::build(&snapshot(&[(key, value)])).unwrap_err();
        assert_eq!(error.key(), key);
    }
}
