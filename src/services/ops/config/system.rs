use crate::config::branding::{
    BRANDING_DESCRIPTION, DEFAULT_BRANDING_DESCRIPTION, LEGACY_TEMPLATE_DESCRIPTIONS,
};
use crate::config::definitions::CONFIG_REGISTRY;
use crate::config::yggdrasil::{
    ProfileNamePolicy, YGGDRASIL_PROFILE_NAME_POLICY, YGGDRASIL_SIGNATURE_PRIVATE_KEY,
    YGGDRASIL_SIGNATURE_PUBLIC_KEY,
};
use crate::db::repository::minecraft_profile_repo;
use crate::errors::{AsterError, Result};
use crate::runtime::{
    CaptchaRuntimeState, ConfigSyncRuntimeState, MetricsRuntimeState, RuntimeConfigRuntimeState,
    SharedRuntimeState,
};
use crate::services::ops::audit::{self, AuditContext};
use aster_forge_api::{CursorPage, IdCursor, PageLimit};
use aster_forge_config::system::{ConfigSource, ConfigValueType, ConfigVisibility};
use aster_forge_config::system::{ConfigValue, config_value_audit_string};
use aster_forge_config::system::{
    PresentedSystemConfig, StorageValue, SystemConfigEntry, SystemConfigStore, SystemConfigUpsert,
    ValueRewrite,
};
use aster_yggdrasil_migration::secrets::{SealedSecretSubject, SealedSetting};
use sea_orm::DatabaseConnection;
use serde::Serialize;
#[cfg(all(debug_assertions, feature = "openapi"))]
use utoipa::ToSchema;

/// Capability bound for config mutation paths: besides the shared state they
/// must propagate changes cross-process and record mutation metrics.
pub(crate) trait SystemConfigMutationState:
    SharedRuntimeState + CaptchaRuntimeState + ConfigSyncRuntimeState + MetricsRuntimeState
{
}

impl<T> SystemConfigMutationState for T where
    T: SharedRuntimeState + CaptchaRuntimeState + ConfigSyncRuntimeState + MetricsRuntimeState
{
}

/// One runtime config entry as served to the admin config API, with its
/// stored value and metadata driving editability and display.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
pub struct SystemConfig {
    /// Config row ID.
    pub id: i64,
    /// Stable config key used by readers.
    pub key: String,
    /// Current stored value, typed by `value_type`.
    pub value: ConfigValue,
    /// Value type that governs parsing and validation.
    pub value_type: ConfigValueType,
    /// Whether changes only apply after a process restart.
    pub requires_restart: bool,
    /// Whether the value must be redacted in listings and audit records.
    pub is_sensitive: bool,
    /// For a setting stored sealed with the master key, whether it is set; `null` for every other
    /// setting. The value itself is never returned.
    pub sealed: Option<SealedValueState>,
    /// Where the effective value came from (default, file, database).
    pub source: ConfigSource,
    /// Who may read this entry via the admin API.
    pub visibility: ConfigVisibility,
    /// Config sync namespace the entry belongs to.
    pub namespace: String,
    /// Admin UI grouping category.
    pub category: String,
    /// Human-readable description shown in the admin UI.
    pub description: String,
    /// Last modification time (UTC).
    #[cfg_attr(all(debug_assertions, feature = "openapi"), schema(value_type = String))]
    pub updated_at: chrono::DateTime<chrono::Utc>,
    /// Admin user who last modified the entry, when tracked.
    pub updated_by: Option<i64>,
}

/// Outcome of one runtime config update: the stored entry plus non-fatal
/// warnings the admin should see.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
pub struct SystemConfigUpdateResult {
    /// The entry as stored after the update.
    pub config: SystemConfig,
    /// Non-fatal observations about the update (e.g. restart required).
    pub warnings: Vec<SystemConfigWarning>,
}

/// A non-fatal consequence of a config update, identified by a stable code.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
pub struct SystemConfigWarning {
    /// Stable warning identifier clients can match on.
    pub code: &'static str,
    /// Human-readable explanation of the warning.
    pub message: String,
}

/// Whether a setting stored sealed holds a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum SealedValueState {
    /// An envelope is stored.
    Set,
    /// Nothing is stored.
    NotSet,
}

impl From<SystemConfigEntry> for SystemConfig {
    fn from(entry: SystemConfigEntry) -> Self {
        let sealed = CONFIG_REGISTRY
            .get(&entry.key)
            .filter(|definition| definition.is_sealed())
            .map(|_| {
                if entry.value.is_empty() {
                    SealedValueState::NotSet
                } else {
                    SealedValueState::Set
                }
            });
        Self::presented(
            entry.present(|error| {
                tracing::warn!(
                    error = %error,
                    "invalid stored config value; returning an empty presentation value"
                );
            }),
            sealed,
        )
    }
}

impl SystemConfig {
    fn presented(presented: PresentedSystemConfig, sealed: Option<SealedValueState>) -> Self {
        Self {
            id: presented.id,
            key: presented.key,
            value: presented.value,
            value_type: presented.value_type,
            requires_restart: presented.requires_restart,
            is_sensitive: presented.is_sensitive,
            sealed,
            source: presented.source,
            visibility: presented.visibility,
            namespace: presented.namespace,
            category: presented.category,
            description: presented.description,
            updated_at: presented.updated_at,
            updated_by: presented.updated_by,
        }
    }
}

/// Seeds every registered config key with its default value when missing;
/// runs at startup and in migrations so readers never see absent rows.
pub async fn ensure_defaults(store: &SystemConfigStore) -> Result<()> {
    tracing::debug!("ensuring default system configs");
    let report = store.ensure_defaults().await?;
    tracing::debug!(
        inserted = report.inserted,
        deprecated_deleted = report.deprecated_deleted,
        "ensured default system configs"
    );
    Ok(())
}

/// Rewrites the stored `branding_description` when it still holds one of the service
/// template's placeholder texts: the row gets the current default, so a site that never
/// customized its description shows the product's own wording after its first boot on this
/// release. A customized description never matches, and rewriting an already-rewritten row is
/// a no-op, so the rewrite is idempotent. Runs beside the startup seeding, before the runtime
/// config loads, so the running process reads the repaired value.
///
/// # Errors
///
/// [`AsterError`] when the transaction or the store's rewrite fails.
// TODO(1.0): remove the rewrite; remove when v0.1.0-beta.4 ships (an instance's first boot on
// this release rewrites its placeholder row, and every boot after that declines the rewrite).
pub async fn rewrite_template_branding_description(
    store: &SystemConfigStore,
    db: &DatabaseConnection,
) -> Result<ValueRewrite> {
    aster_forge_db::transaction::with_transaction(db, async |txn| {
        store
            .rewrite_value_in(txn, BRANDING_DESCRIPTION.key(), |value| {
                LEGACY_TEMPLATE_DESCRIPTIONS
                    .contains(&value)
                    .then(|| DEFAULT_BRANDING_DESCRIPTION.as_str().to_owned())
            })
            .await
            .map_err(AsterError::from)
    })
    .await
}

pub(crate) async fn list_cursor(
    state: &impl RuntimeConfigRuntimeState,
    limit: PageLimit,
    after_id: Option<i64>,
) -> Result<CursorPage<SystemConfig, IdCursor>> {
    tracing::debug!(
        limit = limit.get(),
        has_cursor = after_id.is_some(),
        "listing system configs"
    );
    // Forge reads the total and the page in one snapshot and cuts the page size to its ceiling.
    let cursor = after_id.map(|id| IdCursor { id });
    let page = state
        .system_config()
        .list_page(limit, cursor.as_ref())
        .await?;
    let items: Vec<SystemConfig> = page.items.into_iter().map(Into::into).collect();
    tracing::debug!(
        limit = page.limit,
        total = page.total,
        count = items.len(),
        has_next_cursor = page.next_cursor.is_some(),
        "listed system configs"
    );
    Ok(CursorPage::new(
        items,
        page.total,
        page.limit,
        page.next_cursor,
    ))
}

pub(crate) async fn get_by_key(
    state: &impl RuntimeConfigRuntimeState,
    key: &str,
) -> Result<SystemConfig> {
    tracing::debug!(key, "loading system config by key");
    state
        .system_config()
        .find(key)
        .await?
        .map(Into::into)
        .ok_or_else(|| {
            tracing::debug!(key, "system config not found");
            AsterError::record_not_found_code(
                crate::api::error_code::AsterErrorCode::ConfigNotFound,
                format!("config key '{key}'"),
            )
        })
}

#[cfg(test)]
async fn set_with_visibility(
    state: &impl SystemConfigMutationState,
    key: &str,
    value: impl Into<ConfigValue>,
    visibility: Option<ConfigVisibility>,
    updated_by: i64,
) -> Result<SystemConfig> {
    let value = value.into();
    let saved = save_config(state, key, &value, visibility, Some(updated_by)).await?;
    tracing::debug!(
        key,
        value_type = %saved.value_type.as_str(),
        source = ?saved.source,
        visibility = ?saved.visibility,
        "set system config"
    );
    Ok(saved.into())
}

pub(crate) async fn delete(state: &impl SystemConfigMutationState, key: &str) -> Result<()> {
    tracing::debug!(key, "deleting system config");
    let result: Result<()> = async {
        aster_forge_db::transaction::with_transaction(state.writer_db(), async |txn| {
            state.system_config().delete_custom_in(txn, key).await?;
            Ok::<_, AsterError>(())
        })
        .await?;
        state.runtime_config().values().remove(key);
        state
            .config_sync()
            .publish_reload([key.to_string()])
            .await
            .map_err(super::runtime::map_config_core_error)?;
        Ok(())
    }
    .await;
    record_config_mutation_result(state, "delete", result.is_ok());
    result?;
    tracing::debug!(key, "deleted runtime config");
    Ok(())
}

pub(crate) async fn delete_with_audit(
    state: &impl SystemConfigMutationState,
    key: &str,
    audit_ctx: &AuditContext,
) -> Result<()> {
    let config = get_by_key(state, key).await?;
    delete(state, key).await?;
    tracing::debug!(
        key,
        config_id = config.id,
        "deleted system config with audit"
    );
    audit::log(
        state,
        audit_ctx,
        audit::AuditAction::AdminDeleteConfig,
        audit::AuditEntityType::SystemConfig,
        Some(config.id),
        Some(key),
        None,
    )
    .await;
    Ok(())
}

#[cfg(test)]
async fn set_with_audit(
    state: &impl SystemConfigMutationState,
    key: &str,
    value: &ConfigValue,
    updated_by: i64,
    audit_ctx: &AuditContext,
) -> Result<SystemConfig> {
    tracing::debug!(key, "setting system config with audit");
    Ok(
        set_with_audit_and_visibility_result(state, key, value, None, updated_by, audit_ctx)
            .await?
            .config,
    )
}

pub(crate) async fn set_with_audit_and_visibility_result(
    state: &impl SystemConfigMutationState,
    key: &str,
    value: &ConfigValue,
    visibility: Option<ConfigVisibility>,
    updated_by: i64,
    audit_ctx: &AuditContext,
) -> Result<SystemConfigUpdateResult> {
    // The prior visibility feeds the audit record for this write; it is read
    // right before the save.
    let prior_visibility = state
        .system_config()
        .find(key)
        .await?
        .map(|config| config.visibility);
    let saved = save_config(state, key, value, visibility, Some(updated_by)).await?;
    audit_config_update(state, audit_ctx, &saved, prior_visibility).await;
    let warnings = config_warnings_for_key(state.runtime_config(), key);
    Ok(SystemConfigUpdateResult {
        config: saved.into(),
        warnings,
    })
}

async fn save_config(
    state: &impl SystemConfigMutationState,
    key: &str,
    value: &ConfigValue,
    visibility: Option<ConfigVisibility>,
    updated_by: Option<i64>,
) -> Result<SystemConfigEntry> {
    let result: Result<SystemConfigEntry> = async {
        validate_direct_config_update_target(key)?;
        validate_visibility_target(key, visibility)?;
        let storage_value = if let Some(setting) = SealedSetting::from_key(key) {
            let Some(storage_value) = sealed_storage_value(state, setting, value)? else {
                return state.system_config().find(key).await?.ok_or_else(|| {
                    AsterError::record_not_found_code(
                        crate::api::error_code::AsterErrorCode::ConfigNotFound,
                        format!("config key '{key}'"),
                    )
                });
            };
            storage_value
        } else {
            CONFIG_REGISTRY.value_to_storage_for_key(
                state.runtime_config().values().as_ref(),
                key,
                value,
            )?
        };
        // Checked here, not as a registry write check (`validated_with`): startup re-checks every
        // stored value with those, which would refuse to start a site that stored the
        // combination before the rule, with no command line to repair it (`link_switches`).
        crate::config::link_switches::check_admin_write(
            state.runtime_config().values().as_ref(),
            key,
            storage_value.as_str(),
        )?;
        let request = SystemConfigUpsert {
            value: storage_value,
            visibility,
            sensitivity: None,
            updated_by,
        };
        let saved = if key == YGGDRASIL_PROFILE_NAME_POLICY.key() {
            let policy = request
                .value
                .as_str()
                .parse::<ProfileNamePolicy>()
                .map_err(|error| {
                    AsterError::validation_error_code(
                        crate::api::error_code::AsterErrorCode::ConfigValidationFailed,
                        error.to_string(),
                    )
                })?;
            aster_forge_db::transaction::with_transaction(state.writer_db(), async |txn| {
                let saved = state.system_config().upsert_in(txn, request).await?;
                if minecraft_profile_repo::has_name_outside_policy(txn, &policy).await? {
                    return Err(AsterError::validation_error_code(
                        crate::api::error_code::AsterErrorCode::ConfigValidationFailed,
                        "existing profile names do not match the proposed rule; rename them first",
                    ));
                }
                Ok(saved)
            })
            .await?
        } else {
            state.system_config().upsert(request).await?
        };
        state.runtime_config().values().apply(saved.clone());
        state.accounts().refresh_flow_policy(state.runtime_config());
        crate::services::auth::captcha::refresh_policy(state);
        state
            .config_sync()
            .publish_reload([saved.key.clone()])
            .await
            .map_err(super::runtime::map_config_core_error)?;
        Ok(saved)
    }
    .await;
    record_config_mutation_result(state, "upsert", result.is_ok());
    result
}

pub(crate) async fn publish_config_reload(
    state: &(impl ConfigSyncRuntimeState + MetricsRuntimeState),
    keys: impl IntoIterator<Item = impl Into<String>>,
    operation: &'static str,
) -> Result<()> {
    let keys = keys.into_iter().map(Into::into).collect::<Vec<_>>();
    let result = state
        .config_sync()
        .publish_reload(keys.iter().cloned())
        .await
        .map_err(super::runtime::map_config_core_error);
    record_config_mutation_status(
        state,
        operation,
        if result.is_ok() { "ok" } else { "error" },
        u64::try_from(keys.len()).unwrap_or(u64::MAX),
    );
    result
}

fn record_config_mutation_result(
    state: &impl MetricsRuntimeState,
    operation: &'static str,
    ok: bool,
) {
    record_config_mutation_status(state, operation, if ok { "ok" } else { "error" }, 1);
}

fn record_config_mutation_status(
    state: &impl MetricsRuntimeState,
    operation: &'static str,
    status: &'static str,
    changed_keys: u64,
) {
    state
        .metrics()
        .record_config_mutation("api", operation, status, changed_keys);
}

async fn audit_config_update(
    state: &impl SharedRuntimeState,
    audit_ctx: &AuditContext,
    config: &SystemConfigEntry,
    prior_visibility: Option<ConfigVisibility>,
) {
    audit::log_with_details(
        state,
        audit_ctx,
        audit::AuditAction::ConfigUpdate,
        audit::AuditEntityType::SystemConfig,
        Some(config.id),
        Some(&config.key),
        || {
            let audit_value = config_value_audit_string(
                config.value_type,
                config.value.clone(),
                config.sensitivity(),
                |error| {
                    tracing::warn!(
                        error = %error,
                        value_type = %config.value_type,
                        "invalid stored config value; returning an empty audit value"
                    );
                },
            );
            audit::details(audit::ConfigUpdateDetails {
                value: &audit_value,
                visibility: config.visibility,
                prior_visibility,
            })
        },
    )
    .await;
}

fn validate_visibility_target(key: &str, visibility: Option<ConfigVisibility>) -> Result<()> {
    if visibility.is_some() && CONFIG_REGISTRY.contains_key(key) {
        return Err(AsterError::validation_error_code(
            crate::api::error_code::AsterErrorCode::ConfigReadOnly,
            "visibility can only be changed for custom configuration",
        ));
    }
    Ok(())
}

/// What a write to a sealed setting stores: the plaintext sealed with the master key, a blank
/// value clears it (stored empty), and the redacted placeholder the listing shows keeps the stored
/// value (`None`). The registry checks the envelope, never the plaintext.
fn sealed_storage_value(
    state: &impl SystemConfigMutationState,
    setting: SealedSetting,
    value: &ConfigValue,
) -> Result<Option<StorageValue>> {
    let ConfigValue::String(plaintext) = value else {
        return Err(AsterError::validation_error_code(
            crate::api::error_code::AsterErrorCode::ConfigValueTypeInvalid,
            format!("config key '{}' takes a string", setting.key()),
        ));
    };
    if plaintext == ConfigValue::REDACTED {
        return Ok(None);
    }
    let stored = if plaintext.trim().is_empty() {
        String::new()
    } else {
        state
            .config()
            .secrets
            .keys()
            .seal(&SealedSecretSubject::Setting(setting), plaintext)
            .map_err(|error| {
                AsterError::internal_error(format!(
                    "sealing config key '{}' failed: {error}",
                    setting.key()
                ))
            })?
    };
    Ok(Some(StorageValue::Registered(
        CONFIG_REGISTRY.normalize_value(
            state.runtime_config().values().as_ref(),
            setting.key(),
            &stored,
        )?,
    )))
}

/// The signing key pair is written only by the rotate action and startup, which keep the
/// published public key matching the private key.
fn validate_direct_config_update_target(key: &str) -> Result<()> {
    if key == YGGDRASIL_SIGNATURE_PRIVATE_KEY.key() || key == YGGDRASIL_SIGNATURE_PUBLIC_KEY.key() {
        return Err(AsterError::validation_error_code(
            crate::api::error_code::AsterErrorCode::ConfigSignatureKeyActionRequired,
            "the yggdrasil signature key pair cannot be updated directly; use rotate_yggdrasil_signature_key config action",
        ));
    }
    Ok(())
}

fn config_warnings_for_key(
    _runtime_config: &crate::config::RuntimeConfig,
    _key: &str,
) -> Vec<SystemConfigWarning> {
    Vec::new()
}

#[cfg(test)]
mod tests;
