//! Authentication cookie route helpers.

use crate::api::middleware::csrf;
use crate::services::auth::request::ACCESS_COOKIE;
use actix_web::cookie_0_18::time::Duration as CookieDuration;
use actix_web::cookie_0_18::{Cookie, SameSite};

pub(super) const REFRESH_COOKIE: &str = "aster_refresh";
const ACCESS_COOKIE_PATH: &str = "/";
const REFRESH_COOKIE_PATH: &str = "/api/v1/auth";

fn build_cookie(
    name: &str,
    path: &str,
    value: &str,
    max_age_secs: i64,
    secure: bool,
) -> Cookie<'static> {
    Cookie::build((name.to_string(), value.to_string()))
        .path(path.to_string())
        .http_only(true)
        .same_site(SameSite::Lax)
        .secure(secure)
        .max_age(CookieDuration::seconds(max_age_secs))
        .build()
}

fn clear_cookie(name: &str, path: &str, secure: bool) -> Cookie<'static> {
    Cookie::build((name.to_string(), ""))
        .path(path.to_string())
        .http_only(true)
        .secure(secure)
        .max_age(CookieDuration::ZERO)
        .build()
}

pub(super) fn build_access_cookie(value: &str, max_age_secs: i64, secure: bool) -> Cookie<'static> {
    build_cookie(
        ACCESS_COOKIE,
        ACCESS_COOKIE_PATH,
        value,
        max_age_secs,
        secure,
    )
}

pub(super) fn build_refresh_cookie(
    value: &str,
    max_age_secs: i64,
    secure: bool,
) -> Cookie<'static> {
    build_cookie(
        REFRESH_COOKIE,
        REFRESH_COOKIE_PATH,
        value,
        max_age_secs,
        secure,
    )
}

pub(super) fn clear_access_cookie(secure: bool) -> Cookie<'static> {
    clear_cookie(ACCESS_COOKIE, ACCESS_COOKIE_PATH, secure)
}

pub(super) fn clear_refresh_cookie(secure: bool) -> Cookie<'static> {
    clear_cookie(REFRESH_COOKIE, REFRESH_COOKIE_PATH, secure)
}

pub(super) fn build_csrf_cookie(value: &str, max_age_secs: i64, secure: bool) -> Cookie<'static> {
    Cookie::build((
        csrf::token_names().cookie_name().to_string(),
        value.to_string(),
    ))
    .path("/".to_string())
    .http_only(false)
    .same_site(SameSite::Lax)
    .secure(secure)
    .max_age(CookieDuration::seconds(max_age_secs))
    .build()
}

pub(super) fn clear_csrf_cookie(secure: bool) -> Cookie<'static> {
    Cookie::build((csrf::token_names().cookie_name().to_string(), ""))
        .path("/".to_string())
        .http_only(false)
        .same_site(SameSite::Lax)
        .secure(secure)
        .max_age(CookieDuration::ZERO)
        .build()
}

/// Per-flow external-recovery binding cookies: `<prefix><binding key>`, where the binding key
/// is the flow token hash. One cookie per flow, so two recoveries in the same browser do not
/// overwrite each other's proof.
pub(super) const RECOVERY_BINDING_COOKIE_PREFIX: &str = "aster_external_recovery_";
/// Every recovery step (start, confirm, password link) is under this path, and nothing else
/// needs the proof.
const RECOVERY_BINDING_COOKIE_PATH: &str = "/api/v1/auth/external-auth";

pub(super) fn recovery_binding_cookie_name(binding_key: &str) -> String {
    format!("{RECOVERY_BINDING_COOKIE_PREFIX}{binding_key}")
}

/// HttpOnly, `SameSite=Lax` (the confirm link is a top-level navigation from a mail client,
/// which `Strict` would strip the cookie from), Secure per the runtime cookie policy, and no
/// longer-lived than the recovery flow itself.
pub(super) fn build_recovery_binding_cookie(
    binding_key: &str,
    proof: &str,
    max_age_secs: i64,
    secure: bool,
) -> Cookie<'static> {
    build_cookie(
        &recovery_binding_cookie_name(binding_key),
        RECOVERY_BINDING_COOKIE_PATH,
        proof,
        max_age_secs,
        secure,
    )
}

pub(super) fn clear_recovery_binding_cookie(binding_key: &str, secure: bool) -> Cookie<'static> {
    clear_cookie(
        &recovery_binding_cookie_name(binding_key),
        RECOVERY_BINDING_COOKIE_PATH,
        secure,
    )
}
