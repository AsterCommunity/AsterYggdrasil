//! The clock is read under the row lock a decision rests on (AsterForge's D1 rule), on the
//! backends that lock rows: a transaction on its own connection holds the row, the call under
//! test blocks on it, the clock moves while the database reports the call waiting, and the
//! value written and the decision taken are the reading after the wait. SQLite serializes
//! writers instead of locking rows; its versions are the unit tests beside the services.

mod common;

use std::time::Duration;

use aster_forge_db::clock::{Clock, WaitBound};
use aster_forge_db::transaction::with_transaction;
use aster_forge_utils::time::ManualClock;
use aster_yggdrasil::api::error_code::AsterErrorCode;
use aster_yggdrasil::db::repository::{minecraft_texture_repo, texture_blob_repo, user_ban_repo};
use aster_yggdrasil::errors::Result;
use aster_yggdrasil::runtime::AppState;
use aster_yggdrasil::services::texture::{delete_wardrobe_texture, store_wardrobe_texture};
use aster_yggdrasil::services::user::ban::{
    CreateUserBanInput, UserBanInfo, create_user_ban, revoke_user_ban,
};
use aster_yggdrasil::types::permission::capability;
use aster_yggdrasil::types::user::{UserBanStatus, UserRole};
use aster_yggdrasil::types::yggdrasil::{
    MinecraftTextureModel, MinecraftTextureType, MinecraftTextureVisibility,
};
use chrono::{DateTime, Utc};
use sea_orm::{ConnectionTrait, DatabaseConnection, DbBackend, Statement};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use tokio::time::timeout;

/// How long any step may take before the test fails instead of hanging.
const DEADLINE: Duration = Duration::from_secs(30);

/// A state on a manual clock, with two more connections to its database: one to hold row
/// locks, one to watch for lock waits. `None` on SQLite.
struct Fixture {
    state: AppState,
    manual: ManualClock,
    holder: DatabaseConnection,
    probe: DatabaseConnection,
}

async fn fixture() -> Option<Fixture> {
    // Whole seconds: every backend stores them exactly.
    let start = aster_yggdrasil::runtime::clock::system_clock()
        .now_unlocked(WaitBound::NoLock)
        .expect("the system clock should read");
    let manual = ManualClock::new(
        DateTime::from_timestamp(start.timestamp(), 0).expect("a current time is representable"),
    );
    let state = common::setup_with_clock(
        &manual,
        aster_forge_mail::testing::MemoryMailSender::default().sender(),
    )
    .await;
    if state.writer_db().get_database_backend() == DbBackend::Sqlite {
        return None;
    }
    let url = state
        .config()
        .database
        .url
        .as_ref()
        .and_then(|url| url.as_url())
        .expect("the test configuration holds the database URL")
        .to_owned();
    let holder = common::database::open_writer(&url).await.writer().clone();
    let probe = common::database::open_writer(&url).await.writer().clone();
    Some(Fixture {
        state,
        manual,
        holder,
        probe,
    })
}

/// The manual clock's current reading, through Forge's clock as the code under test reads it.
fn reading(manual: &ManualClock) -> DateTime<Utc> {
    Clock::new(std::sync::Arc::new(manual.clone()))
        .now_unlocked(WaitBound::NoLock)
        .expect("the manual clock should read")
}

/// A transaction on the holder connection that keeps a row locked until [`Self::commit`].
struct HeldRow {
    release: oneshot::Sender<()>,
    transaction: JoinHandle<Result<()>>,
}

impl HeldRow {
    /// Locks ban `id` the way the ban service does.
    async fn ban(holder: DatabaseConnection, id: i64) -> Self {
        let (locked, is_locked) = oneshot::channel();
        let (release, released) = oneshot::channel::<()>();
        let transaction = tokio::spawn(async move {
            with_transaction(&holder, async move |txn| -> Result<()> {
                let _ban = user_ban_repo::find_by_id_locked(txn, id)
                    .await?
                    .expect("the ban exists");
                locked.send(()).expect("the test waits for the lock");
                released.await.expect("the test releases the lock");
                Ok(())
            })
            .await
        });
        Self::locked(is_locked, release, transaction).await
    }

    /// Locks texture asset `id` the way texture deletion does.
    async fn texture(holder: DatabaseConnection, id: i64) -> Self {
        let (locked, is_locked) = oneshot::channel();
        let (release, released) = oneshot::channel::<()>();
        let transaction = tokio::spawn(async move {
            with_transaction(&holder, async move |txn| -> Result<()> {
                let _texture = minecraft_texture_repo::lock_by_id(txn, id)
                    .await?
                    .expect("the texture exists");
                locked.send(()).expect("the test waits for the lock");
                released.await.expect("the test releases the lock");
                Ok(())
            })
            .await
        });
        Self::locked(is_locked, release, transaction).await
    }

    async fn locked(
        is_locked: oneshot::Receiver<()>,
        release: oneshot::Sender<()>,
        transaction: JoinHandle<Result<()>>,
    ) -> Self {
        timeout(DEADLINE, is_locked)
            .await
            .expect("the holder should take the lock in time")
            .expect("the holder reports the lock");
        Self {
            release,
            transaction,
        }
    }

    async fn commit(self) {
        self.release.send(()).expect("the holder waits for release");
        timeout(DEADLINE, self.transaction)
            .await
            .expect("the holder should commit in time")
            .expect("the holder task should not panic")
            .expect("the holder transaction should commit");
    }
}

/// Returns once another transaction in the test's own database waits for a lock, as the
/// database itself reports it.
async fn until_a_transaction_waits(probe: &DatabaseConnection) {
    let backend = probe.get_database_backend();
    let sql = match backend {
        // A row lock waiter waits on the holder's transaction id: an ungranted lock.
        DbBackend::Postgres => {
            "SELECT COUNT(*) FROM pg_locks l \
             JOIN pg_stat_activity a ON a.pid = l.pid \
             WHERE NOT l.granted AND a.datname = current_database()"
        }
        DbBackend::MySql => {
            "SELECT COUNT(*) FROM performance_schema.data_lock_waits w \
             JOIN performance_schema.data_locks l \
               ON l.ENGINE_LOCK_ID = w.REQUESTING_ENGINE_LOCK_ID \
             WHERE l.OBJECT_SCHEMA = DATABASE()"
        }
        other => panic!("{other:?} does not lock rows"),
    };
    timeout(DEADLINE, async {
        loop {
            let waiting: i64 = probe
                .query_one_raw(Statement::from_string(backend, sql))
                .await
                .expect("the lock wait view should be readable")
                .expect("a count returns a row")
                .try_get_by_index(0)
                .expect("the count is an integer");
            if waiting > 0 {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the call under test should wait for the held row");
}

async fn ban_accounts(state: &AppState) -> (i64, i64) {
    let admin = common::accounts::create_account(
        state,
        "lock-admin",
        "lock-admin@example.test",
        UserRole::Admin,
    )
    .await;
    let target = common::accounts::create_account(
        state,
        "lock-target",
        "lock-target@example.test",
        UserRole::User,
    )
    .await;
    (admin.id(), target.id())
}

async fn ban(
    state: &AppState,
    admin: i64,
    target: i64,
    starts_at: DateTime<Utc>,
    expires_at: Option<DateTime<Utc>>,
) -> UserBanInfo {
    create_user_ban(
        state,
        admin,
        CreateUserBanInput {
            target_user_id: target,
            scopes: vec![capability::texture::UPLOAD],
            reason: "clock boundary".to_string(),
            public_reason: None,
            admin_note: None,
            starts_at: Some(starts_at),
            expires_at,
        },
    )
    .await
    .expect("the ban should be created")
}

/// Revokes `ban_id` while the holder has the ban locked, setting the clock to `during_wait`
/// once the database reports the revocation waiting.
async fn revoke_after_a_wait(
    fixture: Fixture,
    admin: i64,
    ban_id: i64,
    during_wait: DateTime<Utc>,
) -> (AppState, Result<UserBanInfo>) {
    let Fixture {
        state,
        manual,
        holder,
        probe,
    } = fixture;
    let held = HeldRow::ban(holder, ban_id).await;
    let revocation = tokio::spawn({
        let state = state.clone();
        async move { revoke_user_ban(&state, admin, ban_id, None).await }
    });
    until_a_transaction_waits(&probe).await;
    manual.set(during_wait);
    held.commit().await;
    let revoked = timeout(DEADLINE, revocation)
        .await
        .expect("the revocation should finish once the lock is released")
        .expect("the revocation task should not panic");
    (state, revoked)
}

/// A ban that starts while the revocation waits is effective under the lock: it is revoked,
/// dated by the reading after the wait.
#[tokio::test]
async fn a_ban_starting_during_the_lock_wait_is_revoked() {
    let Some(fixture) = fixture().await else {
        return;
    };
    let (admin, target) = ban_accounts(&fixture.state).await;
    let starts_at = reading(&fixture.manual) + chrono::Duration::minutes(1);
    let created = ban(&fixture.state, admin, target, starts_at, None).await;
    assert!(!created.effective);

    let (_state, revoked) = revoke_after_a_wait(fixture, admin, created.id, starts_at).await;
    let revoked = revoked.expect("the ban started under the lock, so it is revocable");
    assert_eq!(revoked.status, UserBanStatus::Revoked);
    assert_eq!(revoked.revoked_at, Some(starts_at));
    assert_eq!(revoked.updated_at, starts_at);
}

/// A ban that expires while the revocation waits is no longer effective under the lock: the
/// revocation is refused and the row is untouched.
#[tokio::test]
async fn a_ban_expiring_during_the_lock_wait_is_not_revoked() {
    let Some(fixture) = fixture().await else {
        return;
    };
    let (admin, target) = ban_accounts(&fixture.state).await;
    let now = reading(&fixture.manual);
    let expires_at = now + chrono::Duration::minutes(1);
    let created = ban(
        &fixture.state,
        admin,
        target,
        now - chrono::Duration::minutes(1),
        Some(expires_at),
    )
    .await;
    assert!(created.effective);

    let (state, refused) = revoke_after_a_wait(fixture, admin, created.id, expires_at).await;
    let error = refused.expect_err("the ban expired under the lock");
    assert_eq!(error.api_error_code(), AsterErrorCode::UserBanNotActive);
    let row = user_ban_repo::find_by_id(state.writer_db(), created.id)
        .await
        .expect("the ban should read")
        .expect("the ban exists");
    assert_eq!(row.status, UserBanStatus::Active);
    assert_eq!(row.revoked_at, None);
}

/// Stores the test skin as a wardrobe texture of `owner` with `model`.
async fn upload(
    state: &AppState,
    owner: i64,
    model: MinecraftTextureModel,
) -> minecraft_texture_repo::TextureAsset {
    let mut png = Vec::new();
    image::RgbaImage::from_pixel(64, 64, image::Rgba([90, 60, 30, 255]))
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .expect("the test png should encode");
    let source = std::path::Path::new(&state.config().server.temp_dir)
        .join(format!("{}.source.png", uuid::Uuid::new_v4()));
    tokio::fs::write(&source, png)
        .await
        .expect("the source file should write");
    store_wardrobe_texture(
        state,
        owner,
        MinecraftTextureType::Skin,
        model,
        MinecraftTextureVisibility::Private,
        None,
        source,
    )
    .await
    .expect("the texture should store")
    .texture
}

/// A deletion that waits for the asset's lock dates the blob reference it releases with the
/// reading after the wait. The blob is shared by a second asset, so it survives the commit
/// (a last reference would be cleaned up after it) and its row shows the stamp:
/// `decrement_ref_count` writes the same reading to `updated_at` and, on a last reference, to
/// `cleanup_pending_since`.
#[tokio::test]
async fn a_deletion_dates_the_released_blob_reference_after_its_lock_wait() {
    let Some(Fixture {
        state,
        manual,
        holder,
        probe,
    }) = fixture().await
    else {
        return;
    };
    let owner = common::accounts::create_account(
        &state,
        "lock-owner",
        "lock-owner@example.test",
        UserRole::User,
    )
    .await
    .id();
    let deleted = upload(&state, owner, MinecraftTextureModel::Default).await;
    let kept = upload(&state, owner, MinecraftTextureModel::Slim).await;
    assert_ne!(deleted.texture.id, kept.texture.id);
    assert_eq!(deleted.blob.id, kept.blob.id, "one content, one blob");
    let blob_id = deleted.blob.id;

    let held = HeldRow::texture(holder, deleted.texture.id).await;
    let deletion = tokio::spawn({
        let state = state.clone();
        let texture_id = deleted.texture.id;
        async move { delete_wardrobe_texture(&state, owner, texture_id).await }
    });
    until_a_transaction_waits(&probe).await;
    let after_wait = reading(&manual) + chrono::Duration::minutes(5);
    manual.set(after_wait);
    held.commit().await;
    timeout(DEADLINE, deletion)
        .await
        .expect("the deletion should finish once the lock is released")
        .expect("the deletion task should not panic")
        .expect("the wardrobe texture should be deletable");

    let blob = texture_blob_repo::find_by_id(state.writer_db(), blob_id)
        .await
        .expect("the blob should read")
        .expect("the kept asset still references the blob");
    assert_eq!(blob.ref_count, 1);
    assert_eq!(blob.updated_at, after_wait);
    assert_eq!(blob.cleanup_pending_since, None);
}
