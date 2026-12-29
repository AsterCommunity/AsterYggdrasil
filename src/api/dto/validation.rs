use std::borrow::Cow;

use crate::api::error_code::AsterErrorCode;
use crate::errors::{AsterError, Result};
use validator::{Validate, ValidationError, ValidationErrors, ValidationErrorsKind};

pub(crate) fn validate_request<T: Validate>(value: &T) -> Result<()> {
    value.validate().map_err(validation_errors_to_aster)
}

/// Builds a validator error carrying a stable API error code in its `code`
/// field; [`validate_request`] reads it back into the response code.
pub(crate) fn coded_validation_error(
    code: AsterErrorCode,
    message: impl Into<String>,
) -> ValidationError {
    let mut error = ValidationError::new(code.as_str());
    error.message = Some(Cow::Owned(message.into()));
    error
}

pub(crate) fn validate_auth_username(value: &str) -> std::result::Result<(), ValidationError> {
    crate::services::auth::local::validate_username(value).map_err(aster_to_validation_error)
}

pub(crate) fn validate_optional_auth_username(
    value: &str,
) -> std::result::Result<(), ValidationError> {
    validate_auth_username(value)
}

pub(crate) fn validate_auth_email(value: &str) -> std::result::Result<(), ValidationError> {
    crate::services::auth::local::validate_email(value).map_err(aster_to_validation_error)
}

// The protocol crate owns the profile-name rule and its message; these
// wrappers carry the stable `minecraft_profile.name_invalid` code into the
// validator error so `validate_request` answers it directly.
pub(crate) fn validate_minecraft_profile_name(
    value: &str,
) -> std::result::Result<(), ValidationError> {
    if aster_yggdrasil_protocol::minecraft_profile_name_is_valid(value) {
        return Ok(());
    }
    Err(coded_validation_error(
        AsterErrorCode::MinecraftProfileNameInvalid,
        aster_yggdrasil_protocol::MINECRAFT_PROFILE_NAME_INVALID_MESSAGE,
    ))
}

pub(crate) fn validate_optional_minecraft_profile_name(
    value: &str,
) -> std::result::Result<(), ValidationError> {
    validate_minecraft_profile_name(value)
}

fn aster_to_validation_error(error: AsterError) -> ValidationError {
    let mut validation_error = ValidationError::new(error.api_error_code().as_str());
    validation_error.message = Some(Cow::Owned(error.message().to_string()));
    validation_error
}

fn validation_errors_to_aster(errors: ValidationErrors) -> AsterError {
    let mut messages = Vec::new();
    let mut codes = Vec::new();
    collect_validation_errors(&errors, None, &mut messages, &mut codes);
    messages.sort();
    let message = messages.join(", ");
    let distinct =
        codes
            .iter()
            .copied()
            .fold(Vec::new(), |mut unique: Vec<AsterErrorCode>, code| {
                if !unique.contains(&code) {
                    unique.push(code);
                }
                unique
            });
    match distinct.as_slice() {
        [code] => AsterError::validation_error_code(*code, message),
        _ => AsterError::validation_error(message),
    }
}

fn collect_validation_errors(
    errors: &ValidationErrors,
    prefix: Option<&str>,
    messages: &mut Vec<String>,
    codes: &mut Vec<AsterErrorCode>,
) {
    for (field, kind) in errors.errors() {
        let field_path = if field == "__all__" {
            prefix.map(str::to_string)
        } else {
            Some(match prefix {
                Some(prefix) => format!("{prefix}.{field}"),
                None => field.to_string(),
            })
        };

        match kind {
            ValidationErrorsKind::Field(field_errors) => {
                for error in field_errors {
                    messages.push(validation_error_message(field_path.as_deref(), error));
                    if let Some(code) = AsterErrorCode::parse(error.code.as_ref()) {
                        codes.push(code);
                    }
                }
            }
            ValidationErrorsKind::Struct(child) => {
                collect_validation_errors(child, field_path.as_deref(), messages, codes);
            }
            ValidationErrorsKind::List(children) => {
                for (index, child) in children {
                    let list_path = match &field_path {
                        Some(path) => format!("{path}[{index}]"),
                        None => format!("[{index}]"),
                    };
                    collect_validation_errors(child, Some(&list_path), messages, codes);
                }
            }
        }
    }
}

fn validation_error_message(field: Option<&str>, error: &ValidationError) -> String {
    error
        .message
        .as_ref()
        .map(ToString::to_string)
        .unwrap_or_else(|| match field {
            Some(field) => format!("invalid field '{field}'"),
            None => "invalid request".to_string(),
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use aster_yggdrasil_protocol::validation::message_validation_error;

    #[derive(validator::Validate)]
    struct NonBlankReq {
        #[validate(custom(function = "aster_yggdrasil_protocol::validation::validate_non_blank"))]
        name: String,
    }

    #[derive(validator::Validate)]
    struct CodedReq {
        #[validate(custom(
            function = "aster_yggdrasil_protocol::validation::validate_non_blank",
            code = "validation.field_required"
        ))]
        name: String,
    }

    #[derive(validator::Validate)]
    struct TwoFieldsReq {
        #[validate(custom(
            function = "aster_yggdrasil_protocol::validation::validate_non_blank",
            code = "auth.username_invalid"
        ))]
        username: String,
        #[validate(length(min = 1, code = "auth.email_invalid", message = "email is empty"))]
        email: String,
    }

    #[derive(validator::Validate)]
    struct SizeReq {
        #[validate(range(min = 1, message = "page_size must be positive"))]
        page_size: i64,
    }

    #[derive(validator::Validate)]
    struct ProfileNameReq {
        #[validate(custom(
            function = "crate::api::dto::validation::validate_minecraft_profile_name"
        ))]
        name: String,
    }

    #[test]
    fn profile_name_message_comes_from_the_protocol_rule() {
        let err = validate_request(&ProfileNameReq {
            name: "has space".to_string(),
        })
        .unwrap_err();
        assert_eq!(
            err.message(),
            "profile name must be 3-16 ASCII letters, numbers, or underscores"
        );
        assert_eq!(
            err.api_error_code(),
            AsterErrorCode::MinecraftProfileNameInvalid
        );
    }

    #[test]
    fn coded_rule_answers_with_its_code() {
        let err = validate_request(&CodedReq {
            name: " ".to_string(),
        })
        .unwrap_err();
        assert_eq!(err.message(), "value cannot be empty");
        assert_eq!(
            err.api_error_code(),
            AsterErrorCode::ValidationFieldRequired
        );
    }

    #[test]
    fn mixed_codes_fall_back_to_bad_request() {
        let err = validate_request(&TwoFieldsReq {
            username: " ".to_string(),
            email: String::new(),
        })
        .unwrap_err();
        assert_eq!(err.api_error_code(), AsterErrorCode::BadRequest);
    }

    #[test]
    fn validate_request_uses_custom_messages() {
        let err = validate_request(&NonBlankReq {
            name: " ".to_string(),
        })
        .unwrap_err();
        assert_eq!(err.message(), "value cannot be empty");
        assert_eq!(err.api_error_code(), AsterErrorCode::BadRequest);
    }

    #[test]
    fn validate_request_surfaces_range_messages() {
        let err = validate_request(&SizeReq { page_size: 0 }).unwrap_err();
        assert_eq!(err.message(), "page_size must be positive");
    }

    #[derive(validator::Validate)]
    #[validate(schema(function = "validate_same_values", skip_on_field_errors = false))]
    struct NestedReq {
        #[validate(nested)]
        items: Vec<NonBlankReq>,
    }

    fn validate_same_values(_value: &NestedReq) -> std::result::Result<(), ValidationError> {
        Err(message_validation_error("items must be unique"))
    }

    #[test]
    fn validate_request_collects_nested_and_schema_messages() {
        let err = validate_request(&NestedReq {
            items: vec![NonBlankReq {
                name: String::new(),
            }],
        })
        .unwrap_err();
        assert_eq!(err.message(), "items must be unique, value cannot be empty");
    }
}
