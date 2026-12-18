use actix_web::{HttpRequest, HttpResponse, http::header, web::Bytes};

use aster_forge_crypto as hash;

pub(crate) fn weak_etag_for_bytes(bytes: &[u8]) -> String {
    format!("W/\"sha256-{}\"", hash::sha256_hex(bytes))
}

/// Strong ETag over `bytes`, for responses whose serialized body is a
/// deterministic function of the hashed input.
pub(crate) fn strong_etag_for_bytes(bytes: &[u8]) -> String {
    format!("\"sha256-{}\"", hash::sha256_hex(bytes))
}

pub(crate) fn weak_etag_for_sha256_hash(hash: &str) -> String {
    format!("W/\"sha256-{hash}\"")
}

pub(crate) fn not_modified_response(etag: String, cache_control: &'static str) -> HttpResponse {
    HttpResponse::NotModified()
        .insert_header((header::ETAG, etag))
        .insert_header((header::CACHE_CONTROL, cache_control))
        .finish()
}

/// Builds a conditional response from a caller-supplied weak ETag.
///
/// A matching `If-None-Match` short-circuits to an empty 304 without reading
/// the body; a miss attaches the ETag and cache policy to the body. Callers
/// with a stable content address (embedded assets, content-hashed previews)
/// must pass a precomputed digest so the per-request SHA-256 pass over the
/// full body disappears; callers without one compute
/// [`weak_etag_for_bytes`] themselves.
pub(crate) fn conditional_response(
    req: &HttpRequest,
    bytes: Bytes,
    etag: &str,
    content_type: &'static str,
    cache_control: &'static str,
) -> HttpResponse {
    let content_length = bytes.len().to_string();

    if request_etag_matches(req, etag) {
        return not_modified_response(etag.to_owned(), cache_control);
    }

    HttpResponse::Ok()
        .insert_header((header::ETAG, etag))
        .insert_header((header::CACHE_CONTROL, cache_control))
        .insert_header((header::CONTENT_LENGTH, content_length))
        .content_type(content_type)
        .body(bytes)
}

pub(crate) fn request_etag_matches(req: &HttpRequest, etag: &str) -> bool {
    req.headers()
        .get(header::IF_NONE_MATCH)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| if_none_match_contains(value, etag))
}

fn if_none_match_contains(value: &str, etag: &str) -> bool {
    value.split(',').any(|candidate| {
        let candidate = candidate.trim();
        candidate == "*" || normalized_etag(candidate) == normalized_etag(etag)
    })
}

fn normalized_etag(value: &str) -> &str {
    let value = value.trim();
    if value
        .get(..2)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("W/"))
    {
        value.get(2..).unwrap_or_default().trim()
    } else {
        value
    }
}

#[cfg(test)]
mod tests {
    use super::{if_none_match_contains, strong_etag_for_bytes, weak_etag_for_bytes};

    #[test]
    fn etag_uses_sha256_digest() {
        assert_eq!(
            weak_etag_for_bytes(b"abc"),
            "W/\"sha256-ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad\""
        );
    }

    #[test]
    fn strong_etag_uses_sha256_digest_without_weak_prefix() {
        assert_eq!(
            strong_etag_for_bytes(b"abc"),
            "\"sha256-ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad\""
        );
    }

    #[test]
    fn if_none_match_uses_weak_comparison_for_strong_tags() {
        let etag = "\"sha256-test\"";

        assert!(if_none_match_contains(etag, etag));
        assert!(if_none_match_contains("W/\"sha256-test\"", etag));
        assert!(if_none_match_contains("w/\"sha256-test\"", etag));
        assert!(!if_none_match_contains("sha256-test", etag));
        assert!(!if_none_match_contains("\"sha256-other\"", etag));
        assert!(!if_none_match_contains("", etag));
    }

    #[test]
    fn if_none_match_accepts_weak_or_strong_tag() {
        let etag = "W/\"sha256-test\"";

        assert!(if_none_match_contains(etag, etag));
        assert!(if_none_match_contains("\"sha256-test\"", etag));
        assert!(if_none_match_contains("\"other\", \"sha256-test\"", etag));
        assert!(if_none_match_contains("*", etag));
        assert!(!if_none_match_contains("\"other\"", etag));
    }
}
