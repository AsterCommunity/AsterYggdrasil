use aster_yggdrasil_model::types::audit::AuditAction;

use super::{AuditLogRuntimeSettings, RecordedAuditActions};
use crate::config::audit::{
    AUDIT_LOG_ENABLED, AUDIT_LOG_RECORDED_ACTIONS, AUDIT_LOG_RETENTION_DAYS,
};
use crate::config::test_support::snapshot;

#[test]
fn every_action_is_recorded_by_default() {
    let settings = AuditLogRuntimeSettings::build(&snapshot(&[])).unwrap();
    for &action in AuditAction::ALL {
        assert!(settings.should_record(action), "{action:?}");
    }
}

#[test]
fn the_master_switch_turns_every_action_off() {
    let settings =
        AuditLogRuntimeSettings::build(&snapshot(&[(AUDIT_LOG_ENABLED.key(), "false")])).unwrap();
    assert!(!settings.should_record(AuditAction::ConfigUpdate));
}

/// An explicit list records exactly its actions: an action a later release adds stays off
/// until an admin adds it.
#[test]
fn an_explicit_list_records_exactly_its_actions() {
    let stored = serde_json::to_string(&[AuditAction::ConfigUpdate.as_str()]).unwrap();
    let settings =
        AuditLogRuntimeSettings::build(&snapshot(&[(AUDIT_LOG_RECORDED_ACTIONS.key(), &stored)]))
            .unwrap();
    assert!(settings.should_record(AuditAction::ConfigUpdate));
    let others = AuditAction::ALL
        .iter()
        .copied()
        .filter(|action| *action != AuditAction::ConfigUpdate);
    for action in others {
        assert!(!settings.should_record(action), "{action:?}");
    }
}

#[test]
fn the_stored_form_is_in_authoritative_order_and_unknown_names_are_refused() {
    let all = RecordedAuditActions::all();
    let reversed: Vec<&str> = AuditAction::ALL.iter().rev().map(|a| a.as_str()).collect();
    let parsed: RecordedAuditActions = serde_json::to_string(&reversed).unwrap().parse().unwrap();
    assert_eq!(parsed, all);
    assert_eq!(parsed.to_string(), all.to_string());
    assert!(r#"["no_such_action"]"#.parse::<RecordedAuditActions>().is_err());
    let error = AuditLogRuntimeSettings::build(&snapshot(&[(
        AUDIT_LOG_RECORDED_ACTIONS.key(),
        r#"["no_such_action"]"#,
    )]))
    .unwrap_err();
    assert_eq!(error.key(), AUDIT_LOG_RECORDED_ACTIONS.key());
}

/// The audit retention is Forge's retention days: 180 by default, and 0 now keeps the records
/// forever instead of being refused.
#[test]
fn the_audit_retention_is_forges_retention_days() {
    let read = |stored: &[(&str, &str)]| {
        AUDIT_LOG_RETENTION_DAYS
            .read(&snapshot(stored))
            .map(u64::from)
    };
    assert_eq!(read(&[]).unwrap(), 180);
    let key = AUDIT_LOG_RETENTION_DAYS.key();
    assert_eq!(read(&[(key, "0")]).unwrap(), 0);
    assert!(read(&[(key, "36501")]).is_err());
}

/// A stored 0 is what Forge's audit upkeep reads as keep forever: nothing is deleted.
#[test]
fn a_stored_zero_keeps_audit_records_forever() {
    let days = AUDIT_LOG_RETENTION_DAYS
        .read(&snapshot(&[(AUDIT_LOG_RETENTION_DAYS.key(), "0")]))
        .unwrap();
    assert_eq!(
        aster_forge_tasks::Retention::from(days),
        aster_forge_tasks::Retention::Forever
    );
}
