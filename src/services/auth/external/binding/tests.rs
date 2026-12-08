use chrono::{DateTime, Utc};

use aster_yggdrasil_model::entities::external_auth_email_verification_flow;

use super::{RecoveryBrowserProof, RecoveryBrowserProofs, binding_key, ensure_initiating_browser};

fn flow_with_binding(binding_hash: Option<String>) -> external_auth_email_verification_flow::Model {
    let now = DateTime::<Utc>::UNIX_EPOCH;
    external_auth_email_verification_flow::Model {
        id: 7,
        provider_id: 1,
        identity_namespace: "https://issuer.example".to_string(),
        subject: "subject".to_string(),
        target_email: None,
        display_name_snapshot: None,
        preferred_username_snapshot: None,
        return_path: None,
        flow_token_hash: binding_key("oev_flow"),
        browser_binding_hash: binding_hash,
        verification_token_hash: None,
        email_requested_at: None,
        created_at: now,
        expires_at: now,
        consumed_at: None,
    }
}

#[test]
fn matching_proof_is_accepted() {
    let proof = RecoveryBrowserProof::generate();
    let flow = flow_with_binding(Some(proof.hash().into()));
    let accepted = ensure_initiating_browser(&flow, Some(&proof)).expect("proof should match");
    assert_eq!(accepted, &proof);
}

#[test]
fn missing_or_other_proof_is_refused() {
    let proof = RecoveryBrowserProof::generate();
    let flow = flow_with_binding(Some(proof.hash().into()));
    assert!(ensure_initiating_browser(&flow, None).is_err());
    let other = RecoveryBrowserProof::generate();
    assert!(ensure_initiating_browser(&flow, Some(&other)).is_err());
    // The stored hash itself is not a proof.
    let stored = RecoveryBrowserProof::from_cookie_value(proof.hash().as_str());
    assert!(ensure_initiating_browser(&flow, Some(&stored)).is_err());
}

#[test]
fn unbound_flow_is_refused_whatever_the_request_presents() {
    let flow = flow_with_binding(None);
    assert!(ensure_initiating_browser(&flow, None).is_err());
    let proof = RecoveryBrowserProof::generate();
    assert!(ensure_initiating_browser(&flow, Some(&proof)).is_err());
}

#[test]
fn proofs_are_matched_by_value_whatever_cookie_carried_them() {
    let proof = RecoveryBrowserProof::generate();
    let flow = flow_with_binding(Some(proof.hash().into()));
    let other = RecoveryBrowserProof::generate();
    // The flow token was replaced since: the cookie is still named after the old one.
    let proofs = RecoveryBrowserProofs::from_pairs([
        ("unrelated", other.cookie_value()),
        ("previous-key", proof.cookie_value()),
    ]);
    let (key, matched) = proofs.require_for(&flow).expect("bound proof should match");
    assert_eq!(key, "previous-key");
    assert_eq!(matched, &proof);

    let strangers = RecoveryBrowserProofs::from_pairs([(
        binding_key("oev_flow").as_str(),
        other.cookie_value(),
    )]);
    assert!(
        strangers.require_for(&flow).is_err(),
        "a cookie named after this flow is no proof without its value"
    );
    assert!(RecoveryBrowserProofs::default().require_for(&flow).is_err());
    let unbound = flow_with_binding(None);
    assert!(proofs.require_for(&unbound).is_err());
}

#[test]
fn generated_proofs_are_distinct_and_debug_hides_them() {
    let first = RecoveryBrowserProof::generate();
    let second = RecoveryBrowserProof::generate();
    assert_ne!(first, second);
    assert!(first.cookie_value().len() >= 43);
    assert!(!format!("{first:?}").contains(first.cookie_value()));
}
