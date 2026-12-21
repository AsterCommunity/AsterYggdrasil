//! Bounded reads for session-forward upstream response bodies.
//!
//! A session-forward upstream is a third-party Yggdrasil server, so its
//! response bodies are hostile input: a compromised or malicious upstream can
//! answer an anonymous `forwardedTextures` or `hasJoined` request with a huge
//! body and OOM the instance. Every outbound read goes through
//! [`read_forwarded_body`], which refuses bodies above the budget twice: a
//! declared Content-Length over the budget is rejected before a byte is
//! buffered, and the streamed read re-checks the same budget in case the
//! upstream lies about the length or omits it.

use std::fmt;

/// Byte budget for one session-forward upstream response body.
///
/// Aligned with the texture upload budget
/// ([`crate::config::yggdrasil::DEFAULT_YGGDRASIL_MAX_TEXTURE_UPLOAD_BYTES`]).
/// Unlike the upload setting this budget is deliberately not configurable: it
/// bounds this instance's own memory against a hostile upstream, not product
/// policy, so an admin cannot widen the OOM surface at runtime.
pub const MAX_FORWARDED_BODY_BYTES: u64 =
    crate::config::yggdrasil::DEFAULT_YGGDRASIL_MAX_TEXTURE_UPLOAD_BYTES;

/// Why a session-forward upstream response body was refused.
#[derive(Debug)]
pub(crate) enum ForwardedBodyError {
    /// The upstream declared a Content-Length above the budget.
    DeclaredLength(u64),
    /// The body grew past the budget while streaming: the upstream sent more
    /// than it declared, or sent no Content-Length at all.
    StreamedOverBudget,
    /// The body read failed mid-transfer.
    Read(reqwest::Error),
}

impl fmt::Display for ForwardedBodyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DeclaredLength(length) => write!(
                f,
                "upstream declared Content-Length {length}, above the {MAX_FORWARDED_BODY_BYTES} byte budget"
            ),
            Self::StreamedOverBudget => write!(
                f,
                "upstream response body grew past the {MAX_FORWARDED_BODY_BYTES} byte budget while streaming"
            ),
            Self::Read(error) => write!(f, "failed to read upstream response body: {error}"),
        }
    }
}

/// Reads a session-forward upstream response body under
/// [`MAX_FORWARDED_BODY_BYTES`] and returns the buffered bytes.
pub(crate) async fn read_forwarded_body(
    mut response: reqwest::Response,
) -> Result<Vec<u8>, ForwardedBodyError> {
    let declared = response.content_length();
    if let Some(length) = declared
        && length > MAX_FORWARDED_BODY_BYTES
    {
        return Err(ForwardedBodyError::DeclaredLength(length));
    }
    let mut body = declared
        .map(|length| Vec::with_capacity(usize::try_from(length).unwrap_or(0)))
        .unwrap_or_default();
    let mut total = 0u64;
    while let Some(chunk) = response.chunk().await.map_err(ForwardedBodyError::Read)? {
        let Ok(chunk_len) = u64::try_from(chunk.len()) else {
            return Err(ForwardedBodyError::StreamedOverBudget);
        };
        total = total.saturating_add(chunk_len);
        if total > MAX_FORWARDED_BODY_BYTES {
            return Err(ForwardedBodyError::StreamedOverBudget);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}
