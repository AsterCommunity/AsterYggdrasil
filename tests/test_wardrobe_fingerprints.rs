//! Wardrobe entry uniqueness per owner and texture fingerprint, enforced by
//! `idx_wardrobe_items_user_fingerprint` on every database backend.
#![expect(
    clippy::indexing_slicing,
    reason = "Test-only code: assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]

mod common;

use aster_forge_api::NullablePatch;
use aster_yggdrasil::api::error_code::AsterErrorCode;
use aster_yggdrasil::db::repository::{
    account_profile_repo, minecraft_texture_repo, texture_blob_repo, wardrobe_item_repo,
};
use aster_yggdrasil::errors::AsterError;
use aster_yggdrasil::runtime::AppState;
use aster_yggdrasil::services::texture;
use aster_yggdrasil_model::types::user::UserRole;
use aster_yggdrasil_model::types::yggdrasil::{MinecraftTextureModel, MinecraftTextureType};
use common::row_locks::{DEADLINE, extra_connection, until_waiting};
use sea_orm::{ColumnTrait, DatabaseConnection, EntityTrait, PaginatorTrait, QueryFilter};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use tokio::time::timeout;

const HASH: &str = "f00df00df00df00df00df00df00df00df00df00df00df00df00df00df00df00d";

async fn owner(state: &AppState) -> i64 {
    common::accounts::create_account(state, "fp-owner", "fp-owner@example.test", UserRole::User)
        .await
        .id()
}

/// Collects `texture` in a transaction of its own on `db`, under the asset's lock as the
/// product collects it.
async fn collect(
    db: &DatabaseConnection,
    texture: &minecraft_texture_repo::TextureAsset,
    display_name: Option<&str>,
) -> wardrobe_item_repo::CollectOutcome {
    let clock = aster_yggdrasil::runtime::clock::system_clock();
    aster_forge_db::transaction::with_transaction(
        db,
        async |txn| -> aster_yggdrasil::errors::Result<wardrobe_item_repo::CollectOutcome> {
            let locked = minecraft_texture_repo::lock_by_id(txn, texture.id)
                .await?
                .expect("the asset exists");
            wardrobe_item_repo::collect_or_find_duplicate(txn, &locked, display_name, &clock).await
        },
    )
    .await
    .unwrap()
}

/// Creates a bare asset of the shared blob, outside any wardrobe.
async fn asset(
    state: &AppState,
    user_id: i64,
    model: MinecraftTextureModel,
) -> minecraft_texture_repo::TextureAsset {
    let now = aster_yggdrasil::runtime::clock::system_clock()
        .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
        .expect("the system clock should read");
    let blob = match texture_blob_repo::find_active_by_hash(state.writer_db(), HASH)
        .await
        .unwrap()
    {
        Some(blob) => blob,
        None => texture_blob_repo::create(
            state.writer_db(),
            texture_blob_repo::CreateTextureBlob {
                hash: HASH,
                storage_key: "f0/fingerprint.png",
                mime_type: "image/png",
                file_size: 1,
            },
            now,
        )
        .await
        .unwrap(),
    };
    aster_forge_db::transaction::with_transaction(state.writer_db(), async |txn| {
        minecraft_texture_repo::create(
            txn,
            minecraft_texture_repo::CreateMinecraftTexture {
                user_id,
                texture_type: MinecraftTextureType::Skin,
                blob_id: blob.id,
                width: 64,
                height: 64,
                texture_model: model,
            },
            now,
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
                state
                    .db_handles
                    .open_dedicated()
                    .await
                    .unwrap()
                    .expect("a server backend opens a dedicated connection")
            },
        );
    }
    connections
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
            wardrobe_item_repo::CollectOutcome::Collected { .. }
            | wardrobe_item_repo::CollectOutcome::Duplicate(_) => None,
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
    let now = aster_yggdrasil::runtime::clock::system_clock()
        .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
        .expect("the system clock should read");
    let state = common::setup().await;
    let user_id = owner(&state).await;
    let texture = asset(&state, user_id, MinecraftTextureModel::Default).await;
    wardrobe_item_repo::create(state.writer_db(), &texture, Some("Original"), now)
        .await
        .unwrap();

    let outcome = collect(state.writer_db(), &texture, Some("New")).await;
    match outcome {
        wardrobe_item_repo::CollectOutcome::Collected {
            entry,
            inserted: false,
        } => assert_eq!(entry.display_name.as_deref(), Some("Original")),
        other @ (wardrobe_item_repo::CollectOutcome::Collected { .. }
        | wardrobe_item_repo::CollectOutcome::Duplicate(_)) => {
            panic!("expected the existing entry, got {other:?}")
        }
    }

    // A second asset with the same fingerprint resolves to the named entry.
    let duplicate = asset(&state, user_id, MinecraftTextureModel::Default).await;
    match collect(state.writer_db(), &duplicate, None).await {
        wardrobe_item_repo::CollectOutcome::Duplicate(entry) => {
            assert_eq!(entry.texture_id, texture.id);
            assert_eq!(entry.display_name.as_deref(), Some("Original"));
        }
        other @ wardrobe_item_repo::CollectOutcome::Collected { .. } => {
            panic!("expected the duplicate's owner entry, got {other:?}")
        }
    }
    assert_eq!(entry_count(state.writer_db(), user_id).await, 1);

    // A strict insert for a duplicate fingerprint is a classified unique
    // violation, which publication retry loops key on.
    let error = wardrobe_item_repo::create(state.writer_db(), &duplicate, None, now)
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
    let now = aster_yggdrasil::runtime::clock::system_clock()
        .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
        .expect("the system clock should read");
    let state = common::setup().await;
    let user_id = owner(&state).await;
    let wide = asset(&state, user_id, MinecraftTextureModel::Default).await;
    let slim = asset(&state, user_id, MinecraftTextureModel::Slim).await;
    wardrobe_item_repo::create(state.writer_db(), &wide, Some("Wide"), now)
        .await
        .unwrap();
    wardrobe_item_repo::create(state.writer_db(), &slim, Some("Slim"), now)
        .await
        .unwrap();

    let error = texture::update_wardrobe_texture_metadata(
        &state,
        user_id,
        slim.id,
        NullablePatch::Absent,
        Some(MinecraftTextureModel::Default),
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
        NullablePatch::Absent,
        Some(MinecraftTextureModel::Slim),
    )
    .await
    .unwrap();
}

#[actix_web::test]
async fn model_change_moves_the_entry_fingerprint() {
    let now = aster_yggdrasil::runtime::clock::system_clock()
        .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
        .expect("the system clock should read");
    let state = common::setup().await;
    let user_id = owner(&state).await;
    let texture = asset(&state, user_id, MinecraftTextureModel::Default).await;
    wardrobe_item_repo::create(state.writer_db(), &texture, None, now)
        .await
        .unwrap();
    texture::update_wardrobe_texture_metadata(
        &state,
        user_id,
        texture.id,
        NullablePatch::Absent,
        Some(MinecraftTextureModel::Slim),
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

/// A state with two more connections to its database: one to hold the owner lock from inside a
/// transaction of its own, one to watch for lock waits. `None` on SQLite, whose writer lock
/// serializes these transactions before either touches the wardrobe, so the race the holder
/// stages cannot arise there.
async fn row_lock_fixture() -> Option<(AppState, DatabaseConnection, DatabaseConnection)> {
    let state = common::setup().await;
    if state.writer_db().get_database_backend() == sea_orm::DbBackend::Sqlite {
        return None;
    }
    let holder = extra_connection(&state).await;
    let probe = extra_connection(&state).await;
    Some((state, holder, probe))
}

/// A concurrent owner-level collection in flight on `holder`: it holds the owner's profile row
/// from its start until its commit, and collects `incoming` only once told to — after the test
/// has seen the call under test wait for the owner lock, so the insert cannot be what the wait
/// watches.
struct GatedCollection {
    collect_now: oneshot::Sender<()>,
    release: oneshot::Sender<()>,
    transaction: JoinHandle<aster_yggdrasil::errors::Result<()>>,
}

impl GatedCollection {
    async fn start(
        holder: DatabaseConnection,
        user_id: i64,
        incoming: minecraft_texture_repo::TextureAsset,
    ) -> Self {
        let (locked, is_locked) = oneshot::channel();
        let (collect_now, collect_gate) = oneshot::channel::<()>();
        let (release, released) = oneshot::channel::<()>();
        let transaction = tokio::spawn(async move {
            let clock = aster_yggdrasil::runtime::clock::system_clock();
            aster_forge_db::transaction::with_transaction(
                &holder,
                async move |txn| -> aster_yggdrasil::errors::Result<()> {
                    let _owner = account_profile_repo::lock_by_id(txn, user_id)
                        .await?
                        .expect("the owner exists");
                    locked.send(()).expect("the test waits for the lock");
                    collect_gate.await.expect("the test gates the collection");
                    let incoming = minecraft_texture_repo::lock_by_id(txn, incoming.id)
                        .await?
                        .expect("the incoming asset exists");
                    wardrobe_item_repo::collect_or_find_duplicate(txn, &incoming, None, &clock)
                        .await?;
                    released.await.expect("the test releases the lock");
                    Ok(())
                },
            )
            .await
        });
        timeout(DEADLINE, is_locked)
            .await
            .expect("the holder should take the lock in time")
            .expect("the holder reports the lock");
        Self {
            collect_now,
            release,
            transaction,
        }
    }

    /// Collects the gated asset and commits, letting the queued call under test proceed.
    async fn commit(self) {
        self.collect_now
            .send(())
            .expect("the holder waits for the gate");
        self.release.send(()).expect("the holder waits for release");
        timeout(DEADLINE, self.transaction)
            .await
            .expect("the holder should commit in time")
            .expect("the holder task should not panic")
            .expect("the holder transaction should commit");
    }
}

/// A model change queued behind a concurrent collection of the same owner waits for the owner
/// lock the collection holds instead of racing its insert at the `(user_id, fingerprint)` index
/// (#191): the database reports the change waiting while the collection still holds the owner
/// row, and only after the collection commits does the change see the taken fingerprint and fail
/// with the classified duplicate, its own update rolled back.
#[actix_web::test]
async fn a_model_change_waits_for_a_concurrent_collection_on_the_owner_lock() {
    let Some((state, holder, probe)) = row_lock_fixture().await else {
        return;
    };
    let user_id = owner(&state).await;
    let now = aster_yggdrasil::runtime::clock::system_clock()
        .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
        .expect("the system clock should read");
    let moved = asset(&state, user_id, MinecraftTextureModel::Default).await;
    let incoming = asset(&state, user_id, MinecraftTextureModel::Slim).await;
    let moved_id = moved.id;
    let incoming_id = incoming.id;
    wardrobe_item_repo::create(state.writer_db(), &moved, None, now)
        .await
        .unwrap();

    let collection = GatedCollection::start(holder, user_id, incoming.clone()).await;
    let update = tokio::spawn({
        let state = state.clone();
        async move {
            texture::update_wardrobe_texture_metadata(
                &state,
                user_id,
                moved_id,
                NullablePatch::Absent,
                Some(MinecraftTextureModel::Slim),
            )
            .await
        }
    });
    until_waiting(&probe, 1).await;
    collection.commit().await;

    let error = timeout(DEADLINE, update)
        .await
        .expect("the update should finish once the lock is released")
        .expect("the update task should not panic")
        .expect_err("the collection took the requested fingerprint first");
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
    // The rejected change rolled back: the asset keeps its model.
    let unchanged = minecraft_texture_repo::find_by_id(state.writer_db(), moved_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(unchanged.texture_model, MinecraftTextureModel::Default);
    // The collection committed: the slim fingerprint is the incoming asset's, and collecting
    // another slim asset of the owner resolves to it.
    assert!(
        wardrobe_item_repo::find_by_texture(state.writer_db(), incoming_id)
            .await
            .unwrap()
            .is_some()
    );
    let third = asset(&state, user_id, MinecraftTextureModel::Slim).await;
    match collect(state.writer_db(), &third, None).await {
        wardrobe_item_repo::CollectOutcome::Duplicate(entry) => {
            assert_eq!(entry.texture_id, incoming_id);
        }
        other => panic!("expected the collection's entry, got {other:?}"),
    }
}
