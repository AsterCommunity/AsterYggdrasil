//! Unified error type.

use crate::api::error_code::AsterErrorCode;
use crate::api::response::ApiResponse;
use actix_web::http::StatusCode;
use actix_web::{HttpResponse, ResponseError};

mod convert;

pub use convert::{MapAsterErr, display_error};

/// Convenience alias for results that fail with the unified [`AsterError`].
pub type Result<T> = std::result::Result<T, AsterError>;

/// The response text of every database failure; the detail goes to the log.
pub const DATABASE_FAILURE_PUBLIC_MESSAGE: &str = "database operation failed";
/// The response text of a configuration failure; the offending value goes to the log.
pub const CONFIGURATION_ERROR_PUBLIC_MESSAGE: &str = "configuration error";
/// The response text of an internal failure; the underlying cause goes to the log.
pub const INTERNAL_ERROR_PUBLIC_MESSAGE: &str = "internal server error";

/// How a request ending in an error is logged and what its body may carry
/// (the same classification AsterDrive's error layer makes, without its
/// `Skip` level — no Yggdrasil variant is a fully expected, unlogged
/// failure yet).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ResponseLogLevel {
    /// An expected failure whose message is safe for the body: `warn!` in the
    /// log, the error's own message in the body.
    Warn,
    /// A server failure whose message may hold internal diagnostic detail:
    /// `error!` in the log (the detail stays there), the class's fixed text
    /// in the body.
    Error,
}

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
    /// A task handler was told to stop (lease lost, shutdown, cancellation); internal code E040,
    /// mapped to a 500 response with `InternalServerError`. Forge's consumer decides what the
    /// stop means from its own lease guard, whatever the handler returns.
    TaskInterrupted(aster_forge_tasks::TaskStop),
    /// Unclassified internal failure; internal code E004, mapped to a 500
    /// response with `InternalServerError`.
    InternalError(String),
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

    /// The answer of a request that needs to mail a link while no public site URL is configured:
    /// the request is fine, the server's configuration is not, so a 500 naming the setting
    /// (`config.public_site_url_required`), as before the adoption.
    pub fn public_site_url_required() -> Self {
        Self::internal_error_code(
            AsterErrorCode::ConfigPublicSiteUrlRequired,
            "public_site_url must be configured before a link can be mailed",
        )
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
            Self::Public { .. }
            | Self::DatabaseConnection(_)
            | Self::DatabaseOperation(_)
            | Self::ConfigError(_)
            | Self::ValidationError(_)
            | Self::AuthInvalidCredentials(_)
            | Self::AuthTokenInvalid(_)
            | Self::AuthTokenExpired(_)
            | Self::AuthForbidden(_)
            | Self::RecordNotFound(_)
            | Self::ExternalAuthError(_)
            | Self::MailNotConfigured(_)
            | Self::MailDeliveryFailed(_)
            | Self::TaskInterrupted(_)
            | Self::InternalError(_) => None,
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
            Self::TaskInterrupted(_) => "E040",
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
            Self::TaskInterrupted(_) | Self::InternalError(_) => {
                AsterErrorCode::InternalServerError
            }
        }
    }

    /// Returns the explicit API error code for `Public` errors, or `None`
    /// when the variant's code is derived from its fixed classification.
    pub fn api_error_code_override(&self) -> Option<AsterErrorCode> {
        match self {
            Self::Public { code, .. } => Some(*code),
            Self::DatabaseConnection(_)
            | Self::DatabaseOperation(_)
            | Self::DatabaseOperationClassified { .. }
            | Self::DatabaseCommitOutcomeUnknown { .. }
            | Self::ConfigError(_)
            | Self::ValidationError(_)
            | Self::AuthInvalidCredentials(_)
            | Self::AuthTokenInvalid(_)
            | Self::AuthTokenExpired(_)
            | Self::AuthForbidden(_)
            | Self::RecordNotFound(_)
            | Self::ExternalAuthError(_)
            | Self::MailNotConfigured(_)
            | Self::MailDeliveryFailed(_)
            | Self::TaskInterrupted(_)
            | Self::InternalError(_) => None,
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
            Self::ConfigError(_)
            | Self::ValidationError(_)
            | Self::AuthInvalidCredentials(_)
            | Self::AuthTokenInvalid(_)
            | Self::AuthTokenExpired(_)
            | Self::AuthForbidden(_)
            | Self::RecordNotFound(_)
            | Self::ExternalAuthError(_)
            | Self::TaskInterrupted(_)
            | Self::InternalError(_) => None,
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
            | Self::DatabaseCommitOutcomeUnknown { message, .. } => message,
            Self::TaskInterrupted(_) => "the background task was told to stop",
        }
    }

    /// The message a response body carries, the same split AsterDrive's
    /// error layer makes: server errors (whose message may hold driver text,
    /// the offending value or a cause chain) answer with their class's fixed
    /// text and keep the detail in the server log; every other error — the
    /// client-facing 4xx messages, the mail failures' redacted transport
    /// display, the background task's fixed text — carries its own message.
    pub fn client_message(&self) -> &str {
        match self.response_log_level() {
            ResponseLogLevel::Error => self.error_type(),
            ResponseLogLevel::Warn => self.message(),
        }
    }

    /// The class-level text `client_message` answers with for a server error.
    /// The match is exhaustive so a new variant must state its text here; it
    /// is only called for [`ResponseLogLevel::Error`] variants, where the
    /// others' arms exist to keep that statement true.
    fn error_type(&self) -> &str {
        match self {
            Self::DatabaseConnection(_)
            | Self::DatabaseOperation(_)
            | Self::DatabaseOperationClassified { .. }
            | Self::DatabaseCommitOutcomeUnknown { .. } => DATABASE_FAILURE_PUBLIC_MESSAGE,
            Self::ConfigError(_) => CONFIGURATION_ERROR_PUBLIC_MESSAGE,
            Self::InternalError(_) => INTERNAL_ERROR_PUBLIC_MESSAGE,
            Self::Public { .. }
            | Self::ValidationError(_)
            | Self::AuthInvalidCredentials(_)
            | Self::AuthTokenInvalid(_)
            | Self::AuthTokenExpired(_)
            | Self::AuthForbidden(_)
            | Self::RecordNotFound(_)
            | Self::ExternalAuthError(_)
            | Self::MailNotConfigured(_)
            | Self::MailDeliveryFailed(_)
            | Self::TaskInterrupted(_) => self.message(),
        }
    }

    /// How a request that ends in this error is logged, and whether its
    /// response body may carry the error's own message: server errors log at
    /// `Error` and answer with [`Self::error_type`]; expected, client-facing
    /// failures log at `Warn` and carry their message.
    fn response_log_level(&self) -> ResponseLogLevel {
        match self {
            Self::DatabaseConnection(_)
            | Self::DatabaseOperation(_)
            | Self::DatabaseOperationClassified { .. }
            | Self::DatabaseCommitOutcomeUnknown { .. }
            | Self::ConfigError(_)
            | Self::InternalError(_) => ResponseLogLevel::Error,
            Self::Public { .. }
            | Self::ValidationError(_)
            | Self::AuthInvalidCredentials(_)
            | Self::AuthTokenInvalid(_)
            | Self::AuthTokenExpired(_)
            | Self::AuthForbidden(_)
            | Self::RecordNotFound(_)
            | Self::ExternalAuthError(_)
            // The mail failures' message is the transport's redacted display
            // (`MailDeliveryError` never carries the server's reply text), so
            // it is safe for the body and needs no fixed text.
            | Self::MailNotConfigured(_)
            | Self::MailDeliveryFailed(_)
            | Self::TaskInterrupted(_) => ResponseLogLevel::Warn,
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
            | Self::TaskInterrupted(_)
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
        match self.response_log_level() {
            ResponseLogLevel::Error => tracing::error!(
                error = %self,
                internal_code = self.code(),
                api_code = %self.api_error_code(),
                "request failed"
            ),
            ResponseLogLevel::Warn => tracing::warn!(
                error = %self,
                internal_code = self.code(),
                api_code = %self.api_error_code(),
                "request failed"
            ),
        }
        HttpResponse::build(status).json(ApiResponse::<()>::error_body(
            self.api_error_code(),
            self.client_message(),
            self.retryable(),
        ))
    }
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
