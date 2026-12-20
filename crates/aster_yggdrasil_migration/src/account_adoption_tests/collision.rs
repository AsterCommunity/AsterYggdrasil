//! Usernames that differ only in case refuse the upgrade, every one listed, nothing changed.

use aster_forge_db_migration::testing::ProductMigrationStop;
use sea_orm_migration::sea_orm::DatabaseBackend;

use super::database::{Database, has_table, migrate, migrations_error, recorded};
use super::state::Before;
use super::{FIRST, IMPORT};
use crate::adoption_fixture::{self, NewUser};
use crate::m20261211_000001_lowercase_usernames::CollisionGroup;
use crate::test_support::migrate_until;

#[test]
fn a_group_names_every_account_with_its_stored_name_escaped() {
    let group = CollisionGroup {
        lowercase: "alice".to_owned(),
        accounts: vec![(1, "Alice".to_owned()), (7, "aLiCe\n".to_owned())],
    };
    assert_eq!(
        group.to_string(),
        r#""alice": account 1 "Alice", account 7 "aLiCe\n""#
    );
}

#[tokio::test]
async fn names_differing_only_in_case_are_refused_and_nothing_changes() {
    let database = Database::new("ygg_adoption_collision").await;
    let db = &database.db;
    if database.backend() == DatabaseBackend::MySql {
        // MySQL's legacy collation is case-insensitive: its unique index never held such names.
        database.cleanup().await;
        return;
    }
    migrate_until(db, ProductMigrationStop::Before(FIRST)).await;
    for user in [
        NewUser::new(1, "Alice"),
        NewUser::new(2, "dave_miner"),
        NewUser::new(3, "alice"),
        NewUser::new(4, "NINA_Caps"),
        NewUser::new(5, "Nina_caps"),
        NewUser::new(6, "ALICE"),
    ] {
        adoption_fixture::user(db, &user).await;
    }
    adoption_fixture::around(db, 2, 2, 1).await;
    let before = Before::read(db).await;

    let error = migrations_error(migrate(db).await.unwrap_err());

    let detail = error.operator_detail().to_string();
    for line in [
        r#""alice": account 1 "Alice", account 3 "alice", account 6 "ALICE""#,
        r#""nina_caps": account 4 "NINA_Caps", account 5 "Nina_caps""#,
    ] {
        assert!(detail.contains(line), "{line} in {detail}");
    }
    assert!(
        detail.contains("2 groups of usernames differ only in case"),
        "{detail}"
    );
    assert!(!detail.contains("dave_miner"), "{detail}");
    assert!(!recorded(db, FIRST).await && !recorded(db, IMPORT).await);
    assert_eq!(
        Before::read(db).await.users,
        before.users,
        "no name changed"
    );
    for table in [
        "auth_sessions",
        "contact_verification_tokens",
        "user_profiles",
    ] {
        assert!(has_table(db, table).await, "{table} stays");
    }
    database.cleanup().await;
}
