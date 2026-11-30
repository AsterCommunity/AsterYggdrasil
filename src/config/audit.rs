pub use crate::config::definitions::{AUDIT_LOG_ENABLED_KEY, AUDIT_LOG_RECORDED_ACTIONS_KEY};
use crate::errors::{AsterError, Result};
use aster_forge_config::{normalize_string_enum_set_selection, parse_string_enum_set_selection};
use aster_forge_utils::bool_like::parse_bool_like;
use aster_yggdrasil_model::types::audit::AuditAction;

/// Whether audit logging is on when no runtime value is configured; defaults
/// to true so security-relevant actions are recorded out of the box.
pub const DEFAULT_AUDIT_LOG_ENABLED: bool = true;
// Ceiling division: AuditAction::COUNT is the number of action bits, and
// u64::BITS is each word's capacity, yielding the required u64 word count.
/// Number of `u64` words needed to hold one bitmask bit per [`AuditAction`]
/// variant (`AuditAction::COUNT` divided by `u64::BITS`, rounded up).
pub const AUDIT_ACTION_MASK_WORDS: usize = AuditAction::COUNT.div_ceil(u64::BITS as usize);

/// Runtime view of the audit log settings: a master switch plus a precompiled
/// per-action bitmask derived from `audit_log_recorded_actions`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditLogRuntimeSettings {
    enabled: bool,
    action_mask: [u64; AUDIT_ACTION_MASK_WORDS],
}

impl AuditLogRuntimeSettings {
    // Precompute the scope once so the audit hot path only does a bitmask check.
    /// Builds settings from raw runtime config strings, falling back to
    /// [`DEFAULT_AUDIT_LOG_ENABLED`] and "record everything" for missing or
    /// invalid values so the audit hot path only performs a bitmask check.
    pub fn from_raw_values(enabled_raw: Option<&str>, actions_raw: Option<&str>) -> Self {
        let enabled = enabled_raw
            .and_then(parse_bool_like)
            .unwrap_or(DEFAULT_AUDIT_LOG_ENABLED);
        let action_mask = actions_raw
            .map(parse_action_mask_for_runtime)
            .unwrap_or_else(all_actions_mask);

        Self {
            enabled,
            action_mask,
        }
    }

    /// Returns whether an audit entry for `action` should be recorded, i.e.
    /// logging is enabled and the action passes the configured action mask.
    pub fn should_record(&self, action: AuditAction) -> bool {
        self.enabled && mask_contains(self.action_mask, action)
    }
}

impl Default for AuditLogRuntimeSettings {
    fn default() -> Self {
        Self {
            enabled: DEFAULT_AUDIT_LOG_ENABLED,
            action_mask: all_actions_mask(),
        }
    }
}

/// Serialized JSON value seeded into `audit_log_recorded_actions` on first
/// boot: every known audit action in authoritative [`AuditAction::ALL`] order.
pub fn default_recorded_actions_value() -> String {
    // Keep the stored default in authoritative action order so schema and storage stay stable.
    let values: Vec<&'static str> = AuditAction::ALL
        .iter()
        .map(|action| action.as_str())
        .collect();
    serde_json::to_string(&values).unwrap_or_else(|error| {
        tracing::error!(
            error = %error,
            "failed to serialize default audit_log_recorded_actions config; using full audit action fallback"
        );
        full_recorded_actions_json_fallback()
    })
}

fn full_recorded_actions_json_fallback() -> String {
    let values: Vec<&'static str> = AuditAction::ALL
        .iter()
        .map(|action| action.as_str())
        .collect();
    serde_json::json!(values).to_string()
}

/// Validates and canonicalizes a stored `audit_log_recorded_actions` value,
/// rejecting unknown or duplicate actions and re-emitting the JSON array in
/// authoritative [`AuditAction::ALL`] order.
pub fn normalize_recorded_actions_config_value(value: &str) -> Result<String> {
    let normalized = normalize_string_enum_set_selection(
        value,
        AUDIT_LOG_RECORDED_ACTIONS_KEY,
        "audit action",
        &AuditAction::ALL,
        AuditAction::from_str_name,
        AuditAction::as_str,
    )?;
    serde_json::to_string(&normalized).map_err(|error| {
        AsterError::internal_error(format!(
            "failed to serialize audit_log_recorded_actions config: {error}"
        ))
    })
}

/// Parses a stored `audit_log_recorded_actions` JSON array into audit actions,
/// failing on unknown action names.
pub fn parse_recorded_actions_config_value(value: &str) -> Result<Vec<AuditAction>> {
    parse_string_enum_set_selection(
        value,
        AUDIT_LOG_RECORDED_ACTIONS_KEY,
        "audit action",
        AuditAction::from_str_name,
    )
    .map_err(Into::into)
}

/// Returns whether `key` is an audit setting that can be edited at runtime
/// and therefore needs a cache refresh when it changes.
pub fn is_audit_runtime_key(key: &str) -> bool {
    matches!(key, AUDIT_LOG_ENABLED_KEY | AUDIT_LOG_RECORDED_ACTIONS_KEY)
}

fn parse_action_mask_for_runtime(value: &str) -> [u64; AUDIT_ACTION_MASK_WORDS] {
    match parse_recorded_actions_config_value(value) {
        Ok(actions) => actions
            .into_iter()
            .fold(empty_action_mask(), |mut mask, action| {
                set_mask_bit(&mut mask, action);
                mask
            }),
        Err(error) => {
            // Bad runtime config should never block logging; fall back to recording everything.
            tracing::warn!(
                error = %error,
                "invalid audit_log_recorded_actions runtime config; recording all audit actions"
            );
            all_actions_mask()
        }
    }
}

#[cfg(test)]
mod upgrade_detection_tests {
    use super::*;

    /// An upgrade that adds new `AuditAction` variants leaves a stored list
    /// without them. The stored list is executed exactly (explicit minimal
    /// lists are a supported contract). This check detects the upgrade gap;
    /// it does not imply a runtime warning or silently widen the stored scope.
    #[test]
    fn stored_list_missing_variants_is_detected() {
        let all_count = AuditAction::COUNT;
        let stored = serde_json::to_string(&[AuditAction::ConfigUpdate]).unwrap();
        let parsed = parse_recorded_actions_config_value(&stored).unwrap();
        assert_eq!(parsed, vec![AuditAction::ConfigUpdate]);
        assert!(parsed.len() < all_count, "upgrade scenario applies");
    }
}

fn empty_action_mask() -> [u64; AUDIT_ACTION_MASK_WORDS] {
    [0; AUDIT_ACTION_MASK_WORDS]
}

fn all_actions_mask() -> [u64; AUDIT_ACTION_MASK_WORDS] {
    let mut mask = empty_action_mask();
    for action in AuditAction::ALL {
        set_mask_bit(&mut mask, action);
    }
    mask
}

fn set_mask_bit(mask: &mut [u64; AUDIT_ACTION_MASK_WORDS], action: AuditAction) {
    let index = action.index();
    debug_assert!(index < AuditAction::COUNT);
    let word = index / u64::BITS as usize;
    let bit = index % u64::BITS as usize;
    mask[word] |= 1_u64 << bit;
}

fn mask_contains(mask: [u64; AUDIT_ACTION_MASK_WORDS], action: AuditAction) -> bool {
    let index = action.index();
    debug_assert!(index < AuditAction::COUNT);
    let word = index / u64::BITS as usize;
    let bit = index % u64::BITS as usize;
    (mask[word] & (1_u64 << bit)) != 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audit_action_mask_word_count_matches_action_count() {
        assert_eq!(
            AuditAction::COUNT.div_ceil(u64::BITS as usize),
            AUDIT_ACTION_MASK_WORDS
        );
    }

    #[test]
    fn default_recorded_actions_contains_every_audit_action() {
        let actions = parse_recorded_actions_config_value(&default_recorded_actions_value())
            .expect("default audit action scope should parse");
        assert_eq!(actions, AuditAction::ALL);
    }

    #[test]
    fn full_recorded_actions_json_fallback_matches_serialized_all_actions() {
        let values: Vec<&'static str> = AuditAction::ALL
            .iter()
            .map(|action| action.as_str())
            .collect();
        assert_eq!(
            full_recorded_actions_json_fallback(),
            serde_json::to_string(&values).expect("all audit actions should serialize")
        );
    }

    #[test]
    fn normalize_recorded_actions_rejects_unknown_and_duplicate_values() {
        assert!(normalize_recorded_actions_config_value(r#"["user_login","unknown"]"#).is_err());
        assert!(normalize_recorded_actions_config_value(r#"["user_login","user_login"]"#).is_err());
    }

    #[test]
    fn normalize_recorded_actions_preserves_authoritative_order_and_empty_set() {
        assert_eq!(
            normalize_recorded_actions_config_value(r#"["user_login","config_update"]"#).unwrap(),
            r#"["config_update","user_login"]"#
        );
        assert_eq!(normalize_recorded_actions_config_value("[]").unwrap(), "[]");
    }

    #[test]
    fn runtime_settings_use_precompiled_action_mask() {
        let settings = AuditLogRuntimeSettings::from_raw_values(
            Some("true"),
            Some(r#"["user_login","config_update"]"#),
        );
        assert!(settings.should_record(AuditAction::UserLogin));
        assert!(settings.should_record(AuditAction::ConfigUpdate));
        assert!(!settings.should_record(AuditAction::AdminCleanupTasks));

        let disabled =
            AuditLogRuntimeSettings::from_raw_values(Some("false"), Some(r#"["user_login"]"#));
        assert!(!disabled.should_record(AuditAction::UserLogin));
    }

    #[test]
    fn runtime_settings_preserve_full_scope_missing_mail_actions() {
        let legacy_values: Vec<&'static str> = AuditAction::ALL
            .iter()
            .copied()
            .filter(|action| {
                !matches!(
                    action,
                    AuditAction::MailSend | AuditAction::MailDeliveryFailed
                )
            })
            .map(|action| action.as_str())
            .collect();
        let legacy_raw =
            serde_json::to_string(&legacy_values).expect("legacy values should serialize");

        let settings = AuditLogRuntimeSettings::from_raw_values(Some("true"), Some(&legacy_raw));

        assert!(!settings.should_record(AuditAction::MailSend));
        assert!(!settings.should_record(AuditAction::MailDeliveryFailed));
    }
}
