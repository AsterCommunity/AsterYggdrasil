#![expect(
    clippy::indexing_slicing,
    clippy::string_slice,
    reason = "Test-only code: assertions index freshly built rows, JSON bodies and fixture buffers with known shapes; string fixtures are ASCII constants sliced at literal offsets."
)]

use crate::db::repository::{
    minecraft_profile_repo, minecraft_profile_texture_repo, minecraft_texture_repo,
};
use crate::runtime::AppState;
use crate::services::texture::*;
use aster_yggdrasil_model::types::user::UserRole;
use aster_yggdrasil_model::types::yggdrasil::{MinecraftTextureModel, MinecraftTextureType};
use sha2::Digest;
use std::io::Cursor;
use std::sync::Arc;

pub(super) fn png(width: u32, height: u32) -> Vec<u8> {
    let mut bytes = Vec::new();
    let image = image::RgbaImage::from_pixel(width, height, image::Rgba([0, 0, 0, 0]));
    image
        .write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png)
        .unwrap();
    bytes
}

pub(super) async fn test_state(texture_root: String) -> AppState {
    let config = Arc::new(crate::config::Config {
        texture_storage: aster_yggdrasil_texture_storage::TextureStorageConfig {
            backend: "local".to_string(),
            local_root: texture_root,
            ..Default::default()
        },
        ..Default::default()
    });
    crate::runtime::test_support::setup_state_with_config(
        crate::runtime::test_support::connect_in_memory().await,
        config,
    )
    .await
}

async fn create_profile_texture_asset(
    state: &AppState,
    user_id: i64,
    profile_id: i64,
    texture_type: MinecraftTextureType,
    hash: &str,
    storage_key: &str,
    enters_wardrobe: bool,
) {
    let now = crate::runtime::clock::system_clock()
        .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
        .expect("the system clock should read");
    let blob = match crate::db::repository::texture_blob_repo::find_active_by_hash(
        state.writer_db(),
        hash,
    )
    .await
    .unwrap()
    {
        Some(blob) => blob,
        None => crate::db::repository::texture_blob_repo::create(
            state.writer_db(),
            crate::db::repository::texture_blob_repo::CreateTextureBlob {
                hash,
                storage_key,
                mime_type: "image/png",
                file_size: 1,
            },
            now,
        )
        .await
        .unwrap(),
    };
    let texture = aster_forge_db::transaction::with_transaction(state.writer_db(), async |txn| {
        minecraft_texture_repo::create(
            txn,
            minecraft_texture_repo::CreateMinecraftTexture {
                blob_id: blob.id,
                user_id,
                texture_type,
                width: 64,
                height: 64,
                texture_model: MinecraftTextureModel::Default,
            },
            now,
        )
        .await
    })
    .await
    .unwrap();
    if enters_wardrobe {
        crate::db::repository::wardrobe_item_repo::create(state.writer_db(), &texture, None, now)
            .await
            .unwrap();
    }
    minecraft_profile_texture_repo::upsert_for_profile(
        state.writer_db(),
        minecraft_profile_texture_repo::UpsertMinecraftProfileTexture {
            profile_id,
            texture_id: texture.id,
            texture_type,
        },
        now,
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn cleanup_orphan_texture_blobs_deletes_unreferenced_storage_keys_only() {
    let now = crate::runtime::clock::system_clock()
        .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
        .expect("the system clock should read");
    let root = std::env::temp_dir().join(format!(
        "asteryggdrasil-orphan-textures-{}",
        uuid::Uuid::new_v4()
    ));
    let state = test_state(root.to_string_lossy().to_string()).await;
    let referenced_hash = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    let orphan_hash = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    let referenced_key = format!("aa/{referenced_hash}.png");
    let orphan_key = format!("bb/{orphan_hash}.png");
    let avatar_key = "avatar/user/1/v1/512.webp";
    let referenced_path = root.join(&referenced_key);
    let orphan_path = root.join(&orphan_key);
    let avatar_path = root.join(avatar_key);
    tokio::fs::create_dir_all(referenced_path.parent().unwrap())
        .await
        .unwrap();
    tokio::fs::create_dir_all(orphan_path.parent().unwrap())
        .await
        .unwrap();
    tokio::fs::create_dir_all(avatar_path.parent().unwrap())
        .await
        .unwrap();
    tokio::fs::write(&referenced_path, png(64, 64))
        .await
        .unwrap();
    tokio::fs::write(&orphan_path, png(64, 64)).await.unwrap();
    tokio::fs::write(&avatar_path, b"avatar").await.unwrap();

    // Preview objects (review 2026-12-20 m8): one over a live hash, one over
    // a hash with no texture rows at all, one over an embedded default
    // skin's hash.
    let live_preview_key = format!("texture-previews/{referenced_hash}/skin3d-default-1234.png");
    let orphan_preview_key = format!("texture-previews/{orphan_hash}/skin3d-default-1234.png");
    let builtin_preview_key = format!(
        "texture-previews/{}/skin3d-default-1234.png",
        crate::services::texture::builtin::STEVE_HASH
    );
    // Junk under the preview prefix carries no 64-hex hash segment: it is
    // neither swept nor counted.
    let junk_without_hash = "texture-previews/nohash".to_string();
    let junk_not_a_hash =
        "texture-previews/zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz/x.png"
            .to_string();
    for key in [
        &live_preview_key,
        &orphan_preview_key,
        &builtin_preview_key,
        &junk_without_hash,
        &junk_not_a_hash,
    ] {
        let path = root.join(key);
        tokio::fs::create_dir_all(path.parent().unwrap())
            .await
            .unwrap();
        tokio::fs::write(path, png(64, 64)).await.unwrap();
    }

    let user = crate::runtime::test_support::create_account(
        &state,
        "cleanup-user",
        "texture-cleanup@example.com",
        UserRole::User,
    )
    .await;
    let profile = minecraft_profile_repo::create(
        state.writer_db(),
        user.id(),
        "1234567890abcdef1234567890abcdef",
        "CleanupSkin",
        MinecraftTextureModel::Default,
        "skin,cape",
        now,
    )
    .await
    .unwrap();
    create_profile_texture_asset(
        &state,
        user.id(),
        profile.id,
        MinecraftTextureType::Skin,
        referenced_hash,
        &referenced_key,
        false,
    )
    .await;

    let result = cleanup_orphan_texture_blobs(&state).await.unwrap();

    assert_eq!(
        result,
        OrphanTextureCleanupResult {
            scanned: 2,
            deleted: 1,
            skipped: 1,
            failed: 0,
            preview_deleted: 1,
        }
    );
    assert!(tokio::fs::try_exists(referenced_path).await.unwrap());
    assert!(!tokio::fs::try_exists(orphan_path).await.unwrap());
    assert!(tokio::fs::try_exists(avatar_path).await.unwrap());
    // The preview over the deleted texture's hash is swept; the ones over
    // the live texture and the default skin stay.
    assert!(
        tokio::fs::try_exists(root.join(&live_preview_key))
            .await
            .unwrap()
    );
    assert!(
        !tokio::fs::try_exists(root.join(&orphan_preview_key))
            .await
            .unwrap()
    );
    assert!(
        tokio::fs::try_exists(root.join(&builtin_preview_key))
            .await
            .unwrap()
    );
    // The junk objects stay: the sweep neither matches nor counts them.
    assert!(
        tokio::fs::try_exists(root.join(junk_without_hash))
            .await
            .unwrap()
    );
    assert!(
        tokio::fs::try_exists(root.join(junk_not_a_hash))
            .await
            .unwrap()
    );
    if let Err(error) = tokio::fs::remove_dir_all(root).await {
        assert_eq!(error.kind(), std::io::ErrorKind::NotFound);
    }
}

#[tokio::test]
async fn check_texture_storage_consistency_reports_missing_and_storage_key_mismatch() {
    let now = crate::runtime::clock::system_clock()
        .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
        .expect("the system clock should read");
    let root = std::env::temp_dir().join(format!(
        "asteryggdrasil-texture-consistency-{}",
        uuid::Uuid::new_v4()
    ));
    let state = test_state(root.to_string_lossy().to_string()).await;
    let valid_bytes = png(64, 64);
    let valid_hash = hex::encode(sha2::Sha256::digest(&valid_bytes));
    let valid_key = format!("{}/{}.png", &valid_hash[..2], valid_hash);
    let mismatch_key = "bb/mismatch.png";
    let missing_key = "cc/missing.png";
    tokio::fs::create_dir_all(root.join(&valid_key).parent().unwrap())
        .await
        .unwrap();
    tokio::fs::create_dir_all(root.join("bb")).await.unwrap();
    tokio::fs::write(root.join(&valid_key), &valid_bytes)
        .await
        .unwrap();
    tokio::fs::write(root.join(mismatch_key), png(64, 64))
        .await
        .unwrap();

    let user = crate::runtime::test_support::create_account(
        &state,
        "consistency-user",
        "texture-consistency@example.com",
        UserRole::User,
    )
    .await;
    let profile = minecraft_profile_repo::create(
        state.writer_db(),
        user.id(),
        "abcdefabcdefabcdefabcdefabcdefab",
        "ConsistencySkin",
        MinecraftTextureModel::Default,
        "skin,cape",
        now,
    )
    .await
    .unwrap();
    for (texture_type, hash, storage_key) in [
        (
            MinecraftTextureType::Skin,
            valid_hash.as_str(),
            valid_key.as_str(),
        ),
        (
            MinecraftTextureType::Cape,
            "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff",
            mismatch_key,
        ),
    ] {
        create_profile_texture_asset(
            &state,
            user.id(),
            profile.id,
            texture_type,
            hash,
            storage_key,
            false,
        )
        .await;
    }
    let second_profile = minecraft_profile_repo::create(
        state.writer_db(),
        user.id(),
        "fedcbafedcbafedcbafedcbafedcbafe",
        "MissingTexture",
        MinecraftTextureModel::Default,
        "skin,cape",
        now,
    )
    .await
    .unwrap();
    create_profile_texture_asset(
        &state,
        user.id(),
        second_profile.id,
        MinecraftTextureType::Skin,
        "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee",
        missing_key,
        false,
    )
    .await;

    let report = check_texture_storage_consistency(&state).await.unwrap();

    assert_eq!(report.checked, 3);
    assert_eq!(report.missing, 1);
    assert_eq!(report.hash_mismatched, 1);
    assert_eq!(report.issues.len(), 2);
    assert!(report.issues.iter().any(|issue| issue.kind
        == TextureStoreConsistencyIssueKind::MissingObject
        && issue.storage_key == missing_key));
    assert!(report.issues.iter().any(|issue| issue.kind
        == TextureStoreConsistencyIssueKind::HashMismatch
        && issue.storage_key == mismatch_key));
    tokio::fs::remove_dir_all(root).await.unwrap();
}

#[tokio::test]
async fn register_bound_textures_in_wardrobe_converts_and_deduplicates_existing_bindings() {
    let now = crate::runtime::clock::system_clock()
        .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
        .expect("the system clock should read");
    let root = std::env::temp_dir().join(format!(
        "asteryggdrasil-wardrobe-register-{}",
        uuid::Uuid::new_v4()
    ));
    let state = test_state(root.to_string_lossy().to_string()).await;
    let user = crate::runtime::test_support::create_account(
        &state,
        "wardrobe-reg",
        "wardrobe-register@example.com",
        UserRole::User,
    )
    .await;
    let profile_a = minecraft_profile_repo::create(
        state.writer_db(),
        user.id(),
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        "RegisterOne",
        MinecraftTextureModel::Default,
        "skin,cape",
        now,
    )
    .await
    .unwrap();
    let profile_b = minecraft_profile_repo::create(
        state.writer_db(),
        user.id(),
        "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
        "RegisterTwo",
        MinecraftTextureModel::Default,
        "skin,cape",
        now,
    )
    .await
    .unwrap();
    let shared_hash = "1234567890abcdef1234567890abcdef1234567890abcdef1234567890abcdef";
    create_profile_texture_asset(
        &state,
        user.id(),
        profile_a.id,
        MinecraftTextureType::Skin,
        shared_hash,
        "aa/shared.png",
        false,
    )
    .await;
    create_profile_texture_asset(
        &state,
        user.id(),
        profile_b.id,
        MinecraftTextureType::Skin,
        shared_hash,
        "bb/shared.png",
        false,
    )
    .await;

    let result = register_bound_textures_in_wardrobe(&state).await.unwrap();
    assert_eq!(result.scanned_bindings, 2);
    assert_eq!(result.converted_textures, 1);
    assert_eq!(result.rebound_bindings, 1);
    assert_eq!(result.removed_duplicate_textures, 1);

    let shared_texture_ids: Vec<i64> =
        minecraft_texture_repo::list_by_hash(state.writer_db(), shared_hash)
            .await
            .unwrap()
            .into_iter()
            .map(|texture| texture.id)
            .collect();
    let wardrobe_count = crate::db::repository::wardrobe_item_repo::list_for_texture_ids(
        state.writer_db(),
        &shared_texture_ids,
    )
    .await
    .unwrap()
    .len();
    assert_eq!(wardrobe_count, 1);
    let bindings = minecraft_profile_texture_repo::list_by_hash(state.reader_db(), shared_hash)
        .await
        .unwrap();
    assert_eq!(bindings.len(), 2);
    for binding in &bindings {
        assert!(
            crate::db::repository::wardrobe_item_repo::find_by_texture(
                state.reader_db(),
                binding.texture.id,
            )
            .await
            .unwrap()
            .is_some(),
            "rebound bindings must have wardrobe entries"
        );
    }
    if let Err(error) = tokio::fs::remove_dir_all(root).await {
        assert_eq!(error.kind(), std::io::ErrorKind::NotFound);
    }
}

#[tokio::test]
async fn register_bound_textures_never_renames_existing_wardrobe_entries() {
    let now = crate::runtime::clock::system_clock()
        .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
        .expect("the system clock should read");
    let root = std::env::temp_dir().join(format!(
        "asteryggdrasil-wardrobe-register-names-{}",
        uuid::Uuid::new_v4()
    ));
    let state = test_state(root.to_string_lossy().to_string()).await;
    let user = crate::runtime::test_support::create_account(
        &state,
        "wardrobe-names",
        "wardrobe-names@example.com",
        UserRole::User,
    )
    .await;
    let mut profiles = Vec::new();
    for (uuid, name) in [
        ("cccccccccccccccccccccccccccccccc", "NamesOne"),
        ("dddddddddddddddddddddddddddddddd", "NamesTwo"),
        ("eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee", "NamesThree"),
    ] {
        profiles.push(
            minecraft_profile_repo::create(
                state.writer_db(),
                user.id(),
                uuid,
                name,
                MinecraftTextureModel::Default,
                "skin,cape",
                now,
            )
            .await
            .unwrap(),
        );
    }
    let named_hash = "aaaabbbbccccddddaaaabbbbccccddddaaaabbbbccccddddaaaabbbbccccdddd";
    let fresh_hash = "1111222233334444111122223333444411112222333344441111222233334444";
    // A named wardrobe asset and a bound duplicate of it outside the wardrobe.
    create_profile_texture_asset(
        &state,
        user.id(),
        profiles[0].id,
        MinecraftTextureType::Skin,
        named_hash,
        "aa/named.png",
        true,
    )
    .await;
    create_profile_texture_asset(
        &state,
        user.id(),
        profiles[1].id,
        MinecraftTextureType::Skin,
        named_hash,
        "aa/named.png",
        false,
    )
    .await;
    // A bound asset with no wardrobe entry and no duplicate.
    create_profile_texture_asset(
        &state,
        user.id(),
        profiles[2].id,
        MinecraftTextureType::Skin,
        fresh_hash,
        "11/fresh.png",
        false,
    )
    .await;
    let named = minecraft_texture_repo::list_by_hash(state.writer_db(), named_hash)
        .await
        .unwrap()
        .into_iter()
        .min_by_key(|texture| texture.id)
        .unwrap();
    assert!(
        crate::db::repository::wardrobe_item_repo::update_display_name(
            state.writer_db(),
            named.id,
            Some("Keep me"),
        )
        .await
        .unwrap()
    );

    let result = register_bound_textures_in_wardrobe(&state).await.unwrap();
    assert_eq!(result.converted_textures, 1);
    assert_eq!(result.rebound_bindings, 1);
    assert_eq!(result.removed_duplicate_textures, 1);

    // The rebound slot points at the named entry, whose name survived.
    let bindings = minecraft_profile_texture_repo::list_by_hash(state.reader_db(), named_hash)
        .await
        .unwrap();
    assert_eq!(bindings.len(), 2);
    assert!(
        bindings
            .iter()
            .all(|binding| binding.texture.id == named.id)
    );
    let entry =
        crate::db::repository::wardrobe_item_repo::find_by_texture(state.writer_db(), named.id)
            .await
            .unwrap()
            .unwrap();
    assert_eq!(entry.display_name.as_deref(), Some("Keep me"));

    // The converted asset has no name to inherit: names live only on
    // wardrobe entries, and it never had one.
    let fresh = minecraft_texture_repo::list_by_hash(state.writer_db(), fresh_hash)
        .await
        .unwrap();
    assert_eq!(fresh.len(), 1);
    let converted =
        crate::db::repository::wardrobe_item_repo::find_by_texture(state.writer_db(), fresh[0].id)
            .await
            .unwrap()
            .unwrap();
    assert_eq!(converted.display_name, None);
    assert_eq!(
        converted.fingerprint.as_deref(),
        Some(format!("skin:default:{fresh_hash}").as_str())
    );

    // A second scan is a no-op.
    let again = register_bound_textures_in_wardrobe(&state).await.unwrap();
    assert_eq!(again.converted_textures, 0);
    assert_eq!(again.rebound_bindings, 0);
    assert_eq!(again.removed_duplicate_textures, 0);
    if let Err(error) = tokio::fs::remove_dir_all(root).await {
        assert_eq!(error.kind(), std::io::ErrorKind::NotFound);
    }
}

#[tokio::test]
async fn registration_skips_an_asset_unbound_after_the_scan() {
    let now = crate::runtime::clock::system_clock()
        .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
        .expect("the system clock should read");
    let root = std::env::temp_dir().join(format!(
        "asteryggdrasil-wardrobe-register-unbound-{}",
        uuid::Uuid::new_v4()
    ));
    let state = test_state(root.to_string_lossy().to_string()).await;
    let user = crate::runtime::test_support::create_account(
        &state,
        "wardrobe-unbound",
        "wardrobe-unbound@example.com",
        UserRole::User,
    )
    .await;
    let profile = minecraft_profile_repo::create(
        state.writer_db(),
        user.id(),
        "ffffffffffffffffffffffffffffffff",
        "UnboundOne",
        MinecraftTextureModel::Default,
        "skin,cape",
        now,
    )
    .await
    .unwrap();
    let hash = "9999888877776666999988887777666699998888777766669999888877776666";
    create_profile_texture_asset(
        &state,
        user.id(),
        profile.id,
        MinecraftTextureType::Skin,
        hash,
        "99/unbound.png",
        false,
    )
    .await;
    let snapshot = minecraft_profile_texture_repo::list_all(state.reader_db())
        .await
        .unwrap()
        .pop()
        .unwrap();
    // The player clears the slot after the scan read it.
    minecraft_profile_texture_repo::delete_by_texture_id(state.writer_db(), snapshot.texture.id)
        .await
        .unwrap();

    let decision = crate::services::texture::upload::collect_bound_texture(&state, &snapshot)
        .await
        .unwrap();
    assert!(decision.is_none(), "{decision:?}");
    assert!(
        crate::db::repository::wardrobe_item_repo::find_by_texture(
            state.writer_db(),
            snapshot.texture.id
        )
        .await
        .unwrap()
        .is_none(),
        "an unbound asset must not enter the wardrobe"
    );
    if let Err(error) = tokio::fs::remove_dir_all(root).await {
        assert_eq!(error.kind(), std::io::ErrorKind::NotFound);
    }
}
