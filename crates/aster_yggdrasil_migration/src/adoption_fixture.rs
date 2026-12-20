//! Legacy rows, written in the shape the last release left them, before the adoption migrations.
//!
//! The synthetic fixtures of this crate's adoption tests and the application's upgrade tests
//! write the same shape, so the module is `pub` behind the `test-support` feature (the crate's
//! own tests reach it under `cfg(test)`). A fixture migrates a fresh database up to
//! [`FIRST_ADOPTION_MIGRATION`], writes these rows, and hands the database to the production
//! migration run.
#![expect(
    clippy::panic,
    clippy::expect_used,
    reason = "Test-only fixture rows behind the test-support feature (build.rs refuses a release-profile build with it): a write that fails must panic the seeding test with the offending table and error, and the clock is the system clock whose read cannot fail in a fixture."
)]

use sea_orm_migration::prelude::{Alias, Expr, Query};
use sea_orm_migration::sea_orm::{ConnectionTrait, DatabaseConnection};

/// The first adoption migration: a run stopped before it leaves the legacy shape a fixture
/// writes its rows into.
pub const FIRST_ADOPTION_MIGRATION: &str = "m20261211_000001_lowercase_usernames";

/// One legacy account to write.
pub struct NewUser {
    /// The legacy primary key; also drives the derived email and public id.
    pub id: i64,
    /// The legacy username, spelled as the legacy table stored it (mixed case included).
    pub username: &'static str,
    /// The legacy `role` value: `user`, `admin` or `operator`.
    pub role: &'static str,
    /// The legacy `status` value: `active` or `disabled`.
    pub status: &'static str,
    /// Whether the legacy address counts as verified.
    pub verified: bool,
    /// Whether the next sign-in must change the password.
    pub must_change_password: bool,
    /// The session version the legacy launcher tokens carry.
    pub session_version: i64,
    /// An address awaiting confirmation through the legacy activation flow.
    pub pending_email: Option<&'static str>,
}

impl NewUser {
    /// An active, verified user at session version 1.
    pub const fn new(id: i64, username: &'static str) -> Self {
        Self {
            id,
            username,
            role: "user",
            status: "active",
            verified: true,
            must_change_password: false,
            session_version: 1,
            pending_email: None,
        }
    }
}

/// A canonical public id for `id`: 32 lowercase hex digits, version 4, RFC 4122 variant.
pub fn public_uuid(id: i64) -> String {
    format!("{id:012x}4000a000{id:012x}")
}

/// The synthetic legacy accounts of the upgrade fixture: every state the legacy table can
/// hold (an admin, a plain user, an unverified account, a disabled one at session version 2,
/// a must-change-password account and an operator with a pending email).
pub fn upgrade_users() -> [NewUser; 6] {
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

/// Writes the complete upgrade fixture onto a database already in the legacy shape (a run
/// stopped before [`FIRST_ADOPTION_MIGRATION`]): the [`upgrade_users`], Bob's profile, and
/// the state around the accounts (an operator scope, a panel session, an activation token
/// and two invitations).
pub async fn write_upgrade_fixture(db: &DatabaseConnection) {
    for entry in upgrade_users() {
        user(db, &entry).await;
    }
    profile(db, 2, "Bob the Builder").await;
    around(db, 6, 3, 1).await;
}

/// Inserts one row of `values` into `table`.
async fn insert(db: &DatabaseConnection, table: &str, values: Vec<(&str, Expr)>) {
    let (columns, values): (Vec<_>, Vec<_>) = values.into_iter().unzip();
    let mut insert = Query::insert();
    insert
        .into_table(Alias::new(table))
        .columns(columns.into_iter().map(Alias::new))
        .values_panic(values);
    db.execute(&insert)
        .await
        .unwrap_or_else(|error| panic!("insert into {table}: {error}"));
}

/// Writes the legacy account.
pub async fn user(db: &DatabaseConnection, user: &NewUser) {
    let now = aster_forge_db::clock::Clock::new(std::sync::Arc::new(
        aster_forge_utils::time::SystemClock,
    ))
    .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
    .expect("the system clock should read");
    insert(
        db,
        "users",
        vec![
            ("id", Expr::val(user.id)),
            ("public_uuid", Expr::val(public_uuid(user.id))),
            ("username", Expr::val(user.username)),
            (
                "email",
                Expr::val(format!(
                    "{}.{}@example.org",
                    user.username.to_ascii_lowercase(),
                    user.id
                )),
            ),
            (
                "password_hash",
                Expr::val(format!(
                    "$argon2id$v=19$m=19456,t=2,p=1$c2FsdHNhbHQ$hash-of-{}",
                    user.id
                )),
            ),
            ("role", Expr::val(user.role)),
            ("status", Expr::val(user.status)),
            ("session_version", Expr::val(user.session_version)),
            ("email_verified_at", Expr::val(user.verified.then_some(now))),
            ("created_at", Expr::val(now)),
            ("updated_at", Expr::val(now)),
            ("pending_email", Expr::val(user.pending_email)),
            ("must_change_password", Expr::val(user.must_change_password)),
        ],
    )
    .await;
}

/// The legacy profile row of `user`.
pub async fn profile(db: &DatabaseConnection, user: i64, display_name: &str) {
    let now = aster_forge_db::clock::Clock::new(std::sync::Arc::new(
        aster_forge_utils::time::SystemClock,
    ))
    .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
    .expect("the system clock should read");
    insert(
        db,
        "user_profiles",
        vec![
            ("user_id", Expr::val(user)),
            ("display_name", Expr::val(display_name)),
            ("avatar_source", Expr::val("none")),
            ("avatar_version", Expr::val(0)),
            ("created_at", Expr::val(now)),
            ("updated_at", Expr::val(now)),
        ],
    )
    .await;
}

/// The legacy state around the accounts: an operator scope, a panel session, an activation
/// token and two invitations (one accepted, one pending).
pub async fn around(db: &DatabaseConnection, operator: i64, unverified: i64, admin: i64) {
    let now = aster_forge_db::clock::Clock::new(std::sync::Arc::new(
        aster_forge_utils::time::SystemClock,
    ))
    .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
    .expect("the system clock should read");
    insert(
        db,
        "user_operator_scopes",
        vec![
            ("user_id", Expr::val(operator)),
            (
                "scope",
                Expr::val("com.astercosm.yggdrasil.permission.admin.audit"),
            ),
            ("created_at", Expr::val(now)),
        ],
    )
    .await;
    insert(
        db,
        "auth_sessions",
        vec![
            ("id", Expr::val("session-1")),
            ("user_id", Expr::val(admin)),
            ("current_refresh_jti", Expr::val("jti-1")),
            ("refresh_expires_at", Expr::val(now)),
            ("created_at", Expr::val(now)),
            ("last_seen_at", Expr::val(now)),
        ],
    )
    .await;
    insert(
        db,
        "contact_verification_tokens",
        vec![
            ("user_id", Expr::val(unverified)),
            ("channel", Expr::val("email")),
            ("purpose", Expr::val("register_activation")),
            ("target", Expr::val("pending@example.org")),
            ("token_hash", Expr::val("a".repeat(64))),
            ("expires_at", Expr::val(now)),
            ("created_at", Expr::val(now)),
        ],
    )
    .await;
    for (id, status, accepted) in [(1_i64, "accepted", Some(operator)), (2, "pending", None)] {
        insert(
            db,
            "user_invitations",
            vec![
                ("id", Expr::val(id)),
                ("email", Expr::val(format!("invitee{id}@example.org"))),
                ("token_hash", Expr::val(id.to_string().repeat(64))),
                ("status", Expr::val(status)),
                ("invited_by", Expr::val(admin)),
                ("accepted_user_id", Expr::val(accepted)),
                ("expires_at", Expr::val(now)),
                ("created_at", Expr::val(now)),
                ("updated_at", Expr::val(now)),
            ],
        )
        .await;
    }
}

/// One legacy external sign-in provider to write.
pub struct NewProvider {
    /// The legacy primary key; also drives the derived key, client id and display name.
    pub id: i64,
    /// The legacy `provider_kind` value (for example `github` or `oauth2`).
    pub kind: &'static str,
    /// Whether the provider accepts sign-ins in the legacy build.
    pub enabled: bool,
    /// Whether a first sign-in may create the local account.
    pub auto_provision: bool,
    /// Whether a verified address may auto-link an existing account.
    pub auto_link: bool,
    /// The legacy plaintext client secret; `None` writes a NULL column.
    pub client_secret: Option<&'static str>,
    /// The claim naming the upstream subject; `None` leaves the legacy column NULL.
    pub subject_claim: Option<&'static str>,
}

/// Writes the legacy provider: client id `client-<id>`, the rest at the admin form's defaults.
pub async fn provider(db: &DatabaseConnection, provider: &NewProvider) {
    let now = aster_forge_db::clock::Clock::new(std::sync::Arc::new(
        aster_forge_utils::time::SystemClock,
    ))
    .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
    .expect("the system clock should read");
    insert(
        db,
        "external_auth_providers",
        vec![
            ("id", Expr::val(provider.id)),
            ("key", Expr::val(format!("provider-{}", provider.id))),
            (
                "display_name",
                Expr::val(format!("Provider {}", provider.id)),
            ),
            ("provider_kind", Expr::val(provider.kind)),
            ("protocol", Expr::val("oauth2")),
            ("options", Expr::val("{}")),
            ("client_id", Expr::val(format!("client-{}", provider.id))),
            ("client_secret", Expr::val(provider.client_secret)),
            ("scopes", Expr::val("openid email profile")),
            ("enabled", Expr::val(provider.enabled)),
            ("auto_provision_enabled", Expr::val(provider.auto_provision)),
            (
                "auto_link_verified_email_enabled",
                Expr::val(provider.auto_link),
            ),
            ("require_email_verified", Expr::val(true)),
            ("subject_claim", Expr::val(provider.subject_claim)),
            (
                "email_claim",
                Expr::val(provider.subject_claim.map(|_| "email")),
            ),
            ("created_at", Expr::val(now)),
            ("updated_at", Expr::val(now)),
        ],
    )
    .await;
}

/// Writes a legacy identity `id` linking `user` to `provider`, subject `subject-<id>`.
pub async fn identity(db: &DatabaseConnection, id: i64, user: i64, provider: i64) {
    let now = aster_forge_db::clock::Clock::new(std::sync::Arc::new(
        aster_forge_utils::time::SystemClock,
    ))
    .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
    .expect("the system clock should read");
    insert(
        db,
        "external_auth_identities",
        vec![
            ("id", Expr::val(id)),
            ("user_id", Expr::val(user)),
            ("provider_id", Expr::val(provider)),
            ("identity_namespace", Expr::val("https://github.com")),
            ("subject", Expr::val(format!("subject-{id}"))),
            (
                "email_snapshot",
                Expr::val(format!("linked{id}@example.org")),
            ),
            ("display_name_snapshot", Expr::val(format!("Linked {id}"))),
            ("created_at", Expr::val(now)),
            ("updated_at", Expr::val(now)),
            ("last_login_at", Expr::val(Some(now))),
        ],
    )
    .await;
}
