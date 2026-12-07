//! Blob publication, reference accounting and stale-worker boundaries.

use super::tests::{png, test_state};
use crate::db::repository::{minecraft_texture_repo, texture_blob_repo, user_repo};
use crate::services::texture::*;
use aster_forge_db::ExecuteSql;
use aster_forge_utils::time::{Clock, SystemClock};
use aster_yggdrasil_model::entities::texture_blob;
use aster_yggdrasil_model::types::{
    user::UserRole,
    yggdrasil::{
        MinecraftTextureBlobState, MinecraftTextureModel, MinecraftTextureType,
        MinecraftTextureVisibility,
    },
};
use sea_orm::{ActiveModelTrait, ColumnTrait, EntityTrait, QueryFilter, Set};

async fn state_and_owner() -> (crate::runtime::AppState, i64, std::path::PathBuf) {
    let root = std::env::temp_dir().join(format!("ygg-blob-lifecycle-{}", uuid::Uuid::new_v4()));
    let state = test_state(root.to_string_lossy().into_owned()).await;
    let user = user_repo::create(
        state.writer_db(),
        SystemClock.now(),
        "blob-owner",
        "blob-owner@example.test",
        "hash",
        UserRole::User,
    )
    .await
    .unwrap();
    (state, user.id, root)
}

async fn upload(
    state: &crate::runtime::AppState,
    owner: i64,
    root: &std::path::Path,
    model: MinecraftTextureModel,
    name: Option<&str>,
) -> StoredWardrobeTexture {
    let source = root.join(format!("{}.source.png", uuid::Uuid::new_v4()));
    tokio::fs::create_dir_all(root).await.unwrap();
    tokio::fs::write(&source, png(64, 64)).await.unwrap();
    store_wardrobe_texture(
        state,
        owner,
        MinecraftTextureType::Skin,
        model,
        MinecraftTextureVisibility::Private,
        name,
        source,
    )
    .await
    .unwrap()
}

#[tokio::test]
async fn concurrent_duplicate_uploads_reuse_asset_and_apply_name() {
    let (state, owner, root) = state_and_owner().await;
    let (first, second) = tokio::join!(
        upload(&state, owner, &root, MinecraftTextureModel::Default, None),
        upload(
            &state,
            owner,
            &root,
            MinecraftTextureModel::Default,
            Some("Race name")
        ),
    );
    assert_eq!(first.texture.id, second.texture.id);
    assert_eq!(first.texture.blob_id, second.texture.blob_id);
    let blobs = texture_blob_repo::list_all(state.writer_db())
        .await
        .unwrap();
    assert_eq!(blobs.len(), 1);
    assert_eq!(blobs[0].ref_count, 1);
    let item = crate::db::repository::wardrobe_item_repo::find_by_texture(
        state.writer_db(),
        first.texture.id,
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(item.display_name.as_deref(), Some("Race name"));
    tokio::fs::remove_dir_all(root).await.unwrap();
}

#[tokio::test]
async fn shared_blob_survives_until_last_asset_is_deleted() {
    let (state, owner, root) = state_and_owner().await;
    let first = upload(&state, owner, &root, MinecraftTextureModel::Default, None).await;
    let second = upload(&state, owner, &root, MinecraftTextureModel::Slim, None).await;
    assert_ne!(first.texture.id, second.texture.id);
    assert_eq!(first.texture.blob_id, second.texture.blob_id);
    assert_eq!(
        texture_blob_repo::find_by_id(state.writer_db(), first.texture.blob_id)
            .await
            .unwrap()
            .unwrap()
            .ref_count,
        2
    );
    delete_wardrobe_texture(&state, owner, first.texture.id)
        .await
        .unwrap();
    assert!(root.join(&second.texture.storage_key).exists());
    assert_eq!(
        texture_blob_repo::find_by_id(state.writer_db(), second.texture.blob_id)
            .await
            .unwrap()
            .unwrap()
            .ref_count,
        1
    );
    delete_wardrobe_texture(&state, owner, second.texture.id)
        .await
        .unwrap();
    assert!(!root.join(&second.texture.storage_key).exists());
    assert!(
        texture_blob_repo::find_by_id(state.writer_db(), second.texture.blob_id)
            .await
            .unwrap()
            .is_none()
    );
    tokio::fs::remove_dir_all(root).await.unwrap();
}

#[tokio::test]
async fn delayed_cleanup_cannot_delete_reuploaded_generation() {
    let (state, owner, root) = state_and_owner().await;
    let first = upload(&state, owner, &root, MinecraftTextureModel::Default, None).await;
    // Last-reference release followed by a paused worker after claim.
    crate::db::repository::wardrobe_item_repo::delete_for_texture(
        state.writer_db(),
        first.texture.id,
    )
    .await
    .unwrap();
    aster_yggdrasil_model::entities::minecraft_texture::Entity::delete_by_id(first.texture.id)
        .exec(state.writer_db())
        .await
        .unwrap();
    assert!(
        texture_blob_repo::decrement_ref_count(
            state.writer_db(),
            SystemClock.now(),
            first.texture.blob_id
        )
        .await
        .unwrap()
    );
    assert!(
        texture_blob_repo::claim_cleanup(
            state.writer_db(),
            SystemClock.now(),
            first.texture.blob_id
        )
        .await
        .unwrap()
    );
    assert!(
        !texture_blob_repo::increment_ref_count(
            state.writer_db(),
            SystemClock.now(),
            first.texture.blob_id
        )
        .await
        .unwrap()
    );
    let second = upload(&state, owner, &root, MinecraftTextureModel::Default, None).await;
    assert_ne!(first.texture.storage_key, second.texture.storage_key);
    super::maintenance::cleanup_texture_blob_if_unreferenced(
        &state,
        first.texture.blob_id,
        "delayed test worker",
    )
    .await;
    assert!(root.join(&second.texture.storage_key).exists());
    assert!(
        minecraft_texture_repo::find_by_id(state.writer_db(), second.texture.id)
            .await
            .unwrap()
            .is_some()
    );
    // The delayed worker still finished its own claimed generation.
    assert!(!root.join(&first.texture.storage_key).exists());
    assert!(
        texture_blob_repo::find_by_id(state.writer_db(), first.texture.blob_id)
            .await
            .unwrap()
            .is_none()
    );
    tokio::fs::remove_dir_all(root).await.unwrap();
}

#[tokio::test]
async fn reference_count_rejects_underflow_overflow_and_clears_pending_on_revival() {
    let (state, _, root) = state_and_owner().await;
    let blob = texture_blob_repo::create(
        state.writer_db(),
        SystemClock.now(),
        texture_blob_repo::CreateTextureBlob {
            hash: "test-count",
            storage_key: "test-count.png",
            mime_type: "image/png",
            file_size: 1,
        },
    )
    .await
    .unwrap();
    assert!(
        !texture_blob_repo::decrement_ref_count(state.writer_db(), SystemClock.now(), blob.id)
            .await
            .unwrap()
    );
    assert!(
        texture_blob_repo::increment_ref_count(state.writer_db(), SystemClock.now(), blob.id)
            .await
            .unwrap()
    );
    let active = texture_blob_repo::find_by_id(state.writer_db(), blob.id)
        .await
        .unwrap()
        .unwrap();
    assert!(active.cleanup_pending_since.is_none());
    assert!(
        texture_blob_repo::decrement_ref_count(state.writer_db(), SystemClock.now(), blob.id)
            .await
            .unwrap()
    );
    assert!(
        texture_blob_repo::find_by_id(state.writer_db(), blob.id)
            .await
            .unwrap()
            .unwrap()
            .cleanup_pending_since
            .is_some()
    );
    let mut active: texture_blob::ActiveModel = active.into();
    active.ref_count = Set(i32::MAX);
    active.update(state.writer_db()).await.unwrap();
    assert!(
        !texture_blob_repo::increment_ref_count(state.writer_db(), SystemClock.now(), blob.id)
            .await
            .unwrap()
    );
    assert!(
        !texture_blob_repo::claim_cleanup(state.writer_db(), SystemClock.now(), blob.id)
            .await
            .unwrap()
    );
    let _ = tokio::fs::remove_dir_all(root).await;
}

#[tokio::test]
async fn sweeper_preserves_live_upload_and_reclaims_abandoned_reservation() {
    let (state, _, root) = state_and_owner().await;
    let hash = "a".repeat(64);
    let key = crate::services::texture::shared::object_storage_key(&hash);
    let blob = texture_blob_repo::reserve_upload(
        state.writer_db(),
        SystemClock.now(),
        texture_blob_repo::CreateTextureBlob {
            hash: &hash,
            storage_key: &key,
            mime_type: "image/png",
            file_size: 1,
        },
    )
    .await
    .unwrap();
    tokio::fs::create_dir_all(root.join(&key).parent().unwrap())
        .await
        .unwrap();
    tokio::fs::write(root.join(&key), [1]).await.unwrap();
    cleanup_orphan_texture_blobs(&state).await.unwrap();
    assert!(root.join(&key).exists());
    texture_blob::Entity::update_many()
        .col_expr(
            texture_blob::Column::UpdatedAt,
            sea_orm::sea_query::Expr::value(SystemClock.now() - chrono::Duration::hours(2)),
        )
        .filter(texture_blob::Column::Id.eq(blob.id))
        .exec(state.writer_db())
        .await
        .unwrap();
    cleanup_orphan_texture_blobs(&state).await.unwrap();
    assert!(!root.join(&key).exists());
    assert!(
        texture_blob_repo::find_by_id(state.writer_db(), blob.id)
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        !texture_blob_repo::activate_upload(state.writer_db(), SystemClock.now(), blob.id, &hash)
            .await
            .unwrap()
    );
    assert_eq!(MinecraftTextureBlobState::Uploading.as_str(), "uploading");
    tokio::fs::remove_dir_all(root).await.unwrap();
}

#[tokio::test]
async fn invalid_name_fails_before_reading_the_upload_file() {
    let (state, owner, root) = state_and_owner().await;
    let error = store_wardrobe_texture(
        &state,
        owner,
        MinecraftTextureType::Skin,
        MinecraftTextureModel::Default,
        MinecraftTextureVisibility::Private,
        Some(&"猫".repeat(97)),
        root.join("does-not-exist"),
    )
    .await
    .unwrap_err();
    assert_eq!(error.kind(), TextureErrorKind::InvalidDisplayName);
    assert_eq!(
        error.status_code(),
        actix_web::http::StatusCode::BAD_REQUEST
    );
    assert!(
        texture_blob_repo::list_all(state.writer_db())
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn old_report_and_stale_review_cannot_mutate_a_new_round() {
    use aster_yggdrasil_model::types::yggdrasil::{
        MinecraftTextureLibraryStatus, MinecraftTextureReportReason,
    };
    let (state, owner, root) = state_and_owner().await;
    let reporter = user_repo::create(
        state.writer_db(),
        SystemClock.now(),
        "reporter",
        "reporter@example.test",
        "hash",
        UserRole::User,
    )
    .await
    .unwrap();
    let stored = upload(&state, owner, &root, MinecraftTextureModel::Default, None).await;
    update_wardrobe_texture_metadata(
        &state,
        owner,
        stored.texture.id,
        None,
        None,
        Some(MinecraftTextureVisibility::Public),
    )
    .await
    .unwrap();
    let first = submit_texture_library_review(&state, owner, stored.texture.id)
        .await
        .unwrap();
    let first_round = first.library_round_id.unwrap();
    approve_texture_library_texture(&state, owner, first_round, None, None)
        .await
        .unwrap();
    let report = create_texture_library_report(
        &state,
        reporter.id,
        stored.texture.id,
        MinecraftTextureReportReason::Other,
        None,
    )
    .await
    .unwrap();
    assert_eq!(report.round_id, Some(first_round));
    withdraw_texture_library_submission(&state, owner, stored.texture.id)
        .await
        .unwrap();
    let second = submit_texture_library_review(&state, owner, stored.texture.id)
        .await
        .unwrap();
    let second_round = second.library_round_id.unwrap();
    assert_ne!(first_round, second_round);
    assert!(
        approve_texture_library_texture(&state, owner, first_round, None, None)
            .await
            .is_err()
    );
    approve_texture_library_texture(&state, owner, second_round, None, None)
        .await
        .unwrap();
    accept_texture_library_report(&state, owner, report.id, Some("old publication".into()))
        .await
        .unwrap();
    let current = get_admin_texture_library_texture(&state, stored.texture.id)
        .await
        .unwrap();
    assert_eq!(current.library_round_id, Some(second_round));
    assert_eq!(
        current.library_status,
        MinecraftTextureLibraryStatus::Published
    );
    tokio::fs::remove_dir_all(root).await.unwrap();
}

#[tokio::test]
async fn unpublishing_a_round_decides_only_its_own_reports() {
    use aster_yggdrasil_model::types::yggdrasil::{
        MinecraftTextureReportReason, MinecraftTextureReportStatus,
    };
    let (state, owner, root) = state_and_owner().await;
    let first_reporter = user_repo::create(
        state.writer_db(),
        SystemClock.now(),
        "first-reporter",
        "first-reporter@example.test",
        "hash",
        UserRole::User,
    )
    .await
    .unwrap();
    let second_reporter = user_repo::create(
        state.writer_db(),
        SystemClock.now(),
        "second-reporter",
        "second-reporter@example.test",
        "hash",
        UserRole::User,
    )
    .await
    .unwrap();
    let stored = upload(&state, owner, &root, MinecraftTextureModel::Default, None).await;
    update_wardrobe_texture_metadata(
        &state,
        owner,
        stored.texture.id,
        None,
        None,
        Some(MinecraftTextureVisibility::Public),
    )
    .await
    .unwrap();
    let first_round = submit_texture_library_review(&state, owner, stored.texture.id)
        .await
        .unwrap()
        .library_round_id
        .unwrap();
    approve_texture_library_texture(&state, owner, first_round, None, None)
        .await
        .unwrap();
    let old_report = create_texture_library_report(
        &state,
        first_reporter.id,
        stored.texture.id,
        MinecraftTextureReportReason::Other,
        None,
    )
    .await
    .unwrap();
    withdraw_texture_library_submission(&state, owner, stored.texture.id)
        .await
        .unwrap();
    let second_round = submit_texture_library_review(&state, owner, stored.texture.id)
        .await
        .unwrap()
        .library_round_id
        .unwrap();
    approve_texture_library_texture(&state, owner, second_round, None, None)
        .await
        .unwrap();
    let current_report = create_texture_library_report(
        &state,
        second_reporter.id,
        stored.texture.id,
        MinecraftTextureReportReason::Other,
        None,
    )
    .await
    .unwrap();
    assert_eq!(current_report.round_id, Some(second_round));

    unpublish_texture_library_texture(&state, owner, second_round, Some("takedown".into()))
        .await
        .unwrap();

    let current = get_admin_texture_library_report(&state, current_report.id)
        .await
        .unwrap();
    assert_eq!(current.status, MinecraftTextureReportStatus::Accepted);
    let old = get_admin_texture_library_report(&state, old_report.id)
        .await
        .unwrap();
    assert_eq!(old.status, MinecraftTextureReportStatus::Pending);
    tokio::fs::remove_dir_all(root).await.unwrap();
}

async fn publish_public_texture(
    state: &crate::runtime::AppState,
    owner: i64,
    root: &std::path::Path,
) -> (StoredWardrobeTexture, i64) {
    let stored = upload(state, owner, root, MinecraftTextureModel::Default, None).await;
    update_wardrobe_texture_metadata(
        state,
        owner,
        stored.texture.id,
        None,
        None,
        Some(MinecraftTextureVisibility::Public),
    )
    .await
    .unwrap();
    let round = submit_texture_library_review(state, owner, stored.texture.id)
        .await
        .unwrap()
        .library_round_id
        .unwrap();
    approve_texture_library_texture(state, owner, round, None, None)
        .await
        .unwrap();
    (stored, round)
}

#[tokio::test]
async fn public_projection_drops_an_entry_withdrawn_after_selection() {
    use crate::db::repository::minecraft_texture_repo::WardrobeTextureListFilter;
    let (state, owner, root) = state_and_owner().await;
    let (stored, _) = publish_public_texture(&state, owner, &root).await;
    // The selection saw the published round.
    let selected = minecraft_texture_repo::list_public_wardrobe_cursor(
        state.reader_db(),
        10,
        None,
        WardrobeTextureListFilter::default(),
    )
    .await
    .unwrap()
    .items;
    assert_eq!(selected.len(), 1);

    // The round is withdrawn before the projection reads it.
    withdraw_texture_library_submission(&state, owner, stored.texture.id)
        .await
        .unwrap();

    let projected =
        public_texture_library_metadata_for_published(&state, state.reader_db(), &selected)
            .await
            .unwrap();
    assert!(
        projected.is_empty(),
        "withdrawn entry must not be projected"
    );
    let error = get_public_texture_library_texture(&state, stored.texture.id)
        .await
        .unwrap_err();
    assert!(error.message().contains("public texture"));
    tokio::fs::remove_dir_all(root).await.unwrap();
}

#[tokio::test]
async fn public_projection_never_renders_a_newer_unpublished_round() {
    use crate::db::repository::minecraft_texture_repo::WardrobeTextureListFilter;
    let (state, owner, root) = state_and_owner().await;
    let (stored, _) = publish_public_texture(&state, owner, &root).await;
    let selected = minecraft_texture_repo::list_public_wardrobe_cursor(
        state.reader_db(),
        10,
        None,
        WardrobeTextureListFilter::default(),
    )
    .await
    .unwrap()
    .items;
    assert_eq!(selected.len(), 1);

    // Round A is withdrawn and a newer round B is rejected with a note
    // before the projection runs.
    withdraw_texture_library_submission(&state, owner, stored.texture.id)
        .await
        .unwrap();
    let round_b = submit_texture_library_review(&state, owner, stored.texture.id)
        .await
        .unwrap()
        .library_round_id
        .unwrap();
    reject_texture_library_texture(
        &state,
        owner,
        round_b,
        Some("internal reviewer note".into()),
    )
    .await
    .unwrap();

    let projected =
        public_texture_library_metadata_for_published(&state, state.reader_db(), &selected)
            .await
            .unwrap();
    assert!(projected.is_empty());
    let listing =
        list_public_texture_library_cursor(&state, 10, None, WardrobeTextureListFilter::default())
            .await
            .unwrap();
    assert!(listing.items.is_empty());
    assert!(
        get_public_texture_library_texture(&state, stored.texture.id)
            .await
            .is_err()
    );
    tokio::fs::remove_dir_all(root).await.unwrap();
}

#[tokio::test]
async fn public_catalog_renders_the_published_round_it_selected() {
    use crate::db::repository::minecraft_texture_repo::WardrobeTextureListFilter;
    use aster_yggdrasil_model::types::yggdrasil::MinecraftTextureLibraryStatus;
    let (state, owner, root) = state_and_owner().await;
    let (stored, round) = publish_public_texture(&state, owner, &root).await;

    let listing =
        list_public_texture_library_cursor(&state, 10, None, WardrobeTextureListFilter::default())
            .await
            .unwrap();
    assert_eq!(listing.items.len(), 1);
    assert_eq!(listing.items[0].library_round_id, Some(round));
    assert_eq!(
        listing.items[0].library_status,
        MinecraftTextureLibraryStatus::Published
    );
    let detail = get_public_texture_library_texture(&state, stored.texture.id)
        .await
        .unwrap();
    assert_eq!(detail.library_round_id, Some(round));
    tokio::fs::remove_dir_all(root).await.unwrap();
}

#[tokio::test]
async fn binding_rejects_an_owned_asset_outside_the_wardrobe() {
    use crate::db::repository::{minecraft_profile_repo, wardrobe_item_repo};
    let (state, owner, root) = state_and_owner().await;
    let stored = upload(&state, owner, &root, MinecraftTextureModel::Default, None).await;
    let profile = minecraft_profile_repo::create(
        state.writer_db(),
        SystemClock.now(),
        owner,
        "44444444444444444444444444444444",
        "Binder",
        MinecraftTextureModel::Default,
        "skin,cape",
    )
    .await
    .unwrap();
    // The asset stays owned but leaves the wardrobe (a retained history row).
    wardrobe_item_repo::delete_for_texture(state.writer_db(), stored.texture.id)
        .await
        .unwrap();

    let error = bind_wardrobe_texture_to_profile(
        &state,
        owner,
        &profile,
        stored.texture.id,
        MinecraftTextureType::Skin,
    )
    .await
    .unwrap_err();
    assert_eq!(error.kind(), TextureErrorKind::NotFound);
    assert!(
        crate::db::repository::minecraft_profile_texture_repo::find_by_profile_and_type(
            state.writer_db(),
            profile.id,
            MinecraftTextureType::Skin
        )
        .await
        .unwrap()
        .is_none()
    );
    tokio::fs::remove_dir_all(root).await.unwrap();
}

#[tokio::test]
async fn hash_deletion_failure_rolls_back_bindings_and_reference_counts() {
    use crate::db::repository::{
        minecraft_profile_repo, minecraft_profile_texture_repo, texture_library_round_repo,
    };
    use aster_yggdrasil_model::types::yggdrasil::{
        MinecraftTextureLibraryRoundOrigin, MinecraftTextureLibraryRoundStatus,
    };
    let (state, owner, root) = state_and_owner().await;
    let stored = upload(&state, owner, &root, MinecraftTextureModel::Default, None).await;
    let profile = minecraft_profile_repo::create(
        state.writer_db(),
        SystemClock.now(),
        owner,
        "22222222222222222222222222222222",
        "Rollback",
        MinecraftTextureModel::Default,
        "skin,cape",
    )
    .await
    .unwrap();
    minecraft_profile_texture_repo::upsert_for_profile(
        state.writer_db(),
        SystemClock.now(),
        minecraft_profile_texture_repo::UpsertMinecraftProfileTexture {
            profile_id: profile.id,
            texture_id: stored.texture.id,
            texture_type: MinecraftTextureType::Skin,
        },
    )
    .await
    .unwrap();
    texture_library_round_repo::create_round(
        state.writer_db(),
        stored.texture.id,
        MinecraftTextureLibraryRoundOrigin::UserSubmission,
        MinecraftTextureLibraryRoundStatus::Published,
        SystemClock.now(),
        Some(SystemClock.now()),
    )
    .await
    .unwrap();
    // Fail on the asset row itself: the wardrobe membership and the library
    // round were already deleted in the same transaction by then.
    state.writer_db().execute_sql("CREATE TRIGGER fail_asset_delete BEFORE DELETE ON minecraft_textures BEGIN SELECT RAISE(ABORT, 'injected asset delete failure'); END").await.unwrap();
    assert!(
        delete_textures_by_hash(&state, &stored.texture.hash)
            .await
            .is_err()
    );
    assert_eq!(
        minecraft_profile_texture_repo::list_by_profile(state.writer_db(), profile.id)
            .await
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        texture_blob_repo::find_by_id(state.writer_db(), stored.texture.blob_id)
            .await
            .unwrap()
            .unwrap()
            .ref_count,
        1
    );
    assert!(
        crate::db::repository::wardrobe_item_repo::exists_for_texture(
            state.writer_db(),
            stored.texture.id
        )
        .await
        .unwrap()
    );
    assert!(
        texture_library_round_repo::find_latest_by_texture(state.writer_db(), stored.texture.id)
            .await
            .unwrap()
            .is_some()
    );
    assert!(root.join(&stored.texture.storage_key).exists());
    state
        .writer_db()
        .execute_sql("DROP TRIGGER fail_asset_delete")
        .await
        .unwrap();
    let deleted = delete_textures_by_hash(&state, &stored.texture.hash)
        .await
        .unwrap();
    assert_eq!(deleted.len(), 1);
    assert_eq!(deleted[0].profile.id, profile.id);
    assert!(!root.join(&stored.texture.storage_key).exists());
    tokio::fs::remove_dir_all(root).await.unwrap();
}

#[tokio::test]
async fn failed_asset_insert_rolls_back_blob_reference_acquisition() {
    let (state, owner, root) = state_and_owner().await;
    let stored = upload(&state, owner, &root, MinecraftTextureModel::Default, None).await;
    let outcome = aster_forge_db::transaction::with_transaction(state.writer_db(), async |txn| {
        minecraft_texture_repo::create(
            txn,
            SystemClock.now(),
            minecraft_texture_repo::CreateMinecraftTexture {
                user_id: owner + 1,
                blob_id: stored.texture.blob_id,
                texture_type: MinecraftTextureType::Skin,
                texture_model: MinecraftTextureModel::Default,
                width: 64,
                height: 64,
                visibility: MinecraftTextureVisibility::Private,
            },
        )
        .await
    })
    .await;
    assert!(outcome.is_err());
    assert_eq!(
        texture_blob_repo::find_by_id(state.writer_db(), stored.texture.blob_id)
            .await
            .unwrap()
            .unwrap()
            .ref_count,
        1
    );
    tokio::fs::remove_dir_all(root).await.unwrap();
}

/// How the transaction in [`delete_recording_orphan_cleanup`] ends.
#[derive(Clone, Copy)]
enum TransactionEnding {
    CallbackError,
    UnknownCommitOutcome,
    Commit,
}

/// Deletes `texture_id` through the gateway and records the release of an
/// independent unreferenced blob, so whether blob cleanup ran is observable
/// regardless of what the deletion itself left behind.
async fn delete_recording_orphan_cleanup(
    state: &crate::runtime::AppState,
    texture_id: i64,
    orphan_blob_id: i64,
    ending: TransactionEnding,
) -> crate::errors::Result<()> {
    aster_forge_db::transaction::with_effects(
        state.writer_db(),
        crate::services::commit_effects::CommitEffects::new(state),
        async |txn, effects| {
            super::deletion::delete_asset_on(
                txn,
                SystemClock.now(),
                effects,
                texture_id,
                super::deletion::AssetDeletionGuard::AdminWardrobe,
                "commit outcome test",
            )
            .await?
            .expect("the wardrobe asset should be deletable");
            effects.cleanup_blob_after_commit(orphan_blob_id, "commit outcome test orphan");
            match ending {
                TransactionEnding::CallbackError => Err(
                    crate::errors::AsterError::validation_error("abort teardown"),
                ),
                TransactionEnding::UnknownCommitOutcome => {
                    aster_forge_db::transaction::test_support::fail_commit(txn).await?;
                    Ok(())
                }
                TransactionEnding::Commit => Ok(()),
            }
        },
    )
    .await
}

#[tokio::test]
async fn unknown_commit_outcome_runs_invalidations_and_skips_blob_cleanup() {
    let (state, owner, root) = state_and_owner().await;
    let asset = upload(&state, owner, &root, MinecraftTextureModel::Default, None).await;
    let orphan = texture_blob_repo::create(
        state.writer_db(),
        SystemClock.now(),
        texture_blob_repo::CreateTextureBlob {
            hash: "commit-outcome-orphan",
            storage_key: "commit-outcome-orphan.png",
            mime_type: "image/png",
            file_size: 1,
        },
    )
    .await
    .unwrap();
    tokio::fs::write(root.join(&orphan.storage_key), b"x")
        .await
        .unwrap();
    let lookup = TextureBlob {
        storage_key: asset.texture.storage_key.clone(),
    };
    let hash = asset.texture.hash.as_str();
    let orphan_object_exists = || root.join(&orphan.storage_key).exists();
    let orphan_row_exists = async || {
        texture_blob_repo::find_by_id(state.writer_db(), orphan.id)
            .await
            .unwrap()
            .is_some()
    };

    // A known rollback changed nothing: no invalidation, no cleanup.
    crate::services::texture::cache::lookup::set_texture_blob_lookup(&state, hash, &lookup).await;
    let error = delete_recording_orphan_cleanup(
        &state,
        asset.texture.id,
        orphan.id,
        TransactionEnding::CallbackError,
    )
    .await
    .unwrap_err();
    assert!(!error.database_commit_outcome_is_unknown());
    assert!(
        crate::services::texture::cache::lookup::get_texture_blob_lookup(&state, hash)
            .await
            .is_some()
    );
    assert!(orphan_object_exists());
    assert!(orphan_row_exists().await);

    // The server may have committed: caches are invalidated, but the blob is
    // left to the persistent sweep.
    let error = delete_recording_orphan_cleanup(
        &state,
        asset.texture.id,
        orphan.id,
        TransactionEnding::UnknownCommitOutcome,
    )
    .await
    .unwrap_err();
    assert!(error.database_commit_outcome_is_unknown(), "{error}");
    assert!(
        crate::services::texture::cache::lookup::get_texture_blob_lookup(&state, hash)
            .await
            .is_none()
    );
    assert!(orphan_object_exists());
    assert!(orphan_row_exists().await);

    // Control: a confirmed commit runs the recorded cleanup.
    let second = upload(&state, owner, &root, MinecraftTextureModel::Slim, None).await;
    crate::services::texture::cache::lookup::set_texture_blob_lookup(&state, hash, &lookup).await;
    delete_recording_orphan_cleanup(
        &state,
        second.texture.id,
        orphan.id,
        TransactionEnding::Commit,
    )
    .await
    .unwrap();
    assert!(
        crate::services::texture::cache::lookup::get_texture_blob_lookup(&state, hash)
            .await
            .is_none()
    );
    assert!(!orphan_object_exists());
    assert!(!orphan_row_exists().await);
    tokio::fs::remove_dir_all(root).await.unwrap();
}

#[tokio::test]
async fn blob_lookup_hit_is_validated_against_the_database() {
    let (state, owner, root) = state_and_owner().await;
    let stored = upload(&state, owner, &root, MinecraftTextureModel::Default, None).await;
    let hash = stored.texture.hash.clone();
    let real_key = stored.texture.storage_key.clone();
    let cached = async || {
        crate::services::texture::cache::lookup::get_texture_blob_lookup(&state, &hash)
            .await
            .map(|blob| blob.storage_key)
    };

    // Miss fills the cache with the database answer.
    let resolved = texture_blob_by_hash(&state, &hash).await.unwrap().unwrap();
    assert_eq!(resolved.storage_key, real_key);
    assert_eq!(cached().await.as_deref(), Some(real_key.as_str()));

    // A consistent hit is served and kept.
    let resolved = texture_blob_by_hash(&state, &hash).await.unwrap().unwrap();
    assert_eq!(resolved.storage_key, real_key);
    assert_eq!(cached().await.as_deref(), Some(real_key.as_str()));

    // An entry pointing at a generation the hash no longer resolves to (a
    // missed invalidation, or a fill that raced a re-upload) is detected on
    // hit, dropped, and refreshed from the database.
    crate::services::texture::cache::lookup::set_texture_blob_lookup(
        &state,
        &hash,
        &TextureBlob {
            storage_key: "retired/generation.png".to_string(),
        },
    )
    .await;
    let resolved = texture_blob_by_hash(&state, &hash).await.unwrap().unwrap();
    assert_eq!(resolved.storage_key, real_key);
    assert_eq!(cached().await.as_deref(), Some(real_key.as_str()));
    tokio::fs::remove_dir_all(root).await.unwrap();
}

#[tokio::test]
async fn blob_lookup_hit_for_a_deleted_asset_misses_without_invalidation() {
    let (state, owner, root) = state_and_owner().await;
    let stored = upload(&state, owner, &root, MinecraftTextureModel::Default, None).await;
    let hash = stored.texture.hash.clone();
    assert!(texture_blob_by_hash(&state, &hash).await.unwrap().is_some());

    // Remove the asset behind the cache's back: no commit effects run, so the
    // lookup entry survives exactly like an invalidation lost to a crash
    // between commit and eviction (or published on another node).
    // The row is dropped directly (as in the half-finished-deletion fixture
    // above), bypassing the gateway on purpose.
    crate::db::repository::wardrobe_item_repo::delete_for_texture(
        state.writer_db(),
        stored.texture.id,
    )
    .await
    .unwrap();
    aster_yggdrasil_model::entities::minecraft_texture::Entity::delete_by_id(stored.texture.id)
        .exec(state.writer_db())
        .await
        .unwrap();
    assert!(
        crate::services::texture::cache::lookup::get_texture_blob_lookup(&state, &hash)
            .await
            .is_some(),
        "fixture must leave the lookup entry behind"
    );

    assert!(
        texture_blob_by_hash(&state, &hash).await.unwrap().is_none(),
        "a deleted texture must not resolve from a stale lookup entry"
    );
    assert!(
        crate::services::texture::cache::lookup::get_texture_blob_lookup(&state, &hash)
            .await
            .is_none(),
        "the stale entry must be dropped on the failed validation"
    );
    tokio::fs::remove_dir_all(root).await.unwrap();
}
