use aster_forge_db::clock::WaitBound;
use chrono::SecondsFormat;
use rsa::PrivateKey;
use rsa::pkcs1::{EncodeRsaPrivateKey, EncodeRsaPublicKey, LineEnding};

use crate::errors::AsterError;
use crate::runtime::{RuntimeConfigRuntimeState, SharedRuntimeState};
use crate::services::user;
use crate::services::yggdrasil::signature;
use aster_yggdrasil_model::types::permission::capability;
use aster_yggdrasil_protocol::{
    MinecraftServicesBanStatus, MinecraftServicesCertificateResp, MinecraftServicesChatPreferences,
    MinecraftServicesFriendsPreferences, MinecraftServicesKeyInfo, MinecraftServicesKeyPair,
    MinecraftServicesKeySetResp, MinecraftServicesPlayerAttributesResp,
    MinecraftServicesPreferenceState, MinecraftServicesPrivacyBlocklistResp,
    MinecraftServicesPrivilege, MinecraftServicesPrivileges, MinecraftServicesPrivilegesResp,
    MinecraftServicesProfanityFilterPreferences,
};

use super::{YggdrasilError, YggdrasilErrorKind, launcher_session_for_protocol};

const PROFILE_KEY_BITS: usize = 2048;
const DUMMY_PUBLIC_KEY_SIGNATURE: &str = "AA==";

/// Issues a profile-key certificate response for the authenticated token's
/// selected profile: a freshly generated 2048-bit RSA key pair with 48h
/// expiry (36h refresh point). The Mojang-style CA signatures are fixed
/// placeholder values because this server does not implement real profile-key
/// signing.
pub async fn profile_key_certificate<S>(
    state: &S,
    access_token: &str,
) -> std::result::Result<MinecraftServicesCertificateResp, YggdrasilError>
where
    S: SharedRuntimeState,
{
    let token = launcher_session_for_protocol(state, access_token).await?;
    if token.selected_profile_id().is_none() {
        tracing::debug!(
            user_id = token.user_id(),
            "minecraft services certificate rejected token without selected profile"
        );
        return Err(YggdrasilError::new(YggdrasilErrorKind::InvalidToken));
    }

    tracing::debug!(
        user_id = token.user_id(),
        selected_profile_id = token.selected_profile_id(),
        "issuing minecraft services profile key certificate"
    );

    let key_pair = generate_profile_key_pair().map_err(YggdrasilError::from)?;
    // No lock: the reading only dates the response.
    let now = state
        .clock()
        .now_unlocked(WaitBound::NoLock)
        .map_err(AsterError::from)?;
    // checked because chrono's addition panics on date overflow.
    let certificate_error = || {
        YggdrasilError::from(AsterError::internal_error(
            "certificate timestamps out of representable range",
        ))
    };
    let expires_at = now
        .checked_add_signed(chrono::Duration::hours(48))
        .ok_or_else(certificate_error)?;
    let refreshed_after = now
        .checked_add_signed(chrono::Duration::hours(36))
        .ok_or_else(certificate_error)?;
    Ok(MinecraftServicesCertificateResp {
        key_pair,
        public_key_signature: DUMMY_PUBLIC_KEY_SIGNATURE.to_string(),
        public_key_signature_v2: DUMMY_PUBLIC_KEY_SIGNATURE.to_string(),
        expires_at: expires_at.to_rfc3339_opts(SecondsFormat::Secs, true),
        refreshed_after: refreshed_after.to_rfc3339_opts(SecondsFormat::Secs, true),
    })
}

/// Serves the 26.x discovery key set (`GET /minecraftservices/publickeys`):
/// the texture-signature public key as the single profile-property key, and
/// an empty player-certificate list because this server issues no chat
/// certificates. Public: the client requests it during discovery, without a
/// bearer token.
pub fn minecraft_services_public_keys<S: RuntimeConfigRuntimeState>(
    state: &S,
) -> std::result::Result<MinecraftServicesKeySetResp, YggdrasilError> {
    let policy = state.runtime_config().yggdrasil();
    let public_key =
        signature::signature_public_key_spki_base64(&policy).map_err(YggdrasilError::from)?;
    tracing::debug!("serving minecraft services public key set");
    Ok(MinecraftServicesKeySetResp {
        profile_property_keys: vec![MinecraftServicesKeyInfo { public_key }],
        player_certificate_keys: Vec::new(),
    })
}

/// Returns the Minecraft-services style privilege flags (online chat, sword
/// ban state, etc.) for the authenticated token's user.
pub async fn minecraft_services_privileges<S>(
    state: &S,
    access_token: &str,
) -> std::result::Result<MinecraftServicesPrivilegesResp, YggdrasilError>
where
    S: SharedRuntimeState,
{
    let token = validate_minecraft_services_token(state, access_token).await?;
    let privileges = privileges_for_user(state, token.user_id()).await?;
    tracing::debug!(
        user_id = token.user_id(),
        "minecraft services privileges completed"
    );
    Ok(MinecraftServicesPrivilegesResp { privileges })
}

/// Returns player attributes for the authenticated token, mapping the user's
/// Yggdrasil-join ban scope onto the `bannedScopes.multiplayer` flag.
pub async fn minecraft_services_player_attributes<S>(
    state: &S,
    access_token: &str,
) -> std::result::Result<MinecraftServicesPlayerAttributesResp, YggdrasilError>
where
    S: SharedRuntimeState,
{
    let token = validate_minecraft_services_token(state, access_token).await?;
    let join_banned =
        user::ban::is_user_banned(state, token.user_id(), capability::yggdrasil::JOIN)
            .await
            .map_err(YggdrasilError::from)?;
    let privileges = privileges_for_user(state, token.user_id()).await?;
    tracing::debug!(
        user_id = token.user_id(),
        multiplayer_banned = join_banned,
        "minecraft services player attributes completed"
    );
    Ok(MinecraftServicesPlayerAttributesResp {
        privileges,
        profanity_filter_preferences: MinecraftServicesProfanityFilterPreferences {
            profanity_filter_on: false,
        },
        friends_preferences: MinecraftServicesFriendsPreferences {
            friends: MinecraftServicesPreferenceState::Disabled,
            accept_invites: MinecraftServicesPreferenceState::Disabled,
        },
        chat_preferences: MinecraftServicesChatPreferences {
            text_communication: MinecraftServicesPreferenceState::Enabled,
        },
        ban_status: MinecraftServicesBanStatus {
            banned_scopes: aster_yggdrasil_protocol::MinecraftServicesBannedScopes {
                multiplayer: join_banned,
            },
        },
    })
}

/// Returns the privacy blocklist for the authenticated token; this server
/// publishes no blocked profiles, so the list is always empty.
pub async fn minecraft_services_privacy_blocklist<S>(
    state: &S,
    access_token: &str,
) -> std::result::Result<MinecraftServicesPrivacyBlocklistResp, YggdrasilError>
where
    S: SharedRuntimeState,
{
    let token = validate_minecraft_services_token(state, access_token).await?;
    tracing::debug!(
        user_id = token.user_id(),
        "minecraft services privacy blocklist completed"
    );
    Ok(MinecraftServicesPrivacyBlocklistResp {
        blocked_profiles: Vec::new(),
    })
}

async fn validate_minecraft_services_token<S>(
    state: &S,
    access_token: &str,
) -> std::result::Result<super::LauncherSession, YggdrasilError>
where
    S: SharedRuntimeState,
{
    let token = launcher_session_for_protocol(state, access_token).await?;
    tracing::debug!(
        user_id = token.user_id(),
        selected_profile_id = token.selected_profile_id(),
        "validated minecraft services policy bearer token"
    );
    Ok(token)
}

async fn privileges_for_user<S: SharedRuntimeState>(
    state: &S,
    user_id: i64,
) -> std::result::Result<MinecraftServicesPrivileges, YggdrasilError> {
    let multiplayer_enabled =
        !user::ban::is_user_banned(state, user_id, capability::yggdrasil::JOIN)
            .await
            .map_err(YggdrasilError::from)?;
    Ok(MinecraftServicesPrivileges {
        online_chat: MinecraftServicesPrivilege { enabled: true },
        multiplayer_server: MinecraftServicesPrivilege {
            enabled: multiplayer_enabled,
        },
        multiplayer_realms: MinecraftServicesPrivilege {
            enabled: multiplayer_enabled,
        },
        telemetry: MinecraftServicesPrivilege { enabled: true },
        optional_telemetry: MinecraftServicesPrivilege { enabled: true },
    })
}

fn generate_profile_key_pair() -> crate::errors::Result<MinecraftServicesKeyPair> {
    let mut rng = rand::rng();
    let private_key = PrivateKey::new(&mut rng, PROFILE_KEY_BITS).map_err(|error| {
        AsterError::internal_error(format!(
            "failed to generate minecraft services profile key: {error}"
        ))
    })?;
    let public_key = private_key.to_public_key();

    let private_key = private_key
        .to_pkcs1_pem(LineEnding::LF)
        .map(|pem| pem.to_string())
        .map_err(|error| {
            AsterError::internal_error(format!(
                "failed to encode minecraft services private key: {error}"
            ))
        })?;
    let public_key = public_key.to_pkcs1_pem(LineEnding::LF).map_err(|error| {
        AsterError::internal_error(format!(
            "failed to encode minecraft services public key: {error}"
        ))
    })?;

    Ok(MinecraftServicesKeyPair {
        private_key,
        public_key,
    })
}
