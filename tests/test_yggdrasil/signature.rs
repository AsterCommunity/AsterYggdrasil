#![expect(
    clippy::indexing_slicing,
    reason = "Test-only code: fixture counters and sizes use literal constants far below any bound; assertions index freshly built rows, JSON bodies and fixture buffers with known shapes; string fixtures are ASCII constants sliced at literal offsets."
)]

use crate::{
    YggLogin, assert_ygg_error, common, configure_yggdrasil_public_site_url,
    decode_textures_property, png_texture, setup_yggdrasil, texture_multipart_body,
    verify_property_signature,
};
use actix_web::test;
use aster_yggdrasil::config::yggdrasil::{
    YGGDRASIL_PUBLIC_BASE_URL, YGGDRASIL_SIGNATURE_PRIVATE_KEY,
};
use base64::Engine;
use rsa::pkcs8::{DecodePublicKey, EncodePublicKey};
use serde_json::Value;

/// Stores `private_key_pem` as the signing key, sealed, with its public key when it is a valid
/// key: the pair a rotation stores (the metadata publishes the stored public key).
async fn store_signature_key(state: &aster_yggdrasil::runtime::AppState, private_key_pem: &str) {
    use aster_yggdrasil::services::yggdrasil::signature;
    let sealed = signature::seal_private_key(&common::secret_keys(), private_key_pem)
        .expect("the test signing key should seal");
    common::store_setting(state, YGGDRASIL_SIGNATURE_PRIVATE_KEY.key(), &sealed).await;
    if let Ok(public_key_pem) = signature::public_key_pem_from_private_key_pem(private_key_pem) {
        common::store_setting(
            state,
            aster_yggdrasil::config::yggdrasil::YGGDRASIL_SIGNATURE_PUBLIC_KEY.key(),
            &public_key_pem,
        )
        .await;
    }
}

#[actix_web::test]
async fn yggdrasil_has_joined_signs_texture_properties_for_server_validation() {
    let state = common::setup_with_memory_cache().await;
    configure_yggdrasil_public_site_url(&state).await;
    let private_key =
        aster_yggdrasil::services::yggdrasil::signature::generate_private_key_pem(2048)
            .expect("test signature key should generate");
    store_signature_key(&state, &private_key).await;

    let app = create_test_app!(state);
    let access = setup_admin!(app);
    let profile_id = create_profile!(&app, &access, "JoinSkin");
    let login = ygg_login!(&app, "admin@example.com", "has-joined-signed-client");

    let resp = upload_texture_req!(
        app,
        &login.access_token,
        &profile_id,
        "skin",
        Some("slim"),
        &png_texture(64, 64)
    );
    assert_eq!(resp.status(), 204);

    let req = crate::common::request::get()
        .uri("/api/yggdrasil/")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let metadata: Value = test::read_body_json(resp).await;
    let public_key_pem = metadata["signaturePublickey"]
        .as_str()
        .expect("metadata public key should be a string");

    let req = crate::common::request::post()
        .uri("/api/yggdrasil/sessionserver/session/minecraft/join")
        .peer_addr("127.0.0.1:23456".parse().unwrap())
        .set_json(serde_json::json!({
            "accessToken": login.access_token,
            "selectedProfile": profile_id,
            "serverId": "signed-server-hash"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    let req = crate::common::request::get()
        .uri("/api/yggdrasil/sessionserver/session/minecraft/hasJoined?username=JoinSkin&serverId=signed-server-hash&ip=127.0.0.1")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let joined_body: Value = test::read_body_json(resp).await;
    assert_eq!(joined_body["id"], profile_id);
    assert_eq!(joined_body["name"], "JoinSkin");

    let properties = joined_body["properties"]
        .as_array()
        .expect("hasJoined profile should include properties");
    let textures_property = properties
        .iter()
        .find(|property| property["name"] == "textures")
        .expect("textures property should exist");
    let value = textures_property["value"].as_str().unwrap();
    let signature = textures_property["signature"]
        .as_str()
        .expect("textures property should include signature");
    verify_property_signature(public_key_pem, value, signature);

    let uploadable_property = properties
        .iter()
        .find(|property| property["name"] == "uploadableTextures")
        .expect("uploadableTextures property should exist");
    assert_eq!(uploadable_property["value"], "skin,cape");
    let uploadable_signature = uploadable_property["signature"]
        .as_str()
        .expect("uploadableTextures property should include signature");
    verify_property_signature(public_key_pem, "skin,cape", uploadable_signature);
}

#[actix_web::test]
async fn yggdrasil_startup_generates_persistent_signature_key_once() {
    let state = setup_yggdrasil().await;

    let stored = state
        .system_config()
        .find(YGGDRASIL_SIGNATURE_PRIVATE_KEY.key())
        .await
        .expect("signature key config query should succeed")
        .expect("signature key config should exist");

    assert!(
        !stored.value.contains("PRIVATE KEY"),
        "the signing key is stored sealed"
    );
    assert_eq!(
        YGGDRASIL_SIGNATURE_PRIVATE_KEY
            .read(&**state.runtime_config().values())
            .expect("the runtime signature key should read")
            .to_string(),
        stored.value
    );
}

#[actix_web::test]
async fn yggdrasil_profile_textures_are_signed_with_persistent_runtime_key() {
    let state = setup_yggdrasil().await;
    let private_key =
        aster_yggdrasil::services::yggdrasil::signature::generate_private_key_pem(2048)
            .expect("test signature key should generate");
    store_signature_key(&state, &private_key).await;
    common::store_setting(
        &state,
        YGGDRASIL_PUBLIC_BASE_URL.key(),
        r#"["https://skin.example.test/yggdrasil","https://fallback.example.test"]"#,
    )
    .await;

    let app = create_test_app!(state);
    let access = setup_admin!(app);
    let profile_id = create_profile!(&app, &access, "SignedSkin");
    let login = ygg_login!(&app, "admin@example.com", "signed-texture-client");

    let resp = upload_texture_req!(
        app,
        &login.access_token,
        &profile_id,
        "skin",
        Some("slim"),
        &png_texture(64, 64)
    );
    assert_eq!(resp.status(), 204);

    let req = crate::common::request::get()
        .uri("/api/yggdrasil/")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let metadata: Value = test::read_body_json(resp).await;
    let public_key_pem = metadata["signaturePublickey"]
        .as_str()
        .expect("metadata public key should be a string");
    assert!(public_key_pem.contains("BEGIN PUBLIC KEY"));

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/yggdrasil/sessionserver/session/minecraft/profile/{profile_id}?unsigned=false"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let profile_body: Value = test::read_body_json(resp).await;
    let textures_property = profile_body["properties"]
        .as_array()
        .unwrap()
        .iter()
        .find(|property| property["name"] == "textures")
        .expect("textures property should exist");
    let value = textures_property["value"].as_str().unwrap();
    let signature = textures_property["signature"]
        .as_str()
        .expect("textures property should include signature");
    let textures = decode_textures_property(&profile_body);
    assert!(
        textures["textures"]["SKIN"]["url"]
            .as_str()
            .unwrap()
            .starts_with("https://skin.example.test/yggdrasil/textures/")
    );

    verify_property_signature(public_key_pem, value, signature);
}

#[actix_web::test]
async fn yggdrasil_profile_textures_unsigned_queries_omit_signature() {
    let state = setup_yggdrasil().await;
    let private_key =
        aster_yggdrasil::services::yggdrasil::signature::generate_private_key_pem(2048)
            .expect("test signature key should generate");
    store_signature_key(&state, &private_key).await;

    let app = create_test_app!(state);
    let access = setup_admin!(app);
    let profile_id = create_profile!(&app, &access, "UnsignedSkin");
    let login = ygg_login!(&app, "admin@example.com", "unsigned-texture-client");

    let resp = upload_texture_req!(
        app,
        &login.access_token,
        &profile_id,
        "skin",
        None,
        &png_texture(64, 64)
    );
    assert_eq!(resp.status(), 204);

    for uri in [
        format!("/api/yggdrasil/sessionserver/session/minecraft/profile/{profile_id}"),
        format!(
            "/api/yggdrasil/sessionserver/session/minecraft/profile/{profile_id}?unsigned=true"
        ),
    ] {
        let req = crate::common::request::get().uri(&uri).to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 200);
        let profile_body: Value = test::read_body_json(resp).await;
        let textures_property = profile_body["properties"]
            .as_array()
            .unwrap()
            .iter()
            .find(|property| property["name"] == "textures")
            .expect("textures property should exist");
        assert!(
            textures_property.get("signature").is_none()
                || textures_property["signature"].is_null()
        );
    }
}

#[actix_web::test]
async fn yggdrasil_profile_textures_invalid_runtime_key_returns_protocol_error() {
    let state = setup_yggdrasil().await;
    store_signature_key(&state, "not a pem").await;

    let app = create_test_app!(state);
    let access = setup_admin!(app);
    let profile_id = create_profile!(&app, &access, "BrokenKeySkin");
    let login = ygg_login!(&app, "admin@example.com", "broken-key-texture-client");

    let resp = upload_texture_req!(
        app,
        &login.access_token,
        &profile_id,
        "skin",
        None,
        &png_texture(64, 64)
    );
    assert_eq!(resp.status(), 204);

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/yggdrasil/sessionserver/session/minecraft/profile/{profile_id}?unsigned=false"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_ygg_error(resp, 500, "InternalServerError", "Internal server error.").await;
}

#[actix_web::test]
async fn minecraft_services_public_keys_serves_signature_key_matching_metadata() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state);

    // Public and unauthenticated: the 26.x client fetches it during discovery.
    let req = crate::common::request::get()
        .uri("/api/yggdrasil/minecraftservices/publickeys")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;

    let property_keys = body["profilePropertyKeys"]
        .as_array()
        .expect("profilePropertyKeys list should exist");
    assert_eq!(
        property_keys.len(),
        1,
        "the texture-signature key is the single profile property key"
    );
    assert_eq!(
        body["playerCertificateKeys"]
            .as_array()
            .expect("playerCertificateKeys list should exist")
            .len(),
        0,
        "no chat certificates are issued"
    );
    assert!(
        body.get("publicKeySignature").is_none(),
        "KeySetResponse carries no signature fields: trust rests on TLS + discovery"
    );

    let public_key_base64 = property_keys[0]["publicKey"]
        .as_str()
        .expect("publicKey should be a string");
    let der = base64::engine::general_purpose::STANDARD
        .decode(public_key_base64)
        .expect("publicKey should be valid base64");
    let key_set_key = rsa::PublicKey::from_public_key_der(&der)
        .expect("publicKey should decode as X.509 SubjectPublicKeyInfo");

    // Same key the metadata publishes as the `signaturePublickey` PEM.
    let req = crate::common::request::get()
        .uri("/api/yggdrasil/")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let metadata: Value = test::read_body_json(resp).await;
    let metadata_pem = metadata["signaturePublickey"]
        .as_str()
        .expect("metadata should publish signaturePublickey");
    let metadata_key = rsa::PublicKey::from_public_key_pem(metadata_pem)
        .expect("metadata signaturePublickey should parse as PEM");
    assert_eq!(
        key_set_key
            .to_public_key_der()
            .expect("key-set key should encode")
            .as_bytes(),
        metadata_key
            .to_public_key_der()
            .expect("metadata key should encode")
            .as_bytes(),
        "key set and metadata must publish the same signature key"
    );
}
