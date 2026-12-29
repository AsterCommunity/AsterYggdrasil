//! Admin authorization middleware.

use actix_web::{
    Error, HttpMessage, ResponseError as _,
    dev::{Service, ServiceRequest, ServiceResponse, Transform, forward_ready},
};
use futures::future::{LocalBoxFuture, Ready, ok};
use std::rc::Rc;

use crate::errors::AsterError;
use crate::services::auth::local::AuthUserInfo;
use aster_yggdrasil_model::types::permission::PermissionId;
use aster_yggdrasil_model::types::user::UserRole;

/// Authorization middleware that only lets admin-role users through.
///
/// Reads the authenticated user placed by [`crate::api::middleware::auth::JwtAuth`]
/// from the request extensions and rejects everyone else with the stable
/// `auth.admin_required` error.
pub struct RequireAdmin;

/// Authorization middleware that lets admin-role users through, plus
/// operators holding one specific admin-area permission.
#[derive(Clone)]
pub struct RequireAdminOrScope {
    scope: PermissionId,
}

impl RequireAdminOrScope {
    /// Builds the gate for the given admin-area permission.
    pub const fn new(scope: PermissionId) -> Self {
        Self { scope }
    }
}

impl<S> Transform<S, ServiceRequest> for RequireAdmin
where
    S: Service<ServiceRequest, Response = ServiceResponse, Error = Error> + 'static,
{
    type Response = ServiceResponse;
    type Error = Error;
    type InitError = ();
    type Transform = RequireAdminMiddleware<S>;
    type Future = Ready<Result<Self::Transform, Self::InitError>>;

    fn new_transform(&self, service: S) -> Self::Future {
        ok(RequireAdminMiddleware {
            service: Rc::new(service),
        })
    }
}

impl<S> Transform<S, ServiceRequest> for RequireAdminOrScope
where
    S: Service<ServiceRequest, Response = ServiceResponse, Error = Error> + 'static,
{
    type Response = ServiceResponse;
    type Error = Error;
    type InitError = ();
    type Transform = RequireAdminOrScopeMiddleware<S>;
    type Future = Ready<Result<Self::Transform, Self::InitError>>;

    fn new_transform(&self, service: S) -> Self::Future {
        ok(RequireAdminOrScopeMiddleware {
            service: Rc::new(service),
            scope: self.scope.clone(),
        })
    }
}

/// Service produced by [`RequireAdminOrScope`]; enforces the admin-or-scope
/// rule per request.
pub struct RequireAdminOrScopeMiddleware<S> {
    service: Rc<S>,
    scope: PermissionId,
}

/// Service produced by [`RequireAdmin`]; enforces the admin-only rule per
/// request.
pub struct RequireAdminMiddleware<S> {
    service: Rc<S>,
}

impl<S> Service<ServiceRequest> for RequireAdminOrScopeMiddleware<S>
where
    S: Service<ServiceRequest, Response = ServiceResponse, Error = Error> + 'static,
{
    type Response = ServiceResponse;
    type Error = Error;
    type Future = LocalBoxFuture<'static, Result<Self::Response, Self::Error>>;

    forward_ready!(service);

    fn call(&self, req: ServiceRequest) -> Self::Future {
        let svc = self.service.clone();
        let scope = self.scope.clone();

        Box::pin(async move {
            let error = {
                let extensions = req.extensions();
                let Some(user) = extensions.get::<AuthUserInfo>() else {
                    return Err(AsterError::internal_error(
                        "missing authenticated user in request context",
                    )
                    .into());
                };
                let allowed = user.role.is_admin()
                    || (user.role == UserRole::Operator && user.operator_scopes.contains(&scope));
                (!allowed).then(|| AsterError::auth_admin_required("admin permission required"))
            };

            if let Some(error) = error {
                return Ok(req.into_response(error.error_response()));
            }

            svc.call(req).await
        })
    }
}

impl<S> Service<ServiceRequest> for RequireAdminMiddleware<S>
where
    S: Service<ServiceRequest, Response = ServiceResponse, Error = Error> + 'static,
{
    type Response = ServiceResponse;
    type Error = Error;
    type Future = LocalBoxFuture<'static, Result<Self::Response, Self::Error>>;

    forward_ready!(service);

    fn call(&self, req: ServiceRequest) -> Self::Future {
        let svc = self.service.clone();

        Box::pin(async move {
            let is_admin = {
                let extensions = req.extensions();
                let Some(user) = extensions.get::<AuthUserInfo>() else {
                    return Err(AsterError::internal_error(
                        "missing authenticated user in request context",
                    )
                    .into());
                };
                user.role.is_admin()
            };

            if !is_admin {
                let error = AsterError::auth_admin_required("admin role required");
                return Ok(req.into_response(error.error_response()));
            }

            svc.call(req).await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::user::account::UserEmailStanding;
    use crate::services::user::profile::{AvatarInfo, UserProfileInfo};
    use actix_web::HttpResponse;
    use actix_web::dev::fn_service;
    use actix_web::test;
    use aster_yggdrasil_model::types::permission::permission;
    use aster_yggdrasil_model::types::user::{AvatarSource, UserStatus};
    fn auth_user(role: UserRole, operator_scopes: Vec<PermissionId>) -> AuthUserInfo {
        AuthUserInfo {
            id: 42,
            username: "scope-user".to_string(),
            email: "scope-user@example.com".to_string(),
            email_standing: UserEmailStanding::Proven,
            email_change_pending: false,
            role,
            operator_scopes,
            status: UserStatus::Active,
            must_change_password: false,
            has_password: true,
            profile: UserProfileInfo {
                display_name: None,
                avatar: AvatarInfo {
                    source: AvatarSource::None,
                    url_512: None,
                    url_1024: None,
                    version: 0,
                },
            },
        }
    }

    async fn call_scope_gate(user: AuthUserInfo) -> Result<u16, Error> {
        let service = fn_service(|req: ServiceRequest| async move {
            Ok(req.into_response(HttpResponse::Ok().finish()))
        });
        let gate = RequireAdminOrScope::new(permission::admin::TEXTURE_LIBRARY)
            .new_transform(service)
            .await
            .expect("scope gate should build");
        let req = test::TestRequest::default().to_srv_request();
        req.extensions_mut().insert(user);
        gate.call(req)
            .await
            .map(|response| response.status().as_u16())
    }

    #[actix_web::test]
    async fn admin_or_scope_gate_allows_admin_without_scope_rows() {
        let status = call_scope_gate(auth_user(UserRole::Admin, Vec::new()))
            .await
            .unwrap();
        assert_eq!(status, 200);
    }

    #[actix_web::test]
    async fn admin_or_scope_gate_allows_operator_with_matching_scope() {
        let status = call_scope_gate(auth_user(
            UserRole::Operator,
            vec![permission::admin::TEXTURE_LIBRARY],
        ))
        .await
        .unwrap();
        assert_eq!(status, 200);
    }

    #[actix_web::test]
    async fn admin_or_scope_gate_rejects_operator_without_matching_scope_and_user() {
        // The gate renders its refusal as a 403 response (like JwtAuth) so the request
        // context survives to the completion log.
        let operator_status = call_scope_gate(auth_user(
            UserRole::Operator,
            vec![permission::admin::USERS],
        ))
        .await
        .unwrap();
        assert_eq!(operator_status, 403);

        let user_status = call_scope_gate(auth_user(UserRole::User, Vec::new()))
            .await
            .unwrap();
        assert_eq!(user_status, 403);
    }
}
