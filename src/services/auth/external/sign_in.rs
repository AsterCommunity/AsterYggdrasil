//! A sign-in through an external provider on Forge's external flows: the start (the driver's
//! authorization URL and the login flow, bound to the browser by Forge's cookie) and the callback
//! (the login flow consumed in that browser, the code exchanged with no transaction open, then
//! Forge's decision). Every answer carries the cookies Forge set or cleared, refusals included:
//! the route copies them onto its response whatever it answers. An identity already linked signs its account in; a new one creates an
//! account only when the provider vouches for a free address and creation is immediate (or after
//! mail confirmation, which counts as immediate while mail delivery is not configured). An address
//! an account has is never linked by itself: its owner signs in and links on the link page. An
//! address that still needs a mailed confirmation is refused as `mail.not_configured` while mail
//! delivery is not configured.

use actix_web::HttpRequest;
use aster_forge_auth::cookies::{Answered, CookieHeaders};
use aster_forge_auth::external::sign_in::{
    ExternalRejection, ExternalSignIn, LoginStart, PendingLink, SignedInHow,
};
use aster_forge_external_auth::provider::default_registry;
use aster_yggdrasil_model::types::external_auth::ExternalAuthProviderKind;
use serde::Serialize;

use super::ExternalAuthCallbackQuery;
use super::normalize::{callback_url, normalize_key, normalize_return_path};
use super::provider_config::driver_config;
use crate::api::error_code::AsterErrorCode;
use crate::db::repository::external_auth_provider_repo;
use crate::errors::{AsterError, Result};
use crate::runtime::SharedRuntimeState;
use crate::services::auth::local::{
    FactorRecheck, PanelSession, RequestClient, issue_panel_session,
};
use crate::services::auth::request::request_origin;
use crate::services::ops::audit::{self, AuditRequestInfo};

/// What a callback ended with.
#[derive(Debug)]
pub enum ExternalCallbackOutcome {
    /// Signed in: a new panel session.
    SignedIn {
        /// The session.
        session: PanelSession,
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
/// this instance's callback, and the login flow Forge keeps for 10 minutes, bound to this browser
/// by the cookie the answer sets.
///
/// # Errors
///
/// Not found for an unknown provider, forbidden for a disabled one, a validation error for a bad
/// return path or while no public origin is configured (the callback URL), and the driver's or
/// store's error.
pub async fn start_login<S: SharedRuntimeState>(
    state: &S,
    req: &HttpRequest,
    kind: ExternalAuthProviderKind,
    key: &str,
    return_path: Option<&str>,
) -> Result<Answered<LoginStart>> {
    let provider = enabled_provider(state, kind, key).await?;
    let return_path = normalize_return_path(return_path)?;
    let redirect_uri = callback_url(state, &request_origin(req)?).ok_or_else(|| {
        AsterError::validation_error_code(
            AsterErrorCode::ExternalAuthCallbackRedirectUriRequired,
            "cannot build external auth callback redirect URI; configure public_site_url",
        )
    })?;
    let driver = default_registry().get_driver(provider.provider_kind.into())?;
    let config = driver_config(state.config(), &provider)?;
    let started = state
        .accounts()
        .external()
        .start_login(&config, driver.as_ref(), &redirect_uri, &return_path)
        .await?;
    tracing::debug!(
        provider_id = provider.id,
        provider_kind = provider.provider_kind.as_str(),
        "external sign-in started"
    );
    Ok(started)
}

/// Takes the callback, the same URL for every provider, in the browser that started the sign-in
/// (`cookies`, the request's): consumes the login flow, which names the provider and the redirect
/// URI the code was issued for, exchanges the code with that provider's driver, and lets Forge
/// decide. The answer's cookies (the sign-in's, cleared once it ended) go onto the response
/// whatever it is, a refusal included.
///
/// # Errors
///
/// The outer error is a failure (the driver, the stores): no cookie changed. The answer's own
/// error is the provider's error answer, a missing code or state, an unknown, used, expired or
/// other browser's flow ("start again"), or a rejection (as its error code).
pub async fn finish_login<S: SharedRuntimeState>(
    state: &S,
    req: &HttpRequest,
    query: &ExternalAuthCallbackQuery,
    cookies: CookieHeaders<'_>,
) -> Result<Answered<Result<ExternalCallbackOutcome>>> {
    let refused = |error| Answered {
        answer: Err(error),
        cookies: Vec::new(),
    };
    if let Some(error) = query.error.as_deref() {
        tracing::debug!(
            reason = "provider_error",
            error_len = error.len(),
            "external sign-in callback rejected"
        );
        return Ok(refused(AsterError::auth_forbidden_code(
            AsterErrorCode::ExternalAuthCallbackFailed,
            "the provider did not sign you in",
        )));
    }
    let (Some(code), Some(flow_state)) = (query.code.as_deref(), query.state.as_deref()) else {
        tracing::debug!(
            reason = "missing_code_or_state",
            "external sign-in callback rejected"
        );
        return Ok(refused(AsterError::validation_error_code(
            AsterErrorCode::ExternalAuthStateInvalid,
            "the callback carries no code or state",
        )));
    };
    let external = state.accounts().external();
    let Answered {
        answer: callback,
        cookies: mut cleared,
    } = external.begin_callback(flow_state, cookies).await?;
    let Some(callback) = callback else {
        tracing::debug!(
            reason = "flow_expired_or_other_browser",
            "external sign-in callback rejected"
        );
        return Ok(Answered {
            answer: Err(start_again()),
            cookies: cleared,
        });
    };
    let provider =
        super::providers::find_provider_row(state.writer_db(), callback.provider().get()).await?;
    let driver = default_registry().get_driver(provider.provider_kind.into())?;
    let config = driver_config(state.config(), &provider)?;
    let started = std::time::Instant::now();
    let exchange = driver
        .exchange_callback(&config, callback.exchange(code.to_owned()))
        .await;
    state.metrics().record_external_operation(
        "external_auth",
        "exchange_callback",
        if exchange.is_ok() {
            "success"
        } else {
            "failure"
        },
        started.elapsed().as_secs_f64(),
    );
    let profile = exchange?;
    let info = AuditRequestInfo::from_request(req);
    let decided = external.finish_callback(callback, &profile, &info).await?;
    cleared.extend(decided.cookies);
    let answer = match decided.answer {
        ExternalSignIn::SignedIn {
            first_factor,
            how,
            return_path,
            checked,
        } => {
            // The provider's redirect is a cross-site navigation, which the source check refuses:
            // the proof is the flow binding's (this browser started the sign-in and brought back
            // its state, once), handed out with the sign-in.
            let session = issue_panel_session(
                state,
                checked,
                &first_factor,
                FactorRecheck::Nothing,
                &RequestClient::of(req)?,
            )
            .await?
            .ok_or_else(|| {
                tracing::debug!(reason = "sign_in_unavailable", "external sign-in rejected");
                AsterError::auth_invalid_credentials("invalid credentials")
            });
            match session {
                Ok(session) => {
                    let created = how == SignedInHow::Created;
                    audit::log(
                        state,
                        &audit::AuditContext::from_request(req, session.account().get()),
                        audit::AuditAction::UserExternalAuthLogin,
                        audit::AuditEntityType::AuthSession,
                        None,
                        Some(session.username()),
                        audit::details(ExternalLoginAuditDetails {
                            provider_key: &provider.key,
                            created,
                        }),
                    )
                    .await;
                    tracing::debug!(
                        provider_id = provider.id,
                        user_id = session.account().get(),
                        created,
                        "external sign-in completed"
                    );
                    Ok(ExternalCallbackOutcome::SignedIn {
                        session,
                        return_path,
                    })
                }
                Err(error) => Err(error),
            }
        }
        ExternalSignIn::SignInToLink { link, .. } => {
            tracing::debug!(
                provider_id = provider.id,
                outcome = "sign_in_to_link",
                "external sign-in completed"
            );
            Ok(ExternalCallbackOutcome::SignInToLink { pending: link })
        }
        // The provider does not vouch for the address, so only the mail step could confirm it;
        // Forge's flows refuse such an answer as `MailUnavailable` while mail delivery is not
        // configured, before a pending sign-in is stored, so this arm only runs with mail.
        ExternalSignIn::VerificationRequired { link, .. } => {
            tracing::debug!(
                provider_id = provider.id,
                outcome = "verification_required",
                "external sign-in completed"
            );
            Ok(ExternalCallbackOutcome::VerificationRequired { pending: link })
        }
        ExternalSignIn::Rejected(rejection) => {
            tracing::debug!(
                provider_id = provider.id,
                reason = external_rejection_class(&rejection),
                "external sign-in rejected"
            );
            Err(rejected(rejection))
        }
    };
    Ok(Answered {
        answer,
        cookies: cleared,
    })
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

/// The pending sign-in `pending` names, or the answer refusing a malformed one ("start again";
/// no cookie changed).
pub(super) fn pending_answer<T>(
    pending: &str,
) -> std::result::Result<PendingLink, Answered<Result<T>>> {
    pending_link(pending).map_err(|error| Answered {
        answer: Err(error),
        cookies: Vec::new(),
    })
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

fn external_rejection_class(rejection: &ExternalRejection) -> &'static str {
    match rejection {
        ExternalRejection::ProviderUnavailable => "provider_unavailable",
        ExternalRejection::DomainNotAllowed => "domain_not_allowed",
        ExternalRejection::LinkedThroughAnotherProvider => "identity_conflict",
        ExternalRejection::AccountUnavailable => "account_unavailable",
        ExternalRejection::RegistrationClosed => "registration_closed",
        ExternalRejection::MailUnavailable => "mail_unavailable",
        ExternalRejection::TryAgain => "try_again",
        ExternalRejection::ProviderChanged => "provider_changed",
        ExternalRejection::LoginExpired => "login_expired",
    }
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
        // Forge refuses a sign-in that needs the mail step while mail delivery is not
        // configured, before a pending sign-in is stored.
        ExternalRejection::MailUnavailable => AsterError::mail_not_configured(
            "configure mail delivery before confirming an email address by mail",
        ),
        ExternalRejection::TryAgain => try_again(),
        ExternalRejection::ProviderChanged | ExternalRejection::LoginExpired => start_again(),
    }
}
