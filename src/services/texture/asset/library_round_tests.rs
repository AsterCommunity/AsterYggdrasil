//! Library rounds, reports and the public projection over texture assets.

use super::lifecycle_tests::{state_and_owner, upload};
use crate::db::repository::{minecraft_texture_repo, user_repo};
use crate::services::texture::*;
use aster_forge_utils::time::{Clock, SystemClock};
use aster_yggdrasil_model::types::{
    user::UserRole,
    yggdrasil::{MinecraftTextureModel, MinecraftTextureVisibility},
};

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
