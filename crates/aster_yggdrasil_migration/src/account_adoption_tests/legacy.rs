//! Legacy rows, written in the shape the last release left them, before the adoption migrations.

use sea_orm_migration::prelude::{Alias, Expr, Query};
use sea_orm_migration::sea_orm::{ConnectionTrait, DatabaseConnection};

/// One legacy account to write.
pub(super) struct NewUser {
    pub(super) id: i64,
    pub(super) username: &'static str,
    pub(super) role: &'static str,
    pub(super) status: &'static str,
    pub(super) verified: bool,
    pub(super) must_change_password: bool,
    pub(super) session_version: i64,
    pub(super) pending_email: Option<&'static str>,
}

impl NewUser {
    /// An active, verified user at session version 1.
    pub(super) const fn new(id: i64, username: &'static str) -> Self {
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
pub(super) fn public_uuid(id: i64) -> String {
    format!("{id:012x}4000a000{id:012x}")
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
pub(super) async fn user(db: &DatabaseConnection, user: &NewUser) {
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
pub(super) async fn profile(db: &DatabaseConnection, user: i64, display_name: &str) {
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
pub(super) async fn around(db: &DatabaseConnection, operator: i64, unverified: i64, admin: i64) {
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
pub(super) struct NewProvider {
    pub(super) id: i64,
    pub(super) kind: &'static str,
    pub(super) enabled: bool,
    pub(super) auto_provision: bool,
    pub(super) auto_link: bool,
    pub(super) client_secret: Option<&'static str>,
    pub(super) subject_claim: Option<&'static str>,
}

/// Writes the legacy provider: client id `client-<id>`, the rest at the admin form's defaults.
pub(super) async fn provider(db: &DatabaseConnection, provider: &NewProvider) {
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
pub(super) async fn identity(db: &DatabaseConnection, id: i64, user: i64, provider: i64) {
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
