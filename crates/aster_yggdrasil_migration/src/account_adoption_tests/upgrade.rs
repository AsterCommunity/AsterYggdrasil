//! A normal upgrade keeps every account, id, public id, role, key, password hash and address.

use aster_forge_db_migration::testing::ProductMigrationStop;
use sea_orm_migration::sea_orm::DatabaseBackend;

use super::database::{Database, migrate, migrate_until, mysql_collation, recorded, scalar};
use super::legacy::{self, NewUser};
use super::state::{Before, ids, search_usernames};
use super::{FIRST, RESHAPE};

/// The synthetic legacy accounts: every state the legacy table can hold.
pub(super) fn users() -> [NewUser; 6] {
    [
        NewUser {
            role: "admin",
            ..NewUser::new(1, "Alice_Admin")
        },
        NewUser::new(2, "BobBuilder"),
        NewUser {
            verified: false,
            ..NewUser::new(3, "FrankPending")
        },
        NewUser {
            status: "disabled",
            session_version: 2,
            ..NewUser::new(4, "EveDisabled")
        },
        NewUser {
            must_change_password: true,
            ..NewUser::new(5, "henry_temp")
        },
        NewUser {
            role: "operator",
            pending_email: Some("ivy.new@example.org"),
            ..NewUser::new(6, "IvyOperator")
        },
    ]
}

/// The legacy database of [`users`], with a profile for Bob and the state around the accounts,
/// migrated up to the adoption.
pub(super) async fn legacy_database(prefix: &str) -> Database {
    let database = Database::new(prefix).await;
    migrate_until(&database.db, ProductMigrationStop::Before(FIRST)).await;
    for user in users() {
        legacy::user(&database.db, &user).await;
    }
    legacy::profile(&database.db, 2, "Bob the Builder").await;
    legacy::around(&database.db, 6, 3, 1).await;
    database
}

#[tokio::test]
async fn an_upgrade_keeps_every_account_and_every_key_to_it() {
    let database = legacy_database("ygg_adoption_upgrade").await;
    let db = &database.db;
    let before = Before::read(db).await;
    assert_eq!(before.users.len(), 6);

    migrate(db).await.unwrap();

    before.assert_adopted(db).await;
    assert!(recorded(db, RESHAPE).await);
    // The accepted invitation stays and still names its account; the pending one is gone.
    assert_eq!(
        ids(db, "SELECT id FROM user_invitations ORDER BY id").await,
        vec![1]
    );
    assert_eq!(
        scalar(
            db,
            "SELECT accepted_user_id FROM user_invitations WHERE id = 1"
        )
        .await,
        6
    );
    assert_eq!(
        ids(db, "SELECT user_id FROM user_operator_scopes").await,
        vec![6]
    );
    // The username search is Forge's now, over the lowercased names.
    assert_eq!(search_usernames(db, "BOB").await, vec![2]);
    assert_eq!(search_usernames(db, "_").await, vec![1, 5]);
    // A second start changes nothing.
    migrate(db).await.unwrap();
    before.assert_adopted(db).await;
    database.cleanup().await;
}

/// On MySQL the legacy username and address become byte-exact before the import, and the account
/// table's are byte-exact by Forge; the other backends compare bytes already.
#[tokio::test]
async fn the_username_and_address_compare_byte_for_byte() {
    let database = legacy_database("ygg_adoption_bytes").await;
    let db = &database.db;
    if database.backend() == DatabaseBackend::MySql {
        for column in ["username", "email"] {
            assert_eq!(
                mysql_collation(db, "users", column).await,
                "utf8mb4_0900_ai_ci"
            );
        }
    }
    migrate_until(db, ProductMigrationStop::Through(FIRST)).await;
    if database.backend() == DatabaseBackend::MySql {
        for column in ["username", "email"] {
            assert_eq!(
                mysql_collation(db, "users", column).await,
                "utf8mb4_0900_bin"
            );
        }
    }
    assert_eq!(
        ids(db, "SELECT id FROM users WHERE username = 'bobbuilder'").await,
        vec![2]
    );
    assert_eq!(
        ids(db, "SELECT id FROM users WHERE username = 'BobBuilder'").await,
        Vec::<i64>::new(),
        "the old spelling no longer matches"
    );
    migrate(db).await.unwrap();
    if database.backend() == DatabaseBackend::MySql {
        for column in ["username", "email"] {
            assert_eq!(
                mysql_collation(db, aster_forge_auth::ACCOUNTS_TABLE, column).await,
                "utf8mb4_0900_bin"
            );
        }
    }
    database.cleanup().await;
}

/// On SQLite the search table follows the lowercasing until the reshape drops it.
#[tokio::test]
async fn the_sqlite_search_table_follows_the_lowercasing() {
    let database = legacy_database("ygg_adoption_fts").await;
    let db = &database.db;
    if database.backend() != DatabaseBackend::Sqlite {
        database.cleanup().await;
        return;
    }
    migrate_until(db, ProductMigrationStop::Through(FIRST)).await;
    assert_eq!(
        ids(
            db,
            "SELECT rowid FROM users_search_fts WHERE username = 'alice_admin'"
        )
        .await,
        vec![1]
    );
    assert_eq!(
        scalar(
            db,
            "SELECT COUNT(*) FROM users_search_fts WHERE username <> LOWER(username)"
        )
        .await,
        0
    );
    database.cleanup().await;
}
