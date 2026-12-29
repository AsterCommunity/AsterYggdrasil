use crate::errors::AsterError;

/// Failure categories raised by the texture service, each mapped to a fixed
/// HTTP status and Yggdrasil protocol error name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextureErrorKind {
    /// Requested texture type is not one of the supported path segments.
    InvalidTextureType,
    /// The profile's `uploadable_textures` allowlist excludes this type.
    UploadDisabled,
    /// The account is banned from texture uploads or profile management.
    UserBanForbidden,
    /// Authorization header missing or access token invalid.
    InvalidToken,
    /// The targeted profile does not belong to the authenticated user.
    ForbiddenProfile,
    /// No matching texture exists for the given hash or profile.
    NotFound,
    /// Uploaded file is not `image/png`.
    InvalidContentType,
    /// Multipart upload arrived without a file part.
    MissingFile,
    /// PNG payload failed decoding or a structural validation rule.
    InvalidPng,
    /// Decoded image dimensions do not fit the texture type's allowed sizes.
    InvalidDimensions,
    /// Wardrobe display name failed validation.
    InvalidDisplayName,
    /// The texture's latest library round is `Withdrawn`: a takedown or
    /// self-withdrawal removed its public grant, so new profile bindings are
    /// refused until it is resubmitted. Existing bindings keep wearing.
    LibraryWithdrawn,
    /// The owner's user group already holds its maximum number of textures.
    LimitExceeded,
    /// Object storage or the local upload staging files failed; details stay
    /// server-side.
    Storage,
    /// A database or other internal failure outside object storage (for
    /// example a constraint violation or an unknown commit outcome). Details
    /// stay server-side; the original error is kept as the source.
    Internal,
}

/// Domain error for texture operations, carrying a [`TextureErrorKind`] and an
/// optional internal detail that is never exposed to protocol clients.
///
/// Every error converted from [`AsterError`] (storage failures and capability
/// bans alike) keeps the original error as its source, so internal callers can
/// recover its classification (an unknown transaction commit outcome, a ban
/// code) instead of a generic storage failure. Errors built directly from a
/// [`TextureErrorKind`] carry no source.
#[derive(Debug, Clone)]
pub struct TextureError {
    kind: TextureErrorKind,
    detail: Option<String>,
    source: Option<AsterError>,
}

impl TextureError {
    /// Creates an error of `kind` without extra internal detail.
    pub const fn new(kind: TextureErrorKind) -> Self {
        Self {
            kind,
            detail: None,
            source: None,
        }
    }

    /// Creates an error of `kind` with an internal detail string for logging;
    /// see [`Self::protocol_message`] for the client-facing wording.
    pub fn with_detail(kind: TextureErrorKind, detail: impl Into<String>) -> Self {
        Self {
            kind,
            detail: Some(detail.into()),
            source: None,
        }
    }

    /// Returns the failure category of this error.
    pub const fn kind(&self) -> TextureErrorKind {
        self.kind
    }

    /// Returns true when the underlying database transaction may have
    /// committed although the operation reported a failure.
    pub fn commit_outcome_unknown(&self) -> bool {
        self.source
            .as_ref()
            .is_some_and(AsterError::database_commit_outcome_is_unknown)
    }

    /// Converts the error back into the internal error model for non-protocol
    /// callers: the original [`AsterError`] when there is one, otherwise an
    /// internal error carrying the protocol message.
    pub fn into_internal_error(self) -> AsterError {
        match self.source {
            Some(source) => source,
            None => AsterError::internal_error(self.protocol_message()),
        }
    }

    /// HTTP status the Yggdrasil texture endpoints must respond with.
    ///
    /// Note that per authlib-injector, texture upload/delete is an exception
    /// to the common Yggdrasil invalid-token rule and returns 401 for a
    /// missing Authorization header or invalid access token.
    pub const fn status_code(&self) -> actix_web::http::StatusCode {
        match self.kind {
            // authlib-injector texture upload/delete is an exception to the
            // common Yggdrasil invalid-token rule: this endpoint requires 401
            // for a missing Authorization header or invalid access token.
            TextureErrorKind::InvalidToken => actix_web::http::StatusCode::UNAUTHORIZED,
            TextureErrorKind::ForbiddenProfile
            | TextureErrorKind::UploadDisabled
            | TextureErrorKind::UserBanForbidden
            | TextureErrorKind::LibraryWithdrawn
            | TextureErrorKind::LimitExceeded => actix_web::http::StatusCode::FORBIDDEN,
            TextureErrorKind::NotFound => actix_web::http::StatusCode::NOT_FOUND,
            TextureErrorKind::InvalidTextureType
            | TextureErrorKind::InvalidContentType
            | TextureErrorKind::MissingFile
            | TextureErrorKind::InvalidPng
            | TextureErrorKind::InvalidDisplayName
            | TextureErrorKind::InvalidDimensions => actix_web::http::StatusCode::BAD_REQUEST,
            TextureErrorKind::Storage | TextureErrorKind::Internal => {
                actix_web::http::StatusCode::INTERNAL_SERVER_ERROR
            }
        }
    }

    /// Yggdrasil protocol `error` field name (e.g. `ForbiddenOperationException`)
    /// paired with [`Self::status_code`] in the JSON error body.
    pub const fn protocol_error_name(&self) -> &'static str {
        match self.kind {
            TextureErrorKind::InvalidToken
            | TextureErrorKind::ForbiddenProfile
            | TextureErrorKind::UploadDisabled
            | TextureErrorKind::UserBanForbidden
            | TextureErrorKind::LibraryWithdrawn
            | TextureErrorKind::LimitExceeded => "ForbiddenOperationException",
            TextureErrorKind::NotFound => "IllegalArgumentException",
            TextureErrorKind::InvalidTextureType
            | TextureErrorKind::InvalidContentType
            | TextureErrorKind::MissingFile
            | TextureErrorKind::InvalidPng
            | TextureErrorKind::InvalidDisplayName
            | TextureErrorKind::InvalidDimensions => "IllegalArgumentException",
            TextureErrorKind::Storage | TextureErrorKind::Internal => "InternalServerError",
        }
    }

    /// Yggdrasil protocol `errorMessage` field; safe for clients — internal
    /// details are only echoed for client-input kinds (`NotFound`,
    /// `InvalidPng`, `InvalidDimensions`), never for `Storage` or `Internal`.
    pub fn protocol_message(&self) -> String {
        match self.kind {
            TextureErrorKind::InvalidTextureType => "Invalid texture type.".to_string(),
            TextureErrorKind::UploadDisabled => "Texture upload is disabled.".to_string(),
            TextureErrorKind::UserBanForbidden => {
                "Texture upload is restricted for this account.".to_string()
            }
            TextureErrorKind::InvalidToken => "Invalid token.".to_string(),
            TextureErrorKind::ForbiddenProfile => {
                "Profile does not belong to this user.".to_string()
            }
            TextureErrorKind::LibraryWithdrawn => {
                "This texture was withdrawn from the texture library and cannot be equipped until it is resubmitted."
                    .to_string()
            }
            TextureErrorKind::LimitExceeded => "Texture upload limit reached.".to_string(),
            TextureErrorKind::NotFound => self
                .detail
                .clone()
                .unwrap_or_else(|| "Texture not found.".to_string()),
            TextureErrorKind::InvalidContentType => "Texture file must be image/png.".to_string(),
            TextureErrorKind::MissingFile => "Texture upload file is missing.".to_string(),
            TextureErrorKind::InvalidPng => self
                .detail
                .clone()
                .unwrap_or_else(|| "Invalid PNG texture.".to_string()),
            TextureErrorKind::InvalidDimensions => self
                .detail
                .clone()
                .unwrap_or_else(|| "Invalid texture dimensions.".to_string()),
            TextureErrorKind::InvalidDisplayName => self
                .detail
                .clone()
                .unwrap_or_else(|| "Invalid texture display name.".to_string()),
            TextureErrorKind::Storage => "Object storage failed.".to_string(),
            TextureErrorKind::Internal => "Internal server error.".to_string(),
        }
    }
}

impl From<AsterError> for TextureError {
    fn from(value: AsterError) -> Self {
        if value.api_error_code_override()
            == Some(crate::api::error_code::AsterErrorCode::UserBanForbidden)
        {
            tracing::debug!(error = %value, "texture service rejected by user capability ban");
            return Self {
                kind: TextureErrorKind::UserBanForbidden,
                detail: None,
                source: Some(value),
            };
        }
        // Staff writing a resource of an account it may not manage (`user::ResourceWriter`).
        if matches!(value, AsterError::AuthForbidden(_))
            || value.api_error_code()
                == crate::api::error_code::AsterErrorCode::UserManagementForbidden
        {
            return Self {
                kind: TextureErrorKind::ForbiddenProfile,
                detail: None,
                source: Some(value),
            };
        }
        if value.api_error_code_override()
            == Some(crate::api::error_code::AsterErrorCode::MinecraftTextureLimitExceeded)
        {
            tracing::debug!(error = %value, "texture service rejected by user group quota");
            return Self {
                kind: TextureErrorKind::LimitExceeded,
                detail: None,
                source: Some(value),
            };
        }
        // Every other AsterError comes from the database or another internal
        // dependency, never from object storage (that arrives as
        // `TextureStoreError`). Reporting it as a storage failure sent
        // investigations to the wrong layer.
        tracing::warn!(error = %value, "texture service failed");
        Self {
            kind: TextureErrorKind::Internal,
            detail: None,
            source: Some(value),
        }
    }
}

/// Lets a texture service closure run directly under
/// `aster_forge_db::transaction::with_transaction`, whose error type must
/// convert Forge's transaction-boundary failures. The mapping is the
/// [`AsterError`] chain's, unchanged.
impl From<aster_forge_db::DbError> for TextureError {
    fn from(value: aster_forge_db::DbError) -> Self {
        Self::from(AsterError::from(value))
    }
}

/// The stable client-facing message; internal details stay server-side (see
/// [`Self::protocol_message`]).
impl std::fmt::Display for TextureError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.protocol_message())
    }
}

impl From<aster_yggdrasil_texture_storage::TextureStoreError> for TextureError {
    fn from(value: aster_yggdrasil_texture_storage::TextureStoreError) -> Self {
        tracing::warn!(error = %value, "texture object storage failed");
        Self::new(TextureErrorKind::Storage)
    }
}

#[cfg(test)]
mod tests {
    use crate::errors::AsterError;
    use crate::services::texture::{TextureError, TextureErrorKind};

    #[test]
    fn storage_errors_do_not_expose_internal_details_to_clients() {
        let error = TextureError::with_detail(
            TextureErrorKind::Storage,
            "S3 object upload failed: endpoint=https://s3.internal, bucket=private",
        );

        assert_eq!(error.protocol_message(), "Object storage failed.");
    }

    #[test]
    fn aster_errors_map_to_internal_errors_without_exposing_details() {
        let error = TextureError::from(AsterError::internal_error(
            "unexpected projection state: user_id=42",
        ));

        assert_eq!(error.kind(), TextureErrorKind::Internal);
        assert_eq!(error.protocol_message(), "Internal server error.");
        assert_eq!(
            error.status_code(),
            actix_web::http::StatusCode::INTERNAL_SERVER_ERROR
        );
        assert_eq!(error.protocol_error_name(), "InternalServerError");
    }

    #[test]
    fn database_errors_are_not_reported_as_object_storage_failures() {
        let error = TextureError::from(AsterError::database_operation(
            "FOREIGN KEY constraint failed: minecraft_profile_textures.texture_id",
        ));

        assert_eq!(error.kind(), TextureErrorKind::Internal);
        assert!(!error.protocol_message().contains("storage"));
        assert!(!error.protocol_message().contains("FOREIGN KEY"));
        assert!(
            error
                .into_internal_error()
                .to_string()
                .contains("FOREIGN KEY constraint failed"),
            "the original error stays available server-side"
        );
    }

    #[test]
    fn object_storage_errors_keep_the_storage_contract() {
        let error = TextureError::new(TextureErrorKind::Storage);

        assert_eq!(error.protocol_message(), "Object storage failed.");
        assert_eq!(error.protocol_error_name(), "InternalServerError");
    }

    #[test]
    fn unknown_commit_outcomes_survive_the_texture_error_round_trip() {
        let error = TextureError::from(AsterError::database_commit_outcome_unknown(
            "connection closed during commit",
            None,
        ));

        assert_eq!(error.kind(), TextureErrorKind::Internal);
        assert!(error.commit_outcome_unknown());
        assert_eq!(error.protocol_message(), "Internal server error.");
        assert!(
            error
                .into_internal_error()
                .database_commit_outcome_is_unknown()
        );
    }

    #[test]
    fn user_ban_errors_keep_their_own_texture_error_kind() {
        let error = TextureError::from(AsterError::auth_forbidden_code(
            crate::api::error_code::AsterErrorCode::UserBanForbidden,
            "user is banned from texture_upload",
        ));

        assert_eq!(error.kind(), TextureErrorKind::UserBanForbidden);
        assert_eq!(
            error.protocol_message(),
            "Texture upload is restricted for this account."
        );
        assert_eq!(
            error.into_internal_error().api_error_code_override(),
            Some(crate::api::error_code::AsterErrorCode::UserBanForbidden)
        );
    }

    #[test]
    fn staff_refusals_keep_their_forbidden_answer() {
        let error = TextureError::from(AsterError::auth_forbidden("not this account"));

        assert_eq!(error.kind(), TextureErrorKind::ForbiddenProfile);
        assert!(matches!(
            error.into_internal_error(),
            AsterError::AuthForbidden(_)
        ));

        let coded = TextureError::from(AsterError::auth_forbidden_code(
            crate::api::error_code::AsterErrorCode::UserManagementForbidden,
            "not this account",
        ));
        assert_eq!(coded.kind(), TextureErrorKind::ForbiddenProfile);
        assert_eq!(
            coded.into_internal_error().api_error_code(),
            crate::api::error_code::AsterErrorCode::UserManagementForbidden
        );
    }
}
