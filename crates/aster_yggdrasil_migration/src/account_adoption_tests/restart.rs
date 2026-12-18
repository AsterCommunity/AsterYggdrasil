//! A start after a crash between or inside the adoption migrations finishes the adoption with the
//! same result. On MySQL every DDL statement commits, so a crash leaves the earlier migrations
//! recorded and part of the current one applied; the next start runs the first one not recorded
//! from its beginning.

use aster_forge_db_migration::testing::ProductMigrationStop;
use sea_orm_migration::SchemaManager;

use super::database::{migrate, recorded};
use super::state::Before;
use super::upgrade::legacy_database;
use super::{DISCARD, FIRST, IDENTITIES, IMPORT, PROVIDERS, RESHAPE, SESSION_EXTRAS};
use crate::legacy_users;
use crate::m20261211_000004_reshape_users::{drop_username_search, fold_user_profiles};
use crate::test_support::migrate_until;

/// Each migration recorded on its own start, as after a crash between any two of them.
#[tokio::test]
async fn one_start_per_migration_ends_in_the_same_state() {
    let database = legacy_database("ygg_adoption_steps").await;
    let db = &database.db;
    let before = Before::read(db).await;
    for name in [
        FIRST,
        IMPORT,
        DISCARD,
        RESHAPE,
        SESSION_EXTRAS,
        IDENTITIES,
        PROVIDERS,
    ] {
        migrate_until(db, ProductMigrationStop::Through(name)).await;
        assert!(recorded(db, name).await, "{name} recorded");
    }
    before.assert_adopted(db).await;
    database.cleanup().await;
}

/// The import's copy committed but the migration was not recorded: the next start copies again.
#[tokio::test]
async fn an_import_that_committed_unrecorded_runs_again() {
    let database = legacy_database("ygg_adoption_import_again").await;
    let db = &database.db;
    let before = Before::read(db).await;
    migrate_until(db, ProductMigrationStop::Through(FIRST)).await;
    legacy_users::import()
        .run(&SchemaManager::new(db))
        .await
        .unwrap();
    assert!(!recorded(db, IMPORT).await);

    migrate(db).await.unwrap();

    before.assert_adopted(db).await;
    database.cleanup().await;
}

/// The reshape stopped after its first steps (the username search dropped, the profile columns
/// folded and `user_profiles` dropped): the next start continues from the catalog.
#[tokio::test]
async fn a_reshape_stopped_halfway_continues() {
    let database = legacy_database("ygg_adoption_reshape_again").await;
    let db = &database.db;
    let before = Before::read(db).await;
    migrate_until(db, ProductMigrationStop::Through(DISCARD)).await;
    let manager = SchemaManager::new(db);
    drop_username_search(&manager).await.unwrap();
    fold_user_profiles(&manager).await.unwrap();
    // A crash between the two again: the columns are there, `user_profiles` gone.
    fold_user_profiles(&manager).await.unwrap();
    assert!(!recorded(db, RESHAPE).await);

    migrate(db).await.unwrap();

    before.assert_adopted(db).await;
    database.cleanup().await;
}
