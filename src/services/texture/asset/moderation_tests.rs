//! Moderation evidence survives texture deletion and reports follow content (#114).

use super::lifecycle_tests::upload;
use super::tests::test_state;
use crate::api::error_code::AsterErrorCode;
use crate::db::repository::{
    minecraft_profile_repo, minecraft_profile_texture_repo, minecraft_texture_repo,
    minecraft_texture_report_repo, texture_blob_repo, texture_library_round_repo,
};
use crate::services::texture::*;
use aster_yggdrasil_model::types::{
    user::UserRole,
    yggdrasil::{
        MinecraftTextureModel, MinecraftTextureReportReason, MinecraftTextureReportStatus,
        MinecraftTextureType,
    },
};

async fn state_and_owner() -> (crate::runtime::AppState, i64, std::path::PathBuf) {
    let root = std::env::temp_dir().join(format!("ygg-moderation-{}", uuid::Uuid::new_v4()));
    let state = test_state(root.to_string_lossy().into_owned()).await;
    let user = crate::runtime::test_support::create_account(
        &state,
        "modowner",
        "moderation-owner@example.test",
        UserRole::User,
    )
    .await;
    (state, user.id(), root)
}

async fn publish_with_round(
    state: &crate::runtime::AppState,
    owner: i64,
    root: &std::path::Path,
    name: &str,
) -> (StoredWardrobeTexture, i64) {
    let stored = upload(
        state,
        owner,
        root,
        MinecraftTextureModel::Default,
        Some(name),
    )
    .await;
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
async fn hard_delete_retains_blob_while_reports_pending_and_releases_it_when_resolved() {
    let (state, owner, root) = state_and_owner().await;
    let reporter = crate::runtime::test_support::create_account(
        &state,
        "evreport",
        "evidence-reporter@example.test",
        UserRole::User,
    )
    .await;
    let second_reporter = crate::runtime::test_support::create_account(
        &state,
        "evreport2",
        "evidence-reporter-2@example.test",
        UserRole::User,
    )
    .await;
    let (stored, round_id) = publish_with_round(&state, owner, &root, "Evidence Skin").await;
    let report = create_texture_library_report(
        &state,
        reporter.id(),
        stored.texture.id,
        MinecraftTextureReportReason::Copyright,
        Some("copied".into()),
    )
    .await
    .unwrap();
    let second_report = create_texture_library_report(
        &state,
        second_reporter.id(),
        stored.texture.id,
        MinecraftTextureReportReason::Spam,
        None,
    )
    .await
    .unwrap();
    assert_eq!(report.round_id, Some(round_id));

    let storage_key = stored.texture.storage_key.clone();
    let blob_id = stored.texture.blob_id;
    let texture_id = stored.texture.id;
    let expected_hash = stored.texture.hash.clone();
    delete_wardrobe_texture(&state, owner, texture_id)
        .await
        .unwrap();

    // The asset row is gone, but pending reports retain the blob and object
    // so moderators can still see what was reported.
    assert!(
        minecraft_texture_repo::find_by_id(state.writer_db(), texture_id)
            .await
            .unwrap()
            .is_none()
    );
    assert!(root.join(&storage_key).exists());
    assert!(
        texture_blob_repo::find_by_id(state.writer_db(), blob_id)
            .await
            .unwrap()
            .is_some()
    );
    let now = crate::runtime::clock::system_clock()
        .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
        .expect("the system clock should read");
    assert!(
        !texture_blob_repo::claim_cleanup(state.writer_db(), blob_id, now)
            .await
            .unwrap(),
        "the atomic cleanup claim must refuse a blob with a pending report"
    );
    let sweep = cleanup_orphan_texture_blobs(&state).await.unwrap();
    assert_eq!(
        sweep.deleted, 0,
        "the orphan sweep must keep a reported blob"
    );
    assert!(
        root.join(&storage_key).exists(),
        "the orphan sweep leaves the object in place while a report is pending"
    );
    assert!(
        texture_blob_repo::find_by_id(state.writer_db(), blob_id)
            .await
            .unwrap()
            .is_some()
    );
    let image = admin_texture_image(&state, texture_id)
        .await
        .expect("retained evidence image should serve after texture deletion");
    assert_eq!(image.texture_id, texture_id);
    assert_eq!(image.hash, expected_hash);
    assert!(!image.bytes.bytes.is_empty());

    // The review round survives with its content snapshot.
    let round = texture_library_round_repo::find_latest_by_texture(state.writer_db(), texture_id)
        .await
        .unwrap()
        .expect("round evidence survives texture deletion");
    assert_eq!(round.id, round_id);
    assert_eq!(round.texture_hash, expected_hash);
    assert_eq!(round.texture_owner_user_id, owner);
    assert_eq!(round.texture_display_name.as_deref(), Some("Evidence Skin"));

    // The pending report survives with its content snapshot and admin image URL.
    let stored_report = minecraft_texture_report_repo::find_by_id(state.writer_db(), report.id)
        .await
        .unwrap()
        .expect("report evidence survives texture deletion");
    assert_eq!(stored_report.texture_hash, expected_hash);
    assert_eq!(stored_report.texture_owner_user_id, owner);
    assert_eq!(
        stored_report.texture_display_name.as_deref(),
        Some("Evidence Skin")
    );
    let info = get_admin_texture_library_report(&state, report.id)
        .await
        .unwrap();
    assert!(info.texture.is_none());
    assert_eq!(info.texture_snapshot.hash, expected_hash);
    assert_eq!(info.texture_snapshot.owner_user_id, owner);
    assert_eq!(
        info.texture_snapshot.display_name.as_deref(),
        Some("Evidence Skin")
    );
    assert_eq!(
        info.texture_snapshot.image_url.as_deref(),
        Some(format!("/api/v1/admin/textures/{texture_id}/image").as_str())
    );
    assert_eq!(info.status, MinecraftTextureReportStatus::Pending);

    // Resolving one of two pending reports keeps the bytes; resolving the
    // last pending report releases the unreferenced blob after commit.
    let handled = accept_texture_library_report(&state, owner, report.id, Some("gone".into()))
        .await
        .unwrap();
    assert_eq!(handled.status, MinecraftTextureReportStatus::Accepted);
    assert_eq!(handled.texture_snapshot.hash, expected_hash);
    assert!(root.join(&storage_key).exists());
    assert!(
        texture_blob_repo::find_by_id(state.writer_db(), blob_id)
            .await
            .unwrap()
            .is_some()
    );
    reject_texture_library_report(&state, owner, second_report.id, Some("no".into()))
        .await
        .unwrap();
    assert!(
        !root.join(&storage_key).exists(),
        "resolving the last pending report releases the retained object"
    );
    assert!(
        texture_blob_repo::find_by_id(state.writer_db(), blob_id)
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        admin_texture_image(&state, texture_id).await.is_err(),
        "the evidence image is gone once no pending report retains it"
    );
    tokio::fs::remove_dir_all(root).await.unwrap();
}

#[tokio::test]
async fn reupload_and_resubmission_inherit_only_pending_reports_of_the_same_owner_and_hash() {
    let (state, owner, root) = state_and_owner().await;
    let other_owner = crate::runtime::test_support::create_account(
        &state,
        "other-owner",
        "other-owner@example.test",
        UserRole::User,
    )
    .await;
    let first_reporter = crate::runtime::test_support::create_account(
        &state,
        "inheritreporter",
        "inherited-reporter@example.test",
        UserRole::User,
    )
    .await;
    let second_reporter = crate::runtime::test_support::create_account(
        &state,
        "resolvedrep",
        "resolved-reporter@example.test",
        UserRole::User,
    )
    .await;
    let (stored, first_round) = publish_with_round(&state, owner, &root, "Inherited Skin").await;
    let pending = create_texture_library_report(
        &state,
        first_reporter.id(),
        stored.texture.id,
        MinecraftTextureReportReason::Offensive,
        None,
    )
    .await
    .unwrap();
    let resolved = create_texture_library_report(
        &state,
        second_reporter.id(),
        stored.texture.id,
        MinecraftTextureReportReason::Spam,
        None,
    )
    .await
    .unwrap();
    reject_texture_library_report(&state, owner, resolved.id, Some("not spam".into()))
        .await
        .unwrap();

    delete_wardrobe_texture(&state, owner, stored.texture.id)
        .await
        .unwrap();

    // Same hash by a different owner does not take over the pending report.
    let other = upload(
        &state,
        other_owner.id(),
        &root,
        MinecraftTextureModel::Default,
        None,
    )
    .await;
    assert_eq!(other.texture.hash, stored.texture.hash);
    let still_old = minecraft_texture_report_repo::find_by_id(state.writer_db(), pending.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(still_old.texture_id, stored.texture.id);
    assert_eq!(still_old.round_id, Some(first_round));

    // Re-uploading the same hash by the same owner creates a new asset row
    // and inherits the pending report; the resolved report stays historical.
    let reuploaded = upload(
        &state,
        owner,
        &root,
        MinecraftTextureModel::Default,
        Some("Reuploaded Skin"),
    )
    .await;
    assert_ne!(reuploaded.texture.id, stored.texture.id);
    let inherited = minecraft_texture_report_repo::find_by_id(state.writer_db(), pending.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(inherited.texture_id, reuploaded.texture.id);
    assert_eq!(inherited.round_id, None);
    assert_eq!(inherited.status, MinecraftTextureReportStatus::Pending);
    let resolved_after = minecraft_texture_report_repo::find_by_id(state.writer_db(), resolved.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(resolved_after.texture_id, stored.texture.id);
    assert_eq!(resolved_after.round_id, Some(first_round));
    assert_eq!(
        resolved_after.status,
        MinecraftTextureReportStatus::Rejected
    );

    // Submitting the new asset opens a fresh round, and the inherited report
    // follows that round so accepting it takes the new publication down.
    let new_round = submit_texture_library_review(&state, owner, reuploaded.texture.id)
        .await
        .unwrap()
        .library_round_id
        .unwrap();
    approve_texture_library_texture(&state, owner, new_round, None, None)
        .await
        .unwrap();
    let inherited = minecraft_texture_report_repo::find_by_id(state.writer_db(), pending.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(inherited.round_id, Some(new_round));
    let duplicate = create_texture_library_report(
        &state,
        first_reporter.id(),
        reuploaded.texture.id,
        MinecraftTextureReportReason::Other,
        None,
    )
    .await;
    assert!(
        duplicate.is_err(),
        "an inherited pending report blocks a duplicate report on the new texture"
    );
    accept_texture_library_report(&state, owner, pending.id, Some("still offensive".into()))
        .await
        .unwrap();
    let current = get_admin_texture_library_texture(&state, reuploaded.texture.id)
        .await
        .unwrap();
    assert_eq!(
        current.library_status,
        aster_yggdrasil_model::types::yggdrasil::MinecraftTextureLibraryStatus::Private
    );
    // The report's content evidence is still the original filing snapshot.
    let inherited = minecraft_texture_report_repo::find_by_id(state.writer_db(), pending.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(inherited.texture_hash, stored.texture.hash);
    assert_eq!(
        inherited.texture_display_name.as_deref(),
        Some("Inherited Skin")
    );
    let other_row = minecraft_texture_repo::find_by_id(state.writer_db(), other.texture.id)
        .await
        .unwrap();
    assert!(other_row.is_some());
    tokio::fs::remove_dir_all(root).await.unwrap();
}

#[tokio::test]
async fn accepting_inherited_report_without_round_releases_bindings() {
    let (state, owner, root) = state_and_owner().await;
    let reporter = crate::runtime::test_support::create_account(
        &state,
        "noroundrep",
        "no-round-reporter@example.test",
        UserRole::User,
    )
    .await;
    let (stored, _) = publish_with_round(&state, owner, &root, "No Round Skin").await;
    let report = create_texture_library_report(
        &state,
        reporter.id(),
        stored.texture.id,
        MinecraftTextureReportReason::Copyright,
        None,
    )
    .await
    .unwrap();
    delete_wardrobe_texture(&state, owner, stored.texture.id)
        .await
        .unwrap();
    let reuploaded = upload(
        &state,
        owner,
        &root,
        MinecraftTextureModel::Default,
        Some("Roundless Reupload"),
    )
    .await;
    let inherited = minecraft_texture_report_repo::find_by_id(state.writer_db(), report.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(inherited.texture_id, reuploaded.texture.id);
    assert_eq!(inherited.round_id, None);

    let now = crate::runtime::clock::system_clock()
        .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
        .expect("the system clock should read");
    let profile = minecraft_profile_repo::create(
        state.writer_db(),
        owner,
        "33333333333333333333333333333333",
        "Roundless",
        MinecraftTextureModel::Default,
        "skin,cape",
        now,
    )
    .await
    .unwrap();
    minecraft_profile_texture_repo::upsert_for_profile(
        state.writer_db(),
        minecraft_profile_texture_repo::UpsertMinecraftProfileTexture {
            profile_id: profile.id,
            texture_id: reuploaded.texture.id,
            texture_type: MinecraftTextureType::Skin,
        },
        now,
    )
    .await
    .unwrap();

    accept_texture_library_report(&state, owner, report.id, Some("unsubmitted".into()))
        .await
        .unwrap();
    assert!(
        minecraft_profile_texture_repo::list_by_profile(state.writer_db(), profile.id)
            .await
            .unwrap()
            .is_empty(),
        "upheld report releases bindings even without a publication round"
    );
    let round = texture_library_round_repo::find_latest_by_texture(
        state.writer_db(),
        reuploaded.texture.id,
    )
    .await
    .unwrap()
    .expect("upheld no-round report records a takedown round");
    assert_eq!(
        round.status,
        aster_yggdrasil_model::types::yggdrasil::MinecraftTextureLibraryRoundStatus::Withdrawn
    );
    let rebind = bind_wardrobe_texture_to_profile(
        &state,
        owner,
        &profile,
        reuploaded.texture.id,
        MinecraftTextureType::Skin,
    )
    .await
    .unwrap_err();
    assert_eq!(
        rebind.kind(),
        TextureErrorKind::LibraryWithdrawn,
        "an upheld report blocks re-binding until resubmission"
    );
    tokio::fs::remove_dir_all(root).await.unwrap();
}

#[tokio::test]
async fn live_other_model_keeps_report_and_only_orphaned_reports_inherit() {
    let (state, owner, root) = state_and_owner().await;
    let reporter = crate::runtime::test_support::create_account(
        &state,
        "modelrep",
        "model-reporter@example.test",
        UserRole::User,
    )
    .await;
    let (published, first_round) = publish_with_round(&state, owner, &root, "Default Model").await;
    let report = create_texture_library_report(
        &state,
        reporter.id(),
        published.texture.id,
        MinecraftTextureReportReason::Offensive,
        None,
    )
    .await
    .unwrap();
    let slim = upload(
        &state,
        owner,
        &root,
        MinecraftTextureModel::Slim,
        Some("Slim Same Hash"),
    )
    .await;
    assert_ne!(slim.texture.id, published.texture.id);
    assert_eq!(slim.texture.hash, published.texture.hash);
    let after_upload = minecraft_texture_report_repo::find_by_id(state.writer_db(), report.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(after_upload.texture_id, published.texture.id);
    assert_eq!(after_upload.round_id, Some(first_round));

    let slim_round = submit_texture_library_review(&state, owner, slim.texture.id)
        .await
        .unwrap()
        .library_round_id
        .unwrap();
    approve_texture_library_texture(&state, owner, slim_round, None, None)
        .await
        .unwrap();
    let after_submit = minecraft_texture_report_repo::find_by_id(state.writer_db(), report.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        after_submit.texture_id, published.texture.id,
        "a live other-model publication keeps its pending report"
    );
    assert_eq!(after_submit.round_id, Some(first_round));

    delete_wardrobe_texture(&state, owner, published.texture.id)
        .await
        .unwrap();
    let replacement = upload(
        &state,
        owner,
        &root,
        MinecraftTextureModel::Default,
        Some("Replacement"),
    )
    .await;
    assert_ne!(replacement.texture.id, slim.texture.id);
    let orphaned = minecraft_texture_report_repo::find_by_id(state.writer_db(), report.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        orphaned.texture_id, replacement.texture.id,
        "an orphaned report follows the new asset of the same owner and hash"
    );
    assert_eq!(orphaned.round_id, None);
    tokio::fs::remove_dir_all(root).await.unwrap();
}

#[tokio::test]
async fn concurrent_reports_on_two_models_of_one_content_produce_one_pending_report() {
    let (state, owner, root) = state_and_owner().await;
    let reporter = crate::runtime::test_support::create_account(
        &state,
        "dupreporter",
        "dup-reporter@example.test",
        UserRole::User,
    )
    .await;
    let (default, _) = publish_with_round(&state, owner, &root, "Default Dup").await;
    let slim = upload(
        &state,
        owner,
        &root,
        MinecraftTextureModel::Slim,
        Some("Slim Dup"),
    )
    .await;
    let slim_round = submit_texture_library_review(&state, owner, slim.texture.id)
        .await
        .unwrap()
        .library_round_id
        .unwrap();
    approve_texture_library_texture(&state, owner, slim_round, None, None)
        .await
        .unwrap();
    let (first, second) = tokio::join!(
        create_texture_library_report(
            &state,
            reporter.id(),
            default.texture.id,
            MinecraftTextureReportReason::Spam,
            None,
        ),
        create_texture_library_report(
            &state,
            reporter.id(),
            slim.texture.id,
            MinecraftTextureReportReason::Spam,
            None,
        )
    );
    let successes = [first.is_ok(), second.is_ok()]
        .into_iter()
        .filter(|ok| *ok)
        .count();
    assert_eq!(
        successes, 1,
        "one content identity allows one pending report"
    );
    let refused = [first, second]
        .into_iter()
        .filter_map(Result::err)
        .next()
        .expect("the other report is refused");
    assert_eq!(
        refused.api_error_code(),
        AsterErrorCode::TextureReportPendingExists
    );
    tokio::fs::remove_dir_all(root).await.unwrap();
}

#[tokio::test]
async fn evidence_image_fallback_edges_and_report_transition_refusals() {
    let (state, owner, root) = state_and_owner().await;
    assert!(
        admin_texture_image(&state, 999_999).await.is_err(),
        "unknown texture id has no evidence image"
    );
    let reporter = crate::runtime::test_support::create_account(
        &state,
        "fallbackrep",
        "fallback-reporter@example.test",
        UserRole::User,
    )
    .await;
    let (stored, _) = publish_with_round(&state, owner, &root, "Fallback Skin").await;
    let report = create_texture_library_report(
        &state,
        reporter.id(),
        stored.texture.id,
        MinecraftTextureReportReason::Other,
        None,
    )
    .await
    .unwrap();
    assert!(
        report.texture_snapshot.image_url.is_none(),
        "public report responses must not expose the admin evidence URL"
    );
    let evidence = texture_library_round_repo::latest_evidence_for_texture(
        state.reader_db(),
        stored.texture.id,
    )
    .await
    .unwrap()
    .expect("round evidence snapshot exists");
    assert_eq!(evidence.hash, stored.texture.hash);
    assert!(
        texture_library_round_repo::latest_evidence_for_texture(state.reader_db(), 999_999)
            .await
            .unwrap()
            .is_none()
    );
    reject_texture_library_report(&state, owner, report.id, Some("no".into()))
        .await
        .unwrap();
    delete_wardrobe_texture(&state, owner, stored.texture.id)
        .await
        .unwrap();
    assert!(
        admin_texture_image(&state, stored.texture.id)
            .await
            .is_err(),
        "a resolved report without a retained blob cannot serve an image"
    );

    // A deleted texture with only a round snapshot (no report row) walks the
    // round-evidence fallback and fails cleanly once its blob is gone.
    let (round_only, _) = publish_with_round(&state, owner, &root, "Round Only").await;
    delete_wardrobe_texture(&state, owner, round_only.texture.id)
        .await
        .unwrap();
    assert!(
        admin_texture_image(&state, round_only.texture.id)
            .await
            .is_err()
    );

    let exists = crate::services::texture::validation::require_report_transition(
        MinecraftTextureReportStatus::Pending,
        ReportEvent::File,
    )
    .unwrap_err();
    assert_eq!(
        exists.api_error_code(),
        AsterErrorCode::TextureReportPendingExists
    );
    let not_pending = crate::services::texture::validation::require_report_transition(
        MinecraftTextureReportStatus::Accepted,
        ReportEvent::Accept,
    )
    .unwrap_err();
    assert_eq!(
        not_pending.api_error_code(),
        AsterErrorCode::TextureReportNotPending
    );
    tokio::fs::remove_dir_all(root).await.unwrap();
}
