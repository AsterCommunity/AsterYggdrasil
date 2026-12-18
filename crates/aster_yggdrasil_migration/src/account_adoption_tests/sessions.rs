//! The legacy launcher tokens end at the upgrade, and the session extras tables follow Forge's
//! session table.

use std::sync::Arc;

use aster_forge_auth::sessions::{SessionTokens, Sessions};
use aster_forge_auth::tokens::{JwtDomain, JwtKey, JwtLeeway, JwtVerifier};
use sea_orm_migration::prelude::*;
use sea_orm_migration::sea_orm::ConnectionTrait;

use super::database::{has_table, migrate, scalar};
use super::upgrade::legacy_database;

/// A legacy launcher token of `user`, issued and expiring now (its state does not matter: every token goes).
async fn launcher_token(db: &impl ConnectionTrait, user: i64) {
    let now = aster_forge_db::clock::Clock::new(std::sync::Arc::new(
        aster_forge_utils::time::SystemClock,
    ))
    .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
    .expect("the system clock should read");
    let mut insert = Query::insert();
    insert
        .into_table(Alias::new("yggdrasil_tokens"))
        .columns(
            [
                "user_id",
                "access_token_hash",
                "client_token",
                "issued_at",
                "expires_at",
            ]
            .map(Alias::new),
        )
        .values_panic([
            Expr::val(user),
            Expr::val("a".repeat(64)),
            Expr::val("seed-client"),
            Expr::val(now),
            Expr::val(now),
        ]);
    db.execute(&insert).await.unwrap();
}

/// The session tokens of a store: any valid key and domain.
fn session_tokens() -> SessionTokens {
    SessionTokens::new(JwtVerifier::new(
        JwtKey::hmac([7_u8; 32]).unwrap(),
        JwtDomain::new("aster-yggdrasil", "aster-yggdrasil-panel").unwrap(),
        JwtLeeway::secs::<0>(),
        Arc::new(aster_forge_utils::time::SystemClock),
    ))
    .unwrap()
}

#[tokio::test]
async fn launcher_tokens_end_and_the_extras_follow_their_sessions() {
    let database = legacy_database("ygg_adoption_sessions").await;
    let db = &database.db;
    launcher_token(db, 2).await;
    assert_eq!(scalar(db, "SELECT COUNT(*) FROM yggdrasil_tokens").await, 1);

    let ready = migrate(db).await.unwrap();

    // MANIFEST §5's reset rule: no legacy launcher token survives, valid or not.
    assert!(!has_table(db, "yggdrasil_tokens").await);
    assert!(has_table(db, "auth_session_extras").await);
    assert!(has_table(db, "yggdrasil_session_extras").await);
    // Forge refuses to connect its session store when a key into its session table does not
    // delete with the session: both extras tables cascade.
    Sessions::connect(&ready, session_tokens())
        .await
        .expect("every key into the session table cascades");

    database.cleanup().await;
}
