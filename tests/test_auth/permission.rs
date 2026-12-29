//! Scope enforcement and permission localization endpoints.
#![expect(
    clippy::indexing_slicing,
    reason = "Test-only code: fixture counters and sizes use literal constants far below any bound; assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]

use super::*;
#[actix_web::test]
async fn admin_create_user_rejects_unregistered_or_non_admin_area_scopes() {
    let state = common::setup().await;
    let app = create_test_app!(state.clone());
    let admin_token = setup_admin!(app);

    for (payload, expected) in [
        (
            serde_json::json!({
                "username": "unreg-scope",
                "email": "unreg-scope@example.com",
                "password": "password123",
                "role": "operator",
                "operator_scopes": ["com.example.plugin.permission.admin.dashboard"]
            }),
            "permission.not_registered",
        ),
        (
            serde_json::json!({
                "username": "cap-scope",
                "email": "cap-scope@example.com",
                "password": "password123",
                "role": "operator",
                "operator_scopes": ["com.astercosm.yggdrasil.capability.texture.upload"]
            }),
            "permission.not_admin_area",
        ),
    ] {
        let req = crate::common::request::post()
            .uri("/api/v1/admin/users")
            .insert_header(common::bearer_header(&admin_token))
            .set_json(payload)
            .to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 400);
        let body: Value = test::read_body_json(resp).await;
        assert_eq!(body["code"], expected, "unexpected error body: {body}");
    }
}

#[actix_web::test]
async fn permissions_dictionary_is_readable_by_any_authenticated_account() {
    let state = common::setup().await;
    let app = create_test_app!(state.clone());
    let admin_token = setup_admin!(app);
    admin_create_user!(
        app,
        admin_token,
        "perm-reader",
        "perm-reader@example.com",
        "password1234"
    );
    let (reader_token, _, _) = login_session!(app, "perm-reader", "password1234");

    let req = crate::common::request::get()
        .uri("/api/v1/me/permissions")
        .insert_header(common::bearer_header(&reader_token))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let permissions = body["data"]["permissions"]
        .as_array()
        .expect("permissions array");
    // Operators no longer get the settings or an external-auth provider scope: those routes are admin-only.
    assert_eq!(permissions.len(), 11, "built-in registry size");
    let ids: Vec<&str> = permissions
        .iter()
        .filter_map(|item| item["id"].as_str())
        .collect();
    assert!(
        ids.contains(&"com.astercosm.yggdrasil.capability.texture.upload"),
        "capability descriptors must be present for player-facing labels: {ids:?}"
    );

    let req = crate::common::request::get()
        .uri("/api/v1/me/permissions")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 401, "anonymous access must be rejected");
}

/// Fetches the permission label bundle; returns status, headers and the
/// parsed body (`None` only when the response body is empty).
async fn get_permission_localizations<S, B, E>(
    app: &S,
    token: &str,
    locale: Option<&str>,
    if_none_match: Option<header::HeaderValue>,
) -> (
    actix_web::http::StatusCode,
    header::HeaderMap,
    Option<Value>,
)
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = E,
        >,
    B: MessageBody,
    E: std::fmt::Debug,
{
    let uri = match locale {
        Some(locale) => format!("/api/v1/me/permissions/localizations?locale={locale}"),
        None => "/api/v1/me/permissions/localizations".to_string(),
    };
    let mut req = crate::common::request::get()
        .uri(&uri)
        .insert_header(common::bearer_header(token));
    if let Some(value) = if_none_match {
        req = req.insert_header((header::IF_NONE_MATCH, value));
    }
    let resp = test::call_service(app, req.to_request()).await;
    let status = resp.status();
    let headers = resp.headers().clone();
    let bytes = test::read_body(resp).await;
    let body = (!bytes.is_empty()).then(|| serde_json::from_slice(&bytes).expect("json body"));
    (status, headers, body)
}

fn header_str(headers: &header::HeaderMap, name: header::HeaderName) -> &str {
    headers
        .get(name)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
}

#[actix_web::test]
async fn permission_localizations_resolve_locales_and_cover_every_descriptor() {
    let state = common::setup().await;
    let app = create_test_app!(state.clone());
    let admin_token = setup_admin!(app);
    admin_create_user!(
        app,
        admin_token,
        "perm-l10n",
        "perm-l10n@example.com",
        "password1234"
    );
    let (token, _, _) = login_session!(app, "perm-l10n", "password1234");

    let req = crate::common::request::get()
        .uri("/api/v1/me/permissions")
        .insert_header(common::bearer_header(&token))
        .to_request();
    let body: Value = test::read_body_json(test::call_service(&app, req).await).await;
    let descriptors = body["data"]["permissions"]
        .as_array()
        .expect("permissions array")
        .clone();

    let (status, headers, zh) =
        get_permission_localizations(&app, &token, Some("zh-CN"), None).await;
    assert_eq!(status, 200);
    let zh = zh.expect("zh body");
    assert_eq!(
        header_str(&headers, header::CACHE_CONTROL),
        "private, no-cache"
    );
    let etag = header_str(&headers, header::ETAG);
    assert!(
        etag.starts_with("\"sha256-") && etag.ends_with('"'),
        "strong ETag expected, got {etag:?}"
    );
    assert_eq!(zh["data"]["requested_locale"], "zh-CN");
    assert_eq!(zh["data"]["resolved_locale"], "zh");
    assert_eq!(
        zh["data"]["messages"]["admin.users.bans.scope.texture_upload"],
        "材质上传与衣柜管理"
    );

    let (status, _, fr) = get_permission_localizations(&app, &token, Some("fr-FR"), None).await;
    let fr = fr.expect("fr body");
    assert_eq!(status, 200);
    assert_eq!(fr["data"]["requested_locale"], "fr-FR");
    assert_eq!(fr["data"]["resolved_locale"], "en");

    let (status, _, default) = get_permission_localizations(&app, &token, None, None).await;
    let default = default.expect("default body");
    assert_eq!(status, 200);
    assert_eq!(default["data"]["requested_locale"], "en");
    assert_eq!(default["data"]["resolved_locale"], "en");
    assert_eq!(default["data"]["revision"], zh["data"]["revision"]);
    assert_eq!(default["data"]["messages"], fr["data"]["messages"]);

    // Every descriptor key is translated in both locales, and the
    // descriptor's English `label` comes from the same table.
    for descriptor in &descriptors {
        let key = descriptor["label_i18n_key"].as_str().expect("label key");
        let zh_text = zh["data"]["messages"][key].as_str();
        assert!(
            zh_text.is_some_and(|text| !text.is_empty()),
            "zh lacks {key}"
        );
        assert_eq!(
            default["data"]["messages"][key], descriptor["label"],
            "descriptor label must match the default-locale translation of {key}"
        );
    }
    assert_eq!(
        zh["data"]["messages"].as_object().map(serde_json::Map::len),
        Some(descriptors.len())
    );
}

#[actix_web::test]
async fn permission_localizations_negotiate_strong_etag() {
    let state = common::setup().await;
    let app = create_test_app!(state.clone());
    let admin_token = setup_admin!(app);

    let (_, headers, _) =
        get_permission_localizations(&app, &admin_token, Some("zh-CN"), None).await;
    let etag = header_str(&headers, header::ETAG).to_string();
    let header_value = |raw: &str| header::HeaderValue::from_str(raw).expect("header value");

    // Match: exact strong tag, weak form (If-None-Match uses weak
    // comparison), inside a list, and the wildcard.
    for candidate in [
        etag.clone(),
        format!("W/{etag}"),
        format!("\"stale\", {etag}"),
        "*".to_string(),
    ] {
        let (status, headers, body) = get_permission_localizations(
            &app,
            &admin_token,
            Some("zh-CN"),
            Some(header_value(&candidate)),
        )
        .await;
        assert_eq!(status, 304, "If-None-Match {candidate:?} must revalidate");
        assert_eq!(header_str(&headers, header::ETAG), etag);
        assert_eq!(
            header_str(&headers, header::CACHE_CONTROL),
            "private, no-cache"
        );
        assert!(body.is_none(), "304 must not carry a body: {body:?}");
    }

    // Mismatch or malformed: full 200 with body.
    let unquoted = etag.trim_matches('"').to_string();
    for candidate in [
        header_value("\"stale\""),
        header_value(&unquoted),
        header_value("W/"),
        header::HeaderValue::from_bytes(&[0xff, 0xfe]).expect("opaque header bytes"),
    ] {
        let (status, headers, body) = get_permission_localizations(
            &app,
            &admin_token,
            Some("zh-CN"),
            Some(candidate.clone()),
        )
        .await;
        assert_eq!(status, 200, "If-None-Match {candidate:?} must not match");
        assert_eq!(header_str(&headers, header::ETAG), etag);
        let body = body.expect("200 must carry the bundle");
        assert_eq!(body["data"]["resolved_locale"], "zh");
    }

    // The tag is per requested locale: another locale's tag never matches,
    // even when both resolve to the same messages.
    for locale in ["zh", "en", "fr-FR"] {
        let (status, headers, _) = get_permission_localizations(
            &app,
            &admin_token,
            Some(locale),
            Some(header_value(&etag)),
        )
        .await;
        assert_eq!(status, 200, "{locale} must not reuse the zh-CN tag");
        assert_ne!(header_str(&headers, header::ETAG), etag);
    }
}

#[actix_web::test]
async fn permission_localizations_reject_malformed_locale_and_anonymous_access() {
    let state = common::setup().await;
    let app = create_test_app!(state.clone());
    let admin_token = setup_admin!(app);

    for locale in ["zh_CN", "x", "zh--CN", "%20", "en-u", "zh-x", "en-a"] {
        let (status, headers, body) =
            get_permission_localizations(&app, &admin_token, Some(locale), None).await;
        assert_eq!(status, 400, "locale {locale:?} must be rejected");
        let body = body.expect("400 must carry an error envelope");
        assert_eq!(body["code"], "request.malformed", "unexpected body: {body}");
        assert!(headers.get(header::ETAG).is_none());
    }

    let req = crate::common::request::get()
        .uri("/api/v1/me/permissions/localizations?locale=zh-CN")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 401, "anonymous access must be rejected");
}
