//! User group quota and membership races.
//!
//! On PostgreSQL and MySQL the quota checks run inside the insert transaction under the owner's
//! account-profile row lock, and a membership move locks the target group row before deletion
//! can count members. Each rule has a deterministic lock-interleaving test here: another
//! connection holds the lock and commits the racing write while the call under test is waiting,
//! then the test asserts the call under test still counted the committed row or saw the
//! deletion. SQLite serializes writers instead of locking rows; its coverage is the sequential
//! and concurrent behavior tests at the bottom (plus the HTTP suite).

#![expect(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    reason = "Test-only code: fixture names and sizes use literal constants far below any bound; assertions index freshly built rows and fixture buffers with known shapes."
)]

mod common;

use std::path::PathBuf;

use aster_forge_auth::sessions::Actor;
use aster_forge_db::transaction::with_transaction;
use aster_yggdrasil::api::error_code::AsterErrorCode;
use aster_yggdrasil::db::repository::{
    account_profile_repo, minecraft_profile_repo, minecraft_texture_repo, texture_blob_repo,
    user_group_repo,
};
use aster_yggdrasil::errors::Result;
use aster_yggdrasil::runtime::AppState;
use aster_yggdrasil::services::ops::audit::AuditRequestInfo;
use aster_yggdrasil::services::texture::{TextureErrorKind, store_wardrobe_texture};
use aster_yggdrasil::services::user::admin::{AdminUpdateUserInput, update_user};
use aster_yggdrasil::services::user::group::{self, CreateUserGroupInput, DEFAULT_GROUP_NAME};
use aster_yggdrasil::services::yggdrasil::session_flow::create_profile;
use aster_yggdrasil_model::entities::{account_profile, user_group};
use aster_yggdrasil_model::types::user::UserRole;
use aster_yggdrasil_model::types::yggdrasil::{MinecraftTextureModel, MinecraftTextureType};
use common::row_locks::{DEADLINE, extra_connection, until_waiting};
use sea_orm::{DbBackend, Set};
use tokio::sync::oneshot;
use tokio::time::timeout;

fn now() -> chrono::DateTime<chrono::Utc> {
    aster_yggdrasil::runtime::clock::system_clock()
        .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
        .expect("the system clock should read")
}

async fn owner(state: &AppState, username: &str) -> i64 {
    common::accounts::create_account(
        state,
        username,
        &format!("{username}@example.test"),
        UserRole::User,
    )
    .await
    .id()
}

async fn group_with_limits(state: &AppState, max_profiles: u64, max_textures: u64) -> i64 {
    group::create_group(
        state,
        CreateUserGroupInput {
            name: format!("Limits {max_profiles}/{max_textures}"),
            max_profiles,
            max_textures,
        },
    )
    .await
    .expect("the test group should be created")
    .id
}

async fn assign_group(state: &AppState, user_id: i64, group_id: i64) {
    let row = account_profile_repo::find_by_id(state.writer_db(), user_id)
        .await
        .expect("the owner profile should read")
        .expect("the test account has a profile row");
    let mut active: account_profile::ActiveModel = row.into();
    active.user_group_id = Set(Some(group_id));
    account_profile_repo::update(state.writer_db(), active)
        .await
        .expect("the owner group should update");
}

async fn owned_profile_count(state: &AppState, user_id: i64) -> u64 {
    minecraft_profile_repo::count_by_user_id(state.writer_db(), user_id)
        .await
        .expect("the profile count should read")
}

async fn owned_texture_count(state: &AppState, user_id: i64) -> u64 {
    minecraft_texture_repo::count_by_user_id(state.writer_db(), user_id)
        .await
        .expect("the texture count should read")
}

fn png(color: [u8; 4]) -> Vec<u8> {
    let mut bytes = Vec::new();
    image::RgbaImage::from_pixel(64, 64, image::Rgba(color))
        .write_to(
            &mut std::io::Cursor::new(&mut bytes),
            image::ImageFormat::Png,
        )
        .expect("the fixture PNG should encode");
    bytes
}

async fn source_file(state: &AppState, tag: &str, bytes: &[u8]) -> PathBuf {
    let path = std::path::Path::new(&state.config().server.temp_dir)
        .join(format!("{tag}-{}.upload.png", uuid::Uuid::new_v4()));
    tokio::fs::write(&path, bytes)
        .await
        .expect("the fixture upload file should write");
    path
}

fn sqlite(state: &AppState) -> bool {
    state.writer_db().get_database_backend() == DbBackend::Sqlite
}

/// A profile committed by another connection while `create_profile` waits on the owner row
/// lock must already count toward the one-profile quota: the read and the limit decision happen
/// after the same lock. Without the owner lock the call would read zero profiles, insert a
/// second one, and this test would see the second profile instead of `limit_exceeded`.
#[tokio::test]
async fn a_profile_committed_while_profile_creation_waits_on_the_owner_lock_counts_toward_the_quota()
 {
    let state = common::setup().await;
    if sqlite(&state) {
        return;
    }
    let holder = extra_connection(&state).await;
    let probe = extra_connection(&state).await;
    let user_id = owner(&state, "raceprof").await;
    let group_id = group_with_limits(&state, 1, 0).await;
    assign_group(&state, user_id, group_id).await;

    let stamp = now();
    let (locked_tx, locked_rx) = oneshot::channel();
    let (release_tx, release_rx) = oneshot::channel::<()>();
    let holder_task = tokio::spawn({
        let holder = holder.clone();
        async move {
            with_transaction(&holder, async move |txn| -> Result<()> {
                let _owner = account_profile_repo::lock_by_id(txn, user_id)
                    .await?
                    .expect("the owner profile row exists");
                minecraft_profile_repo::create(
                    txn,
                    user_id,
                    "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                    "RaceFirst",
                    MinecraftTextureModel::Default,
                    "skin,cape",
                    stamp,
                )
                .await?;
                locked_tx.send(()).expect("the test waits for the holder");
                release_rx.await.expect("the test releases the holder");
                Ok(())
            })
            .await
        }
    });
    timeout(DEADLINE, locked_rx)
        .await
        .expect("the holder should take the owner lock in time")
        .expect("the holder should report its lock");

    let mut create = tokio::spawn({
        let state = state.clone();
        async move { create_profile(&state, user_id, "RaceSecond").await }
    });
    tokio::select! {
        () = until_waiting(&probe, 1) => {}
        result = &mut create => {
            panic!("profile creation must wait on the owner lock before counting, but finished with {result:?}");
        }
    }
    release_tx.send(()).expect("the holder waits for release");
    timeout(DEADLINE, holder_task)
        .await
        .expect("the holder should finish in time")
        .expect("the holder task should not panic")
        .expect("the holder transaction should commit");

    let outcome = timeout(DEADLINE, create)
        .await
        .expect("profile creation should finish after the owner lock is released")
        .expect("the profile task should not panic");
    let error = outcome.expect_err("the committed profile must count toward the quota");
    assert_eq!(
        error.api_error_code(),
        AsterErrorCode::MinecraftProfileLimitExceeded
    );
    assert_eq!(
        owned_profile_count(&state, user_id).await,
        1,
        "the quota must keep exactly the committed profile"
    );
}

/// The texture upload path has the same owner-lock boundary: a texture row committed while the
/// upload waits on the owner row lock must be counted before its own insert. Without the owner
/// lock the count reads zero while the holder is uncommitted and the upload inserts a second
/// texture over the one-texture quota.
#[tokio::test]
async fn a_texture_committed_while_upload_waits_on_the_owner_lock_counts_toward_the_quota() {
    let state = common::setup().await;
    if sqlite(&state) {
        return;
    }
    let holder = extra_connection(&state).await;
    let probe = extra_connection(&state).await;
    let user_id = owner(&state, "racetex").await;
    let group_id = group_with_limits(&state, 0, 1).await;
    assign_group(&state, user_id, group_id).await;

    let stamp = now();
    let hash = "b".repeat(64);
    let blob = texture_blob_repo::create(
        state.writer_db(),
        texture_blob_repo::CreateTextureBlob {
            hash: &hash,
            storage_key: "textures/race-owner.png",
            mime_type: "image/png",
            file_size: 4,
        },
        stamp,
    )
    .await
    .expect("the fixture blob should insert");
    let (locked_tx, locked_rx) = oneshot::channel();
    let (release_tx, release_rx) = oneshot::channel::<()>();
    let holder_task = tokio::spawn({
        let holder = holder.clone();
        async move {
            with_transaction(&holder, async move |txn| -> Result<()> {
                let _owner = account_profile_repo::lock_by_id(txn, user_id)
                    .await?
                    .expect("the owner profile row exists");
                minecraft_texture_repo::create(
                    txn,
                    minecraft_texture_repo::CreateMinecraftTexture {
                        user_id,
                        texture_type: MinecraftTextureType::Skin,
                        blob_id: blob.id,
                        width: 64,
                        height: 64,
                        texture_model: MinecraftTextureModel::Default,
                    },
                    stamp,
                )
                .await?;
                locked_tx.send(()).expect("the test waits for the holder");
                release_rx.await.expect("the test releases the holder");
                Ok(())
            })
            .await
        }
    });
    timeout(DEADLINE, locked_rx)
        .await
        .expect("the holder should take the owner lock in time")
        .expect("the holder should report its lock");

    let source = source_file(&state, "race-texture", &png([9, 8, 7, 255])).await;
    let mut upload = tokio::spawn({
        let state = state.clone();
        async move {
            store_wardrobe_texture(
                &state,
                user_id,
                MinecraftTextureType::Skin,
                MinecraftTextureModel::Default,
                None,
                source,
            )
            .await
        }
    });
    tokio::select! {
        () = until_waiting(&probe, 1) => {}
        result = &mut upload => {
            panic!("texture upload must wait on the owner lock before counting, but finished with {result:?}");
        }
    }
    release_tx.send(()).expect("the holder waits for release");
    timeout(DEADLINE, holder_task)
        .await
        .expect("the holder should finish in time")
        .expect("the holder task should not panic")
        .expect("the holder transaction should commit");

    let outcome = timeout(DEADLINE, upload)
        .await
        .expect("the upload should finish after the owner lock is released")
        .expect("the upload task should not panic");
    let error = match outcome {
        Ok(_) => panic!("the committed texture must count toward the quota"),
        Err(error) => error,
    };
    assert_eq!(error.kind(), TextureErrorKind::LimitExceeded);
    assert_eq!(
        owned_texture_count(&state, user_id).await,
        1,
        "the quota must keep exactly the committed texture"
    );
}

/// A membership move waiting on a group row lock must observe the deletion committed under
/// that lock: the move is refused with `user_group.not_found` and the account keeps its previous
/// group instead of storing a dangling id. Without the target-group lock the move reads the
/// group as existing (the deletion is uncommitted), updates the profile, and finishes before the
/// deletion commits; `until_waiting` would time out or the move would succeed.
#[tokio::test]
async fn deleting_a_group_while_a_membership_move_waits_on_its_lock_refuses_the_move() {
    let state = common::setup().await;
    if sqlite(&state) {
        return;
    }
    let holder = extra_connection(&state).await;
    let probe = extra_connection(&state).await;
    let user_id = owner(&state, "racemove").await;
    let group_id = group_with_limits(&state, 0, 0).await;

    let (locked_tx, locked_rx) = oneshot::channel();
    let (release_tx, release_rx) = oneshot::channel::<()>();
    let holder_task = tokio::spawn({
        let holder = holder.clone();
        async move {
            with_transaction(&holder, async move |txn| -> Result<()> {
                let _group = user_group_repo::lock_by_id(txn, group_id)
                    .await?
                    .expect("the group row exists");
                locked_tx.send(()).expect("the test waits for the holder");
                release_rx.await.expect("the test releases the holder");
                user_group_repo::delete_by_id(txn, group_id).await?;
                Ok(())
            })
            .await
        }
    });
    timeout(DEADLINE, locked_rx)
        .await
        .expect("the holder should take the group lock in time")
        .expect("the holder should report its lock");

    let mut move_task = tokio::spawn({
        let state = state.clone();
        async move {
            let info = AuditRequestInfo {
                ip_address: None,
                user_agent: None,
            };
            update_user(
                &state,
                Actor::Offline,
                user_id,
                AdminUpdateUserInput {
                    user_group_id: Some(group_id),
                    ..Default::default()
                },
                &info,
            )
            .await
        }
    });
    tokio::select! {
        () = until_waiting(&probe, 1) => {}
        result = &mut move_task => {
            panic!("membership move must wait on the group lock before checking it, but finished with {result:?}");
        }
    }
    release_tx.send(()).expect("the holder waits for release");
    timeout(DEADLINE, holder_task)
        .await
        .expect("the holder should finish in time")
        .expect("the holder task should not panic")
        .expect("the holder transaction should commit");

    let outcome = timeout(DEADLINE, move_task)
        .await
        .expect("the move should finish after the group lock is released")
        .expect("the move task should not panic");
    let error = outcome.expect_err("moving into the deleted group must be refused");
    assert_eq!(error.api_error_code(), AsterErrorCode::UserGroupNotFound);
    let profile = account_profile_repo::find_by_id(state.writer_db(), user_id)
        .await
        .expect("the profile should read")
        .expect("the owner profile row exists");
    assert_eq!(
        profile.user_group_id, None,
        "the refused move leaves the account in the default group"
    );
    assert!(
        user_group_repo::find_by_id(state.writer_db(), group_id)
            .await
            .expect("the group lookup should run")
            .is_none(),
        "the holder committed the deletion"
    );
}

/// Two concurrent profile creations of one account under a one-profile quota: exactly one
/// succeeds, the other is refused with `limit_exceeded`, and one profile remains. Runs on every
/// backend (on SQLite the single writer connection serializes the two transactions).
#[tokio::test]
async fn concurrent_profile_creations_never_overshoot_a_one_profile_quota() {
    let state = common::setup().await;
    let user_id = owner(&state, "racepar").await;
    let group_id = group_with_limits(&state, 1, 0).await;
    assign_group(&state, user_id, group_id).await;

    let (first, second) = tokio::join!(
        create_profile(&state, user_id, "RaceOne"),
        create_profile(&state, user_id, "RaceTwo"),
    );
    let successes = [first.is_ok(), second.is_ok()]
        .into_iter()
        .filter(|ok| *ok)
        .count();
    assert_eq!(successes, 1, "exactly one profile creation may succeed");
    let limit_errors = [first.err(), second.err()]
        .into_iter()
        .flatten()
        .map(|error| error.api_error_code())
        .collect::<Vec<_>>();
    assert_eq!(
        limit_errors,
        vec![AsterErrorCode::MinecraftProfileLimitExceeded]
    );
    assert_eq!(owned_profile_count(&state, user_id).await, 1);
}

/// Two concurrent wardrobe uploads of distinct content under a one-texture quota: exactly one
/// succeeds, the other is refused with `LimitExceeded`, and one texture remains.
#[tokio::test]
async fn concurrent_texture_uploads_never_overshoot_a_one_texture_quota() {
    let state = common::setup().await;
    let user_id = owner(&state, "racetxt").await;
    let group_id = group_with_limits(&state, 0, 1).await;
    assign_group(&state, user_id, group_id).await;

    let first_source = source_file(&state, "race-a", &png([1, 1, 1, 255])).await;
    let second_source = source_file(&state, "race-b", &png([2, 2, 2, 255])).await;
    let (first, second) = tokio::join!(
        store_wardrobe_texture(
            &state,
            user_id,
            MinecraftTextureType::Skin,
            MinecraftTextureModel::Default,
            None,
            first_source,
        ),
        store_wardrobe_texture(
            &state,
            user_id,
            MinecraftTextureType::Skin,
            MinecraftTextureModel::Default,
            None,
            second_source,
        ),
    );
    let successes = [first.is_ok(), second.is_ok()]
        .into_iter()
        .filter(|ok| *ok)
        .count();
    assert_eq!(successes, 1, "exactly one texture upload may succeed");
    let failures = [first.err(), second.err()]
        .into_iter()
        .flatten()
        .map(|error| error.kind())
        .collect::<Vec<_>>();
    assert_eq!(failures, vec![TextureErrorKind::LimitExceeded]);
    assert_eq!(owned_texture_count(&state, user_id).await, 1);
}

/// Startup seeding is idempotent and refuses a database where its name is occupied without
/// any default group: the unique name key turns the insert into a classified conflict, the
/// re-read finds no default, and the error is surfaced instead of silently leaving accounts
/// without a default group. Once the name is free, two concurrent seeds (separate connections
/// on server backends) yield exactly one default group and one `true` creator.
#[tokio::test]
async fn ensure_default_group_is_idempotent_and_surfaces_a_name_collision() {
    let state = common::setup().await;
    let seeded = user_group_repo::find_default(state.writer_db())
        .await
        .expect("the default lookup should run")
        .expect("startup seeded the default group");
    assert!(
        user_group_repo::delete_by_id(state.writer_db(), seeded.id)
            .await
            .expect("the default row should delete")
    );
    let collision = user_group_repo::create(
        state.writer_db(),
        user_group_repo::NewUserGroup {
            name: DEFAULT_GROUP_NAME,
            max_profiles: 0,
            max_textures: 0,
            now: now(),
        },
    )
    .await
    .expect("the colliding name is free once the default row is gone");
    let error = group::ensure_default_group(state.writer_db(), now())
        .await
        .expect_err("the unique name collision must surface when no default exists");
    assert_eq!(error.api_error_code(), AsterErrorCode::DatabaseError);
    assert!(
        user_group_repo::find_default(state.writer_db())
            .await
            .expect("the default lookup should run")
            .is_none(),
        "no default group may appear beside the colliding name"
    );

    let mut active: user_group::ActiveModel = collision.into();
    active.name = Set("Renamed".to_string());
    active.name_key = Set(user_group_repo::name_key("Renamed"));
    user_group_repo::update(state.writer_db(), active)
        .await
        .expect("the colliding group should rename");

    let (first, second) = if sqlite(&state) {
        let stamp = now();
        (
            group::ensure_default_group(state.writer_db(), stamp).await,
            group::ensure_default_group(state.writer_db(), stamp).await,
        )
    } else {
        let first_conn = extra_connection(&state).await;
        let second_conn = extra_connection(&state).await;
        let stamp = now();
        tokio::join!(
            group::ensure_default_group(&first_conn, stamp),
            group::ensure_default_group(&second_conn, stamp)
        )
    };
    let first = first.expect("the first seed should succeed");
    let second = second.expect("the second seed should succeed");
    assert_eq!(
        [first, second]
            .into_iter()
            .filter(|created| *created)
            .count(),
        1,
        "exactly one concurrent seed creates the default group"
    );
    let defaults = user_group_repo::list_all(state.writer_db())
        .await
        .expect("the group listing should run")
        .into_iter()
        .filter(|group| group.is_default)
        .count();
    assert_eq!(
        defaults, 1,
        "one default group remains after concurrent seeding"
    );
    assert!(
        !group::ensure_default_group(state.writer_db(), now())
            .await
            .expect("a later seed should succeed"),
        "a later seed finds the default group and creates nothing"
    );
}
