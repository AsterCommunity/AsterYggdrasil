//! Forwarded-texture ticket signing, verification, hash extraction and upstream
//! selection helpers.

use aster_forge_crypto::{HmacAlgorithm, hmac_sign, sha256_hex};
use aster_forge_db::clock::WaitBound;
use aster_yggdrasil_model::entities::yggdrasil_session_forward_server;
use jsonwebtoken::{Algorithm, DecodingKey, EncodingKey, Header, Validation, decode, encode};
use rand::RngExt;
use secrecy::ExposeSecret as _;
use serde::{Deserialize, Serialize};

use crate::runtime::{AppConfigRuntimeState, DatabaseRuntimeState};

const DEFAULT_FORWARD_TIMEOUT_MS: u64 = 1500;
const MIN_FORWARD_TIMEOUT_MS: u64 = 100;
const MAX_FORWARD_TIMEOUT_MS: u64 = 10_000;

/// How long a forwarded-texture ticket stays valid, in seconds. A launcher
/// fetches the texture shortly after the profile response hands it the URL,
/// and the fetched PNG response is itself cached long-term, so the ticket only
/// has to cover the first fetch; one day keeps a leaked ticket from being
/// valid forever without breaking clients that fetch late.
pub(super) const FORWARD_TEXTURE_TICKET_TTL_SECS: u64 = 24 * 60 * 60;

/// The HMAC-SHA256 label the forwarded-texture ticket key derives under: the
/// instance JWT secret must not do double duty as the ticket key, so the
/// ticket key is a domain-separated derivation of it (review 2026-12-21 m1).
/// Changing the label invalidates every issued ticket at once — bump it only
/// as part of a rotation.
pub(super) const FORWARD_TEXTURE_TICKET_KEY_LABEL: &[u8] = b"forwarded-texture-ticket-v1";

/// Derives the purpose-bound forwarded-texture ticket key from the instance
/// JWT secret. Both signing and verification derive it through this one
/// function, so a ticket can only ever be read back under the same key.
pub(super) fn forwarded_texture_ticket_key<S>(state: &S) -> crate::errors::Result<Vec<u8>>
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

pub(super) fn encode_forwarded_texture_ticket<S>(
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
    let encoding_key =
        EncodingKey::from_secret(&forwarded_texture_ticket_key(state)?).map_err(|error| {
            crate::errors::AsterError::internal_error(format!("jwt encoding key: {error}"))
        })?;
    encode(&Header::new(Algorithm::HS256), &ticket, &encoding_key).map_err(|error| {
        crate::errors::AsterError::internal_error(format!(
            "failed to sign forwarded texture ticket: {error}"
        ))
    })
}

pub(super) fn decode_forwarded_texture_ticket<S>(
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
    let decoding_key =
        DecodingKey::from_secret(&forwarded_texture_ticket_key(state)?).map_err(|error| {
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

pub(super) fn forwarded_texture_hash(url: &str) -> String {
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

pub(super) fn is_forwarded_texture_hash(value: &str) -> bool {
    matches!(value.len(), 32 | 40 | 64) && value.chars().all(|ch| ch.is_ascii_hexdigit())
}

pub(super) fn normalize_forward_timeout_ms(timeout_ms: i32) -> u64 {
    let Ok(timeout_ms) = u64::try_from(timeout_ms) else {
        return DEFAULT_FORWARD_TIMEOUT_MS;
    };
    timeout_ms.clamp(MIN_FORWARD_TIMEOUT_MS, MAX_FORWARD_TIMEOUT_MS)
}

pub(super) fn weighted_forward_order(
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
pub(super) struct ForwardedTextureTicket {
    pub(super) s: i64,
    pub(super) h: String,
    pub(super) u: String,
    /// Expiry as seconds since the Unix epoch, stamped at signing and
    /// enforced by the JWT validation.
    pub(super) exp: u64,
}
