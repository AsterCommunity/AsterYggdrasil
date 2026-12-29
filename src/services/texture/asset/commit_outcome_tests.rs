//! What a texture deletion does when its commit outcome is unknown, on PostgreSQL: Forge's
//! `testing::commit_failure::fail_commit` can end a `COMMIT` that way only there.

use super::lifecycle_tests::upload;
use crate::db::repository::texture_blob_repo;
use crate::services::texture::*;
use aster_yggdrasil_model::types::{user::UserRole, yggdrasil::MinecraftTextureModel};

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
    aster_forge_db::transaction::with_transaction_effects(
        state.writer_db(),
        crate::services::commit_effects::CommitEffects::new(state),
        async |txn, effects| {
            super::deletion::delete_asset_on(
                txn,
                effects,
                texture_id,
                super::deletion::AssetDeletionGuard::AdminWardrobe,
                "commit outcome test",
                state.clock(),
            )
            .await?
            .expect("the wardrobe asset should be deletable");
            effects.cleanup_blob_after_commit(orphan_blob_id, "commit outcome test orphan");
            match ending {
                TransactionEnding::CallbackError => Err(
                    crate::errors::AsterError::validation_error("abort teardown"),
                ),
                TransactionEnding::UnknownCommitOutcome => {
                    aster_forge_db::testing::commit_failure::fail_commit(txn).await?;
                    Ok(())
                }
                TransactionEnding::Commit => Ok(()),
            }
        },
    )
    .await
}

/// [`state_and_owner`] on a PostgreSQL database in a test container: Forge's
/// `testing::commit_failure::fail_commit` can end a `COMMIT` with an unknown outcome only on
/// PostgreSQL, so this one lifecycle test runs there (as the container-backed lib tests in
/// `cli::common::database` do).
async fn postgres_state_and_owner() -> (
    crate::runtime::AppState,
    i64,
    std::path::PathBuf,
    aster_forge_test::database::TestDatabase,
) {
    let suite = aster_forge_test::suite::TestContainerSuite::new("asteryggdrasil");
    let fixture =
        aster_forge_test::database::TestDatabase::postgres(&suite, "ygg_commit_outcome").await;
    let db = fixture.connect().await;
    let clock = crate::runtime::clock::system_clock();
    let ready = aster_yggdrasil_migration::Migrator::run(
        &db,
        clock.clone(),
        &crate::runtime::test_support::secret_keys(),
    )
    .await
    .unwrap();
    let root = std::env::temp_dir().join(format!("ygg-blob-lifecycle-{}", uuid::Uuid::new_v4()));
    let config = std::sync::Arc::new(crate::config::Config {
        texture_storage: aster_yggdrasil_texture_storage::TextureStorageConfig {
            backend: "local".to_string(),
            local_root: root.to_string_lossy().into_owned(),
            ..Default::default()
        },
        ..Default::default()
    });
    let handles = aster_forge_db::DbHandles::single(db.clone());
    let state = crate::runtime::test_support::setup_state_with_config(
        crate::runtime::test_support::TestDatabase {
            db,
            handles,
            ready,
            clock,
        },
        config,
    )
    .await;
    let user = crate::runtime::test_support::create_account(
        &state,
        "blob-owner",
        "blob-owner@example.test",
        UserRole::User,
    )
    .await;
    (state, user.id(), root, fixture)
}

#[tokio::test]
async fn unknown_commit_outcome_runs_invalidations_and_skips_blob_cleanup() {
    let now = crate::runtime::clock::system_clock()
        .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
        .expect("the system clock should read");
    let (state, owner, root, fixture) = postgres_state_and_owner().await;
    let asset = upload(&state, owner, &root, MinecraftTextureModel::Default, None).await;
    let orphan = texture_blob_repo::create(
        state.writer_db(),
        texture_blob_repo::CreateTextureBlob {
            hash: "commit-outcome-orphan",
            storage_key: "commit-outcome-orphan.png",
            mime_type: "image/png",
            file_size: 1,
        },
        now,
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
    drop(state);
    fixture.cleanup().await;
}
