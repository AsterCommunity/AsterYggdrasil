//! Browser binding for external-auth recovery flows.
//!
//! A recovery flow (email verification or password link) starts in the browser that finished
//! the provider callback. That browser receives a random proof in a per-flow HttpOnly cookie;
//! the flow row stores only its SHA-256 hash. Every later step (start, confirm, password link)
//! must present the proof. The flow token in the URL and the token in the verification mail are
//! capabilities anyone holding the link has; the proof is what ties the flow to one browser.
//!
//! Cookie names and attributes belong to the HTTP layer. This module only knows the binding
//! key (the flow token hash, which the cookie name embeds) and the proof value.

use std::collections::HashMap;
use std::fmt;

use base64::Engine as _;
use subtle::ConstantTimeEq as _;

use crate::errors::{AsterError, Result};
use aster_yggdrasil_model::entities::external_auth_email_verification_flow;

use super::normalize::token_hash;

const PROOF_BYTES: usize = 32;

/// The random value held by the initiating browser. `Debug` never shows it.
#[derive(Clone, PartialEq, Eq)]
pub struct RecoveryBrowserProof(String);

impl RecoveryBrowserProof {
    pub(super) fn generate() -> Self {
        let mut bytes = [0_u8; PROOF_BYTES];
        let mut rng = rand::rng();
        rand::RngExt::fill(&mut rng, &mut bytes);
        Self(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes))
    }

    /// Wraps a proof read back from the browser.
    pub fn from_cookie_value(value: &str) -> Self {
        Self(value.to_string())
    }

    /// Value to store in the browser's cookie.
    pub fn cookie_value(&self) -> &str {
        &self.0
    }

    pub(super) fn hash(&self) -> String {
        token_hash(&self.0)
    }
}

impl fmt::Debug for RecoveryBrowserProof {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("RecoveryBrowserProof(..)")
    }
}

/// Key the HTTP layer names a flow's binding cookie by: the hash of the flow token, which is
/// also the persisted `flow_token_hash`. It identifies the flow without revealing its token.
pub fn binding_key(flow_token: &str) -> String {
    token_hash(flow_token)
}

/// Every recovery proof the request carried, keyed by binding key. The verification link
/// names the flow only through its mail token, so confirm looks its proof up by the flow it
/// found instead of by a cookie name the request chose.
#[derive(Default)]
pub struct RecoveryBrowserProofs(HashMap<String, RecoveryBrowserProof>);

impl RecoveryBrowserProofs {
    /// Collects `(binding key, proof)` pairs read from the request cookies.
    pub fn from_pairs<'a>(pairs: impl IntoIterator<Item = (&'a str, &'a str)>) -> Self {
        Self(
            pairs
                .into_iter()
                .map(|(key, value)| {
                    (
                        key.to_string(),
                        RecoveryBrowserProof::from_cookie_value(value),
                    )
                })
                .collect(),
        )
    }

    pub(super) fn for_flow(
        &self,
        flow: &external_auth_email_verification_flow::Model,
    ) -> Option<&RecoveryBrowserProof> {
        self.0.get(&flow.flow_token_hash)
    }
}

impl fmt::Debug for RecoveryBrowserProofs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RecoveryBrowserProofs")
            .field("flows", &self.0.len())
            .finish()
    }
}

/// Refuses a recovery step unless the request proves it comes from the browser that started
/// the flow. A flow without a stored binding (created before bindings existed) is refused too:
/// it never gained a browser, so nothing can prove continuity for it. The stored hash is
/// compared in constant time. Returns the verified proof.
pub(super) fn ensure_initiating_browser<'a>(
    flow: &external_auth_email_verification_flow::Model,
    proof: Option<&'a RecoveryBrowserProof>,
) -> Result<&'a RecoveryBrowserProof> {
    match (flow.browser_binding_hash.as_deref(), proof) {
        (Some(expected), Some(proof))
            if bool::from(proof.hash().as_bytes().ct_eq(expected.as_bytes())) =>
        {
            Ok(proof)
        }
        _ => Err(AsterError::contact_verification_invalid(
            "external auth recovery must continue in the browser that started it",
        )),
    }
}

#[cfg(test)]
mod tests;
