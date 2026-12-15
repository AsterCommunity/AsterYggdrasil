//! Self-service registration and first-run setup, through Forge's account store and flows.
//!
//! One transaction per registration: the registration sentinel row is locked (so two
//! registrations on an empty instance cannot both become the administrator), Forge's
//! `AccountStore::create` claims the username and inserts the account, and Yggdrasil inserts its
//! profile row in the same transaction. With activation on, the answer is the same whether the
//! address was free or taken ("check your mail"): Forge mails the activation link, or a notice to
//! the owner of the taken address, after the commit. With activation off, a taken username or
//! address is answered at once and the new account signs in.

use std::time::Duration;

use aster_forge_auth::AuthConnection;
use aster_forge_auth::accounts::{Created, NewAccount, NewStanding};
use aster_forge_auth::credentials::PasswordHash;
use aster_forge_auth::flows::{DEFAULT_DELIVERY_DEADLINE, RegistrationMail};
use aster_forge_config::system::{ConfigValue, SystemConfigUpsert};
use aster_forge_db::retry::RetryConfig;
use aster_forge_db::transaction::{with_transaction, with_transaction_retrying};
use aster_forge_validation::email::NormalizedEmail;
use aster_forge_validation::identity::username::Username;
use aster_yggdrasil_model::types::user::UserRole;
use serde::Serialize;
#[cfg(all(debug_assertions, feature = "openapi"))]
use utoipa::ToSchema;

use super::session::AuthTokenBundle;
use crate::api::error_code::AsterErrorCode;
use crate::config::auth_runtime::{AUTH_ALLOW_USER_REGISTRATION, RuntimeAuthPolicy};
use crate::config::definitions::CONFIG_REGISTRY;
use crate::config::site_url::PUBLIC_SITE_URL;
use crate::db::repository::account_profile_repo::{self, NewAccountProfile};
use crate::errors::{AsterError, Result};
use crate::runtime::accounts::USERNAME_POLICY;
use crate::runtime::{ConfigSyncRuntimeState, SharedRuntimeState};
use crate::services::ops::audit::{self, AuditRequestInfo};
use crate::services::ops::config::runtime::map_config_core_error;
use actix_web::HttpRequest;

/// The terminal state of a self-service registration.
#[derive(Debug)]
#[expect(
    clippy::large_enum_variant,
    reason = "one outcome per request, moved straight into the response"
)]
pub enum RegisterOutcome {
    /// Activation is off (or this is the instance's first account): the account signed in.
    SignedIn(AuthTokenBundle),
    /// Activation is on: "check your mail". The same answer whether the address was free (the
    /// activation link is on its way) or taken (its owner gets a notice).
    CheckYourMail,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
/// Client-safe registration response; tokens travel in cookies.
pub struct RegisterResponse {
    /// Access token lifetime in seconds; `0` when activation is pending.
    pub expires_in: u64,
    /// Whether the account must confirm the emailed activation link before signing in.
    pub requires_activation: bool,
}

impl RegisterOutcome {
    /// Strips tokens, leaving the client-safe registration response.
    pub fn response(&self) -> RegisterResponse {
        match self {
            Self::SignedIn(bundle) => RegisterResponse {
                expires_in: bundle.expires_in,
                requires_activation: false,
            },
            Self::CheckYourMail => RegisterResponse {
                expires_in: 0,
                requires_activation: true,
            },
        }
    }
}

/// A registration's validated input; the password is checked, then hashed and signed in with
/// by the caller.
struct Registrant {
    username: Username,
    email: NormalizedEmail,
}

impl Registrant {
    fn parse(username: &str, email: &str, password: &str) -> Result<Self> {
        let username = USERNAME_POLICY.parse(username.trim()).map_err(|_| {
            AsterError::validation_error(
                "username must be 4-16 letters, numbers, underscores or hyphens",
            )
        })?;
        let email = NormalizedEmail::parse(email.trim())
            .map_err(|_| AsterError::validation_error("email address is invalid"))?;
        super::validate_password(password)?;
        Ok(Self { username, email })
    }
}

/// What a registration's transaction did.
enum Registered {
    /// The account exists (signed in at once, or awaiting activation with its mail named).
    Created {
        account_id: i64,
        mail: Option<RegistrationMail>,
    },
    /// Activation is on and the address is someone else's: the owner's notice is named.
    AddressTakenHidden(RegistrationMail),
    /// The username is taken (by a live or a deleted account, or a registration's hold).
    UsernameTaken,
    /// Activation is off and the address is someone else's.
    EmailTaken,
}

/// Who a registration creates.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Registration {
    /// First-run setup: only while no account ever existed; an administrator, signed in at once.
    Setup,
    /// Self-service: the instance's first account becomes the administrator; later ones are
    /// users, awaiting activation when `activation` is on.
    SelfService { activation: bool },
}

/// The retry of a registration's transaction: deadlock victims, within the flows' delivery
/// deadline (with a taken address, `create` holds the owner's account under a shared lock that
/// the removal of an expired registration waits for).
fn registration_retry() -> RetryConfig {
    RetryConfig::deadlock().within(Duration::from_secs(DEFAULT_DELIVERY_DEADLINE.as_secs()))
}

/// Runs one registration's transaction: the sentinel lock, the first-account check, Forge's
/// create and the profile row. Returns `None` for a setup on an instance that already had an
/// account.
async fn register_in<S>(
    state: &S,
    registrant: &Registrant,
    password_hash: &PasswordHash,
    registration: Registration,
) -> Result<Option<(Registered, UserRole)>>
where
    S: SharedRuntimeState,
{
    let kernel = state.accounts();
    let (accounts, flows) = (kernel.accounts(), kernel.flows());
    let system_config = state.system_config();
    with_transaction_retrying(
        &AuthConnection::new(state.writer_db()),
        &registration_retry(),
        |attempt| {
            Box::pin(async move {
                let auth = attempt.txn;
                let txn = auth.transaction();
                // The registration sentinel: two registrations on an empty instance serialize
                // here, so only one becomes the administrator.
                let _sentinel = system_config
                    .lock_key_in(&txn, AUTH_ALLOW_USER_REGISTRATION.key())
                    .await?;
                let first = !accounts.any_ever_in(&txn).await?;
                let (role, standing) = match registration {
                    Registration::Setup if !first => return Ok(None),
                    Registration::Setup => (UserRole::Admin, NewStanding::Assumed),
                    Registration::SelfService { .. } if first => {
                        (UserRole::Admin, NewStanding::Assumed)
                    }
                    Registration::SelfService { activation: true } => {
                        (UserRole::User, NewStanding::AwaitingActivation)
                    }
                    Registration::SelfService { activation: false } => {
                        (UserRole::User, NewStanding::Assumed)
                    }
                };
                let new = NewAccount {
                    username: &registrant.username,
                    email: &registrant.email,
                    password: password_hash,
                    standing,
                    must_change_password: false,
                };
                let registered = match accounts.create(auth, new).await? {
                    Created::Held(created) => {
                        let account_id = created.account().id().get();
                        account_profile_repo::create(
                            &created.auth().transaction(),
                            NewAccountProfile {
                                id: account_id,
                                role,
                                display_name: None,
                                now: created.locked_at(),
                            },
                        )
                        .await?;
                        let mail = match standing {
                            NewStanding::AwaitingActivation => {
                                Some(flows.activation_mail(&created)?)
                            }
                            NewStanding::Assumed => None,
                        };
                        Registered::Created { account_id, mail }
                    }
                    Created::UsernameTaken => Registered::UsernameTaken,
                    Created::EmailTaken(taken) => match standing {
                        NewStanding::AwaitingActivation => Registered::AddressTakenHidden(
                            flows.hold_taken_address_in(taken).await?,
                        ),
                        NewStanding::Assumed => Registered::EmailTaken,
                    },
                };
                Ok(Some((registered, role)))
            })
        },
        AsterError::is_retryable_transaction,
    )
    .await
}

/// Reports whether an account ever existed on this instance, so the frontend can choose
/// between first-run setup and sign-in. An account that never activated and was removed still
/// counts: setup never opens again.
pub async fn has_any_user<S>(state: &S) -> Result<bool>
where
    S: SharedRuntimeState,
{
    Ok(state
        .accounts()
        .accounts()
        .any_ever_in(state.reader_db())
        .await?)
}

/// One-time bootstrap: saves the optional `public_site_url`, then creates the first account as
/// an administrator, signs it in and writes a system-setup audit entry.
/// Refused once any account ever existed.
///
/// The site URL goes first, in a transaction of its own: if the account step then fails, setup is
/// not complete and a retry writes the URL again (overwriting it) before creating the account.
pub async fn setup_first_admin<S>(
    state: &S,
    username: &str,
    email: &str,
    password: &str,
    public_site_url: Option<&str>,
    req: &HttpRequest,
) -> Result<AuthTokenBundle>
where
    S: SharedRuntimeState + ConfigSyncRuntimeState,
{
    let registrant = Registrant::parse(username, email, password)?;
    if let Some(origin) = public_site_url
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        save_setup_site_url(state, origin).await?;
    }
    // Argon2 runs before the transaction: the sentinel lock is never held across a hash.
    let password_hash = hash_new_account_password(state, password).await?;
    let Some((registered, _)) =
        register_in(state, &registrant, &password_hash, Registration::Setup).await?
    else {
        return Err(setup_already_completed());
    };
    let account_id = registered_account(registered)?;
    let bundle = sign_in_registered(state, registrant.username.as_str(), password, req).await?;
    audit::log(
        state,
        &audit::AuditContext::from_request(state, req, account_id),
        audit::AuditAction::SystemSetup,
        audit::AuditEntityType::User,
        Some(account_id),
        Some(registrant.username.as_str()),
        None,
    )
    .await;
    Ok(bundle)
}

/// Saves the site URL a setup names, before the first account exists: under the registration
/// sentinel and only while no account ever existed, so a completed setup never rewrites it.
/// Idempotent: a setup retried after its account step failed overwrites the saved value.
async fn save_setup_site_url<S>(state: &S, origin: &str) -> Result<()>
where
    S: SharedRuntimeState + ConfigSyncRuntimeState,
{
    let value = CONFIG_REGISTRY.value_to_storage_for_key(
        state.runtime_config().values().as_ref(),
        PUBLIC_SITE_URL.key(),
        &ConfigValue::StringArray(vec![origin.to_owned()]),
    )?;
    let (store, accounts) = (state.system_config(), state.accounts().accounts());
    let saved = with_transaction(state.writer_db(), async |txn| {
        let _sentinel = store
            .lock_key_in(txn, AUTH_ALLOW_USER_REGISTRATION.key())
            .await?;
        if accounts.any_ever_in(txn).await? {
            return Err(setup_already_completed());
        }
        let upsert = SystemConfigUpsert {
            value,
            visibility: None,
            sensitivity: None,
            updated_by: None,
        };
        Ok(store.upsert_in(txn, upsert).await?)
    })
    .await?;
    state.runtime_config().values().apply(saved.clone());
    state
        .config_sync()
        .publish_reload([saved.key])
        .await
        .map_err(map_config_core_error)
}

/// Self-service registration under `policy`, the reading the route checked the request's source
/// with. The instance's first account becomes the administrator and signs in; later ones are
/// users. With activation on they await the mailed link, and the answer does
/// not tell a taken address from a free one.
pub async fn register<S>(
    state: &S,
    policy: RuntimeAuthPolicy,
    username: &str,
    email: &str,
    password: &str,
    req: &HttpRequest,
) -> Result<RegisterOutcome>
where
    S: SharedRuntimeState,
{
    if !policy.allow_user_registration {
        return Err(AsterError::auth_forbidden_code(
            AsterErrorCode::AuthRegistrationDisabled,
            "registration is disabled",
        ));
    }
    let registrant = Registrant::parse(username, email, password)?;
    state
        .runtime_config()
        .local_email_policy()
        .check(registrant.email.as_str())?;
    let password_hash = hash_new_account_password(state, password).await?;
    let registration = Registration::SelfService {
        activation: policy.register_activation_enabled,
    };
    let (registered, _) = register_in(state, &registrant, &password_hash, registration)
        .await?
        .ok_or_else(|| AsterError::internal_error("self-service registration has no refusal"))?;
    let info = AuditRequestInfo::from_request(state, req);
    let flows = state.accounts().flows();
    match registered {
        Registered::Created {
            account_id,
            mail: Some(mail),
        } => {
            flows.queue_registration_mail(mail, info.clone());
            audit_registration(state, &info, account_id, registrant.username.as_str()).await;
            Ok(RegisterOutcome::CheckYourMail)
        }
        Registered::Created {
            account_id,
            mail: None,
        } => {
            audit_registration(state, &info, account_id, registrant.username.as_str()).await;
            let bundle =
                sign_in_registered(state, registrant.username.as_str(), password, req).await?;
            Ok(RegisterOutcome::SignedIn(bundle))
        }
        Registered::AddressTakenHidden(mail) => {
            flows.queue_registration_mail(mail, info);
            Ok(RegisterOutcome::CheckYourMail)
        }
        Registered::UsernameTaken => Err(AsterError::validation_error_code(
            AsterErrorCode::AuthUsernameExists,
            "username already exists",
        )),
        Registered::EmailTaken => Err(AsterError::validation_error_code(
            AsterErrorCode::AuthEmailExists,
            "email already in use",
        )),
    }
}

/// Hashes the password of an account a registration or an administrator creates, on the
/// kernel's one password hash pool.
pub(crate) async fn hash_new_account_password<S>(state: &S, password: &str) -> Result<PasswordHash>
where
    S: SharedRuntimeState,
{
    state
        .accounts()
        .hasher()
        .hash_password(password)
        .await
        .map_err(|error| AsterError::internal_error(format!("password hashing failed: {error}")))
}

/// Signs a just-created account in with the password it registered with, through the one
/// password sign-in.
// TODO(forge-register-first-factor): Forge adds a `FirstFactor` from a registration; sign in with
// it then, instead of verifying the password a second time.
async fn sign_in_registered<S>(
    state: &S,
    username: &str,
    password: &str,
    req: &HttpRequest,
) -> Result<AuthTokenBundle>
where
    S: SharedRuntimeState,
{
    match super::sign_in::sign_in_with_password(state, username, password, req).await? {
        super::sign_in::PasswordSignIn::SignedIn(bundle) => Ok(bundle),
        super::sign_in::PasswordSignIn::Backoff {
            retry_after_seconds,
        } => Err(AsterError::rate_limited(format!(
            "too many attempts; retry in {retry_after_seconds} seconds"
        ))),
    }
}

fn setup_already_completed() -> AsterError {
    AsterError::validation_error_code(
        AsterErrorCode::AuthSetupAlreadyCompleted,
        "system is already initialized",
    )
}

/// The account a setup created: a setup asks for an assumed standing, so it is never hidden.
fn registered_account(registered: Registered) -> Result<i64> {
    match registered {
        Registered::Created { account_id, .. } => Ok(account_id),
        Registered::UsernameTaken | Registered::EmailTaken | Registered::AddressTakenHidden(_) => {
            Err(setup_already_completed())
        }
    }
}

async fn audit_registration<S>(state: &S, info: &AuditRequestInfo, account_id: i64, username: &str)
where
    S: SharedRuntimeState,
{
    audit::log(
        state,
        &info.to_context(account_id),
        audit::AuditAction::UserRegister,
        audit::AuditEntityType::User,
        Some(account_id),
        Some(username),
        None,
    )
    .await;
}
