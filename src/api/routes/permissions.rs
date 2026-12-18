//! Permission registry introspection routes; any authenticated account may
//! read the descriptor dictionary and its label translations so
//! player-facing labels render without admin privileges.

use crate::api::cache::{not_modified_response, request_etag_matches, strong_etag_for_bytes};
use crate::api::dto::PermissionLocalizationQuery;
use crate::api::middleware::rate_limit::IpRateLimits;
use crate::api::response::ApiResponse;
use crate::errors::Result;
use crate::runtime::AppState;
use crate::services::auth::local;
use actix_web::http::header;
use actix_web::{HttpRequest, HttpResponse, web};
#[cfg(all(debug_assertions, feature = "openapi"))]
use aster_yggdrasil_model::types::permission_localization::PermissionLocalizationBundle;
use aster_yggdrasil_model::types::{locale::LocaleTag, permission::PermissionKind};
use serde::Serialize;

/// Label bundles are per-account reads that change only with a deployment:
/// browsers keep them but must revalidate through the ETag every time.
const PERMISSION_LOCALIZATION_CACHE_CONTROL: &str = "private, no-cache";

#[derive(Debug, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(utoipa::ToSchema))]
/// One registered permission descriptor.
pub struct AdminPermissionInfo {
    /// Namespaced permission identifier.
    pub id: String,
    /// Semantic class (`admin_area` or `capability`).
    pub kind: PermissionKind,
    /// Message key of the label; translations are served by
    /// `GET /api/v1/permissions/localizations`.
    pub label_i18n_key: String,
    /// Default-locale (English) label, used when no translation is loaded.
    pub label: String,
    /// UI grouping hint.
    pub group: String,
}

#[derive(Debug, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(utoipa::ToSchema))]
/// Every permission the server considers valid at authorization boundaries.
pub struct AdminPermissionListResp {
    /// Registered descriptors ordered by identifier.
    pub permissions: Vec<AdminPermissionInfo>,
}

#[aster_forge_api_docs_macros::path(
    get,
    path = "/api/v1/permissions",
    tag = "permissions",
    operation_id = "list_admin_permissions",
    responses(
        (status = 200, description = "Registered permissions", body = inline(ApiResponse<AdminPermissionListResp>)),
        (status = 401, description = "Unauthorized"),
        (status = 429, description = "Per-IP api rate limit"),
    ),
    security(("bearer" = [])),
)]
/// Lists every registered permission descriptor, so permission editors and
/// player-facing capability badges can render labels without hardcoding an
/// identifier-to-display mapping.
pub async fn list_permissions(
    state: web::Data<AppState>,
    req: HttpRequest,
) -> Result<HttpResponse> {
    local::current_user(state.get_ref(), &req).await?;
    let registry = state.permission_registry();
    let permissions = registry
        .labeled()
        .map(|(descriptor, label)| AdminPermissionInfo {
            id: descriptor.id.as_str().to_string(),
            kind: descriptor.kind,
            label_i18n_key: descriptor.label_i18n_key.to_string(),
            label: label.to_string(),
            group: descriptor.group.to_string(),
        })
        .collect();
    Ok(HttpResponse::Ok().json(ApiResponse::ok(AdminPermissionListResp { permissions })))
}

#[aster_forge_api_docs_macros::path(
    get,
    path = "/api/v1/permissions/localizations",
    tag = "permissions",
    operation_id = "list_permission_localizations",
    params(PermissionLocalizationQuery),
    responses(
        (status = 200, description = "Permission label translations for the resolved locale", body = inline(ApiResponse<PermissionLocalizationBundle>)),
        (status = 304, description = "The client's cached bundle (If-None-Match) is current"),
        (status = 400, description = "Malformed locale tag"),
        (status = 401, description = "Unauthorized"),
        (status = 429, description = "Per-IP api rate limit"),
    ),
    security(("bearer" = [])),
)]
/// Returns every permission label translated into the locale resolved for
/// `locale` (exact, parent tag, then default), with a strong ETag over the
/// requested locale, resolved locale, and localization revision so clients
/// revalidate with `If-None-Match` and receive `304` while unchanged.
pub async fn list_permission_localizations(
    state: web::Data<AppState>,
    req: HttpRequest,
    query: web::Query<PermissionLocalizationQuery>,
) -> Result<HttpResponse> {
    local::current_user(state.get_ref(), &req).await?;
    let localization = state.permission_registry().localization();
    let requested = query
        .into_inner()
        .locale
        .unwrap_or_else(|| localization.default_locale().clone());
    let etag = permission_localization_etag(
        &requested,
        localization.resolve_locale(&requested),
        localization.revision(),
    );
    if request_etag_matches(&req, &etag) {
        return Ok(not_modified_response(
            etag,
            PERMISSION_LOCALIZATION_CACHE_CONTROL,
        ));
    }
    Ok(HttpResponse::Ok()
        .insert_header((header::ETAG, etag))
        .insert_header((header::CACHE_CONTROL, PERMISSION_LOCALIZATION_CACHE_CONTROL))
        .json(ApiResponse::ok(localization.bundle(&requested))))
}

/// Strong ETag covering everything the bundle body depends on: the echoed
/// requested locale, the locale whose messages are served, and the content
/// revision. Fields are NUL-separated so adjacent values cannot collide.
fn permission_localization_etag(
    requested: &LocaleTag,
    resolved: &LocaleTag,
    revision: &str,
) -> String {
    let mut input = Vec::with_capacity(
        requested
            .as_str()
            .len()
            .saturating_add(resolved.as_str().len())
            .saturating_add(revision.len())
            .saturating_add(3),
    );
    for field in [requested.as_str(), resolved.as_str(), revision] {
        input.extend_from_slice(field.as_bytes());
        input.push(0);
    }
    strong_etag_for_bytes(&input)
}

/// Registers the `/permissions` descriptor dictionary and label translation
/// routes.
pub fn configure(cfg: &mut web::ServiceConfig, rate_limits: &IpRateLimits) {
    cfg.service(
        web::scope("/permissions")
            .wrap(rate_limits.api())
            .route("", web::get().to(list_permissions))
            .route(
                "/localizations",
                web::get().to(list_permission_localizations),
            ),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tag(raw: &str) -> LocaleTag {
        LocaleTag::parse(raw).expect("valid locale")
    }

    #[test]
    fn etag_is_strong_and_covers_every_body_input() {
        let base = permission_localization_etag(&tag("zh-CN"), &tag("zh"), "rev");
        assert!(
            base.starts_with('"') && base.ends_with('"'),
            "strong ETag: {base}"
        );
        assert_eq!(
            base,
            permission_localization_etag(&tag("zh-CN"), &tag("zh"), "rev")
        );
        assert_ne!(
            base,
            permission_localization_etag(&tag("zh"), &tag("zh"), "rev")
        );
        assert_ne!(
            base,
            permission_localization_etag(&tag("zh-CN"), &tag("en"), "rev")
        );
        assert_ne!(
            base,
            permission_localization_etag(&tag("zh-CN"), &tag("zh"), "rev2")
        );
    }
}
