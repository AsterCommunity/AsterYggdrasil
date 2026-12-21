//! The passkey (discoverable credential) sign-in: its challenge, the assertion's verification —
//! with a signature-counter regression recorded as the security signal it is — and the session
//! it issues. "Confirm it's you" with a passkey runs through the same verification
//! (`super::reverify`).

use crate::db::repository::passkey_repo;
use crate::errors::{AsterError, MapAsterErr, Result};
use crate::runtime::SharedRuntimeState;
use crate::services::auth::local::{self, FactorRecheck, RequestClient};
use crate::services::ops::audit;
use actix_web::HttpRequest;
use aster_forge_auth::accounts::Account;
use aster_forge_auth::browser::SourceChecked;
use aster_forge_auth::sign_in::{FirstFactor, PasskeyVerification};
use aster_forge_cache::CacheExt;
use aster_forge_db::clock::WaitBound;
use aster_forge_utils::numbers::u32_to_i64;
use aster_forge_validation::email::NormalizedEmail;
use serde::Serialize;
use webauthn_rs::prelude::{PublicKeyCredential, RequestChallengeResponse, WebauthnError};

use super::{
    PASSKEY_CHALLENGE_TTL_SECS, PasskeyAuthenticationChallenge, build_webauthn,
    credential_id_to_storage, ensure_passkey_login_enabled, new_flow_id, passkey_from_json,
    passkey_to_json, stored_passkey_credential, user_handle_to_storage, webauthn_error,
};

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(utoipa::ToSchema))]
/// Start of a WebAuthn (discoverable credential) login ceremony.
pub struct PasskeyLoginStartResp {
    /// Flow id correlating the finish call with the cached challenge; the
    /// challenge expires after 300 seconds and is consumed on first finish.
    pub flow_id: String,
    /// `PublicKeyCredentialRequestOptions` JSON for the browser's
    /// `navigator.credentials.get()` call.
    pub public_key: serde_json::Value,
}

#[derive(Debug)]
/// Successful passkey login: the issued session plus which passkey was used,
/// for audit and UI feedback.
pub struct PasskeyLoginResult {
    /// Fresh token pair for the authenticated user.
    pub session: local::PanelSession,
    /// Passkey row that authenticated the user.
    pub passkey_id: i64,
    /// Label of the passkey that authenticated the user.
    pub passkey_name: String,
}

fn login_cache_key(flow_id: &str) -> String {
    format!("external_auth:passkey:login:{flow_id}")
}

pub(super) async fn store_login_challenge(
    state: &impl SharedRuntimeState,
    flow_id: &str,
    challenge: &PasskeyAuthenticationChallenge,
) {
    tracing::debug!(
        flow_id,
        has_identifier = challenge.identifier.is_some(),
        ttl_secs = PASSKEY_CHALLENGE_TTL_SECS,
        "storing passkey login challenge"
    );
    state
        .cache()
        .set(
            &login_cache_key(flow_id),
            challenge,
            Some(PASSKEY_CHALLENGE_TTL_SECS),
        )
        .await;
}

pub(super) async fn take_login_challenge(
    state: &impl SharedRuntimeState,
    flow_id: &str,
) -> Result<PasskeyAuthenticationChallenge> {
    let key = login_cache_key(flow_id);
    tracing::debug!(flow_id, "taking passkey login challenge");
    let challenge: PasskeyAuthenticationChallenge =
        state.cache().take(&key).await.ok_or_else(|| {
            tracing::debug!(flow_id, "passkey login challenge expired or missing");
            AsterError::auth_token_invalid("passkey login challenge expired")
        })?;
    tracing::debug!(
        flow_id,
        has_identifier = challenge.identifier.is_some(),
        "took passkey login challenge"
    );
    Ok(challenge)
}

pub(super) fn serialize_login_options(
    options: &RequestChallengeResponse,
) -> Result<serde_json::Value> {
    serde_json::to_value(options).map_aster_err_ctx(
        "failed to serialize passkey login options",
        AsterError::internal_error,
    )
}

fn parse_login_credential(value: serde_json::Value) -> Result<PublicKeyCredential> {
    serde_json::from_value(value).map_aster_err_ctx(
        "invalid passkey login credential",
        AsterError::validation_error,
    )
}

fn normalize_login_identifier(identifier: Option<&str>) -> Option<String> {
    identifier
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned)
}

/// Whether the passkey's account is the one the sign-in named. Usernames are canonical
/// lowercase ASCII, so a name matches whatever its case. The stored email is normalized at
/// registration and change, so an email identifier is parsed the same way before comparing:
/// a case-mistyped address still matches, and one that cannot parse never does.
fn ensure_login_identifier_matches(account: &Account, identifier: &str) -> Result<()> {
    let matches = if identifier.contains('@') {
        NormalizedEmail::parse(identifier)
            .map(|email| email.into_string() == account.email())
            .unwrap_or(false)
    } else {
        account.username().eq_ignore_ascii_case(identifier)
    };
    if matches {
        Ok(())
    } else {
        Err(AsterError::auth_invalid_credentials(
            "passkey does not match requested identifier",
        ))
    }
}

/// Begins a discoverable-credential login. The optional `identifier`
/// (username or email) pins the finish step to that account; `conditional`
/// keeps browser autofill mediation enabled. Requires passkey login to be
/// enabled by policy.
pub async fn start_login(
    state: &impl SharedRuntimeState,
    identifier: Option<&str>,
    conditional: bool,
) -> Result<PasskeyLoginStartResp> {
    tracing::debug!(
        has_identifier = identifier.is_some_and(|value| !value.trim().is_empty()),
        conditional,
        "starting passkey login"
    );
    ensure_passkey_login_enabled(state)?;
    let webauthn = build_webauthn(state)?;
    let (mut options, auth_state) = webauthn
        .start_discoverable_authentication()
        .map_err(webauthn_error)?;
    let challenge = PasskeyAuthenticationChallenge {
        identifier: normalize_login_identifier(identifier),
        state: auth_state,
    };
    if !conditional {
        options.mediation = None;
    }

    let flow_id = new_flow_id();
    store_login_challenge(state, &flow_id, &challenge).await;
    tracing::debug!(
        flow_id,
        conditional,
        has_identifier = challenge.identifier.is_some(),
        "started passkey login"
    );
    Ok(PasskeyLoginStartResp {
        flow_id,
        public_key: serialize_login_options(&options)?,
    })
}

/// A passkey assertion verified against its challenge: the passkey's account, as read before the
/// assertion was verified, and the passkey.
pub(super) struct AssertedPasskey {
    pub(super) account: Account,
    pub(super) passkey_id: i64,
    pub(super) passkey_name: String,
}

/// Verifies the assertion `credential` for the login challenge `flow_id`: resolves the credential
/// to a stored passkey, enforces the pinned identifier and user verification, and updates the
/// credential's counter/backup state. An assertion whose signature counter fell back or stalled
/// (a possible credential clone) is recorded in the audit log before the standing refusal.
/// Requires passkey login to be enabled by policy.
pub(super) async fn verify_assertion(
    state: &impl SharedRuntimeState,
    flow_id: &str,
    credential: serde_json::Value,
    req: &HttpRequest,
) -> Result<AssertedPasskey> {
    ensure_passkey_login_enabled(state)?;
    let webauthn = build_webauthn(state)?;
    let challenge = take_login_challenge(state, flow_id).await?;
    let credential = parse_login_credential(credential)?;
    let credential_id = credential_id_to_storage(credential.get_credential_id());

    let (user_handle, discovered_credential_id) = webauthn
        .identify_discoverable_authentication(&credential)
        .map_err(webauthn_error)?;
    let discovered_credential_id = credential_id_to_storage(discovered_credential_id);
    if discovered_credential_id != credential_id {
        tracing::debug!(flow_id, "passkey login rejected credential id mismatch");
        return Err(AsterError::auth_invalid_credentials(
            "passkey credential id mismatch",
        ));
    }
    let passkey = passkey_repo::find_by_user_handle_and_credential_id(
        state.writer_db(),
        &user_handle_to_storage(user_handle),
        &credential_id,
    )
    .await?
    .ok_or_else(|| AsterError::auth_invalid_credentials("passkey not found"))?;
    tracing::debug!(
        flow_id,
        passkey_id = passkey.id,
        user_id = passkey.user_id,
        "passkey login credential matched stored passkey"
    );

    // The account as read before the assertion is verified: sessions it ends meanwhile are
    // noticed under the lock.
    let account = state
        .accounts()
        .accounts()
        .find_in(
            state.writer_db(),
            aster_forge_auth::AccountId::new(passkey.user_id),
        )
        .await?
        .ok_or_else(|| AsterError::auth_invalid_credentials("passkey not found"))?;
    if let Some(identifier) = challenge.identifier.as_deref() {
        ensure_login_identifier_matches(&account, identifier)?;
    }
    let mut stored = passkey_from_json(&passkey.credential)?;
    let result =
        match webauthn.finish_discoverable_authentication_v2(&credential, challenge.state, &stored)
        {
            // webauthn-rs refuses an assertion whose signature counter fell back or stalled (a
            // possible clone of the credential) with the same rejection any wrong credential gets;
            // record the refusal as the security signal it is before answering it (review
            // 2026-12-21 m11). The credential stays usable: the verdict is the operator's.
            Err(error @ WebauthnError::CredentialPossibleCompromise) => {
                tracing::warn!(
                    flow_id,
                    passkey_id = passkey.id,
                    user_id = passkey.user_id,
                    stored_sign_count = passkey.sign_count,
                    "passkey assertion rejected: signature counter fell back or stalled, \
                 a possible credential clone"
                );
                audit::log_with_details(
                    state,
                    &audit::AuditContext::from_request(req, passkey.user_id),
                    audit::AuditAction::UserPasskeyCounterRegression,
                    audit::AuditEntityType::Passkey,
                    Some(passkey.id),
                    Some(&passkey.name),
                    || {
                        audit::details(audit::PasskeyAuditDetails {
                            passkey_id: passkey.id,
                            name: Some(&passkey.name),
                            previous_name: None,
                            next_name: None,
                            backup_eligible: None,
                            backed_up: None,
                            sign_count: Some(passkey.sign_count),
                            last_used_at: None,
                        })
                    },
                )
                .await;
                return Err(webauthn_error(error));
            }
            other => other.map_err(webauthn_error)?,
        };
    if !result.user_verified() {
        tracing::debug!(
            flow_id,
            passkey_id = passkey.id,
            "passkey login rejected because user verification was not present"
        );
        return Err(AsterError::auth_invalid_credentials(
            "passkey user verification required",
        ));
    }

    // No lock: one fenced statement; waiting for the row's writers only ages the stamp.
    let now = state
        .clock()
        .now_unlocked(WaitBound::RowLocksOf("a passkey transaction"))?;
    let changed = stored.update_credential(&result).ok_or_else(|| {
        AsterError::auth_invalid_credentials("passkey credential update mismatch")
    })?;
    if changed {
        let credential = stored_passkey_credential(&passkey_to_json(&stored)?)?;
        if !passkey_repo::update_credential_after_auth(
            state.writer_db(),
            passkey.id,
            credential,
            result.backup_eligible(),
            result.backup_state(),
            u32_to_i64(result.counter()),
            now,
        )
        .await?
        {
            return Err(AsterError::auth_invalid_credentials("passkey not found"));
        }
        tracing::debug!(
            flow_id,
            passkey_id = passkey.id,
            "updated passkey credential after login"
        );
    } else if !passkey_repo::touch_last_used(state.writer_db(), passkey.id, now).await? {
        return Err(AsterError::auth_invalid_credentials("passkey not found"));
    } else {
        tracing::debug!(
            flow_id,
            passkey_id = passkey.id,
            "touched passkey last-used timestamp"
        );
    }
    Ok(AssertedPasskey {
        account,
        passkey_id: passkey.id,
        passkey_name: passkey.name,
    })
}

/// Completes a passkey login: verifies the assertion (the pinned identifier, the account's
/// status and activation, user verification, the credential's counter and backup state) and
/// issues a fresh session.
pub async fn finish_login(
    state: &impl SharedRuntimeState,
    flow_id: &str,
    credential: serde_json::Value,
    checked: SourceChecked,
    req: &HttpRequest,
) -> Result<PasskeyLoginResult> {
    tracing::debug!(flow_id, "finishing passkey login");
    let asserted = verify_assertion(state, flow_id, credential, req).await?;

    let session = local::issue_panel_session(
        state,
        checked,
        &FirstFactor::passkey(&asserted.account, PasskeyVerification::UserVerified),
        FactorRecheck::Passkey {
            passkey_id: asserted.passkey_id,
        },
        &RequestClient::of(req)?,
    )
    .await?
    .ok_or_else(|| AsterError::auth_invalid_credentials("invalid credentials"))?;
    tracing::debug!(
        flow_id,
        passkey_id = asserted.passkey_id,
        "finished passkey login"
    );
    Ok(PasskeyLoginResult {
        session,
        passkey_id: asserted.passkey_id,
        passkey_name: asserted.passkey_name,
    })
}
