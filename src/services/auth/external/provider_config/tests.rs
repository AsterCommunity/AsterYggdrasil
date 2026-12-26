use aster_forge_auth::external::sign_in::AccountCreation;
use aster_forge_external_auth::provider::{
    ExternalAuthProviderOptions, MicrosoftExternalAuthProviderOptions,
};
use aster_yggdrasil_model::entities::external_auth_provider;
use aster_yggdrasil_model::types::external_auth::{
    ExternalAuthAccountCreation, ExternalAuthProtocol, ExternalAuthProviderKind,
    StoredExternalAuthProviderOptions,
};

use super::{MailDelivery, config_with_secret, provider_policy, stored_options};
use crate::api::error_code::AsterErrorCode;

fn provider_with_options(options: &str) -> external_auth_provider::Model {
    let now = crate::runtime::clock::system_clock()
        .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
        .expect("the system clock should read");
    external_auth_provider::Model {
        id: 7,
        key: "corp".to_string(),
        display_name: "Corp".to_string(),
        icon_url: None,
        provider_kind: ExternalAuthProviderKind::Microsoft,
        protocol: ExternalAuthProtocol::Oidc,
        options: StoredExternalAuthProviderOptions(options.to_string()),
        issuer_url: None,
        authorization_url: None,
        token_url: None,
        userinfo_url: None,
        client_id: "client".to_string(),
        sealed_client_secret: None,
        scopes: "openid".to_string(),
        enabled: true,
        account_creation: ExternalAuthAccountCreation::AfterMailConfirmation,
        subject_claim: None,
        username_claim: None,
        display_name_claim: None,
        email_claim: None,
        email_verified_claim: None,
        groups_claim: None,
        avatar_url_claim: None,
        allowed_domains: None,
        authoritative_domains: None,
        trusted_tenant: None,
        created_at: now,
        updated_at: now,
    }
}

#[test]
fn empty_or_blank_stored_options_mean_no_options() {
    for stored in ["", "  ", StoredExternalAuthProviderOptions::EMPTY_JSON] {
        assert_eq!(
            stored_options(&provider_with_options(stored)).unwrap(),
            ExternalAuthProviderOptions::default(),
            "{stored:?}"
        );
    }
}

#[test]
fn stored_options_are_read_and_normalized() {
    let options = stored_options(&provider_with_options(
        r#"{"microsoft":{"tenant":"  organizations  "}}"#,
    ))
    .unwrap();
    assert_eq!(
        options.microsoft,
        Some(MicrosoftExternalAuthProviderOptions::new("organizations"))
    );
}

#[test]
fn corrupt_stored_options_refuse_as_a_misconfigured_provider() {
    for stored in [r#"{"microsoft":"#, "not json", r#"{"microsoft":5}"#] {
        let error = stored_options(&provider_with_options(stored)).unwrap_err();
        assert_eq!(
            error.api_error_code(),
            AsterErrorCode::ExternalAuthProviderMisconfigured,
            "{stored:?}"
        );
        assert!(
            !error.message().contains(stored),
            "the stored value is never answered: {stored:?}"
        );
    }
}

#[test]
fn the_driver_configuration_refuses_corrupt_stored_options() {
    let error = config_with_secret(&provider_with_options("not json"), None).unwrap_err();
    assert_eq!(
        error.api_error_code(),
        AsterErrorCode::ExternalAuthProviderMisconfigured
    );
}

#[test]
fn after_mail_confirmation_is_immediate_without_mail_delivery() {
    let mut provider = provider_with_options("");
    provider.account_creation = ExternalAuthAccountCreation::AfterMailConfirmation;

    assert_eq!(
        provider_policy(&provider, true, MailDelivery::Configured)
            .unwrap()
            .provider
            .account_creation,
        AccountCreation::AfterMailConfirmation
    );
    assert_eq!(
        provider_policy(&provider, true, MailDelivery::Unconfigured)
            .unwrap()
            .provider
            .account_creation,
        AccountCreation::Immediate
    );

    provider.account_creation = ExternalAuthAccountCreation::Immediate;
    for mail_delivery in [MailDelivery::Configured, MailDelivery::Unconfigured] {
        assert_eq!(
            provider_policy(&provider, true, mail_delivery)
                .unwrap()
                .provider
                .account_creation,
            AccountCreation::Immediate,
            "mail_delivery {mail_delivery:?}"
        );
    }
}

#[test]
fn the_provider_policy_carries_registration_and_domain_rules() {
    let mut provider = provider_with_options("");
    provider.allowed_domains = Some(r#"["example.com","example.org"]"#.to_string());
    provider.authoritative_domains = Some(r#"["example.org"]"#.to_string());

    let policy = provider_policy(&provider, false, MailDelivery::Unconfigured).unwrap();
    assert!(!policy.provider.registration_open);
    assert_eq!(
        policy.provider.allowed_domains,
        Some(vec!["example.com".to_string(), "example.org".to_string()])
    );
    assert_eq!(
        policy.provider.authoritative_domains,
        vec!["example.org".to_string()]
    );
}

#[test]
fn mail_delivery_reads_the_mail_settings_and_refuses_the_mail_step_without_them() {
    use crate::config::RuntimeConfig;
    use crate::config::mail::{MAIL_FROM_ADDRESS, MAIL_SMTP_HOST};
    use crate::config::test_support::entry;

    let runtime_config = |rows: &[(&str, &str)]| {
        RuntimeConfig::load_at_startup(rows.iter().map(|(key, value)| entry(key, value)).collect())
            .expect("the settings load")
    };

    let without = MailDelivery::of(&runtime_config(&[]));
    assert_eq!(without, MailDelivery::Unconfigured);
    let error = without.require_configured().unwrap_err();
    assert_eq!(error.api_error_code(), AsterErrorCode::MailNotConfigured);

    let with = MailDelivery::of(&runtime_config(&[
        (MAIL_SMTP_HOST.key(), "smtp.example.com"),
        (MAIL_FROM_ADDRESS.key(), "noreply@example.com"),
    ]));
    assert_eq!(with, MailDelivery::Configured);
    assert!(with.require_configured().is_ok());
}
