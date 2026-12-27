//! Yggdrasil service metadata endpoint.

use crate::runtime::AppState;
use crate::services::yggdrasil::session_flow;
use actix_web::{HttpResponse, web};

const YGGDRASIL_METADATA_CACHE_CONTROL: &str = "no-cache, no-store, must-revalidate";

#[aster_forge_api_docs_macros::path(
    get,
    path = "/api/yggdrasil",
    tag = "yggdrasil",
    operation_id = "yggdrasil_metadata",
    responses(
        (status = 200, description = "authlib-injector Yggdrasil service metadata", body = aster_yggdrasil_protocol::YggdrasilMetaResp),
    ),
)]
/// Serves the authlib-injector service metadata document describing this
/// server's endpoint URLs and capabilities, marked must-revalidate.
pub async fn metadata(state: web::Data<AppState>) -> HttpResponse {
    tracing::debug!("serving yggdrasil metadata");
    HttpResponse::Ok()
        .insert_header(("Cache-Control", YGGDRASIL_METADATA_CACHE_CONTROL))
        .json(session_flow::metadata(state.get_ref()))
}
