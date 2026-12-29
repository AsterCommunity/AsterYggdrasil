use std::borrow::Cow;

use crate::errors::{AsterError, Result};
use validator::{Validate, ValidationError, ValidationErrors, ValidationErrorsKind};

pub(crate) fn validate_request<T: Validate>(value: &T) -> Result<()> {
    value.validate().map_err(validation_errors_to_aster)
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

// The protocol crate owns both the rule (`minecraft_profile_name_is_valid`)
// and the validator message; these re-exports keep the DTO layer free of a
// second copy of either.
pub(crate) use aster_yggdrasil_protocol::validation::{
    validate_minecraft_profile_name, validate_optional_minecraft_profile_name,
};

/// Validates a Minecraft profile name and reports the typed
/// `minecraft_profile.name_invalid` code so clients can localize the rule
/// instead of receiving the generic validation message.
pub(crate) fn validate_profile_name(name: &str) -> Result<()> {
    if aster_yggdrasil_protocol::minecraft_profile_name_is_valid(name) {
        return Ok(());
    }
    Err(AsterError::validation_error_code(
        crate::api::error_code::AsterErrorCode::MinecraftProfileNameInvalid,
        aster_yggdrasil_protocol::MINECRAFT_PROFILE_NAME_INVALID_MESSAGE,
    ))
}

fn aster_to_validation_error(error: AsterError) -> ValidationError {
    let mut validation_error = ValidationError::new("invalid");
    validation_error.message = Some(Cow::Owned(error.message().to_string()));
    validation_error
}

fn validation_errors_to_aster(errors: ValidationErrors) -> AsterError {
    let mut messages = Vec::new();
    collect_validation_messages(&errors, None, &mut messages);
    messages.sort();
    AsterError::validation_error(messages.join(", "))
}

fn collect_validation_messages(
    errors: &ValidationErrors,
    prefix: Option<&str>,
    messages: &mut Vec<String>,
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
                }
            }
            ValidationErrorsKind::Struct(child) => {
                collect_validation_messages(child, field_path.as_deref(), messages);
            }
            ValidationErrorsKind::List(children) => {
                for (index, child) in children {
                    let list_path = match &field_path {
                        Some(path) => format!("{path}[{index}]"),
                        None => format!("[{index}]"),
                    };
                    collect_validation_messages(child, Some(&list_path), messages);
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
    }

    #[test]
    fn validate_request_uses_custom_messages() {
        let err = validate_request(&NonBlankReq {
            name: " ".to_string(),
        })
        .unwrap_err();
        assert_eq!(err.message(), "value cannot be empty");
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
