#![expect(
    clippy::indexing_slicing,
    reason = "Test-only code: assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]

use std::collections::{BTreeMap, BTreeSet};

use aster_forge_config::testing::assert_setting_round_trips;

use super::*;
use crate::config::audit::AUDIT_LOG_RECORDED_ACTIONS;
use crate::config::auth_runtime::{
    AUTH_ACCESS_TOKEN_TTL_SECS, AUTH_CAPTCHA_PRESET, AUTH_LOCAL_EMAIL_ALLOWLIST,
    AUTH_REGISTER_ACTIVATION_ENABLED, AUTH_REGISTER_ACTIVATION_TTL_SECS,
    AUTH_USER_INVITATION_TTL_SECS,
};
use crate::config::branding::{BRANDING_FAVICON_URL, BRANDING_TITLE};
use crate::config::cors::CORS_ALLOWED_ORIGINS;
use crate::config::mail::{MAIL_FROM_NAME, MAIL_SMTP_PASSWORD, MAIL_SMTP_PORT};
use crate::config::site_url::PUBLIC_SITE_URL;
use crate::config::texture_preview::{
    TEXTURE_PREVIEW_3D_CENTER_Y, TEXTURE_PREVIEW_3D_FRONT_YAW, TEXTURE_PREVIEW_3D_SCALE,
    TEXTURE_PREVIEW_BACKGROUND, TEXTURE_PREVIEW_ENGINE,
};
use crate::config::yggdrasil::{
    YGGDRASIL_IMPLEMENTATION_NAME, YGGDRASIL_MAX_TEXTURE_PIXELS, YGGDRASIL_PROFILE_NAME_POLICY,
    YGGDRASIL_PUBLIC_BASE_URL, YGGDRASIL_SIGNATURE_PRIVATE_KEY, YGGDRASIL_SKIN_DOMAINS,
    YGGDRASIL_TEXTURE_PUBLIC_BASE_URL,
};

#[test]
fn every_setting_uses_an_allowed_category() {
    CONFIG_REGISTRY
        .validate_categories(SYSTEM_CONFIG_ALLOWED_CATEGORIES)
        .unwrap();
    let unique: BTreeSet<_> = SYSTEM_CONFIG_ALLOWED_CATEGORIES.iter().collect();
    assert_eq!(unique.len(), SYSTEM_CONFIG_ALLOWED_CATEGORIES.len());
}

#[test]
fn deprecated_keys_are_not_registered() {
    for key in DEPRECATED_SYSTEM_CONFIG_KEYS {
        assert!(!CONFIG_REGISTRY.contains_key(key), "{key}");
    }
}

/// The registry still declares every key earlier releases stored (MANIFEST §13 lists 106
/// rows), so each stored row stays readable under its key; the address-in-use and the
/// sign-in-method-added mails add two each, the implementation-name and profile-name-policy
/// settings add one each, and the retired cookie switch (`auth_cookie_secure`, now deleted at
/// startup) goes.
#[test]
fn every_earlier_key_is_still_declared() {
    assert_eq!(CONFIG_REGISTRY.definitions().len(), 112);
    for key in [
        "public_site_url",
        "branding_title",
        "branding_description",
        "yggdrasil_server_name",
        "auth_allow_user_registration",
        "auth_register_activation_enabled",
        "auth_local_email_blocklist",
        "auth_register_activation_ttl_secs",
        "auth_user_invitation_ttl_secs",
        "auth_contact_change_ttl_secs",
        "auth_password_reset_ttl_secs",
        "auth_contact_verification_resend_cooldown_secs",
        "auth_password_reset_request_cooldown_secs",
        "mail_smtp_host",
        "mail_smtp_port",
        "mail_security",
        "mail_from_address",
        "mail_from_name",
        "mail_outbox_dispatch_interval_secs",
        "yggdrasil_signature_private_key",
        "yggdrasil_signature_public_key",
        "yggdrasil_profile_name_policy",
    ] {
        assert!(CONFIG_REGISTRY.contains_key(key), "{key}");
    }
}

/// The defaults are stored as before the typed keys (the float constants too), so a seeded
/// instance and an upgraded one hold the same rows.
#[test]
fn the_seeded_defaults_keep_their_stored_form() {
    let seeds = CONFIG_REGISTRY.default_seed_records().unwrap();
    let by_key: BTreeMap<_, _> = seeds
        .iter()
        .map(|seed| (seed.key.as_str(), seed.value.as_str()))
        .collect();
    for (key, stored) in [
        (PUBLIC_SITE_URL.key(), "[]"),
        (BRANDING_TITLE.key(), "AsterYggdrasil"),
        (BRANDING_FAVICON_URL.key(), "/favicon.svg"),
        (AUTH_REGISTER_ACTIVATION_ENABLED.key(), "false"),
        (AUTH_ACCESS_TOKEN_TTL_SECS.key(), "900"),
        (AUTH_USER_INVITATION_TTL_SECS.key(), "604800"),
        (AUTH_CAPTCHA_PRESET.key(), "balanced"),
        (AUTH_LOCAL_EMAIL_ALLOWLIST.key(), "[]"),
        (CORS_ALLOWED_ORIGINS.key(), "[]"),
        (MAIL_SMTP_PORT.key(), "587"),
        (MAIL_FROM_NAME.key(), "AsterYggdrasil"),
        (
            YGGDRASIL_SKIN_DOMAINS.key(),
            r#"[".minecraft.net",".mojang.com"]"#,
        ),
        (YGGDRASIL_SIGNATURE_PRIVATE_KEY.key(), ""),
        (TEXTURE_PREVIEW_ENGINE.key(), "skin-3d"),
        (TEXTURE_PREVIEW_BACKGROUND.key(), "transparent"),
        (TEXTURE_PREVIEW_3D_SCALE.key(), "11.5"),
        (TEXTURE_PREVIEW_3D_FRONT_YAW.key(), "-45"),
        (TEXTURE_PREVIEW_3D_CENTER_Y.key(), "0.56"),
        (YGGDRASIL_MAX_TEXTURE_PIXELS.key(), "16777216"),
        (YGGDRASIL_IMPLEMENTATION_NAME.key(), "AsterYggdrasil"),
        (YGGDRASIL_PROFILE_NAME_POLICY.key(), "[A-Za-z0-9_]{3,16}"),
    ] {
        assert_eq!(by_key[key], stored, "{key}");
    }
}

/// The secrets are stored sealed (and so sensitive), and the registry's sealed settings are
/// exactly the ones the migration crate seals and opens (`SealedSetting`).
#[test]
fn secrets_are_sealed() {
    for key in [
        MAIL_SMTP_PASSWORD.key(),
        YGGDRASIL_SIGNATURE_PRIVATE_KEY.key(),
    ] {
        let definition = CONFIG_REGISTRY.get(key).unwrap();
        assert!(definition.is_sealed() && definition.is_sensitive(), "{key}");
    }
    let sealed: BTreeSet<_> = CONFIG_REGISTRY
        .definitions()
        .filter(|definition| definition.is_sealed())
        .map(|definition| definition.key())
        .collect();
    let known: BTreeSet<_> = aster_yggdrasil_migration::secrets::SealedSetting::ALL
        .into_iter()
        .map(aster_yggdrasil_migration::secrets::SealedSetting::key)
        .collect();
    assert_eq!(sealed, known);
}

/// The product's own setting types store what they read back.
#[test]
fn the_product_setting_types_round_trip() {
    assert_setting_round_trips(
        &CORS_ALLOWED_ORIGINS,
        &[
            "[]",
            r#"["*"]"#,
            r#"["https://a.example.com"]"#,
            r#"["chrome-extension://abcdefghijklmnopabcdefghijklmnop"]"#,
        ],
    );
    assert_setting_round_trips(&AUTH_CAPTCHA_PRESET, &["readable", "hardened"]);
    assert_setting_round_trips(&AUDIT_LOG_RECORDED_ACTIONS, &[r#"["config_update"]"#]);
    assert_setting_round_trips(&YGGDRASIL_PROFILE_NAME_POLICY, &[r"^[A-Z_\p{Han}]{2,16}$"]);
    assert_setting_round_trips(&YGGDRASIL_SKIN_DOMAINS, &[r#"["example.com"]"#]);
    assert_setting_round_trips(
        &YGGDRASIL_PUBLIC_BASE_URL,
        &[r#"["https://skin.example.com/api/yggdrasil"]"#],
    );
    assert_setting_round_trips(
        &YGGDRASIL_TEXTURE_PUBLIC_BASE_URL,
        &["", "https://cdn.example.com"],
    );
    assert_setting_round_trips(&TEXTURE_PREVIEW_ENGINE, &["skin-2d"]);
    assert_setting_round_trips(&TEXTURE_PREVIEW_BACKGROUND, &["transparent", "#102030ff"]);
}

#[test]
fn registration_window_reloads_with_forge_bounds() {
    use aster_forge_auth::flows::RegistrationWindow;
    let definition = CONFIG_REGISTRY
        .definitions()
        .find(|definition| definition.key() == AUTH_REGISTER_ACTIVATION_TTL_SECS.key())
        .unwrap();
    assert!(!definition.requires_restart());
    assert!(RegistrationWindow::try_from(599_u64).is_err());
    assert!(RegistrationWindow::try_from(600_u64).is_ok());
    assert!(RegistrationWindow::try_from(2_592_001_u64).is_err());
}
