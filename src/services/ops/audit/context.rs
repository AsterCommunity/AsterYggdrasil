use actix_web::{HttpMessage, HttpRequest};
use aster_forge_utils::net::ClientAddress;

const MAX_AUDIT_USER_AGENT_LEN: usize = 512;

/// Actor identity plus request metadata captured at the audit call site.
/// `user_id` 0 is the reserved system actor for background and startup events.
#[derive(Clone)]
pub struct AuditContext {
    /// Acting user, or 0 for the reserved system actor.
    pub user_id: i64,
    /// Client IP, when one could be resolved.
    pub ip_address: Option<String>,
    /// User-Agent header truncated to 512 bytes, when present.
    pub user_agent: Option<String>,
}

/// Request metadata without an actor, extracted before authentication decides
/// who the acting user is.
#[derive(Clone)]
pub struct AuditRequestInfo {
    /// Client IP, when one could be resolved.
    pub ip_address: Option<String>,
    /// User-Agent header truncated to 512 bytes, when present.
    pub user_agent: Option<String>,
}

impl AuditContext {
    /// Context attributed to the reserved system actor (user 0) with no
    /// request metadata; used for background task and startup audit records.
    pub fn system() -> Self {
        Self {
            user_id: 0,
            ip_address: None,
            user_agent: None,
        }
    }

    /// Captures request metadata from the HTTP request and attributes it to
    /// the given acting user.
    pub fn from_request(req: &HttpRequest, user_id: i64) -> Self {
        AuditRequestInfo::from_request(req).to_context(user_id)
    }
}

impl AuditRequestInfo {
    /// Reads the client IP and the User-Agent, truncating the User-Agent to
    /// its audit length limit.
    ///
    /// The IP is the request's `ClientAddress`, which Forge's middleware
    /// resolved once from the trusted proxies. Without it (the middleware is
    /// missing, a wiring bug) the record keeps no address and one ERROR says
    /// so: the audited action itself still answers.
    pub fn from_request(req: &HttpRequest) -> Self {
        let client = req.extensions().get::<ClientAddress>().copied();
        if client.is_none() {
            tracing::error!(
                "audit request has no client address: ClientAddressMiddleware is missing"
            );
        }
        Self {
            ip_address: client.map(|client| client.ip().to_string()),
            user_agent: req
                .headers()
                .get(actix_web::http::header::USER_AGENT)
                .and_then(|value| value.to_str().ok())
                .map(|value| bounded_audit_value(value, MAX_AUDIT_USER_AGENT_LEN)),
        }
    }

    /// Attaches an acting user to the captured request metadata.
    pub fn to_context(&self, user_id: i64) -> AuditContext {
        AuditContext {
            user_id,
            ip_address: self.ip_address.clone(),
            user_agent: self.user_agent.clone(),
        }
    }
}

fn bounded_audit_value(value: &str, max_len: usize) -> String {
    if value.len() <= max_len {
        return value.to_string();
    }

    // Largest char boundary at or below max_len (0 is always a boundary).
    let end = value
        .char_indices()
        .map(|(index, _)| index)
        .take_while(|&index| index <= max_len)
        .last()
        .unwrap_or(0);
    value.get(..end).unwrap_or_default().to_string()
}

#[cfg(test)]
mod tests;
