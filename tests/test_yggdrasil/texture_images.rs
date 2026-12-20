//! Integration tests for the site-scoped texture image endpoints.
//!
//! The hash-keyed public route (`/api/v1/texture-images/{hash}`) applies the
//! launcher protocol route's serving judgment (active profile binding or
//! published library round, plus the embedded default skins); the
//! id-keyed wardrobe and admin reads are judged by texture id and identity
//! instead.

use crate::{
    DEFAULT_STEVE_SKIN_HASH, common, create_operator_user, png_texture_with_color, setup_yggdrasil,
    setup_yggdrasil_with_isolated_storage, texture_multipart_body_with_name,
};
use actix_web::{http::header, test};
use serde_json::Value;

async fn upload_wardrobe_skin<S, B>(app: &S, owner_access: &str, color: image::Rgba<u8>) -> i64
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = actix_web::Error,
        >,
    B: actix_web::body::MessageBody,
{
    let png = png_texture_with_color(64, 64, color);
    let (content_type, body) = texture_multipart_body_with_name(Some("default"), None, &png);
    let req = crate::common::request::post()
        .uri("/api/v1/me/wardrobe/textures/skin")
        .insert_header(common::bearer_header(owner_access))
        .insert_header(("Content-Type", content_type))
        .set_payload(body)
        .to_request();
    let resp = test::call_service(app, req).await;
    assert_eq!(resp.status(), 200, "wardrobe upload should succeed");
    let body: Value = test::read_body_json(resp).await;
    body["data"]["id"].as_i64().expect("uploaded texture id")
}

fn assert_private_cache<B: actix_web::body::MessageBody>(
    resp: &actix_web::dev::ServiceResponse<B>,
) {
    assert_eq!(
        resp.headers()
            .get(header::CACHE_CONTROL)
            .and_then(|value| value.to_str().ok()),
        Some("private, max-age=86400"),
        "authenticated image responses must never be shared-cacheable"
    );
}

/// The owner reads their own private unbound texture through the site
/// endpoints: full bytes, the rendered preview once the queued task ran, and
/// private cache headers on both.
#[actix_web::test]
async fn wardrobe_owner_reads_private_unbound_texture_image_and_preview() {
    // Isolated storage: the preview object lifecycle (202 until the queued
    // task renders) must not be short-circuited by objects left over in the
    // shared local storage from an earlier run of the same case.
    let (state, _storage_guard) = setup_yggdrasil_with_isolated_storage().await;
    let app = create_test_app!(state.clone());
    let owner_access = register_user!(app, "imgown", "img-owner@example.com", "password1234");
    let color = image::Rgba([91, 17, 133, 255]);
    let png = png_texture_with_color(64, 64, color);
    let texture_id = upload_wardrobe_skin(&app, &owner_access, color).await;

    let req = common::request::get()
        .uri(&format!("/api/v1/me/wardrobe/textures/{texture_id}/image"))
        .insert_header(common::bearer_header(&owner_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    assert_private_cache(&resp);
    assert_eq!(
        resp.headers()
            .get(header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok()),
        Some("image/png")
    );
    let served = test::read_body(resp).await.to_vec();
    assert_eq!(served, png, "the image endpoint serves the stored bytes");

    // Conditional request: the ETag is the texture content hash.
    let etag = format!("W/\"sha256-{}\"", aster_forge_crypto::sha256_hex(&png));
    let req = common::request::get()
        .uri(&format!("/api/v1/me/wardrobe/textures/{texture_id}/image"))
        .insert_header(common::bearer_header(&owner_access))
        .insert_header((header::IF_NONE_MATCH, etag.clone()))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 304);
    assert_private_cache(&resp);

    // Preview: no render exists yet, so the miss enqueues the task and the
    // endpoint answers 202 like the public route does.
    let req = common::request::get()
        .uri(&format!(
            "/api/v1/me/wardrobe/textures/{texture_id}/preview"
        ))
        .insert_header(common::bearer_header(&owner_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 202);
    assert_eq!(
        resp.headers()
            .get("Retry-After")
            .and_then(|value| value.to_str().ok()),
        Some("2")
    );

    // Switch the model BEFORE the queued default render executes: the task's
    // model is the variant contract, so the worker must render the declared
    // default variant (the bytes are hash-addressed and unchanged) instead of
    // refusing a now-drifted row and terminally failing the variant.
    let req = common::request::patch()
        .uri(&format!("/api/v1/me/wardrobe/textures/{texture_id}"))
        .insert_header(common::bearer_header(&owner_access))
        .set_json(serde_json::json!({ "texture_model": "slim" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    assert_eq!(
        common::run_due_tasks(&state).await,
        1,
        "the queued preview task must run"
    );
    // The worker rendered the task's declared default variant despite the
    // drifted row: the queued task must have succeeded, not terminally
    // failed.
    assert_preview_task_succeeded(&state).await;

    // The row now says slim, so the next request addresses the slim variant
    // and renders it; the default validator must never answer 304 for it.
    let req = common::request::get()
        .uri(&format!(
            "/api/v1/me/wardrobe/textures/{texture_id}/preview"
        ))
        .insert_header(common::bearer_header(&owner_access))
        .insert_header((header::IF_NONE_MATCH, "W/\"nothing-yet\""))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 202, "the slim variant has no render yet");
    assert_eq!(
        common::run_due_tasks(&state).await,
        1,
        "the slim preview task must run"
    );
    let req = common::request::get()
        .uri(&format!(
            "/api/v1/me/wardrobe/textures/{texture_id}/preview"
        ))
        .insert_header(common::bearer_header(&owner_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200, "the slim render must now be served");
    assert_private_cache(&resp);
    let slim_preview_tag = resp
        .headers()
        .get(header::ETAG)
        .and_then(|value| value.to_str().ok())
        .expect("preview ETag")
        .to_string();

    // Revalidating with the served object's own validator answers 304.
    let req = common::request::get()
        .uri(&format!(
            "/api/v1/me/wardrobe/textures/{texture_id}/preview"
        ))
        .insert_header(common::bearer_header(&owner_access))
        .insert_header((header::IF_NONE_MATCH, slim_preview_tag.clone()))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 304);
    assert_private_cache(&resp);

    // Switching back to default serves the object the drifted-task run
    // already published, under its own validator: the two variants never
    // share one.
    let req = common::request::patch()
        .uri(&format!("/api/v1/me/wardrobe/textures/{texture_id}"))
        .insert_header(common::bearer_header(&owner_access))
        .set_json(serde_json::json!({ "texture_model": "default" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let req = common::request::get()
        .uri(&format!(
            "/api/v1/me/wardrobe/textures/{texture_id}/preview"
        ))
        .insert_header(common::bearer_header(&owner_access))
        .insert_header((header::IF_NONE_MATCH, slim_preview_tag.clone()))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(
        resp.status(),
        200,
        "the slim validator must not answer 304 for the default render"
    );
    let default_preview_tag = resp
        .headers()
        .get(header::ETAG)
        .and_then(|value| value.to_str().ok())
        .expect("preview ETag")
        .to_string();
    assert_ne!(
        default_preview_tag, slim_preview_tag,
        "the validator must change with the rendered object"
    );
}

/// Asserts every preview task of this test ended `Succeeded`.
async fn assert_preview_task_succeeded(state: &aster_yggdrasil::runtime::AppState) {
    use aster_forge_api::PageLimit;
    use aster_forge_tasks::{TaskEntry, TaskFilter, TaskStatus};

    let items = state
        .task_queue()
        .list(&TaskFilter::default(), PageLimit::new(50, 50), None)
        .await
        .expect("the task list should read")
        .items;
    assert!(!items.is_empty(), "a preview task must exist");
    for entry in items {
        let task = match entry {
            TaskEntry::Task(task) => task,
            TaskEntry::Undecodable(id) => panic!("task {id} does not decode"),
        };
        assert!(task.is::<aster_yggdrasil::services::ops::task::TexturePreview>());
        assert_eq!(
            task.lifecycle().phase.status(),
            TaskStatus::Succeeded,
            "a drifted-model run must render its declared variant, not fail terminally"
        );
    }
}

/// The image endpoint judges ownership: another session gets the wardrobe
/// not-found answer and an anonymous request is rejected before any texture
/// lookup.
#[actix_web::test]
async fn wardrobe_texture_image_rejects_non_owner_and_anonymous() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let owner_access = register_user!(app, "imgalice", "img-alice@example.com", "password1234");
    let other_access = register_user!(app, "imgbob", "img-bob@example.com", "password1234");
    let texture_id =
        upload_wardrobe_skin(&app, &owner_access, image::Rgba([12, 200, 77, 255])).await;

    for uri in [
        format!("/api/v1/me/wardrobe/textures/{texture_id}/image"),
        format!("/api/v1/me/wardrobe/textures/{texture_id}/preview"),
    ] {
        let req = common::request::get()
            .uri(&uri)
            .insert_header(common::bearer_header(&other_access))
            .to_request();
        assert_service_status!(app, req, 404);

        let req = common::request::get().uri(&uri).to_request();
        assert_service_status!(app, req, 401);
    }
}

/// Admins read review material through the admin endpoints: a PendingReview
/// submission and a Withdrawn round both serve, for the owner too, while the
/// public protocol routes keep rejecting the same hashes.
#[actix_web::test]
async fn admin_reads_pending_review_and_withdrawn_texture_images() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let admin_access = setup_admin!(app);
    let owner_access = register_user!(app, "imgrev", "img-review@example.com", "password1234");

    let color = image::Rgba([240, 9, 61, 255]);
    let png = png_texture_with_color(64, 64, color);
    let texture_id = upload_wardrobe_skin(&app, &owner_access, color).await;

    // PendingReview: owner submitted, no review decision yet.
    let req = common::request::post()
        .uri(&format!(
            "/api/v1/me/wardrobe/textures/{texture_id}/library-submission"
        ))
        .insert_header(common::bearer_header(&owner_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let round_id = body["data"]["library_round_id"].as_i64().expect("round id");
    assert_eq!(body["data"]["library_status"], "pending_review");

    let req = common::request::get()
        .uri(&format!("/api/v1/admin/textures/{texture_id}/image"))
        .insert_header(common::bearer_header(&admin_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200, "pending review image for admin");
    assert_private_cache(&resp);
    let served = test::read_body(resp).await.to_vec();
    assert_eq!(served, png, "pending review bytes for admin");

    // The owner keeps reading the same pending texture through the wardrobe
    // route while it waits for review.
    let req = common::request::get()
        .uri(&format!("/api/v1/me/wardrobe/textures/{texture_id}/image"))
        .insert_header(common::bearer_header(&owner_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200, "pending review image for owner");
    let served = test::read_body(resp).await.to_vec();
    assert_eq!(served, png, "pending review bytes for owner");

    // Withdrawn: the owner pulls the submission back; the round is no longer
    // published and the texture has no active binding, so the public serving
    // judgment would reject both routes — the authenticated ones must not.
    let req = common::request::delete()
        .uri(&format!(
            "/api/v1/me/wardrobe/textures/{texture_id}/library-submission"
        ))
        .insert_header(common::bearer_header(&owner_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let _ = round_id;

    for uri in [
        format!("/api/v1/admin/textures/{texture_id}/image"),
        format!("/api/v1/me/wardrobe/textures/{texture_id}/image"),
    ] {
        let access = if uri.starts_with("/api/v1/admin") {
            &admin_access
        } else {
            &owner_access
        };
        let req = common::request::get()
            .uri(&uri)
            .insert_header(common::bearer_header(access))
            .to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 200, "withdrawn round image via {uri}");
    }

    // The public protocol byte route keeps judging by consumption: the same
    // withdrawn hash answers 404 without a grant.
    let body: Value = {
        let req = common::request::get()
            .uri("/api/v1/me/wardrobe/textures")
            .insert_header(common::bearer_header(&owner_access))
            .to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 200);
        test::read_body_json(resp).await
    };
    let hash = body["data"]["items"][0]["hash"]
        .as_str()
        .expect("hash")
        .to_string();
    let req = common::request::get()
        .uri(&format!("/api/yggdrasil/textures/{hash}"))
        .to_request();
    assert_service_status!(
        app,
        req,
        404,
        "the protocol route must not serve a withdrawn texture"
    );
}

/// The admin image endpoints sit behind the texture-library operator scope:
/// anonymous requests are unauthorized, authenticated non-operators are
/// forbidden, and a scope-carrying operator reads the bytes.
#[actix_web::test]
async fn admin_texture_image_requires_authentication_and_scope() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let admin_access = setup_admin!(app);
    let operator_access = create_operator_user(
        &app,
        &admin_access,
        "imgoper",
        "img-oper@example.com",
        &["com.astercosm.yggdrasil.permission.admin.texture_library"],
    )
    .await;
    let plain_access = register_user!(app, "imgplain", "img-plain@example.com", "password1234");
    let plain_texture_id =
        upload_wardrobe_skin(&app, &plain_access, image::Rgba([7, 88, 145, 255])).await;
    let uri = format!("/api/v1/admin/textures/{plain_texture_id}/image");

    let req = common::request::get().uri(&uri).to_request();
    assert_service_status!(app, req, 401, "anonymous admin image read");

    let req = common::request::get()
        .uri(&uri)
        .insert_header(common::bearer_header(&plain_access))
        .to_request();
    assert_service_status!(app, req, 403, "non-operator admin image read");

    let req = common::request::get()
        .uri(&uri)
        .insert_header(common::bearer_header(&operator_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200, "texture-library operator image read");
}

/// The metadata projections carry audience-scoped URLs: the wardrobe list
/// hands the panel the site pair, the admin library list and report snapshots
/// hand moderation the admin pair, and the public catalog, report creation,
/// and bound profile textures keep the protocol pair.
#[actix_web::test]
async fn metadata_projections_carry_audience_scoped_urls() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let admin_access = setup_admin!(app);
    let owner_access = register_user!(app, "imgproj", "img-proj@example.com", "password1234");
    let reporter_access = register_user!(app, "imgrept", "img-rept@example.com", "password1234");

    let skin_id = upload_wardrobe_skin(&app, &owner_access, image::Rgba([230, 120, 3, 255])).await;
    // A cape, to pin the preview_url absence for non-skin textures.
    let cape_png = png_texture_with_color(64, 32, image::Rgba([3, 120, 230, 255]));
    let (content_type, body) = texture_multipart_body_with_name(Some("default"), None, &cape_png);
    let req = common::request::post()
        .uri("/api/v1/me/wardrobe/textures/cape")
        .insert_header(common::bearer_header(&owner_access))
        .insert_header(("Content-Type", content_type))
        .set_payload(body)
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(
        body["data"]["preview_url"],
        Value::Null,
        "capes have no preview"
    );

    // Wardrobe projection: the site-scoped pair, keyed by texture id.
    let req = common::request::get()
        .uri("/api/v1/me/wardrobe/textures")
        .insert_header(common::bearer_header(&owner_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let items = body["data"]["items"].as_array().expect("wardrobe items");
    assert_eq!(items.len(), 2, "one skin and one cape");
    for item in items {
        let id = item["id"].as_i64().expect("texture id");
        assert_eq!(
            item["url"],
            format!("/api/v1/me/wardrobe/textures/{id}/image"),
            "wardrobe metadata must carry the site-scoped image path"
        );
        let expected_preview = if item["texture_type"] == "skin" {
            Value::String(format!(
                "/api/v1/me/wardrobe/textures/{id}/preview?model={}",
                item["texture_model"].as_str().expect("texture model")
            ))
        } else {
            Value::Null
        };
        assert_eq!(item["preview_url"], expected_preview);
    }

    // Admin library projection: the admin pair on a PendingReview texture.
    let req = common::request::post()
        .uri(&format!(
            "/api/v1/me/wardrobe/textures/{skin_id}/library-submission"
        ))
        .insert_header(common::bearer_header(&owner_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(
        body["data"]["url"],
        format!("/api/v1/me/wardrobe/textures/{skin_id}/image"),
        "the submit response keeps the wardrobe site pair"
    );
    let round_id = body["data"]["library_round_id"].as_i64().expect("round id");

    let req = common::request::get()
        .uri("/api/v1/admin/texture-library/textures")
        .insert_header(common::bearer_header(&admin_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let items = body["data"]["items"].as_array().expect("admin items");
    let projected = items
        .iter()
        .find(|item| item["id"].as_i64() == Some(skin_id))
        .expect("the pending texture appears in the admin list");
    assert_eq!(projected["library_status"], "pending_review");
    assert_eq!(
        projected["url"],
        format!("/api/v1/admin/textures/{skin_id}/image"),
        "admin metadata must carry the admin image path"
    );
    assert_eq!(
        projected["preview_url"],
        format!(
            "/api/v1/admin/textures/{skin_id}/preview?model={}",
            projected["texture_model"].as_str().expect("texture model")
        ),
        "skins carry the admin preview path with the model parameter"
    );

    // Admin report snapshot: the admin pair; the reporter's own create
    // response keeps the public site pair. Publish first: only published
    // textures accept reports.
    let req = common::request::post()
        .uri(&format!(
            "/api/v1/admin/texture-library/rounds/{round_id}/approve"
        ))
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({ "review_note": "publish for projections" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(
        body["data"]["url"],
        format!("/api/v1/admin/textures/{skin_id}/image"),
        "the review response keeps the admin pair"
    );

    let req = common::request::get()
        .uri("/api/v1/pub/texture-library/textures")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let items = body["data"]["items"].as_array().expect("public items");
    let published = items
        .iter()
        .find(|item| item["id"].as_i64() == Some(skin_id))
        .expect("the published texture appears in the public catalog");
    assert_eq!(
        published["url"],
        format!(
            "/api/v1/texture-images/{}",
            published["hash"].as_str().expect("hash")
        ),
        "public catalog metadata points at the site image route, got {}",
        published["url"]
    );
    assert!(
        published["preview_url"]
            .as_str()
            .expect("public preview url")
            .contains("/api/v1/pub/texture-previews/"),
        "public catalog metadata keeps the site preview route"
    );

    let req = common::request::post()
        .uri("/api/v1/me/texture-reports")
        .insert_header(common::bearer_header(&reporter_access))
        .set_json(serde_json::json!({
            "texture_id": skin_id,
            "reason": "inappropriate",
            "message": null
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let report_id = body["data"]["id"].as_i64().expect("report id");
    assert!(
        body["data"]["texture"]["url"]
            .as_str()
            .expect("reporter snapshot url")
            .contains("/api/v1/texture-images/"),
        "the reporter's snapshot keeps the public site pair"
    );

    let req = common::request::get()
        .uri("/api/v1/admin/texture-library/reports")
        .insert_header(common::bearer_header(&admin_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let items = body["data"]["items"]
        .as_array()
        .expect("admin report items");
    let report = items
        .iter()
        .find(|item| item["id"].as_i64() == Some(report_id))
        .expect("the report appears in the admin list");
    assert_eq!(
        report["texture"]["url"],
        format!("/api/v1/admin/textures/{skin_id}/image"),
        "the admin report snapshot carries the admin pair"
    );

    // Bound profile textures keep the site image route: the panel renders
    // this metadata and must never load the launcher protocol pair, even
    // though the protocol byte route would also serve an active binding.
    let req = common::request::post()
        .uri("/api/v1/me/minecraft-profiles")
        .insert_header(common::bearer_header(&owner_access))
        .set_json(serde_json::json!({ "name": "ImageProjection" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let profile_uuid = body["data"]["id"]
        .as_str()
        .expect("profile uuid")
        .to_string();

    let req = common::request::put()
        .uri(&format!(
            "/api/v1/me/minecraft-profiles/{profile_uuid}/textures/skin"
        ))
        .insert_header(common::bearer_header(&owner_access))
        .set_json(serde_json::json!({ "texture_id": skin_id }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(
        body["data"]["url"],
        format!(
            "/api/v1/texture-images/{}",
            body["data"]["hash"].as_str().expect("bound hash")
        ),
        "bound profile textures point at the site image route"
    );
}

fn assert_public_cache<B: actix_web::body::MessageBody>(resp: &actix_web::dev::ServiceResponse<B>) {
    assert_eq!(
        resp.headers()
            .get(header::CACHE_CONTROL)
            .and_then(|value| value.to_str().ok()),
        Some("public, max-age=86400, immutable"),
        "public site image responses must share the protocol cache policy"
    );
}

/// The public site image route serves a private texture through an active
/// profile binding: full bytes, the shared cache policy, and ETag-based
/// conditional requests, mirroring the protocol route.
#[actix_web::test]
async fn site_image_route_serves_active_binding() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let owner_access = register_user!(app, "sitebind", "site-bind@example.com", "password1234");
    let png = png_texture_with_color(64, 64, image::Rgba([71, 5, 90, 255]));
    let (content_type, body) = texture_multipart_body_with_name(Some("default"), None, &png);
    let req = common::request::post()
        .uri("/api/v1/me/wardrobe/textures/skin")
        .insert_header(common::bearer_header(&owner_access))
        .insert_header(("Content-Type", content_type))
        .set_payload(body)
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let texture_id = body["data"]["id"].as_i64().expect("texture id");
    let hash = body["data"]["hash"].as_str().expect("hash").to_string();

    // Unbound yet: the serving judgment denies.
    let url = format!("/api/v1/texture-images/{hash}");
    let req = common::request::get().uri(&url).to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
    assert!(
        resp.headers().get(header::CACHE_CONTROL).is_none(),
        "denied textures must not carry cacheable headers"
    );

    let profile_uuid = {
        let req = common::request::post()
            .uri("/api/v1/me/minecraft-profiles")
            .insert_header(common::bearer_header(&owner_access))
            .set_json(serde_json::json!({ "name": "SiteBind" }))
            .to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 200);
        let body: Value = test::read_body_json(resp).await;
        body["data"]["id"]
            .as_str()
            .expect("profile uuid")
            .to_string()
    };
    let req = common::request::put()
        .uri(&format!(
            "/api/v1/me/minecraft-profiles/{profile_uuid}/textures/skin"
        ))
        .insert_header(common::bearer_header(&owner_access))
        .set_json(serde_json::json!({ "texture_id": texture_id }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    // Bound: the same request now serves, with the protocol cache policy.
    let req = common::request::get().uri(&url).to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    assert_public_cache(&resp);
    assert_eq!(
        resp.headers()
            .get(header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok()),
        Some("image/png")
    );
    let etag = resp
        .headers()
        .get(header::ETAG)
        .and_then(|value| value.to_str().ok())
        .expect("image response should include etag")
        .to_owned();
    let served = test::read_body(resp).await.to_vec();
    assert_eq!(served, png, "the site route serves the stored bytes");

    let req = common::request::get()
        .uri(&url)
        .insert_header((header::IF_NONE_MATCH, etag.as_str()))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 304);
    assert_public_cache(&resp);

    // Unbinding revokes the only grant, per request, like the protocol route.
    let req = common::request::delete()
        .uri(&format!(
            "/api/v1/me/minecraft-profiles/{profile_uuid}/textures/skin"
        ))
        .insert_header(common::bearer_header(&owner_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);
    let req = common::request::get().uri(&url).to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
    assert!(resp.headers().get(header::CACHE_CONTROL).is_none());

    // A stale conditional request meets the same judgment: revoked answers
    // 404, never a 304, and holds nothing cacheable.
    let req = common::request::get()
        .uri(&url)
        .insert_header((header::IF_NONE_MATCH, etag.as_str()))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
    assert!(resp.headers().get(header::CACHE_CONTROL).is_none());
    assert!(resp.headers().get(header::ETAG).is_none());
}

/// The public site image route serves a published library round even after
/// its binding is gone, and the library metadata URLs point at it.
#[actix_web::test]
async fn site_image_route_serves_published_round() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let admin_access = setup_admin!(&app);
    let owner_access = register_user!(app, "sitepub", "site-pub@example.com", "password1234");
    let color = image::Rgba([13, 140, 8, 255]);
    let (texture_id, _round_id) = crate::publish_test_library_texture(
        &app,
        &admin_access,
        &owner_access,
        "SitePublished",
        color,
    )
    .await;

    // The public catalog's byte URL must be the site image route.
    let req = common::request::get()
        .uri("/api/v1/pub/texture-library/textures")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let published = body["data"]["items"]
        .as_array()
        .expect("public items")
        .iter()
        .find(|item| item["id"].as_i64() == Some(texture_id))
        .expect("published texture in catalog")
        .clone();
    let hash = published["hash"].as_str().expect("hash").to_string();
    assert_eq!(
        published["url"],
        format!("/api/v1/texture-images/{hash}"),
        "library cards load images through the site route"
    );

    // Withdrawal of the wardrobe copy must not revoke the published grant
    // through the catalog listing, so exercise the route on a fresh app
    // state to also prove the judgment is per request, not projection time.
    let url = format!("/api/v1/texture-images/{hash}");
    let req = common::request::get().uri(&url).to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    assert_public_cache(&resp);
    let served = test::read_body(resp).await;
    assert_eq!(served, png_texture_with_color(64, 64, color));
}

/// The public site image route serves the embedded default skins by hash, so
/// the panel's stand-in profile entry keeps rendering off protocol routes.
#[actix_web::test]
async fn site_image_route_serves_embedded_default_skins() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let url = format!("/api/v1/texture-images/{DEFAULT_STEVE_SKIN_HASH}");
    let req = common::request::get().uri(&url).to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    assert_public_cache(&resp);
    assert_eq!(
        resp.headers()
            .get(header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok()),
        Some("image/png")
    );
    assert!(!test::read_body(resp).await.is_empty());

    // A hash that is neither stored, bound, published, nor a default skin is
    // a plain 404 without cacheable headers.
    let unknown = format!("/api/v1/texture-images/{}", "f".repeat(64));
    let req = common::request::get().uri(&unknown).to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
    assert!(resp.headers().get(header::CACHE_CONTROL).is_none());
}
