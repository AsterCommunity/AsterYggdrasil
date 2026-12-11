use actix_web::HttpRequest;

use crate::runtime::AppConfigRuntimeState;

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
    pub fn from_request<S: AppConfigRuntimeState>(
        state: &S,
        req: &HttpRequest,
        user_id: i64,
    ) -> Self {
        AuditRequestInfo::from_request(state, req).to_context(user_id)
    }
}

impl AuditRequestInfo {
    /// Reads the client IP and the User-Agent, truncating the User-Agent to
    /// its audit length limit.
    ///
    /// The IP is the connection's peer, or the `X-Forwarded-For` hop when the
    /// peer is one of the configured trusted proxies; a forwarding header from
    /// any other peer is ignored, since every client can send one.
    pub fn from_request<S: AppConfigRuntimeState>(state: &S, req: &HttpRequest) -> Self {
        Self {
            ip_address: aster_forge_middleware::client_ip::actix::client_ip(
                req,
                &state.config().network_trust.trusted_proxies,
            )
            .map(|address| address.to_string()),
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

    let mut end = max_len;
    while !value.is_char_boundary(end) {
        end -= 1;
    }
    value[..end].to_string()
}

#[cfg(test)]
mod tests;
