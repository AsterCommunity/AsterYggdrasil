//! Passkey / WebAuthn service logic.

use aster_forge_db::clock::WaitBound;
use base64::Engine as _;
use chrono::Utc;
use sea_orm::DatabaseConnection;
use serde::{Deserialize, Serialize};
use webauthn_rs::prelude::{
    CreationChallengeResponse, CredentialID, DiscoverableAuthentication, Passkey,
    PasskeyRegistration, RegisterPublicKeyCredential, Uuid, Webauthn, WebauthnBuilder,
    WebauthnError,
};
use webauthn_rs_proto::{ResidentKeyRequirement, UserVerificationPolicy};

use crate::api::error_code::AsterErrorCode;
use crate::config::site_url;
use crate::db::repository::passkey_repo;
use crate::errors::{AsterError, MapAsterErr, Result};
use crate::runtime::SharedRuntimeState;
use crate::services::auth::local::SignedInUser;
use crate::services::user::account::AccountUser;
use aster_forge_auth::AuthConnection;
use aster_forge_auth::sessions::{Recency, SessionLock};
use aster_forge_cache::CacheExt;
use aster_forge_db::transaction::with_transaction;
use aster_forge_utils::net::is_loopback_host;
use aster_forge_utils::numbers::u64_to_i64;
use aster_yggdrasil_model::entities::passkey;
use aster_yggdrasil_model::types::passkey::StoredPasskeyCredential;

mod login;
mod reverify;

/// The login ceremony and its verification live in `login`; re-exported here so the routes and
/// this module's other pieces keep one import path.
pub use login::{PasskeyLoginResult, PasskeyLoginStartResp, finish_login, start_login};
pub use reverify::{finish_reverify, start_reverify};

pub(super) const PASSKEY_CHALLENGE_TTL_SECS: u64 = 300;
const PASSKEY_NAME_MAX_LEN: usize = 128;

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(utoipa::ToSchema))]
/// Registered passkey as shown in the account security settings.
pub struct PasskeyInfo {
    /// Passkey row id used in rename/delete routes.
    pub id: i64,
    /// User-chosen label (up to 128 chars, control chars rejected).
    pub name: String,
    /// Transports reported at registration (e.g. `internal`, `hybrid`).
    pub transports: Option<Vec<String>>,
    /// Whether the authenticator allowed the credential to be backed up.
    pub backup_eligible: bool,
    /// Whether the credential is currently synced to backup storage.
    pub backed_up: bool,
    /// WebAuthn signature counter from the most recent authentication.
    pub sign_count: i64,
    /// When the passkey was registered.
    #[cfg_attr(all(debug_assertions, feature = "openapi"), schema(value_type = String))]
    pub created_at: chrono::DateTime<Utc>,
    /// When the stored credential record was last updated (e.g. after login).
    #[cfg_attr(all(debug_assertions, feature = "openapi"), schema(value_type = String))]
    pub updated_at: chrono::DateTime<Utc>,
    /// Last successful authentication with this passkey; null until first use.
    #[cfg_attr(all(debug_assertions, feature = "openapi"), schema(value_type = Option<String>))]
    pub last_used_at: Option<chrono::DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(utoipa::ToSchema))]
/// Start of a WebAuthn registration ceremony.
pub struct PasskeyRegisterStartResp {
    /// Flow id correlating the finish call with the cached challenge; the
    /// challenge expires after 300 seconds and is consumed on first finish.
    pub flow_id: String,
    /// `PublicKeyCredentialCreationOptions` JSON for the browser's
    /// `navigator.credentials.create()` call.
    pub public_key: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PasskeyRegistrationChallenge {
    user_id: i64,
    user_handle: Uuid,
    default_name: String,
    state: PasskeyRegistration,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct PasskeyAuthenticationChallenge {
    pub(super) state: DiscoverableAuthentication,
}

fn registration_cache_key(flow_id: &str) -> String {
    format!("external_auth:passkey:registration:{flow_id}")
}

pub(super) fn new_flow_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

pub(super) fn credential_id_to_storage(credential_id: &[u8]) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(credential_id)
}

pub(super) fn user_handle_to_storage(user_handle: Uuid) -> String {
    user_handle.to_string()
}

fn user_handle_from_storage(value: &str) -> Result<Uuid> {
    Uuid::parse_str(value).map_aster_err_ctx(
        "invalid stored passkey user handle",
        AsterError::database_operation,
    )
}

async fn user_handle_for_registration(
    db: &DatabaseConnection,
    existing: &[passkey::Model],
) -> Result<Uuid> {
    match existing.first() {
        Some(passkey) => user_handle_from_storage(&passkey.user_handle),
        None => {
            aster_forge_utils::id::new_best_effort_uuid("passkey user handle", |candidate| {
                let storage = user_handle_to_storage(candidate);
                async move { passkey_repo::user_handle_exists(db, &storage).await }
            })
            .await
        }
    }
}

fn normalize_passkey_name(name: Option<&str>) -> Result<String> {
    let trimmed = name.map(str::trim).filter(|value| !value.is_empty());
    let normalized = trimmed.unwrap_or("Passkey");
    if normalized.chars().count() > PASSKEY_NAME_MAX_LEN {
        return Err(AsterError::validation_error_code(
            AsterErrorCode::PasskeyNameTooLong,
            format!("passkey name exceeds {PASSKEY_NAME_MAX_LEN} characters"),
        ));
    }
    if normalized.chars().any(char::is_control) {
        return Err(AsterError::validation_error_code(
            AsterErrorCode::PasskeyNameInvalid,
            "passkey name cannot contain control characters",
        ));
    }
    Ok(normalized.to_string())
}

pub(super) fn passkey_to_json(passkey: &Passkey) -> Result<serde_json::Value> {
    serde_json::to_value(passkey)
        .map_aster_err_ctx("failed to serialize passkey", AsterError::internal_error)
}

pub(super) fn stored_passkey_credential(
    value: &serde_json::Value,
) -> Result<StoredPasskeyCredential> {
    StoredPasskeyCredential::from_json(value)
        .map_aster_err_ctx("failed to serialize passkey", AsterError::internal_error)
}

pub(super) fn passkey_from_json(value: &StoredPasskeyCredential) -> Result<Passkey> {
    let credential = value.parse().map_aster_err_ctx(
        "failed to parse stored passkey credential JSON",
        AsterError::database_operation,
    )?;
    serde_json::from_value(credential).map_aster_err_ctx(
        "failed to deserialize passkey",
        AsterError::database_operation,
    )
}

type PasskeyMetadata = (StoredPasskeyCredential, Option<String>, bool, bool, i64);

fn passkey_metadata(passkey: &Passkey) -> Result<PasskeyMetadata> {
    let credential = passkey_to_json(passkey)?;
    let transports = transports_from_passkey_json(&credential);
    let backup_eligible = credential
        .get("cred")
        .and_then(|cred| cred.get("backup_eligible"))
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    let backed_up = credential
        .get("cred")
        .and_then(|cred| cred.get("backup_state"))
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    let sign_count = credential
        .get("cred")
        .and_then(|cred| cred.get("counter"))
        .and_then(serde_json::Value::as_u64)
        .map(|value| u64_to_i64(value, "passkey sign count"))
        .transpose()?
        .unwrap_or(0);

    Ok((
        stored_passkey_credential(&credential)?,
        transports,
        backup_eligible,
        backed_up,
        sign_count,
    ))
}

fn transports_from_passkey_json(value: &serde_json::Value) -> Option<String> {
    value
        .get("cred")
        .and_then(|cred| cred.get("transports"))
        .and_then(|transports| {
            if transports.is_null() {
                None
            } else {
                serde_json::to_string(transports).ok()
            }
        })
}

fn transports_to_vec(value: Option<String>) -> Option<Vec<String>> {
    let raw = value?;
    serde_json::from_str::<Vec<String>>(&raw).ok()
}

fn model_to_info(model: passkey::Model) -> PasskeyInfo {
    PasskeyInfo {
        id: model.id,
        name: model.name,
        transports: transports_to_vec(model.transports),
        backup_eligible: model.backup_eligible,
        backed_up: model.backed_up,
        sign_count: model.sign_count,
        created_at: model.created_at,
        updated_at: model.updated_at,
        last_used_at: model.last_used_at,
    }
}

pub(super) fn webauthn_error(error: WebauthnError) -> AsterError {
    AsterError::auth_invalid_credentials(format!("passkey verification failed: {error}"))
}

fn webauthn_config_error(error: impl std::fmt::Display) -> AsterError {
    AsterError::config_error(format!(
        "invalid passkey relying party configuration: {error}"
    ))
}

fn rp_id_from_origin(origin: &url::Url) -> Result<String> {
    let host = origin
        .host_str()
        .ok_or_else(|| AsterError::config_error("public_site_url origin must include a host"))?;
    Ok(host.to_string())
}

fn primary_public_origin(state: &impl SharedRuntimeState) -> Result<String> {
    let origin = site_url::public_site_url(state.runtime_config()).ok_or_else(|| {
        AsterError::validation_error_code(
            AsterErrorCode::ConfigPublicSiteUrlRequired,
            "public_site_url must be configured before enabling passkey authentication",
        )
    })?;

    let parsed = url::Url::parse(&origin).map_err(|_| {
        AsterError::validation_error_code(
            AsterErrorCode::ConfigPublicSiteUrlInvalid,
            "passkey authentication requires a valid public_site_url",
        )
    })?;
    let is_local_http =
        parsed.scheme() == "http" && parsed.host_str().is_some_and(is_loopback_host);

    if parsed.scheme() == "https" || is_local_http {
        Ok(origin)
    } else {
        Err(AsterError::validation_error_code(
            AsterErrorCode::ConfigPublicSiteUrlInvalid,
            "passkey authentication requires HTTPS public_site_url, except localhost",
        ))
    }
}

pub(super) fn build_webauthn(state: &impl SharedRuntimeState) -> Result<Webauthn> {
    let origins = site_url::public_site_urls(state.runtime_config());
    let primary_origin = primary_public_origin(state)?;
    let primary = url::Url::parse(&primary_origin).map_aster_err(webauthn_config_error)?;
    let rp_id = rp_id_from_origin(&primary)?;
    let rp_name = state.runtime_config().branding().title.clone();
    let mut builder = WebauthnBuilder::new(&rp_id, &primary)
        .map_err(webauthn_config_error)?
        .rp_name(&rp_name);

    for origin in origins {
        if origin == primary_origin {
            continue;
        }
        let parsed = url::Url::parse(&origin).map_aster_err(webauthn_config_error)?;
        builder = builder.append_allowed_origin(&parsed);
    }

    builder.build().map_err(webauthn_config_error)
}

pub(super) fn ensure_passkey_login_enabled(state: &impl SharedRuntimeState) -> Result<()> {
    if state.runtime_config().auth().passkey_login_enabled {
        tracing::debug!("passkey login policy allows login");
        return Ok(());
    }

    tracing::debug!("passkey login rejected because policy disabled passkey login");
    Err(AsterError::auth_forbidden_code(
        AsterErrorCode::AuthPasskeyLoginDisabled,
        "passkey login is disabled by administrator policy",
    ))
}

async fn store_registration_challenge(
    state: &impl SharedRuntimeState,
    flow_id: &str,
    challenge: &PasskeyRegistrationChallenge,
) {
    tracing::debug!(
        flow_id,
        user_id = challenge.user_id,
        ttl_secs = PASSKEY_CHALLENGE_TTL_SECS,
        "storing passkey registration challenge"
    );
    state
        .cache()
        .set(
            &registration_cache_key(flow_id),
            challenge,
            Some(PASSKEY_CHALLENGE_TTL_SECS),
        )
        .await;
}

async fn take_registration_challenge(
    state: &impl SharedRuntimeState,
    flow_id: &str,
) -> Result<PasskeyRegistrationChallenge> {
    let key = registration_cache_key(flow_id);
    tracing::debug!(flow_id, "taking passkey registration challenge");
    let challenge: PasskeyRegistrationChallenge =
        state.cache().take(&key).await.ok_or_else(|| {
            tracing::debug!(flow_id, "passkey registration challenge expired or missing");
            AsterError::auth_unauthorized_code(
                AsterErrorCode::PasskeyChallengeExpired,
                "passkey registration challenge expired",
            )
        })?;
    tracing::debug!(
        flow_id,
        user_id = challenge.user_id,
        "took passkey registration challenge"
    );
    Ok(challenge)
}

fn serialize_registration_options(
    options: &CreationChallengeResponse,
) -> Result<serde_json::Value> {
    serde_json::to_value(options).map_aster_err_ctx(
        "failed to serialize passkey registration options",
        AsterError::internal_error,
    )
}

fn require_discoverable_registration(options: &mut CreationChallengeResponse) {
    let selection = options
        .public_key
        .authenticator_selection
        .get_or_insert_with(Default::default);
    selection.resident_key = Some(ResidentKeyRequirement::Required);
    selection.require_resident_key = true;
    selection.user_verification = UserVerificationPolicy::Required;
}

fn parse_registration_credential(value: serde_json::Value) -> Result<RegisterPublicKeyCredential> {
    serde_json::from_value(value).map_aster_err_ctx(
        "invalid passkey registration credential",
        |message| {
            AsterError::validation_error_code(AsterErrorCode::PasskeyCredentialInvalid, message)
        },
    )
}

fn ensure_discoverable_registration_result(credential: &RegisterPublicKeyCredential) -> Result<()> {
    if credential
        .extensions
        .cred_props
        .as_ref()
        .and_then(|props| props.rk)
        == Some(false)
    {
        return Err(AsterError::validation_error_code(
            AsterErrorCode::PasskeyNotDiscoverable,
            "passkey registration did not create a discoverable credential",
        ));
    }
    Ok(())
}

/// Lists all passkeys registered by the user.
pub async fn list_passkeys(
    state: &impl SharedRuntimeState,
    user_id: i64,
) -> Result<Vec<PasskeyInfo>> {
    tracing::debug!(user_id, "listing passkeys");
    passkey_repo::list_for_user(state.writer_db(), user_id)
        .await
        .map(|items| {
            tracing::debug!(user_id, count = items.len(), "listed passkeys");
            items.into_iter().map(model_to_info).collect()
        })
}

/// Cursor-paginated variant of [`list_passkeys`], ordered by
/// `(created_at, id)`.
pub async fn list_passkeys_cursor(
    state: &impl SharedRuntimeState,
    user_id: i64,
    limit: aster_forge_api::PageLimit,
    cursor: Option<(chrono::DateTime<chrono::Utc>, i64)>,
) -> Result<aster_forge_api::CursorPage<PasskeyInfo, aster_forge_api::DateTimeIdCursor>> {
    tracing::debug!(user_id, limit = limit.get(), "listing passkeys page");
    let page =
        passkey_repo::list_for_user_cursor(state.writer_db(), user_id, limit, cursor).await?;
    let items = page
        .items
        .into_iter()
        .map(model_to_info)
        .collect::<Vec<_>>();
    tracing::debug!(
        user_id,
        returned = items.len(),
        total = page.total,
        limit = page.limit,
        "listed passkeys page"
    );
    Ok(aster_forge_api::CursorPage::new(
        items,
        page.total,
        page.limit,
        page.next_cursor,
    ))
}

/// Begins passkey registration for an active user: allocates/reuses the user
/// handle, excludes already-registered credentials, forces a discoverable
/// credential with required user verification, and caches the challenge state
/// under a fresh flow id.
pub async fn start_registration(
    state: &impl SharedRuntimeState,
    user: &AccountUser,
    name: Option<&str>,
) -> Result<PasskeyRegisterStartResp> {
    let user_id = user.id();
    tracing::debug!(
        user_id,
        has_name = name.is_some_and(|value| !value.trim().is_empty()),
        "starting passkey registration"
    );
    let webauthn = build_webauthn(state)?;
    let existing = passkey_repo::list_for_user(state.writer_db(), user_id).await?;
    let user_handle = user_handle_for_registration(state.writer_db(), &existing).await?;
    let exclude_credentials = existing
        .iter()
        .map(|item| passkey_from_json(&item.credential).map(|passkey| passkey.cred_id().clone()))
        .collect::<Result<Vec<CredentialID>>>()?;
    let exclude_credentials = (!exclude_credentials.is_empty()).then_some(exclude_credentials);
    let has_exclude_credentials = exclude_credentials.is_some();
    let display_name = user
        .email()
        .split('@')
        .next()
        .filter(|value| !value.is_empty())
        .unwrap_or(user.username());

    let (mut options, registration) = webauthn
        .start_passkey_registration(
            user_handle,
            user.username(),
            display_name,
            exclude_credentials,
        )
        .map_err(webauthn_error)?;
    require_discoverable_registration(&mut options);
    let flow_id = new_flow_id();
    let challenge = PasskeyRegistrationChallenge {
        user_id,
        user_handle,
        default_name: normalize_passkey_name(name)?,
        state: registration,
    };
    store_registration_challenge(state, &flow_id, &challenge).await;

    tracing::debug!(
        user_id,
        flow_id,
        existing_passkey_count = existing.len(),
        has_exclude_credentials,
        "started passkey registration"
    );
    Ok(PasskeyRegisterStartResp {
        flow_id,
        public_key: serialize_registration_options(&options)?,
    })
}

/// Completes registration by verifying the browser credential against the
/// cached challenge, rejecting duplicates and non-discoverable credentials,
/// and storing the credential with its transports, backup flags, and sign
/// counter. `name` overrides the default name captured at start. The passkey is stored under
/// the account's lock taken for the request's session, which must have signed in recently.
///
/// # Errors
///
/// [`AsterErrorCode::AuthRecentSignInRequired`] when the session signed in too long ago (or
/// ended), the verification's and the database's errors.
pub async fn finish_registration(
    state: &impl SharedRuntimeState,
    signed_in: &SignedInUser,
    flow_id: &str,
    credential: serde_json::Value,
    name: Option<&str>,
) -> Result<PasskeyInfo> {
    let user_id = signed_in.user().id();
    tracing::debug!(
        user_id,
        flow_id,
        has_name = name.is_some_and(|value| !value.trim().is_empty()),
        "finishing passkey registration"
    );
    let webauthn = build_webauthn(state)?;
    let challenge = take_registration_challenge(state, flow_id).await?;
    if challenge.user_id != user_id {
        tracing::debug!(
            user_id,
            challenge_user_id = challenge.user_id,
            flow_id,
            "passkey registration rejected because challenge user mismatched"
        );
        return Err(AsterError::auth_forbidden_code(
            AsterErrorCode::PasskeyChallengeInvalid,
            "passkey registration challenge does not belong to user",
        ));
    }
    let proof = signed_in.proof()?;

    let credential = parse_registration_credential(credential)?;
    ensure_discoverable_registration_result(&credential)?;
    let passkey = webauthn
        .finish_passkey_registration(&credential, &challenge.state)
        .map_err(webauthn_error)?;
    let credential_id = credential_id_to_storage(passkey.cred_id());
    let final_name = match name {
        Some(name) => normalize_passkey_name(Some(name))?,
        None => challenge.default_name,
    };
    let (credential, transports, backup_eligible, backed_up, sign_count) =
        passkey_metadata(&passkey)?;
    // No lock: it stamps a new row no other transaction holds.
    let now = state.clock().now_unlocked(WaitBound::NoLock)?;
    let kernel = state.accounts();
    let created = with_transaction(
        &AuthConnection::new(state.writer_db()),
        async |auth| -> Result<passkey::Model> {
            let SessionLock::Held(held) = kernel
                .accounts()
                .lock_session(auth, &proof, Recency::Recent)
                .await?
            else {
                return Err(AsterError::auth_forbidden_code(
                    AsterErrorCode::AuthRecentSignInRequired,
                    "confirm it's you to add a passkey",
                ));
            };
            let txn = held.held().auth().transaction();
            if passkey_repo::find_by_credential_id(&txn, &credential_id)
                .await?
                .is_some()
            {
                tracing::debug!(
                    user_id,
                    flow_id,
                    "passkey registration rejected duplicate credential"
                );
                return Err(AsterError::validation_error_code(
                    AsterErrorCode::PasskeyCredentialExists,
                    "passkey credential already exists",
                ));
            }
            passkey_repo::create(
                &txn,
                passkey_repo::NewPasskey {
                    user_id,
                    credential_id,
                    user_handle: user_handle_to_storage(challenge.user_handle),
                    credential,
                    name: final_name,
                    transports,
                    backup_eligible,
                    backed_up,
                    sign_count,
                    now,
                },
            )
            .await
        },
    )
    .await?;
    tracing::debug!(
        user_id,
        passkey_id = created.id,
        flow_id,
        backup_eligible = created.backup_eligible,
        backed_up = created.backed_up,
        "finished passkey registration"
    );
    Ok(model_to_info(created))
}

/// Finds one of the user's own passkeys by id; reports not found when the
/// passkey does not exist or belongs to another user.
pub async fn find_for_user(
    state: &impl SharedRuntimeState,
    passkey_id: i64,
    user_id: i64,
) -> Result<passkey::Model> {
    passkey_repo::find_by_id_for_user(state.writer_db(), passkey_id, user_id)
        .await?
        .ok_or_else(|| {
            tracing::debug!(
                user_id,
                passkey_id,
                reason = "not_found",
                "passkey lookup rejected"
            );
            AsterError::record_not_found_code(
                AsterErrorCode::PasskeyNotFound,
                format!("passkey #{passkey_id}"),
            )
        })
}

/// Renames one of the user's passkeys; reports not found when the passkey
/// does not belong to the user.
pub async fn rename_passkey(
    state: &impl SharedRuntimeState,
    user_id: i64,
    id: i64,
    name: &str,
) -> Result<PasskeyInfo> {
    tracing::debug!(user_id, passkey_id = id, "renaming passkey");
    let name = normalize_passkey_name(Some(name))?;
    // No lock: one fenced statement; waiting for the row's writers only ages the stamp.
    let now = state
        .clock()
        .now_unlocked(WaitBound::RowLocksOf("a passkey transaction"))?;
    if !passkey_repo::update_name_for_user(state.writer_db(), id, user_id, &name, now).await? {
        tracing::debug!(
            user_id,
            passkey_id = id,
            "passkey rename rejected missing passkey"
        );
        return Err(AsterError::record_not_found_code(
            AsterErrorCode::PasskeyNotFound,
            format!("passkey #{id}"),
        ));
    }
    let passkey = passkey_repo::find_by_id_for_user(state.writer_db(), id, user_id)
        .await?
        .ok_or_else(|| {
            AsterError::record_not_found_code(
                AsterErrorCode::PasskeyNotFound,
                format!("passkey #{id}"),
            )
        })?;
    tracing::debug!(user_id, passkey_id = id, "renamed passkey");
    Ok(model_to_info(passkey))
}

/// Deletes one of the user's passkeys; returns `false` when no matching
/// passkey exists.
pub async fn delete_passkey(
    state: &impl SharedRuntimeState,
    user_id: i64,
    id: i64,
) -> Result<bool> {
    tracing::debug!(user_id, passkey_id = id, "deleting passkey");
    let deleted = passkey_repo::delete_for_user(state.writer_db(), id, user_id).await?;
    tracing::debug!(user_id, passkey_id = id, deleted, "deleted passkey");
    Ok(deleted)
}
