use crate::errors::AsterError;

pub use aster_yggdrasil_protocol::{YggdrasilError, YggdrasilErrorKind};

impl From<AsterError> for YggdrasilError {
    fn from(value: AsterError) -> Self {
        // The full detail goes to the server log here; launchers only ever see
        // the protocol's stable internal-error name and text, never an
        // internal message (driver, configuration, or validation text).
        tracing::warn!(error = %value, "yggdrasil service failed");
        Self::new(YggdrasilErrorKind::Internal)
    }
}

#[cfg(test)]
mod tests {
    use super::YggdrasilError;
    use crate::errors::AsterError;

    #[test]
    fn internal_errors_are_redacted_from_protocol_messages() {
        for error in [
            AsterError::database_operation("driver query details"),
            AsterError::database_operation_classified(
                "deadlock details",
                aster_forge_db::DatabaseErrorKind::Deadlock,
            ),
            AsterError::database_commit_outcome_unknown(
                "commit transport details",
                Some(aster_forge_db::DatabaseErrorKind::LockTimeout),
            ),
            AsterError::config_error("smtp password seal does not open"),
            AsterError::validation_error("profile name must be 1-16 characters"),
            AsterError::internal_error("key pair generation failed"),
            AsterError::auth_token_invalid("session revoked"),
        ] {
            let protocol_error = YggdrasilError::from(error);
            assert_eq!(
                protocol_error.protocol_error_name(),
                "InternalServerError",
                "the wire error name stays the protocol's stable internal error"
            );
            assert_eq!(
                protocol_error.protocol_message(),
                "Internal server error.",
                "no internal detail reaches the launcher"
            );
        }
    }
}
