//! The CAPTCHA service: Forge's captcha kernel (`aster_forge_auth::captcha`) over the process's
//! cache, limiter and clock, with the error mapping and the response DTO the routes serve. The
//! policy the kernel enforces is the runtime settings' [`captcha_policy`](crate::config::auth_runtime::captcha_policy),
//! handed to the kernel at startup and pushed again by [`refresh_policy`] after every reload.

use std::sync::Arc;

use aster_forge_auth::captcha::{
    Captcha, CaptchaChallenge, CaptchaError, CaptchaPolicy, CaptchaPreview, CaptchaProof,
};
use aster_forge_cache::{CacheBackend, GcraLimiter};
use aster_forge_captcha::CaptchaProvider;
use aster_forge_captcha::providers::image::ImageProvider;
use aster_forge_utils::reverse_dns::ReverseDns;
use aster_forge_utils::time::TimeSource;
use serde::Serialize;
#[cfg(all(debug_assertions, feature = "openapi"))]
use utoipa::ToSchema;

use crate::api::error_code::AsterErrorCode;
use crate::errors::{AsterError, Result};
use crate::runtime::{CaptchaRuntimeState, MetricsRuntimeState, RuntimeConfigRuntimeState};

pub use aster_forge_auth::captcha::CaptchaRequirement;

/// The kernel's cache namespace: challenges under `:challenge:{id}`, attempt buckets under
/// `:attempts:{id}` — the key layout inside the namespace is Forge's. Challenges cached by the
/// pre-kernel implementation (2026-12 and earlier) live under other keys and expire unconverted
/// by their TTL, so an upgrade needs no migration.
pub const CAPTCHA_NAMESPACE: ReverseDns = ReverseDns::new("com.astercosm.yggdrasil.captcha");

/// Builds the process's one kernel: the image provider (the same renderer the service drew by
/// hand before Forge owned it), the process cache and limiter, the process clock, and the
/// policy the settings give.
#[must_use]
pub fn kernel(
    cache: Arc<dyn CacheBackend>,
    rate_limiter: GcraLimiter,
    time_source: Arc<dyn TimeSource>,
    policy: CaptchaPolicy,
) -> Arc<Captcha> {
    Arc::new(Captcha::new(
        cache,
        rate_limiter,
        time_source,
        CAPTCHA_NAMESPACE,
        CaptchaProvider::Image(Arc::new(ImageProvider)),
        policy,
    ))
}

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

/// Issues a fresh image challenge: Forge renders it with the policy's options and caches the
/// answer hash under the policy TTL. The attempt limit is not stored on the challenge — it is
/// enforced by the challenge's GCRA bucket at verification time.
///
/// # Errors
///
/// [`AsterError`] mapped from the kernel: a render failure answers
/// `503 auth.captcha_unavailable`.
pub async fn issue_challenge<S>(state: &S) -> Result<CaptchaChallengeResponse>
where
    S: CaptchaRuntimeState + MetricsRuntimeState,
{
    let challenge = state.captcha().challenge().await.map_err(captcha_error);
    let challenge = match challenge {
        Ok(challenge) => challenge,
        Err(error) => {
            state
                .metrics()
                .record_captcha_event("challenge", captcha_failure_status(&error));
            return Err(error);
        }
    };
    match challenge {
        CaptchaChallenge::Image {
            challenge_id,
            image_data_uri,
            mime,
            expires_in,
        } => {
            state.metrics().record_captcha_event("challenge", "issued");
            Ok(CaptchaChallengeResponse {
                challenge_id,
                image_base64: image_data_uri,
                mime: mime.to_owned(),
                expires_in,
            })
        }
        // The kernel is built with the image provider; a widget provider has no challenge
        // route here to serve.
        CaptchaChallenge::Widget { .. } => {
            state.metrics().record_captcha_event("challenge", "failed");
            Err(AsterError::internal_error(
                "the captcha provider is a widget, but the challenge route serves images",
            ))
        }
    }
}

/// Enforces the captcha for `requirement` when the policy enables it; a no-op when the flow
/// does not require one. Missing or empty challenge/answer values fail as "captcha required".
///
/// # Errors
///
/// [`AsterError`] mapped from the kernel (see [`captcha_error`]).
pub async fn verify_if_required<S>(
    state: &S,
    requirement: CaptchaRequirement,
    challenge_id: Option<&str>,
    answer: Option<&str>,
) -> Result<()>
where
    S: CaptchaRuntimeState + MetricsRuntimeState,
{
    let proof = CaptchaProof::challenge(challenge_id, answer);
    let result = state
        .captcha()
        .verify_if_required(requirement, proof)
        .await
        .map_err(captcha_error);
    let status = match &result {
        Ok(()) => "passed",
        Err(error) => captcha_failure_status(error),
    };
    state.metrics().record_captcha_event("verify", status);
    result
}

#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "only the four CAPTCHA refusal codes have dedicated labels; every other error is generic"
)]
fn captcha_failure_status(error: &AsterError) -> &'static str {
    match error.api_error_code() {
        AsterErrorCode::AuthCaptchaRequired => "required",
        AsterErrorCode::AuthCaptchaInvalid => "invalid",
        AsterErrorCode::AuthCaptchaExpired => "expired",
        AsterErrorCode::AuthCaptchaUnavailable => "unavailable",
        _ => "error",
    }
}

/// Renders a throwaway captcha image for an administrator's preview of `policy` (their unsaved
/// settings); no challenge state is stored.
///
/// # Errors
///
/// [`AsterError`] mapped from the kernel: a render failure answers
/// `503 auth.captcha_unavailable`.
pub async fn preview_image(
    state: &impl CaptchaRuntimeState,
    policy: &CaptchaPolicy,
) -> Result<String> {
    match state
        .captcha()
        .preview(policy)
        .await
        .map_err(captcha_error)?
    {
        CaptchaPreview::Image { image_data_uri, .. } => Ok(image_data_uri),
        CaptchaPreview::Widget { .. } => Err(AsterError::internal_error(
            "the captcha provider is a widget, but the preview serves images",
        )),
    }
}

/// Hands the kernel the policy the settings give now, after the runtime settings changed (a
/// reload, an administrator's write). The derived config follows the cache and keeps its last
/// good value while a stored value is refused, so there is no error path.
pub fn refresh_policy(state: &(impl CaptchaRuntimeState + RuntimeConfigRuntimeState)) {
    state
        .captcha()
        .set_policy(*state.runtime_config().captcha());
}

/// Maps the kernel's refusal into the API error: the three client refusals keep their codes, a
/// provider failure answers `503` (its cause logged, never passed to the client), and a clock
/// before the Unix epoch is an internal error.
fn captcha_error(error: CaptchaError) -> AsterError {
    match &error {
        CaptchaError::Required => AsterError::validation_error_code(
            AsterErrorCode::AuthCaptchaRequired,
            "captcha verification is required",
        ),
        CaptchaError::Invalid => AsterError::validation_error_code(
            AsterErrorCode::AuthCaptchaInvalid,
            "captcha answer is invalid",
        ),
        CaptchaError::Expired => AsterError::validation_error_code(
            AsterErrorCode::AuthCaptchaExpired,
            "captcha challenge is expired",
        ),
        CaptchaError::Unavailable(_) => {
            tracing::warn!(
                error = &error as &dyn std::error::Error,
                "captcha provider failed"
            );
            AsterError::service_unavailable_code(
                AsterErrorCode::AuthCaptchaUnavailable,
                "captcha provider is unavailable",
            )
        }
        CaptchaError::Clock => AsterError::internal_error("captcha clock is before the unix epoch"),
    }
}

#[cfg(test)]
mod tests {
    use super::captcha_failure_status;
    use crate::api::error_code::AsterErrorCode;
    use crate::errors::AsterError;

    #[test]
    fn failure_status_maps_every_captcha_code_and_falls_back_to_error() {
        for (error, expected) in [
            (
                AsterError::validation_error_code(AsterErrorCode::AuthCaptchaRequired, "required"),
                "required",
            ),
            (
                AsterError::validation_error_code(AsterErrorCode::AuthCaptchaInvalid, "invalid"),
                "invalid",
            ),
            (
                AsterError::validation_error_code(AsterErrorCode::AuthCaptchaExpired, "expired"),
                "expired",
            ),
            (
                AsterError::service_unavailable_code(
                    AsterErrorCode::AuthCaptchaUnavailable,
                    "unavailable",
                ),
                "unavailable",
            ),
            (AsterError::internal_error("unexpected"), "error"),
        ] {
            assert_eq!(captcha_failure_status(&error), expected);
        }
    }
}
