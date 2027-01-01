//! Integration tests for administrator config routes.
#![expect(
    clippy::indexing_slicing,
    reason = "Test-only code: assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]

#[macro_use]
mod common;

use actix_web::test;
use aster_yggdrasil::config::branding::BRANDING_TITLE;
use aster_yggdrasil::config::yggdrasil::{
    YGGDRASIL_PROFILE_NAME_POLICY, YGGDRASIL_PUBLIC_BASE_URL, YGGDRASIL_SIGNATURE_PRIVATE_KEY,
    YGGDRASIL_SIGNATURE_PUBLIC_KEY, YGGDRASIL_SKIN_DOMAINS, YGGDRASIL_TEXTURE_PUBLIC_BASE_URL,
};
use serde_json::Value;

#[actix_web::test]
async fn admin_config_requires_authentication() {
    let state = common::setup().await;
    let app = create_test_app!(state);

    let req = crate::common::request::get()
        .uri("/api/v1/admin/config")
        .to_request();
    assert_service_status!(app, req, 401);
}

#[actix_web::test]
async fn admin_config_lists_schema_and_updates_runtime_value() {
    let state = common::setup().await;
    let state_for_assert = state.clone();
    let app = create_test_app!(state);
    let token = setup_admin!(app);

    let req = crate::common::request::get()
        .uri("/api/v1/admin/config")
        .insert_header(common::bearer_header(&token))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert!(
        body["data"]["items"]
            .as_array()
            .is_some_and(|items| !items.is_empty())
    );

    let req = crate::common::request::get()
        .uri("/api/v1/admin/config/schema")
        .insert_header(common::bearer_header(&token))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert!(
        body["data"]
            .as_array()
            .expect("schema should be an array")
            .iter()
            .any(|item| item["key"] == BRANDING_TITLE.key())
    );

    let req = crate::common::request::put()
        .uri(&format!("/api/v1/admin/config/{}", BRANDING_TITLE.key()))
        .insert_header(common::bearer_header(&token))
        .set_json(serde_json::json!({
            "value": "Template Title"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["config"]["key"], BRANDING_TITLE.key());
    assert_eq!(body["data"]["config"]["value"], "Template Title");
    assert_eq!(body["data"]["warnings"].as_array().unwrap().len(), 0);

    assert_eq!(
        BRANDING_TITLE
            .read(&**state_for_assert.runtime_config.values())
            .ok()
            .map(|value| value.to_string())
            .as_deref(),
        Some("Template Title")
    );
}

#[actix_web::test]
async fn admin_config_validates_yggdrasil_values_and_auto_covers_texture_domains() {
    let state = common::setup().await;
    let state_for_assert = state.clone();
    let app = create_test_app!(state);
    let token = setup_admin!(app);

    let req = crate::common::request::put()
        .uri(&format!(
            "/api/v1/admin/config/{}",
            YGGDRASIL_PUBLIC_BASE_URL.key()
        ))
        .insert_header(common::bearer_header(&token))
        .set_json(serde_json::json!({
            "value": ["https://skin.example.test/yggdrasil/"]
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(
        body["data"]["config"]["value"],
        serde_json::json!(["https://skin.example.test/yggdrasil"])
    );
    assert_eq!(body["data"]["warnings"].as_array().unwrap().len(), 0);

    let req = crate::common::request::put()
        .uri(&format!(
            "/api/v1/admin/config/{}",
            YGGDRASIL_TEXTURE_PUBLIC_BASE_URL.key()
        ))
        .insert_header(common::bearer_header(&token))
        .set_json(serde_json::json!({
            "value": " https://cdn.example.test/env/production/textures/ "
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(
        body["data"]["config"]["value"],
        "https://cdn.example.test/env/production/textures"
    );
    assert_eq!(
        YGGDRASIL_TEXTURE_PUBLIC_BASE_URL
            .read(&**state_for_assert.runtime_config().values())
            .ok()
            .map(|value| value.to_string())
            .as_deref(),
        Some("https://cdn.example.test/env/production/textures")
    );
    assert_eq!(body["data"]["warnings"].as_array().unwrap().len(), 0);

    let req = crate::common::request::put()
        .uri(&format!(
            "/api/v1/admin/config/{}",
            YGGDRASIL_SKIN_DOMAINS.key()
        ))
        .insert_header(common::bearer_header(&token))
        .set_json(serde_json::json!({
            "value": [".minecraft.net", ".mojang.com", "skin.example.test"]
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["warnings"].as_array().unwrap().len(), 0);

    let req = crate::common::request::put()
        .uri(&format!(
            "/api/v1/admin/config/{}",
            YGGDRASIL_PUBLIC_BASE_URL.key()
        ))
        .insert_header(common::bearer_header(&token))
        .set_json(serde_json::json!({
            "value": ["ftp://skin.example.test"]
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "config.validation_failed");

    for invalid_value in [
        "ftp://cdn.example.test/textures",
        "https://cdn.example.test/textures?bucket=public",
    ] {
        let req = crate::common::request::put()
            .uri(&format!(
                "/api/v1/admin/config/{}",
                YGGDRASIL_TEXTURE_PUBLIC_BASE_URL.key()
            ))
            .insert_header(common::bearer_header(&token))
            .set_json(serde_json::json!({
                "value": invalid_value
            }))
            .to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 400);
        let body: Value = test::read_body_json(resp).await;
        assert_eq!(body["code"], "config.validation_failed");
        assert_eq!(
            YGGDRASIL_TEXTURE_PUBLIC_BASE_URL
                .read(&**state_for_assert.runtime_config().values())
                .ok()
                .map(|value| value.to_string())
                .as_deref(),
            Some("https://cdn.example.test/env/production/textures"),
            "invalid texture public base URL must not overwrite runtime config"
        );
    }

    let req = crate::common::request::put()
        .uri(&format!(
            "/api/v1/admin/config/{}",
            YGGDRASIL_SKIN_DOMAINS.key()
        ))
        .insert_header(common::bearer_header(&token))
        .set_json(serde_json::json!({
            "value": ["https://skin.example.test"]
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "config.validation_failed");
}

#[actix_web::test]
async fn admin_profile_name_policy_checks_every_rule_before_it_takes_effect() {
    let state = common::setup().await;
    let app = create_test_app!(state.clone());
    let token = setup_admin!(app);
    let key = YGGDRASIL_PROFILE_NAME_POLICY.key();
    let change = |pattern: &str| {
        crate::common::request::put()
            .uri(&format!("/api/v1/admin/config/{key}"))
            .insert_header(common::bearer_header(&token))
            .set_json(serde_json::json!({ "value": pattern }))
            .to_request()
    };
    let pattern = r"[A-Za-z0-9_\p{Han}]{2,16}";
    let resp = test::call_service(&app, change(pattern)).await;
    assert_eq!(resp.status(), 200);
    let updated: Value = test::read_body_json(resp).await;
    assert_eq!(updated["data"]["config"]["value"], pattern);
    for name in ["测试玩家一", "Owner1"] {
        let req = crate::common::request::post()
            .uri("/api/v1/me/minecraft-profiles")
            .insert_header(common::bearer_header(&token))
            .set_json(serde_json::json!({ "name": name }))
            .to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 200);
    }
    for rejected in ["[bad-pattern", "[A-Za-z0-9_]{3,16}", r"[\p{Han}a-zA-Z]+"] {
        let resp = test::call_service(&app, change(rejected)).await;
        assert_eq!(resp.status(), 400);
        let body: Value = test::read_body_json(resp).await;
        assert_eq!(body["code"], "config.validation_failed");
        assert!(!body["msg"].as_str().unwrap().contains(rejected));
        assert_eq!(
            state
                .runtime_config()
                .yggdrasil()
                .profile_name_policy
                .as_str(),
            pattern
        );
        assert_eq!(
            state
                .system_config()
                .find(key)
                .await
                .unwrap()
                .unwrap()
                .value,
            pattern
        );
    }
    let resp = test::call_service(&app, change(r"[\p{L}0-9]{5,10}")).await;
    assert_eq!(resp.status(), 200);
}

#[actix_web::test]
async fn admin_config_rotates_yggdrasil_signature_key_by_action_only() {
    let state = common::setup().await;
    let state_for_assert = state.clone();
    let app = create_test_app!(state);
    let token = setup_admin!(app);

    let req = crate::common::request::put()
        .uri(&format!(
            "/api/v1/admin/config/{}",
            YGGDRASIL_SIGNATURE_PRIVATE_KEY.key()
        ))
        .insert_header(common::bearer_header(&token))
        .set_json(serde_json::json!({
            "value": "not a pem"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "config.signature_key_action_required");

    // The public key follows the private key and is refused as a direct write too.
    let req = crate::common::request::put()
        .uri(&format!(
            "/api/v1/admin/config/{}",
            YGGDRASIL_SIGNATURE_PUBLIC_KEY.key()
        ))
        .insert_header(common::bearer_header(&token))
        .set_json(serde_json::json!({
            "value": "-----BEGIN PUBLIC KEY-----\nnot a key\n-----END PUBLIC KEY-----"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "config.signature_key_action_required");

    let before = YGGDRASIL_SIGNATURE_PRIVATE_KEY
        .read(&**state_for_assert.runtime_config().values())
        .expect("startup should generate signature key")
        .to_string();
    let before_public = YGGDRASIL_SIGNATURE_PUBLIC_KEY
        .read(&**state_for_assert.runtime_config().values())
        .expect("startup should derive signature public key")
        .to_string();
    assert!(before_public.contains("BEGIN PUBLIC KEY"));

    let req = crate::common::request::post()
        .uri("/api/v1/admin/config/yggdrasil/action")
        .insert_header(common::bearer_header(&token))
        .set_json(serde_json::json!({
            "action": "rotate_yggdrasil_signature_key"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(
        body["data"]["message"],
        "Yggdrasil signature key rotated; new profile and hasJoined texture properties will be signed with the new key"
    );
    assert!(body["data"]["value"].is_null());

    let after = YGGDRASIL_SIGNATURE_PRIVATE_KEY
        .read(&**state_for_assert.runtime_config().values())
        .expect("rotated signature key should be in runtime config")
        .to_string();
    assert_ne!(before, after);
    assert!(
        !after.contains("PRIVATE KEY"),
        "the rotated key is stored sealed"
    );
    let after_public = YGGDRASIL_SIGNATURE_PUBLIC_KEY
        .read(&**state_for_assert.runtime_config().values())
        .expect("rotated signature public key should be in runtime config")
        .to_string();
    assert_ne!(before_public, after_public);
    assert!(after_public.contains("BEGIN PUBLIC KEY"));

    let req = crate::common::request::get()
        .uri("/api/yggdrasil/")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let metadata: Value = test::read_body_json(resp).await;
    assert!(
        metadata["signaturePublickey"]
            .as_str()
            .unwrap()
            .contains("BEGIN PUBLIC KEY")
    );
    assert_eq!(
        metadata["signaturePublickey"].as_str().unwrap(),
        after_public
    );
}

/// A from address that breaks the address rule answers 400 with the rule after the key, so the
/// administrator sees why; the rule's wording is Forge's.
#[actix_web::test]
async fn an_invalid_mail_from_address_names_its_rule() {
    let state = common::setup().await;
    let app = create_test_app!(state.clone());
    let token = setup_admin!(app);

    let req = crate::common::request::put()
        .uri(&format!(
            "/api/v1/admin/config/{}",
            aster_yggdrasil::config::mail::MAIL_FROM_ADDRESS.key()
        ))
        .insert_header(common::bearer_header(&token))
        .set_json(serde_json::json!({ "value": "ygg@localhost" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    let message = body["msg"].as_str().expect("the error has a message");
    let rule = message
        .strip_prefix("config mail_from_address is not a valid value of its setting type: ")
        .unwrap_or_else(|| panic!("the message names the key and then the rule: {message}"));
    assert!(!rule.is_empty(), "the rule follows the key: {message}");
    assert!(
        !message.contains("ygg@localhost"),
        "the value stays out: {message}"
    );
}

#[actix_web::test]
async fn admin_config_reports_specific_value_and_action_codes() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let token = setup_admin!(app);

    let req = crate::common::request::put()
        .uri("/api/v1/admin/config/mail_smtp_password")
        .insert_header(common::bearer_header(&token))
        .set_json(serde_json::json!({ "value": ["a"] }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "config.value_type_invalid");

    let req = crate::common::request::post()
        .uri("/api/v1/admin/config/does_not_exist/action")
        .insert_header(common::bearer_header(&token))
        .set_json(serde_json::json!({ "action": "send_test_email" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "config.action_not_found");

    let req = crate::common::request::post()
        .uri("/api/v1/admin/config/yggdrasil/action")
        .insert_header(common::bearer_header(&token))
        .set_json(serde_json::json!({ "action": "send_test_email" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "config.action_invalid");

    let req = crate::common::request::post()
        .uri("/api/v1/admin/config/mail/action")
        .insert_header(common::bearer_header(&token))
        .set_json(serde_json::json!({
            "action": "send_test_email",
            "values": { "target_email": "not-an-email" }
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "auth.email_invalid");
}
