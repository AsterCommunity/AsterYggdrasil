use super::*;
use aster_forge_tasks::BackgroundTaskSpec;

#[test]
fn payload_and_result_roundtrip_through_the_typed_envelopes() {
    let payload = TaskPayload::AccountPurge(AccountPurgeTaskPayload { account_id: 42 });
    let encoded = serde_json::to_string(&payload).expect("payload should serialize");
    assert_eq!(encoded, r#"{"kind":"account_purge","account_id":42}"#);
    let decoded: TaskPayload = serde_json::from_str(&encoded).expect("payload should decode");
    assert_eq!(decoded, payload);

    let result = TaskResult::AccountPurge(AccountPurgeTaskResult {
        purged: true,
        profiles: 2,
        profile_textures: 3,
        wardrobe_textures: 1,
    });
    let encoded = serde_json::to_string(&result).expect("result should serialize");
    let decoded: TaskResult = serde_json::from_str(&encoded).expect("result should decode");
    assert_eq!(decoded, result);
}

#[test]
fn spec_binds_kind_lane_and_attempts() {
    let runtime_config = RuntimeConfig::load_at_startup(Vec::new()).expect("defaults load");
    assert_eq!(AccountPurgeTask::KIND, BackgroundTaskKind::AccountPurge);
    assert_eq!(BackgroundTaskKind::AccountPurge.as_str(), "account_purge");
    assert_eq!(AccountPurgeTask::lane(), TaskLane::Fallback);
    assert_eq!(AccountPurgeTask::max_attempts(&runtime_config), 5);
    assert!(AccountPurgeTask::step_specs().is_empty());
}

#[test]
fn transient_failures_retry_and_refusals_do_not() {
    assert_eq!(
        AccountPurgeTask::retry_class(&AsterError::database_connection("down")),
        aster_forge_tasks::TaskRetryClass::Auto
    );
    assert_eq!(
        AccountPurgeTask::retry_class(&AsterError::internal_error("object store timed out")),
        aster_forge_tasks::TaskRetryClass::Auto
    );
    assert_eq!(
        AccountPurgeTask::retry_class(&AsterError::validation_error("bad payload")),
        aster_forge_tasks::TaskRetryClass::Never
    );
}
