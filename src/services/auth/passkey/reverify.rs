//! "Confirm it's you" with a passkey: the login challenge and assertion of the passkey sign-in,
//! for the signed-in account's own passkeys only, completed in place by
//! [`local::confirm_in_place`].

use actix_web::HttpRequest;
use aster_forge_auth::sign_in::{FirstFactor, PasskeyVerification};

use super::login::{
    PasskeyLoginStartResp, serialize_login_options, store_login_challenge, verify_assertion,
};
use super::{
    PasskeyAuthenticationChallenge, build_webauthn, ensure_passkey_login_enabled, new_flow_id,
    webauthn_error,
};
use crate::errors::Result;
use crate::runtime::SharedRuntimeState;
use crate::services::auth::local::{self, FactorRecheck, ReverifyMethod, SignedInUser};

/// Begins a confirmation with a passkey: a discoverable-credential challenge, as the passkey
/// sign-in starts one; the finish accepts only a passkey of the signed-in account. Requires
/// passkey login to be enabled by policy.
///
/// # Errors
///
/// The policy's refusal and the `WebAuthn` configuration's errors.
pub async fn start_reverify(state: &impl SharedRuntimeState) -> Result<PasskeyLoginStartResp> {
    ensure_passkey_login_enabled(state)?;
    let webauthn = build_webauthn(state)?;
    let (mut options, auth_state) = webauthn
        .start_discoverable_authentication()
        .map_err(webauthn_error)?;
    // A modal prompt: the user asked to confirm, there is no autofill to mediate.
    options.mediation = None;
    let flow_id = new_flow_id();
    store_login_challenge(
        state,
        &flow_id,
        &PasskeyAuthenticationChallenge { state: auth_state },
    )
    .await;
    tracing::debug!(flow_id, "started passkey reverify");
    Ok(PasskeyLoginStartResp {
        flow_id,
        public_key: serialize_login_options(&options)?,
    })
}

/// Confirms `user`'s session with the passkey assertion `credential` for the challenge
/// `flow_id`: verified as for the passkey sign-in, then the session is confirmed in place with it
/// (the passkey's row read again under the account's lock; Forge takes only the account's own).
///
/// # Errors
///
/// `401 auth.credentials_failed` for an assertion that does not verify or a passkey of another
/// account, `401 auth.sign_in_again` when the session ended meanwhile, and the database error.
pub async fn finish_reverify(
    state: &impl SharedRuntimeState,
    user: &SignedInUser,
    flow_id: &str,
    credential: serde_json::Value,
    req: &HttpRequest,
) -> Result<()> {
    let asserted = verify_assertion(state, flow_id, credential, req).await?;
    // A passkey of another account is refused by Forge: the confirmation takes only a factor of
    // the locked account (`NoSecondFactors`), answered `401 auth.credentials_failed`.
    local::confirm_in_place(
        state,
        user,
        &FirstFactor::passkey(&asserted.account, PasskeyVerification::UserVerified),
        FactorRecheck::Passkey {
            passkey_id: asserted.passkey_id,
        },
        ReverifyMethod::Passkey {
            passkey_id: asserted.passkey_id,
        },
        req,
    )
    .await?;
    tracing::debug!(
        user_id = user.user().id(),
        passkey_id = asserted.passkey_id,
        "auth passkey reverify completed"
    );
    Ok(())
}
