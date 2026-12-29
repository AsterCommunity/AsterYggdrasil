//! Invitations through Forge's account flows (AsterForge #747): an administrator invites an
//! address, Forge mails the link (the only place it goes), and accepting it creates the account
//! with the address proven. Yggdrasil keeps who may invite (any administrator: the route's guard
//! and `may_administer_in`), the address rules (checked before an issue and before an
//! acceptance), the new account's profile row, and that invitations need mail delivery.

use aster_forge_api::{CursorPage, DateTimeIdCursor, PageLimit};
use aster_forge_auth::AuthConnection;
use aster_forge_auth::accounts::lifecycle::invitation::State;
use aster_forge_auth::accounts::{Invitation, InvitationId};
use aster_forge_auth::flows::{InvitationAcceptance, InvitationIssue, InvitationRevoke};
use aster_forge_auth::sessions::Actor;
use aster_forge_db::transaction::{with_transaction, with_transaction_effects};
use aster_forge_utils::url::RequestOrigin;
use aster_forge_validation::email::NormalizedEmail;
use aster_yggdrasil_model::types::user::{UserInvitationStatus, UserRole};
use chrono::{DateTime, Utc};
use serde::Serialize;
#[cfg(all(debug_assertions, feature = "openapi"))]
use utoipa::ToSchema;

use crate::api::error_code::AsterErrorCode;
use crate::db::repository::account_profile_repo::{self, NewAccountProfile};
use crate::errors::{AsterError, Result};
use crate::runtime::accounts::USERNAME_POLICY;
use crate::runtime::{MailRuntimeState, SharedRuntimeState};
use aster_forge_mail::MailOutboxWake;

use crate::services::auth::local;
use crate::services::ops::audit::AuditRequestInfo;

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
/// Administrator-facing view of an invitation. Its link is never shown: only the invitee's mail
/// carries it.
pub struct AdminUserInvitationInfo {
    /// Invitation record identifier.
    pub id: i64,
    /// Invited address; `None` once accepted (the account has the address then).
    pub email: Option<String>,
    /// Lifecycle status (`pending`, `accepted`, `expired` or `revoked`).
    pub status: UserInvitationStatus,
    /// Administrator who issued the invitation; `None` when the server's command line did, or
    /// the administrator's account is gone.
    pub invited_by: Option<i64>,
    /// Account created by accepting the invitation, once accepted.
    pub accepted_user_id: Option<i64>,
    #[cfg_attr(all(debug_assertions, feature = "openapi"), schema(value_type = String))]
    /// Time the invitation was issued.
    pub created_at: DateTime<Utc>,
    #[cfg_attr(all(debug_assertions, feature = "openapi"), schema(value_type = String))]
    /// Time the invitation stops being usable.
    pub expires_at: DateTime<Utc>,
    #[cfg_attr(all(debug_assertions, feature = "openapi"), schema(value_type = Option<String>))]
    /// Time the invitation was accepted or revoked; `None` while it runs or after it expired.
    pub ended_at: Option<DateTime<Utc>>,
}

impl From<&Invitation> for AdminUserInvitationInfo {
    fn from(invitation: &Invitation) -> Self {
        Self {
            id: invitation.id().get(),
            email: invitation.email().map(str::to_owned),
            status: status(invitation.state()),
            invited_by: invitation.issued_by().map(aster_forge_auth::AccountId::get),
            accepted_user_id: invitation
                .accepted_account()
                .map(aster_forge_auth::AccountId::get),
            created_at: invitation.issued_at(),
            expires_at: invitation.expires_at(),
            ended_at: invitation.ended_at(),
        }
    }
}

/// The list's status of a stored invitation's state. A stored invitation is never `Absent`.
const fn status(state: State) -> UserInvitationStatus {
    match state {
        State::Pending | State::Absent => UserInvitationStatus::Pending,
        State::Expired => UserInvitationStatus::Expired,
        State::Accepted => UserInvitationStatus::Accepted,
        State::Revoked => UserInvitationStatus::Revoked,
    }
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
/// Minimal invitation details shown to the link's holder before the form.
pub struct PublicUserInvitationInfo {
    /// Email address the invitation was issued for; fixed at acceptance.
    pub email: String,
    #[cfg_attr(all(debug_assertions, feature = "openapi"), schema(value_type = String))]
    /// Time the invitation stops being usable.
    pub expires_at: DateTime<Utc>,
}

fn link_not_valid() -> AsterError {
    AsterError::validation_error_code(
        AsterErrorCode::AuthLinkNotValid,
        "the link is not valid any more",
    )
}

fn email_exists() -> AsterError {
    AsterError::validation_error_code(AsterErrorCode::AuthEmailExists, "email already in use")
}

fn sign_in_again() -> AsterError {
    AsterError::auth_unauthorized_code(
        AsterErrorCode::AuthSignInAgain,
        "sign in again to manage invitations",
    )
}

/// Invites `email`, `actor` acting: any pending invitation to the address is revoked, and the
/// new one's link is mailed to the address and nowhere else. The address must pass the local
/// email policy, and mail delivery and a public site URL must be configured: an invitation is
/// only a mailed link.
///
/// # Errors
///
/// 503 while the server cannot mail the link: `mail.not_configured` without mail delivery,
/// `config.public_site_url_required` without a public site URL; a malformed or refused address; `auth.email_exists` for an
/// address a live account has; 429 while the address's invitation mails are used up;
/// `auth.sign_in_again` when the administrator's session ended; 403 for a refusal.
pub async fn issue_invitation<S>(
    state: &S,
    actor: Actor<'_>,
    email: &str,
    origin: &RequestOrigin,
    info: &AuditRequestInfo,
) -> Result<AdminUserInvitationInfo>
where
    S: SharedRuntimeState + MailRuntimeState,
{
    if !state.runtime_config().mail_settings().is_configured() {
        return Err(AsterError::mail_not_configured(
            "configure mail delivery before inviting: an invitation is only a mail",
        ));
    }
    // A missing piece of the server's mail setup answers as a missing mail configuration does
    // (`mail.not_configured`, 503, as before the adoption), with its own code.
    if state
        .runtime_config()
        .public_site_origins()
        .as_slice()
        .is_empty()
    {
        return Err(AsterError::service_unavailable_code(
            AsterErrorCode::ConfigPublicSiteUrlRequired,
            "configure public_site_url before inviting: the invitation's link points at it",
        ));
    }
    let email = NormalizedEmail::parse(email.trim()).map_err(|_| {
        tracing::debug!(
            field = "email",
            reason = "invalid",
            "user invitation issue input rejected"
        );
        AsterError::validation_error_code(
            AsterErrorCode::AuthEmailInvalid,
            "email address is invalid",
        )
    })?;
    if let Err(error) = state
        .runtime_config()
        .local_email_policy()
        .check(email.as_str())
    {
        tracing::debug!(
            reason = "email_policy_refused",
            "user invitation issue rejected"
        );
        return Err(error);
    }
    let flows = state.accounts().flows();
    // An address with an account keeps the allowance slot its issue took, and a refusal keeps
    // its audit: both commit before the answer. The transaction records no product effects: its
    // effects are the mail wake, which the invitation's enqueue arms and the boundary notifies
    // for a commit that may have happened.
    let issued = with_transaction_effects(
        &AuthConnection::new(state.writer_db()),
        MailOutboxWake::new(state.mail_outbox_wakeup().clone()),
        async |auth, wake| -> Result<InvitationIssue> {
            Ok(flows
                .issue_invitation_in(auth, &actor, &email, origin, info, wake)
                .await?)
        },
    )
    .await?;
    match issued {
        InvitationIssue::Issued(invitation) => {
            let info = AdminUserInvitationInfo::from(&invitation);
            tracing::debug!(invitation_id = info.id, "user invitation issued");
            Ok(info)
        }
        InvitationIssue::EmailTaken => {
            tracing::debug!(reason = "email_taken", "user invitation issue rejected");
            Err(email_exists())
        }
        InvitationIssue::AllowanceUsedUp { retry_after } => {
            tracing::debug!(
                reason = "allowance_used_up",
                "user invitation issue rejected"
            );
            Err(AsterError::rate_limited(format!(
                "this address received its invitation mails for now; retry in {} seconds",
                retry_after.as_secs().max(1)
            )))
        }
        InvitationIssue::SignInAgain => {
            tracing::debug!(reason = "sign_in_again", "user invitation issue rejected");
            Err(sign_in_again())
        }
        // Yggdrasil's hook lets any administrator invite (the route's guard decides who is one),
        // so this answers only a future rule.
        InvitationIssue::Refused => {
            tracing::debug!(reason = "refused", "user invitation issue rejected");
            Err(AsterError::auth_forbidden_code(
                AsterErrorCode::UserInvitationIssueRefused,
                "the invitation was refused",
            ))
        }
    }
}

/// A page of invitations, newest first, each judged as the page is read (a pending one past its
/// expiry is expired). No invitation's link is ever listed.
///
/// # Errors
///
/// The store's error.
pub async fn list_invitations<S>(
    state: &S,
    limit: PageLimit,
    cursor: Option<(DateTime<Utc>, i64)>,
) -> Result<CursorPage<AdminUserInvitationInfo, DateTimeIdCursor>>
where
    S: SharedRuntimeState,
{
    let cursor = cursor.map(|(value, id)| DateTimeIdCursor { value, id });
    let page = state
        .accounts()
        .accounts()
        .invitation_page(limit, cursor.as_ref())
        .await?;
    Ok(CursorPage::new(
        page.items
            .iter()
            .map(AdminUserInvitationInfo::from)
            .collect(),
        page.total,
        page.limit,
        page.next_cursor,
    ))
}

/// Revokes the pending invitation `id`, `actor` acting: its link stops working.
///
/// # Errors
///
/// 404 for an unknown invitation; a validation error naming the status of one that is not
/// pending; `auth.sign_in_again` when the administrator's session ended.
pub async fn revoke_invitation<S>(
    state: &S,
    actor: Actor<'_>,
    id: i64,
) -> Result<AdminUserInvitationInfo>
where
    S: SharedRuntimeState,
{
    let flows = state.accounts().flows();
    let revoked = with_transaction(
        &AuthConnection::new(state.writer_db()),
        async |auth| -> Result<InvitationRevoke> {
            Ok(flows
                .revoke_invitation_in(auth, &actor, InvitationId::new(id))
                .await?)
        },
    )
    .await?;
    match revoked {
        InvitationRevoke::Revoked(invitation) => {
            tracing::debug!(invitation_id = id, "user invitation revoked");
            Ok(AdminUserInvitationInfo::from(&invitation))
        }
        InvitationRevoke::NotPending(invitation) => {
            tracing::debug!(
                invitation_id = id,
                reason = "not_pending",
                "user invitation revoke rejected"
            );
            Err(AsterError::validation_error_code(
                AsterErrorCode::UserInvitationNotPending,
                format!(
                    "the invitation is not pending: it is {}",
                    invitation.state().as_str()
                ),
            ))
        }
        InvitationRevoke::NotFound => {
            tracing::debug!(
                invitation_id = id,
                reason = "not_found",
                "user invitation revoke rejected"
            );
            Err(AsterError::record_not_found_code(
                AsterErrorCode::UserInvitationNotFound,
                format!("invitation #{id}"),
            ))
        }
        InvitationRevoke::SignInAgain => {
            tracing::debug!(
                invitation_id = id,
                reason = "sign_in_again",
                "user invitation revoke rejected"
            );
            Err(sign_in_again())
        }
    }
}

/// What the invitation page shows before its form: the invited address and when the invitation
/// ends. One answer for every link that does not work any more (unknown, expired, accepted or
/// revoked).
///
/// # Errors
///
/// `auth.link_not_valid`; the local email policy's refusal of the invited address.
pub async fn find_public_invitation<S>(state: &S, token: &str) -> Result<PublicUserInvitationInfo>
where
    S: SharedRuntimeState,
{
    let found = state
        .accounts()
        .flows()
        .find_invitation(token.trim())
        .await?
        .ok_or_else(|| {
            tracing::debug!(reason = "not_found", "public invitation rejected");
            link_not_valid()
        })?;
    if let Err(error) = state
        .runtime_config()
        .local_email_policy()
        .check(found.email())
    {
        tracing::debug!(
            reason = "email_policy_refused",
            "public invitation rejected"
        );
        return Err(error);
    }
    tracing::debug!("public invitation described");
    Ok(PublicUserInvitationInfo {
        email: found.email().to_owned(),
        expires_at: found.expires_at(),
    })
}

/// Accepts the invitation of the link `token`: creates the account `username` with the invited
/// address (proven: only the mail to it carried the link) and `password`, writes its profile
/// row, and returns its id. Forge audits the acceptance.
///
/// # Errors
///
/// `auth.link_not_valid` for a link that does not work any more, also when the invitation ended
/// between the page and the acceptance; a malformed username; the password policy's refusal;
/// the local email policy's refusal; `auth.username_exists` or `auth.email_exists`.
pub async fn accept_invitation<S>(
    state: &S,
    token: &str,
    username: &str,
    password: &str,
    info: &AuditRequestInfo,
) -> Result<i64>
where
    S: SharedRuntimeState,
{
    let username = USERNAME_POLICY.parse(username.trim()).map_err(|_| {
        tracing::debug!(
            field = "username",
            reason = "invalid",
            "invitation accept input rejected"
        );
        AsterError::validation_error_code(
            AsterErrorCode::AuthUsernameInvalid,
            "username must be 4-16 letters, numbers, underscores or hyphens",
        )
    })?;
    // The policy check and Argon2 run before the transaction.
    let password_hash = state
        .accounts()
        .credentials()
        .hash_new_password(password)
        .await
        .map_err(local::new_password_error)?;
    let flows = state.accounts().flows();
    let found = flows.find_invitation(token.trim()).await?.ok_or_else(|| {
        tracing::debug!(reason = "not_found", "invitation accept rejected");
        link_not_valid()
    })?;
    if let Err(error) = state
        .runtime_config()
        .local_email_policy()
        .check(found.email())
    {
        tracing::debug!(
            reason = "email_policy_refused",
            "invitation accept rejected"
        );
        return Err(error);
    }
    let accepted = with_transaction(
        &AuthConnection::new(state.writer_db()),
        async |auth| -> Result<i64> {
            match flows
                .accept_invitation_in(auth, found, &username, &password_hash, info)
                .await?
            {
                InvitationAcceptance::Accepted(created) => {
                    let id = created.account().id().get();
                    account_profile_repo::create(
                        &created.auth().transaction(),
                        NewAccountProfile {
                            id,
                            role: UserRole::User,
                            display_name: None,
                            now: created.locked_at(),
                        },
                    )
                    .await?;
                    Ok(id)
                }
                InvitationAcceptance::UsernameTaken => {
                    tracing::debug!(reason = "username_taken", "invitation accept rejected");
                    Err(AsterError::validation_error_code(
                        AsterErrorCode::AuthUsernameExists,
                        "username already exists",
                    ))
                }
                InvitationAcceptance::EmailTaken => {
                    tracing::debug!(reason = "email_taken", "invitation accept rejected");
                    Err(email_exists())
                }
            }
        },
    )
    .await?;
    tracing::debug!(user_id = accepted, "invitation accepted");
    Ok(accepted)
}
