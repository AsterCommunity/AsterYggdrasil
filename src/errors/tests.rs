#![expect(
    clippy::indexing_slicing,
    reason = "Test-only code: assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]

use super::{AsterError, MapAsterErr, display_error};
use crate::api::error_code::AsterErrorCode;
use actix_web::ResponseError;
use actix_web::body::to_bytes;
use actix_web::http::StatusCode;

#[test]
fn error_variants_map_to_public_codes_statuses_and_retryability() {
    let cases = [
        (
            AsterError::database_connection("db connect"),
            "E001",
            AsterErrorCode::DatabaseError,
            StatusCode::INTERNAL_SERVER_ERROR,
            Some(true),
        ),
        (
            AsterError::database_operation("db op"),
            "E002",
            AsterErrorCode::DatabaseError,
            StatusCode::INTERNAL_SERVER_ERROR,
            Some(false),
        ),
        (
            AsterError::config_error("config"),
            "E003",
            AsterErrorCode::ConfigError,
            StatusCode::INTERNAL_SERVER_ERROR,
            None,
        ),
        (
            AsterError::internal_error("internal"),
            "E004",
            AsterErrorCode::InternalServerError,
            StatusCode::INTERNAL_SERVER_ERROR,
            None,
        ),
        (
            AsterError::validation_error("bad"),
            "E005",
            AsterErrorCode::BadRequest,
            StatusCode::BAD_REQUEST,
            None,
        ),
        (
            AsterError::record_not_found("missing"),
            "E006",
            AsterErrorCode::NotFound,
            StatusCode::NOT_FOUND,
            None,
        ),
        (
            AsterError::auth_invalid_credentials("invalid credentials"),
            "E010",
            AsterErrorCode::AuthCredentialsFailed,
            StatusCode::UNAUTHORIZED,
            None,
        ),
        (
            AsterError::auth_token_expired("expired"),
            "E011",
            AsterErrorCode::AuthTokenExpired,
            StatusCode::UNAUTHORIZED,
            None,
        ),
        (
            AsterError::auth_token_invalid("invalid"),
            "E012",
            AsterErrorCode::AuthTokenInvalid,
            StatusCode::UNAUTHORIZED,
            None,
        ),
        (
            AsterError::auth_forbidden("forbidden"),
            "E013",
            AsterErrorCode::Forbidden,
            StatusCode::FORBIDDEN,
            None,
        ),
        (
            AsterError::external_auth_error("external"),
            "E020",
            AsterErrorCode::ExternalAuthError,
            StatusCode::BAD_REQUEST,
            None,
        ),
    ];

    for (error, internal_code, public_code, status, retryable) in cases {
        assert_eq!(error.code(), internal_code);
        assert_eq!(error.api_error_code(), public_code);
        assert_eq!(error.status_code(), status);
        assert_eq!(ResponseError::status_code(&error), status);
        assert_eq!(error.retryable(), retryable);
        assert_eq!(error.to_string(), error.message());
    }
}

/// Forge's classification decides the variant and whether a retry is
/// safe: a transient lock conflict is, a constraint or an unclassified
/// failure is not.
#[test]
fn database_errors_follow_forge_classification() {
    let deadlock = AsterError::from(aster_forge_db::DbError::Inferred {
        kind: aster_forge_db::DatabaseErrorKind::Deadlock,
        what: "deadlock",
    });
    assert_eq!(
        deadlock.database_error_kind(),
        Some(aster_forge_db::DatabaseErrorKind::Deadlock)
    );
    assert!(!deadlock.database_commit_outcome_is_unknown());
    assert_eq!(deadlock.retryable(), Some(true));

    let taken = AsterError::from(aster_forge_db::DbError::Inferred {
        kind: aster_forge_db::DatabaseErrorKind::UniqueConstraint,
        what: "key taken",
    });
    assert_eq!(taken.retryable(), Some(false));

    let not_inserted = AsterError::from(sea_orm::DbErr::RecordNotInserted);
    assert_eq!(not_inserted.code(), "E002");
    assert_eq!(not_inserted.retryable(), Some(false));
}

/// A config value over the store's cap is the caller's mistake: a 400 with its own stable code.
#[test]
fn an_oversized_config_value_is_a_validation_error() {
    let error = AsterError::from(
        aster_forge_config::system::SystemConfigStoreError::ValueTooLarge {
            key: "branding_title".to_string(),
            max_bytes: 65_535,
        },
    );
    assert_eq!(error.api_error_code(), AsterErrorCode::ConfigValueTooLarge);
    assert_eq!(error.status_code(), StatusCode::BAD_REQUEST);
}

/// The client-facing split: server failures whose message may hold internal
/// detail (a driver message, the offending value, a cause chain) answer with
/// their class's fixed text; the mail failures keep their redacted transport
/// display; the background task keeps its fixed text; a client error keeps
/// its own client-facing message.
#[actix_web::test]
async fn client_messages_follow_the_response_log_levels() {
    const CAUSE: &str = "connection refused after 3 retries to db.internal:5432";
    const SAFE_MAIL: &str = "delivery to the configured server failed";
    let cases: [(AsterError, StatusCode, &str); 7] = [
        (
            AsterError::internal_error(CAUSE),
            StatusCode::INTERNAL_SERVER_ERROR,
            super::INTERNAL_ERROR_PUBLIC_MESSAGE,
        ),
        (
            AsterError::config_error(CAUSE),
            StatusCode::INTERNAL_SERVER_ERROR,
            super::CONFIGURATION_ERROR_PUBLIC_MESSAGE,
        ),
        (
            AsterError::database_connection(CAUSE),
            StatusCode::INTERNAL_SERVER_ERROR,
            super::DATABASE_FAILURE_PUBLIC_MESSAGE,
        ),
        // The transport display is redacted (no server reply text), so the
        // mail failures carry their own message.
        (
            AsterError::mail_delivery_failed(SAFE_MAIL),
            StatusCode::SERVICE_UNAVAILABLE,
            SAFE_MAIL,
        ),
        (
            AsterError::mail_not_configured(SAFE_MAIL),
            StatusCode::SERVICE_UNAVAILABLE,
            SAFE_MAIL,
        ),
        (
            AsterError::TaskInterrupted(aster_forge_tasks::TaskStop::LeaseLost),
            StatusCode::INTERNAL_SERVER_ERROR,
            "the background task was told to stop",
        ),
        // Control: a client error keeps its client-facing message.
        (
            AsterError::validation_error(CAUSE),
            StatusCode::BAD_REQUEST,
            CAUSE,
        ),
    ];
    for (error, status, message) in cases {
        let code = error.api_error_code();
        assert_eq!(error.status_code(), status);
        assert_eq!(error.client_message(), message);
        let response = error.error_response();
        assert_eq!(response.status(), status);
        let body = to_bytes(response.into_body()).await.unwrap();
        let text = String::from_utf8(body.to_vec()).unwrap();
        assert!(!text.contains(CAUSE) || message == CAUSE, "{text}");
        let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(value["code"], code.as_str());
        assert_eq!(value["msg"], message);
    }
}

/// No database failure puts its message (driver text, SQL fragments) into
/// a response body; the body carries the fixed text and the code.
#[actix_web::test]
async fn database_failures_never_reach_the_response_body() {
    const DETAIL: &str = "SELECT password_hash FROM users WHERE id = 7";
    for error in [
        AsterError::from(sea_orm::DbErr::Custom(DETAIL.into())),
        AsterError::from(sea_orm::DbErr::Exec(sea_orm::RuntimeErr::Internal(
            DETAIL.into(),
        ))),
        AsterError::database_connection(DETAIL),
        AsterError::database_operation(DETAIL),
        AsterError::database_operation_classified(
            DETAIL,
            aster_forge_db::DatabaseErrorKind::UniqueConstraint,
        ),
        AsterError::database_commit_outcome_unknown(DETAIL, None),
    ] {
        let code = error.api_error_code();
        let response = error.error_response();
        let body = to_bytes(response.into_body()).await.unwrap();
        let text = String::from_utf8(body.to_vec()).unwrap();
        assert!(!text.contains("password_hash"), "{text}");
        let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(value["code"], code.as_str());
        assert_eq!(value["msg"], super::DATABASE_FAILURE_PUBLIC_MESSAGE);
    }
}

#[actix_web::test]
async fn error_response_exposes_public_code_without_internal_code() {
    let response = AsterError::auth_invalid_credentials("invalid credentials").error_response();

    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    let body = to_bytes(response.into_body()).await.unwrap();
    let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(
        value["code"],
        AsterErrorCode::AuthCredentialsFailed.as_str()
    );
    assert!(value.get("internal_code").is_none());
    // auth_invalid_credentials carries no retryability metadata, so the
    // Forge envelope omits the error object entirely.
    assert!(value["error"].is_null());
}

#[test]
fn jsonwebtoken_errors_map_expired_signature_to_expired_token() {
    let decoding_key = jsonwebtoken::DecodingKey::from_secret(b"secret").unwrap();
    let token_error = jsonwebtoken::decode::<serde_json::Value>(
        "not-a-jwt",
        &decoding_key,
        &jsonwebtoken::Validation::default(),
    )
    .unwrap_err();
    let error = AsterError::from(token_error);

    assert_eq!(error.api_error_code(), AsterErrorCode::AuthTokenInvalid);
    assert_eq!(error.status_code(), StatusCode::UNAUTHORIZED);
}

#[test]
fn map_aster_err_helpers_preserve_record_not_found_special_case() {
    let db_error: std::result::Result<(), sea_orm::DbErr> =
        Err(sea_orm::DbErr::RecordNotFound("row missing".to_string()));
    let mapped = db_error
        .map_aster_err_ctx("load user", AsterError::database_operation)
        .unwrap_err();

    assert_eq!(mapped.api_error_code(), AsterErrorCode::NotFound);
    assert_eq!(mapped.message(), "load user: row missing");

    let display_error_result: std::result::Result<(), &str> = Err("plain error");
    let mapped = display_error_result
        .map_aster_err(AsterError::config_error)
        .unwrap_err();
    assert_eq!(mapped.api_error_code(), AsterErrorCode::ConfigError);
    assert_eq!(mapped.message(), "plain error");

    let fixed_error_result: std::result::Result<(), &str> = Err("ignored");
    let mapped = fixed_error_result
        .map_aster_err_with(|| AsterError::internal_error("fixed"))
        .unwrap_err();
    assert_eq!(mapped.api_error_code(), AsterErrorCode::InternalServerError);
    assert_eq!(mapped.message(), "fixed");
}

#[test]
fn display_error_uses_display_representation() {
    assert_eq!(display_error("plain"), "plain");
    assert_eq!(display_error(42), "42");
}

#[test]
fn an_oversized_reload_notification_is_not_a_request_validation_error() {
    let error = AsterError::from(aster_forge_config::ConfigCoreError::ReloadMessageTooLarge {
        max_bytes: aster_forge_config::system::MAX_RELOAD_MESSAGE_BYTES,
    });
    assert_eq!(error.api_error_code(), AsterErrorCode::InternalServerError);
    assert_eq!(error.status_code(), StatusCode::INTERNAL_SERVER_ERROR);
}

/// A value that does not parse into its setting's type answers with the type's rule after the
/// key: the parse error states the rule and never the value.
#[test]
fn a_setting_type_error_carries_its_rule() {
    #[derive(Debug, thiserror::Error)]
    #[error("the domain needs a dot")]
    struct Rule;

    let error = AsterError::from(aster_forge_config::ConfigCoreError::InvalidTypedValue {
        key: "mail_from_address".to_string(),
        source: Box::new(Rule),
    });
    assert_eq!(
        error.to_string(),
        "config mail_from_address is not a valid value of its setting type: the domain needs a dot"
    );
    assert_eq!(
        error.api_error_code(),
        AsterErrorCode::ConfigValidationFailed
    );
    assert_eq!(error.status_code(), StatusCode::BAD_REQUEST);
}
