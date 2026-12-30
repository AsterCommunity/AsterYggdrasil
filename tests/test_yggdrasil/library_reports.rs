#![expect(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    reason = "Test-only code: fixture counters and sizes use literal constants far below any bound; assertions index freshly built rows, JSON bodies and fixture buffers with known shapes; string fixtures are ASCII constants sliced at literal offsets."
)]

use crate::{
    YggLogin, audit_entry, common, create_operator_user, decode_textures_property,
    png_texture_with_color, publish_test_library_texture, setup_yggdrasil,
    texture_hash_from_property, texture_multipart_body, texture_multipart_body_with_name,
};
use actix_web::{http::header, test};
use aster_yggdrasil::services::ops::audit;
use serde_json::Value;

#[actix_web::test]
async fn texture_library_reports_require_login_and_follow_moderation_edges() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let admin_access = setup_admin!(app);
    let texture_operator_access = create_operator_user(
        &app,
        &admin_access,
        "report-reviewer",
        "report-reviewer@example.com",
        &["com.astercosm.yggdrasil.permission.admin.texture_library"],
    )
    .await;
    let users_operator_access = create_operator_user(
        &app,
        &admin_access,
        "reportuserop",
        "report-users-reviewer@example.com",
        &["com.astercosm.yggdrasil.permission.admin.users"],
    )
    .await;
    let publisher_access = register_user!(
        app,
        "reportpublisher",
        "report-publisher@example.com",
        "password1234"
    );
    let reporter_access = register_user!(
        app,
        "reporter",
        "texture-reporter@example.com",
        "password1234"
    );
    let second_reporter_access = register_user!(
        app,
        "secondreporter",
        "texture-second-reporter@example.com",
        "password1234"
    );
    let reject_reporter_access = register_user!(
        app,
        "rejectreporter",
        "texture-reject-reporter@example.com",
        "password1234"
    );
    let unpublish_reporter_access = register_user!(
        app,
        "unpubreporter",
        "texture-unpublish-reporter@example.com",
        "password1234"
    );

    let (reported_texture_id, _) = publish_test_library_texture(
        &app,
        &admin_access,
        &publisher_access,
        "Report Target",
        image::Rgba([201, 41, 82, 255]),
    )
    .await;
    let (reject_texture_id, _) = publish_test_library_texture(
        &app,
        &admin_access,
        &publisher_access,
        "Reject Target",
        image::Rgba([202, 42, 83, 255]),
    )
    .await;
    let (unpublish_texture_id, unpublish_texture_id_round) = publish_test_library_texture(
        &app,
        &admin_access,
        &publisher_access,
        "Unpublish Target",
        image::Rgba([203, 43, 84, 255]),
    )
    .await;

    let private_skin = png_texture_with_color(64, 64, image::Rgba([204, 44, 85, 255]));
    let (content_type, body) =
        texture_multipart_body_with_name(Some("default"), Some("Private Target"), &private_skin);
    let req = crate::common::request::post()
        .uri("/api/v1/me/wardrobe/textures/skin")
        .insert_header(common::bearer_header(&publisher_access))
        .insert_header(("Content-Type", content_type))
        .set_payload(body)
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let private_upload_body: Value = test::read_body_json(resp).await;
    let private_texture_id = private_upload_body["data"]["id"].as_i64().unwrap();

    let req = crate::common::request::post()
        .uri("/api/v1/me/texture-reports")
        .set_json(serde_json::json!({
            "reason": "inappropriate",
            "message": "must sign in"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 401);

    let resp = post_texture_report_req!(
        app,
        &reporter_access,
        private_texture_id,
        "broken",
        "private texture should not be reportable"
    );
    assert_eq!(resp.status(), 400);
    let private_report_body: Value = test::read_body_json(resp).await;
    assert_eq!(
        private_report_body["code"],
        "texture_report.texture_not_reportable"
    );

    let resp = post_texture_report_req!(
        app,
        &publisher_access,
        reported_texture_id,
        "spam",
        "self report"
    );
    assert_eq!(resp.status(), 400);
    let self_report_body: Value = test::read_body_json(resp).await;
    assert_eq!(
        self_report_body["code"],
        "texture_report.self_report_not_allowed"
    );

    let resp = post_texture_report_req!(
        app,
        &reporter_access,
        reported_texture_id,
        "copyright",
        "copied texture"
    );
    assert_eq!(resp.status(), 200);
    let report_body: Value = test::read_body_json(resp).await;
    let report_id = report_body["data"]["id"].as_i64().unwrap();
    assert_eq!(report_body["data"]["texture_id"], reported_texture_id);
    assert_eq!(report_body["data"]["reason"], "copyright");
    assert_eq!(report_body["data"]["message"], "copied texture");
    assert_eq!(report_body["data"]["status"], "pending");
    assert_eq!(report_body["data"]["texture"]["id"], reported_texture_id);
    assert_eq!(report_body["data"]["reporter"]["name"], "reporter");
    assert!(report_body["data"]["handler"].is_null());

    let resp = post_texture_report_req!(
        app,
        &reporter_access,
        reported_texture_id,
        "copyright",
        "duplicate pending"
    );
    assert_eq!(resp.status(), 400);
    let duplicate_body: Value = test::read_body_json(resp).await;
    assert_eq!(duplicate_body["code"], "texture_report.pending_exists");

    let resp = post_texture_report_req!(
        app,
        &second_reporter_access,
        reported_texture_id,
        "spam",
        "also suspicious"
    );
    assert_eq!(resp.status(), 200);
    let second_report_body: Value = test::read_body_json(resp).await;
    let second_report_id = second_report_body["data"]["id"].as_i64().unwrap();
    assert_eq!(second_report_body["data"]["status"], "pending");

    let resp = admin_list_texture_reports_req!(
        app,
        &texture_operator_access,
        "/api/v1/admin/texture-library/reports?limit=20&status=pending&reason=copyright"
    );
    assert_eq!(resp.status(), 200);
    let pending_copyright_body: Value = test::read_body_json(resp).await;
    assert_eq!(pending_copyright_body["data"]["total"], 1);
    assert_eq!(pending_copyright_body["data"]["items"][0]["id"], report_id);

    let resp = admin_list_texture_reports_req!(
        app,
        &texture_operator_access,
        "/api/v1/admin/texture-library/reports?texture_id=0"
    );
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "texture_report.texture_id_invalid");

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/admin/texture-library/reports/{report_id}/accept"
        ))
        .insert_header(common::bearer_header(&users_operator_access))
        .set_json(serde_json::json!({ "admin_note": "blocked" }))
        .to_request();
    let (status, body) = crate::common::request::answer(&app, req).await;
    assert_eq!(status, 403);
    assert_eq!(body["code"], "auth.admin_required");

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/admin/texture-library/reports/{report_id}/accept"
        ))
        .insert_header(common::bearer_header(&texture_operator_access))
        .set_json(serde_json::json!({ "admin_note": "confirmed copied" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let accepted_body: Value = test::read_body_json(resp).await;
    assert_eq!(accepted_body["data"]["id"], report_id);
    assert_eq!(accepted_body["data"]["status"], "accepted");
    assert_eq!(accepted_body["data"]["admin_note"], "confirmed copied");
    assert_eq!(accepted_body["data"]["handler"]["name"], "report-reviewer");
    assert_eq!(
        accepted_body["data"]["texture"]["library_status"],
        "private"
    );
    assert!(accepted_body["data"]["handled_at"].as_str().is_some());

    let resp = list_wardrobe_textures_req!(
        app,
        &publisher_access,
        "/api/v1/me/wardrobe/textures?limit=100"
    );
    assert_eq!(resp.status(), 200);
    let wardrobe_body: Value = test::read_body_json(resp).await;
    let accepted_texture = wardrobe_body["data"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == reported_texture_id)
        .expect("publisher wardrobe should still include the unpublished texture");
    assert_eq!(accepted_texture["library_status"], "private");
    assert_eq!(accepted_texture["library_review_note"], "confirmed copied");

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/pub/texture-library/textures/{reported_texture_id}"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/admin/texture-library/reports/{report_id}/reject"
        ))
        .insert_header(common::bearer_header(&texture_operator_access))
        .set_json(serde_json::json!({ "admin_note": "too late" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let handled_again_body: Value = test::read_body_json(resp).await;
    assert_eq!(handled_again_body["code"], "texture_report.not_pending");

    let resp = admin_list_texture_reports_req!(
        app,
        &texture_operator_access,
        &format!("/api/v1/admin/texture-library/reports/{second_report_id}")
    );
    assert_eq!(resp.status(), 200);
    let second_after_accept_body: Value = test::read_body_json(resp).await;
    assert_eq!(second_after_accept_body["data"]["status"], "pending");
    assert_eq!(
        second_after_accept_body["data"]["texture"]["library_status"],
        "private"
    );

    let resp = post_texture_report_req!(
        app,
        &reject_reporter_access,
        reject_texture_id,
        "misleading",
        "wrong tags"
    );
    assert_eq!(resp.status(), 200);
    let reject_report_body: Value = test::read_body_json(resp).await;
    let reject_report_id = reject_report_body["data"]["id"].as_i64().unwrap();

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/admin/texture-library/reports/{reject_report_id}/reject"
        ))
        .insert_header(common::bearer_header(&texture_operator_access))
        .set_json(serde_json::json!({ "admin_note": "looks fine" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let rejected_body: Value = test::read_body_json(resp).await;
    assert_eq!(rejected_body["data"]["status"], "rejected");
    assert_eq!(
        rejected_body["data"]["texture"]["library_status"],
        "published"
    );

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/pub/texture-library/textures/{reject_texture_id}"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let resp = post_texture_report_req!(
        app,
        &unpublish_reporter_access,
        unpublish_texture_id,
        "offensive",
        "bad content"
    );
    assert_eq!(resp.status(), 200);
    let unpublish_report_body: Value = test::read_body_json(resp).await;
    let unpublish_report_id = unpublish_report_body["data"]["id"].as_i64().unwrap();

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/admin/texture-library/rounds/{unpublish_texture_id_round}/unpublish"
        ))
        .insert_header(common::bearer_header(&texture_operator_access))
        .set_json(serde_json::json!({ "review_note": "direct moderation takedown" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let unpublished_body: Value = test::read_body_json(resp).await;
    assert_eq!(unpublished_body["data"]["library_status"], "private");

    let resp = admin_list_texture_reports_req!(
        app,
        &texture_operator_access,
        &format!("/api/v1/admin/texture-library/reports/{unpublish_report_id}")
    );
    assert_eq!(resp.status(), 200);
    let auto_accepted_body: Value = test::read_body_json(resp).await;
    assert_eq!(auto_accepted_body["data"]["status"], "accepted");
    assert_eq!(
        auto_accepted_body["data"]["admin_note"],
        "direct moderation takedown"
    );
    assert_eq!(
        auto_accepted_body["data"]["handler"]["name"],
        "report-reviewer"
    );
    assert!(auto_accepted_body["data"]["handled_at"].as_str().is_some());

    let resp = admin_list_texture_reports_req!(
        app,
        &texture_operator_access,
        &format!(
            "/api/v1/admin/texture-library/reports?status=accepted&texture_id={unpublish_texture_id}"
        )
    );
    assert_eq!(resp.status(), 200);
    let accepted_reports_body: Value = test::read_body_json(resp).await;
    assert_eq!(accepted_reports_body["data"]["total"], 1);
    assert_eq!(
        accepted_reports_body["data"]["items"][0]["id"],
        unpublish_report_id
    );

    {
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
        state
            .audit_writer()
            .flush(deadline)
            .await
            .expect("audit writer flush should succeed");
    }
    let report_create_count =
        common::audit_entries(&state, audit::AuditAction::MinecraftTextureReportCreate)
            .await
            .len();
    assert_eq!(report_create_count, 4);
    let report_accept_count =
        common::audit_entries(&state, audit::AuditAction::MinecraftTextureReportAccept)
            .await
            .len();
    assert_eq!(
        report_accept_count, 1,
        "direct texture unpublish should update pending reports without fabricating a report accept audit entry"
    );
}

#[actix_web::test]
async fn admin_unpublish_releases_profile_bindings_and_audits_the_count() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let admin_access = setup_admin!(app);
    let publisher_access = register_user!(
        app,
        "unpubwear",
        "unpublish-wear@example.com",
        "password1234"
    );

    let (texture_id, round_id) = publish_test_library_texture(
        &app,
        &admin_access,
        &publisher_access,
        "Unpublish Wear Target",
        image::Rgba([203, 43, 84, 255]),
    )
    .await;
    let worn_png = png_texture_with_color(64, 64, image::Rgba([203, 43, 84, 255]));
    let profile_id = create_profile!(app, &publisher_access, "UnpublishWearer");
    let publisher_login = ygg_login!(app, "unpublish-wear@example.com", "unpublish-wear-client");
    let resp = upload_texture_req!(
        app,
        &publisher_login.access_token,
        &profile_id,
        "skin",
        None,
        &worn_png
    );
    assert_eq!(resp.status(), 204);
    let textures = profile_textures!(app, &profile_id);
    let worn_hash = texture_hash_from_property(&textures, "SKIN").to_string();
    let req = crate::common::request::get()
        .uri(&format!("/api/yggdrasil/textures/{worn_hash}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    // Admin unpublish closes the loop: the takedown releases the binding in
    // the same transaction, so the hash stops being served even though the
    // byte cache was just warmed by the 200 above.
    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/admin/texture-library/rounds/{round_id}/unpublish"
        ))
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({ "review_note": "violating content" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let req = crate::common::request::get()
        .uri(&format!("/api/yggdrasil/textures/{worn_hash}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
    assert!(resp.headers().get(header::CACHE_CONTROL).is_none());

    // The takedown is a moderation action, not a wardrobe deletion: the
    // texture stays collected, only unwearable.
    let resp = list_wardrobe_textures_req!(
        app,
        &publisher_access,
        "/api/v1/me/wardrobe/textures?limit=100"
    );
    assert_eq!(resp.status(), 200);
    let wardrobe_body: Value = test::read_body_json(resp).await;
    let item = wardrobe_body["data"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == texture_id)
        .expect("publisher wardrobe should still include the unpublished texture");
    assert_eq!(item["library_status"], "private");

    // The withdrawal blocks new bindings: a straight rebind attempt and a
    // same-PNG re-upload (which would reuse the withdrawn texture row) are
    // both refused, so the takedown cannot be undone by equipping again.
    let req = crate::common::request::put()
        .uri(&format!(
            "/api/v1/me/minecraft-profiles/{profile_id}/textures/skin"
        ))
        .insert_header(common::bearer_header(&publisher_access))
        .set_json(serde_json::json!({ "texture_id": texture_id }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 403);
    let rebind_body: Value = test::read_body_json(resp).await;
    assert_eq!(rebind_body["code"], "wardrobe.texture_library_withdrawn");

    let resp = upload_texture_req!(
        app,
        &publisher_login.access_token,
        &profile_id,
        "skin",
        None,
        &worn_png
    );
    assert_eq!(resp.status(), 403);
    let reupload_body: Value = test::read_body_json(resp).await;
    assert_eq!(reupload_body["error"], "ForbiddenOperationException");

    let req = crate::common::request::get()
        .uri(&format!("/api/yggdrasil/textures/{worn_hash}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404, "the hash must stay unserved");

    {
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
        state
            .audit_writer()
            .flush(deadline)
            .await
            .expect("audit writer flush should succeed");
    }
    let entry = audit_entry(&state, audit::AuditAction::MinecraftTextureLibraryUnpublish).await;
    let details: Value = serde_json::from_str(entry.details.as_ref().unwrap())
        .expect("unpublish audit details should be json");
    assert_eq!(details["released_profile_binding_count"], 1);
}

#[actix_web::test]
async fn accepted_report_releases_bindings_of_self_withdrawn_texture() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let admin_access = setup_admin!(app);
    let publisher_access = register_user!(
        app,
        "wdrepport",
        "withdraw-report-publisher@example.com",
        "password1234"
    );
    let reporter_access = register_user!(
        app,
        "wdrepreporter",
        "withdraw-report-reporter@example.com",
        "password1234"
    );

    let wear_color = image::Rgba([205, 44, 86, 255]);
    let (texture_id, _) = publish_test_library_texture(
        &app,
        &admin_access,
        &publisher_access,
        "Withdraw Report Target",
        wear_color,
    )
    .await;
    let resp = post_texture_report_req!(
        app,
        &reporter_access,
        texture_id,
        "copyright",
        "stolen work"
    );
    assert_eq!(resp.status(), 200);
    let report_body: Value = test::read_body_json(resp).await;
    let report_id = report_body["data"]["id"].as_i64().unwrap();

    // The publisher binds the published texture (the same file dedupes onto
    // the wardrobe row) and then self-withdraws it from the library — the
    // binding, and with it the serving grant, survives the self-withdrawal.
    let wear_png = png_texture_with_color(64, 64, wear_color);
    let profile_id = create_profile!(app, &publisher_access, "WithdrawRptr");
    let publisher_login = ygg_login!(
        app,
        "withdraw-report-publisher@example.com",
        "withdraw-report-client"
    );
    let resp = upload_texture_req!(
        app,
        &publisher_login.access_token,
        &profile_id,
        "skin",
        None,
        &wear_png
    );
    assert_eq!(resp.status(), 204);
    let textures = profile_textures!(app, &profile_id);
    let worn_hash = texture_hash_from_property(&textures, "SKIN").to_string();
    let req = crate::common::request::get()
        .uri(&format!("/api/yggdrasil/textures/{worn_hash}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let req = crate::common::request::delete()
        .uri(&format!(
            "/api/v1/me/wardrobe/textures/{texture_id}/library-submission"
        ))
        .insert_header(common::bearer_header(&publisher_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let req = crate::common::request::get()
        .uri(&format!("/api/yggdrasil/textures/{worn_hash}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    // Accepting the report is the verdict that the content is violating: the
    // loop closes even though the addressed round was already withdrawn —
    // the binding is released and the hash stops serving.
    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/admin/texture-library/reports/{report_id}/accept"
        ))
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({ "admin_note": "confirmed stolen" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let req = crate::common::request::get()
        .uri(&format!("/api/yggdrasil/textures/{worn_hash}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
    assert!(resp.headers().get(header::CACHE_CONTROL).is_none());
}

#[actix_web::test]
async fn report_evidence_image_survives_texture_deletion_until_reports_resolve() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let admin_access = setup_admin!(app);
    let publisher_access = register_user!(
        app,
        "evpublisher",
        "evidence-publisher@example.com",
        "password1234"
    );
    let reporter_access = register_user!(
        app,
        "evreporter",
        "evidence-reporter@example.com",
        "password1234"
    );
    let (texture_id, _) = publish_test_library_texture(
        &app,
        &admin_access,
        &publisher_access,
        "Evidence Target",
        image::Rgba([211, 51, 92, 255]),
    )
    .await;
    let resp = post_texture_report_req!(
        app,
        &reporter_access,
        texture_id,
        "copyright",
        "stolen work"
    );
    assert_eq!(resp.status(), 200);
    let report_body: Value = test::read_body_json(resp).await;
    let report_id = report_body["data"]["id"].as_i64().unwrap();

    let req = crate::common::request::delete()
        .uri(&format!("/api/v1/me/wardrobe/textures/{texture_id}"))
        .insert_header(common::bearer_header(&publisher_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/admin/texture-library/reports/{report_id}"
        ))
        .insert_header(common::bearer_header(&admin_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert!(body["data"]["texture"].is_null());
    let image_url = body["data"]["texture_snapshot"]["image_url"]
        .as_str()
        .expect("admin report snapshot carries the evidence image URL")
        .to_string();
    assert_eq!(
        image_url,
        format!("/api/v1/admin/textures/{texture_id}/image")
    );

    let req = crate::common::request::get()
        .uri(&image_url)
        .insert_header(common::bearer_header(&admin_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(
        resp.status(),
        200,
        "the retained moderation evidence image stays viewable"
    );
    assert!(
        !test::read_body(resp).await.is_empty(),
        "the retained evidence image has PNG bytes"
    );

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/admin/texture-library/reports/{report_id}/accept"
        ))
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({ "admin_note": "confirmed" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let req = crate::common::request::get()
        .uri(&image_url)
        .insert_header(common::bearer_header(&admin_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(
        resp.status(),
        404,
        "resolving the last pending report releases the retained blob"
    );
    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/admin/texture-library/reports/{report_id}"
        ))
        .insert_header(common::bearer_header(&admin_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["status"], "accepted");
    assert!(!body["data"]["texture_snapshot"]["hash"].is_null());
}
