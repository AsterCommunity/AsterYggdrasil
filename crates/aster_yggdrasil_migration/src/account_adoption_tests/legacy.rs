//! Legacy rows, written in the shape the last release left them, before the adoption migrations.

use sea_orm_migration::prelude::{Alias, Expr, Query, SimpleExpr};
use sea_orm_migration::sea_orm::prelude::ChronoUtc;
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

/// Inserts `statement`'s row.
async fn insert(db: &DatabaseConnection, table: &str, values: Vec<(&str, SimpleExpr)>) {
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
    let now = ChronoUtc::now();
    insert(
        db,
        "users",
        vec![
            ("id", Expr::val(user.id).into()),
            ("public_uuid", Expr::val(public_uuid(user.id)).into()),
            ("username", Expr::val(user.username).into()),
            (
                "email",
                Expr::val(format!(
                    "{}.{}@example.org",
                    user.username.to_ascii_lowercase(),
                    user.id
                ))
                .into(),
            ),
            (
                "password_hash",
                Expr::val(format!(
                    "$argon2id$v=19$m=19456,t=2,p=1$c2FsdHNhbHQ$hash-of-{}",
                    user.id
                ))
                .into(),
            ),
            ("role", Expr::val(user.role).into()),
            ("status", Expr::val(user.status).into()),
            ("session_version", Expr::val(user.session_version).into()),
            (
                "email_verified_at",
                Expr::val(user.verified.then_some(now)).into(),
            ),
            ("created_at", Expr::val(now).into()),
            ("updated_at", Expr::val(now).into()),
            ("pending_email", Expr::val(user.pending_email).into()),
            (
                "must_change_password",
                Expr::val(user.must_change_password).into(),
            ),
        ],
    )
    .await;
}

/// The legacy profile row of `user`.
pub(super) async fn profile(db: &DatabaseConnection, user: i64, display_name: &str) {
    let now = ChronoUtc::now();
    insert(
        db,
        "user_profiles",
        vec![
            ("user_id", Expr::val(user).into()),
            ("display_name", Expr::val(display_name).into()),
            ("avatar_source", Expr::val("none").into()),
            ("avatar_version", Expr::val(0).into()),
            ("created_at", Expr::val(now).into()),
            ("updated_at", Expr::val(now).into()),
        ],
    )
    .await;
}

/// The legacy state around the accounts: an operator scope, a panel session, an activation
/// token and two invitations (one accepted, one pending).
pub(super) async fn around(db: &DatabaseConnection, operator: i64, unverified: i64, admin: i64) {
    let now = ChronoUtc::now();
    insert(
        db,
        "user_operator_scopes",
        vec![
            ("user_id", Expr::val(operator).into()),
            (
                "scope",
                Expr::val("com.astercosm.yggdrasil.permission.admin.audit").into(),
            ),
            ("created_at", Expr::val(now).into()),
        ],
    )
    .await;
    insert(
        db,
        "auth_sessions",
        vec![
            ("id", Expr::val("session-1").into()),
            ("user_id", Expr::val(admin).into()),
            ("current_refresh_jti", Expr::val("jti-1").into()),
            ("refresh_expires_at", Expr::val(now).into()),
            ("created_at", Expr::val(now).into()),
            ("last_seen_at", Expr::val(now).into()),
        ],
    )
    .await;
    insert(
        db,
        "contact_verification_tokens",
        vec![
            ("user_id", Expr::val(unverified).into()),
            ("channel", Expr::val("email").into()),
            ("purpose", Expr::val("register_activation").into()),
            ("target", Expr::val("pending@example.org").into()),
            ("token_hash", Expr::val("a".repeat(64)).into()),
            ("expires_at", Expr::val(now).into()),
            ("created_at", Expr::val(now).into()),
        ],
    )
    .await;
    for (id, status, accepted) in [(1_i64, "accepted", Some(operator)), (2, "pending", None)] {
        insert(
            db,
            "user_invitations",
            vec![
                ("id", Expr::val(id).into()),
                (
                    "email",
                    Expr::val(format!("invitee{id}@example.org")).into(),
                ),
                ("token_hash", Expr::val(id.to_string().repeat(64)).into()),
                ("status", Expr::val(status).into()),
                ("invited_by", Expr::val(admin).into()),
                ("accepted_user_id", Expr::val(accepted).into()),
                ("expires_at", Expr::val(now).into()),
                ("created_at", Expr::val(now).into()),
                ("updated_at", Expr::val(now).into()),
            ],
        )
        .await;
    }
}
