//! The adoption on the pre-adoption databases (`tmp/ygg-pre-adoption-db`, `MANIFEST.md`): ignored,
//! run by `scripts/check-seeded-account-adoption.sh`, which restores a copy and passes its URL in
//! `YGG_SEEDED_DATABASE_URL`.

use sea_orm_migration::sea_orm::{ConnectOptions, Database, DatabaseBackend, DatabaseConnection};

use super::database::{has_table, migrate, mysql_collation, recorded, scalar};
use super::state::{Before, ids, search_usernames};
use super::{FIRST, RESHAPE};

/// The variable holding the restored copy's URL.
const URL_VARIABLE: &str = "YGG_SEEDED_DATABASE_URL";

async fn connect() -> DatabaseConnection {
    let url = std::env::var(URL_VARIABLE)
        .unwrap_or_else(|_| panic!("{URL_VARIABLE} names the restored copy; see the script"));
    let mut options = ConnectOptions::new(url);
    // SQLite migrations need a single-connection writer; one connection suits every backend here.
    options.max_connections(1);
    Database::connect(options).await.unwrap()
}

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
#[ignore = "needs a restored pre-adoption database: scripts/check-seeded-account-adoption.sh"]
async fn seeded_database_adopts_every_manifest_fact() {
    let db = connect().await;
    let before = Before::read(&db).await;
    assert_eq!(before.users.len(), ACCOUNTS.len(), "MANIFEST §1: 16 users");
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
        .unwrap_or_else(|error| panic!("{}", error.operator_detail()));

    assert!(recorded(&db, RESHAPE).await);
    // §1: ids, lowercased names, hashes, public ids, addresses, roles, status, flags, standing,
    // versions moved on by one, profiles; every key to an account (textures, bans, invitations,
    // scopes, tokens, passkey, identity) names the same account.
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
    // §10: the accepted and revoked invitations stay (#1 still names account 16); the pending ones
    // (#3, #4, #5) are cleared by the adoption.
    assert_eq!(
        ids(&db, "SELECT id FROM user_invitations ORDER BY id").await,
        vec![1, 2]
    );
    assert_eq!(
        scalar(
            &db,
            "SELECT accepted_user_id FROM user_invitations WHERE id = 1"
        )
        .await,
        16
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
#[ignore = "needs a restored collision database: scripts/check-seeded-account-adoption.sh"]
async fn seeded_collision_database_is_refused_and_unchanged() {
    let db = connect().await;
    let before = Before::read(&db).await;
    let sessions = scalar(&db, "SELECT COUNT(*) FROM auth_sessions").await;

    let error = migrate(&db).await.unwrap_err();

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
