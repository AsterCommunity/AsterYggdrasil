//! Audit log runtime settings: the master switch and the recorded actions, precompiled into a
//! bitmask the audit hot path checks.

use std::fmt;
use std::str::FromStr;

use aster_forge_config::ConfigValueProblem;
use aster_forge_config::system::{
    ConfigReadError, ConfigValueType, SettingValue, SyncConfigSnapshot,
    parse_string_enum_set_selection,
};
use aster_forge_tasks::RetentionDays;
use aster_forge_utils::setting::Switch;
use aster_yggdrasil_model::types::audit::AuditAction;

use crate::config::definitions::{CONFIG_CATEGORY_AUDIT_LOG, Product};

aster_forge_config::define_config_group! {
    /// The audit log settings.
    pub group Audit: ConfigGroup<Product>;
    /// Enable audit log recording.
    pub const AUDIT_LOG_ENABLED: Switch = ("audit_log_enabled", || Switch::from(true))
        .i18n("settings_item_audit_log_enabled_label", "settings_item_audit_log_enabled_desc")
        .in_category(CONFIG_CATEGORY_AUDIT_LOG)
        .described("Enable audit log recording");
    /// Audit log retention in days; 0 keeps the records forever. Forge's audit upkeep reads it on
    /// every run.
    pub const AUDIT_LOG_RETENTION_DAYS: RetentionDays = ("audit_log_retention_days", RetentionDays::new::<180>)
        .i18n("settings_item_audit_log_retention_days_label", "settings_item_audit_log_retention_days_desc")
        .in_category(CONFIG_CATEGORY_AUDIT_LOG)
        .described("Audit log retention in days; 0 keeps the records forever");
    /// Audit action allowlist stored as a JSON string array.
    pub const AUDIT_LOG_RECORDED_ACTIONS: RecordedAuditActions = ("audit_log_recorded_actions", RecordedAuditActions::all)
        .i18n("settings_item_audit_log_recorded_actions_label", "settings_item_audit_log_recorded_actions_desc")
        .in_category(CONFIG_CATEGORY_AUDIT_LOG)
        .described("Audit action allowlist stored as a JSON string array");
}

/// Number of `u64` words needed to hold one bitmask bit per [`AuditAction`]
/// variant (`AuditAction::ALL.len()` divided by `u64::BITS`, rounded up).
pub const AUDIT_ACTION_MASK_WORDS: usize = AuditAction::ALL.len().div_ceil(u64::BITS as usize);

/// The audit actions to record: a JSON array of action names, stored in [`AuditAction::ALL`]
/// order; an unknown or repeated name is refused. A stored list misses the actions a later
/// release adds, and those are not recorded until an admin adds them: an explicit list is
/// executed as it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordedAuditActions(Vec<AuditAction>);

impl RecordedAuditActions {
    /// Every action, the default.
    #[must_use]
    pub fn all() -> Self {
        Self(AuditAction::ALL.to_vec())
    }

    /// The actions, in [`AuditAction::ALL`] order.
    #[must_use]
    pub fn as_slice(&self) -> &[AuditAction] {
        &self.0
    }
}

impl FromStr for RecordedAuditActions {
    type Err = ConfigValueProblem;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        parse_string_enum_set_selection(value, "audit action", AuditAction::ALL, |name| {
            AuditAction::from_str(name).ok()
        })
        .map(Self)
    }
}

impl fmt::Display for RecordedAuditActions {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let names: Vec<&str> = self.0.iter().map(|action| action.as_str()).collect();
        let json = serde_json::to_string(&names).map_err(|_| fmt::Error)?;
        formatter.write_str(&json)
    }
}

impl SettingValue for RecordedAuditActions {
    const VALUE_TYPE: ConfigValueType = ConfigValueType::StringEnumSet;
}

/// Runtime view of the audit log settings: a master switch plus a precompiled
/// per-action bitmask derived from `audit_log_recorded_actions`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditLogRuntimeSettings {
    enabled: bool,
    action_mask: [u64; AUDIT_ACTION_MASK_WORDS],
}

impl AuditLogRuntimeSettings {
    /// The settings the stored values give.
    ///
    /// # Errors
    /// Returns the [`ConfigReadError`] of a stored value that does not parse.
    pub fn build(values: &SyncConfigSnapshot<Product>) -> Result<Self, ConfigReadError> {
        let actions = AUDIT_LOG_RECORDED_ACTIONS.read(values)?;
        Ok(Self {
            enabled: AUDIT_LOG_ENABLED.read(values)?.get(),
            action_mask: actions.as_slice().iter().fold(
                [0; AUDIT_ACTION_MASK_WORDS],
                |mut mask, action| {
                    let (word, bit) = mask_position(*action);
                    if let Some(word) = mask.get_mut(word) {
                        *word |= bit;
                    }
                    mask
                },
            ),
        })
    }

    /// Returns whether an audit entry for `action` should be recorded, i.e.
    /// logging is enabled and the action passes the configured action mask.
    pub fn should_record(&self, action: AuditAction) -> bool {
        let (word, bit) = mask_position(action);
        self.enabled
            && self
                .action_mask
                .get(word)
                .is_some_and(|word| word & bit != 0)
    }
}

/// The mask word of `action` and its bit in that word.
fn mask_position(action: AuditAction) -> (usize, u64) {
    #[expect(
        clippy::expect_used,
        reason = "an AuditAction is one of AuditAction::ALL's values by construction, so \
                  the position lookup cannot miss; a miss would be a bug in ALL itself"
    )]
    let index = AuditAction::ALL
        .iter()
        .position(|candidate| *candidate == action)
        .expect("audit action should be present in AuditAction::ALL");
    let bits = u64::BITS as usize;
    #[expect(
        clippy::arithmetic_side_effects,
        reason = "index < AuditAction::ALL.len() (well below u64::BITS), so the division, modulo and masked shift cannot trap."
    )]
    (index / bits, 1_u64 << (index % bits))
}

#[cfg(test)]
mod tests;
