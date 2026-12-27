//! The product secrets stored at rest, sealed with one master key (`secrets.master_key`,
//! [`SecretKeys`]): each [`SealedSecretSubject`] seals with its purpose's own `SecretContext` and
//! is bound to the row it belongs to.
//!
//! | subject | stored in | context |
//! |---|---|---|
//! | an external sign-in provider's client secret | `external_auth_providers.sealed_client_secret` | `com.astercosm.yggdrasil.external-auth/client-secret/v1` |
//! | the SMTP password | the `mail_smtp_password` setting | `com.astercosm.yggdrasil.mail/smtp-password/v1` |
//! | the Yggdrasil signing key | the `yggdrasil_signature_private_key` setting | `com.astercosm.yggdrasil.yggdrasil/signature-private-key/v1` |
//! | a launcher session's client token | `yggdrasil_session_extras.client_token` | `com.astercosm.yggdrasil.yggdrasil/client-token/v1` |
//!
//! The upgrade from plaintext takes two steps, because a migration has no master key:
//!
//! 1. A migration moves every non-empty plaintext secret into [`STAGED`] (the explicit state
//!    "awaiting its seal": one row per subject) and removes the plaintext:
//!    `m20261211_000007_external_auth_provider_policy` for the client secrets,
//!    `m20261212_000002_stage_sealed_settings` for the settings,
//!    `m20261220_000001_seal_client_tokens` for the launcher client tokens.
//! 2. `seal_staged_secrets`, which [`crate::Migrator::run`] runs right after the migrations
//!    with the configured key, seals each staged secret into its row and drops the staging table,
//!    under the migration lock. Its only transition is staged → sealed; with no staging table it
//!    does nothing (every run after the upgrade), and nothing ever looks at a stored value to
//!    guess whether it is sealed.
//!
//! A crash between the steps leaves the secrets staged, and the next `Migrator::run` seals them
//! before it returns: no process gets past `Migrator::run` while a secret is staged.

use std::fmt;

use aster_forge_crypto::{CryptoError, MasterKey, SecretContext, SecretSealer};
use aster_forge_db::ExecuteSql as _;
use aster_forge_db_migration::{MigrationLockError, ddl, with_migration_lock};
use sea_orm_migration::SchemaManager;
use sea_orm_migration::prelude::{Alias, Expr, ExprTrait as _, Func, Index, Order, Query, Table};
use sea_orm_migration::sea_orm::{
    ConnectionTrait, DatabaseConnection, DatabaseExecutor, DbErr, StatementBuilder,
};

use crate::database_migration_lock_options;

/// The provider table.
pub(crate) const PROVIDERS: &str = "external_auth_providers";
/// The column holding a provider's sealed client secret.
pub(crate) const SEALED_CLIENT_SECRET: &str = "sealed_client_secret";
/// Forge's system settings table and its key and value columns.
pub(crate) const SETTINGS: &str = "aster_forge_system_config";
pub(crate) const SETTING_KEY: &str = "key";
pub(crate) const SETTING_VALUE: &str = "value";
/// The launcher session extras table and its sealed client token column.
pub(crate) const YGGDRASIL_SESSION_EXTRAS: &str = "yggdrasil_session_extras";
pub(crate) const CLIENT_TOKEN: &str = "client_token";

/// The plaintext secrets awaiting their seal: `purpose`, `subject`, `secret`. It exists only
/// between the two steps of one [`crate::Migrator::run`]; the database-migrate command refuses a
/// source that still holds it.
pub const STAGED: &str = "secrets_to_seal";
const PURPOSE: &str = "purpose";
const SUBJECT: &str = "subject";
const SECRET: &str = "secret";

/// A runtime setting stored sealed (Forge's `SealedSecret`): its stored value is an envelope, or
/// empty for "not set".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SealedSetting {
    /// `mail_smtp_password`, opened where the SMTP transport is built.
    SmtpPassword,
    /// `yggdrasil_signature_private_key`, opened where texture properties are signed.
    SignaturePrivateKey,
}

impl SealedSetting {
    /// Every sealed setting.
    pub const ALL: [Self; 2] = [Self::SmtpPassword, Self::SignaturePrivateKey];

    /// The setting's key; the application's registry declares the same key.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::SmtpPassword => "mail_smtp_password",
            Self::SignaturePrivateKey => "yggdrasil_signature_private_key",
        }
    }

    /// The sealed setting stored under `key`, if any.
    #[must_use]
    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|setting| setting.key() == key)
    }
}

/// A sealed secret: its purpose and the row it belongs to. The purpose picks the
/// `SecretContext`, the row is the authenticated data, so an envelope opens only as the secret it
/// was sealed as.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum SealedSecretSubject {
    /// The client secret of the external sign-in provider with this id.
    ProviderClientSecret {
        /// The provider.
        provider_id: i64,
    },
    /// A sealed runtime setting.
    Setting(SealedSetting),
    /// A launcher session's `clientToken`, sealed into its extras row.
    ClientToken {
        /// The bearer session's `sid`, the extras row's key.
        session_id: String,
    },
}

impl SealedSecretSubject {
    /// The sealing purpose; a persistence contract: changing it makes existing envelopes
    /// unreadable.
    const fn context(&self) -> SecretContext {
        match self {
            Self::ProviderClientSecret { .. } => {
                SecretContext::new("com.astercosm.yggdrasil.external-auth/client-secret/v1")
            }
            Self::Setting(SealedSetting::SmtpPassword) => {
                SecretContext::new("com.astercosm.yggdrasil.mail/smtp-password/v1")
            }
            Self::Setting(SealedSetting::SignaturePrivateKey) => {
                SecretContext::new("com.astercosm.yggdrasil.yggdrasil/signature-private-key/v1")
            }
            Self::ClientToken { .. } => {
                SecretContext::new("com.astercosm.yggdrasil.yggdrasil/client-token/v1")
            }
        }
    }

    /// The authenticated data binding an envelope to its row.
    fn aad(&self) -> String {
        match self {
            Self::ProviderClientSecret { provider_id } => format!("{PROVIDERS}:{provider_id}"),
            Self::Setting(setting) => format!("{SETTINGS}:{}", setting.key()),
            Self::ClientToken { session_id } => format!("{YGGDRASIL_SESSION_EXTRAS}:{session_id}"),
        }
    }

    /// The staging row's `(purpose, subject)`.
    fn staged_key(&self) -> (&'static str, String) {
        match self {
            Self::ProviderClientSecret { provider_id } => {
                ("provider_client_secret", provider_id.to_string())
            }
            Self::Setting(setting) => ("setting", setting.key().to_owned()),
            Self::ClientToken { session_id } => ("client_token", session_id.clone()),
        }
    }

    fn from_staged_key(purpose: &str, subject: &str) -> Option<Self> {
        match purpose {
            "provider_client_secret" => subject
                .parse()
                .ok()
                .map(|provider_id| Self::ProviderClientSecret { provider_id }),
            "setting" => SealedSetting::from_key(subject).map(Self::Setting),
            "client_token" => Some(Self::ClientToken {
                session_id: subject.to_owned(),
            }),
            _ => None,
        }
    }
}

impl fmt::Display for SealedSecretSubject {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ProviderClientSecret { provider_id } => write!(
                formatter,
                "client secret of external sign-in provider {provider_id}"
            ),
            Self::Setting(setting) => write!(formatter, "setting `{}`", setting.key()),
            Self::ClientToken { session_id } => {
                write!(formatter, "client token of launcher session {session_id}")
            }
        }
    }
}

/// Why a stored secret did not open.
#[derive(Debug, thiserror::Error)]
pub enum OpenSecretError {
    /// The envelope is well formed but the configured key does not open it: it was sealed with
    /// another `secrets.master_key`.
    #[error(
        "`secrets.master_key` does not open the stored {subject}: it was sealed with another \
         master key; start with that key, or set the secret again"
    )]
    WrongMasterKey {
        /// The secret.
        subject: SealedSecretSubject,
    },
    /// The stored value is not a secret envelope this version reads.
    #[error("the stored {subject} is not a readable secret envelope")]
    Unreadable {
        /// The secret.
        subject: SealedSecretSubject,
        /// The classified envelope error.
        #[source]
        source: CryptoError,
    },
    /// The envelope opened, but to bytes that are not text: it was not sealed by this product.
    #[error("the stored {subject} opened to bytes that are not text")]
    NotText {
        /// The secret.
        subject: SealedSecretSubject,
    },
}

impl OpenSecretError {
    /// The secret that did not open.
    #[must_use]
    pub const fn subject(&self) -> &SealedSecretSubject {
        match self {
            Self::WrongMasterKey { subject }
            | Self::Unreadable { subject, .. }
            | Self::NotText { subject } => subject,
        }
    }
}

/// The key every product secret is sealed with: the product master key (`secrets.master_key`),
/// through each subject's own `SecretContext`.
#[derive(Clone)]
pub struct SecretKeys {
    master: MasterKey,
}

impl SecretKeys {
    /// Seals and opens with `master`.
    #[must_use]
    pub const fn new(master: MasterKey) -> Self {
        Self { master }
    }

    fn sealer(&self, subject: &SealedSecretSubject) -> SecretSealer {
        SecretSealer::new(subject.context(), self.master.clone())
    }

    /// Seals `secret` as `subject`: the envelope opens only as that subject.
    ///
    /// # Errors
    ///
    /// The classified error when key derivation or encryption fails.
    pub fn seal(&self, subject: &SealedSecretSubject, secret: &str) -> Result<String, CryptoError> {
        self.sealer(subject)
            .seal(subject.aad().as_bytes(), secret.as_bytes())
    }

    /// Opens `subject`'s stored envelope to the text it was sealed from.
    ///
    /// # Errors
    ///
    /// [`OpenSecretError::WrongMasterKey`] when the key does not open it (another subject's
    /// envelope included), [`OpenSecretError::Unreadable`] for a malformed envelope,
    /// [`OpenSecretError::NotText`] for an envelope of bytes.
    pub fn open(
        &self,
        subject: &SealedSecretSubject,
        envelope: &str,
    ) -> Result<String, OpenSecretError> {
        let opened = self
            .sealer(subject)
            .open(subject.aad().as_bytes(), envelope)
            .map_err(|source| match source {
                CryptoError::SecretEnvelopeAuthentication => OpenSecretError::WrongMasterKey {
                    subject: subject.clone(),
                },
                source @ (CryptoError::MalformedPasswordHash(_)
                | CryptoError::InvalidPasswordHashParams(_)
                | CryptoError::UnsupportedPasswordHash(_)
                | CryptoError::PasswordHashing(_)
                | CryptoError::InvalidPasswordHashPolicy { .. }
                | CryptoError::PasswordHashVerificationLimit { .. }
                | CryptoError::MessageAuthentication(_)
                | CryptoError::MacMismatch
                | CryptoError::InvalidSecretEnvelopePolicy
                | CryptoError::InvalidSecretEnvelope
                | CryptoError::UnsupportedSecretEnvelopeVersion
                | CryptoError::SecretEnvelopeKeyDerivation
                | CryptoError::SecretEnvelopeEncryption) => OpenSecretError::Unreadable {
                    subject: subject.clone(),
                    source,
                },
            })?;
        String::from_utf8(opened.into_plaintext().to_vec()).map_err(|_| OpenSecretError::NotText {
            subject: subject.clone(),
        })
    }
}

impl fmt::Debug for SecretKeys {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("SecretKeys(..)")
    }
}

/// Stages `secrets` (the first step, inside a migration): the staging table created if missing,
/// each secret added unless its subject is staged already, so a rerun after a crash (MySQL
/// commits each statement) continues.
///
/// # Errors
///
/// The database error of a statement.
pub(crate) async fn stage(
    manager: &SchemaManager<'_>,
    secrets: &[(SealedSecretSubject, String)],
) -> Result<(), DbErr> {
    if secrets.is_empty() {
        return Ok(());
    }
    let backend = manager.get_database_backend();
    manager
        .create_table(
            Table::create()
                .table(Alias::new(STAGED))
                .if_not_exists()
                .col(ddl::binary_key(backend, PURPOSE, 32).not_null())
                .col(ddl::binary_key(backend, SUBJECT, 191).not_null())
                .col(ddl::large_text(backend, Alias::new(SECRET)).not_null())
                .primary_key(
                    Index::create()
                        .col(Alias::new(PURPOSE))
                        .col(Alias::new(SUBJECT)),
                )
                .to_owned(),
        )
        .await?;
    let db = manager.get_connection();
    for (subject, secret) in secrets {
        let (purpose, staged) = subject.staged_key();
        let staged_row = Query::select()
            .expr(Func::count(Expr::col(Alias::new(PURPOSE))))
            .from(Alias::new(STAGED))
            .and_where(Expr::col(Alias::new(PURPOSE)).eq(purpose))
            .and_where(Expr::col(Alias::new(SUBJECT)).eq(staged.as_str()))
            .to_owned();
        let count: i64 = db
            .query_one_raw(StatementBuilder::build(
                &staged_row,
                &db.get_database_backend(),
            ))
            .await?
            .map_or(Ok(0), |row| row.try_get_by_index(0))?;
        if count > 0 {
            continue;
        }
        let insert = Query::insert()
            .into_table(Alias::new(STAGED))
            .columns([Alias::new(PURPOSE), Alias::new(SUBJECT), Alias::new(SECRET)])
            .values([purpose.into(), staged.into(), secret.as_str().into()])
            .map_err(|error| DbErr::Custom(error.to_string()))?
            .to_owned();
        db.execute(&insert).await?;
    }
    Ok(())
}

/// Why `seal_staged_secrets` failed; nothing was sealed on PostgreSQL and SQLite (one
/// transaction), and on MySQL the next start continues where it stopped.
#[derive(Debug, thiserror::Error)]
pub enum SealStagedSecretsError {
    /// Sealing one secret failed.
    #[error("sealing the staged {subject} failed")]
    Seal {
        /// The secret.
        subject: SealedSecretSubject,
        /// The classified encryption error.
        #[source]
        source: CryptoError,
    },
    /// A staged row names no secret this version seals.
    #[error("a staged secret names an unknown purpose `{purpose}` / subject `{subject}`")]
    UnknownSubject {
        /// The row's purpose.
        purpose: String,
        /// The row's subject.
        subject: String,
    },
    /// Taking the migration lock, or a statement under it, failed.
    #[error("sealing the staged secrets failed on the database")]
    Database(#[source] MigrationLockError),
}

/// Seals the secrets the migrations staged, under the migration lock, and drops the staging
/// table: the second step of [`crate::Migrator::run`].
///
/// # Errors
///
/// [`SealStagedSecretsError`]; the secrets stay staged for the next run.
pub(crate) async fn seal_staged_secrets(
    db: &DatabaseConnection,
    keys: &SecretKeys,
) -> Result<(), SealStagedSecretsError> {
    let keys = keys.clone();
    with_migration_lock(db, &database_migration_lock_options(), move |executor| {
        Box::pin(async move { seal_in(&executor, &keys).await })
    })
    .await
    .map_err(SealStagedSecretsError::Database)?
}

/// The transition, on the locked connection: every staged secret sealed into its row, its
/// staging row deleted, then the staging table dropped. Each step is idempotent (a row already
/// sealed is never sealed again), so a rerun after a crash (MySQL commits each statement)
/// continues.
async fn seal_in(
    executor: &DatabaseExecutor<'_>,
    keys: &SecretKeys,
) -> Result<Result<(), SealStagedSecretsError>, DbErr> {
    if !SchemaManager::new(reborrow(executor))
        .has_table(STAGED)
        .await?
    {
        return Ok(Ok(()));
    }
    let backend = executor.get_database_backend();
    let select = Query::select()
        .columns([Alias::new(PURPOSE), Alias::new(SUBJECT), Alias::new(SECRET)])
        .from(Alias::new(STAGED))
        .order_by(Alias::new(PURPOSE), Order::Asc)
        .order_by(Alias::new(SUBJECT), Order::Asc)
        .to_owned();
    let rows = executor
        .query_all_raw(StatementBuilder::build(&select, &backend))
        .await?;
    for row in rows {
        let purpose: String = row.try_get_by_index(0)?;
        let staged_subject: String = row.try_get_by_index(1)?;
        let secret: String = row.try_get_by_index(2)?;
        let Some(subject) = SealedSecretSubject::from_staged_key(&purpose, &staged_subject) else {
            return Ok(Err(SealStagedSecretsError::UnknownSubject {
                purpose,
                subject: staged_subject,
            }));
        };
        let envelope = match keys.seal(&subject, &secret) {
            Ok(envelope) => envelope,
            Err(source) => return Ok(Err(SealStagedSecretsError::Seal { subject, source })),
        };
        let seal = match subject {
            #[expect(
                clippy::disallowed_methods,
                reason = "frozen migration history: this write runs alone under the migration lock, so no concurrent writer can interleave (AsterForge #543)"
            )]
            SealedSecretSubject::ProviderClientSecret { provider_id } => Query::update()
                .table(Alias::new(PROVIDERS))
                .value(Alias::new(SEALED_CLIENT_SECRET), envelope)
                .and_where(Expr::col(Alias::new("id")).eq(provider_id))
                .and_where(Expr::col(Alias::new(SEALED_CLIENT_SECRET)).is_null())
                .to_owned(),
            #[expect(
                clippy::disallowed_methods,
                reason = "frozen migration history: this write runs alone under the migration lock, so no concurrent writer can interleave (AsterForge #543)"
            )]
            SealedSecretSubject::Setting(setting) => Query::update()
                .table(Alias::new(SETTINGS))
                .value(Alias::new(SETTING_VALUE), envelope)
                .and_where(Expr::col(Alias::new(SETTING_KEY)).eq(setting.key()))
                .and_where(Expr::col(Alias::new(SETTING_VALUE)).eq(""))
                .to_owned(),
            #[expect(
                clippy::disallowed_methods,
                reason = "frozen migration history: this write runs alone under the migration lock, so no concurrent writer can interleave (AsterForge #543)"
            )]
            SealedSecretSubject::ClientToken { session_id } => Query::update()
                .table(Alias::new(YGGDRASIL_SESSION_EXTRAS))
                .value(Alias::new(CLIENT_TOKEN), envelope)
                .and_where(Expr::col(Alias::new("session_id")).eq(session_id.as_str()))
                .and_where(Expr::col(Alias::new(CLIENT_TOKEN)).eq(""))
                .to_owned(),
        };
        executor.execute(&seal).await?;
        #[expect(
            clippy::disallowed_methods,
            reason = "frozen migration history: this write runs alone under the migration lock, so no concurrent writer can interleave (AsterForge #543)"
        )]
        let unstage = Query::delete()
            .from_table(Alias::new(STAGED))
            .and_where(Expr::col(Alias::new(PURPOSE)).eq(purpose.as_str()))
            .and_where(Expr::col(Alias::new(SUBJECT)).eq(staged_subject.as_str()))
            .to_owned();
        executor.execute(&unstage).await?;
    }
    executor
        .execute_sql(&format!("DROP TABLE IF EXISTS {STAGED}"))
        .await?;
    Ok(Ok(()))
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
