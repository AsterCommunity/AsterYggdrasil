//! The external sign-in's link page, on Forge's external flows: a signed-in account links the
//! identity of a pending sign-in started in the same browser, or declines it. Nothing is
//! preselected; linking needs a sign-in within the last 10 minutes. The answers that end the
//! sign-in carry the cookie Forge clears, refusals included.

use actix_web::HttpRequest;
use aster_forge_auth::cookies::{Answered, CookieHeaders};
use aster_forge_auth::external::sign_in::{LinkCompletion, NotLinked, ReportedAddress};
use aster_forge_auth::sessions::SessionProof;
use aster_yggdrasil_model::types::external_auth::ExternalAuthProviderKind;
use serde::Serialize;

use super::sign_in::{
    domain_not_allowed, pending_answer, pending_link, provider_unavailable, start_again,
};
use crate::api::error_code::AsterErrorCode;
use crate::errors::{AsterError, Result};
use crate::runtime::SharedRuntimeState;
use crate::services::ops::audit::AuditRequestInfo;

/// What the link page shows about a pending sign-in.
#[derive(Debug, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(utoipa::ToSchema))]
pub struct ExternalLinkDescription {
    /// The provider's kind.
    pub provider_kind: ExternalAuthProviderKind,
    /// The provider's name.
    pub provider_display_name: String,
    /// The provider's icon.
    pub provider_icon_url: Option<String>,
    /// The external account: its login, else its id at the provider.
    pub external_account: String,
    /// The address the provider reported verified, and whether another account here has it.
    pub address: ExternalLinkAddress,
}

/// The address a pending sign-in's provider reported verified, as the link page shows it.
#[derive(Debug, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(utoipa::ToSchema))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ExternalLinkAddress {
    /// The provider reported no verified address.
    None,
    /// No other account here has the address.
    NoOtherAccount {
        /// The address.
        email: String,
    },
    /// Another account here has the address.
    AnotherAccount {
        /// The address.
        email: String,
    },
}

impl From<ReportedAddress> for ExternalLinkAddress {
    fn from(address: ReportedAddress) -> Self {
        match address {
            ReportedAddress::None => Self::None,
            ReportedAddress::NoOtherAccount(email) => Self::NoOtherAccount { email },
            ReportedAddress::AnotherAccount(email) => Self::AnotherAccount { email },
        }
    }
}

/// What linking did.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum ExternalLinkStatus {
    /// Linked: the account got a notice of the new way to sign in.
    Linked,
    /// The identity was linked to this account already (a repeated request).
    AlreadyLinked,
}

/// What the link page shows for the pending sign-in `pending` started in this browser
/// (`cookies`), to the account of the session `by`.
///
/// # Errors
///
/// "Start again" when the session ended or the sign-in is gone, expired or another browser's,
/// and the store's error.
pub async fn describe_link<S: SharedRuntimeState>(
    state: &S,
    by: &SessionProof,
    pending: &str,
    cookies: CookieHeaders<'_>,
) -> Result<ExternalLinkDescription> {
    let link = pending_link(pending)?;
    let description = state
        .accounts()
        .external()
        .describe_link(by, &link, cookies)
        .await?
        .ok_or_else(start_again)?;
    let provider =
        super::providers::find_provider_row(state.writer_db(), description.provider.get()).await?;
    tracing::debug!(provider_id = provider.id, "external link described");
    Ok(ExternalLinkDescription {
        provider_kind: provider.provider_kind,
        provider_display_name: provider.display_name,
        provider_icon_url: provider.icon_url,
        external_account: description.external_account,
        address: description.email.into(),
    })
}

/// Links the identity of the pending sign-in `pending` (this browser, `cookies`) to the account
/// of the session `by`.
///
/// # Errors
///
/// The outer error is a failure (the stores). The answer's own error is "start again" for a
/// malformed pending sign-in id, "recent sign-in required" when the session signed in more than
/// 10 minutes ago (or the account may no longer sign in), or the reason it was not linked as its
/// error code.
pub async fn complete_link<S: SharedRuntimeState>(
    state: &S,
    req: &HttpRequest,
    by: &SessionProof,
    pending: &str,
    cookies: CookieHeaders<'_>,
) -> Result<Answered<Result<ExternalLinkStatus>>> {
    let link = match pending_answer(pending) {
        Ok(link) => link,
        Err(refused) => return Ok(refused),
    };
    let info = AuditRequestInfo::from_request(req);
    let completed = state
        .accounts()
        .external()
        .complete_link(by, &link, cookies, &info)
        .await?;
    let answer = match completed.answer {
        LinkCompletion::Linked => {
            tracing::debug!(outcome = "linked", "external link completed");
            Ok(ExternalLinkStatus::Linked)
        }
        LinkCompletion::AlreadyLinked => {
            tracing::debug!(outcome = "already_linked", "external link completed");
            Ok(ExternalLinkStatus::AlreadyLinked)
        }
        LinkCompletion::SignInAgain => {
            tracing::debug!(reason = "sign_in_again", "external link rejected");
            Err(AsterError::auth_forbidden_code(
                AsterErrorCode::AuthRecentSignInRequired,
                "confirm it's you to link this account",
            ))
        }
        LinkCompletion::NotLinked(reason) => {
            tracing::debug!(reason = not_linked_class(&reason), "external link rejected");
            Err(not_linked(reason))
        }
    };
    Ok(Answered {
        answer,
        cookies: completed.cookies,
    })
}

/// Declines the pending sign-in `pending` started in this browser (`cookies`): nothing links it
/// later.
///
/// # Errors
///
/// The outer error is the store's. The answer's own error is "start again" for a malformed
/// pending sign-in id.
pub async fn decline_link<S: SharedRuntimeState>(
    state: &S,
    pending: &str,
    cookies: CookieHeaders<'_>,
) -> Result<Answered<Result<()>>> {
    let link = match pending_answer(pending) {
        Ok(link) => link,
        Err(refused) => return Ok(refused),
    };
    let Answered {
        answer: (),
        cookies,
    } = state
        .accounts()
        .external()
        .decline_link(&link, cookies)
        .await?;
    tracing::debug!("external link declined");
    Ok(Answered {
        answer: Ok(()),
        cookies,
    })
}

fn not_linked_class(reason: &NotLinked) -> &'static str {
    match reason {
        NotLinked::IdentityTaken => "identity_taken",
        NotLinked::ProviderSlotTaken => "provider_slot_taken",
        NotLinked::ProviderUnavailable => "provider_unavailable",
        NotLinked::DomainNotAllowed => "domain_not_allowed",
        NotLinked::Expired => "expired",
    }
}

fn not_linked(reason: NotLinked) -> AsterError {
    match reason {
        NotLinked::IdentityTaken => AsterError::conflict_code(
            AsterErrorCode::ExternalAuthIdentityConflict,
            "the external account is linked to another account",
        ),
        NotLinked::ProviderSlotTaken => AsterError::conflict_code(
            AsterErrorCode::ExternalAuthIdentityConflict,
            "the account already has an account of this provider linked",
        ),
        NotLinked::ProviderUnavailable => provider_unavailable(),
        NotLinked::DomainNotAllowed => domain_not_allowed(),
        NotLinked::Expired => start_again(),
    }
}
