//! Wardrobe entry uniqueness per owner and texture fingerprint, enforced by
//! `idx_wardrobe_items_user_fingerprint` on every database backend.

mod common;

use aster_forge_utils::time::{Clock, SystemClock};
use aster_yggdrasil::api::error_code::AsterErrorCode;
use aster_yggdrasil::db::repository::{
    minecraft_texture_repo, texture_blob_repo, user_repo, wardrobe_item_repo,
};
use aster_yggdrasil::errors::AsterError;
use aster_yggdrasil::runtime::AppState;
use aster_yggdrasil::services::texture;
use aster_yggdrasil_model::types::user::UserRole;
use aster_yggdrasil_model::types::yggdrasil::{
    MinecraftTextureModel, MinecraftTextureType, MinecraftTextureVisibility,
};
use sea_orm::{ColumnTrait, DatabaseConnection, EntityTrait, PaginatorTrait, QueryFilter};

const HASH: &str = "f00df00df00df00df00df00df00df00df00df00df00df00df00df00df00df00d";

async fn owner(state: &AppState) -> i64 {
    user_repo::create(
        state.writer_db(),
        SystemClock.now(),
        "fingerprint-owner",
        "fingerprint-owner@example.test",
        "hash",
        UserRole::User,
    )
    .await
    .unwrap()
    .id
}

/// Creates a bare asset of the shared blob, outside any wardrobe.
async fn asset(
    state: &AppState,
    user_id: i64,
    model: MinecraftTextureModel,
) -> minecraft_texture_repo::TextureAsset {
    let blob = match texture_blob_repo::find_active_by_hash(state.writer_db(), HASH)
        .await
        .unwrap()
    {
        Some(blob) => blob,
        None => texture_blob_repo::create(
            state.writer_db(),
            SystemClock.now(),
            texture_blob_repo::CreateTextureBlob {
                hash: HASH,
                storage_key: "f0/fingerprint.png",
                mime_type: "image/png",
                file_size: 1,
            },
        )
        .await
        .unwrap(),
    };
    aster_forge_db::transaction::with_transaction(state.writer_db(), async |txn| {
        minecraft_texture_repo::create(
            txn,
            SystemClock.now(),
            minecraft_texture_repo::CreateMinecraftTexture {
                user_id,
                texture_type: MinecraftTextureType::Skin,
                blob_id: blob.id,
                width: 64,
                height: 64,
                texture_model: model,
                visibility: MinecraftTextureVisibility::Private,
            },
        )
        .await
    })
    .await
    .unwrap()
}

async fn entry_count(db: &DatabaseConnection, user_id: i64) -> u64 {
    aster_yggdrasil::entities::wardrobe_item::Entity::find()
        .filter(aster_yggdrasil::entities::wardrobe_item::Column::UserId.eq(user_id))
        .count(db)
        .await
        .unwrap()
}

/// Separate pools stand in for separate writers. SQLite test databases are
/// private in-memory databases, so the single shared writer is used there.
async fn writer_connections(state: &AppState, count: usize) -> Vec<DatabaseConnection> {
    let mut connections = Vec::with_capacity(count);
    for _ in 0..count {
        connections.push(
            if state.writer_db().get_database_backend() == sea_orm::DbBackend::Sqlite {
                state.writer_db().clone()
            } else {
                aster_yggdrasil::db::open_database(
                    &state.config.database_config().unwrap(),
                    &aster_forge_metrics::NoopMetrics::arc(),
                )
                .await
                .unwrap()
                .writer()
                .clone()
            },
        );
    }
    connections
}

/// Collects `texture` in a transaction of its own, as the wardrobe service does inside its
/// write transaction.
async fn collect(
    db: &DatabaseConnection,
    texture: &minecraft_texture_repo::TextureAsset,
    display_name: Option<&str>,
) -> wardrobe_item_repo::CollectOutcome {
    aster_forge_db::transaction::with_transaction(db, async |txn| {
        wardrobe_item_repo::collect_or_find_duplicate(txn, SystemClock.now(), texture, display_name)
            .await
    })
    .await
    .unwrap()
}

#[actix_web::test]
async fn concurrent_collection_of_one_fingerprint_yields_exactly_one_entry() {
    let state = common::setup().await;
    let user_id = owner(&state).await;
    let mut assets = Vec::new();
    for _ in 0..4 {
        assets.push(asset(&state, user_id, MinecraftTextureModel::Default).await);
    }
    let connections = writer_connections(&state, assets.len()).await;

    // No owner lock: the unique constraint alone must arbitrate.
    let outcomes = futures::future::join_all(
        assets
            .iter()
            .zip(&connections)
            .map(|(texture, db)| async move { collect(db, texture, None).await }),
    )
    .await;

    let winners = outcomes
        .iter()
        .filter_map(|outcome| match outcome {
            wardrobe_item_repo::CollectOutcome::Collected {
                entry,
                inserted: true,
            } => Some(entry.texture_id),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(
        winners.len(),
        1,
        "exactly one asset may enter: {outcomes:?}"
    );
    for outcome in &outcomes {
        match outcome {
            wardrobe_item_repo::CollectOutcome::Collected { inserted, .. } => {
                assert!(*inserted, "no asset was collected before: {outcomes:?}");
            }
            wardrobe_item_repo::CollectOutcome::Duplicate(entry) => {
                assert_eq!(entry.texture_id, winners[0]);
            }
        }
    }
    assert_eq!(entry_count(state.writer_db(), user_id).await, 1);
}

#[actix_web::test]
async fn collecting_again_keeps_the_existing_entry_and_its_name() {
    let state = common::setup().await;
    let user_id = owner(&state).await;
    let texture = asset(&state, user_id, MinecraftTextureModel::Default).await;
    wardrobe_item_repo::create(
        state.writer_db(),
        SystemClock.now(),
        &texture,
        Some("Original"),
    )
    .await
    .unwrap();

    let outcome = collect(state.writer_db(), &texture, Some("New")).await;
    match outcome {
        wardrobe_item_repo::CollectOutcome::Collected {
            entry,
            inserted: false,
        } => assert_eq!(entry.display_name.as_deref(), Some("Original")),
        other => panic!("expected the existing entry, got {other:?}"),
    }

    // A second asset with the same fingerprint resolves to the named entry.
    let duplicate = asset(&state, user_id, MinecraftTextureModel::Default).await;
    match collect(state.writer_db(), &duplicate, None).await {
        wardrobe_item_repo::CollectOutcome::Duplicate(entry) => {
            assert_eq!(entry.texture_id, texture.id);
            assert_eq!(entry.display_name.as_deref(), Some("Original"));
        }
        other => panic!("expected the duplicate's owner entry, got {other:?}"),
    }
    assert_eq!(entry_count(state.writer_db(), user_id).await, 1);

    // A strict insert for a duplicate fingerprint is a classified unique
    // violation, which publication retry loops key on.
    let error = wardrobe_item_repo::create(state.writer_db(), SystemClock.now(), &duplicate, None)
        .await
        .unwrap_err();
    assert_eq!(
        error.database_error_kind(),
        Some(aster_forge_db::DatabaseErrorKind::UniqueConstraint),
        "{error}"
    );
}

#[actix_web::test]
async fn model_change_onto_an_existing_fingerprint_is_rejected() {
    let state = common::setup().await;
    let user_id = owner(&state).await;
    let wide = asset(&state, user_id, MinecraftTextureModel::Default).await;
    let slim = asset(&state, user_id, MinecraftTextureModel::Slim).await;
    wardrobe_item_repo::create(state.writer_db(), SystemClock.now(), &wide, Some("Wide"))
        .await
        .unwrap();
    wardrobe_item_repo::create(state.writer_db(), SystemClock.now(), &slim, Some("Slim"))
        .await
        .unwrap();

    let error = texture::update_wardrobe_texture_metadata(
        &state,
        user_id,
        slim.id,
        None,
        Some(MinecraftTextureModel::Default),
        None,
    )
    .await
    .unwrap_err();
    assert!(
        matches!(
            error,
            AsterError::Public {
                code: AsterErrorCode::WardrobeTextureDuplicate,
                ..
            }
        ),
        "{error:?}"
    );
    // The rejected update rolled back: the asset keeps its model.
    let unchanged = minecraft_texture_repo::find_by_id(state.writer_db(), slim.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(unchanged.texture_model, MinecraftTextureModel::Slim);

    // Re-asserting the current model is not a collision.
    texture::update_wardrobe_texture_metadata(
        &state,
        user_id,
        slim.id,
        None,
        Some(MinecraftTextureModel::Slim),
        None,
    )
    .await
    .unwrap();
}

#[actix_web::test]
async fn model_change_moves_the_entry_fingerprint() {
    let state = common::setup().await;
    let user_id = owner(&state).await;
    let texture = asset(&state, user_id, MinecraftTextureModel::Default).await;
    wardrobe_item_repo::create(state.writer_db(), SystemClock.now(), &texture, None)
        .await
        .unwrap();
    texture::update_wardrobe_texture_metadata(
        &state,
        user_id,
        texture.id,
        None,
        Some(MinecraftTextureModel::Slim),
        None,
    )
    .await
    .unwrap();

    // The slim fingerprint is now taken by the moved entry ...
    let slim = asset(&state, user_id, MinecraftTextureModel::Slim).await;
    assert!(matches!(
        collect(state.writer_db(), &slim, None).await,
        wardrobe_item_repo::CollectOutcome::Duplicate(entry) if entry.texture_id == texture.id
    ));
    // ... and the default fingerprint it left is free again.
    let wide = asset(&state, user_id, MinecraftTextureModel::Default).await;
    assert!(matches!(
        collect(state.writer_db(), &wide, None).await,
        wardrobe_item_repo::CollectOutcome::Collected { inserted: true, .. }
    ));
}
