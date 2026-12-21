use actix_web::{HttpMessage, HttpRequest};
use aster_forge_db::clock::WaitBound;
use base64::Engine;
use jsonwebtoken::{Algorithm, DecodingKey, EncodingKey, Header, Validation, decode, encode};
use rand::RngExt;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::Duration;
use validator::Validate;

use crate::db::repository::{minecraft_profile_repo, yggdrasil_session_forward_server_repo};
use crate::runtime::{
    AccountRuntimeState, AppConfigRuntimeState, CacheRuntimeState, DatabaseRuntimeState,
    RuntimeConfigRuntimeState, SharedRuntimeState, YggdrasilSessionForwardRuntimeState,
};
use crate::services::{ops::audit, user, yggdrasil::signature};
use aster_forge_crypto::{HmacAlgorithm, hmac_sign, sha256_hex};
use aster_forge_utils::net::ClientAddress;
use aster_yggdrasil_model::entities::yggdrasil_session_forward_server;
use aster_yggdrasil_model::types::permission::capability;
use aster_yggdrasil_model::types::{
    yggdrasil::YggdrasilSessionForwardEndpointKind, yggdrasil::YggdrasilSessionForwardProviderKind,
};
use aster_yggdrasil_protocol::{YggdrasilJoinReq, YggdrasilProfile, YggdrasilProfileProperty};
use secrecy::ExposeSecret;

use super::error::{YggdrasilError, YggdrasilErrorKind};
use super::forward_body::read_forwarded_body;
use super::properties;
use super::token::{TokenUse, live};

const DEFAULT_FORWARD_TIMEOUT_MS: u64 = 1500;
const MIN_FORWARD_TIMEOUT_MS: u64 = 100;
const MAX_FORWARD_TIMEOUT_MS: u64 = 10_000;

/// How long a forwarded-texture ticket stays valid, in seconds. A launcher
/// fetches the texture shortly after the profile response hands it the URL,
/// and the fetched PNG response is itself cached long-term, so the ticket only
/// has to cover the first fetch; one day keeps a leaked ticket from being
/// valid forever without breaking clients that fetch late.
const FORWARD_TEXTURE_TICKET_TTL_SECS: u64 = 24 * 60 * 60;

/// Yggdrasil `POST /sessionserver/session/minecraft/join`: binds the token's
/// selected profile to the server id for the subsequent `hasJoined` check.
/// Rejects tokens without a selected profile, users banned from joining, and
/// profiles that do not match the token; stores the join session in cache and
/// writes an audit entry.
pub async fn join<S>(
    state: &S,
    body: YggdrasilJoinReq,
    req: &HttpRequest,
) -> std::result::Result<(), YggdrasilError>
where
    S: SharedRuntimeState,
{
    let server_id_hash = sha256_hex(body.server_id.as_bytes());
    tracing::debug!(
        selected_profile_uuid = %body.selected_profile,
        server_id_hash = %server_id_hash,
        "starting yggdrasil join"
    );
    let token = live(state, &body.access_token, None, TokenUse::Act).await?;
    let Some(selected_profile_id) = token.selected_profile_id() else {
        tracing::debug!(
            user_id = token.user_id(),
            "yggdrasil join rejected because token has no selected profile"
        );
        return Err(YggdrasilError::new(YggdrasilErrorKind::InvalidToken));
    };
    if user::ban::is_user_banned(state, token.user_id(), capability::yggdrasil::JOIN)
        .await
        .map_err(YggdrasilError::from)?
    {
        tracing::debug!(
            user_id = token.user_id(),
            "yggdrasil join rejected because user is banned from joining servers"
        );
        return Err(YggdrasilError::new(YggdrasilErrorKind::InvalidToken));
    }
    let profile = minecraft_profile_repo::find_by_id(state.reader_db(), selected_profile_id)
        .await
        .map_err(YggdrasilError::from)?;
    if profile.uuid != body.selected_profile {
        tracing::debug!(
            profile_id = profile.id,
            expected_profile_uuid = %profile.uuid,
            requested_profile_uuid = %body.selected_profile,
            "yggdrasil join rejected because selected profile did not match token"
        );
        return Err(YggdrasilError::new(YggdrasilErrorKind::InvalidToken));
    }

    // The authlib-injector hasJoined `ip` parameter is the client IP the
    // Minecraft server observes: Forge's middleware resolved it from the
    // trusted proxies, so prevent-proxy-connections checks match.
    let client = req
        .extensions()
        .get::<ClientAddress>()
        .copied()
        .ok_or_else(|| {
            tracing::error!(
                "yggdrasil join has no client address: ClientAddressMiddleware is missing"
            );
            YggdrasilError::new(YggdrasilErrorKind::Internal)
        })?;
    let session = super::cache::YggdrasilJoinSession {
        session_id: token.session().as_str().to_owned(),
        profile_id: profile.id,
        profile_uuid: profile.uuid.clone(),
        profile_name: profile.name.clone(),
        server_id: body.server_id.clone(),
        ip_address: Some(client.ip().to_string()),
    };
    super::cache::set_join_session(state, &body.server_id, &session).await;
    let ctx = audit::AuditContext::from_request(req, token.user_id());
    audit::log_with_details(
        state,
        &ctx,
        audit::AuditAction::YggdrasilJoinServer,
        audit::AuditEntityType::YggdrasilSession,
        Some(profile.id),
        Some(&profile.name),
        || {
            audit::details(audit::YggdrasilJoinAuditDetails {
                profile_uuid: &profile.uuid,
                profile_name: &profile.name,
                server_id_hash: &server_id_hash,
            })
        },
    )
    .await;
    tracing::debug!(
        user_id = token.user_id(),
        profile_id = profile.id,
        profile_uuid = %profile.uuid,
        server_id_hash = %server_id_hash,
        has_ip_address = session.ip_address.is_some(),
        "yggdrasil join recorded"
    );
    Ok(())
}

/// Yggdrasil `GET /sessionserver/session/minecraft/hasJoined`: verifies a
/// client that joined a server under the given server id. When forward
/// servers are configured the check is orchestrated across them (own cache
/// first, then upstreams); otherwise the local join-session cache decides.
/// Returns the profile, or `None` when no matching join session exists.
pub async fn has_joined<S>(
    state: &S,
    username: &str,
    server_id: &str,
    ip: Option<&str>,
    request_info: audit::AuditRequestInfo,
) -> std::result::Result<Option<YggdrasilProfile>, YggdrasilError>
where
    S: YggdrasilSessionForwardRuntimeState,
{
    let servers = enabled_session_forward_servers(state).await?;
    if servers.is_empty() {
        return local_has_joined(state, username, server_id, ip).await;
    }
    orchestrated_has_joined(state, servers, username, server_id, ip, &request_info).await
}

pub(crate) async fn invalidate_session_forward_server_cache<S>(state: &S)
where
    S: CacheRuntimeState,
{
    super::cache::invalidate_session_forward_servers(state).await;
}

async fn enabled_session_forward_servers<S>(
    state: &S,
) -> std::result::Result<Vec<yggdrasil_session_forward_server::Model>, YggdrasilError>
where
    S: CacheRuntimeState + DatabaseRuntimeState,
{
    if let Some(servers) = super::cache::get_enabled_session_forward_servers(state).await {
        tracing::debug!(
            count = servers.len(),
            "yggdrasil session forward server cache hit"
        );
        return Ok(servers);
    }

    let servers = yggdrasil_session_forward_server_repo::list_enabled_ordered(state.reader_db())
        .await
        .map_err(YggdrasilError::from)?;
    super::cache::set_enabled_session_forward_servers(state, &servers).await;
    tracing::debug!(
        count = servers.len(),
        "cached yggdrasil session forward server list"
    );
    Ok(servers)
}

async fn local_has_joined<S>(
    state: &S,
    username: &str,
    server_id: &str,
    ip: Option<&str>,
) -> std::result::Result<Option<YggdrasilProfile>, YggdrasilError>
where
    S: AccountRuntimeState
        + AppConfigRuntimeState
        + DatabaseRuntimeState
        + RuntimeConfigRuntimeState
        + CacheRuntimeState,
{
    let server_id_hash = sha256_hex(server_id.as_bytes());
    tracing::debug!(
        username,
        server_id_hash = %server_id_hash,
        has_ip = ip.is_some(),
        "checking yggdrasil hasJoined"
    );
    let Some(session) = super::cache::get_join_session(state, server_id).await else {
        tracing::debug!(
            username,
            server_id_hash = %server_id_hash,
            "yggdrasil hasJoined cache miss"
        );
        return Ok(None);
    };
    if session.server_id != server_id || session.profile_name != username {
        tracing::debug!(
            username,
            cached_profile_name = %session.profile_name,
            server_id_hash = %server_id_hash,
            "yggdrasil hasJoined cache record did not match request"
        );
        return Ok(None);
    }
    if let Some(ip) = ip
        && session.ip_address.as_deref() != Some(ip)
    {
        tracing::debug!(
            username,
            server_id_hash = %server_id_hash,
            has_cached_ip = session.ip_address.is_some(),
            "yggdrasil hasJoined rejected because client ip did not match"
        );
        return Ok(None);
    }

    let profile = minecraft_profile_repo::find_by_id(state.reader_db(), session.profile_id)
        .await
        .map_err(YggdrasilError::from)?;
    // The join answers only while the launcher session that made it is live (not revoked or
    // expired, its account's sessions not ended, the account still allowed to sign in), the
    // session is the profile owner's, and the owner is not banned from Yggdrasil access.
    let Ok(sid) = aster_forge_auth::SessionId::new(session.session_id.as_str()) else {
        return Ok(None);
    };
    let live = state
        .accounts()
        .sessions()
        .bearer_by_id(&sid)
        .await
        .map_err(|error| YggdrasilError::from(crate::errors::AsterError::from(error)))?;
    if live.is_none_or(|request| request.account().id().get() != profile.user_id) {
        tracing::debug!(
            profile_id = profile.id,
            server_id_hash = %server_id_hash,
            "yggdrasil hasJoined ignored cached session because its launcher session ended"
        );
        return Ok(None);
    }
    if user::ban::is_user_banned(state, profile.user_id, capability::yggdrasil::ACCESS)
        .await
        .map_err(YggdrasilError::from)?
    {
        tracing::debug!(
            profile_id = profile.id,
            user_id = profile.user_id,
            server_id_hash = %server_id_hash,
            "yggdrasil hasJoined ignored cached session because user is banned from yggdrasil access"
        );
        return Ok(None);
    }
    if user::ban::is_user_banned(state, profile.user_id, capability::yggdrasil::JOIN)
        .await
        .map_err(YggdrasilError::from)?
    {
        tracing::debug!(
            profile_id = profile.id,
            user_id = profile.user_id,
            server_id_hash = %server_id_hash,
            "yggdrasil hasJoined ignored cached session because user is banned from joining servers"
        );
        return Ok(None);
    }
    tracing::debug!(
        profile_id = profile.id,
        profile_uuid = %profile.uuid,
        server_id_hash = %server_id_hash,
        "yggdrasil hasJoined matched profile"
    );
    Ok(Some(
        properties::profile_with_properties(state, &profile, true).await?,
    ))
}

async fn orchestrated_has_joined<S>(
    state: &S,
    servers: Vec<yggdrasil_session_forward_server::Model>,
    username: &str,
    server_id: &str,
    ip: Option<&str>,
    request_info: &audit::AuditRequestInfo,
) -> std::result::Result<Option<YggdrasilProfile>, YggdrasilError>
where
    S: YggdrasilSessionForwardRuntimeState,
{
    let server_id_hash = sha256_hex(server_id.as_bytes());
    for upstream in weighted_forward_order(servers) {
        // No lock: the time leaves the database.
        let checked_at = state
            .clock()
            .now_unlocked(WaitBound::NoLock)
            .map_err(crate::errors::AsterError::from)?;
        tracing::debug!(
            upstream_id = upstream.id,
            upstream_name = %upstream.display_name,
            provider_kind = %upstream.provider_kind.as_str(),
            endpoint_kind = %upstream.endpoint_kind.as_str(),
            server_id_hash = %server_id_hash,
            username,
            has_ip = ip.is_some(),
            "checking yggdrasil hasJoined upstream"
        );
        let result = match upstream.provider_kind {
            YggdrasilSessionForwardProviderKind::Local => {
                local_has_joined(state, username, server_id, ip)
                    .await
                    .map_err(|error| error.protocol_message())
            }
            YggdrasilSessionForwardProviderKind::Remote => {
                query_forward_server(
                    state.yggdrasil_session_forward_http_client(),
                    &upstream,
                    username,
                    server_id,
                    ip,
                )
                .await
            }
        };
        // A matched profile from an upstream with texture forwarding is only
        // complete once its texture URLs point at this instance's proxy:
        // serving the raw upstream URLs would bypass the policy the operator
        // configured (and the property would keep the upstream's signature,
        // which clients verify against this instance's public key). A failed
        // rewrite is therefore judged this upstream's failure, the same path
        // a failed upstream check takes below.
        let result = match result {
            Ok(Some(mut profile)) if upstream.texture_forward_enabled => {
                match rewrite_forwarded_texture_urls(state, &upstream, &mut profile).await {
                    Ok(rewritten_count) => {
                        tracing::debug!(
                            upstream_id = upstream.id,
                            upstream_name = %upstream.display_name,
                            profile_uuid = %profile.id,
                            rewritten_count,
                            "finished forwarded yggdrasil texture URL rewrite"
                        );
                        Ok(Some(profile))
                    }
                    Err(error) => Err(error),
                }
            }
            other => other,
        };
        match result {
            Ok(Some(profile)) => {
                if let Err(error) = yggdrasil_session_forward_server_repo::mark_success(
                    state.writer_db(),
                    upstream.id,
                    checked_at,
                )
                .await
                {
                    tracing::warn!(
                        error = %error,
                        upstream_id = upstream.id,
                        "failed to record yggdrasil session forward success"
                    );
                }
                tracing::debug!(
                    upstream_id = upstream.id,
                    upstream_name = %upstream.display_name,
                    profile_uuid = %profile.id,
                    server_id_hash = %server_id_hash,
                    "yggdrasil hasJoined forwarded profile matched"
                );
                log_forward_check(
                    state,
                    request_info,
                    ForwardCheckAuditEvent {
                        username,
                        server_id_hash: &server_id_hash,
                        upstream: &upstream,
                        result: "matched",
                        profile_uuid: Some(&profile.id),
                        error: None,
                    },
                )
                .await;
                return Ok(Some(profile));
            }
            Ok(None) => {
                if let Err(error) = yggdrasil_session_forward_server_repo::mark_success(
                    state.writer_db(),
                    upstream.id,
                    checked_at,
                )
                .await
                {
                    tracing::warn!(
                        error = %error,
                        upstream_id = upstream.id,
                        "failed to record yggdrasil session forward no-match check"
                    );
                }
                tracing::debug!(
                    upstream_id = upstream.id,
                    upstream_name = %upstream.display_name,
                    server_id_hash = %server_id_hash,
                    "yggdrasil hasJoined upstream returned no matching session"
                );
                log_forward_check(
                    state,
                    request_info,
                    ForwardCheckAuditEvent {
                        username,
                        server_id_hash: &server_id_hash,
                        upstream: &upstream,
                        result: "no_match",
                        profile_uuid: None,
                        error: None,
                    },
                )
                .await;
            }
            Err(error) => {
                if let Err(record_error) = yggdrasil_session_forward_server_repo::mark_failure(
                    state.writer_db(),
                    upstream.id,
                    checked_at,
                    &error,
                )
                .await
                {
                    tracing::warn!(
                        error = %record_error,
                        upstream_id = upstream.id,
                        "failed to record yggdrasil session forward failure"
                    );
                }
                tracing::warn!(
                    upstream_id = upstream.id,
                    upstream_name = %upstream.display_name,
                    error = %error,
                    server_id_hash = %server_id_hash,
                    "yggdrasil hasJoined upstream failed"
                );
                log_forward_check(
                    state,
                    request_info,
                    ForwardCheckAuditEvent {
                        username,
                        server_id_hash: &server_id_hash,
                        upstream: &upstream,
                        result: "failed",
                        profile_uuid: None,
                        error: Some(&error),
                    },
                )
                .await;
            }
        }
    }

    Ok(None)
}

struct ForwardCheckAuditEvent<'a> {
    username: &'a str,
    server_id_hash: &'a str,
    upstream: &'a yggdrasil_session_forward_server::Model,
    result: &'a str,
    profile_uuid: Option<&'a str>,
    error: Option<&'a str>,
}

async fn log_forward_check<S>(
    state: &S,
    request_info: &audit::AuditRequestInfo,
    event: ForwardCheckAuditEvent<'_>,
) where
    S: SharedRuntimeState,
{
    let ctx = request_info.to_context(0);
    let upstream = event.upstream;
    audit::log_with_details(
        state,
        &ctx,
        audit::AuditAction::YggdrasilSessionForwardCheck,
        audit::AuditEntityType::YggdrasilSession,
        Some(upstream.id),
        Some(&upstream.display_name),
        || {
            audit::details(audit::YggdrasilSessionForwardCheckAuditDetails {
                username: event.username,
                server_id_hash: event.server_id_hash,
                upstream_id: upstream.id,
                upstream_name: &upstream.display_name,
                provider_kind: upstream.provider_kind.as_str(),
                endpoint_kind: upstream.endpoint_kind.as_str(),
                result: event.result,
                texture_forward_enabled: upstream.texture_forward_enabled,
                profile_uuid: event.profile_uuid,
                error: event.error,
            })
        },
    )
    .await;
}

async fn rewrite_forwarded_texture_urls<S>(
    state: &S,
    upstream: &yggdrasil_session_forward_server::Model,
    profile: &mut YggdrasilProfile,
) -> std::result::Result<usize, String>
where
    S: AppConfigRuntimeState + DatabaseRuntimeState + RuntimeConfigRuntimeState + CacheRuntimeState,
{
    let Some(properties) = profile.properties.as_mut() else {
        tracing::debug!(
            upstream_id = upstream.id,
            upstream_name = %upstream.display_name,
            profile_uuid = %profile.id,
            "forwarded yggdrasil texture rewrite skipped because profile has no properties"
        );
        return Ok(0);
    };
    let Some(textures_property) = properties
        .iter_mut()
        .find(|property| property.name == "textures")
    else {
        tracing::debug!(
            upstream_id = upstream.id,
            upstream_name = %upstream.display_name,
            profile_uuid = %profile.id,
            property_count = properties.len(),
            "forwarded yggdrasil texture rewrite skipped because profile has no textures property"
        );
        return Ok(0);
    };
    let decoded = base64::engine::general_purpose::STANDARD
        .decode(&textures_property.value)
        .map_err(|error| format!("textures property is not valid base64: {error}"))?;
    let mut payload: Value = serde_json::from_slice(&decoded)
        .map_err(|error| format!("textures property is not valid JSON: {error}"))?;
    let Some(textures) = payload.get_mut("textures").and_then(Value::as_object_mut) else {
        tracing::debug!(
            upstream_id = upstream.id,
            upstream_name = %upstream.display_name,
            profile_uuid = %profile.id,
            "forwarded yggdrasil texture rewrite skipped because textures payload has no textures object"
        );
        return Ok(0);
    };

    let policy = state.runtime_config().yggdrasil();
    let Some(public_base_url) = policy.public_base_urls.first() else {
        return Err("public base URL is required for forwarded texture proxy URLs".to_string());
    };

    let mut rewritten_count: usize = 0;
    for (texture_type, texture) in textures.iter_mut() {
        let Some(url_value) = texture.get_mut("url") else {
            tracing::debug!(
                upstream_id = upstream.id,
                upstream_name = %upstream.display_name,
                profile_uuid = %profile.id,
                texture_type,
                "forwarded yggdrasil texture rewrite skipped texture without url"
            );
            continue;
        };
        let Some(original_url) = url_value.as_str() else {
            tracing::debug!(
                upstream_id = upstream.id,
                upstream_name = %upstream.display_name,
                profile_uuid = %profile.id,
                texture_type,
                "forwarded yggdrasil texture rewrite skipped texture with non-string url"
            );
            continue;
        };
        let original_url = original_url.to_string();
        let texture_hash = forwarded_texture_hash(&original_url);
        let ticket =
            encode_forwarded_texture_ticket(state, upstream.id, &texture_hash, &original_url)
                .map_err(|error| format!("failed to sign forwarded texture ticket: {error}"))?;
        let forwarded_url = format!(
            "{}/sessionserver/session/minecraft/forwardedTextures/{}/{}/{}",
            public_base_url.trim_end_matches('/'),
            upstream.id,
            texture_hash,
            ticket
        );
        let forwarded_host = reqwest::Url::parse(&forwarded_url)
            .ok()
            .and_then(|url| url.host_str().map(|host| host.to_ascii_lowercase()));
        let forwarded_host_allowed = forwarded_host.as_ref().is_some_and(|host| {
            policy
                .skin_domains
                .iter()
                .any(|domain| skin_domain_matches_host(domain, host))
        });
        // Per-texture routine logging: this runs on every successful rewrite,
        // so it stays at debug to keep the WARN channel for real failures.
        tracing::debug!(
            upstream_id = upstream.id,
            upstream_name = %upstream.display_name,
            profile_uuid = %profile.id,
            texture_type,
            texture_hash = %texture_hash,
            forwarded_host = forwarded_host.as_deref().unwrap_or("invalid"),
            forwarded_host_allowed,
            forwarded_texture_path = %reqwest::Url::parse(&forwarded_url)
                .ok()
                .map(|url| url.path().to_string())
                .unwrap_or_else(|| "/sessionserver/session/minecraft/forwardedTextures/<invalid>".to_string()),
            "rewrote forwarded yggdrasil texture URL"
        );
        *url_value = Value::String(forwarded_url);
        rewritten_count = rewritten_count.saturating_add(1);
    }

    if rewritten_count == 0 {
        tracing::debug!(
            upstream_id = upstream.id,
            upstream_name = %upstream.display_name,
            profile_uuid = %profile.id,
            texture_count = textures.len(),
            "forwarded yggdrasil texture rewrite found no texture URLs"
        );
        return Ok(0);
    }

    let encoded = serde_json::to_vec(&payload)
        .map(|payload| base64::engine::general_purpose::STANDARD.encode(payload))
        .map_err(|error| format!("failed to serialize rewritten textures property: {error}"))?;
    let signature =
        signature::sign_texture_property(&policy, &state.config().secrets.keys(), &encoded)
            .map_err(|error| error.to_string())?;
    let Some(signature) = signature else {
        return Err(
            "forwarded texture URL rewrite requires a configured Yggdrasil signature private key"
                .to_string(),
        );
    };
    // Routine re-signing of every rewritten property: debug, not WARN.
    tracing::debug!(
        upstream_id = upstream.id,
        upstream_name = %upstream.display_name,
        profile_uuid = %profile.id,
        value_hash = %sha256_hex(encoded.as_bytes()),
        signature_len = signature.len(),
        "re-signed forwarded yggdrasil textures property"
    );
    *textures_property = YggdrasilProfileProperty {
        name: textures_property.name.clone(),
        value: encoded,
        signature: Some(signature),
    };
    Ok(rewritten_count)
}

fn skin_domain_matches_host(domain: &str, host: &str) -> bool {
    domain
        .strip_prefix('.')
        .is_some_and(|suffix| host.ends_with(suffix))
        || domain == host
}

async fn query_forward_server(
    client: &aster_forge_http::HttpClient,
    upstream: &yggdrasil_session_forward_server::Model,
    username: &str,
    server_id: &str,
    ip: Option<&str>,
) -> std::result::Result<Option<YggdrasilProfile>, String> {
    let base_url = upstream
        .base_url
        .as_deref()
        .ok_or_else(|| "remote upstream base URL is missing".to_string())?;
    let mut url = reqwest::Url::parse(base_url)
        .map_err(|error| format!("invalid upstream base URL: {error}"))?;
    {
        let mut path = url.path().trim_end_matches('/').to_string();
        path.push_str(session_forward_has_joined_path(upstream.endpoint_kind));
        url.set_path(&path);
        let mut query = url.query_pairs_mut();
        query.append_pair("username", username);
        query.append_pair("serverId", server_id);
        if let Some(ip) = ip {
            query.append_pair("ip", ip);
        }
    }
    tracing::debug!(
        upstream_id = upstream.id,
        upstream_name = %upstream.display_name,
        endpoint_kind = %upstream.endpoint_kind.as_str(),
        upstream_origin = %url.origin().ascii_serialization(),
        upstream_has_joined_path = %url.path(),
        username,
        server_id_hash = %sha256_hex(server_id.as_bytes()),
        has_ip = ip.is_some(),
        "querying yggdrasil hasJoined upstream"
    );

    let timeout = Duration::from_millis(normalize_forward_timeout_ms(upstream.timeout_ms));
    let response = client
        .get(url)
        .timeout(timeout)
        .send()
        .await
        .map_err(|error| format!("request failed: {error}"))?;
    let status = response.status();
    if status == reqwest::StatusCode::NO_CONTENT || status == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !status.is_success() {
        return Err(format!("upstream returned HTTP {status}"));
    }

    let body = read_forwarded_body(response)
        .await
        .map_err(|error| format!("upstream profile body rejected: {error}"))?;
    let profile = serde_json::from_slice::<YggdrasilProfile>(&body)
        .map_err(|error| format!("invalid profile JSON: {error}"))?;
    profile
        .validate()
        .map_err(|error| format!("invalid profile body: {error}"))?;
    Ok(Some(profile))
}

fn session_forward_has_joined_path(kind: YggdrasilSessionForwardEndpointKind) -> &'static str {
    match kind {
        YggdrasilSessionForwardEndpointKind::AuthlibInjector => {
            "/sessionserver/session/minecraft/hasJoined"
        }
        YggdrasilSessionForwardEndpointKind::MojangSession => "/session/minecraft/hasJoined",
    }
}

/// Resolves a forwarded texture request to the upstream texture URL recorded
/// in the signed ticket: the hash must look valid and the ticket (signed with
/// the purpose-bound key derived from the instance JWT secret) must match the
/// requested upstream id, hash, and an http(s) URL. `None` on any mismatch,
/// so invalid tickets never become open redirects.
pub async fn forwarded_texture_url<S>(
    state: &S,
    upstream_id: i64,
    texture_hash: &str,
    ticket: &str,
) -> std::result::Result<Option<String>, YggdrasilError>
where
    S: AppConfigRuntimeState,
{
    if !is_forwarded_texture_hash(texture_hash) {
        tracing::debug!("forwarded texture lookup rejected invalid texture hash");
        return Ok(None);
    }
    let ticket = match decode_forwarded_texture_ticket(state, ticket) {
        Ok(ticket) => ticket,
        Err(error) => {
            tracing::warn!(
                upstream_id,
                texture_hash,
                error = %error,
                "forwarded yggdrasil texture ticket was invalid"
            );
            return Ok(None);
        }
    };
    if ticket.s != upstream_id || ticket.h != texture_hash {
        tracing::warn!(
            upstream_id,
            texture_hash,
            ticket_upstream_id = ticket.s,
            ticket_texture_hash = %ticket.h,
            "forwarded yggdrasil texture ticket did not match request path"
        );
        return Ok(None);
    }
    let parsed_url = match reqwest::Url::parse(&ticket.u) {
        Ok(url) if matches!(url.scheme(), "http" | "https") => url,
        Ok(url) => {
            tracing::warn!(
                upstream_id,
                texture_hash,
                scheme = %url.scheme(),
                "forwarded yggdrasil texture ticket rejected unsupported URL scheme"
            );
            return Ok(None);
        }
        Err(error) => {
            tracing::warn!(
                upstream_id,
                texture_hash,
                error = %error,
                "forwarded yggdrasil texture ticket contained invalid URL"
            );
            return Ok(None);
        }
    };
    Ok(Some(parsed_url.to_string()))
}

/// The HMAC-SHA256 label the forwarded-texture ticket key derives under: the
/// instance JWT secret must not do double duty as the ticket key, so the
/// ticket key is a domain-separated derivation of it (review 2026-12-21 m1).
/// Changing the label invalidates every issued ticket at once — bump it only
/// as part of a rotation.
const FORWARD_TEXTURE_TICKET_KEY_LABEL: &[u8] = b"forwarded-texture-ticket-v1";

/// Derives the purpose-bound forwarded-texture ticket key from the instance
/// JWT secret. Both signing and verification derive it through this one
/// function, so a ticket can only ever be read back under the same key.
fn forwarded_texture_ticket_key<S>(state: &S) -> crate::errors::Result<Vec<u8>>
where
    S: AppConfigRuntimeState,
{
    hmac_sign(
        HmacAlgorithm::Sha256,
        state.config().auth.jwt_secret.expose_secret().as_bytes(),
        FORWARD_TEXTURE_TICKET_KEY_LABEL,
    )
    .map(|tag| tag.as_bytes().to_vec())
    .map_err(|error| {
        crate::errors::AsterError::internal_error(format!(
            "forwarded texture ticket key derivation failed: {error}"
        ))
    })
}

fn encode_forwarded_texture_ticket<S>(
    state: &S,
    upstream_id: i64,
    texture_hash: &str,
    texture_url: &str,
) -> crate::errors::Result<String>
where
    S: AppConfigRuntimeState + DatabaseRuntimeState,
{
    // The exp claim is a persisted timestamp, so it comes from the wall clock.
    let now = state
        .clock()
        .now_unlocked(WaitBound::NoLock)
        .map_err(|error| {
            crate::errors::AsterError::internal_error(format!("ticket clock read: {error}"))
        })?;
    let ticket = ForwardedTextureTicket {
        s: upstream_id,
        h: texture_hash.to_owned(),
        u: texture_url.to_owned(),
        exp: aster_forge_utils::numbers::i64_to_u64(now.timestamp(), "ticket exp")?
            .saturating_add(FORWARD_TEXTURE_TICKET_TTL_SECS),
    };
    let encoding_key = EncodingKey::from_secret(&forwarded_texture_ticket_key(state)?)
        .map_err(|error| {
            crate::errors::AsterError::internal_error(format!("jwt encoding key: {error}"))
        })?;
    encode(&Header::new(Algorithm::HS256), &ticket, &encoding_key).map_err(|error| {
        crate::errors::AsterError::internal_error(format!(
            "failed to sign forwarded texture ticket: {error}"
        ))
    })
}

fn decode_forwarded_texture_ticket<S>(
    state: &S,
    ticket: &str,
) -> crate::errors::Result<ForwardedTextureTicket>
where
    S: AppConfigRuntimeState,
{
    // `exp` is validated and required: a ticket is a time-boxed proxy grant
    // (the window is `FORWARD_TEXTURE_TICKET_TTL_SECS`), so an expired or
    // exp-less ticket is rejected.
    let validation = Validation::new(Algorithm::HS256);
    let decoding_key = DecodingKey::from_secret(&forwarded_texture_ticket_key(state)?)
        .map_err(|error| {
            crate::errors::AsterError::internal_error(format!("jwt decoding key: {error}"))
        })?;
    decode::<ForwardedTextureTicket>(ticket, &decoding_key, &validation)
        .map(|data| data.claims)
        .map_err(|error| {
            crate::errors::AsterError::internal_error(format!(
                "forwarded texture ticket was invalid: {error}"
            ))
        })
}

fn forwarded_texture_hash(url: &str) -> String {
    reqwest::Url::parse(url)
        .ok()
        .and_then(|url| {
            url.path_segments()
                .and_then(|segments| {
                    segments
                        .rev()
                        .find(|segment| is_forwarded_texture_hash(segment))
                })
                .map(ToOwned::to_owned)
        })
        .unwrap_or_else(|| sha256_hex(url.as_bytes()))
}

fn is_forwarded_texture_hash(value: &str) -> bool {
    matches!(value.len(), 32 | 40 | 64) && value.chars().all(|ch| ch.is_ascii_hexdigit())
}

fn normalize_forward_timeout_ms(timeout_ms: i32) -> u64 {
    let Ok(timeout_ms) = u64::try_from(timeout_ms) else {
        return DEFAULT_FORWARD_TIMEOUT_MS;
    };
    timeout_ms.clamp(MIN_FORWARD_TIMEOUT_MS, MAX_FORWARD_TIMEOUT_MS)
}

fn weighted_forward_order(
    servers: Vec<yggdrasil_session_forward_server::Model>,
) -> Vec<yggdrasil_session_forward_server::Model> {
    let mut ordered = Vec::with_capacity(servers.len());
    let mut servers = servers;
    servers.sort_by_key(|server| (server.priority, server.id));

    // Priority groups are contiguous runs after the sort, so walk them
    // without index arithmetic.
    for group in servers.chunk_by(|left, right| left.priority == right.priority) {
        ordered.extend(weighted_group_order(group.to_vec()));
    }

    ordered
}

fn weighted_group_order(
    mut servers: Vec<yggdrasil_session_forward_server::Model>,
) -> Vec<yggdrasil_session_forward_server::Model> {
    let mut ordered = Vec::with_capacity(servers.len());
    let mut rng = rand::rng();

    while !servers.is_empty() {
        let total_weight: i64 = servers
            .iter()
            .map(|server| i64::from(server.weight.max(1)))
            .sum();
        let mut ticket = rng.random_range(0..total_weight);
        let mut selected_index = 0;
        for (index, server) in servers.iter().enumerate() {
            ticket = ticket.saturating_sub(i64::from(server.weight.max(1)));
            if ticket < 0 {
                selected_index = index;
                break;
            }
        }
        ordered.push(servers.remove(selected_index));
    }

    ordered
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ForwardedTextureTicket {
    s: i64,
    h: String,
    u: String,
    /// Expiry as seconds since the Unix epoch, stamped at signing and
    /// enforced by the JWT validation.
    exp: u64,
}

#[cfg(test)]
mod tests;
