//! Upload pipeline temp-file hygiene.

use super::store_wardrobe_texture;
use crate::db::repository::{texture_blob_repo, user_repo};
use crate::services::texture::TextureErrorKind;
use crate::services::texture::shared::temporary_processed_path;
use aster_forge_utils::time::{Clock, SystemClock};
use aster_yggdrasil_model::types::{
    user::UserRole,
    yggdrasil::{MinecraftTextureModel, MinecraftTextureType, MinecraftTextureVisibility},
};
use std::path::{Path, PathBuf};
use std::sync::Arc;

async fn state_with_root(root: &Path) -> crate::runtime::AppState {
    let test_db = crate::runtime::test_support::memory_database().await;
    crate::services::ops::config::ensure_defaults(&test_db.stores.system_config)
        .await
        .expect("upload test defaults should seed");
    let config = Arc::new(crate::config::Config {
        texture_storage: aster_yggdrasil_texture_storage::TextureStorageConfig {
            backend: "local".to_string(),
            local_root: root.join("objects").to_string_lossy().into_owned(),
            ..Default::default()
        },
        ..Default::default()
    });
    crate::runtime::test_support::setup_state_with_config(test_db, config).await
}

async fn write_source(root: &Path, bytes: &[u8]) -> PathBuf {
    let source = root.join(format!("{}.upload", uuid::Uuid::new_v4()));
    tokio::fs::create_dir_all(root).await.unwrap();
    tokio::fs::write(&source, bytes).await.unwrap();
    source
}

fn png(width: u32, height: u32) -> Vec<u8> {
    let mut bytes = Vec::new();
    image::RgbaImage::from_pixel(width, height, image::Rgba([0, 0, 0, 0]))
        .write_to(
            &mut std::io::Cursor::new(&mut bytes),
            image::ImageFormat::Png,
        )
        .unwrap();
    bytes
}

#[tokio::test]
async fn processed_temp_file_is_removed_on_success_and_failure() {
    let root = std::env::temp_dir().join(format!("ygg-upload-temp-{}", uuid::Uuid::new_v4()));
    let state = state_with_root(&root).await;
    let owner = user_repo::create(
        state.writer_db(),
        SystemClock.now(),
        "upload-temp-owner",
        "upload-temp-owner@example.test",
        "hash",
        UserRole::User,
    )
    .await
    .unwrap()
    .id;

    // Valid header with a body the sanitizer rejects after it has already
    // created the processed output file.
    let mut truncated = png(64, 64);
    truncated.truncate(truncated.len() / 2);
    for bytes in [b"not a png".to_vec(), truncated] {
        let source = write_source(&root, &bytes).await;
        let error = store_wardrobe_texture(
            &state,
            owner,
            MinecraftTextureType::Skin,
            MinecraftTextureModel::Default,
            MinecraftTextureVisibility::Private,
            None,
            source.clone(),
        )
        .await
        .unwrap_err();
        assert_eq!(error.kind(), TextureErrorKind::InvalidPng);
        assert!(
            !temporary_processed_path(&source).exists(),
            "processed temp file must not outlive a rejected upload"
        );
    }

    let source = write_source(&root, &png(64, 64)).await;
    store_wardrobe_texture(
        &state,
        owner,
        MinecraftTextureType::Skin,
        MinecraftTextureModel::Default,
        MinecraftTextureVisibility::Private,
        None,
        source.clone(),
    )
    .await
    .unwrap();
    assert!(!temporary_processed_path(&source).exists());
    assert_eq!(
        texture_blob_repo::list_all(state.writer_db())
            .await
            .unwrap()
            .len(),
        1
    );

    tokio::fs::remove_dir_all(root).await.unwrap();
}
