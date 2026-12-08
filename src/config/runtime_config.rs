//! Runtime-editable system configuration cache.

use std::sync::Arc;

use aster_forge_auth::{
    CredentialVerifier, JwtDomain, JwtKey, JwtLeeway, JwtSigner, JwtVerifier, LoginBackoff,
    PasswordHashConcurrency, PasswordHashRuntime, RandomIdSource, TokenLifetimes,
};
use aster_forge_config::{
    DerivedConfig, RuntimeConfigChange, SyncConfigSnapshot, SyncRuntimeConfig,
};
use aster_forge_crypto::{MasterKey, SecretSealer};
use aster_forge_middleware::actix::cors::RuntimeCorsPolicy;
use aster_forge_utils::time::TimeSource;
use aster_forge_validation::username::UsernamePolicy;
use parking_lot::RwLock;

use crate::config::audit::{self, AuditLogRuntimeSettings};
use crate::config::auth_runtime;
use crate::errors::{AsterError, Result};
use aster_forge_config::{SystemConfigEntry, SystemConfigStore};

/// Fixed `iss` claim stamped into every JWT issued by this service.
pub const JWT_ISSUER: &str = "aster_yggdrasil";
/// Fixed `aud` claim stamped into every JWT issued by this service.
pub const JWT_AUDIENCE: &str = "aster_yggdrasil";
/// Clock skew accepted when a JWT is verified: none.
pub const JWT_LEEWAY: JwtLeeway = JwtLeeway::secs::<0>();

/// The issuer and audience every JWT of this service carries.
///
/// # Errors
/// Returns an error when Forge refuses the issuer or audience.
pub fn jwt_domain() -> Result<JwtDomain> {
    JwtDomain::new(JWT_ISSUER, JWT_AUDIENCE)
        .map_err(|error| AsterError::internal_error(format!("jwt domain: {error}")))
}

/// Forge auth runtimes built from the static `[auth]` secrets and the static
/// password-hash concurrency limit, installed once during startup: the JWT
/// signer and verifier, the password hash runtime, the credential verifier
/// and the signature key sealer. Token lifetimes are runtime settings: each
/// issuance passes the ones in use ([`RuntimeConfig::token_lifetimes`]).
pub struct AuthRuntimes {
    jwt_signer: JwtSigner,
    jwt_verifier: JwtVerifier,
    password_hash_runtime: PasswordHashRuntime,
    credential_verifier: CredentialVerifier<UsernamePolicy>,
    signature_key_sealer: SecretSealer,
}

impl AuthRuntimes {
    /// Builds the auth runtimes for a JWT secret, an Argon2 concurrency
    /// limit, the login failure backoff shared by every local password path,
    /// the master key sealing the Yggdrasil signature private key, and the
    /// process's one time source, which the JWT signer and verifier read.
    ///
    /// # Errors
    /// Returns an error when the secret is invalid for Forge JWT or when the
    /// credential verifier cannot hash its dummy password.
    pub async fn new(
        jwt_secret: &str,
        password_hash_max_concurrency: PasswordHashConcurrency,
        login_backoff: LoginBackoff,
        signature_key: MasterKey,
        time_source: Arc<dyn TimeSource>,
    ) -> Result<Arc<Self>> {
        let key = JwtKey::hmac(jwt_secret)
            .map_err(|error| AsterError::internal_error(format!("jwt key: {error}")))?;
        let domain = jwt_domain()?;
        let jwt_signer = JwtSigner::new(
            key.clone(),
            domain.clone(),
            time_source.clone(),
            Arc::new(RandomIdSource),
        );
        let jwt_verifier = JwtVerifier::new(key, domain, JWT_LEEWAY, time_source);
        let password_hash_runtime = PasswordHashRuntime::new(password_hash_max_concurrency);
        let credential_verifier = CredentialVerifier::new(
            password_hash_runtime.clone(),
            login_backoff,
            crate::config::auth_runtime::USERNAME_POLICY,
        )
        .await
        .map_err(|error| AsterError::internal_error(format!("credential verifier: {error}")))?;
        Ok(Arc::new(Self {
            jwt_signer,
            jwt_verifier,
            password_hash_runtime,
            credential_verifier,
            signature_key_sealer: crate::config::yggdrasil::signature_key_sealer(signature_key),
        }))
    }

    pub fn jwt_signer(&self) -> &JwtSigner {
        &self.jwt_signer
    }

    pub fn jwt_verifier(&self) -> &JwtVerifier {
        &self.jwt_verifier
    }

    pub fn password_hash_runtime(&self) -> &PasswordHashRuntime {
        &self.password_hash_runtime
    }

    /// The one entry point for checking a local password.
    pub fn credential_verifier(&self) -> &CredentialVerifier<UsernamePolicy> {
        &self.credential_verifier
    }

    /// Seals and opens the Yggdrasil signature private key stored in
    /// `system_config`.
    pub fn signature_key_sealer(&self) -> &SecretSealer {
        &self.signature_key_sealer
    }
}

/// Process-wide cache of the `system_config` table plus the auth runtimes and
/// the values derived from it. Values are refreshed by
/// [`RuntimeConfig::reload`] or updated in place via [`RuntimeConfig::apply`].
pub struct RuntimeConfig {
    snapshot: Arc<SyncRuntimeConfig<SystemConfigEntry>>,
    audit_log_settings: DerivedConfig<AuditLogRuntimeSettings>,
    cors_policy: DerivedConfig<RuntimeCorsPolicy>,
    // Not derived from the snapshot alone: an invalid new value keeps the last valid one.
    auth_settings: RwLock<auth_runtime::AuthSettings>,
    auth_runtimes: RwLock<Option<Arc<AuthRuntimes>>>,
}

impl RuntimeConfig {
    /// Creates an empty store holding only defaults; call
    /// [`RuntimeConfig::load_at_startup`] (server path) or
    /// [`RuntimeConfig::apply`] (tests) to populate it.
    pub fn new() -> Self {
        let snapshot = Arc::new(SyncRuntimeConfig::new());
        Self {
            audit_log_settings: DerivedConfig::new(snapshot.clone(), build_audit_log_settings),
            cors_policy: DerivedConfig::new(
                snapshot.clone(),
                crate::config::cors::runtime_cors_policy,
            ),
            snapshot,
            auth_settings: RwLock::new(auth_runtime::AuthSettings::default()),
            auth_runtimes: RwLock::new(None),
        }
    }

    /// Installs the auth runtimes at startup. Their inputs are static
    /// configuration; token lifetimes are passed per issuance
    /// ([`Self::token_lifetimes`]).
    ///
    /// # Errors
    /// Returns an error when the JWT secret is invalid or the credential
    /// verifier cannot hash its dummy password.
    pub async fn install_auth_runtimes(
        &self,
        jwt_secret: &str,
        password_hash_max_concurrency: PasswordHashConcurrency,
        login_backoff: LoginBackoff,
        signature_key: MasterKey,
        time_source: Arc<dyn TimeSource>,
    ) -> Result<()> {
        *self.auth_runtimes.write() = Some(
            AuthRuntimes::new(
                jwt_secret,
                password_hash_max_concurrency,
                login_backoff,
                signature_key,
                time_source,
            )
            .await?,
        );
        Ok(())
    }

    /// Returns the installed Forge auth runtimes.
    ///
    /// # Errors
    /// Returns an error when [`RuntimeConfig::install_auth_runtimes`] has not
    /// run yet (miswired startup or test fixture).
    pub fn auth_runtimes(&self) -> Result<Arc<AuthRuntimes>> {
        self.auth_runtimes.read().clone().ok_or_else(|| {
            AsterError::internal_error("auth runtimes are not installed in runtime config")
        })
    }

    /// The cached rows, for the periodic check of config sync.
    pub(crate) fn values(&self) -> &SyncRuntimeConfig<SystemConfigEntry> {
        &self.snapshot
    }

    /// The first load of a starting instance. A stored value the instance
    /// cannot run with refuses startup here; [`Self::reload`] keeps a running
    /// instance on its last valid value instead.
    ///
    /// # Errors
    /// Returns an error when the rows cannot be read or a stored bounded auth
    /// setting is outside its range ([`auth_runtime::AuthSettings`]).
    pub async fn load_at_startup(&self, store: &SystemConfigStore) -> Result<()> {
        let configs = store.list_all().await?;
        auth_runtime::AuthSettings::from_stored(&configs)?;
        self.replace(configs);
        Ok(())
    }

    /// Replaces the whole snapshot with the current `system_config` rows and
    /// returns what changed.
    pub async fn reload(&self, store: &SystemConfigStore) -> Result<Vec<RuntimeConfigChange>> {
        Ok(self.replace(store.list_all().await?))
    }

    fn replace(&self, configs: Vec<SystemConfigEntry>) -> Vec<RuntimeConfigChange> {
        let mut settings = self.auth_settings.write();
        let changes = self.snapshot.replace(configs);
        self.update_auth_settings(&mut settings, &changes);
        changes
    }

    /// Takes over the bounded auth settings named in `changes`. An invalid
    /// one is logged when it arrives, and the last valid one stays in use.
    ///
    /// Every snapshot write holds the settings lock across the write and this
    /// update (`settings` is its guard), so the value read here is the one
    /// that change wrote: a valid value can't be lost to a concurrent invalid
    /// one, and of two changes the later one stays.
    fn update_auth_settings(
        &self,
        settings: &mut auth_runtime::AuthSettings,
        changes: &[RuntimeConfigChange],
    ) {
        settings.update(
            |key| {
                changes.iter().any(|change| match change {
                    RuntimeConfigChange::Upserted(config) => config.key == key,
                    RuntimeConfigChange::Removed(removed) => removed == key,
                })
            },
            |key| self.snapshot.get(key),
        );
    }

    /// The bounded auth settings in use.
    pub fn auth_settings(&self) -> auth_runtime::AuthSettings {
        *self.auth_settings.read()
    }

    /// The token lifetimes in use.
    pub fn token_lifetimes(&self) -> TokenLifetimes {
        self.auth_settings.read().token_lifetimes
    }

    /// The CORS policy of the current configuration.
    pub fn cors_policy(&self) -> Arc<RuntimeCorsPolicy> {
        self.cors_policy.get()
    }

    /// Returns the full stored row for `key`, including metadata such as
    /// value type and source.
    pub fn get_model(&self, key: &str) -> Option<SystemConfigEntry> {
        self.snapshot.get_model(key)
    }

    /// Returns the stored string value for `key`.
    pub fn get(&self, key: &str) -> Option<String> {
        self.snapshot.get(key)
    }

    /// Returns the stored boolean value for `key`, or `None` when the key is
    /// missing or does not parse as a boolean.
    pub fn get_bool(&self, key: &str) -> Option<bool> {
        self.snapshot.get_bool(key)
    }

    /// Returns the stored numeric value for `key` as `i64`, or `None` when the
    /// key is missing or does not parse as a number.
    pub fn get_i64(&self, key: &str) -> Option<i64> {
        self.snapshot.get_i64(key)
    }

    /// Returns the stored numeric value for `key` as `u64`, or `None` when the
    /// key is missing, does not parse as a number, or is negative.
    pub fn get_u64(&self, key: &str) -> Option<u64> {
        self.snapshot.get_u64(key)
    }

    /// Returns the stored string value for `key`, or `default` when missing.
    pub fn get_string_or(&self, key: &str, default: &str) -> String {
        self.snapshot.get_string_or(key, default)
    }

    /// Returns the stored boolean value for `key`, or `default` when missing
    /// or not a valid boolean.
    pub fn get_bool_or(&self, key: &str, default: bool) -> bool {
        self.snapshot.get_bool_or(key, default)
    }

    /// Returns the stored numeric value for `key` as `i64`, or `default` when
    /// missing or not a valid number.
    pub fn get_i64_or(&self, key: &str, default: i64) -> i64 {
        self.snapshot.get_i64_or(key, default)
    }

    /// Returns the stored numeric value for `key` as `u64`, or `default` when
    /// missing, invalid, or negative.
    pub fn get_u64_or(&self, key: &str, default: u64) -> u64 {
        self.snapshot.get_u64_or(key, default)
    }

    /// Returns whether the audit settings of the current configuration
    /// record `action`.
    pub fn should_record_audit_action(
        &self,
        action: aster_yggdrasil_model::types::audit::AuditAction,
    ) -> bool {
        self.audit_log_settings.get().should_record(action)
    }

    /// Applies a single stored row to the snapshot. Rows flagged
    /// `requires_restart` keep their previous value until restart.
    pub fn apply(&self, config: SystemConfigEntry) {
        let mut settings = self.auth_settings.write();
        if let Some(change) = self.snapshot.apply(config) {
            self.update_auth_settings(&mut settings, std::slice::from_ref(&change));
        }
    }

    /// Removes `key` from the snapshot so reads fall back to defaults.
    pub fn remove(&self, key: &str) {
        let mut settings = self.auth_settings.write();
        if let Some(change) = self.snapshot.remove(key) {
            self.update_auth_settings(&mut settings, std::slice::from_ref(&change));
        }
    }
}

impl Default for RuntimeConfig {
    fn default() -> Self {
        Self::new()
    }
}

fn build_audit_log_settings(
    snapshot: &SyncConfigSnapshot<SystemConfigEntry>,
) -> AuditLogRuntimeSettings {
    let enabled = snapshot.get(audit::AUDIT_LOG_ENABLED_KEY);
    let actions = snapshot.get(audit::AUDIT_LOG_RECORDED_ACTIONS_KEY);
    AuditLogRuntimeSettings::from_raw_values(enabled, actions)
}

#[cfg(test)]
mod tests {
    use crate::runtime::test_support::wall_now;
    use std::sync::Arc;
    use std::task::Poll;

    use super::{AuthRuntimes, RuntimeConfig};
    use crate::config::audit;
    use crate::config::definitions::{
        AUTH_ACCESS_TOKEN_TTL_SECS_KEY, AUTH_COOKIE_SECURE_KEY, BRANDING_TITLE_KEY,
        CONFIG_CATEGORY_SITE_BRANDING,
    };
    use crate::runtime::test_support::TestDatabase;
    use aster_forge_config::SystemConfigEntry;
    use aster_forge_config::{ConfigSource, ConfigValueType};
    use aster_yggdrasil_model::types::audit::AuditAction;
    async fn setup_db() -> TestDatabase {
        let test_db = crate::runtime::test_support::memory_database().await;
        test_db
            .stores
            .system_config
            .ensure_defaults()
            .await
            .unwrap();
        test_db
    }

    fn model(key: &str, value: &str, requires_restart: bool) -> SystemConfigEntry {
        SystemConfigEntry {
            id: 1,
            key: key.to_string(),
            value: value.to_string(),
            value_type: ConfigValueType::String,
            requires_restart,
            is_sensitive: false,
            source: ConfigSource::System,
            visibility: aster_forge_config::ConfigVisibility::Private,
            namespace: String::new(),
            category: CONFIG_CATEGORY_SITE_BRANDING.to_string(),
            description: "test".to_string(),
            updated_at: wall_now(),
            updated_by: None,
        }
    }

    #[tokio::test]
    async fn reload_loads_defaults_and_remove_hides_values() {
        let test_db = setup_db().await;
        let runtime_config = RuntimeConfig::new();

        runtime_config
            .reload(&test_db.stores.system_config)
            .await
            .unwrap();
        assert_eq!(runtime_config.get_bool(AUTH_COOKIE_SECURE_KEY), Some(true));
        assert_eq!(
            runtime_config.get_i64(AUTH_ACCESS_TOKEN_TTL_SECS_KEY),
            Some(900)
        );

        runtime_config.remove(AUTH_COOKIE_SECURE_KEY);
        assert_eq!(runtime_config.get(AUTH_COOKIE_SECURE_KEY), None);
    }

    fn token_lifetime(value: &str) -> aster_forge_config::SystemConfigUpsert<'_> {
        aster_forge_config::SystemConfigUpsert {
            key: AUTH_ACCESS_TOKEN_TTL_SECS_KEY,
            value,
            visibility: None,
            sensitivity: None,
            updated_by: None,
        }
    }

    /// A running instance keeps its last valid token lifetime when an
    /// invalid one is stored; the next start refuses and names the key.
    #[tokio::test]
    async fn invalid_stored_token_lifetime_keeps_the_last_valid_one_and_refuses_the_next_start() {
        let test_db = setup_db().await;
        let store = &test_db.stores.system_config;
        let running = RuntimeConfig::new();
        running.load_at_startup(store).await.unwrap();

        store.upsert(token_lifetime("120")).await.unwrap();
        running.reload(store).await.unwrap();
        assert_eq!(running.token_lifetimes().access.as_secs(), 120);

        store.upsert(token_lifetime("0")).await.unwrap();
        running.reload(store).await.unwrap();
        assert_eq!(running.token_lifetimes().access.as_secs(), 120);

        let error = RuntimeConfig::new()
            .load_at_startup(store)
            .await
            .unwrap_err();
        assert!(
            error.message().contains(AUTH_ACCESS_TOKEN_TTL_SECS_KEY),
            "{}",
            error.message()
        );
    }

    #[tokio::test]
    async fn apply_updates_existing_runtime_values() {
        let test_db = setup_db().await;
        let runtime_config = RuntimeConfig::new();
        runtime_config
            .reload(&test_db.stores.system_config)
            .await
            .unwrap();

        let mut updated = test_db
            .stores
            .system_config
            .find(BRANDING_TITLE_KEY)
            .await
            .unwrap()
            .unwrap();
        updated.value = "Custom Foundation".to_string();

        runtime_config.apply(updated);

        assert_eq!(
            runtime_config.get(BRANDING_TITLE_KEY).as_deref(),
            Some("Custom Foundation")
        );
    }

    #[tokio::test]
    async fn reload_and_apply_keep_precompiled_audit_scope_current() {
        let test_db = setup_db().await;
        let runtime_config = RuntimeConfig::new();
        runtime_config
            .reload(&test_db.stores.system_config)
            .await
            .unwrap();

        assert!(runtime_config.should_record_audit_action(AuditAction::ConfigUpdate));

        runtime_config.apply(model(
            audit::AUDIT_LOG_RECORDED_ACTIONS_KEY,
            r#"["user_login"]"#,
            false,
        ));
        assert!(runtime_config.should_record_audit_action(AuditAction::UserLogin));
        assert!(!runtime_config.should_record_audit_action(AuditAction::ConfigUpdate));

        runtime_config.apply(model(audit::AUDIT_LOG_ENABLED_KEY, "false", false));
        assert!(!runtime_config.should_record_audit_action(AuditAction::UserLogin));
    }

    #[tokio::test]
    async fn apply_keeps_existing_value_when_config_requires_restart() {
        let runtime_config = RuntimeConfig::new();
        runtime_config.apply(model("test.requires_restart", "old", false));
        runtime_config.apply(model("test.requires_restart", "new", true));

        assert_eq!(
            runtime_config.get("test.requires_restart").as_deref(),
            Some("old")
        );
    }

    #[tokio::test]
    async fn third_password_job_waits_for_a_permit() {
        let runtimes = AuthRuntimes::new(
            crate::config::TEST_JWT_SECRET,
            aster_forge_auth::PasswordHashConcurrency::new::<2>(),
            aster_forge_auth::LoginBackoff::disabled(),
            aster_forge_crypto::MasterKey::generate(),
            Arc::new(aster_forge_utils::time::SystemClock),
        )
        .await
        .unwrap();

        let runtime = runtimes.password_hash_runtime();
        let hash = runtime.hash_password("probe-hash").await.unwrap();
        let hash = hash.as_str();

        // Two in-flight verifications hold both permits; the probe must then
        // observe a saturated pool immediately. Saturation is re-confirmed in
        // the same synchronous poll sequence as the probe because a long
        // test-thread suspension can let the in-flight Argon2 jobs complete
        // and release permits between separately awaited steps.
        let mut first = Box::pin(runtime.try_verify_password("probe", hash));
        let mut second = Box::pin(runtime.try_verify_password("probe", hash));
        let mut probe = Box::pin(runtime.try_verify_password("probe", hash));
        let busy = loop {
            // Drive both placeholders into permit-holding state; the results
            // are re-confirmed in the synchronous window below.
            let _ = futures::poll!(first.as_mut());
            let _ = futures::poll!(second.as_mut());

            // Synchronous window: re-confirm both permits are still held and
            // probe Busy without any await in between, so the only way the
            // pool drains here is an Argon2 job completing inside this
            // microsecond-scale sequence.
            if !futures::poll!(first.as_mut()).is_pending()
                || !futures::poll!(second.as_mut()).is_pending()
            {
                // A suspension longer than one Argon2 verification released a
                // permit: rebuild the placeholders instead of asserting
                // against stale saturation.
                first = Box::pin(runtime.try_verify_password("probe", hash));
                second = Box::pin(runtime.try_verify_password("probe", hash));
                continue;
            }

            match futures::poll!(probe.as_mut()) {
                Poll::Ready(Err(aster_forge_auth::PasswordWorkError::Busy)) => break true,
                other => {
                    // The probe slipped in and holds a permit (`Pending`) or
                    // already finished (`Ready(Ok)`). Drain it so its job
                    // releases the permit before rebuilding saturation.
                    if matches!(other, Poll::Pending) {
                        let _ = probe.as_mut().await;
                    }
                    first = Box::pin(runtime.try_verify_password("probe", hash));
                    second = Box::pin(runtime.try_verify_password("probe", hash));
                    probe = Box::pin(runtime.try_verify_password("probe", hash));
                }
            }
        };
        assert!(busy, "saturated pool must reject try_verify immediately");

        // A normal hash queues instead of failing.
        let mut third = Box::pin(runtime.hash_password("queued-password"));
        assert!(futures::poll!(third.as_mut()).is_pending());

        assert!(!first.await.unwrap().is_valid);
        assert!(!second.await.unwrap().is_valid);
        assert!(
            third
                .await
                .unwrap()
                .as_str()
                .starts_with("$argon2id$v=19$m=65536,t=3,p=4$")
        );
    }
}
