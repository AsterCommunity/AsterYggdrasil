//! The external sign-in providers' client secrets at rest: sealed with a master key
//! ([`ClientSecretKeys`]), each envelope bound to its provider, in
//! `external_auth_providers.sealed_client_secret`.
//!
//! The upgrade from plaintext takes two steps, because a migration has no master key:
//!
//! 1. `m20261211_000007_external_auth_provider_policy` moves every plaintext secret into
//!    `external_auth_client_secrets_to_seal` (the explicit state "awaiting its seal": one row per
//!    provider) and drops the plaintext column.
//! 2. [`seal_staged_client_secrets`], which startup runs right after the migrations with the
//!    configured key, seals the staged secrets into `sealed_client_secret` and drops the staging
//!    table, under the migration lock. Its only transition is staged → sealed; with no staging
//!    table it does nothing, and nothing ever looks at a stored value to guess whether it is
//!    sealed.
//!
//! A crash between the steps leaves the secrets staged, and the next start seals them; a provider
//! whose secret is still staged has none to sign in with until then.

use aster_forge_crypto::{CryptoError, MasterKey, OpenedSecret, SecretContext, SecretSealer};
use aster_forge_db::ExecuteSql as _;
use aster_forge_db_migration::{MigrationLockError, with_migration_lock};
use sea_orm_migration::SchemaManager;
use sea_orm_migration::prelude::{Alias, Expr, ExprTrait as _, Query};
use sea_orm_migration::sea_orm::{
    ConnectionTrait, DatabaseConnection, DatabaseExecutor, DbErr, Statement,
};

use crate::database_migration_lock_options;

/// The sealing purpose of the providers' client secrets; a persistence contract.
const CLIENT_SECRET_CONTEXT: SecretContext =
    SecretContext::new("com.astercosm.yggdrasil.external-auth/client-secret/v1");

/// The provider table.
pub(crate) const PROVIDERS: &str = "external_auth_providers";
/// The column holding a provider's sealed client secret.
pub(crate) const SEALED_CLIENT_SECRET: &str = "sealed_client_secret";
/// The plaintext secrets awaiting their seal: `provider_id`, `client_secret`.
pub(crate) const STAGED: &str = "external_auth_client_secrets_to_seal";

/// The keys the providers' client secrets are sealed with: the current master key, and
/// optionally the previous one during a key rotation.
#[derive(Clone)]
pub struct ClientSecretKeys {
    sealer: SecretSealer,
}

impl ClientSecretKeys {
    /// Seals with `current`.
    #[must_use]
    pub const fn new(current: MasterKey) -> Self {
        Self {
            sealer: SecretSealer::new(CLIENT_SECRET_CONTEXT, current),
        }
    }

    /// Also opens secrets sealed with `previous`.
    #[must_use]
    pub fn with_previous(self, previous: MasterKey) -> Self {
        Self {
            sealer: self.sealer.with_previous(previous),
        }
    }

    /// Seals `secret` for the provider `provider_id`: the envelope opens only for that provider.
    ///
    /// # Errors
    ///
    /// The classified error when key derivation or encryption fails.
    pub fn seal(&self, provider_id: i64, secret: &str) -> Result<String, CryptoError> {
        self.sealer
            .seal(aad(provider_id).as_bytes(), secret.as_bytes())
    }

    /// Opens the provider `provider_id`'s sealed secret.
    ///
    /// # Errors
    ///
    /// [`CryptoError::SecretEnvelopeAuthentication`] when no key opens it (another provider's
    /// envelope included), or the classified error of a malformed envelope.
    pub fn open(&self, provider_id: i64, envelope: &str) -> Result<OpenedSecret, CryptoError> {
        self.sealer.open(aad(provider_id).as_bytes(), envelope)
    }
}

impl std::fmt::Debug for ClientSecretKeys {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("ClientSecretKeys(..)")
    }
}

/// The authenticated data binding an envelope to its provider.
fn aad(provider_id: i64) -> String {
    format!("{PROVIDERS}:{provider_id}")
}

/// What [`seal_staged_client_secrets`] found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StagedClientSecrets {
    /// No secret awaited its seal (the usual start).
    NoneStaged,
    /// The staged secrets of this many providers were sealed and the staging table dropped.
    Sealed {
        /// Providers whose secret was sealed now.
        providers: usize,
    },
}

/// Why [`seal_staged_client_secrets`] failed; nothing was sealed on PostgreSQL and SQLite (one
/// transaction), and on MySQL the next start continues where it stopped.
#[derive(Debug, thiserror::Error)]
pub enum SealStagedSecretsError {
    /// Sealing one provider's secret failed.
    #[error("sealing the client secret of external sign-in provider {provider_id} failed")]
    Seal {
        /// The provider.
        provider_id: i64,
        /// The classified encryption error.
        #[source]
        source: CryptoError,
    },
    /// Taking the migration lock, or a statement under it, failed.
    #[error("sealing the staged client secrets of the external sign-in providers failed")]
    Database(#[source] MigrationLockError),
}

/// Seals the client secrets the provider migration staged, under the migration lock, and drops
/// the staging table. Startup calls it right after the migrations, before anything reads a
/// provider; the migrate command does the same.
///
/// # Errors
///
/// [`SealStagedSecretsError`]; the secrets stay staged for the next start.
pub async fn seal_staged_client_secrets(
    db: &DatabaseConnection,
    keys: &ClientSecretKeys,
) -> Result<StagedClientSecrets, SealStagedSecretsError> {
    let keys = keys.clone();
    with_migration_lock(db, &database_migration_lock_options(), move |executor| {
        Box::pin(async move { seal_in(&executor, &keys).await })
    })
    .await
    .map_err(SealStagedSecretsError::Database)?
}

/// The transition, on the locked connection: every staged secret sealed into its provider's
/// row, its staging row deleted, then the staging table dropped. Each step is idempotent, so a
/// rerun after a crash (MySQL commits each statement) continues.
async fn seal_in(
    executor: &DatabaseExecutor<'_>,
    keys: &ClientSecretKeys,
) -> Result<Result<StagedClientSecrets, SealStagedSecretsError>, DbErr> {
    if !SchemaManager::new(reborrow(executor))
        .has_table(STAGED)
        .await?
    {
        return Ok(Ok(StagedClientSecrets::NoneStaged));
    }
    let backend = executor.get_database_backend();
    let rows = executor
        .query_all_raw(Statement::from_string(
            backend,
            format!("SELECT provider_id, client_secret FROM {STAGED} ORDER BY provider_id"),
        ))
        .await?;
    let mut providers = 0;
    for row in rows {
        let provider_id: i64 = row.try_get_by_index(0)?;
        let secret: String = row.try_get_by_index(1)?;
        let envelope = match keys.seal(provider_id, &secret) {
            Ok(envelope) => envelope,
            Err(source) => {
                return Ok(Err(SealStagedSecretsError::Seal {
                    provider_id,
                    source,
                }));
            }
        };
        let seal = Query::update()
            .table(Alias::new(PROVIDERS))
            .value(Alias::new(SEALED_CLIENT_SECRET), envelope)
            .and_where(Expr::col(Alias::new("id")).eq(provider_id))
            .and_where(Expr::col(Alias::new(SEALED_CLIENT_SECRET)).is_null())
            .to_owned();
        executor.execute(&seal).await?;
        let unstage = Query::delete()
            .from_table(Alias::new(STAGED))
            .and_where(Expr::col(Alias::new("provider_id")).eq(provider_id))
            .to_owned();
        executor.execute(&unstage).await?;
        providers += 1;
    }
    executor
        .execute_sql(&format!("DROP TABLE IF EXISTS {STAGED}"))
        .await?;
    Ok(Ok(StagedClientSecrets::Sealed { providers }))
}

/// A borrowed executor of the same connection or transaction, for a schema manager.
fn reborrow<'a>(executor: &'a DatabaseExecutor<'_>) -> DatabaseExecutor<'a> {
    match executor {
        DatabaseExecutor::Connection(connection) => DatabaseExecutor::Connection(connection),
        DatabaseExecutor::Transaction(transaction) => DatabaseExecutor::Transaction(transaction),
        DatabaseExecutor::OwnedTransaction(transaction) => {
            DatabaseExecutor::Transaction(transaction)
        }
    }
}

#[cfg(test)]
mod tests;
