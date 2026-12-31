use super::{
    DEFAULT_YGGDRASIL_IMPLEMENTATION_NAME, DEFAULT_YGGDRASIL_MAX_TEXTURE_PIXELS,
    DEFAULT_YGGDRASIL_SERVER_NAME, ProfileNamePolicy, PublicBaseUrls, RuntimeYggdrasilPolicy,
    SignaturePublicKeyPem, SkinDomains, TexturePublicBaseUrl,
};
use crate::config::site_url::PUBLIC_SITE_URL;
use crate::config::test_support::snapshot;
use crate::config::yggdrasil::{
    YGGDRASIL_IMPLEMENTATION_NAME, YGGDRASIL_MAX_ACTIVE_TOKENS, YGGDRASIL_PROFILE_NAME_POLICY,
    YGGDRASIL_PUBLIC_BASE_URL, YGGDRASIL_SERVER_NAME, YGGDRASIL_SIGNATURE_PRIVATE_KEY,
    YGGDRASIL_SKIN_DOMAINS, YGGDRASIL_TEXTURE_PUBLIC_BASE_URL,
};

#[test]
fn the_policy_has_the_declared_defaults() {
    let policy = RuntimeYggdrasilPolicy::build(&snapshot(&[])).unwrap();
    assert_eq!(policy.server_name, DEFAULT_YGGDRASIL_SERVER_NAME);
    assert_eq!(
        policy.implementation_name,
        DEFAULT_YGGDRASIL_IMPLEMENTATION_NAME
    );
    assert!(policy.allow_profile_name_login && policy.allow_skin_upload);
    assert_eq!(policy.profile_name_policy, ProfileNamePolicy::Minecraft);
    assert!(policy.profile_name_policy.requires_username_check());
    assert_eq!(
        policy.max_texture_pixels,
        DEFAULT_YGGDRASIL_MAX_TEXTURE_PIXELS
    );
    assert_eq!(policy.skin_domains, [".minecraft.net", ".mojang.com"]);
    assert!(policy.public_base_urls.is_empty());
    assert!(policy.signature_private_key.envelope().is_none());
    assert_eq!(policy.uploadable_textures_value(), "skin,cape");
}

/// A configured implementation name replaces the default independently of the server name.
#[test]
fn the_implementation_name_is_configured_separately_from_the_server_name() {
    let policy = RuntimeYggdrasilPolicy::build(&snapshot(&[
        (YGGDRASIL_SERVER_NAME.key(), "Seed Yggdrasil"),
        (YGGDRASIL_IMPLEMENTATION_NAME.key(), "Seed Auth"),
    ]))
    .unwrap();
    assert_eq!(policy.server_name, "Seed Yggdrasil");
    assert_eq!(policy.implementation_name, "Seed Auth");
}

/// The pre-adoption fixture's server name and site origin (MANIFEST §13) read back, and the
/// API root follows the site origin.
#[test]
fn the_api_root_follows_the_site_origin_until_one_is_configured() {
    let derived = RuntimeYggdrasilPolicy::build(&snapshot(&[
        (YGGDRASIL_SERVER_NAME.key(), "Seed Yggdrasil"),
        (PUBLIC_SITE_URL.key(), r#"["http://localhost:3101"]"#),
    ]))
    .unwrap();
    assert_eq!(derived.server_name, "Seed Yggdrasil");
    assert_eq!(
        derived.public_base_urls,
        ["http://localhost:3101/api/yggdrasil"]
    );
    assert!(derived.skin_domains.contains(&"localhost".to_owned()));

    let configured = RuntimeYggdrasilPolicy::build(&snapshot(&[
        (PUBLIC_SITE_URL.key(), r#"["http://localhost:3101"]"#),
        (
            YGGDRASIL_PUBLIC_BASE_URL.key(),
            r#"["https://skin.example.test/api/yggdrasil"]"#,
        ),
        (
            YGGDRASIL_TEXTURE_PUBLIC_BASE_URL.key(),
            "https://cdn.example.test/textures",
        ),
        (YGGDRASIL_SKIN_DOMAINS.key(), r#"[".Example.ORG"]"#),
    ]))
    .unwrap();
    assert_eq!(
        configured.public_base_urls,
        ["https://skin.example.test/api/yggdrasil"]
    );
    assert_eq!(
        configured.texture_public_base_url.as_deref(),
        Some("https://cdn.example.test/textures")
    );
    assert_eq!(
        configured.skin_domains,
        [
            ".minecraft.net",
            ".mojang.com",
            ".example.org",
            "skin.example.test",
            "cdn.example.test"
        ]
    );
}

#[test]
fn skin_domains_take_host_rules_only() {
    let domains: SkinDomains = r#"[" Example.com ", ".cdn.example.com", "example.com"]"#
        .parse()
        .unwrap();
    assert_eq!(domains.to_string(), r#"["example.com",".cdn.example.com"]"#);
    for refused in [
        r#"["https://example.com"]"#,
        r#"["*.example.com"]"#,
        r#"["example.com:8080"]"#,
        r#"[""]"#,
        r#"["-bad.example.com"]"#,
        "example.com",
    ] {
        assert!(refused.parse::<SkinDomains>().is_err(), "{refused}");
    }
}

#[test]
fn base_urls_are_http_without_query_or_fragment() {
    assert!(r#"["ftp://example.com"]"#.parse::<PublicBaseUrls>().is_err());
    assert!(r#"["https://example.com/?a=1"]"#.parse::<PublicBaseUrls>().is_err());
    assert!(r#"[""]"#.parse::<PublicBaseUrls>().is_err());
    assert_eq!(
        "".parse::<TexturePublicBaseUrl>().unwrap(),
        TexturePublicBaseUrl::default()
    );
    assert!(
        "https://cdn.example.com/#x"
            .parse::<TexturePublicBaseUrl>()
            .is_err()
    );
}

/// The signing key is stored sealed: a plaintext PEM is refused without quoting it, an envelope
/// is read, empty means not configured; a public key must be an RSA PEM.
#[test]
fn the_signing_key_is_stored_sealed() {
    let policy = RuntimeYggdrasilPolicy::build(&snapshot(&[(
        YGGDRASIL_SIGNATURE_PRIVATE_KEY.key(),
        "v1:AAECAwQFBgcICQoL:c2VhbGVkLCAxNiBieXRlcw",
    )]))
    .unwrap();
    assert!(policy.signature_private_key.envelope().is_some());
    let read_error = RuntimeYggdrasilPolicy::build(&snapshot(&[(
        YGGDRASIL_SIGNATURE_PRIVATE_KEY.key(),
        "-----BEGIN PRIVATE KEY-----\nsecret-material\n-----END PRIVATE KEY-----",
    )]))
    .unwrap_err();
    assert_eq!(read_error.key(), YGGDRASIL_SIGNATURE_PRIVATE_KEY.key());
    assert!(!format!("{read_error} {read_error:?}").contains("secret-material"));
    assert!("not a key".parse::<SignaturePublicKeyPem>().is_err());
}

#[test]
fn the_token_budget_is_positive() {
    let error =
        RuntimeYggdrasilPolicy::build(&snapshot(&[(YGGDRASIL_MAX_ACTIVE_TOKENS.key(), "0")]))
            .unwrap_err();
    assert_eq!(error.key(), YGGDRASIL_MAX_ACTIVE_TOKENS.key());
}

#[test]
fn profile_name_policy_drives_validation_and_username_check() {
    let policy = RuntimeYggdrasilPolicy::build(&snapshot(&[(
        YGGDRASIL_PROFILE_NAME_POLICY.key(),
        "unicode",
    )]))
    .unwrap();
    assert_eq!(policy.profile_name_policy, ProfileNamePolicy::Unicode);
    assert!(policy.profile_name_policy.is_valid("中文名"));
    assert!(!policy.profile_name_policy.requires_username_check());
    assert!("ascii".parse::<ProfileNamePolicy>().is_ok());
    assert!("invalid".parse::<ProfileNamePolicy>().is_err());
}
