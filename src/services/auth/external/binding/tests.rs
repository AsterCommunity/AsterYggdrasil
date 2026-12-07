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
    let flow = flow_with_binding(Some(proof.hash()));
    let accepted = ensure_initiating_browser(&flow, Some(&proof)).expect("proof should match");
    assert_eq!(accepted, &proof);
}

#[test]
fn missing_or_other_proof_is_refused() {
    let proof = RecoveryBrowserProof::generate();
    let flow = flow_with_binding(Some(proof.hash()));
    assert!(ensure_initiating_browser(&flow, None).is_err());
    let other = RecoveryBrowserProof::generate();
    assert!(ensure_initiating_browser(&flow, Some(&other)).is_err());
    // The stored hash itself is not a proof.
    let stored = RecoveryBrowserProof::from_cookie_value(&proof.hash());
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
fn proofs_are_looked_up_by_the_flow_token_hash() {
    let proof = RecoveryBrowserProof::generate();
    let flow = flow_with_binding(Some(proof.hash()));
    let key = binding_key("oev_flow");
    let proofs = RecoveryBrowserProofs::from_pairs([
        ("unrelated", "value"),
        (key.as_str(), proof.cookie_value()),
    ]);
    assert_eq!(proofs.for_flow(&flow), Some(&proof));
    assert!(
        RecoveryBrowserProofs::default().for_flow(&flow).is_none(),
        "no cookie, no proof"
    );
}

#[test]
fn generated_proofs_are_distinct_and_debug_hides_them() {
    let first = RecoveryBrowserProof::generate();
    let second = RecoveryBrowserProof::generate();
    assert_ne!(first, second);
    assert!(first.cookie_value().len() >= 43);
    assert!(!format!("{first:?}").contains(first.cookie_value()));
}
