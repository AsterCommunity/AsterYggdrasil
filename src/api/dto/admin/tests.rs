//! Wire-layer deserialization tests for the admin PATCH request bodies.
//!
//! These pin the `NullablePatch` contract at the JSON boundary: `{}` must
//! leave every patch field `Absent`, an explicit JSON `null` must produce
//! `Null` (a present clear), and a concrete value must produce `Value`. This
//! is the layer that hid #236: with the removed
//! `Option<NullablePatch<T>> + deserialize_nullable_patch_option` shape,
//! serde's `Option` path intercepted `null` before the patch semantics ran,
//! silently turning "clear" into "keep" for all sixteen provider fields.

use chrono::{TimeZone, Utc};
use serde_json::json;

use aster_forge_api::NullablePatch;

use super::{UpdateExternalAuthProviderReq, UpdateUserBanReq};

/// Whether all sixteen nullable patch fields of the provider update are
/// `Absent`, exactly (no field may be present and none may be missing from
/// the check).
fn all_provider_patch_fields_absent(req: &UpdateExternalAuthProviderReq) -> bool {
    [
        req.icon_url.is_present(),
        req.issuer_url.is_present(),
        req.authorization_url.is_present(),
        req.token_url.is_present(),
        req.userinfo_url.is_present(),
        req.client_secret.is_present(),
        req.subject_claim.is_present(),
        req.username_claim.is_present(),
        req.display_name_claim.is_present(),
        req.email_claim.is_present(),
        req.email_verified_claim.is_present(),
        req.groups_claim.is_present(),
        req.avatar_url_claim.is_present(),
        req.allowed_domains.is_present(),
        req.authoritative_domains.is_present(),
        req.trusted_tenant.is_present(),
    ]
    .into_iter()
    .all(|present| !present)
}

#[test]
fn empty_provider_update_leaves_every_patch_field_absent() {
    let req: UpdateExternalAuthProviderReq = serde_json::from_value(json!({})).unwrap();
    assert!(all_provider_patch_fields_absent(&req));
}

#[test]
fn explicit_null_provider_update_clears_every_patch_field() {
    // One explicit `null` per patch field: fourteen `String` fields plus the
    // two `Vec<String>` fields. Before the bare-field migration serde's
    // `Option` path swallowed each of these nulls and the field deserialized
    // to "keep" (#236).
    let req: UpdateExternalAuthProviderReq = serde_json::from_value(json!({
        "icon_url": null,
        "issuer_url": null,
        "authorization_url": null,
        "token_url": null,
        "userinfo_url": null,
        "client_secret": null,
        "subject_claim": null,
        "username_claim": null,
        "display_name_claim": null,
        "email_claim": null,
        "email_verified_claim": null,
        "groups_claim": null,
        "avatar_url_claim": null,
        "allowed_domains": null,
        "authoritative_domains": null,
        "trusted_tenant": null,
    }))
    .unwrap();
    assert!(!all_provider_patch_fields_absent(&req));
    assert_eq!(req.icon_url, NullablePatch::Null);
    assert_eq!(req.issuer_url, NullablePatch::Null);
    assert_eq!(req.authorization_url, NullablePatch::Null);
    assert_eq!(req.token_url, NullablePatch::Null);
    assert_eq!(req.userinfo_url, NullablePatch::Null);
    assert_eq!(req.client_secret, NullablePatch::Null);
    assert_eq!(req.subject_claim, NullablePatch::Null);
    assert_eq!(req.username_claim, NullablePatch::Null);
    assert_eq!(req.display_name_claim, NullablePatch::Null);
    assert_eq!(req.email_claim, NullablePatch::Null);
    assert_eq!(req.email_verified_claim, NullablePatch::Null);
    assert_eq!(req.groups_claim, NullablePatch::Null);
    assert_eq!(req.avatar_url_claim, NullablePatch::Null);
    assert_eq!(req.allowed_domains, NullablePatch::Null);
    assert_eq!(req.authoritative_domains, NullablePatch::Null);
    assert_eq!(req.trusted_tenant, NullablePatch::Null);
}

#[test]
fn concrete_provider_update_values_deserialize_as_value() {
    // Covers a `String`, a `Vec<String>` and every remaining patch field.
    let req: UpdateExternalAuthProviderReq = serde_json::from_value(json!({
        "icon_url": "https://cdn.example/icon.png",
        "issuer_url": "https://login.example.com",
        "authorization_url": "https://login.example.com/authorize",
        "token_url": "https://login.example.com/token",
        "userinfo_url": "https://login.example.com/userinfo",
        "client_secret": "secret",
        "subject_claim": "sub",
        "username_claim": "preferred_username",
        "display_name_claim": "name",
        "email_claim": "email",
        "email_verified_claim": "email_verified",
        "groups_claim": "groups",
        "avatar_url_claim": "picture",
        "allowed_domains": ["example.com", "forge.example.com"],
        "authoritative_domains": ["example.com"],
        "trusted_tenant": "9188040d-6c67-4c5b-b3dc-1f1d1d",
    }))
    .unwrap();
    assert_eq!(
        req.icon_url,
        NullablePatch::Value("https://cdn.example/icon.png".to_string())
    );
    assert_eq!(
        req.allowed_domains,
        NullablePatch::Value(vec![
            "example.com".to_string(),
            "forge.example.com".to_string()
        ])
    );
    assert_eq!(
        req.authoritative_domains,
        NullablePatch::Value(vec!["example.com".to_string()])
    );
    assert_eq!(
        req.trusted_tenant,
        NullablePatch::Value("9188040d-6c67-4c5b-b3dc-1f1d1d".to_string())
    );
    assert_eq!(
        req.client_secret,
        NullablePatch::Value("secret".to_string())
    );
    assert!(!all_provider_patch_fields_absent(&req));
}

#[test]
fn empty_user_ban_update_leaves_every_patch_field_absent() {
    let req: UpdateUserBanReq = serde_json::from_value(json!({})).unwrap();
    assert_eq!(req.public_reason, NullablePatch::Absent);
    assert_eq!(req.admin_note, NullablePatch::Absent);
    assert_eq!(req.expires_at, NullablePatch::Absent);
}

#[test]
fn explicit_null_user_ban_update_clears_every_patch_field() {
    // `public_reason`/`admin_note` cover the `String` shape and `expires_at`
    // the `DateTime<Utc>` shape. The bare shape carries its own default: a
    // forgotten `#[serde(default)]` fails loudly on `{}` instead of silently
    // changing what an explicit `null` means.
    let req: UpdateUserBanReq = serde_json::from_value(json!({
        "public_reason": null,
        "admin_note": null,
        "expires_at": null,
    }))
    .unwrap();
    assert_eq!(req.public_reason, NullablePatch::Null);
    assert_eq!(req.admin_note, NullablePatch::Null);
    assert_eq!(req.expires_at, NullablePatch::Null);
    assert!(req.public_reason.is_present());
    assert!(req.admin_note.is_present());
    assert!(req.expires_at.is_present());
}

#[test]
fn concrete_user_ban_update_values_deserialize_as_value() {
    let req: UpdateUserBanReq = serde_json::from_value(json!({
        "public_reason": "shown to the user",
        "admin_note": "internal",
        "expires_at": "2030-01-01T00:00:00Z",
    }))
    .unwrap();
    assert_eq!(
        req.public_reason,
        NullablePatch::Value("shown to the user".to_string())
    );
    assert_eq!(req.admin_note, NullablePatch::Value("internal".to_string()));
    assert_eq!(
        req.expires_at,
        NullablePatch::Value(Utc.with_ymd_and_hms(2030, 1, 1, 0, 0, 0).unwrap())
    );
}
