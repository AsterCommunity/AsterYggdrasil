use actix_web::HttpRequest;

use crate::db::repository::{
    external_auth_email_verification_flow_repo, external_auth_provider_repo, user_repo,
};
use crate::errors::{AsterError, Result};
use crate::runtime::{ClockRuntimeState, SharedRuntimeState};
use crate::services::auth::local;
use aster_forge_db::lock::Locked;
use aster_forge_db::transaction::InTransaction;
use aster_yggdrasil_model::entities::user;

use super::binding::{RecoveryBrowserProof, ensure_initiating_browser};
use super::normalize::{email_domain_allowed, normalize_flow_token};
use super::resolution::{
    claims_with_verified_local_email, claims_without_provider_email,
    link_external_auth_identity_to_authenticated_user,
};
use super::{ExternalAuthPasswordLinkRequest, ExternalAuthPasswordLinkResult};
use aster_forge_crypto::TokenHash;

const DUMMY_PASSWORD_HASH: &str = "$argon2id$v=19$m=19456,t=2,p=1$c29tZXNhbHRmb3JkdW1teQ$uLpdZ2ciOQUUMGrye7Tyvz/vZ/saqtJiqQBvovmG6ms";

/// Links the pending external identity carried by `input.flow_token` to an
/// existing local account, authenticated by identifier + password, and signs
/// the account in.
///
/// The request must come from the browser that started the flow. Unknown
/// identifiers verify against a dummy Argon2 hash so response timing does not
/// reveal account existence. The password only authenticates the account; the
/// identity link is created in the same transaction that issues the account's
/// session, after the account, the flow and the provider are locked and
/// rechecked, so the link exists exactly when that sign-in succeeds, and the
/// flow is consumed exactly once.
pub async fn link_with_password(
    state: &impl SharedRuntimeState,
    input: ExternalAuthPasswordLinkRequest,
    browser_proof: Option<&RecoveryBrowserProof>,
    req: &HttpRequest,
) -> Result<ExternalAuthPasswordLinkResult> {
    let flow_token = normalize_flow_token(&input.flow_token)?;
    let identifier = input.identifier.trim();
    if identifier.is_empty() {
        return Err(AsterError::validation_error("identifier is required"));
    }
    if input.password.is_empty() {
        return Err(AsterError::validation_error("password is required"));
    }

    // Only filters the lookup: the completion below rechecks expiry and consumption on the
    // locked flow, with a reading taken after its locks.
    let now = crate::runtime::clock::read_time(state.clock())?;
    let flow_token_hash = TokenHash::of(&flow_token);
    let flow = external_auth_email_verification_flow_repo::find_active_by_flow_token_hash(
        state.writer_db(),
        flow_token_hash.as_str(),
        now,
    )
    .await?
    .ok_or_else(|| {
        AsterError::contact_verification_invalid("external auth email verification flow is invalid")
    })?;
    let browser_proof = ensure_initiating_browser(&flow, browser_proof)?;
    let provider =
        external_auth_provider_repo::find_by_id(state.writer_db(), flow.provider_id).await?;
    if !provider.enabled {
        return Err(AsterError::auth_forbidden(
            "external auth provider is disabled",
        ));
    }

    let user = local::shared::find_user_by_identifier(state.writer_db(), identifier).await?;
    let password_hash = user
        .as_ref()
        .map(|user| user.password_hash.as_str())
        .unwrap_or(DUMMY_PASSWORD_HASH);
    if !crate::services::auth::local::verify_user_password(state, &input.password, password_hash)
        .await?
    {
        return Err(AsterError::auth_invalid_credentials("invalid credentials"));
    }
    let Some(user) = user else {
        return Err(AsterError::auth_invalid_credentials("invalid credentials"));
    };
    if !user.status.is_active() {
        return Err(AsterError::auth_forbidden("account is disabled"));
    }
    if !local::is_email_verified(&user) {
        return Err(AsterError::auth_pending_activation(
            "account pending activation",
        ));
    }

    let pending = PendingLink {
        flow_id: flow.id,
        flow_token_hash,
        browser_proof,
    };
    let session = aster_forge_db::transaction::with_transaction(
        state.writer_db(),
        async |txn| -> Result<local::AuthTokenBundle> {
            let account = lock_authenticated_account(txn, &user).await?;
            complete_pending_link(txn, state, &pending, &account).await?;
            local::issue_tokens_for_user(state, txn, account.into_row(), req).await
        },
    )
    .await?;
    Ok(ExternalAuthPasswordLinkResult {
        session,
        return_path: flow
            .return_path
            .unwrap_or_else(super::normalize::default_return_path),
    })
}

/// A recovery flow whose identity waits for its account's sign-in. Holds the
/// flow token hash the request looked the flow up by and the proof it
/// presented, so the completion rechecks both on the locked row.
struct PendingLink<'a> {
    flow_id: i64,
    flow_token_hash: TokenHash,
    browser_proof: &'a RecoveryBrowserProof,
}

/// Locks the account the password authenticated and refuses if it changed
/// since: disabled, unverified, or its sessions were revoked (password change,
/// admin action) between the password check and this transaction.
async fn lock_authenticated_account<'t, C: InTransaction>(
    txn: &'t C,
    authenticated: &user::Model,
) -> Result<Locked<'t, user::Model>> {
    let account = user_repo::lock_by_id(txn, authenticated.id)
        .await?
        .ok_or_else(|| AsterError::auth_invalid_credentials("invalid credentials"))?;
    if account.session_version != authenticated.session_version
        || !account.status.is_active()
        || !local::is_email_verified(&account)
    {
        return Err(AsterError::auth_forbidden(
            "account changed during sign-in; sign in again",
        ));
    }
    Ok(account)
}

/// Commits a pending link inside the transaction that signs `account` in.
///
/// Runs under the account lock, then locks the flow and the provider (lock
/// order: account, flow, provider, identity) and rechecks everything the link
/// depends on: the flow is still unconsumed and unexpired, still under the
/// flow token the request used and bound to the presented browser; the
/// provider is still enabled and allows the account's email domain; when the
/// flow carries a verified target address, it is still this account's
/// address; and the identity is not owned by another account. The flow is
/// consumed by a guarded update, so a replay or a concurrent second completion
/// fails and rolls its transaction back.
async fn complete_pending_link<C: InTransaction>(
    txn: &C,
    state: &impl ClockRuntimeState,
    pending: &PendingLink<'_>,
    account: &user::Model,
) -> Result<()> {
    let flow = external_auth_email_verification_flow_repo::lock_by_id(txn, pending.flow_id)
        .await?
        .ok_or_else(flow_already_used)?;
    // Where a completion waits while another transaction holds the provider row.
    aster_forge_db::pause_point!("external_auth.pending_link.before_provider_lock");
    let provider = external_auth_provider_repo::lock_by_id(txn, flow.provider_id).await?;
    // Read the clock after the last lock (the provider's; the flow lock is the
    // witness): a flow that expired while this transaction waited, or that a
    // completion committed meanwhile, is seen as such.
    let now = state.clock().now(&flow)?;
    if flow.consumed_at.is_some() || flow.expires_at <= now {
        return Err(flow_already_used());
    }
    // A confirm may have replaced the flow token after the request looked the flow up.
    if pending.flow_token_hash != flow.flow_token_hash.as_str() {
        return Err(AsterError::contact_verification_invalid(
            "external auth recovery flow moved to a newer link",
        ));
    }
    ensure_initiating_browser(&flow, Some(pending.browser_proof))?;
    let provider = provider
        .filter(|provider| provider.enabled)
        .ok_or_else(|| AsterError::auth_forbidden("external auth provider is disabled"))?;
    if !email_domain_allowed(&provider, &account.email)? {
        return Err(AsterError::auth_forbidden(
            "external auth email domain is not allowed for this provider",
        ));
    }
    let claims = match flow.target_email.as_deref() {
        Some(target) => {
            let owner = user_repo::find_by_email(txn, target).await?;
            if owner.is_none_or(|owner| owner.id != account.id) {
                return Err(AsterError::auth_forbidden(
                    "the verified email does not belong to this account",
                ));
            }
            claims_with_verified_local_email(&flow, target)
        }
        None => claims_without_provider_email(&flow),
    };
    link_external_auth_identity_to_authenticated_user(
        txn,
        &provider,
        &claims,
        account.clone(),
        now,
    )
    .await?;
    if !external_auth_email_verification_flow_repo::mark_consumed_if_unused(txn, flow.id, now)
        .await?
    {
        return Err(flow_already_used());
    }
    Ok(())
}

fn flow_already_used() -> AsterError {
    AsterError::contact_verification_invalid("external auth login flow has already been used")
}
