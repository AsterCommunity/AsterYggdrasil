use super::{
    ConfigValue, delete, delete_with_audit, get_by_key, list_cursor,
    rewrite_template_branding_description, set_with_audit, set_with_visibility,
};
use crate::config::branding::{BRANDING_DESCRIPTION, BRANDING_TITLE, DEFAULT_BRANDING_DESCRIPTION};
use crate::config::definitions::CONFIG_REGISTRY;
use crate::config::site_url::PUBLIC_SITE_URL;
use crate::config::site_url::public_site_urls;
use crate::runtime::AppState;
use crate::runtime::test_support;
use crate::services::ops::audit::AuditContext;
use crate::services::ops::config::SystemConfig;
use crate::services::ops::config::system::SystemConfigMutationState;
use aster_forge_api::PageLimit;
use aster_forge_config::system::{
    ConfigSensitivity, ConfigSource, ConfigValueType, ConfigVisibility, SystemConfigEntry,
    ValueRewrite, config_value_audit_string,
};

async fn build_test_state() -> AppState {
    test_support::setup_state().await
}

async fn set(
    state: &impl SystemConfigMutationState,
    key: &str,
    value: impl Into<ConfigValue>,
    updated_by: i64,
) -> crate::errors::Result<SystemConfig> {
    tracing::debug!(key, "setting system config");
    set_with_visibility(state, key, value, None, updated_by).await
}

#[test]
fn system_config_value_storage_rules_match_value_type() {
    assert_eq!(
        ConfigValue::String("value".to_string())
            .to_storage_for_type(ConfigValueType::String)
            .unwrap(),
        "value"
    );
    assert_eq!(
        ConfigValue::String("value".to_string())
            .to_storage_for_type(ConfigValueType::StringEnum)
            .unwrap(),
        "value"
    );
    assert_eq!(
        ConfigValue::StringArray(vec!["a".to_string(), "b".to_string()])
            .to_storage_for_type(ConfigValueType::StringArray)
            .unwrap(),
        r#"["a","b"]"#
    );
    assert_eq!(
        config_value_audit_string(
            ConfigValueType::StringArray,
            r#"["b","a"]"#.to_string(),
            ConfigSensitivity::NotSensitive,
            |_| {}
        ),
        r#"["b","a"]"#
    );
    assert!(
        ConfigValue::String("not-an-array".to_string())
            .to_storage_for_type(ConfigValueType::StringArray)
            .is_err()
    );
    assert!(
        ConfigValue::StringArray(vec!["a".to_string()])
            .to_storage_for_type(ConfigValueType::String)
            .is_err()
    );
}

#[test]
fn system_config_response_redacts_sensitive_values_and_parses_lists() {
    let mut model = system_config_model("demo.list", r#"["a","b"]"#);
    model.value_type = ConfigValueType::StringArray;
    let config = super::SystemConfig::from(model);
    assert_eq!(
        config.value,
        ConfigValue::StringArray(vec!["a".to_string(), "b".to_string()])
    );

    let mut sensitive = system_config_model("demo.secret", "secret");
    sensitive.is_sensitive = true;
    let config = super::SystemConfig::from(sensitive);
    assert_eq!(
        config.value,
        ConfigValue::String("***REDACTED***".to_string())
    );

    let mut invalid_list = system_config_model("demo.invalid", "not json");
    invalid_list.value_type = ConfigValueType::StringArray;
    let config = super::SystemConfig::from(invalid_list);
    assert_eq!(config.value, ConfigValue::StringArray(Vec::new()));
}

fn system_config_model(key: &str, value: &str) -> SystemConfigEntry {
    SystemConfigEntry {
        id: 1,
        key: key.to_string(),
        value: value.to_string(),
        value_type: ConfigValueType::String,
        requires_restart: false,
        is_sensitive: false,
        source: ConfigSource::System,
        visibility: ConfigVisibility::Private,
        namespace: String::new(),
        category: String::new(),
        description: String::new(),
        updated_at: crate::runtime::clock::system_clock()
            .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
            .expect("the system clock should read"),
        updated_by: None,
    }
}

#[tokio::test]
async fn list_get_and_set_system_config_updates_runtime_snapshot() {
    let state = build_test_state().await;

    let page = list_cursor(
        &state,
        PageLimit::new(2, aster_forge_config::system::SYSTEM_CONFIG_PAGE_MAX_LIMIT),
        None,
    )
    .await
    .unwrap();
    assert_eq!(
        page.total,
        u64::try_from(CONFIG_REGISTRY.definitions().len()).unwrap()
    );
    assert_eq!(page.limit, 2);
    assert!(page.next_cursor.is_some());
    assert_eq!(page.items.len(), 2);

    let initial = get_by_key(&state, BRANDING_TITLE.key()).await.unwrap();
    assert_eq!(initial.key, BRANDING_TITLE.key());
    assert_eq!(
        initial.value,
        ConfigValue::String("AsterYggdrasil".to_string())
    );
    assert_eq!(initial.source, ConfigSource::System);

    let updated = set(&state, BRANDING_TITLE.key(), "  Template Title  ", 42)
        .await
        .unwrap();
    assert_eq!(
        updated.value,
        ConfigValue::String("Template Title".to_string())
    );
    assert_eq!(updated.updated_by, Some(42));
    assert_eq!(state.runtime_config().branding().title, "Template Title");

    let origins = set(
        &state,
        PUBLIC_SITE_URL.key(),
        vec![
            "https://forge.example.com/".to_string(),
            " https://admin.example.com ".to_string(),
        ],
        43,
    )
    .await
    .unwrap();
    assert_eq!(
        origins.value,
        ConfigValue::StringArray(vec![
            "https://forge.example.com".to_string(),
            "https://admin.example.com".to_string(),
        ])
    );
    assert_eq!(
        public_site_urls(state.runtime_config()),
        vec![
            "https://forge.example.com".to_string(),
            "https://admin.example.com".to_string(),
        ]
    );

    let error = set(&state, PUBLIC_SITE_URL.key(), "not-an-array", 44)
        .await
        .unwrap_err();
    assert!(error.message().contains("must be a JSON array"));

    let missing = get_by_key(&state, "missing.config.key").await.unwrap_err();
    assert!(missing.message().contains("missing.config.key"));
}

#[tokio::test]
async fn custom_config_visibility_is_mutable_but_system_visibility_is_fixed() {
    let state = build_test_state().await;

    let custom = set_with_visibility(
        &state,
        "custom.banner",
        "hello",
        Some(ConfigVisibility::Public),
        7,
    )
    .await
    .unwrap();
    assert_eq!(custom.source, ConfigSource::Custom);
    assert_eq!(custom.visibility, ConfigVisibility::Public);
    assert_eq!(
        get_by_key(&state, "custom.banner").await.unwrap().value,
        ConfigValue::String("hello".to_string())
    );

    let updated = set_with_visibility(
        &state,
        "custom.banner",
        "hello again",
        Some(ConfigVisibility::Authenticated),
        8,
    )
    .await
    .unwrap();
    assert_eq!(updated.id, custom.id);
    assert_eq!(updated.visibility, ConfigVisibility::Authenticated);
    assert_eq!(
        get_by_key(&state, "custom.banner").await.unwrap().value,
        ConfigValue::String("hello again".to_string())
    );

    let error = set_with_visibility(
        &state,
        BRANDING_TITLE.key(),
        "Visible Title",
        Some(ConfigVisibility::Public),
        9,
    )
    .await
    .unwrap_err();
    assert!(
        error
            .message()
            .contains("visibility can only be changed for custom configuration")
    );
}

#[tokio::test]
async fn delete_removes_custom_config_from_storage_and_runtime_snapshot() {
    let state = build_test_state().await;
    set_with_visibility(
        &state,
        "custom.delete_me",
        "value",
        Some(ConfigVisibility::Public),
        7,
    )
    .await
    .unwrap();

    delete(&state, "custom.delete_me").await.unwrap();
    assert!(
        state
            .system_config()
            .find("custom.delete_me")
            .await
            .unwrap()
            .is_none()
    );

    let system_error = delete(&state, BRANDING_TITLE.key()).await.unwrap_err();
    assert!(
        system_error
            .message()
            .contains("cannot delete system configuration")
    );

    let missing = delete(&state, "custom.missing").await.unwrap_err();
    assert!(missing.message().contains("custom.missing"));
}

#[tokio::test]
async fn audit_wrapped_mutations_keep_primary_config_behavior() {
    let state = build_test_state().await;
    let audit_ctx = AuditContext {
        user_id: 99,
        ip_address: Some("127.0.0.1".to_string()),
        user_agent: Some("config-service-test".to_string()),
    };

    let updated = set_with_audit(
        &state,
        BRANDING_TITLE.key(),
        &ConfigValue::String("Audited Title".to_string()),
        99,
        &audit_ctx,
    )
    .await
    .unwrap();
    assert_eq!(
        updated.value,
        ConfigValue::String("Audited Title".to_string())
    );
    assert_eq!(state.runtime_config().branding().title, "Audited Title");

    set_with_visibility(
        &state,
        "custom.audit_delete",
        "value",
        Some(ConfigVisibility::Public),
        99,
    )
    .await
    .unwrap();
    delete_with_audit(&state, "custom.audit_delete", &audit_ctx)
        .await
        .unwrap();

    assert!(
        state
            .system_config()
            .find("custom.audit_delete")
            .await
            .unwrap()
            .is_none()
    );
}

/// The SMTP password is write-only: a write seals it, the API answers only "set" or "not set",
/// the redacted placeholder keeps it, a blank value clears it, and the SMTP transport opens it.
#[tokio::test]
async fn the_smtp_password_is_sealed_and_write_only() {
    use super::SealedValueState;
    use crate::config::mail::MAIL_SMTP_PASSWORD;

    let state = build_test_state().await;
    let initial = get_by_key(&state, MAIL_SMTP_PASSWORD.key()).await.unwrap();
    assert_eq!(initial.sealed, Some(SealedValueState::NotSet));

    let saved = set(&state, MAIL_SMTP_PASSWORD.key(), " smtp secret ", 7)
        .await
        .unwrap();
    assert_eq!(saved.sealed, Some(SealedValueState::Set));
    assert_eq!(saved.value, ConfigValue::redacted());
    let stored = state
        .system_config()
        .find(MAIL_SMTP_PASSWORD.key())
        .await
        .unwrap()
        .unwrap()
        .value;
    assert!(!stored.contains("smtp secret"), "stored sealed");
    let opened = state
        .runtime_config()
        .mail_settings()
        .open(&state.config().secrets.keys())
        .unwrap();
    assert_eq!(opened.smtp_password, " smtp secret ");
    assert!(
        state
            .runtime_config()
            .mail_settings()
            .sender()
            .smtp_password
            .is_empty()
    );

    let kept = set(&state, MAIL_SMTP_PASSWORD.key(), ConfigValue::REDACTED, 8)
        .await
        .unwrap();
    assert_eq!(kept.sealed, Some(SealedValueState::Set));
    assert_eq!(
        state
            .system_config()
            .find(MAIL_SMTP_PASSWORD.key())
            .await
            .unwrap()
            .unwrap()
            .value,
        stored
    );

    let cleared = set(&state, MAIL_SMTP_PASSWORD.key(), "  ", 9)
        .await
        .unwrap();
    assert_eq!(cleared.sealed, Some(SealedValueState::NotSet));
    assert_eq!(
        state
            .runtime_config()
            .mail_settings()
            .open(&state.config().secrets.keys())
            .unwrap()
            .smtp_password,
        ""
    );

    // Every other setting has no sealed state.
    assert_eq!(
        get_by_key(&state, BRANDING_TITLE.key())
            .await
            .unwrap()
            .sealed,
        None
    );
}

/// The signing key pair is written only by the rotate action and startup.
#[tokio::test]
async fn the_signing_key_pair_is_not_written_directly() {
    use crate::config::yggdrasil::{
        YGGDRASIL_SIGNATURE_PRIVATE_KEY, YGGDRASIL_SIGNATURE_PUBLIC_KEY,
    };

    let state = build_test_state().await;
    for key in [
        YGGDRASIL_SIGNATURE_PRIVATE_KEY.key(),
        YGGDRASIL_SIGNATURE_PUBLIC_KEY.key(),
    ] {
        let error = set(&state, key, "-----BEGIN PRIVATE KEY-----", 7)
            .await
            .unwrap_err();
        assert!(
            error.message().contains("rotate_yggdrasil_signature_key"),
            "{key}"
        );
    }
}

/// The link switch rule runs on the administrator's save: a refused write stores nothing and
/// leaves the runtime values as they were, in both directions.
#[tokio::test]
async fn a_refused_link_setting_writes_nothing() {
    use crate::config::auth_runtime::AUTH_REGISTER_ACTIVATION_ENABLED;
    use crate::config::mail::{MAIL_FROM_ADDRESS, MAIL_SMTP_HOST};

    let state = build_test_state().await;
    set(&state, MAIL_SMTP_HOST.key(), "smtp.example.com", 1)
        .await
        .unwrap();
    set(&state, MAIL_FROM_ADDRESS.key(), "noreply@example.com", 1)
        .await
        .unwrap();
    let activation = || async {
        get_by_key(&state, AUTH_REGISTER_ACTIVATION_ENABLED.key())
            .await
            .unwrap()
            .value
    };
    let before = activation().await;

    set(&state, AUTH_REGISTER_ACTIVATION_ENABLED.key(), "true", 1)
        .await
        .expect_err("no public site URL for the activation link");
    assert_eq!(activation().await, before, "nothing stored");
    assert!(
        !AUTH_REGISTER_ACTIVATION_ENABLED
            .read(&**state.runtime_config().values())
            .unwrap()
            .get(),
        "the runtime value is unchanged"
    );

    let site = ConfigValue::StringArray(vec!["https://skins.example.org".to_owned()]);
    set(&state, PUBLIC_SITE_URL.key(), site.clone(), 1)
        .await
        .unwrap();
    set(&state, AUTH_REGISTER_ACTIVATION_ENABLED.key(), "true", 1)
        .await
        .expect("allowed with a public site URL");
    set(
        &state,
        PUBLIC_SITE_URL.key(),
        ConfigValue::StringArray(Vec::new()),
        1,
    )
    .await
    .expect_err("the activation link needs it");
    assert_eq!(
        get_by_key(&state, PUBLIC_SITE_URL.key())
            .await
            .unwrap()
            .value,
        site,
        "nothing stored"
    );
    assert_eq!(
        public_site_urls(state.runtime_config()),
        vec!["https://skins.example.org".to_owned()],
        "the runtime value is unchanged"
    );
}

#[tokio::test]
async fn startup_rewrite_replaces_a_template_placeholder_description() {
    let state = build_test_state().await;
    set(
        &state,
        BRANDING_DESCRIPTION.key(),
        "Reusable Aster service foundation",
        1,
    )
    .await
    .expect("the placeholder description should store");

    let rewrite = rewrite_template_branding_description(state.system_config(), state.writer_db())
        .await
        .expect("the rewrite should succeed");
    assert_eq!(rewrite, ValueRewrite::Rewritten);

    let stored = state
        .system_config()
        .find(BRANDING_DESCRIPTION.key())
        .await
        .expect("the branding row lookup should succeed")
        .expect("the branding row should exist");
    assert_eq!(stored.value, DEFAULT_BRANDING_DESCRIPTION.as_str());
}

#[tokio::test]
async fn startup_rewrite_leaves_a_customized_description_alone() {
    let state = build_test_state().await;
    set(
        &state,
        BRANDING_DESCRIPTION.key(),
        "Seed Craft Test Site",
        1,
    )
    .await
    .expect("the customized description should store");

    let rewrite = rewrite_template_branding_description(state.system_config(), state.writer_db())
        .await
        .expect("the rewrite should succeed");
    assert_eq!(rewrite, ValueRewrite::Declined);

    let stored = state
        .system_config()
        .find(BRANDING_DESCRIPTION.key())
        .await
        .expect("the branding row lookup should succeed")
        .expect("the branding row should exist");
    assert_eq!(stored.value, "Seed Craft Test Site");
}

#[tokio::test]
async fn startup_rewrite_is_idempotent() {
    let state = build_test_state().await;
    set(
        &state,
        BRANDING_DESCRIPTION.key(),
        "Reusable Rust and React service foundation",
        1,
    )
    .await
    .expect("the placeholder description should store");

    let first = rewrite_template_branding_description(state.system_config(), state.writer_db())
        .await
        .expect("the first rewrite should succeed");
    assert_eq!(first, ValueRewrite::Rewritten);

    let second = rewrite_template_branding_description(state.system_config(), state.writer_db())
        .await
        .expect("the second rewrite should succeed");
    // The rewritten row now holds the real default, which is not a placeholder any more, so
    // the rewrite declines it: no write happens on any boot after the first.
    assert_eq!(second, ValueRewrite::Declined);

    let stored = state
        .system_config()
        .find(BRANDING_DESCRIPTION.key())
        .await
        .expect("the branding row lookup should succeed")
        .expect("the branding row should exist");
    assert_eq!(stored.value, DEFAULT_BRANDING_DESCRIPTION.as_str());
}
