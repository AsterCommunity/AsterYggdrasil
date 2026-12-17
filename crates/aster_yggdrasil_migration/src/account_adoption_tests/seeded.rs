//! The adoption on the pre-adoption databases (`tmp/ygg-pre-adoption-db`, `MANIFEST.md`): ignored,
//! run by `scripts/check-seeded-adoption.sh` (the collision case with the `collision` variant),
//! which restores a copy and passes its URL in `YGG_SEEDED_DATABASE_URL`.

use sea_orm_migration::sea_orm::DatabaseBackend;

use super::database::{has_table, migrate, migrations_error, mysql_collation, recorded, scalar};
use super::state::{Before, ids, search_usernames};
use super::{FIRST, RESHAPE};
use crate::test_support::seeded_database;

/// MANIFEST §1: `(id, username after lowercasing, role, status, must_change_password, verified,
/// session_version before)`.
const ACCOUNTS: [(i64, &str, &str, &str, bool, bool, i64); 16] = [
    (1, "alice_admin", "admin", "active", false, true, 1),
    (2, "bobbuilder", "user", "active", false, true, 1),
    (3, "carolcrafts", "user", "active", false, true, 1),
    (4, "dave_miner", "user", "active", false, true, 1),
    (5, "nina_caps", "user", "active", false, true, 1),
    (6, "katefails", "user", "active", false, true, 1),
    (7, "leoreset", "user", "active", false, true, 1),
    (8, "miabanned", "user", "active", false, true, 1),
    (9, "quinnbounce", "user", "active", false, true, 1),
    (10, "frankpending", "user", "active", false, false, 1),
    (11, "ginaactivated", "user", "active", false, true, 2),
    (12, "evedisabled", "user", "disabled", false, true, 2),
    (13, "henrytemp", "user", "active", true, true, 1),
    (14, "ivyoperator", "operator", "active", false, true, 1),
    (15, "jacklinked", "user", "active", false, true, 1),
    (16, "oscarinvited", "user", "active", false, true, 1),
];

#[tokio::test]
#[ignore = "needs a restored pre-adoption database: scripts/check-seeded-adoption.sh"]
async fn seeded_database_adopts_every_manifest_fact() {
    let db = seeded_database().await;
    let before = Before::read(&db).await;
    assert_eq!(before.users.len(), ACCOUNTS.len(), "MANIFEST §1: 16 users");
    assert_eq!(
        ids(
            &db,
            "SELECT id FROM user_invitations WHERE status = 'pending' ORDER BY id"
        )
        .await,
        vec![3, 4, 5],
        "MANIFEST §10: three invitations await acceptance"
    );
    for (user, (id, lowercase, role, status, must_change, verified, version)) in
        before.users.iter().zip(ACCOUNTS)
    {
        assert_eq!(
            (
                user.id,
                user.username.to_ascii_lowercase().as_str(),
                user.role.as_str(),
                user.status.as_str(),
                user.must_change_password,
                user.verified,
                user.session_version
            ),
            (id, lowercase, role, status, must_change, verified, version),
            "the restored copy is the MANIFEST's"
        );
    }
    assert_eq!(before.linked.iter().copied().collect::<Vec<_>>(), vec![15]);

    migrate(&db)
        .await
        .unwrap_or_else(|error| panic!("{}", migrations_error(error).operator_detail()));

    assert!(recorded(&db, RESHAPE).await);
    // §1: ids, lowercased names, hashes, public ids, addresses, roles, status, flags, standing,
    // versions moved on by one, profiles; every key to an account (textures, bans, scopes,
    // tokens, passkey, identity) names the same account.
    before.assert_adopted(&db).await;
    let bob_display_name = scalar(
        &db,
        "SELECT COUNT(*) FROM account_profiles WHERE id = 2 AND display_name = 'Bob the Builder' \
         AND avatar_source = 'none'",
    )
    .await;
    assert_eq!(bob_display_name, 1, "§1: Bob's profile");
    assert_eq!(
        scalar(
            &db,
            "SELECT COUNT(*) FROM account_profiles WHERE display_name IS NOT NULL"
        )
        .await,
        1
    );
    // §2: the operator keeps exactly her three scopes.
    assert_eq!(
        ids(&db, "SELECT user_id FROM user_operator_scopes ORDER BY id").await,
        vec![14, 14, 14]
    );
    // §10: the legacy invitations are dropped (`assert_adopted`), and none of the pending ones
    // (#3, #4, #5) became a Forge invitation: they are void, and administrators send them again.
    assert_eq!(
        scalar(&db, "SELECT COUNT(*) FROM aster_forge_auth_invitations").await,
        0
    );
    // §3, §4: panel sessions and contact tokens are discarded: every one of them is unusable.
    for table in ["auth_sessions", "contact_verification_tokens"] {
        assert!(!has_table(&db, table).await, "{table} discarded");
    }
    // §16: on MySQL the names and addresses compare byte for byte now (Forge's account table).
    if db.get_database_backend() == DatabaseBackend::MySql {
        for column in ["username", "email"] {
            assert_eq!(
                mysql_collation(&db, aster_forge_auth::ACCOUNTS_TABLE, column).await,
                "utf8mb4_0900_bin"
            );
        }
    }
    // §16: the search runs over the lowercased names, through Forge.
    assert_eq!(search_usernames(&db, "Bob").await, vec![2]);
    assert_eq!(search_usernames(&db, "caps").await, vec![5]);
    // A second start changes nothing.
    migrate(&db).await.unwrap();
    before.assert_adopted(&db).await;
}

#[tokio::test]
#[ignore = "needs a restored collision database: scripts/check-seeded-adoption.sh <test> <backend> collision"]
async fn seeded_collision_database_is_refused_and_unchanged() {
    let db = seeded_database().await;
    let before = Before::read(&db).await;
    let sessions = scalar(&db, "SELECT COUNT(*) FROM auth_sessions").await;

    let error = migrations_error(migrate(&db).await.unwrap_err());

    let detail = error.operator_detail().to_string();
    for line in [
        r#""bobbuilder": account 2 "BobBuilder", account 17 "bobbuilder""#,
        r#""nina_caps": account 5 "NINA_Caps", account 18 "Nina_caps""#,
    ] {
        assert!(detail.contains(line), "§15: {line} in {detail}");
    }
    assert!(!recorded(&db, FIRST).await);
    assert_eq!(
        Before::read(&db).await.users,
        before.users,
        "§15: nothing renamed"
    );
    assert_eq!(
        scalar(&db, "SELECT COUNT(*) FROM auth_sessions").await,
        sessions
    );
    assert!(has_table(&db, "users").await && !has_table(&db, "account_profiles").await);
}

/// #174 on the pre-adoption databases: a username and a player name that differ only in case
/// from existing ones refuse the upgrade together, before any migration of the release runs,
/// and nothing changes, on MySQL too. MySQL's legacy columns compare without case, so their
/// unique indexes cannot hold such a pair; the test makes those two columns binary first, as a
/// database created with a binary collation would have them.
#[tokio::test]
#[ignore = "needs a restored pre-adoption database (scripts/check-seeded-adoption.sh) and the \
            product preflight hook (AsterForge#874)"]
async fn seeded_database_refuses_case_only_usernames_and_player_names_unchanged() {
    let db = seeded_database().await;
    super::player_names::hold_case_only_duplicates(&db).await;
    for sql in [
        "INSERT INTO users (id, public_uuid, username, email, password_hash, role, status, \
         session_version, email_verified_at, created_at, updated_at, must_change_password) \
         SELECT 1001, '000000001001400080000000000003e9', 'BOBBUILDER', 'bob.upper@example.org', \
         password_hash, role, status, session_version, email_verified_at, created_at, \
         updated_at, must_change_password FROM users WHERE id = 2",
        "INSERT INTO minecraft_profiles (id, user_id, uuid, name, texture_model, \
         uploadable_textures, created_at, updated_at) \
         SELECT 1001, 2, '000000000000000000000000000003e9', 'CaseTwin', 'default', \
         'skin,cape', created_at, updated_at FROM users WHERE id = 2",
        "INSERT INTO minecraft_profiles (id, user_id, uuid, name, texture_model, \
         uploadable_textures, created_at, updated_at) \
         SELECT 1002, 2, '000000000000000000000000000003ea', 'casetwin', 'default', \
         'skin,cape', created_at, updated_at FROM users WHERE id = 2",
    ] {
        sea_orm_migration::sea_orm::ConnectionTrait::execute_raw(
            &db,
            sea_orm_migration::sea_orm::Statement::from_string(db.get_database_backend(), sql),
        )
        .await
        .unwrap_or_else(|error| panic!("{sql}: {error}"));
    }
    let before = super::player_names::whole_database(&db).await;

    let detail = migrations_error(migrate(&db).await.unwrap_err())
        .operator_detail()
        .to_string();

    for expected in [
        r#""bobbuilder": account 2 "BobBuilder", account 1001 "BOBBUILDER""#,
        r#"minecraft_profiles scope []: id 1001 ("CaseTwin"), id 1002 ("casetwin")"#,
    ] {
        assert!(
            detail.contains(expected),
            "{expected} missing from {detail}"
        );
    }
    assert!(!recorded(&db, FIRST).await);
    assert_eq!(
        super::player_names::whole_database(&db).await,
        before,
        "nothing changed"
    );
}
