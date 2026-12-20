//! Tests for the minecraft texture repository submodules (compiled only under `cfg(test)`).

use super::search::load_ranked_assets;
use super::{CreateMinecraftTexture, create, list_all, list_by_hash};

#[cfg(test)]
#[expect(
    clippy::indexing_slicing,
    clippy::string_slice,
    reason = "Test-only code: assertions index freshly built rows, JSON bodies and fixture buffers with known shapes; string fixtures are ASCII constants sliced at literal offsets."
)]
mod repo {
    use super::{CreateMinecraftTexture, create, list_all, list_by_hash};
    use crate::db::repository::texture_blob_repo;
    use aster_yggdrasil_model::entities::minecraft_texture;
    use aster_yggdrasil_model::types::{
        user::UserRole,
        yggdrasil::{MinecraftTextureModel, MinecraftTextureType},
    };
    use sea_orm::{ColumnTrait, EntityTrait, QueryFilter};

    /// A migrated test state and the account that owns the textures.
    async fn state_and_owner() -> (crate::runtime::AppState, i64) {
        let state = crate::runtime::test_support::setup_state().await;
        let owner = crate::runtime::test_support::create_account(
            &state,
            "texture-owner",
            "texture-repo-owner@example.test",
            UserRole::User,
        )
        .await;
        (state, owner.id())
    }

    async fn blob(db: &sea_orm::DatabaseConnection, hash: &str) -> i64 {
        let now = crate::runtime::clock::system_clock()
            .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
            .expect("the system clock should read");
        texture_blob_repo::create(
            db,
            texture_blob_repo::CreateTextureBlob {
                hash,
                storage_key: &format!("{}/{hash}.png", &hash[..2]),
                mime_type: "image/png",
                file_size: 4,
            },
            now,
        )
        .await
        .unwrap()
        .id
    }

    fn texture_input(user_id: i64, blob_id: i64) -> CreateMinecraftTexture {
        CreateMinecraftTexture {
            user_id,
            texture_type: MinecraftTextureType::Skin,
            blob_id,
            width: 64,
            height: 64,
            texture_model: MinecraftTextureModel::Default,
        }
    }

    #[tokio::test]
    async fn ranked_reload_keeps_the_listing_filters_and_rank_order() {
        let now = crate::runtime::clock::system_clock()
            .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
            .expect("the system clock should read");
        let (state, user_id) = state_and_owner().await;
        let db = state.writer_db().clone();
        let shared = blob(&db, "ee55").await;
        let mut ids = Vec::new();
        for texture_type in [
            MinecraftTextureType::Skin,
            MinecraftTextureType::Cape,
            MinecraftTextureType::Skin,
        ] {
            let asset = aster_forge_db::transaction::with_transaction(&db, async |txn| {
                create(
                    txn,
                    CreateMinecraftTexture {
                        texture_type,
                        ..texture_input(user_id, shared)
                    },
                    now,
                )
                .await
            })
            .await
            .unwrap();
            ids.push(asset.id);
        }
        // The ranking read selected these in this order; the reload keeps the
        // listing filters (skin slots only), so the cape in the middle drops
        // out instead of being returned unfiltered.
        let ranked = vec![ids[2], ids[1], ids[0]];
        let skins_only = minecraft_texture::Entity::find()
            .filter(minecraft_texture::Column::TextureType.eq(MinecraftTextureType::Skin));
        let loaded = super::load_ranked_assets(&db, skins_only, &ranked)
            .await
            .unwrap()
            .iter()
            .map(|asset| asset.id)
            .collect::<Vec<_>>();
        assert_eq!(loaded, vec![ids[2], ids[0]]);
    }

    #[tokio::test]
    async fn listings_join_each_asset_with_its_blob() {
        let now = crate::runtime::clock::system_clock()
            .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
            .expect("the system clock should read");
        let (state, user_id) = state_and_owner().await;
        let db = state.writer_db().clone();
        let shared = blob(&db, "aa11").await;
        let other = blob(&db, "bb22").await;
        let mut expected = Vec::new();
        for blob_id in [shared, other, shared, shared] {
            let asset = aster_forge_db::transaction::with_transaction(&db, async |txn| {
                create(txn, texture_input(user_id, blob_id), now).await
            })
            .await
            .unwrap();
            expected.push((asset.id, blob_id));
        }

        let listed = list_all(&db).await.unwrap();
        assert_eq!(
            listed
                .iter()
                .map(|asset| (asset.id, asset.blob.id))
                .collect::<Vec<_>>(),
            expected
        );
        for asset in &listed {
            assert_eq!(asset.texture.blob_id, asset.blob.id);
            assert_eq!(asset.hash, asset.blob.hash);
            assert_eq!(asset.storage_key, asset.blob.storage_key);
        }
        assert_eq!(list_by_hash(&db, "aa11").await.unwrap().len(), 3);
        assert_eq!(list_by_hash(&db, "bb22").await.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn create_on_retired_blob_is_a_retryable_conflict() {
        let now = crate::runtime::clock::system_clock()
            .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
            .expect("the system clock should read");
        let (state, user_id) = state_and_owner().await;
        let db = state.writer_db().clone();

        let claimed = blob(&db, "cc33").await;
        assert!(
            texture_blob_repo::claim_cleanup(&db, claimed, now)
                .await
                .unwrap()
        );
        let error = aster_forge_db::transaction::with_transaction(&db, async |txn| {
            create(txn, texture_input(user_id, claimed), now).await
        })
        .await
        .unwrap_err();
        assert_eq!(
            error.database_error_kind(),
            Some(aster_forge_db::DatabaseErrorKind::SerializationFailure)
        );

        assert!(
            texture_blob_repo::delete_claimed(&db, claimed)
                .await
                .unwrap()
        );
        let error = aster_forge_db::transaction::with_transaction(&db, async |txn| {
            create(txn, texture_input(user_id, claimed), now).await
        })
        .await
        .unwrap_err();
        assert_eq!(
            error.database_error_kind(),
            Some(aster_forge_db::DatabaseErrorKind::SerializationFailure)
        );

        // An unpublished reservation is caller misuse, not a lost race.
        let reserved = texture_blob_repo::reserve_upload(
            &db,
            texture_blob_repo::CreateTextureBlob {
                hash: "dd44",
                storage_key: "dd/dd44/0.png",
                mime_type: "image/png",
                file_size: 4,
            },
            now,
        )
        .await
        .unwrap();
        let error = aster_forge_db::transaction::with_transaction(&db, async |txn| {
            create(txn, texture_input(user_id, reserved.id), now).await
        })
        .await
        .unwrap_err();
        assert_eq!(error.database_error_kind(), None);
        assert_eq!(error.status_code(), actix_web::http::StatusCode::NOT_FOUND);
    }
}
