//! The withdrawn-round refusal is judged inside the binding transaction,
//! under the texture row lock every library-round write holds (review
//! 2026-12-21 m7): a holder transaction keeps the texture row locked while a
//! withdrawal commits on it, and a bind already past its outer reads must
//! still refuse. Before the fix the verdict was read outside the write, so a
//! withdrawal landing in that window silently armed the binding. SQLite
//! serializes writers instead of locking rows; its behavior coverage is the
//! refusal and resubmission tests at the bottom.

mod common;

use aster_forge_db::transaction::with_transaction;
use aster_yggdrasil::db::repository::{
    minecraft_profile_repo, minecraft_profile_texture_repo, minecraft_texture_repo,
    texture_blob_repo, texture_library_round_repo, wardrobe_item_repo,
};
use aster_yggdrasil::errors::Result;
use aster_yggdrasil::runtime::AppState;
use aster_yggdrasil::services::texture::{
    TextureErrorKind, bind_wardrobe_texture_to_profile, store_texture, store_wardrobe_texture,
};
use aster_yggdrasil::types::user::UserRole;
use aster_yggdrasil::types::yggdrasil::{
    MinecraftTextureLibraryRoundOrigin, MinecraftTextureLibraryRoundStatus, MinecraftTextureModel,
    MinecraftTextureType,
};
use aster_yggdrasil_model::entities::minecraft_profile;
use common::row_locks::{DEADLINE, extra_connection, until_waiting};
use sea_orm::{DatabaseConnection, DbBackend};
use tokio::sync::oneshot;
use tokio::time::timeout;

/// A state with two more connections to its database: one to hold the
/// texture row lock, one to watch for lock waits. `None` on SQLite.
struct Fixture {
    state: AppState,
    holder: DatabaseConnection,
    probe: DatabaseConnection,
}

async fn fixture() -> Option<Fixture> {
    let state = common::setup().await;
    if state.writer_db().get_database_backend() == DbBackend::Sqlite {
        return None;
    }
    let holder = extra_connection(&state).await;
    let probe = extra_connection(&state).await;
    Some(Fixture {
        state,
        holder,
        probe,
    })
}

fn now() -> chrono::DateTime<chrono::Utc> {
    aster_yggdrasil::runtime::clock::system_clock()
        .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
        .expect("the system clock should read")
}

/// Seeds an owner, a profile with the skin slot allowed, and one wardrobe
/// skin (a texture row plus its wardrobe entry, on one content hash).
async fn seed_wearable_skin(
    state: &AppState,
    name: &str,
) -> (i64, minecraft_profile::Model, String, i64) {
    let now = now();
    let owner =
        common::accounts::create_account(state, name, "bind-owner@example.test", UserRole::User)
            .await;
    let profile = minecraft_profile_repo::create(
        state.writer_db(),
        owner.id(),
        &'b'.to_string().repeat(32),
        name,
        MinecraftTextureModel::Default,
        "skin",
        now,
    )
    .await
    .expect("the profile should insert");
    let hash = format!("aa11{name}{name}{name}{name}");
    let hash = format!("{:0<64}", hash);
    let blob = texture_blob_repo::create(
        state.writer_db(),
        texture_blob_repo::CreateTextureBlob {
            hash: &hash,
            storage_key: "textures/withdrawal-race.png",
            mime_type: "image/png",
            file_size: 4,
        },
        now,
    )
    .await
    .expect("the fixture blob should insert");
    let texture = with_transaction(state.writer_db(), async |txn| {
        minecraft_texture_repo::create(
            txn,
            minecraft_texture_repo::CreateMinecraftTexture {
                user_id: owner.id(),
                texture_type: MinecraftTextureType::Skin,
                blob_id: blob.id,
                width: 64,
                height: 64,
                texture_model: MinecraftTextureModel::Default,
            },
            now,
        )
        .await
    })
    .await
    .expect("the fixture texture should insert");
    with_transaction(state.writer_db(), async |txn| {
        wardrobe_item_repo::create(txn, &texture, None, now).await
    })
    .await
    .expect("the fixture wardrobe entry should insert");
    (owner.id(), profile, hash, texture.id)
}

async fn withdraw(state: &AppState, texture_id: i64) {
    texture_library_round_repo::create_round(
        state.writer_db(),
        texture_id,
        MinecraftTextureLibraryRoundOrigin::UserSubmission,
        MinecraftTextureLibraryRoundStatus::Withdrawn,
        now(),
        None,
    )
    .await
    .expect("the withdrawal round should insert");
}

/// The core interleaving: the bind under test is already waiting on the
/// texture row lock when the withdrawal commits on that very lock. The
/// verdict read inside the bind's transaction must see the withdrawal and
/// refuse; no binding may land. (Mutation check: moving the verdict back
/// outside the transaction — the pre-fix shape — makes this pass when it
/// must fail.)
#[tokio::test]
async fn a_withdrawal_committed_during_the_bind_lock_refuses_the_binding() {
    let Some(fixture) = fixture().await else {
        return;
    };
    let (user_id, profile, _hash, texture_id) = seed_wearable_skin(&fixture.state, "racebnd").await;

    let (locked_tx, locked_rx) = oneshot::channel();
    let (release_tx, release_rx) = oneshot::channel::<()>();
    let holder = tokio::spawn({
        let holder = fixture.holder.clone();
        let stamp = now();
        async move {
            with_transaction(&holder, async move |txn| -> Result<()> {
                let _locked = minecraft_texture_repo::lock_by_id(txn, texture_id)
                    .await?
                    .expect("the texture exists");
                locked_tx.send(()).expect("the test waits for the lock");
                release_rx.await.expect("the test releases the lock");
                texture_library_round_repo::create_round(
                    txn,
                    texture_id,
                    MinecraftTextureLibraryRoundOrigin::UserSubmission,
                    MinecraftTextureLibraryRoundStatus::Withdrawn,
                    stamp,
                    None,
                )
                .await?;
                Ok(())
            })
            .await
        }
    });
    timeout(DEADLINE, locked_rx)
        .await
        .expect("the holder should take the lock in time")
        .expect("the holder reports the lock");

    let bind = tokio::spawn({
        let state = fixture.state.clone();
        let profile = profile.clone();
        async move {
            bind_wardrobe_texture_to_profile(
                &state,
                user_id,
                &profile,
                texture_id,
                MinecraftTextureType::Skin,
            )
            .await
        }
    });
    until_waiting(&fixture.probe, 1).await;
    release_tx.send(()).expect("the holder waits for release");
    timeout(DEADLINE, holder)
        .await
        .expect("the holder should commit in time")
        .expect("the holder task should not panic")
        .expect("the holder transaction should commit");

    let bound = timeout(DEADLINE, bind)
        .await
        .expect("the bind should finish once the lock is released")
        .expect("the bind task should not panic");
    let error = bound.expect_err("a withdrawal committed before the write must refuse the bind");
    assert_eq!(error.kind(), TextureErrorKind::LibraryWithdrawn);
    assert!(
        minecraft_profile_texture_repo::find_by_profile_and_type(
            fixture.state.writer_db(),
            profile.id,
            MinecraftTextureType::Skin,
        )
        .await
        .expect("the slot should read")
        .is_none(),
        "no binding may land behind a committed withdrawal"
    );
}

/// Behavior on every backend: a committed withdrawal refuses new binds of
/// the texture, and resubmission lifts the refusal.
#[tokio::test]
async fn a_withdrawn_texture_refuses_binds_until_resubmission() {
    let state = common::setup().await;
    let (user_id, profile, _hash, texture_id) = seed_wearable_skin(&state, "refusebnd").await;
    withdraw(&state, texture_id).await;

    let error = bind_wardrobe_texture_to_profile(
        &state,
        user_id,
        &profile,
        texture_id,
        MinecraftTextureType::Skin,
    )
    .await
    .expect_err("a withdrawn texture must refuse a new bind");
    assert_eq!(error.kind(), TextureErrorKind::LibraryWithdrawn);
    assert!(
        minecraft_profile_texture_repo::find_by_profile_and_type(
            state.writer_db(),
            profile.id,
            MinecraftTextureType::Skin,
        )
        .await
        .expect("the slot should read")
        .is_none()
    );

    // Resubmission opens a fresh round and lifts the refusal.
    texture_library_round_repo::create_round(
        state.writer_db(),
        texture_id,
        MinecraftTextureLibraryRoundOrigin::UserSubmission,
        MinecraftTextureLibraryRoundStatus::Published,
        now(),
        Some(now()),
    )
    .await
    .expect("the resubmission round should insert");
    bind_wardrobe_texture_to_profile(
        &state,
        user_id,
        &profile,
        texture_id,
        MinecraftTextureType::Skin,
    )
    .await
    .expect("resubmission lifts the refusal");
}

/// The upload+bind path answers the same refusal for the same reason:
/// identical content reuses the withdrawn wardrobe row, so the verdict read
/// inside the binding transaction still applies.
#[tokio::test]
async fn an_upload_reusing_a_withdrawn_texture_refuses_the_bind() {
    let state = common::setup().await;
    let now = now();
    let owner = common::accounts::create_account(
        &state,
        "updbnd",
        "bind-owner@example.test",
        UserRole::User,
    )
    .await;
    let profile = minecraft_profile_repo::create(
        state.writer_db(),
        owner.id(),
        &'c'.to_string().repeat(32),
        "updbnd",
        MinecraftTextureModel::Default,
        "skin",
        now,
    )
    .await
    .expect("the profile should insert");

    // One PNG encoded once, staged twice with identical bytes: the second
    // upload fingerprints to the first wardrobe row.
    let mut png = Vec::new();
    image::RgbaImage::from_pixel(64, 64, image::Rgba([1, 2, 3, 255]))
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .expect("the fixture png should encode");
    let first = stage_upload(&state, owner.id(), "first", &png).await;
    withdraw(&state, first.id).await;

    let error = store_texture(
        &state,
        &profile,
        MinecraftTextureType::Skin,
        MinecraftTextureModel::Default,
        stage_source(&state, "second", &png).await,
    )
    .await
    .expect_err("re-uploading withdrawn content must refuse the bind");
    assert_eq!(error.kind(), TextureErrorKind::LibraryWithdrawn);
    assert!(
        minecraft_profile_texture_repo::find_by_profile_and_type(
            state.writer_db(),
            profile.id,
            MinecraftTextureType::Skin,
        )
        .await
        .expect("the slot should read")
        .is_none(),
        "the refusal keeps the slot empty"
    );
}

/// Stages an identical copy of `png` as a fresh upload source file.
async fn stage_source(state: &AppState, tag: &str, png: &[u8]) -> std::path::PathBuf {
    let source = std::path::Path::new(&state.config().server.temp_dir)
        .join(format!("{tag}.{}.source.png", uuid::Uuid::new_v4()));
    tokio::fs::write(&source, png)
        .await
        .expect("the source file should write");
    source
}

/// Uploads `png` as a wardrobe texture of `owner` without binding it.
async fn stage_upload(
    state: &AppState,
    owner_id: i64,
    tag: &str,
    png: &[u8],
) -> minecraft_texture_repo::TextureAsset {
    let source = stage_source(state, tag, png).await;
    store_wardrobe_texture(
        state,
        owner_id,
        MinecraftTextureType::Skin,
        MinecraftTextureModel::Default,
        None,
        source,
    )
    .await
    .expect("the wardrobe upload should store")
    .texture
}
