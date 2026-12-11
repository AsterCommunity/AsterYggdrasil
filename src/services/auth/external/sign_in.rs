//! A sign-in through an external provider on Forge's external flows: the start (the driver's
//! authorization URL and the login flow, bound to the browser by a cookie the route sets) and the
//! callback (the login flow consumed in that browser, the code exchanged with no transaction open,
//! then Forge's decision). An identity already linked signs its account in; a new one creates an
//! account only when the provider vouches for a free address and creation is immediate. An address
//! an account has is never linked by itself: its owner signs in and links on the link page.

use actix_web::HttpRequest;
use aster_forge_auth::external::sign_in::{
    BrowserProofs, ExternalRejection, ExternalSignIn, PendingLink, SignedInHow,
};
use aster_forge_external_auth::provider::default_registry;
use aster_yggdrasil_model::types::external_auth::ExternalAuthProviderKind;
use serde::Serialize;

use super::ExternalAuthCallbackQuery;
use super::normalize::{callback_redirect_uri, normalize_key, normalize_return_path};
use super::provider_config::driver_config;
use crate::api::error_code::AsterErrorCode;
use crate::db::repository::external_auth_provider_repo;
use crate::errors::{AsterError, Result};
use crate::runtime::SharedRuntimeState;
use crate::services::auth::local::{
    AuthTokenBundle, FactorRecheck, RequestClient, issue_panel_session,
};
use crate::services::ops::audit::{self, AuditRequestInfo};

/// A started sign-in: the route sends the browser to `authorization_url` and keeps
/// `browser_secret` in a new sign-in cookie. `Debug` hides the secret.
pub struct ExternalLoginStarted {
    /// Where the browser goes.
    pub authorization_url: String,
    /// The sign-in cookie's value: only this browser continues the sign-in.
    pub browser_secret: String,
}

impl std::fmt::Debug for ExternalLoginStarted {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ExternalLoginStarted")
            .finish_non_exhaustive()
    }
}

/// What a callback ended with.
#[derive(Debug)]
#[expect(
    clippy::large_enum_variant,
    reason = "one outcome per request, moved straight into the response"
)]
pub enum ExternalCallbackOutcome {
    /// Signed in: a new panel session.
    SignedIn {
        /// The session.
        session: AuthTokenBundle,
        /// Where the browser goes after.
        return_path: String,
    },
    /// An account has the address the provider vouches for: its owner signs in, then links the
    /// identity on the link page.
    SignInToLink {
        /// The pending sign-in.
        pending: PendingLink,
    },
    /// The address must be confirmed by mail first (the mail step page).
    VerificationRequired {
        /// The pending sign-in.
        pending: PendingLink,
    },
}

/// How an external sign-in signed the account in, for its audit entry.
#[derive(Serialize)]
struct ExternalLoginAuditDetails<'a> {
    provider_key: &'a str,
    created: bool,
}

/// Starts a sign-in through the enabled provider `kind`/`key`: the driver's authorization URL for
/// this instance's callback, and the login flow Forge keeps for 10 minutes.
///
/// # Errors
///
/// Not found for an unknown provider, forbidden for a disabled one, a validation error for a bad
/// return path or a callback URL that can't be built, and the driver's or store's error.
pub async fn start_login<S: SharedRuntimeState>(
    state: &S,
    req: &HttpRequest,
    kind: ExternalAuthProviderKind,
    key: &str,
    return_path: Option<&str>,
) -> Result<ExternalLoginStarted> {
    let provider = enabled_provider(state, kind, key).await?;
    let return_path = normalize_return_path(return_path)?;
    let redirect_uri = callback_redirect_uri(state, req, provider.provider_kind, &provider.key)?;
    let driver = default_registry().get_driver(provider.provider_kind.into())?;
    let config = driver_config(state.config(), &provider)?;
    let started = state
        .accounts()
        .external()
        .start_login(&config, driver.as_ref(), &redirect_uri, &return_path)
        .await?;
    tracing::debug!(provider_id = provider.id, "external sign-in started");
    Ok(ExternalLoginStarted {
        authorization_url: started.authorization_url,
        browser_secret: started.browser_secret,
    })
}

/// Takes the provider's callback in the browser that started the sign-in (`browser`, its sign-in
/// cookies): consumes the login flow, exchanges the code with the driver, and lets Forge decide.
///
/// # Errors
///
/// The provider's error answer, a missing code or state, an unknown, used, expired or other
/// browser's flow ("start again"), a flow of another provider than the URL names, a rejection
/// (as its error code), and the driver's or store's error.
pub async fn finish_login<S: SharedRuntimeState>(
    state: &S,
    req: &HttpRequest,
    kind: ExternalAuthProviderKind,
    key: &str,
    query: &ExternalAuthCallbackQuery,
    browser: BrowserProofs<'_>,
) -> Result<ExternalCallbackOutcome> {
    if let Some(error) = query.error.as_deref() {
        tracing::debug!(error, "the provider answered the callback with an error");
        return Err(AsterError::auth_forbidden_code(
            AsterErrorCode::ExternalAuthCallbackFailed,
            "the provider did not sign you in",
        ));
    }
    let (Some(code), Some(flow_state)) = (query.code.as_deref(), query.state.as_deref()) else {
        return Err(AsterError::validation_error_code(
            AsterErrorCode::ExternalAuthStateInvalid,
            "the callback carries no code or state",
        ));
    };
    let external = state.accounts().external();
    let Some(callback) = external.begin_callback(flow_state, browser).await? else {
        return Err(start_again());
    };
    let provider =
        external_auth_provider_repo::find_by_id(state.writer_db(), callback.provider().get())
            .await?;
    if provider.provider_kind != kind || provider.key != normalize_key(key)? {
        return Err(AsterError::validation_error_code(
            AsterErrorCode::ExternalAuthStateInvalid,
            "the callback names another provider than the sign-in started with",
        ));
    }
    let driver = default_registry().get_driver(provider.provider_kind.into())?;
    let config = driver_config(state.config(), &provider)?;
    let profile = driver
        .exchange_callback(&config, callback.exchange(code.to_owned()))
        .await?;
    let info = AuditRequestInfo::from_request(state, req);
    match external.finish_callback(callback, &profile, &info).await? {
        ExternalSignIn::SignedIn {
            first_factor,
            how,
            return_path,
        } => {
            let session = issue_panel_session(
                state,
                &first_factor,
                FactorRecheck::Nothing,
                &RequestClient::of(state, req),
            )
            .await?
            .ok_or_else(|| AsterError::auth_invalid_credentials("invalid credentials"))?;
            audit::log(
                state,
                &audit::AuditContext::from_request(state, req, session.user.id),
                audit::AuditAction::UserExternalAuthLogin,
                audit::AuditEntityType::AuthSession,
                None,
                Some(&session.user.username),
                audit::details(ExternalLoginAuditDetails {
                    provider_key: &provider.key,
                    created: how == SignedInHow::Created,
                }),
            )
            .await;
            Ok(ExternalCallbackOutcome::SignedIn {
                session,
                return_path,
            })
        }
        ExternalSignIn::SignInToLink { link, .. } => {
            Ok(ExternalCallbackOutcome::SignInToLink { pending: link })
        }
        ExternalSignIn::VerificationRequired { link, .. } => {
            Ok(ExternalCallbackOutcome::VerificationRequired { pending: link })
        }
        ExternalSignIn::Rejected(rejection) => Err(rejected(rejection)),
    }
}

/// The provider `kind`/`key`, enabled.
async fn enabled_provider<S: SharedRuntimeState>(
    state: &S,
    kind: ExternalAuthProviderKind,
    key: &str,
) -> Result<aster_yggdrasil_model::entities::external_auth_provider::Model> {
    let key = normalize_key(key)?;
    let provider = external_auth_provider_repo::find_by_kind_key(state.writer_db(), kind, &key)
        .await?
        .ok_or_else(|| {
            AsterError::record_not_found_code(
                AsterErrorCode::ExternalAuthProviderNotFound,
                format!("external auth provider '{}:{key}'", kind.as_str()),
            )
        })?;
    if !provider.enabled {
        return Err(provider_unavailable());
    }
    Ok(provider)
}

/// The pending sign-in id a browser brought back.
///
/// # Errors
///
/// "Start again" when it isn't one.
pub(super) fn pending_link(value: &str) -> Result<PendingLink> {
    PendingLink::parse(value.trim()).ok_or_else(start_again)
}

/// The sign-in is gone, expired, used or another browser's.
pub(super) fn start_again() -> AsterError {
    AsterError::validation_error_code(
        AsterErrorCode::ExternalAuthStateExpired,
        "the sign-in is no longer valid; start again",
    )
}

/// The provider is gone or off.
pub(super) fn provider_unavailable() -> AsterError {
    AsterError::auth_forbidden_code(
        AsterErrorCode::ExternalAuthProviderDisabled,
        "external auth provider is disabled",
    )
}

/// The address is outside the provider's domain list.
pub(super) fn domain_not_allowed() -> AsterError {
    AsterError::auth_forbidden_code(
        AsterErrorCode::AuthEmailNotAllowlisted,
        "the address is not allowed for this provider",
    )
}

/// The instance takes no new accounts.
pub(super) fn registration_closed() -> AsterError {
    AsterError::auth_forbidden_code(
        AsterErrorCode::AuthRegistrationDisabled,
        "registration is closed",
    )
}

/// No free username came of the provider's claims.
pub(super) fn try_again() -> AsterError {
    AsterError::conflict_code(
        AsterErrorCode::ExternalAuthCallbackFailed,
        "no free username was found; try again",
    )
}

fn rejected(rejection: ExternalRejection) -> AsterError {
    match rejection {
        ExternalRejection::ProviderUnavailable => provider_unavailable(),
        ExternalRejection::DomainNotAllowed => domain_not_allowed(),
        ExternalRejection::LinkedThroughAnotherProvider => AsterError::conflict_code(
            AsterErrorCode::ExternalAuthIdentityConflict,
            "the identity is linked through another provider",
        ),
        // The one answer every sign-in refusal gets.
        ExternalRejection::AccountUnavailable => {
            AsterError::auth_invalid_credentials("invalid credentials")
        }
        ExternalRejection::RegistrationClosed => registration_closed(),
        ExternalRejection::TryAgain => try_again(),
        ExternalRejection::ProviderChanged => start_again(),
    }
}
