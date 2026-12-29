//! Stable public API error codes.

use serde::{Deserialize, Serialize};
use std::str::FromStr;

macro_rules! define_error_codes {
    ($($variant:ident => $value:literal),+ $(,)?) => {
        /// Stable public API error codes carried in the envelope `code` field.
        ///
        /// Wire values are dot-separated snake_case strings. Values stay stable
        /// within a release line; a pre-1.0 refinement may replace a coarse code.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
        pub enum AsterErrorCode {
            $(
                #[doc = concat!("Stable wire code: `", $value, "`.")]
                #[serde(rename = $value)]
                $variant,
            )+
        }

        impl AsterErrorCode {
            /// Every defined error code in declaration order.
            pub const ALL: &'static [Self] = &[
                $(Self::$variant,)+
            ];

            /// Returns the stable wire value of this code.
            pub const fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $value,)+
                }
            }

            /// Parses a stable wire value back into a code.
            pub fn parse(value: &str) -> Option<Self> {
                match value {
                    $($value => Some(Self::$variant),)+
                    _ => None,
                }
            }
        }
    };
}

#[cfg(all(debug_assertions, feature = "openapi"))]
impl utoipa::PartialSchema for AsterErrorCode {
    fn schema() -> utoipa::openapi::RefOr<utoipa::openapi::schema::Schema> {
        utoipa::openapi::ObjectBuilder::new()
            .schema_type(utoipa::openapi::schema::Type::String)
            .enum_values(Some(Self::ALL.iter().map(|code| code.as_str())))
            .into()
    }
}

#[cfg(all(debug_assertions, feature = "openapi"))]
impl utoipa::ToSchema for AsterErrorCode {
    fn name() -> std::borrow::Cow<'static, str> {
        std::borrow::Cow::Borrowed("AsterErrorCode")
    }
}

define_error_codes! {
    Success => "success",

    // Generic request and platform errors.
    BadRequest => "bad_request",
    RequestMalformed => "request.malformed",
    RequestPayloadTooLarge => "request.payload_too_large",
    NotFound => "not_found",
    InternalServerError => "internal_server_error",
    DatabaseError => "database.error",
    CacheError => "cache.error",
    StorageError => "storage.error",
    ConfigError => "config.error",
    RuntimeUnavailable => "runtime.unavailable",
    EndpointNotFound => "endpoint.not_found",
    EndpointMethodNotAllowed => "endpoint.method_not_allowed",
    RateLimited => "rate_limited",

    // Request validation failures shared by several domains.
    ValidationFieldRequired => "validation.field_required",
    ValidationQueryTooLong => "validation.query_too_long",
    ValidationCursorInvalid => "validation.cursor_invalid",
    ValidationRequestOriginInvalid => "validation.request_origin_invalid",

    // Authentication, session and request-security errors.
    AuthSetupRequired => "auth.setup_required",
    AuthSetupAlreadyCompleted => "auth.setup_already_completed",
    AuthRegistrationDisabled => "auth.registration_disabled",
    AuthPasswordPolicyFailed => "auth.password_policy_failed",
    AuthCurrentPasswordRequired => "auth.current_password_required",
    AuthUsernameInvalid => "auth.username_invalid",
    AuthEmailInvalid => "auth.email_invalid",
    AuthIdentifierInvalid => "auth.identifier_invalid",
    AuthRequestSourceUntrusted => "auth.request_source_untrusted",
    AuthUsernameExists => "auth.username_exists",
    AuthEmailExists => "auth.email_exists",
    AuthEmailBlocked => "auth.email_blocked",
    AuthEmailNotAllowlisted => "auth.email_not_allowlisted",
    AuthUserDisabled => "auth.user_disabled",
    AuthPendingActivation => "auth.pending_activation",
    AuthPasswordChangeRequired => "auth.password_change_required",
    AuthAccessReviewRequired => "auth.access_review_required",
    AuthAccessReviewNotDue => "auth.access_review_not_due",
    // A first factor (password, passkey, linked provider) while the account's access review is
    // due: only the session the password reset signed in may go on (409).
    AuthAccessReviewPending => "auth.access_review_pending",
    AuthRecentSignInRequired => "auth.recent_sign_in_required",
    AuthPasskeyLoginDisabled => "auth.passkey_login_disabled",
    AuthCaptchaRequired => "auth.captcha_required",
    AuthCaptchaInvalid => "auth.captcha_invalid",
    AuthCaptchaExpired => "auth.captcha_expired",
    AuthCaptchaUnavailable => "auth.captcha_unavailable",
    ContactVerificationInvalid => "auth.contact_verification_invalid",
    ContactVerificationExpired => "auth.contact_verification_expired",
    MailNotConfigured => "mail.not_configured",
    MailDeliveryFailed => "mail.delivery_failed",

    AuthCredentialsFailed => "auth.credentials_failed",
    AuthTokenExpired => "auth.token_expired",
    AuthTokenInvalid => "auth.token_invalid",
    AuthSessionNotFound => "auth.session_not_found",
    AuthSignInAgain => "auth.sign_in_again",
    AuthLinkNotValid => "auth.link_not_valid",
    AuthEmailChangeLimited => "auth.email_change_limited",
    AuthEmailChangeNotPending => "auth.email_change_not_pending",
    AuthSessionRevocationFailed => "auth.session_revocation_failed",
    AuthCsrfMissing => "auth.csrf_missing",
    AuthCsrfInvalid => "auth.csrf_invalid",
    AuthAdminRequired => "auth.admin_required",
    // The first account (the one first-run setup created) keeps its proven address: the proof is
    // the instance's recovery anchor, so it may be proven but never unproven (403).
    AuthInitialAdminEmailStandingBlocked => "auth.initial_admin_email_standing_blocked",
    Forbidden => "forbidden",

    // External authentication provider and login-flow errors.
    ExternalAuthError => "external_auth.error",
    ExternalAuthInvalidInput => "external_auth.invalid_input",
    ExternalAuthProviderNotFound => "external_auth.provider_not_found",
    ExternalAuthProviderDisabled => "external_auth.provider_disabled",
    ExternalAuthProviderMisconfigured => "external_auth.provider_misconfigured",
    ExternalAuthIssuerUrlNotConfigurable => "external_auth.issuer_url_not_configurable",
    ExternalAuthProviderOptionsInvalid => "external_auth.provider_options_invalid",
    ExternalAuthDisplayNameInvalid => "external_auth.display_name_invalid",
    ExternalAuthClientIdInvalid => "external_auth.client_id_invalid",
    ExternalAuthReturnPathInvalid => "external_auth.return_path_invalid",
    ExternalAuthLinkNotFound => "external_auth.link_not_found",
    ExternalAuthStateInvalid => "external_auth.state_invalid",
    ExternalAuthStateExpired => "external_auth.state_expired",
    ExternalAuthCallbackFailed => "external_auth.callback_failed",
    ExternalAuthIdentityConflict => "external_auth.identity_conflict",
    ExternalAuthCallbackRedirectUriRequired => "external_auth.callback_redirect_uri_required",

    // Mail and outbox errors.
    MailAddressInvalid => "mail.address_invalid",
    MailMessageInvalid => "mail.message_invalid",
    MailTemplateInvalid => "mail.template_invalid",
    MailOutboxNotFound => "mail.outbox_not_found",

    // Runtime configuration and action errors.
    ConfigNotFound => "config.not_found",
    ConfigReadOnly => "config.read_only",
    ConfigValidationFailed => "config.validation_failed",
    ConfigValueTypeInvalid => "config.value_type_invalid",
    ConfigSignatureKeyActionRequired => "config.signature_key_action_required",
    ConfigValueTooLarge => "config.value_too_large",
    ConfigActionNotFound => "config.action_not_found",
    ConfigActionInvalid => "config.action_invalid",
    ConfigActionFailed => "config.action_failed",

    // Audit-log and background-task errors.
    AuditLogInvalidFilter => "audit_log.invalid_filter",
    TaskNotFound => "task.not_found",
    TaskInvalidState => "task.invalid_state",
    TaskRetryNotAllowed => "task.retry_not_allowed",
    TaskCleanupFailed => "task.cleanup_failed",
    TaskCleanupFilterInvalid => "task.cleanup_filter_invalid",
    TaskLeaseConflict => "task.lease_conflict",

    // Minecraft profile errors exposed by project API endpoints.
    MinecraftProfileNotFound => "minecraft_profile.not_found",
    MinecraftProfileUuidInvalid => "minecraft_profile.uuid_invalid",
    MinecraftProfileNameInvalid => "minecraft_profile.name_invalid",
    MinecraftProfileNameTaken => "minecraft_profile.name_taken",
    MinecraftProfileLimitExceeded => "minecraft_profile.limit_exceeded",
    MinecraftProfileDeleteForbidden => "minecraft_profile.delete_forbidden",

    // Permission registry errors.
    PermissionNotRegistered => "permission.not_registered",
    PermissionNotAdminArea => "permission.not_admin_area",

    // Account administration, invitations and profile details.
    UserNotFound => "user.not_found",
    UserProfileNotFound => "user.profile_not_found",
    UserDisplayNameTooLong => "user.display_name_too_long",
    UserManagementForbidden => "user.management_forbidden",
    UserChangeRefused => "user.change_refused",
    UserLastAdminProtected => "user.last_admin_protected",
    UserEmailStandingConflict => "user.email_standing_conflict",
    UserInvitationNotFound => "user_invitation.not_found",
    UserInvitationNotPending => "user_invitation.not_pending",
    UserInvitationIssueRefused => "user_invitation.issue_refused",

    // User capability ban errors.
    UserBanNotFound => "user_ban.not_found",
    UserBanAlreadyActive => "user_ban.already_active",
    UserBanNotActive => "user_ban.not_active",
    UserBanDurationInvalid => "user_ban.duration_invalid",
    UserBanReasonInvalid => "user_ban.reason_invalid",
    UserBanForbidden => "user_ban.forbidden",

    // User group and quota errors.
    UserGroupNotFound => "user_group.not_found",
    UserGroupNameInvalid => "user_group.name_invalid",
    UserGroupNameTaken => "user_group.name_taken",
    UserGroupQuotaInvalid => "user_group.quota_invalid",
    UserGroupDefaultProtected => "user_group.default_protected",
    UserGroupNotEmpty => "user_group.not_empty",

    // Minecraft texture asset and binding errors.
    MinecraftTextureNotFound => "minecraft_texture.not_found",
    MinecraftTextureInvalidType => "minecraft_texture.invalid_type",
    MinecraftTextureUploadDisabled => "minecraft_texture.upload_disabled",
    MinecraftTextureInvalidPng => "minecraft_texture.invalid_png",
    MinecraftTextureInvalidDimensions => "minecraft_texture.invalid_dimensions",
    MinecraftTextureInvalidModel => "minecraft_texture.invalid_model",
    MinecraftTextureUploadExpired => "minecraft_texture.upload_expired",
    MinecraftTextureUnsupportedMime => "minecraft_texture.unsupported_mime",
    MinecraftTextureTooLarge => "minecraft_texture.too_large",
    MinecraftTextureStoreFailed => "minecraft_texture.storage_failed",
    MinecraftTextureBindConflict => "minecraft_texture.bind_conflict",
    MinecraftTextureLimitExceeded => "minecraft_texture.limit_exceeded",

    // Wardrobe-specific texture library errors.
    WardrobeTextureNotFound => "wardrobe.texture_not_found",
    WardrobeTextureTypeMismatch => "wardrobe.texture_type_mismatch",
    WardrobeTextureDeleteConflict => "wardrobe.texture_delete_conflict",
    WardrobeTextureNameInvalid => "wardrobe.texture_name_invalid",
    WardrobeTextureNameTaken => "wardrobe.texture_name_taken",
    WardrobeTextureLibraryWithdrawn => "wardrobe.texture_library_withdrawn",
    WardrobeTextureDuplicate => "wardrobe.texture_duplicate",
    TextureLibraryTagNotFound => "texture_library.tag_not_found",
    TextureLibraryTagNameInvalid => "texture_library.tag_name_invalid",
    TextureLibraryTagColorInvalid => "texture_library.tag_color_invalid",
    TextureLibraryTagNameTaken => "texture_library.tag_name_taken",
    TextureLibraryTooManyTags => "texture_library.too_many_tags",
    TextureLibraryTagFilterInvalid => "texture_library.tag_filter_invalid",
    TextureLibraryTextureNotFound => "texture_library.texture_not_found",
    TextureLibraryRoundNotFound => "texture_library.round_not_found",
    TextureLibraryDisabled => "texture_library.disabled",
    TextureLibraryTextureNotPending => "texture_library.texture_not_pending",
    TextureLibraryTextureNotPublished => "texture_library.texture_not_published",
    TextureLibraryReviewNoteInvalid => "texture_library.review_note_invalid",
    TextureReportTextureIdInvalid => "texture_report.texture_id_invalid",
    TextureReportTextureNotReportable => "texture_report.texture_not_reportable",
    TextureReportSelfReportNotAllowed => "texture_report.self_report_not_allowed",
    TextureReportPendingExists => "texture_report.pending_exists",
    TextureReportMessageInvalid => "texture_report.message_invalid",
    TextureReportNotFound => "texture_report.not_found",
    TextureReportNotPending => "texture_report.not_pending",

    // Yggdrasil session forwarding server administration.
    SessionForwardNotFound => "session_forward.not_found",
    SessionForwardDisplayNameInvalid => "session_forward.display_name_invalid",
    SessionForwardBaseUrlInvalid => "session_forward.base_url_invalid",
    SessionForwardBaseUrlTaken => "session_forward.base_url_taken",
    SessionForwardBaseUrlImmutable => "session_forward.base_url_immutable",
    SessionForwardEndpointKindImmutable => "session_forward.endpoint_kind_immutable",
    SessionForwardTextureForwardNotAllowed => "session_forward.texture_forward_not_allowed",
    SessionForwardBuiltinDeleteForbidden => "session_forward.builtin_delete_forbidden",
    SessionForwardPriorityInvalid => "session_forward.priority_invalid",
    SessionForwardWeightInvalid => "session_forward.weight_invalid",
    SessionForwardTimeoutInvalid => "session_forward.timeout_invalid",

    // Passkey / WebAuthn errors.
    PasskeyNotFound => "passkey.not_found",
    PasskeyCredentialExists => "passkey.credential_exists",
    PasskeyCredentialInvalid => "passkey.credential_invalid",
    PasskeyChallengeInvalid => "passkey.challenge_invalid",
    PasskeyChallengeExpired => "passkey.challenge_expired",
    PasskeyNameInvalid => "passkey.name_invalid",
    PasskeyNameTooLong => "passkey.name_too_long",
    PasskeyNotDiscoverable => "passkey.not_discoverable",

    // User profile and avatar errors.
    AvatarNotFound => "avatar.not_found",
    AvatarFileRequired => "avatar.file_required",
    AvatarUploadReadFailed => "avatar.upload_read_failed",
    AvatarEmptyImage => "avatar.empty_image",
    AvatarSourceInvalid => "avatar.source_invalid",
    AvatarSizeInvalid => "avatar.size_invalid",
    AvatarRenderFailed => "avatar.render_failed",
    AvatarOutputInvalid => "avatar.output_invalid",

    // Public frontend/bootstrap errors.
    ConfigPublicSiteUrlRequired => "config.public_site_url_required",
    ConfigPublicSiteUrlInvalid => "config.public_site_url_invalid",
    FrontendConfigUnavailable => "frontend_config.unavailable",
}

impl AsRef<str> for AsterErrorCode {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl std::fmt::Display for AsterErrorCode {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// Error returned when a string is not a known stable error code wire value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParseAsterErrorCodeError;

impl std::fmt::Display for ParseAsterErrorCodeError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("invalid Aster error code")
    }
}

impl std::error::Error for ParseAsterErrorCodeError {}

impl FromStr for AsterErrorCode {
    type Err = ParseAsterErrorCodeError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::parse(value).ok_or(ParseAsterErrorCodeError)
    }
}

#[cfg(test)]
mod tests {
    use super::{AsterErrorCode, ParseAsterErrorCodeError};
    use std::collections::HashSet;
    use std::str::FromStr;

    #[test]
    fn serializes_as_stable_wire_value() {
        assert_eq!(
            serde_json::to_value(AsterErrorCode::AuthCredentialsFailed).unwrap(),
            serde_json::json!("auth.credentials_failed")
        );
    }

    #[test]
    fn parses_all_stable_wire_values() {
        for &code in AsterErrorCode::ALL {
            assert_eq!(AsterErrorCode::parse(code.as_str()), Some(code));
        }
        assert_eq!(AsterErrorCode::parse("AuthCredentialsFailed"), None);
    }

    #[test]
    fn display_as_ref_and_from_str_use_stable_wire_values() {
        let code = AsterErrorCode::RateLimited;

        assert_eq!(code.as_ref(), "rate_limited");
        assert_eq!(code.to_string(), "rate_limited");
        assert_eq!(
            AsterErrorCode::from_str("rate_limited").unwrap(),
            AsterErrorCode::RateLimited
        );
        assert!(AsterErrorCode::from_str("RATE_LIMITED").is_err());
    }

    #[test]
    fn stable_wire_values_are_unique() {
        let mut seen = HashSet::new();
        for &code in AsterErrorCode::ALL {
            assert!(
                seen.insert(code.as_str()),
                "duplicate AsterErrorCode wire value: {}",
                code.as_str()
            );
        }
    }

    #[test]
    fn project_api_domains_have_specific_error_codes() {
        for domain in [
            "auth.",
            "external_auth.",
            "mail.",
            "config.",
            "audit_log.",
            "task.",
            "minecraft_profile.",
            "minecraft_texture.",
            "wardrobe.",
            "texture_library.",
            "texture_report.",
            "session_forward.",
            "passkey.",
            "user.",
            "user_ban.",
            "user_group.",
            "user_invitation.",
            "permission.",
            "validation.",
            "frontend_config.",
        ] {
            assert!(
                AsterErrorCode::ALL
                    .iter()
                    .any(|code| code.as_str().starts_with(domain)),
                "missing domain-specific error code for {domain}"
            );
        }
    }

    #[test]
    fn deserializes_only_known_stable_wire_values() {
        assert_eq!(
            serde_json::from_str::<AsterErrorCode>(r#""database.error""#).unwrap(),
            AsterErrorCode::DatabaseError
        );
        assert!(serde_json::from_str::<AsterErrorCode>(r#""database_error""#).is_err());
    }

    #[test]
    fn parse_error_implements_display_and_error() {
        let error = ParseAsterErrorCodeError;
        assert_eq!(error.to_string(), "invalid Aster error code");
        let dyn_error: &dyn std::error::Error = &error;
        assert_eq!(dyn_error.to_string(), "invalid Aster error code");
    }
}
