//! Unified error type.

use crate::api::error_code::AsterErrorCode;
use crate::api::response::ApiResponse;
use actix_web::http::StatusCode;
use actix_web::{HttpResponse, ResponseError};
use std::any::Any;

/// Convenience alias for results that fail with the unified [`AsterError`].
pub type Result<T> = std::result::Result<T, AsterError>;

/// The response text of every database failure; the detail goes to the log.
pub const DATABASE_FAILURE_PUBLIC_MESSAGE: &str = "database operation failed";

/// Unified application error type.
///
/// `Public` errors carry a caller-chosen status, API code, message and
/// retryability hint that are exposed verbatim; every other variant maps to a
/// fixed internal code, HTTP status, [`AsterErrorCode`] and retryability
/// policy through the accessor methods on this type.
#[derive(Debug, Clone)]
pub enum AsterError {
    /// Publicly constructed error exposing an explicit HTTP status, API
    /// error code, client-facing message and optional retryability hint.
    Public {
        /// Stable internal error code recorded in logs; never exposed in responses.
        internal_code: &'static str,
        /// HTTP status returned to the client.
        status: StatusCode,
        /// Public API error code rendered in the response body.
        code: AsterErrorCode,
        /// Client-facing message rendered in the response body.
        message: String,
        /// Optional hint that the client may retry the same request.
        retryable: Option<bool>,
    },
    /// Database connection failure; internal code E001, mapped to a 500
    /// response with `DatabaseError` and a retryable hint.
    DatabaseConnection(String),
    /// Database operation failure after retries; internal code E002, mapped
    /// to a 500 response with `DatabaseError` and a retryable hint.
    DatabaseOperation(String),
    /// Database operation failure classified by a Forge `DatabaseErrorKind`;
    /// internal code E002, mapped to a 500 response with `DatabaseError` and
    /// a retryable hint.
    DatabaseOperationClassified {
        /// Human-readable failure description.
        message: String,
        /// Classified failure kind used by callers for retry decisions.
        kind: aster_forge_db::DatabaseErrorKind,
    },
    /// Transaction commit outcome could not be observed (connection lost
    /// mid-commit); internal code E002, mapped to a 500 response with
    /// `DatabaseError` and marked non-retryable because replaying is unsafe.
    DatabaseCommitOutcomeUnknown {
        /// Human-readable failure description.
        message: String,
        /// Classified failure kind, when the driver could infer one.
        kind: Option<aster_forge_db::DatabaseErrorKind>,
    },
    /// Configuration loading or lookup failure; internal code E003, mapped
    /// to a 500 response with `ConfigError`.
    ConfigError(String),
    /// Request or domain validation failure; internal code E005, mapped to a
    /// 400 response with `BadRequest`.
    ValidationError(String),
    /// Authentication rejected because credentials did not match; internal
    /// code E010, mapped to a 401 response with `AuthCredentialsFailed`.
    AuthInvalidCredentials(String),
    /// Token failed verification or parsing; internal code E012, mapped to a
    /// 401 response with `AuthTokenInvalid`.
    AuthTokenInvalid(String),
    /// Token is structurally valid but past its validity window; internal
    /// code E011, mapped to a 401 response with `AuthTokenExpired`.
    AuthTokenExpired(String),
    /// Authenticated principal lacks permission for the action; internal
    /// code E013, mapped to a 403 response with `Forbidden`.
    AuthForbidden(String),
    /// Requested record does not exist; internal code E006, mapped to a 404
    /// response with `NotFound`.
    RecordNotFound(String),
    /// External authentication provider flow failed; internal code E020,
    /// mapped to a 400 response with `ExternalAuthError`.
    ExternalAuthError(String),
    /// Mail subsystem has no usable SMTP configuration; internal code E030,
    /// mapped to a 503 response with `MailNotConfigured`, non-retryable.
    MailNotConfigured(String),
    /// Outbound SMTP delivery failed; internal code E031, mapped to a 503
    /// response with `MailDeliveryFailed`, retryable.
    MailDeliveryFailed(String),
    /// Background task execution stopped by a lease or worker control
    /// outcome; internal code E040, mapped to a 500 response with
    /// `InternalServerError`. The task runner matches on `interruption`
    /// instead of the rendered message.
    TaskInterrupted {
        /// Structured reason the task body stopped.
        interruption: TaskInterruption,
        /// Human-readable failure description.
        message: String,
    },
    /// Unclassified internal failure; internal code E004, mapped to a 500
    /// response with `InternalServerError`.
    InternalError(String),
}

/// Structured reason a background task body stopped before completing,
/// preserved from Forge's `TaskCoreError` control variants.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskInterruption {
    /// Another worker took over the processing lease.
    LeaseLost,
    /// The worker did not renew its lease before the safety deadline.
    LeaseRenewalTimedOut,
    /// Cooperative cancellation was requested for the task.
    CancellationRequested,
    /// The worker is shutting down and should release the lease.
    WorkerShutdownRequested,
}

impl AsterError {
    /// Builds a database connection failure from a raw message.
    pub fn database_connection(message: impl Into<String>) -> Self {
        Self::DatabaseConnection(message.into())
    }

    fn public_error(status: StatusCode, code: AsterErrorCode, message: impl Into<String>) -> Self {
        Self::Public {
            internal_code: "E100",
            status,
            code,
            message: message.into(),
            retryable: None,
        }
    }

    fn public_error_with_retryable(
        status: StatusCode,
        code: AsterErrorCode,
        message: impl Into<String>,
        retryable: Option<bool>,
    ) -> Self {
        Self::Public {
            internal_code: "E100",
            status,
            code,
            message: message.into(),
            retryable,
        }
    }

    /// Builds a public 400 validation error carrying a specific AsterErrorCode.
    pub fn validation_error_code(code: AsterErrorCode, message: impl Into<String>) -> Self {
        Self::public_error(StatusCode::BAD_REQUEST, code, message)
    }

    /// Builds a public 400 error with the generic `ValidationFailed` code.
    pub fn validation_failed(message: impl Into<String>) -> Self {
        Self::validation_error_code(AsterErrorCode::ValidationFailed, message)
    }

    /// Builds a public 404 error carrying a specific AsterErrorCode for
    /// missing resources.
    pub fn record_not_found_code(code: AsterErrorCode, message: impl Into<String>) -> Self {
        Self::public_error(StatusCode::NOT_FOUND, code, message)
    }

    /// Builds a public 403 error carrying a specific AsterErrorCode for
    /// denied actions.
    pub fn auth_forbidden_code(code: AsterErrorCode, message: impl Into<String>) -> Self {
        Self::public_error(StatusCode::FORBIDDEN, code, message)
    }

    /// Builds a public 409 error carrying a specific AsterErrorCode for a request the
    /// resource's current state does not take.
    pub fn conflict_code(code: AsterErrorCode, message: impl Into<String>) -> Self {
        Self::public_error(StatusCode::CONFLICT, code, message)
    }

    /// Builds a public 401 error carrying a specific AsterErrorCode for
    /// unauthenticated requests.
    pub fn auth_unauthorized_code(code: AsterErrorCode, message: impl Into<String>) -> Self {
        Self::public_error(StatusCode::UNAUTHORIZED, code, message)
    }

    /// Builds a public 403 error signaling that administrator privileges
    /// are required.
    pub fn auth_admin_required(message: impl Into<String>) -> Self {
        Self::auth_forbidden_code(AsterErrorCode::AuthAdminRequired, message)
    }

    /// Builds a public 403 error for requests that carry no CSRF token.
    pub fn auth_csrf_missing(message: impl Into<String>) -> Self {
        Self::auth_forbidden_code(AsterErrorCode::AuthCsrfMissing, message)
    }

    /// Builds a public 403 error for requests with a mismatched or stale
    /// CSRF token.
    pub fn auth_csrf_invalid(message: impl Into<String>) -> Self {
        Self::auth_forbidden_code(AsterErrorCode::AuthCsrfInvalid, message)
    }

    /// Builds a public 500 error carrying a specific AsterErrorCode for
    /// internal failures.
    pub fn internal_error_code(code: AsterErrorCode, message: impl Into<String>) -> Self {
        Self::public_error(StatusCode::INTERNAL_SERVER_ERROR, code, message)
    }

    /// Builds a public 503 error carrying a specific AsterErrorCode for
    /// temporarily unavailable services.
    pub fn service_unavailable_code(code: AsterErrorCode, message: impl Into<String>) -> Self {
        Self::public_error_with_retryable(StatusCode::SERVICE_UNAVAILABLE, code, message, None)
    }

    /// Builds a public 503 `RuntimeUnavailable` error flagged retryable so
    /// clients may poll again later.
    pub fn runtime_unavailable_retryable(message: impl Into<String>) -> Self {
        Self::public_error_with_retryable(
            StatusCode::SERVICE_UNAVAILABLE,
            AsterErrorCode::RuntimeUnavailable,
            message,
            Some(true),
        )
    }

    /// Builds a public 413 error for request bodies exceeding the configured
    /// size limit.
    pub fn request_payload_too_large(message: impl Into<String>) -> Self {
        Self::public_error(
            StatusCode::PAYLOAD_TOO_LARGE,
            AsterErrorCode::RequestPayloadTooLarge,
            message,
        )
    }

    /// Builds a public 429 error emitted when a rate limit budget is
    /// exhausted.
    pub fn rate_limited(message: impl Into<String>) -> Self {
        Self::public_error(
            StatusCode::TOO_MANY_REQUESTS,
            AsterErrorCode::RateLimited,
            message,
        )
    }

    /// Builds a database operation failure from a raw message.
    pub fn database_operation(message: impl Into<String>) -> Self {
        Self::DatabaseOperation(message.into())
    }

    /// Builds a database operation failure that preserves the Forge
    /// `DatabaseErrorKind` for retry decisions.
    pub fn database_operation_classified(
        message: impl Into<String>,
        kind: aster_forge_db::DatabaseErrorKind,
    ) -> Self {
        Self::DatabaseOperationClassified {
            message: message.into(),
            kind,
        }
    }

    /// Builds an unknown-commit-outcome error, optionally carrying a
    /// classified database failure kind.
    pub fn database_commit_outcome_unknown(
        message: impl Into<String>,
        kind: Option<aster_forge_db::DatabaseErrorKind>,
    ) -> Self {
        Self::DatabaseCommitOutcomeUnknown {
            message: message.into(),
            kind,
        }
    }

    /// Returns the classified database failure kind preserved by this error,
    /// if any.
    pub fn database_error_kind(&self) -> Option<aster_forge_db::DatabaseErrorKind> {
        match self {
            Self::DatabaseOperationClassified { kind, .. } => Some(*kind),
            Self::DatabaseCommitOutcomeUnknown { kind, .. } => *kind,
            _ => None,
        }
    }

    /// Returns the structured task interruption carried by this error, if
    /// any.
    pub fn task_interruption(&self) -> Option<TaskInterruption> {
        match self {
            Self::TaskInterrupted { interruption, .. } => Some(*interruption),
            _ => None,
        }
    }

    /// Whether running the whole transaction again may cure this error: a rolled-back
    /// transaction the database chose as a deadlock or serialization victim. The predicate of
    /// every retrying account transaction, and of the account hooks' `is_retryable`.
    pub fn is_retryable_transaction(&self) -> bool {
        matches!(
            self,
            Self::DatabaseOperationClassified {
                kind: aster_forge_db::DatabaseErrorKind::Deadlock
                    | aster_forge_db::DatabaseErrorKind::SerializationFailure,
                ..
            }
        )
    }

    /// Returns true when the transaction commit outcome could not be
    /// observed, so replaying the operation is unsafe.
    pub fn database_commit_outcome_is_unknown(&self) -> bool {
        matches!(self, Self::DatabaseCommitOutcomeUnknown { .. })
    }

    /// Builds a configuration loading or lookup failure from a message.
    pub fn config_error(message: impl Into<String>) -> Self {
        Self::ConfigError(message.into())
    }

    /// Builds a request or domain validation failure from a message.
    pub fn validation_error(message: impl Into<String>) -> Self {
        Self::ValidationError(message.into())
    }

    /// Builds a credentials-check failure for login and password flows.
    pub fn auth_invalid_credentials(message: impl Into<String>) -> Self {
        Self::AuthInvalidCredentials(message.into())
    }

    /// Builds a token verification failure for malformed or unverifiable
    /// tokens.
    pub fn auth_token_invalid(message: impl Into<String>) -> Self {
        Self::AuthTokenInvalid(message.into())
    }

    /// Builds a token expiry failure for tokens past their validity window.
    pub fn auth_token_expired(message: impl Into<String>) -> Self {
        Self::AuthTokenExpired(message.into())
    }

    /// Builds a permission failure for authenticated principals lacking
    /// required privileges.
    pub fn auth_forbidden(message: impl Into<String>) -> Self {
        Self::AuthForbidden(message.into())
    }

    /// Builds a public 403 error for accounts that have not completed
    /// activation.
    pub fn auth_pending_activation(message: impl Into<String>) -> Self {
        Self::auth_forbidden_code(AsterErrorCode::AuthPendingActivation, message)
    }

    /// Builds a public 400 error for an invalid contact verification code.
    pub fn contact_verification_invalid(message: impl Into<String>) -> Self {
        Self::validation_error_code(AsterErrorCode::ContactVerificationInvalid, message)
    }

    /// Builds a public 410 error for an expired contact verification code.
    pub fn contact_verification_expired(message: impl Into<String>) -> Self {
        Self::public_error(
            StatusCode::GONE,
            AsterErrorCode::ContactVerificationExpired,
            message,
        )
    }

    /// Builds a public 500 error emitted when avatar rendering fails.
    pub fn avatar_render_failed(message: impl Into<String>) -> Self {
        Self::internal_error_code(AsterErrorCode::AvatarRenderFailed, message)
    }

    /// Builds a missing-record failure from a message.
    pub fn record_not_found(message: impl Into<String>) -> Self {
        Self::RecordNotFound(message.into())
    }

    /// Builds an external authentication provider failure from a message.
    pub fn external_auth_error(message: impl Into<String>) -> Self {
        Self::ExternalAuthError(message.into())
    }

    /// Builds a mail-subsystem failure for missing SMTP configuration.
    pub fn mail_not_configured(message: impl Into<String>) -> Self {
        Self::MailNotConfigured(message.into())
    }

    /// Builds a mail-subsystem failure for failed outbound delivery.
    pub fn mail_delivery_failed(message: impl Into<String>) -> Self {
        Self::MailDeliveryFailed(message.into())
    }

    /// Builds an unclassified internal failure from a message.
    pub fn internal_error(message: impl Into<String>) -> Self {
        Self::InternalError(message.into())
    }

    /// Returns the stable internal error code (E0xx) used for log
    /// correlation; never exposed in API responses.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Public { internal_code, .. } => internal_code,
            Self::DatabaseConnection(_) => "E001",
            Self::DatabaseOperation(_)
            | Self::DatabaseOperationClassified { .. }
            | Self::DatabaseCommitOutcomeUnknown { .. } => "E002",
            Self::ConfigError(_) => "E003",
            Self::InternalError(_) => "E004",
            Self::ValidationError(_) => "E005",
            Self::RecordNotFound(_) => "E006",
            Self::AuthInvalidCredentials(_) => "E010",
            Self::AuthTokenExpired(_) => "E011",
            Self::AuthTokenInvalid(_) => "E012",
            Self::AuthForbidden(_) => "E013",
            Self::ExternalAuthError(_) => "E020",
            Self::MailNotConfigured(_) => "E030",
            Self::MailDeliveryFailed(_) => "E031",
            Self::TaskInterrupted { .. } => "E040",
        }
    }

    /// Maps the error to the public AsterErrorCode rendered in the Forge
    /// response envelope.
    pub fn api_error_code(&self) -> AsterErrorCode {
        match self {
            Self::Public { code, .. } => *code,
            Self::DatabaseConnection(_)
            | Self::DatabaseOperation(_)
            | Self::DatabaseOperationClassified { .. }
            | Self::DatabaseCommitOutcomeUnknown { .. } => AsterErrorCode::DatabaseError,
            Self::ConfigError(_) => AsterErrorCode::ConfigError,
            Self::ValidationError(_) => AsterErrorCode::BadRequest,
            Self::AuthInvalidCredentials(_) => AsterErrorCode::AuthCredentialsFailed,
            Self::AuthTokenInvalid(_) => AsterErrorCode::AuthTokenInvalid,
            Self::AuthTokenExpired(_) => AsterErrorCode::AuthTokenExpired,
            Self::AuthForbidden(_) => AsterErrorCode::Forbidden,
            Self::RecordNotFound(_) => AsterErrorCode::NotFound,
            Self::ExternalAuthError(_) => AsterErrorCode::ExternalAuthError,
            Self::MailNotConfigured(_) => AsterErrorCode::MailNotConfigured,
            Self::MailDeliveryFailed(_) => AsterErrorCode::MailDeliveryFailed,
            Self::TaskInterrupted { .. } | Self::InternalError(_) => {
                AsterErrorCode::InternalServerError
            }
        }
    }

    /// Returns the explicit API error code for `Public` errors, or `None`
    /// when the variant's code is derived from its fixed classification.
    pub fn api_error_code_override(&self) -> Option<AsterErrorCode> {
        match self {
            Self::Public { code, .. } => Some(*code),
            _ => None,
        }
    }

    /// Returns the retryability hint exposed to clients: a database that could
    /// not be reached, a transient lock conflict and a mail delivery failure
    /// are retryable; any other database failure, an unknown commit outcome and
    /// missing mail configuration are not; the remaining variants carry no hint.
    pub fn retryable(&self) -> Option<bool> {
        match self {
            Self::Public { retryable, .. } => *retryable,
            Self::DatabaseConnection(_) => Some(true),
            Self::DatabaseOperationClassified { kind, .. } => Some(kind.is_transient_locking()),
            Self::DatabaseOperation(_) | Self::DatabaseCommitOutcomeUnknown { .. } => Some(false),
            Self::MailDeliveryFailed(_) => Some(true),
            Self::MailNotConfigured(_) => Some(false),
            _ => None,
        }
    }

    /// Returns the client-facing message string carried by the error.
    pub fn message(&self) -> &str {
        match self {
            Self::Public { message, .. } => message,
            Self::DatabaseConnection(message)
            | Self::DatabaseOperation(message)
            | Self::ConfigError(message)
            | Self::ValidationError(message)
            | Self::AuthInvalidCredentials(message)
            | Self::AuthTokenInvalid(message)
            | Self::AuthTokenExpired(message)
            | Self::AuthForbidden(message)
            | Self::RecordNotFound(message)
            | Self::ExternalAuthError(message)
            | Self::MailNotConfigured(message)
            | Self::MailDeliveryFailed(message)
            | Self::InternalError(message) => message,
            Self::DatabaseOperationClassified { message, .. }
            | Self::DatabaseCommitOutcomeUnknown { message, .. }
            | Self::TaskInterrupted { message, .. } => message,
        }
    }

    /// The message a response body carries: a database failure's message may
    /// hold driver detail, so it stays in the server log and the body gets a
    /// fixed text; every other error's message is its own.
    pub fn public_message(&self) -> &str {
        match self {
            Self::DatabaseConnection(_)
            | Self::DatabaseOperation(_)
            | Self::DatabaseOperationClassified { .. }
            | Self::DatabaseCommitOutcomeUnknown { .. } => DATABASE_FAILURE_PUBLIC_MESSAGE,
            _ => self.message(),
        }
    }

    /// Returns the HTTP status the error maps to when converted into a
    /// response.
    pub fn status_code(&self) -> StatusCode {
        match self {
            Self::Public { status, .. } => *status,
            Self::ValidationError(_) => StatusCode::BAD_REQUEST,
            Self::AuthInvalidCredentials(_)
            | Self::AuthTokenInvalid(_)
            | Self::AuthTokenExpired(_) => StatusCode::UNAUTHORIZED,
            Self::AuthForbidden(_) => StatusCode::FORBIDDEN,
            Self::RecordNotFound(_) => StatusCode::NOT_FOUND,
            Self::ExternalAuthError(_) => StatusCode::BAD_REQUEST,
            Self::MailNotConfigured(_) | Self::MailDeliveryFailed(_) => {
                StatusCode::SERVICE_UNAVAILABLE
            }
            Self::DatabaseConnection(_)
            | Self::DatabaseOperation(_)
            | Self::DatabaseOperationClassified { .. }
            | Self::DatabaseCommitOutcomeUnknown { .. }
            | Self::ConfigError(_)
            | Self::TaskInterrupted { .. }
            | Self::InternalError(_) => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }
}

impl std::fmt::Display for AsterError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}", self.message())
    }
}

impl std::error::Error for AsterError {}

impl ResponseError for AsterError {
    fn status_code(&self) -> StatusCode {
        self.status_code()
    }

    fn error_response(&self) -> HttpResponse {
        let status = self.status_code();
        if status.is_server_error() {
            tracing::error!(
                error = %self,
                internal_code = self.code(),
                api_code = %self.api_error_code(),
                "request failed"
            );
        } else {
            tracing::warn!(
                error = %self,
                internal_code = self.code(),
                api_code = %self.api_error_code(),
                "request failed"
            );
        }
        HttpResponse::build(status).json(ApiResponse::<()>::error_body(
            self.api_error_code(),
            self.public_message(),
            self.retryable(),
        ))
    }
}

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
/// client to retry, a new address taken meanwhile is the address-exists answer, a link to mail
/// without a public origin is the "public site URL required" answer, and everything else (a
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
            FlowError::NoPublicOrigin => Self::validation_error_code(
                crate::api::error_code::AsterErrorCode::ConfigPublicSiteUrlRequired,
                "public_site_url must be configured before a link can be mailed",
            ),
            FlowError::PasswordWork(PasswordWorkError::Busy) => {
                Self::runtime_unavailable_retryable(value.to_string())
            }
            FlowError::AddressTakenMeanwhile => Self::validation_error_code(
                crate::api::error_code::AsterErrorCode::AuthEmailExists,
                "email already in use",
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
        Self::validation_error(value.to_string())
    }
}

impl From<aster_forge_utils::UtilsError> for AsterError {
    fn from(value: aster_forge_utils::UtilsError) -> Self {
        Self::internal_error(value.to_string())
    }
}

/// Configuration errors by variant: a refused value is the caller's mistake, an
/// unknown key a missing record, a store or notification failure internal.
/// `Display` never contains the refused value. A cross-field refusal carries the product's rule
/// (which names settings, never values), so the message says what to change.
impl From<aster_forge_config::ConfigCoreError> for AsterError {
    fn from(value: aster_forge_config::ConfigCoreError) -> Self {
        use aster_forge_config::ConfigCoreError as E;
        match &value {
            E::RejectedValue { source, .. } => Self::validation_error(format!("{value}: {source}")),
            E::InvalidValue { .. }
            | E::InvalidStorageValue { .. }
            | E::InvalidTypedValue { .. }
            | E::SealedSetting { .. }
            | E::RegisteredKeyAsCustom { .. }
            | E::Json(_) => Self::validation_error(value.to_string()),
            E::UnknownKey { key } => Self::record_not_found(format!("config key '{key}'")),
            // A section's own error says what is wrong (the deployment issues, a database
            // setting): it is the operator's fix, so it follows the section name.
            E::InvalidSection { source, .. } => Self::config_error(format!("{value}: {source}")),
            E::InvalidSetting { .. } | E::Load(_) => Self::config_error(value.to_string()),
            E::InvalidDefinition { .. } | E::Store(_) | E::Notification(_) | E::ReloadTopic(_) => {
                Self::internal_error(value.to_string())
            }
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
            E::KeyNotFound { key } => Self::record_not_found(format!("config key '{key}'")),
            E::SystemKeyDeletionForbidden { .. } => {
                Self::auth_forbidden("cannot delete system configuration")
            }
            E::RegisteredKeyAsCustom { .. }
            | E::SensitivityOnSystemKey { .. }
            | E::SensitivityRemoval { .. } => Self::validation_error(value.to_string()),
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
            E::InvalidEntry { .. } | E::IdempotencyConflict | E::Clock(_) | E::AfterInsert(_) => {
                Self::internal_error(value.to_string())
            }
        }
    }
}

/// Audit queries: a cursor from another order is the caller's mistake.
impl From<aster_forge_audit::AuditLogQueryError> for AsterError {
    fn from(value: aster_forge_audit::AuditLogQueryError) -> Self {
        use aster_forge_audit::AuditLogQueryError as E;
        match value {
            E::Database(error) => Self::from(error),
            E::CursorOrderMismatch { .. } => Self::validation_error(value.to_string()),
        }
    }
}

impl From<aster_forge_tasks::TaskCoreError> for AsterError {
    fn from(value: aster_forge_tasks::TaskCoreError) -> Self {
        let interruption = match &value {
            aster_forge_tasks::TaskCoreError::LeaseLost { .. } => TaskInterruption::LeaseLost,
            aster_forge_tasks::TaskCoreError::LeaseRenewalTimedOut { .. } => {
                TaskInterruption::LeaseRenewalTimedOut
            }
            aster_forge_tasks::TaskCoreError::CancellationRequested { .. } => {
                TaskInterruption::CancellationRequested
            }
            aster_forge_tasks::TaskCoreError::WorkerShutdownRequested { .. } => {
                TaskInterruption::WorkerShutdownRequested
            }
            aster_forge_tasks::TaskCoreError::Codec { .. }
            | aster_forge_tasks::TaskCoreError::KindMismatch { .. }
            | aster_forge_tasks::TaskCoreError::ProcessingTokenOverflow { .. }
            | aster_forge_tasks::TaskCoreError::ClaimOverCapacity { .. }
            | aster_forge_tasks::TaskCoreError::InvalidClaim { .. }
            | aster_forge_tasks::TaskCoreError::UnknownStep { .. }
            | aster_forge_tasks::TaskCoreError::HeartbeatTooSlow { .. }
            | aster_forge_tasks::TaskCoreError::ShutdownBudgetTooLong { .. }
            | aster_forge_tasks::TaskCoreError::Io { .. } => {
                return Self::internal_error(value.to_string());
            }
        };
        Self::TaskInterrupted {
            interruption,
            message: value.to_string(),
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
            E::InvalidInput { .. } => Self::validation_error(message),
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
            _ => Self::auth_token_invalid(value.to_string()),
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

/// Builds a public 400 validation error carrying a specific AsterErrorCode.
pub fn validation_error_with_code(code: AsterErrorCode, message: impl Into<String>) -> AsterError {
    AsterError::validation_error_code(code, message)
}

/// Builds a public 403 forbidden error carrying a specific AsterErrorCode.
pub fn auth_forbidden_with_code(code: AsterErrorCode, message: impl Into<String>) -> AsterError {
    AsterError::auth_forbidden_code(code, message)
}

#[cfg(test)]
mod tests;
