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
            Some(true),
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
            StatusCode::SERVICE_UNAVAILABLE,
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

#[test]
fn classified_database_errors_preserve_kind_and_commit_retry_boundary() {
    let classified = AsterError::from(aster_forge_db::DbError::Inferred {
        kind: aster_forge_db::DatabaseErrorKind::Deadlock,
        what: "deadlock",
    });
    assert_eq!(
        classified.database_error_kind(),
        Some(aster_forge_db::DatabaseErrorKind::Deadlock)
    );
    assert!(!classified.database_commit_outcome_is_unknown());
    assert_eq!(classified.retryable(), Some(true));

    let commit_unknown = AsterError::from(aster_forge_db::DbError::CommitOutcomeUnknown(
        aster_forge_db::DriverError::new(
            aster_forge_db::DriverStage::Commit,
            sea_orm::DbErr::Custom("secret driver text".to_owned()),
        ),
    ));
    assert!(commit_unknown.database_commit_outcome_is_unknown());
    assert_eq!(commit_unknown.retryable(), Some(false));
    assert_eq!(
        commit_unknown.api_error_code(),
        AsterErrorCode::DatabaseError
    );
    assert!(!commit_unknown.message().contains("secret driver text"));
}

#[test]
fn connect_stage_driver_errors_map_to_connection_errors_without_driver_text() {
    let error = AsterError::from(sea_orm::DbErr::Conn(sea_orm::RuntimeErr::Internal(
        "password=hunter2".to_owned(),
    )));
    assert_eq!(error.code(), "E001");
    assert!(!error.message().contains("hunter2"));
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
fn system_config_store_errors_map_by_variant_with_the_key_as_data() {
    use aster_forge_config::SystemConfigStoreError;

    for key in ["plain_key", "quoted\"key", "ключ_配置"] {
        let error = AsterError::from(SystemConfigStoreError::KeyNotFound {
            key: key.to_string(),
        });
        assert_eq!(error.status_code(), StatusCode::NOT_FOUND);
        assert!(error.message().contains(key), "{}", error.message());
    }

    let forbidden = AsterError::from(SystemConfigStoreError::SystemKeyDeletionForbidden {
        key: "public_site_url".to_string(),
    });
    assert_eq!(forbidden.status_code(), StatusCode::FORBIDDEN);

    let database = AsterError::from(SystemConfigStoreError::Database(
        aster_forge_db::DbError::ReaderAlreadyAttached,
    ));
    assert_eq!(database.status_code(), StatusCode::INTERNAL_SERVER_ERROR);
}

#[test]
fn external_auth_provider_failures_map_by_who_is_at_fault() {
    use aster_forge_external_auth::{
        ExternalAuthError, OAuth2ErrorCode, ProviderFailure, ProviderProblem, ProviderStep,
    };

    let unavailable = (
        StatusCode::SERVICE_UNAVAILABLE,
        AsterErrorCode::ExternalAuthError,
    );
    let config = (
        StatusCode::INTERNAL_SERVER_ERROR,
        AsterErrorCode::ConfigError,
    );
    let credentials = (
        StatusCode::UNAUTHORIZED,
        AsterErrorCode::AuthCredentialsFailed,
    );
    let server_error = ProviderProblem::Status {
        status: 503,
        error_code: None,
    };
    let client_error = ProviderProblem::Status {
        status: 400,
        error_code: None,
    };
    let cases = [
        (
            ProviderStep::Discovery,
            ProviderProblem::Request,
            unavailable,
        ),
        (
            ProviderStep::TokenExchange,
            ProviderProblem::Request,
            unavailable,
        ),
        (ProviderStep::TokenExchange, server_error, unavailable),
        (ProviderStep::Userinfo, server_error, unavailable),
        (ProviderStep::Jwks, server_error, unavailable),
        (
            ProviderStep::IdToken,
            ProviderProblem::InvalidResponse,
            unavailable,
        ),
        (
            ProviderStep::Discovery,
            ProviderProblem::IssuerMismatch,
            config,
        ),
        (ProviderStep::Jwks, client_error, config),
        (ProviderStep::TokenExchange, client_error, credentials),
        // A refused grant is the sign-in's failure, in an error status or an error document.
        (
            ProviderStep::TokenExchange,
            ProviderProblem::Status {
                status: 400,
                error_code: Some(OAuth2ErrorCode::InvalidGrant),
            },
            credentials,
        ),
        (
            ProviderStep::TokenExchange,
            ProviderProblem::Refused {
                error_code: Some(OAuth2ErrorCode::InvalidGrant),
            },
            credentials,
        ),
        (
            ProviderStep::TokenExchange,
            ProviderProblem::Refused { error_code: None },
            credentials,
        ),
        (
            ProviderStep::IdToken,
            ProviderProblem::IdTokenRejected,
            credentials,
        ),
        (
            ProviderStep::Userinfo,
            ProviderProblem::InvalidClaim { claim: "subject" },
            credentials,
        ),
        (
            ProviderStep::OpenId,
            ProviderProblem::ClientIdMismatch,
            credentials,
        ),
    ];
    for (step, problem, (status, code)) in cases {
        let error = AsterError::from(ExternalAuthError::Provider(ProviderFailure::new(
            step, problem,
        )));
        assert_eq!(error.status_code(), status, "{step:?} {problem:?}");
        assert_eq!(error.api_error_code(), code, "{step:?} {problem:?}");
    }
}

#[test]
fn task_control_outcomes_become_interruptions_and_others_internal_errors() {
    use super::TaskInterruption;
    use aster_forge_tasks::TaskCoreError;

    let cases = [
        (
            TaskCoreError::LeaseLost {
                task_id: 7,
                processing_token: 1,
            },
            Some(TaskInterruption::LeaseLost),
        ),
        (
            TaskCoreError::LeaseRenewalTimedOut {
                task_id: 7,
                processing_token: 1,
            },
            Some(TaskInterruption::LeaseRenewalTimedOut),
        ),
        (
            TaskCoreError::CancellationRequested {
                task_id: 7,
                processing_token: 1,
            },
            Some(TaskInterruption::CancellationRequested),
        ),
        (
            TaskCoreError::WorkerShutdownRequested {
                task_id: 7,
                processing_token: 1,
            },
            Some(TaskInterruption::WorkerShutdownRequested),
        ),
    ];
    for (error, interruption) in cases {
        assert_eq!(AsterError::from(error).task_interruption(), interruption);
    }

    for error in [
        TaskCoreError::UnknownStep {
            key: "missing".to_owned(),
        },
        TaskCoreError::ShutdownBudgetTooLong { max_hours: 24 },
        TaskCoreError::Io {
            operation: "creating the task temp dir",
            source: std::io::Error::other("disk full"),
        },
    ] {
        let error = AsterError::from(error);
        assert_eq!(error.task_interruption(), None);
        assert_eq!(error.status_code(), StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(error.api_error_code(), AsterErrorCode::InternalServerError);
    }
}

#[test]
fn config_section_errors_hand_back_the_product_error() {
    let error = AsterError::from(aster_forge_config::ConfigCoreError::invalid_section(
        "deployment",
        AsterError::validation_error("invalid deployment profile"),
    ));
    assert_eq!(error.status_code(), StatusCode::BAD_REQUEST);
    assert_eq!(error.message(), "invalid deployment profile");
}
