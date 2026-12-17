//! The operator scopes an upgrade removes: operators no longer receive the settings scope.

use sea_orm_migration::sea_orm::{ConnectionTrait as _, Statement};

use super::database::migrate;
use super::upgrade::legacy_database;

/// The settings operator scope is gone after the upgrade: the operator holding it keeps every
/// other scope.
#[tokio::test]
async fn the_settings_operator_scope_is_removed_and_the_others_kept() {
    let database = legacy_database("ygg_adoption_settings_scope").await;
    let db = &database.db;
    // User 6 is the legacy fixture's operator, which holds the audit scope.
    db.execute_raw(Statement::from_string(
        db.get_database_backend(),
        "INSERT INTO user_operator_scopes (user_id, scope, created_at) VALUES \
         (6, 'com.astercosm.yggdrasil.permission.admin.settings', '2026-12-01 00:00:00')",
    ))
    .await
    .unwrap();

    migrate(db).await.unwrap();

    let scopes: Vec<String> = db
        .query_all_raw(Statement::from_string(
            db.get_database_backend(),
            "SELECT scope FROM user_operator_scopes WHERE user_id = 6 ORDER BY scope",
        ))
        .await
        .unwrap()
        .iter()
        .map(|row| row.try_get_by_index(0).unwrap())
        .collect();
    assert_eq!(scopes, ["com.astercosm.yggdrasil.permission.admin.audit"]);
    database.cleanup().await;
}
