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
    assert_eq!(policy.profile_name_policy.as_str(), "[A-Za-z0-9_]{3,16}");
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
    for (pattern, accepted, rejected, username_check) in [
        (r"^[a-zA-Z0-9_]{3,16}$", "Test_1", "中文名", true),
        (r"[A-Z]{3}|[a-z]{4}", "abcd", "XabcdY", true),
        (r"(?-u:\w+)", "Ab_c", "Éva", true),
        (r"[a-z\p{Han}]{2,16}", "测试玩家", "123", false),
        (r"(?:Alpha|J\x{F6}rg)", "Jörg", "Jorg", false),
        (r"[a-zA-Z0-9_-]+", "MC-1", "MC.1", false),
        (r"\w+", "Éva", "a-b", false),
        (r"(?i)k[a-z]+", "Kate", "K_1", false),
        (r"(?s).*", "测试玩家", "A\u{202e}B", false),
    ] {
        let policy = RuntimeYggdrasilPolicy::build(&snapshot(&[(
            YGGDRASIL_PROFILE_NAME_POLICY.key(),
            pattern,
        )]))
        .unwrap();
        let rule = policy.profile_name_policy;
        assert_eq!(rule.as_str(), pattern);
        assert!(rule.is_valid(accepted), "{pattern}");
        assert!(!rule.is_valid(rejected), "{pattern}");
        assert_eq!(rule.requires_username_check(), username_check, "{pattern}");
    }
}

#[test]
fn profile_name_policy_rejects_invalid_or_excessive_patterns_without_echoing_input() {
    for invalid in [
        "",
        "  ",
        "[private-test",
        "x\ny",
        "a{99999999}",
        &"a".repeat(1025),
    ] {
        let error = invalid.parse::<ProfileNamePolicy>().unwrap_err();
        assert_eq!(error.setting(), YGGDRASIL_PROFILE_NAME_POLICY.key());
        assert!(!format!("{error:?} {error}").contains("private-test"));
    }
}

#[test]
fn profile_name_policy_cleans_writes_but_never_maps_control_input_to_a_player() {
    let rule = "(?s).*".parse::<ProfileNamePolicy>().unwrap();
    let raw = "\u{feff}Cafe\u{301}\n\t\u{202e}\u{200b}\u{85}\0";
    assert_eq!(rule.normalize_new_name(raw).as_deref(), Some("Café"));
    assert!(rule.is_valid("Café"));
    assert!(!rule.is_valid(raw));
    assert!(!rule.is_valid(""));
    assert!(!rule.is_valid("A B"));
    assert!(!rule.is_valid(&"猫".repeat(17)));
    assert!(rule.normalize_new_name(&"猫".repeat(17)).is_none());
    assert!(rule.normalize_new_name("\n\u{200b}").is_none());
    let vanilla = ProfileNamePolicy::default();
    assert!(!vanilla.is_valid("Kate"));
    assert!(vanilla.normalize_new_name("Kate").is_none());
    assert_eq!(
        vanilla.normalize_new_name("Ka\u{200b}te").as_deref(),
        Some("Kate")
    );
    let decomposed = "e\u{301}".repeat(16);
    let composed = "é".repeat(16);
    assert_eq!(rule.normalize_new_name(&decomposed).unwrap(), composed);
    assert_eq!(rule.checked_name(&decomposed).unwrap(), composed);
}
