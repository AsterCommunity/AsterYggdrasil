//! Forwarded-texture ticket behaviour: the signing stamps an expiry and the
//! lookup enforces it.

use super::{FORWARD_TEXTURE_TICKET_TTL_SECS, forwarded_texture_url};
use crate::runtime::test_support;
use aster_forge_db::clock::WaitBound;
use jsonwebtoken::{Algorithm, DecodingKey, EncodingKey, Header, Validation, decode, encode};
use secrecy::ExposeSecret;
use serde_json::json;

const UPSTREAM_ID: i64 = 7;
const TEXTURE_HASH: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const TEXTURE_URL: &str = "https://upstream.example.test/textures/skin.png";

#[tokio::test]
async fn forwarded_texture_url_accepts_a_fresh_ticket_and_returns_the_recorded_url() {
    let state = test_support::setup_state().await;
    let ticket =
        super::encode_forwarded_texture_ticket(&state, UPSTREAM_ID, TEXTURE_HASH, TEXTURE_URL)
            .expect("a fresh ticket should sign");

    let url = forwarded_texture_url(&state, UPSTREAM_ID, TEXTURE_HASH, &ticket)
        .await
        .expect("a valid ticket should not error")
        .expect("a fresh ticket should resolve");

    assert_eq!(url, TEXTURE_URL);
}

#[tokio::test]
async fn forwarded_texture_url_rejects_an_expired_ticket() {
    let state = test_support::setup_state().await;
    let now = state
        .clock()
        .now_unlocked(WaitBound::NoLock)
        .expect("the system clock should read")
        .timestamp();
    let now = u64::try_from(now).expect("the epoch should be positive");
    let encoding_key =
        EncodingKey::from_secret(state.config().auth.jwt_secret.expose_secret().as_bytes())
            .expect("the jwt encoding key should build");
    let expired = encode(
        &Header::new(Algorithm::HS256),
        &json!({
            "s": UPSTREAM_ID,
            "h": TEXTURE_HASH,
            "u": TEXTURE_URL,
            "exp": now.saturating_sub(FORWARD_TEXTURE_TICKET_TTL_SECS),
        }),
        &encoding_key,
    )
    .expect("an expired ticket should encode");

    // Sanity-check the fixture: the same claims inside the validity window resolve.
    let within_window = encode(
        &Header::new(Algorithm::HS256),
        &json!({
            "s": UPSTREAM_ID,
            "h": TEXTURE_HASH,
            "u": TEXTURE_URL,
            "exp": now,
        }),
        &encoding_key,
    )
    .expect("a ticket within its window should encode");
    assert!(
        forwarded_texture_url(&state, UPSTREAM_ID, TEXTURE_HASH, &within_window)
            .await
            .expect("a valid ticket should not error")
            .is_some(),
        "the same claims inside the validity window should resolve"
    );

    let rejected = forwarded_texture_url(&state, UPSTREAM_ID, TEXTURE_HASH, &expired)
        .await
        .expect("an expired ticket is a lookup miss, not an error");
    assert!(rejected.is_none(), "an expired ticket must not resolve");

    // A ticket without any exp claim is refused too: the claim is required.
    let without_exp = encode(
        &Header::new(Algorithm::HS256),
        &json!({
            "s": UPSTREAM_ID,
            "h": TEXTURE_HASH,
            "u": TEXTURE_URL,
        }),
        &encoding_key,
    )
    .expect("an exp-less ticket should encode");
    let validation = Validation::new(Algorithm::HS256);
    let decoding_key =
        DecodingKey::from_secret(state.config().auth.jwt_secret.expose_secret().as_bytes())
            .expect("the jwt decoding key should build");
    assert!(
        decode::<serde_json::Value>(&without_exp, &decoding_key, &validation).is_err(),
        "the exp claim must stay required"
    );
}
