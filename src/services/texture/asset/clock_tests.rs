//! A texture deletion dates the blob it releases with the clock read under the asset's lock,
//! not with a reading taken before the transaction waited (AsterForge's D1 rule).

use std::sync::Arc;

use aster_forge_db::clock::{Clock, WaitBound};
use aster_forge_db::transaction::with_transaction;
use aster_forge_utils::time::ManualClock;
use aster_yggdrasil_model::types::user::UserRole;
use aster_yggdrasil_model::types::yggdrasil::MinecraftTextureModel;
use tokio::sync::Notify;

use super::deletion::{AssetDeletionGuard, delete_asset_on};
use super::lifecycle_tests::upload;
use crate::db::repository::texture_blob_repo;
use crate::runtime::{AppState, test_support};
use crate::services::commit_effects::CommitEffects;

/// A state on a manual clock, its texture root, and the owner of the textures.
async fn manual_clock_state() -> (AppState, ManualClock, std::path::PathBuf, i64) {
    let manual = ManualClock::new(
        crate::runtime::clock::system_clock()
            .now_unlocked(WaitBound::NoLock)
            .expect("the system clock should read"),
    );
    let root = std::env::temp_dir().join(format!("ygg-deletion-clock-{}", uuid::Uuid::new_v4()));
    let config = Arc::new(crate::config::Config {
        texture_storage: aster_yggdrasil_texture_storage::TextureStorageConfig {
            backend: "local".to_string(),
            local_root: root.to_string_lossy().into_owned(),
            ..Default::default()
        },
        ..Default::default()
    });
    let database =
        test_support::connect_in_memory_with_clock(Clock::new(Arc::new(manual.clone()))).await;
    let state = test_support::setup_state_with_config(database, config).await;
    let owner = test_support::create_account(
        &state,
        "clock-owner",
        "clock-owner@example.test",
        UserRole::User,
    )
    .await;
    (state, manual, root, owner.id())
}

/// The test database has one connection: while a transaction holds it, the deletion waits before
/// it can take the asset's lock. The clock moves during that wait, and the blob's
/// `cleanup_pending_since` must be the reading after it.
#[tokio::test]
async fn a_deletion_dates_the_released_blob_after_its_wait() {
    let (state, manual, root, owner) = manual_clock_state().await;
    let stored = upload(&state, owner, &root, MinecraftTextureModel::Default, None).await;
    let (texture_id, blob_id) = (stored.texture.id, stored.texture.blob_id);

    let held = Arc::new(Notify::new());
    let release = Arc::new(Notify::new());
    let holder = tokio::spawn({
        let writer = state.writer_db().clone();
        let (held, release) = (Arc::clone(&held), Arc::clone(&release));
        async move {
            with_transaction(&writer, async |_txn| -> crate::errors::Result<()> {
                held.notify_one();
                release.notified().await;
                Ok(())
            })
            .await
        }
    });
    held.notified().await;

    let deletion = tokio::spawn({
        let state = state.clone();
        async move {
            with_transaction(state.writer_db(), async |txn| {
                // The effects are not applied: the released blob row stays for the assertion.
                let mut effects = CommitEffects::new(&state);
                delete_asset_on(
                    txn,
                    &mut effects,
                    texture_id,
                    AssetDeletionGuard::AdminWardrobe,
                    "clock test",
                    state.clock(),
                )
                .await
            })
            .await
        }
    });
    // Let the deletion reach the pool and wait for the held connection.
    test_support::until_call_is_queued_on_the_pool(state.writer_db()).await;
    let after_wait = manual_reading(&manual) + chrono::Duration::minutes(5);
    manual.set(after_wait);
    release.notify_one();
    holder.await.unwrap().unwrap();
    deletion
        .await
        .unwrap()
        .unwrap()
        .expect("the wardrobe asset should be deletable");

    let blob = texture_blob_repo::find_by_id(state.writer_db(), blob_id)
        .await
        .unwrap()
        .expect("the unapplied cleanup keeps the blob row");
    assert_eq!(blob.ref_count, 0);
    assert_eq!(blob.cleanup_pending_since, Some(after_wait));
}

/// The manual clock's current reading, through Forge's clock as the code under test reads it.
fn manual_reading(manual: &ManualClock) -> chrono::DateTime<chrono::Utc> {
    Clock::new(Arc::new(manual.clone()))
        .now_unlocked(WaitBound::NoLock)
        .expect("the manual clock should read")
}
