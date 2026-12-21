#![expect(
    clippy::indexing_slicing,
    reason = "Test-only code: assertions index freshly built fixture rows of known length; the two-row fixture indexes exactly the two ids it inserted."
)]

use super::*;
use crate::runtime::{AppState, test_support};
use crate::services::ops::task::test_support::tasks;
use aster_yggdrasil_model::types::yggdrasil::{
    MinecraftTextureLibraryRoundOrigin, MinecraftTextureLibraryRoundStatus,
};

async fn isolated_state() -> AppState {
    let root = std::env::temp_dir().join(format!(
        "asteryggdrasil-preview-multi-model-test-{}",
        uuid::Uuid::new_v4()
    ));
    std::fs::create_dir_all(&root).expect("multi-model test root should create");
    let mut config = crate::config::Config::default();
    config.texture_storage.local_root = root.join("storage").to_string_lossy().into_owned();
    config.server.temp_dir = root.join("tmp").to_string_lossy().into_owned();
    let database = test_support::connect_in_memory().await;
    test_support::setup_state_with_config(database, std::sync::Arc::new(config)).await
}

/// Seeds one hash with two texture rows of different skin models sharing the
/// same blob generation, plus an owner for the foreign keys.
async fn seed_two_model_rows(state: &AppState, hash: &str) -> (i64, i64) {
    let now = crate::runtime::clock::system_clock()
        .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
        .expect("the system clock should read");
    let owner = crate::runtime::test_support::create_account(
        state,
        "mmodel-owner",
        "multi-model-owner@example.test",
        aster_yggdrasil_model::types::user::UserRole::User,
    )
    .await;
    let blob = crate::db::repository::texture_blob_repo::create(
        state.writer_db(),
        crate::db::repository::texture_blob_repo::CreateTextureBlob {
            hash,
            storage_key: "textures/unused.png",
            mime_type: "image/png",
            file_size: 4,
        },
        now,
    )
    .await
    .expect("fixture blob should insert");
    let mut texture_ids = Vec::new();
    for model in [MinecraftTextureModel::Default, MinecraftTextureModel::Slim] {
        let texture =
            aster_forge_db::transaction::with_transaction(state.writer_db(), async |txn| {
                crate::db::repository::minecraft_texture_repo::create(
                    txn,
                    crate::db::repository::minecraft_texture_repo::CreateMinecraftTexture {
                        blob_id: blob.id,
                        user_id: owner.id(),
                        texture_type: MinecraftTextureType::Skin,
                        width: 64,
                        height: 64,
                        texture_model: model,
                    },
                    now,
                )
                .await
            })
            .await
            .expect("fixture texture row should insert");
        texture_ids.push(texture.id);
    }
    (texture_ids[0], texture_ids[1])
}

async fn seed_published_round(state: &AppState, texture_id: i64) {
    let now = crate::runtime::clock::system_clock()
        .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
        .expect("the system clock should read");
    crate::db::repository::texture_library_round_repo::create_round(
        state.writer_db(),
        texture_id,
        MinecraftTextureLibraryRoundOrigin::UserSubmission,
        MinecraftTextureLibraryRoundStatus::Published,
        now,
        Some(now),
    )
    .await
    .expect("fixture published round should insert");
}

fn canonical_file_name(state: &AppState, model: MinecraftTextureModel) -> String {
    let policy = state.runtime_config().texture_preview();
    preview_file_name(&policy.spec, model)
}

/// One hash holds two rows — the same image bound by two players under
/// different models — with only the first row's round granting the hash.
/// Both models' canonical preview file names must resolve: the model comes
/// from the request's file name, never from an arbitrary row (m6).
#[tokio::test]
async fn both_models_resolve_on_a_shared_hash_granted_by_one_row() {
    let state = isolated_state().await;
    let hash = "aa2e111111111111111111111111111111111111111111111111111111111111";
    let (first_row, _second_row) = seed_two_model_rows(&state, hash).await;
    seed_published_round(&state, first_row).await;

    for model in [MinecraftTextureModel::Default, MinecraftTextureModel::Slim] {
        let lookup = texture_preview_by_hash(&state, hash, &canonical_file_name(&state, model))
            .await
            .expect("a granted hash must resolve every declared model");
        assert!(
            matches!(lookup, TexturePreviewLookup::Accepted),
            "model {model:?} must be servable on the shared hash, got {lookup:?}"
        );
    }
    assert!(
        tasks(&state).await.len() == 2,
        "each declared model enqueues its own variant"
    );
}

/// A forged or stale file name never resolves even on a granted hash.
#[tokio::test]
async fn a_granted_hash_still_rejects_names_outside_the_current_spec() {
    let state = isolated_state().await;
    let hash = "aa2f111111111111111111111111111111111111111111111111111111111111";
    let (first_row, _second_row) = seed_two_model_rows(&state, hash).await;
    seed_published_round(&state, first_row).await;

    let lookup = texture_preview_by_hash(&state, hash, "stale-fingerprint.png").await;
    assert!(
        lookup.is_err(),
        "a granted hash must not serve names outside the current render spec"
    );
}

/// Skin-ness is a property of the hash's rows, not of the requested model: a
/// hash holding only cape rows refuses every preview model (m6 red line).
#[tokio::test]
async fn a_cape_only_hash_refuses_every_preview_model() {
    let state = isolated_state().await;
    let now = crate::runtime::clock::system_clock()
        .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
        .expect("the system clock should read");
    let owner = crate::runtime::test_support::create_account(
        &state,
        "cape-owner",
        "cape-only-owner@example.test",
        aster_yggdrasil_model::types::user::UserRole::User,
    )
    .await;
    let hash = "aa3a111111111111111111111111111111111111111111111111111111111111";
    let blob = crate::db::repository::texture_blob_repo::create(
        state.writer_db(),
        crate::db::repository::texture_blob_repo::CreateTextureBlob {
            hash,
            storage_key: "textures/unused-cape.png",
            mime_type: "image/png",
            file_size: 4,
        },
        now,
    )
    .await
    .expect("fixture cape blob should insert");
    let cape = aster_forge_db::transaction::with_transaction(state.writer_db(), async |txn| {
        crate::db::repository::minecraft_texture_repo::create(
            txn,
            crate::db::repository::minecraft_texture_repo::CreateMinecraftTexture {
                blob_id: blob.id,
                user_id: owner.id(),
                texture_type: MinecraftTextureType::Cape,
                width: 64,
                height: 32,
                texture_model: MinecraftTextureModel::Default,
            },
            now,
        )
        .await
    })
    .await
    .expect("fixture cape row should insert");
    seed_published_round(&state, cape.id).await;

    for model in [MinecraftTextureModel::Default, MinecraftTextureModel::Slim] {
        let lookup =
            texture_preview_by_hash(&state, hash, &canonical_file_name(&state, model)).await;
        assert!(
            lookup.is_err(),
            "a cape-only hash must refuse model {model:?}"
        );
    }
    assert!(
        tasks(&state).await.is_empty(),
        "rejected models must not enqueue"
    );
}

/// Without a granted row, every model stays 404 (the serving judgment is
/// unchanged); an embedded default skin keeps pinning its own model.
#[tokio::test]
async fn default_skins_keep_pinning_their_own_model() {
    let state = isolated_state().await;
    // Steve is the embedded classic skin: its slim file name must not resolve.
    let slim_name = canonical_file_name(&state, MinecraftTextureModel::Slim);
    let lookup = texture_preview_by_hash(&state, default_skin::STEVE_HASH, &slim_name).await;
    assert!(
        lookup.is_err(),
        "an embedded skin must not serve another model's file name"
    );

    let unknown = "aa4b111111111111111111111111111111111111111111111111111111111111";
    for model in [MinecraftTextureModel::Default, MinecraftTextureModel::Slim] {
        let lookup =
            texture_preview_by_hash(&state, unknown, &canonical_file_name(&state, model)).await;
        assert!(lookup.is_err(), "an unknown hash must refuse every model");
    }
}
