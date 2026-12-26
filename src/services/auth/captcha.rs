//! Visual captcha challenge service.

use crate::api::error_code::AsterErrorCode;
use crate::config::auth_runtime::RuntimeCaptchaPolicy;
use crate::errors::{AsterError, MapAsterErr, Result};
use crate::runtime::{
    CacheRuntimeState, DatabaseRuntimeState, RateLimitRuntimeState, RuntimeConfigRuntimeState,
};
use aster_forge_cache::{CacheExt, GcraDecision, GcraFallback, GcraLimit};
use aster_forge_crypto::TokenHash;
use aster_forge_db::clock::WaitBound;
use aster_forge_utils::numbers::{u32_to_usize, u64_to_usize};
use aster_forge_utils::reverse_dns::ReverseDns;
use captcha_rs::TextEngine;
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use std::num::NonZeroU32;
#[cfg(all(debug_assertions, feature = "openapi"))]
use utoipa::ToSchema;

const CACHE_KEY_PREFIX: &str = "auth:captcha:";
/// Namespace of one GCRA attempt bucket per challenge: the attempt budget
/// lives in the cache backend's atomic acquire, not in the cached challenge
/// entry (review 2026-12-20 m4).
const CAPTCHA_ATTEMPT_BUCKETS: ReverseDns =
    ReverseDns::new("com.astercosm.yggdrasil.captcha-attempts");
const CAPTCHA_CHARSET: &[char] = &[
    '2', '3', '4', '5', '6', '7', '8', '9', 'A', 'C', 'D', 'E', 'F', 'G', 'H', 'J', 'K', 'M', 'N',
    'P', 'Q', 'R', 'T', 'W', 'X', 'Y',
];

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
/// Visual captcha challenge handed to the client.
pub struct CaptchaChallengeResponse {
    /// Opaque id the client must echo back with its answer; answers are only
    /// stored as SHA-256 hashes server-side.
    pub challenge_id: String,
    /// Rendered challenge image as a base64 data payload.
    pub image_base64: String,
    /// MIME type of `image_base64` (currently `image/jpeg`).
    pub mime: String,
    /// Challenge validity in seconds; verification after that fails as expired.
    pub expires_in: u64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
struct CaptchaChallengeState {
    answer_hash: String,
    expires_at: DateTime<Utc>,
    /// The GCRA refill period for the attempt budget, pinned to the TTL the
    /// policy had at issuance: a later policy TTL change must not re-arm an
    /// existing challenge's budget (local CodeRabbit round, 2026-12-21).
    /// Challenges cached before this field existed carry no period and fall
    /// back to the current policy's TTL for that one upgrade window.
    #[serde(default)]
    budget_period_secs: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
/// Flow that may demand a captcha; resolves against the matching toggle in
/// the runtime captcha policy.
pub enum CaptchaRequirement {
    /// Password login.
    Login,
    /// Self-service registration.
    Register,
    /// Accepting an invitation.
    InvitationAccept,
    /// Resending a registration activation email.
    RegisterActivationResend,
}

impl CaptchaRequirement {
    fn is_required(self, policy: &RuntimeCaptchaPolicy) -> bool {
        match self {
            Self::Login => policy.login_required(),
            Self::Register => policy.register_required(),
            Self::InvitationAccept => policy.invitation_accept_required(),
            Self::RegisterActivationResend => policy.register_activation_resend_required(),
        }
    }
}

struct RenderedCaptchaChallenge {
    answer: String,
    image_base64: String,
}

/// Current captcha policy from the runtime config (presets, toggles, limits).
pub fn policy(state: &impl RuntimeConfigRuntimeState) -> RuntimeCaptchaPolicy {
    *state.runtime_config().captcha()
}

/// Renders a throwaway captcha image for admin previews of the active
/// preset; no challenge state is stored.
pub async fn preview_image(policy: &RuntimeCaptchaPolicy) -> Result<String> {
    let policy = *policy;
    let rendered = render_challenge_blocking(policy).await?;
    Ok(rendered.image_base64)
}

/// Issues a fresh captcha challenge: renders it with the active policy preset
/// and caches the answer hash under the policy TTL. The attempt limit is not
/// stored on the challenge — it is enforced by the challenge's GCRA bucket at
/// verification time.
pub async fn issue_challenge<S>(state: &S) -> Result<CaptchaChallengeResponse>
where
    S: CacheRuntimeState + DatabaseRuntimeState + RuntimeConfigRuntimeState,
{
    let policy = policy(state);
    let captcha = render_challenge_blocking(policy).await?;
    let challenge_id = aster_forge_utils::id::new_short_token();
    let state_value = CaptchaChallengeState {
        answer_hash: TokenHash::of(&normalize_answer(&captcha.answer)).into(),
        // No lock: the challenge lives in the cache, not in a locked row.
        expires_at: state
            .clock()
            .now_unlocked(WaitBound::NoLock)?
            .checked_add_signed(Duration::seconds(
                i64::try_from(policy.ttl_secs)
                    .map_aster_err_ctx("captcha ttl is too large", AsterError::internal_error)?,
            ))
            .ok_or_else(|| {
                AsterError::internal_error("captcha expiry out of representable range")
            })?,
        budget_period_secs: Some(policy.ttl_secs),
    };

    store_challenge(state, &challenge_id, &state_value, policy.ttl_secs).await;

    Ok(CaptchaChallengeResponse {
        challenge_id,
        image_base64: captcha.image_base64,
        mime: "image/jpeg".to_string(),
        expires_in: policy.ttl_secs,
    })
}

fn render_challenge(policy: &RuntimeCaptchaPolicy) -> Result<RenderedCaptchaChallenge> {
    let length = u64_to_usize(policy.length, "captcha length")?;
    let render = policy.preset.render_params();
    let compression = u8::try_from(render.compression).map_aster_err_with(|| {
        AsterError::internal_error(format!(
            "captcha compression exceeds u8 range: {}",
            render.compression
        ))
    })?;
    let interference_lines = u32_to_usize(render.interference_lines, "captcha interference lines")?;
    let interference_ellipses = u32_to_usize(
        render.interference_ellipses,
        "captcha interference ellipses",
    )?;
    let challenge = TextEngine::builder()
        .length(length)
        .chars(CAPTCHA_CHARSET.to_vec())
        .width(180)
        .height(render.height)
        .complexity(render.complexity)
        .interference_lines(interference_lines)
        .interference_ellipses(interference_ellipses)
        .distortion(render.distortion)
        .generate();
    // The JPEG quality replaces the builder-time compression knob of the 0.x renderer, and the
    // data URI keeps the `data:image/jpeg;base64,` payload the API contract has always carried.
    let image_base64 = challenge
        .to_jpeg_data_uri(compression)
        .map_aster_err_ctx("encode captcha image", AsterError::internal_error)?;
    Ok(RenderedCaptchaChallenge {
        answer: challenge.answer().to_string(),
        image_base64,
    })
}

/// Runs the CPU-bound image rendering on the blocking thread pool so it never
/// stalls the async worker while other requests are in flight.
async fn render_challenge_blocking(
    policy: RuntimeCaptchaPolicy,
) -> Result<RenderedCaptchaChallenge> {
    tokio::task::spawn_blocking(move || render_challenge(&policy))
        .await
        .map_aster_err_ctx("render captcha task", AsterError::internal_error)?
}

/// Enforces the captcha for `requirement` when the runtime policy enables it;
/// a no-op when the flow does not require one. Missing or empty
/// challenge/answer values fail as "captcha required".
pub async fn verify_if_required<S>(
    state: &S,
    requirement: CaptchaRequirement,
    challenge_id: Option<&str>,
    answer: Option<&str>,
) -> Result<()>
where
    S: CacheRuntimeState + DatabaseRuntimeState + RateLimitRuntimeState + RuntimeConfigRuntimeState,
{
    if !requirement.is_required(&policy(state)) {
        return Ok(());
    }
    let challenge_id = challenge_id
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(captcha_required_error)?;
    let answer = answer
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(captcha_required_error)?;
    verify_answer(state, challenge_id, answer).await
}

async fn verify_answer<S>(state: &S, challenge_id: &str, answer: &str) -> Result<()>
where
    S: CacheRuntimeState + DatabaseRuntimeState + RateLimitRuntimeState + RuntimeConfigRuntimeState,
{
    let Some(challenge) = get_challenge(state, challenge_id).await else {
        return Err(captcha_expired_error());
    };
    // No lock: the challenge lives in the cache, not in a locked row.
    let now = state.clock().now_unlocked(WaitBound::NoLock)?;
    if challenge.expires_at <= now {
        delete_challenge(state, challenge_id).await;
        return Err(captcha_expired_error());
    }
    let Some(period_secs) = challenge.budget_period_secs else {
        // A challenge cached before the GCRA budget existed carries no
        // period, and its old attempt counter is not readable here: retire
        // it and make the client fetch a fresh challenge, so an upgraded
        // in-flight challenge cannot start from a full budget.
        delete_challenge(state, challenge_id).await;
        return Err(captcha_expired_error());
    };

    // `TokenHash` compares in constant time.
    if TokenHash::of(&normalize_answer(answer)) == challenge.answer_hash.as_str() {
        delete_challenge(state, challenge_id).await;
        return Ok(());
    }

    // A wrong answer takes one token from the challenge's GCRA bucket: the
    // acquire is atomic per backend, so concurrent wrong answers cannot
    // undercount and widen the brute-force window (review 2026-12-20 m4).
    // The bucket's refill period is the TTL pinned at issuance, so a later
    // policy TTL change cannot re-arm an existing challenge; the attempt cap
    // is read from the current policy, so tightening
    // `auth_captcha_max_attempts` applies to challenges already in flight.
    let attempts = u32::try_from(policy(state).max_attempts)
        .ok()
        .and_then(NonZeroU32::new)
        .ok_or_else(|| AsterError::internal_error("captcha max attempts is out of range"))?;
    let limit = GcraLimit::new(std::time::Duration::from_secs(period_secs), attempts)
        .map_aster_err_ctx("captcha attempt budget", AsterError::internal_error)?;
    match state
        .rate_limiter()
        .acquire(
            &format!("{CAPTCHA_ATTEMPT_BUCKETS}:{challenge_id}"),
            limit,
            // Availability per product decision: a cache outage keeps the
            // challenge locally budgeted instead of failing every login.
            GcraFallback::Local,
        )
        .await
    {
        Ok(outcome) => match outcome.decision() {
            // The wrong answer spent the budget's last slot: it still earns
            // the invalid answer, and the challenge dies here so every later
            // answer on it is the plain expired one.
            GcraDecision::Allowed { remaining: 0 } => {
                delete_challenge(state, challenge_id).await;
                Err(captcha_invalid_error())
            }
            // Budget remains: the wrong answer counted, the challenge stays.
            GcraDecision::Allowed { .. } => Err(captcha_invalid_error()),
            // No budget was granted: the challenge already died with an
            // earlier or racing answer, so the honest answer is expired
            // (local CodeRabbit round, 2026-12-21).
            decision @ (GcraDecision::Limited { .. } | GcraDecision::Refused { .. }) => {
                tracing::debug!(?decision, "captcha attempt budget exhausted");
                delete_challenge(state, challenge_id).await;
                Err(captcha_expired_error())
            }
        },
        // No decision on a credential guard reads as "not admitted".
        Err(error) => {
            tracing::warn!(
                %error,
                "captcha attempt bucket gave no decision; treating it as exhausted"
            );
            delete_challenge(state, challenge_id).await;
            Err(captcha_expired_error())
        }
    }
}

fn cache_key(challenge_id: &str) -> String {
    format!("{CACHE_KEY_PREFIX}{challenge_id}")
}

async fn store_challenge<S>(
    state: &S,
    challenge_id: &str,
    challenge: &CaptchaChallengeState,
    ttl_secs: u64,
) where
    S: CacheRuntimeState,
{
    state
        .cache()
        .set(&cache_key(challenge_id), challenge, Some(ttl_secs))
        .await;
}

async fn get_challenge<S>(state: &S, challenge_id: &str) -> Option<CaptchaChallengeState>
where
    S: CacheRuntimeState,
{
    state.cache().get(&cache_key(challenge_id)).await
}

async fn delete_challenge<S>(state: &S, challenge_id: &str)
where
    S: CacheRuntimeState,
{
    state.cache().delete(&cache_key(challenge_id)).await;
}

fn normalize_answer(answer: &str) -> String {
    answer
        .trim()
        .chars()
        .filter(|value| !value.is_whitespace())
        .collect::<String>()
        .to_ascii_uppercase()
}

fn captcha_required_error() -> AsterError {
    AsterError::validation_error_code(
        AsterErrorCode::AuthCaptchaRequired,
        "captcha verification is required",
    )
}

fn captcha_invalid_error() -> AsterError {
    AsterError::validation_error_code(
        AsterErrorCode::AuthCaptchaInvalid,
        "captcha answer is invalid",
    )
}

fn captcha_expired_error() -> AsterError {
    AsterError::validation_error_code(
        AsterErrorCode::AuthCaptchaExpired,
        "captcha challenge is expired",
    )
}
