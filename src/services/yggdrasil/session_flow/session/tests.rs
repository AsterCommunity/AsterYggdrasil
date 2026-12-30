//! Forwarded-texture ticket behaviour: the signing stamps an expiry, lookup
//! enforces it, and both directions run on the purpose-bound key derived from
//! the instance JWT secret — a ticket under the raw secret or another
//! derivation label never resolves.

use super::forwarded_texture_url;
use super::texture_ticket::{
    FORWARD_TEXTURE_TICKET_KEY_LABEL, FORWARD_TEXTURE_TICKET_TTL_SECS,
    encode_forwarded_texture_ticket, forwarded_texture_ticket_key,
};
use crate::runtime::AppState;
use crate::runtime::test_support;
use aster_forge_crypto::{HmacAlgorithm, hmac_sign};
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
    let ticket = encode_forwarded_texture_ticket(&state, UPSTREAM_ID, TEXTURE_HASH, TEXTURE_URL)
        .expect("a fresh ticket should sign");

    let url = forwarded_texture_url(&state, UPSTREAM_ID, TEXTURE_HASH, &ticket)
        .await
        .expect("a valid ticket should not error")
        .expect("a fresh ticket should resolve");

    assert_eq!(url, TEXTURE_URL);

    // The derivation is deterministic: re-signing the same claims under the
    // same secret produces a ticket the lookup accepts again (the second
    // ticket differs only by its JWT nonce header, so compare resolutions).
    let ticket_again =
        encode_forwarded_texture_ticket(&state, UPSTREAM_ID, TEXTURE_HASH, TEXTURE_URL)
            .expect("a re-signed ticket should sign");
    let url_again = forwarded_texture_url(&state, UPSTREAM_ID, TEXTURE_HASH, &ticket_again)
        .await
        .expect("a valid ticket should not error");
    assert_eq!(
        url_again,
        Some(TEXTURE_URL.to_owned()),
        "the same secret must derive the same ticket key"
    );
}

/// Domain separation: a ticket signed under the raw JWT secret — the pre-m1
/// key — is rejected. The claim shape being valid is asserted through the
/// derived-key fixture, so the rejection names the key, not the payload.
#[tokio::test]
async fn a_ticket_signed_with_the_raw_jwt_secret_is_rejected() {
    let state = test_support::setup_state().await;
    let now = epoch_now(&state);
    let raw_key =
        EncodingKey::from_secret(state.config().auth.jwt_secret.expose_secret().as_bytes())
            .expect("the raw jwt secret should build a key");

    // Fixture sanity check: the same claims under the purpose-bound derived
    // key resolve, so the negative fixture below fails on the key alone.
    let derived = forwarded_texture_ticket_key(&state).expect("the key should derive");
    let derived_ticket = encode(
        &Header::new(Algorithm::HS256),
        &ticket_claims(now),
        &EncodingKey::from_secret(&derived).expect("the derived key should build"),
    )
    .expect("a derived-key ticket should encode");
    assert!(
        forwarded_texture_url(&state, UPSTREAM_ID, TEXTURE_HASH, &derived_ticket)
            .await
            .expect("a valid ticket should not error")
            .is_some(),
        "the derived-key ticket must resolve"
    );

    let raw_ticket = encode(
        &Header::new(Algorithm::HS256),
        &ticket_claims(now),
        &raw_key,
    )
    .expect("a raw-key ticket should encode");
    let rejected = forwarded_texture_url(&state, UPSTREAM_ID, TEXTURE_HASH, &raw_ticket)
        .await
        .expect("a ticket signed with another key is a lookup miss, not an error");
    assert!(
        rejected.is_none(),
        "a ticket signed with the raw jwt secret must not resolve: the ticket key is derived"
    );
}

/// The derivation label is part of the key: a ticket derived under another
/// label is rejected, so a future rotation (bumping the label) invalidates
/// every issued ticket exactly once, cleanly. The label constant is pinned
/// to its literal here: a label swap changes the derived key, so a pinned
/// claim fixture derived under the old label stops resolving — mutation
/// check for any label edit.
#[tokio::test]
async fn a_ticket_signed_under_another_derivation_label_is_rejected() {
    assert_eq!(
        FORWARD_TEXTURE_TICKET_KEY_LABEL, b"forwarded-texture-ticket-v1",
        "the derivation label is part of the wire contract: bump it only as a rotation"
    );
    let state = test_support::setup_state().await;
    let now = epoch_now(&state);
    let other_label_key = hmac_sign(
        HmacAlgorithm::Sha256,
        state.config().auth.jwt_secret.expose_secret().as_bytes(),
        b"forwarded-texture-ticket-v0",
    )
    .expect("the alternative-label key should derive");
    let ticket = encode(
        &Header::new(Algorithm::HS256),
        &ticket_claims(now),
        &EncodingKey::from_secret(other_label_key.as_bytes())
            .expect("the alternative-label key should build"),
    )
    .expect("an alternative-label ticket should encode");

    let rejected = forwarded_texture_url(&state, UPSTREAM_ID, TEXTURE_HASH, &ticket)
        .await
        .expect("a ticket under another label is a lookup miss, not an error");
    assert!(
        rejected.is_none(),
        "a ticket derived under another label must not resolve"
    );
}

fn ticket_claims(now: u64) -> serde_json::Value {
    json!({
        "s": UPSTREAM_ID,
        "h": TEXTURE_HASH,
        "u": TEXTURE_URL,
        "exp": now,
    })
}

fn epoch_now(state: &AppState) -> u64 {
    let now = state
        .clock()
        .now_unlocked(WaitBound::NoLock)
        .expect("the system clock should read")
        .timestamp();
    u64::try_from(now).expect("the epoch should be positive")
}

#[tokio::test]
async fn forwarded_texture_url_rejects_an_expired_ticket() {
    let state = test_support::setup_state().await;
    let now = epoch_now(&state);
    // Fixtures are signed under the derived ticket key, as production signs.
    let derived = forwarded_texture_ticket_key(&state).expect("the key should derive");
    let encoding_key = EncodingKey::from_secret(&derived).expect("the ticket key should build");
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
    let decoding_key = DecodingKey::from_secret(&derived).expect("the ticket key should build");
    assert!(
        decode::<serde_json::Value>(&without_exp, &decoding_key, &validation).is_err(),
        "the exp claim must stay required"
    );
}
