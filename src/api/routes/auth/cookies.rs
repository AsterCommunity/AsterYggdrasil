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

/// The external sign-in cookies' name, after the `__Host-` prefix on HTTPS and before a suffix per
/// sign-in: a browser with several sign-ins started keeps one cookie each.
const EXTERNAL_SIGN_IN_COOKIE: &str = "aster_external_sign_in_";
/// The prefix that keeps a sign-in cookie to this host and path `/` (HTTPS only).
const HOST_COOKIE_PREFIX: &str = "__Host-";
/// How long a sign-in cookie lives: the 10 minutes a login waits for its callback and the 60 a
/// pending sign-in (the mail step, the link page) may live after it. Forge bounds the sign-in
/// itself; the cookie only has to outlive it.
// TODO(forge-708): take the lifetime from `LoginStart::expires_at` once Forge answers it.
const EXTERNAL_SIGN_IN_COOKIE_SECS: i64 = 70 * 60;

fn external_sign_in_cookie_prefix(secure: bool) -> String {
    if secure {
        format!("{HOST_COOKIE_PREFIX}{EXTERNAL_SIGN_IN_COOKIE}")
    } else {
        EXTERNAL_SIGN_IN_COOKIE.to_owned()
    }
}

/// A new external sign-in's cookie, carrying its browser secret under a name of its own.
pub(super) fn build_external_sign_in_cookie(value: &str, secure: bool) -> Cookie<'static> {
    let suffix = uuid::Uuid::new_v4().simple().to_string();
    build_cookie(
        &format!("{}{suffix}", external_sign_in_cookie_prefix(secure)),
        "/",
        value,
        EXTERNAL_SIGN_IN_COOKIE_SECS,
        secure,
    )
}

/// The external sign-in cookies' values the request carries (on HTTPS only `__Host-` ones), at
/// most Forge's bound.
pub(super) fn external_sign_in_cookie_values(
    req: &actix_web::HttpRequest,
    secure: bool,
) -> Vec<String> {
    let prefix = external_sign_in_cookie_prefix(secure);
    req.cookies_0_18()
        .map(|cookies| {
            cookies
                .iter()
                .filter(|cookie| cookie.name().starts_with(&prefix))
                .take(aster_forge_auth::external::sign_in::MAX_BROWSER_PROOFS)
                .map(|cookie| cookie.value().to_owned())
                .collect()
        })
        .unwrap_or_default()
}
