//! Conversions from foreign errors into [`AsterError`]: `From` impls for
//! the Forge error types, and the [`MapAsterErr`] extension trait for
//! `Display` errors.

use std::any::Any;

use super::{AsterError, Result};
use crate::api::error_code::AsterErrorCode;

/// A driver error is classified by Forge first, so its text (SQL fragments,
/// constraint and table names, connection details) never becomes a message.
impl From<sea_orm::DbErr> for AsterError {
    fn from(value: sea_orm::DbErr) -> Self {
        Self::from(aster_forge_db::DbError::from(value))
    }
}

/// Runtime database failures, by what Forge knows about the work's outcome
/// ([`aster_forge_db::DbErrorKind`]). `Display` of a [`aster_forge_db::DbError`]
/// carries only the stage, class, SQLSTATE and kind.
impl From<aster_forge_db::DbError> for AsterError {
    fn from(value: aster_forge_db::DbError) -> Self {
        let message = value.to_string();
        if value.database_error_kind() == Some(aster_forge_db::DatabaseErrorKind::NotFound) {
            return Self::record_not_found(message);
        }
        match value.kind() {
            aster_forge_db::DbErrorKind::Unavailable => Self::database_connection(message),
            aster_forge_db::DbErrorKind::OutcomeUnknown => {
                Self::database_commit_outcome_unknown(message, value.database_error_kind())
            }
            aster_forge_db::DbErrorKind::RolledBack => match value.database_error_kind() {
                Some(kind) => Self::database_operation_classified(message, kind),
                None => Self::database_operation(message),
            },
        }
    }
}

/// Forge's account and session store, by variant: its database failures keep Forge's outcome
/// classification, an exhausted session version or a lost name claim asks the client to retry
/// later (retryable), and everything else (a row the store never writes, the clock, signing, a
/// lifecycle decision the store can't carry out) is internal.
impl From<aster_forge_auth::accounts::AccountStoreError> for AsterError {
    fn from(value: aster_forge_auth::accounts::AccountStoreError) -> Self {
        use aster_forge_auth::accounts::AccountStoreError;
        match value {
            AccountStoreError::Database(error) => Self::from(error),
            AccountStoreError::GeneratedKeyTaken | AccountStoreError::ClaimLost => {
                Self::runtime_unavailable_retryable(value.to_string())
            }
            AccountStoreError::SessionVersionExhausted { .. }
            | AccountStoreError::CorruptRow { .. }
            | AccountStoreError::CorruptInvitation { .. }
            | AccountStoreError::CursorOrderMismatch { .. }
            | AccountStoreError::Clock(_)
            | AccountStoreError::AfterInsert(_)
            | AccountStoreError::LifecycleMismatch
            | AccountStoreError::Signing(_) => Self::internal_error(value.to_string()),
        }
    }
}

impl From<aster_forge_auth::external::store::ExternalAuthStoreError> for AsterError {
    fn from(value: aster_forge_auth::external::store::ExternalAuthStoreError) -> Self {
        use aster_forge_auth::external::store::ExternalAuthStoreError;
        match value {
            ExternalAuthStoreError::Database(error) => Self::from(error),
            ExternalAuthStoreError::InvalidEntry { .. }
            | ExternalAuthStoreError::Clock(_)
            | ExternalAuthStoreError::AfterInsert(_) => Self::internal_error(value.to_string()),
        }
    }
}

/// Forge's account flows, by variant: a product hook's own error comes back as it was, the
/// stores' database failures keep Forge's outcome classification, a busy password worker asks the
/// client to retry, a new address taken meanwhile is the address-exists answer, an invitation
/// ended meanwhile is the link-not-valid answer, a link to mail without a public origin is the
/// 500 "public site URL required" answer, and everything else (a
/// corrupt row, a refused key, a flow Yggdrasil never switches off) is internal.
impl From<aster_forge_auth::flows::FlowError<AsterError>> for AsterError {
    fn from(value: aster_forge_auth::flows::FlowError<AsterError>) -> Self {
        use aster_forge_audit::AuditLogStoreError;
        use aster_forge_auth::credentials::PasswordWorkError;
        use aster_forge_auth::flows::FlowError;
        use aster_forge_auth::verification::{CooldownStoreError, VerificationStoreError};
        use aster_forge_db::lock::StampError;
        use aster_forge_mail::MailOutboxStoreError;
        match value {
            FlowError::Hook(error) => error,
            FlowError::Accounts(error) => Self::from(error),
            FlowError::Tokens(VerificationStoreError::Database(error))
            | FlowError::Cooldowns(CooldownStoreError::Database(error))
            | FlowError::Outbox(
                MailOutboxStoreError::Database(error)
                | MailOutboxStoreError::AfterInsert(StampError::Database(error)),
            )
            | FlowError::Audit(
                AuditLogStoreError::Database(error)
                | AuditLogStoreError::AfterInsert(StampError::Database(error)),
            )
            | FlowError::Database(error) => Self::from(error),
            // The account purge queued with a deletion: the task store's own mapping.
            FlowError::Tasks(error) => Self::from(error),
            FlowError::NoPublicOrigin => Self::public_site_url_required(),
            FlowError::PasswordWork(PasswordWorkError::Busy) => {
                Self::runtime_unavailable_retryable(value.to_string())
            }
            FlowError::AddressTakenMeanwhile => Self::validation_error_code(
                crate::api::error_code::AsterErrorCode::AuthEmailExists,
                "email already in use",
            ),
            // Revoked, accepted or expired between the page and the acceptance: the link the
            // page brought does not work any more.
            FlowError::InvitationEndedMeanwhile => Self::validation_error_code(
                crate::api::error_code::AsterErrorCode::AuthLinkNotValid,
                "the link is not valid any more",
            ),
            FlowError::Tokens(_)
            | FlowError::Cooldowns(_)
            | FlowError::Outbox(_)
            | FlowError::Audit(_)
            | FlowError::DeliveryKey(_)
            | FlowError::KeyTaken
            | FlowError::PasswordWork(_)
            | FlowError::ConflictingChanges
            | FlowError::LifecycleMismatch
            | FlowError::Disabled => Self::internal_error(value.to_string()),
        }
    }
}

/// The external sign-in flows: each part maps as its own error does; a driver error as the
/// driver's.
impl From<aster_forge_auth::external::sign_in::ExternalFlowError<AsterError>> for AsterError {
    fn from(value: aster_forge_auth::external::sign_in::ExternalFlowError<AsterError>) -> Self {
        use aster_forge_auth::external::sign_in::ExternalFlowError;
        use aster_forge_auth::verification::{CooldownStoreError, VerificationStoreError};
        match value {
            ExternalFlowError::Hook(error) => error,
            ExternalFlowError::Store(error) => Self::from(error),
            ExternalFlowError::Accounts(error) => Self::from(error),
            ExternalFlowError::Flow(error) => Self::from(error),
            ExternalFlowError::Driver(error) => Self::from(error),
            ExternalFlowError::Database(error)
            | ExternalFlowError::Tokens(VerificationStoreError::Database(error))
            | ExternalFlowError::Cooldowns(CooldownStoreError::Database(error)) => {
                Self::from(error)
            }
            ExternalFlowError::Tokens(_) | ExternalFlowError::Cooldowns(_) => {
                Self::internal_error(value.to_string())
            }
        }
    }
}

/// A browser request without the origin Forge's client-address middleware resolves for it: the
/// middleware is missing, a wiring bug.
impl From<aster_forge_middleware::browser::MissingRequestOrigin> for AsterError {
    fn from(value: aster_forge_middleware::browser::MissingRequestOrigin) -> Self {
        Self::internal_error(value.to_string())
    }
}

/// Opening the database at startup: a refused configuration or an
/// unsupported server is a configuration error, an unreachable server a
/// connection error.
impl From<aster_forge_db::DbOpenError> for AsterError {
    fn from(value: aster_forge_db::DbOpenError) -> Self {
        let message = value.to_string();
        match value.kind() {
            aster_forge_db::DbOpenErrorKind::Misconfigured
            | aster_forge_db::DbOpenErrorKind::UnsupportedServer => Self::config_error(message),
            aster_forge_db::DbOpenErrorKind::Unreachable => Self::database_connection(message),
        }
    }
}

/// `[database]` refused by Forge's rules before any connection.
impl From<aster_forge_db::DbConfigProblem> for AsterError {
    fn from(value: aster_forge_db::DbConfigProblem) -> Self {
        Self::config_error(value.to_string())
    }
}

impl From<aster_forge_api::ApiError> for AsterError {
    fn from(value: aster_forge_api::ApiError) -> Self {
        Self::validation_error_code(AsterErrorCode::ValidationCursorInvalid, value.to_string())
    }
}

impl From<aster_forge_utils::UtilsError> for AsterError {
    fn from(value: aster_forge_utils::UtilsError) -> Self {
        Self::internal_error(value.to_string())
    }
}

/// Configuration errors by variant: a refused value is the caller's mistake, an
/// unknown key a missing record, a store or notification failure internal.
/// `Display` never contains the refused value. A type error and a cross-field refusal carry their
/// rule (the type's parse error, the product's rule: they state the rule and never the value), so
/// the message says what to change.
impl From<aster_forge_config::ConfigCoreError> for AsterError {
    fn from(value: aster_forge_config::ConfigCoreError) -> Self {
        use aster_forge_config::ConfigCoreError as E;
        match &value {
            E::InvalidTypedValue { source, .. } | E::RejectedValue { source, .. } => {
                Self::validation_error_code(
                    AsterErrorCode::ConfigValidationFailed,
                    format!("{value}: {source}"),
                )
            }
            E::InvalidValue { .. }
            | E::InvalidStorageValue { .. }
            | E::SealedSetting { .. }
            | E::RegisteredKeyAsCustom { .. }
            | E::Json(_) => Self::validation_error_code(
                AsterErrorCode::ConfigValidationFailed,
                value.to_string(),
            ),
            E::UnknownKey { key } => Self::record_not_found_code(
                AsterErrorCode::ConfigNotFound,
                format!("config key '{key}'"),
            ),
            // A section's own error says what is wrong (the deployment issues, a database
            // setting): it is the operator's fix, so it follows the section name.
            E::InvalidSection { source, .. } => Self::config_error(format!("{value}: {source}")),
            E::InvalidSetting { .. } | E::Load(_) => Self::config_error(value.to_string()),
            // The runtime's notification transport being unreachable is the reload worker's
            // business (a retry can land it), while the rest of a refused value is a product
            // bug, so internal.
            E::Notification(error) if error.is_unavailable() => Self::service_unavailable_code(
                AsterErrorCode::RuntimeUnavailable,
                "the runtime configuration's notification transport is unavailable",
            ),
            E::InvalidDefinition { .. }
            | E::Store(_)
            | E::Notification(_)
            | E::ReloadMessageTooLarge { .. }
            | E::ReloadTopic(_) => Self::internal_error(value.to_string()),
        }
    }
}

/// A Forge store whose tables the migrations did not verify, or a `MySQL` server whose packet
/// limit is too small for it: startup refuses with the store and the gap.
impl From<aster_forge_db::schema::StoreNotReady> for AsterError {
    fn from(value: aster_forge_db::schema::StoreNotReady) -> Self {
        Self::config_error(value.to_string())
    }
}

/// System config store errors by variant: a missing key is a missing record, a system key
/// cannot be deleted, a refused value is the caller's mistake, a database failure keeps
/// Forge's classification, and the rest are internal.
impl From<aster_forge_config::system::SystemConfigStoreError> for AsterError {
    fn from(value: aster_forge_config::system::SystemConfigStoreError) -> Self {
        use aster_forge_config::system::SystemConfigStoreError as E;
        match value {
            E::KeyNotFound { key } => Self::record_not_found_code(
                AsterErrorCode::ConfigNotFound,
                format!("config key '{key}'"),
            ),
            E::SystemKeyDeletionForbidden { .. } => Self::auth_forbidden_code(
                AsterErrorCode::ConfigReadOnly,
                "cannot delete system configuration",
            ),
            E::RegisteredKeyAsCustom { .. }
            | E::SensitivityOnSystemKey { .. }
            | E::SensitivityRemoval { .. } => Self::validation_error_code(
                AsterErrorCode::ConfigValidationFailed,
                value.to_string(),
            ),
            E::ValueTooLarge { .. } => {
                Self::validation_error_code(AsterErrorCode::ConfigValueTooLarge, value.to_string())
            }
            E::RefusedValue(error) => Self::from(error),
            E::Database(error) => Self::from(error),
            E::UnregisteredSystemKey { .. }
            | E::ForeignCheckedValue { .. }
            | E::InvalidRegistry(_)
            | E::Clock(_)
            | E::AfterInsert(_) => Self::internal_error(value.to_string()),
        }
    }
}

/// A clock reading the database cannot store (a leap second, outside the storable years): the
/// process clock is wrong, so internal.
impl From<aster_forge_utils::time::TimestampProblem> for AsterError {
    fn from(value: aster_forge_utils::time::TimestampProblem) -> Self {
        Self::internal_error(format!("the clock reading is refused: {value}"))
    }
}

/// An idempotency or dedupe key the product built breaks the key rules: a product bug, so
/// internal.
impl From<aster_forge_utils::idempotency_key::IdempotencyKeyError> for AsterError {
    fn from(value: aster_forge_utils::idempotency_key::IdempotencyKeyError) -> Self {
        Self::internal_error(format!("an idempotency key is refused: {value}"))
    }
}

/// A stored setting its typed key refuses: the key and the parse error, never the value.
impl From<aster_forge_config::system::ConfigReadError> for AsterError {
    fn from(value: aster_forge_config::system::ConfigReadError) -> Self {
        Self::config_error(format!(
            "{value}: {}",
            std::error::Error::source(&value).map_or_else(String::new, ToString::to_string)
        ))
    }
}

/// Scheduled task store errors by variant: a database failure keeps Forge's classification;
/// an invalid entry, an overflowing time or a clock failure is the product's bug, so internal.
impl From<aster_forge_tasks::ScheduledTaskStoreError> for AsterError {
    fn from(value: aster_forge_tasks::ScheduledTaskStoreError) -> Self {
        use aster_forge_tasks::ScheduledTaskStoreError as E;
        match value {
            E::Database(error) => Self::from(error),
            E::InvalidEntry { .. } | E::ClaimExpiryOverflow | E::NextRunOverflow | E::Clock(_) => {
                Self::internal_error(value.to_string())
            }
        }
    }
}

/// Audit store errors by variant: a database failure keeps Forge's classification; a refused
/// entry, a taken idempotency key, a clock or stamp failure is the product's bug, so internal.
impl From<aster_forge_audit::AuditLogStoreError> for AsterError {
    fn from(value: aster_forge_audit::AuditLogStoreError) -> Self {
        use aster_forge_audit::AuditLogStoreError as E;
        match value {
            E::Database(error) => Self::from(error),
            E::InvalidEntry { .. } | E::IdempotencyConflict | E::Clock(_) | E::AfterInsert(_) => {
                Self::internal_error(value.to_string())
            }
        }
    }
}

/// Queueing a mail: a database failure keeps its classification (a deadlock after the insert
/// may be retried with the transaction); a refused request is a product bug, so internal.
impl From<aster_forge_mail::MailOutboxStoreError> for AsterError {
    fn from(value: aster_forge_mail::MailOutboxStoreError) -> Self {
        use aster_forge_db::lock::StampError;
        use aster_forge_mail::MailOutboxStoreError as E;
        match value {
            E::Database(error) | E::AfterInsert(StampError::Database(error)) => Self::from(error),
            E::InvalidEntry { .. }
            | E::InvalidIdempotencyKey(_)
            | E::IdempotencyConflict
            | E::Clock(_)
            | E::AfterInsert(_) => Self::internal_error(value.to_string()),
        }
    }
}

/// Audit queries: a cursor from another order is the caller's mistake.
impl From<aster_forge_audit::AuditLogQueryError> for AsterError {
    fn from(value: aster_forge_audit::AuditLogQueryError) -> Self {
        use aster_forge_audit::AuditLogQueryError as E;
        match value {
            E::Database(error) => Self::from(error),
            E::CursorOrderMismatch { .. } => Self::validation_error_code(
                AsterErrorCode::AuditLogInvalidFilter,
                value.to_string(),
            ),
        }
    }
}

/// A task consumer's wiring mistake (an undeclared lane, a kind added twice, a heartbeat slower
/// than its lease): a product bug that refuses startup.
impl From<aster_forge_tasks::TaskCoreError> for AsterError {
    fn from(value: aster_forge_tasks::TaskCoreError) -> Self {
        Self::internal_error(value.to_string())
    }
}

/// A handler's stop, so `ctx.ensure_active()?` stops a task handler.
impl From<aster_forge_tasks::TaskStop> for AsterError {
    fn from(stop: aster_forge_tasks::TaskStop) -> Self {
        Self::TaskInterrupted(stop)
    }
}

/// The task queue's errors: a database failure keeps its classification; a purge filter naming a
/// live status is the caller's mistake, and every other case is a product bug or a row no Forge
/// version writes, never the caller's input.
impl From<aster_forge_tasks::TaskStoreError> for AsterError {
    fn from(value: aster_forge_tasks::TaskStoreError) -> Self {
        use aster_forge_tasks::TaskStoreError as E;
        match value {
            E::Database(error) => Self::from(error),
            E::NonFinishedPurgeStatus { .. } => Self::validation_error_code(
                AsterErrorCode::TaskCleanupFilterInvalid,
                value.to_string(),
            ),
            E::InvalidEntry { .. }
            | E::Clock(_)
            | E::AfterInsert(_)
            | E::CorruptRow { .. }
            | E::Json { .. } => Self::internal_error(value.to_string()),
        }
    }
}

/// External sign-in errors by variant: a refused input is the caller's mistake, a provider
/// failure the provider's answer, a misassembled driver or missing TLS backend a configuration
/// problem, and a malformed stored value an internal one.
impl From<aster_forge_external_auth::ExternalAuthError> for AsterError {
    fn from(value: aster_forge_external_auth::ExternalAuthError) -> Self {
        use aster_forge_external_auth::ExternalAuthError as E;
        let message = value.to_string();
        match value {
            E::InvalidInput { .. } => {
                Self::validation_error_code(AsterErrorCode::ExternalAuthInvalidInput, message)
            }
            E::Provider(_) => Self::external_auth_error(message),
            E::DriverNotRegistered { .. }
            | E::DriverDescriptorMismatch { .. }
            | E::DriverRequiresUnsupportedEndpoint { .. }
            | E::ProtocolMismatch { .. }
            | E::HttpClient(_)
            | E::Tls(_) => Self::config_error(message),
            E::InvalidStored { .. } => Self::internal_error(message),
        }
    }
}

impl From<aster_forge_crypto::CryptoError> for AsterError {
    fn from(value: aster_forge_crypto::CryptoError) -> Self {
        Self::internal_error(value.to_string())
    }
}

impl From<aster_forge_validation::ValidationError> for AsterError {
    fn from(value: aster_forge_validation::ValidationError) -> Self {
        Self::validation_error(value.to_string())
    }
}

impl From<jsonwebtoken::errors::Error> for AsterError {
    fn from(value: jsonwebtoken::errors::Error) -> Self {
        match value.kind() {
            jsonwebtoken::errors::ErrorKind::ExpiredSignature => {
                Self::auth_token_expired("token expired")
            }
            jsonwebtoken::errors::ErrorKind::InvalidToken
            | jsonwebtoken::errors::ErrorKind::InvalidSignature
            | jsonwebtoken::errors::ErrorKind::InvalidEcdsaKey
            | jsonwebtoken::errors::ErrorKind::InvalidEddsaKey
            | jsonwebtoken::errors::ErrorKind::InvalidRsaKey(_)
            | jsonwebtoken::errors::ErrorKind::RsaFailedSigning
            | jsonwebtoken::errors::ErrorKind::Signing(_)
            | jsonwebtoken::errors::ErrorKind::InvalidAlgorithmName
            | jsonwebtoken::errors::ErrorKind::UnsupportedAlgorithm
            | jsonwebtoken::errors::ErrorKind::InvalidKeyFormat
            | jsonwebtoken::errors::ErrorKind::MissingRequiredClaim(_)
            | jsonwebtoken::errors::ErrorKind::InvalidClaimFormat(_)
            | jsonwebtoken::errors::ErrorKind::InvalidIssuer
            | jsonwebtoken::errors::ErrorKind::InvalidAudience
            | jsonwebtoken::errors::ErrorKind::InvalidSubject
            | jsonwebtoken::errors::ErrorKind::ImmatureSignature
            | jsonwebtoken::errors::ErrorKind::InvalidAlgorithm
            | jsonwebtoken::errors::ErrorKind::MissingAlgorithm
            | jsonwebtoken::errors::ErrorKind::Base64(_)
            | jsonwebtoken::errors::ErrorKind::Json(_)
            | jsonwebtoken::errors::ErrorKind::Utf8(_)
            | jsonwebtoken::errors::ErrorKind::Provider(_)
            | _ => Self::auth_token_invalid(value.to_string()),
        }
    }
}

fn map_display_error<E: std::fmt::Display + 'static>(
    error: E,
    context: Option<&str>,
    mapper: impl FnOnce(String) -> AsterError,
) -> AsterError {
    if let Some(db_error) = (&error as &dyn Any).downcast_ref::<sea_orm::DbErr>()
        && let sea_orm::DbErr::RecordNotFound(message) = db_error
    {
        let message = match context {
            Some(context) => format!("{context}: {message}"),
            None => message.clone(),
        };
        return AsterError::record_not_found(message);
    }

    let message = match context {
        Some(context) => format!("{context}: {error}"),
        None => error.to_string(),
    };
    mapper(message)
}

/// Extension trait mapping foreign `Display` errors into [`AsterError`].
///
/// The message-based helpers special-case `sea_orm::DbErr::RecordNotFound`,
/// converting it into a `RecordNotFound` error regardless of the mapper
/// passed, so missing rows surface as 404 responses.
pub trait MapAsterErr<T> {
    /// Maps the error's `Display` representation through the given
    /// constructor.
    fn map_aster_err(self, mapper: impl FnOnce(String) -> AsterError) -> Result<T>;
    /// Like `map_aster_err`, but prefixes the message with `context`.
    fn map_aster_err_ctx(
        self,
        context: &str,
        mapper: impl FnOnce(String) -> AsterError,
    ) -> Result<T>;
    /// Replaces any error with a fixed [`AsterError`] built on demand,
    /// discarding the original message.
    fn map_aster_err_with(self, mapper: impl FnOnce() -> AsterError) -> Result<T>;
}

impl<T, E: std::fmt::Display + 'static> MapAsterErr<T> for std::result::Result<T, E> {
    fn map_aster_err(self, mapper: impl FnOnce(String) -> AsterError) -> Result<T> {
        self.map_err(|error| map_display_error(error, None, mapper))
    }

    fn map_aster_err_ctx(
        self,
        context: &str,
        mapper: impl FnOnce(String) -> AsterError,
    ) -> Result<T> {
        self.map_err(|error| map_display_error(error, Some(context), mapper))
    }

    fn map_aster_err_with(self, mapper: impl FnOnce() -> AsterError) -> Result<T> {
        self.map_err(|_| mapper())
    }
}

/// Formats an arbitrary `Display` value into its string representation.
pub fn display_error(error: impl std::fmt::Display) -> String {
    error.to_string()
}
