//! Self-service registration and first-run setup, through Forge's account store and flows.
//!
//! One transaction per registration: the registration sentinel row is locked (so two
//! registrations on an empty instance cannot both become the administrator), Forge's
//! `AccountFlows::register_in` claims the username and inserts the account, and Yggdrasil inserts
//! its profile row in the same transaction. With activation on, the answer is the same whether
//! the address was free or taken ("check your mail"): Forge mails the activation link, or a
//! notice to the owner of the taken address, after the commit. With activation off, a taken
//! username or address is answered at once, and the new account signs in with the first factor
//! the registration gave (its password is not verified a second time).

use std::time::Duration;

use aster_forge_auth::AuthConnection;
use aster_forge_auth::browser::SourceChecked;
use aster_forge_auth::credentials::NewPasswordHash;
use aster_forge_auth::flows::{
    AfterRegistration, DEFAULT_DELIVERY_DEADLINE, NewRegistration, NewStanding,
    Registration as ForgeRegistration, RegistrationMail, RequestRefused,
};
use aster_forge_auth::sign_in::FirstFactor;
use aster_forge_config::system::{ConfigValue, SystemConfigUpsert};
use aster_forge_db::retry::RetryConfig;
use aster_forge_db::transaction::{with_transaction, with_transaction_retrying};
use aster_forge_utils::url::RequestOrigin;
use aster_forge_validation::email::NormalizedEmail;
use aster_forge_validation::identity::username::Username;
use aster_yggdrasil_model::types::user::UserRole;
use serde::Serialize;
#[cfg(all(debug_assertions, feature = "openapi"))]
use utoipa::ToSchema;

use super::session::PanelSession;
use super::sign_in::{FactorRecheck, RequestClient};
use crate::api::error_code::AsterErrorCode;
use crate::config::auth_runtime::{AUTH_ALLOW_USER_REGISTRATION, RuntimeAuthPolicy};
use crate::config::definitions::CONFIG_REGISTRY;
use crate::config::mail::MailTemplate;
use crate::config::site_url::PUBLIC_SITE_URL;
use crate::db::repository::account_profile_repo::{self, NewAccountProfile};
use crate::errors::{AsterError, Result};
use crate::runtime::accounts::USERNAME_POLICY;
use crate::runtime::{ConfigSyncRuntimeState, SharedRuntimeState};
use crate::services::auth::request::request_origin;
use crate::services::mail::audit as mail_audit;
use crate::services::ops::audit::{self, AuditRequestInfo};
use crate::services::ops::config::runtime::map_config_core_error;
use actix_web::HttpRequest;

/// The terminal state of a self-service registration.
#[derive(Debug)]
pub enum RegisterOutcome {
    /// Activation is off (or this is the instance's first account): the account signed in.
    SignedIn(PanelSession),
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
            Self::SignedIn(session) => RegisterResponse {
                expires_in: session.response().expires_in,
                requires_activation: false,
            },
            Self::CheckYourMail => RegisterResponse {
                expires_in: 0,
                requires_activation: true,
            },
        }
    }
}

/// A registration's validated input; the verifier's policy checks the password as it hashes it.
struct Registrant {
    username: Username,
    email: NormalizedEmail,
}

impl Registrant {
    fn parse(username: &str, email: &str) -> Result<Self> {
        let username = USERNAME_POLICY.parse(username.trim()).map_err(|_| {
            tracing::debug!(
                field = "username",
                reason = "invalid",
                "auth registration input rejected"
            );
            AsterError::validation_error_code(
                AsterErrorCode::AuthUsernameInvalid,
                "username must be 4-16 letters, numbers, underscores or hyphens",
            )
        })?;
        let email = NormalizedEmail::parse(email.trim()).map_err(|_| {
            tracing::debug!(
                field = "email",
                reason = "invalid",
                "auth registration input rejected"
            );
            AsterError::validation_error_code(
                AsterErrorCode::AuthEmailInvalid,
                "email address is invalid",
            )
        })?;
        Ok(Self { username, email })
    }
}

/// What a registration's transaction did.
enum Registered {
    /// The account exists: awaiting activation with its mail named, or signing in with its
    /// first factor (valid now that the transaction committed).
    Created {
        account_id: i64,
        then: AfterRegistration,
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
/// deadline (with a taken address, `register_in` holds the owner's account under a shared lock
/// that the removal of an expired registration waits for).
fn registration_retry() -> RetryConfig {
    RetryConfig::deadlock().within(Duration::from_secs(DEFAULT_DELIVERY_DEADLINE.as_secs()))
}

/// Runs one registration's transaction: the sentinel lock, the first-account check, Forge's
/// `register_in` and the profile row. Returns `None` for a setup on an instance that already had
/// an account. `request` is the request's origin: an activation link points at the public origin
/// it names.
async fn register_in<S>(
    state: &S,
    registrant: &Registrant,
    password_hash: &NewPasswordHash,
    registration: Registration,
    request: &RequestOrigin,
) -> Result<Option<Registered>>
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
                let new = NewRegistration {
                    username: &registrant.username,
                    email: &registrant.email,
                    password: password_hash,
                    standing,
                    request,
                };
                let registered = match flows.register_in(auth, new).await? {
                    ForgeRegistration::Created { created, then } => {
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
                        Registered::Created { account_id, then }
                    }
                    ForgeRegistration::AddressTaken(mail) => Registered::AddressTakenHidden(mail),
                    ForgeRegistration::EmailTaken => Registered::EmailTaken,
                    ForgeRegistration::UsernameTaken => Registered::UsernameTaken,
                };
                Ok(Some(registered))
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
    checked: SourceChecked,
    username: &str,
    email: &str,
    password: &str,
    public_site_url: Option<&str>,
    req: &HttpRequest,
) -> Result<PanelSession>
where
    S: SharedRuntimeState + ConfigSyncRuntimeState,
{
    let registrant = Registrant::parse(username, email)?;
    let (client, request) = (RequestClient::of(req)?, request_origin(req)?);
    // Argon2 runs before the transaction: the sentinel lock is never held across a hash. A
    // password the policy refuses writes nothing, the site URL included.
    let password_hash = state
        .accounts()
        .credentials()
        .hash_new_password(password)
        .await
        .map_err(super::new_password_error)?;
    if let Some(origin) = public_site_url
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        save_setup_site_url(state, origin).await?;
    }
    let Some(registered) = register_in(
        state,
        &registrant,
        &password_hash,
        Registration::Setup,
        &request,
    )
    .await?
    else {
        tracing::debug!(reason = "already_initialized", "auth setup rejected");
        return Err(setup_already_completed());
    };
    let (account_id, factor) = setup_account(registered)?;
    let session = sign_in_registered(state, checked, &factor, &client).await?;
    tracing::debug!(user_id = account_id, "auth setup first admin completed");
    audit::log(
        state,
        &audit::AuditContext::from_request(req, account_id),
        audit::AuditAction::SystemSetup,
        audit::AuditEntityType::User,
        Some(account_id),
        Some(registrant.username.as_str()),
        None,
    )
    .await;
    Ok(session)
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
/// with: `checked` is its proof when the registration may sign in (activation off, or the
/// instance's first account), `None` when it awaits activation. The instance's first account
/// becomes the administrator and signs in; later ones are users. With activation on they await
/// the mailed link, and the answer does not tell a taken address from a free one.
pub async fn register<S>(
    state: &S,
    policy: RuntimeAuthPolicy,
    checked: Option<SourceChecked>,
    username: &str,
    email: &str,
    password: &str,
    req: &HttpRequest,
) -> Result<RegisterOutcome>
where
    S: SharedRuntimeState,
{
    if !policy.allow_user_registration {
        tracing::debug!(reason = "registration_disabled", "auth register rejected");
        return Err(AsterError::auth_forbidden_code(
            AsterErrorCode::AuthRegistrationDisabled,
            "registration is disabled",
        ));
    }
    let registrant = Registrant::parse(username, email)?;
    state
        .runtime_config()
        .local_email_policy()
        .check(registrant.email.as_str())?;
    let (client, request) = (RequestClient::of(req)?, request_origin(req)?);
    let password_hash = state
        .accounts()
        .credentials()
        .hash_new_password(password)
        .await
        .map_err(super::new_password_error)?;
    if !policy.register_activation_enabled {
        // Deliberate, documented tradeoff — but an operator who never chose it
        // should see that this endpoint now distinguishes taken usernames and
        // addresses (review 2026-12-20 m5).
        tracing::warn!(
            "registration activation is disabled: the register endpoint answers \
             taken usernames and addresses directly, which lets callers probe \
             which accounts exist"
        );
    }
    let registration = Registration::SelfService {
        activation: policy.register_activation_enabled,
    };
    let registered = register_in(state, &registrant, &password_hash, registration, &request)
        .await?
        .ok_or_else(|| AsterError::internal_error("self-service registration has no refusal"))?;
    let info = AuditRequestInfo::from_request(req);
    let flows = state.accounts().flows();
    match registered {
        Registered::Created {
            account_id,
            then: AfterRegistration::Activation(mail),
        } => {
            // Queue the activation mail Forge handed out of the registration (it names the
            // address and the origin the registration fixed): its refusal says the mail was
            // not queued, not that the registration failed — the answer stays "check your
            // mail", and the account recovers through "send the activation mail again". The
            // refusal lands in the audit log as a delivery failure saying why nothing went
            // out (review 2026-12-21 m13; Forge #946 made the queue report it).
            if let Err(refused) = flows.queue_registration_mail(mail, info.clone()) {
                audit_activation_mail_lost(
                    state,
                    &info,
                    account_id,
                    registrant.email.as_str(),
                    &refused,
                )
                .await;
            }
            audit_registration(state, &info, account_id, registrant.username.as_str()).await;
            tracing::debug!(
                user_id = account_id,
                outcome = "awaiting_activation",
                "auth register completed"
            );
            Ok(RegisterOutcome::CheckYourMail)
        }
        Registered::Created {
            account_id,
            then: AfterRegistration::SignIn(factor),
        } => {
            audit_registration(state, &info, account_id, registrant.username.as_str()).await;
            // The route checks the source of every registration that may sign in: one that
            // created an account ever before this one awaits activation (`has_any_user` never
            // goes back), so a sign-in here always has its proof.
            let checked = checked.ok_or_else(|| {
                AsterError::internal_error("a registration signed in without a source check")
            })?;
            let session = sign_in_registered(state, checked, &factor, &client).await?;
            tracing::debug!(
                user_id = session.account().get(),
                outcome = "signed_in",
                "auth register completed"
            );
            Ok(RegisterOutcome::SignedIn(session))
        }
        Registered::AddressTakenHidden(mail) => {
            // Yggdrasil mails no taken-address notice (`admits_in` refuses the flow): queueing
            // it only lets Forge's worker decide the same way. A refusal is a queue or worker
            // condition, not a lost mail, so it is a log line, not a delivery-failure audit.
            if let Err(refused) = flows.queue_registration_mail(mail, info) {
                tracing::warn!(
                    error = %refused,
                    "the taken-address notice was not queued; the registration answer is unchanged"
                );
            }
            tracing::debug!(outcome = "check_your_mail", "auth register completed");
            Ok(RegisterOutcome::CheckYourMail)
        }
        Registered::UsernameTaken => {
            tracing::debug!(reason = "username_taken", "auth register rejected");
            Err(AsterError::validation_error_code(
                AsterErrorCode::AuthUsernameExists,
                "username already exists",
            ))
        }
        Registered::EmailTaken => {
            tracing::debug!(reason = "email_taken", "auth register rejected");
            Err(AsterError::validation_error_code(
                AsterErrorCode::AuthEmailExists,
                "email already in use",
            ))
        }
    }
}

/// Signs a just-registered account in with the first factor its registration gave, once the
/// registration committed: its password is not verified a second time.
async fn sign_in_registered<S>(
    state: &S,
    checked: SourceChecked,
    factor: &FirstFactor,
    client: &RequestClient,
) -> Result<PanelSession>
where
    S: SharedRuntimeState,
{
    // Forge's lock checks the account version the registration created it at.
    super::sign_in::issue_panel_session(state, checked, factor, FactorRecheck::Nothing, client)
        .await?
        .ok_or_else(|| {
            // Disabled or deleted between the registration's commit and its sign-in.
            AsterError::auth_unauthorized_code(
                AsterErrorCode::AuthSignInAgain,
                "the account was created; sign in",
            )
        })
}

fn setup_already_completed() -> AsterError {
    AsterError::validation_error_code(
        AsterErrorCode::AuthSetupAlreadyCompleted,
        "system is already initialized",
    )
}

/// The account a setup created and its first factor: a setup creates an assumed account on an
/// instance that never had one, so neither its name nor its address can be taken.
fn setup_account(registered: Registered) -> Result<(i64, FirstFactor)> {
    match registered {
        Registered::Created {
            account_id,
            then: AfterRegistration::SignIn(factor),
        } => Ok((account_id, factor)),
        Registered::Created {
            then: AfterRegistration::Activation(_),
            ..
        }
        | Registered::AddressTakenHidden(_)
        | Registered::UsernameTaken
        | Registered::EmailTaken => Err(AsterError::internal_error(
            "a setup on an empty instance created no assumed account",
        )),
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

/// Records the activation mail the flows refused to queue: the account waits for "send the
/// activation mail again", and the log says why nothing went out.
async fn audit_activation_mail_lost<S>(
    state: &S,
    info: &AuditRequestInfo,
    account_id: i64,
    email: &str,
    refused: &RequestRefused,
) where
    S: SharedRuntimeState,
{
    mail_audit::log_delivery_failed(
        state,
        mail_audit::MailAuditInput {
            actor_user_id: account_id,
            ip_address: info.ip_address.as_deref(),
            user_agent: info.user_agent.as_deref(),
            to_address: email,
            to_name: None,
            template_code: MailTemplate::RegisterActivation.code().as_str(),
            subject: None,
            outbox_id: None,
            attempt_count: None,
            error: Some(&refused.to_string()),
            correlation_id: None,
        },
    )
    .await;
}
