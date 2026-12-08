//! The Forge-owned stores, built once from the verified migrations.

use aster_forge_audit::AuditLogStore;
use aster_forge_auth::verification::{
    CodeHashKey, CooldownKey, CooldownStore, VerificationTokenStore,
};
use aster_forge_config::{SystemConfigStore, SystemConfigStoreConfig};
use aster_forge_crypto::MasterKey;
use aster_forge_db::ForgeStore;
use aster_forge_db::schema::{ForgeReady, StoreNotReady};
use aster_forge_mail::MailOutboxStore;
use aster_forge_runtime::RuntimeLeaseDbStore;
use aster_forge_tasks::ScheduledTaskDbStore;
use aster_forge_utils::id::RuntimeId;

use crate::config::definitions::{CONFIG_REGISTRY, DEPRECATED_SYSTEM_CONFIG_KEYS};

/// The stores over the tables Forge owns: system config, mail outbox, audit logs, scheduled
/// tasks, runtime leases, and the verification tokens and send cooldowns. Clones share the
/// writer pool.
#[derive(Clone, Debug)]
pub struct ForgeStores {
    /// Runtime-editable configuration rows, bound to the product registry.
    pub system_config: SystemConfigStore,
    /// Queued outgoing mail.
    pub mail_outbox: MailOutboxStore,
    /// The audit trail.
    pub audit_logs: AuditLogStore,
    /// The scheduled task catalog of the leased scheduled runtime.
    pub scheduled_tasks: ScheduledTaskDbStore,
    /// Cross-instance singleton leases.
    pub runtime_leases: RuntimeLeaseDbStore,
    /// One-time verification links: register activation, password reset, email change.
    pub verification_tokens: VerificationTokenStore,
    /// How often a verification mail is sent per purpose and subject.
    pub verification_cooldowns: CooldownStore,
    /// The process's runtime id: the mail outbox claimant here, and the lease owner and
    /// scheduled task claimant through [`crate::runtime::AppState`], which takes it from
    /// these stores so one process never runs under two ids.
    pub instance: RuntimeId,
}

impl ForgeStores {
    /// Builds every store from the proof the migrations returned. `instance` is the process's
    /// runtime id, which mail outbox claims record; `verification_key`
    /// (`auth.verification_secret_key`) keys the verification code hashes and cooldown digests.
    ///
    /// # Errors
    ///
    /// [`StoreNotReady`] when the verified schema lacks a store's tables: the migration set of
    /// its domain was not extended.
    pub fn connect(
        ready: &ForgeReady,
        instance: RuntimeId,
        verification_key: &MasterKey,
    ) -> Result<Self, StoreNotReady> {
        Ok(Self {
            system_config: SystemConfigStore::connect_with(
                ready,
                SystemConfigStoreConfig::new(&CONFIG_REGISTRY, DEPRECATED_SYSTEM_CONFIG_KEYS),
            )?,
            mail_outbox: MailOutboxStore::connect_with(ready, instance.clone())?,
            audit_logs: AuditLogStore::connect(ready)?,
            scheduled_tasks: ScheduledTaskDbStore::connect(ready)?,
            runtime_leases: RuntimeLeaseDbStore::connect(ready)?,
            verification_tokens: VerificationTokenStore::connect_with(
                ready,
                CodeHashKey::derive(verification_key),
            )?,
            verification_cooldowns: CooldownStore::connect_with(
                ready,
                CooldownKey::derive(verification_key),
            )?,
            instance,
        })
    }
}
