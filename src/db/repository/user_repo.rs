//! User repository.

use crate::errors::{AsterError, MapAsterErr, Result};
use aster_forge_api::CursorSlice;
use aster_forge_db::lock::LockingSelect;
use aster_forge_db::search_query;
use aster_forge_db::transaction::InTransaction;
use aster_forge_validation::login::LoginIdentifier;
use aster_yggdrasil_model::entities::{
    auth_session, minecraft_profile,
    user::{self, Entity as User},
};
use aster_yggdrasil_model::types::user::{UserRole, UserStatus};
use chrono::{DateTime, Utc};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, Condition, ConnectionTrait, EntityTrait, ExprTrait,
    PaginatorTrait, QueryFilter, QueryOrder, QuerySelect, Set, sea_query::Expr,
};

/// Optional filters for the admin user list; all set filters combine with AND.
#[derive(Debug, Clone, Default)]
pub struct AdminUserFilters {
    /// Case-insensitive substring match against username or email when non-empty.
    pub keyword: Option<String>,
    /// Restricts results to one role when set.
    pub role: Option<UserRole>,
    /// Restricts results to one account status when set.
    pub status: Option<UserStatus>,
}

/// Counts all user accounts.
pub async fn count_all<C: ConnectionTrait>(db: &C) -> Result<u64> {
    User::find()
        .count(db)
        .await
        .map_aster_err(AsterError::database_operation)
}

/// Reports whether at least one user account exists.
///
/// Fetches at most one row instead of counting, so the check stays
/// constant-cost as the user table grows.
pub async fn exists_any<C: ConnectionTrait>(db: &C) -> Result<bool> {
    User::find()
        .limit(1)
        .one(db)
        .await
        .map_aster_err(AsterError::database_operation)
        .map(|user| user.is_some())
}

/// Counts users registered in the `[start, end)` interval.
pub async fn count_created_between<C: ConnectionTrait>(
    db: &C,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
) -> Result<u64> {
    User::find()
        .filter(user::Column::CreatedAt.gte(start))
        .filter(user::Column::CreatedAt.lt(end))
        .count(db)
        .await
        .map_aster_err(AsterError::database_operation)
}

/// Loads a user by id.
///
/// Returns `Err(record_not_found)` when no user with that id exists.
pub async fn find_by_id<C: ConnectionTrait>(db: &C, id: i64) -> Result<user::Model> {
    User::find_by_id(id)
        .one(db)
        .await
        .map_aster_err(AsterError::database_operation)?
        .ok_or_else(|| AsterError::record_not_found(format!("user #{id}")))
}

/// Locks the user row for the rest of the caller's transaction
/// (`SELECT ... FOR UPDATE` on PostgreSQL/MySQL; a plain read on SQLite,
/// where the single-writer model provides the same serialization), so two
/// concurrent admin writes to the same account serialize on the row instead
/// of stacking lost updates. Returns `None` when the id is unknown.
pub async fn lock_by_id<C: InTransaction>(db: &C, id: i64) -> Result<Option<user::Model>> {
    User::find()
        .filter(user::Column::Id.eq(id))
        .one_for_update(db)
        .await
        .map_aster_err(AsterError::database_operation)
        .map(super::locked_row)
}

/// Batch-loads users by id, ordered by id ascending.
///
/// An empty `ids` slice returns an empty list without querying; unknown ids are simply absent.
pub async fn find_by_ids<C: ConnectionTrait>(db: &C, ids: &[i64]) -> Result<Vec<user::Model>> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }

    User::find()
        .filter(user::Column::Id.is_in(ids.iter().copied()))
        .order_by_asc(user::Column::Id)
        .all(db)
        .await
        .map_aster_err(AsterError::database_operation)
}

/// Loads the user a parsed login identifier names: by username for a
/// username, by confirmed email for an address, both compared with the
/// canonical key. Returns `None` when no account matches.
pub async fn find_by_login_identifier<C: ConnectionTrait>(
    db: &C,
    identifier: &LoginIdentifier,
) -> Result<Option<user::Model>> {
    let column = match identifier {
        LoginIdentifier::Username(_) => user::Column::Username,
        LoginIdentifier::Email(_) => user::Column::Email,
    };
    User::find()
        .filter(column.eq(identifier.canonical()))
        .one(db)
        .await
        .map_aster_err(AsterError::database_operation)
}

/// Loads a user by their current email address.
///
/// Returns `None` when no account uses that email.
pub async fn find_by_email<C: ConnectionTrait>(db: &C, email: &str) -> Result<Option<user::Model>> {
    User::find()
        .filter(user::Column::Email.eq(email))
        .one(db)
        .await
        .map_aster_err(AsterError::database_operation)
}

/// Loads a user whose pending (not yet verified) email change matches `email`.
///
/// Used to resolve verification tokens targeting an email swap; returns `None` when no
/// account has that address queued.
pub async fn find_by_pending_email<C: ConnectionTrait>(
    db: &C,
    email: &str,
) -> Result<Option<user::Model>> {
    User::find()
        .filter(user::Column::PendingEmail.eq(email))
        .one(db)
        .await
        .map_aster_err(AsterError::database_operation)
}

/// Loads a user by exact username.
///
/// Returns `None` when no account carries that username.
pub async fn find_by_username<C: ConnectionTrait>(
    db: &C,
    username: &str,
) -> Result<Option<user::Model>> {
    User::find()
        .filter(user::Column::Username.eq(username))
        .one(db)
        .await
        .map_aster_err(AsterError::database_operation)
}

/// Loads a user by its public UUID (simple hex form, no dashes).
///
/// Returns `None` when no account carries that UUID.
pub async fn find_by_public_uuid<C: ConnectionTrait>(
    db: &C,
    public_uuid: &str,
) -> Result<Option<user::Model>> {
    User::find()
        .filter(user::Column::PublicUuid.eq(public_uuid))
        .one(db)
        .await
        .map_aster_err(AsterError::database_operation)
}

/// Paginates users for the admin list using a keyset cursor over `(created_at, id)`, newest
/// first.
///
/// `limit` is clamped to 1..=100; `after` is the cursor of the last item of the previous page.
/// The returned [`CursorSlice`] carries the filtered total count and a next cursor, which is
/// absent on the last page.
pub async fn list_admin_cursor<C: ConnectionTrait>(
    db: &C,
    filters: AdminUserFilters,
    limit: u64,
    after: Option<(DateTime<Utc>, i64)>,
) -> Result<CursorSlice<user::Model>> {
    let limit = limit.clamp(1, 100);
    let mut query = apply_admin_filters(User::find(), &filters);
    let total = query
        .clone()
        .count(db)
        .await
        .map_aster_err(AsterError::database_operation)?;

    if let Some((created_at, id)) = after {
        query = query.filter(
            Condition::any()
                .add(user::Column::CreatedAt.lt(created_at))
                .add(
                    Condition::all()
                        .add(user::Column::CreatedAt.eq(created_at))
                        .add(user::Column::Id.lt(id)),
                ),
        );
    }

    let items = query
        .order_by_desc(user::Column::CreatedAt)
        .order_by_desc(user::Column::Id)
        .limit(limit.saturating_add(1))
        .all(db)
        .await
        .map_aster_err(AsterError::database_operation)?;
    Ok(CursorSlice::from_overfetch(items, total, limit))
}

fn apply_admin_filters(
    mut query: sea_orm::Select<User>,
    filters: &AdminUserFilters,
) -> sea_orm::Select<User> {
    if let Some(role) = filters.role {
        query = query.filter(user::Column::Role.eq(role));
    }
    if let Some(status) = filters.status {
        query = query.filter(user::Column::Status.eq(status));
    }
    if let Some(keyword) = filters
        .keyword
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        query = query.filter(
            search_query::lower_like_condition(user::Column::Username, keyword).or(
                search_query::lower_like_condition(user::Column::Email, keyword),
            ),
        );
    }
    query
}

/// Counts Minecraft profiles per user in one grouped query.
///
/// Returns a map keyed by user id; users in `user_ids` without profiles are absent from the
/// map, and an empty slice returns an empty map without querying.
pub async fn count_profiles_by_user_ids<C: ConnectionTrait>(
    db: &C,
    user_ids: &[i64],
) -> Result<std::collections::HashMap<i64, u64>> {
    if user_ids.is_empty() {
        return Ok(std::collections::HashMap::new());
    }

    let rows = minecraft_profile::Entity::find()
        .select_only()
        .column(minecraft_profile::Column::UserId)
        .column_as(minecraft_profile::Column::Id.count(), "profile_count")
        .filter(minecraft_profile::Column::UserId.is_in(user_ids.iter().copied()))
        .group_by(minecraft_profile::Column::UserId)
        .into_tuple::<(i64, i64)>()
        .all(db)
        .await
        .map_aster_err(AsterError::database_operation)?;

    rows.into_iter()
        .map(|(user_id, count)| {
            aster_forge_utils::numbers::i64_to_u64(count, "profile count")
                .map_err(AsterError::from)
                .map(|count| (user_id, count))
        })
        .collect()
}

/// Counts active (unrevoked, unexpired) auth sessions per user in one grouped query.
///
/// Returns a map keyed by user id; users without active sessions are absent from the map, and
/// an empty slice returns an empty map without querying.
pub async fn count_active_sessions_by_user_ids<C: ConnectionTrait>(
    db: &C,
    user_ids: &[i64],
) -> Result<std::collections::HashMap<i64, u64>> {
    if user_ids.is_empty() {
        return Ok(std::collections::HashMap::new());
    }

    let now = chrono::Utc::now();
    let rows = auth_session::Entity::find()
        .select_only()
        .column(auth_session::Column::UserId)
        .column_as(auth_session::Column::Id.count(), "session_count")
        .filter(auth_session::Column::UserId.is_in(user_ids.iter().copied()))
        .filter(auth_session::Column::RevokedAt.is_null())
        .filter(auth_session::Column::RefreshExpiresAt.gt(now))
        .group_by(auth_session::Column::UserId)
        .into_tuple::<(i64, i64)>()
        .all(db)
        .await
        .map_aster_err(AsterError::database_operation)?;

    rows.into_iter()
        .map(|(user_id, count)| {
            aster_forge_utils::numbers::i64_to_u64(count, "active session count")
                .map_err(AsterError::from)
                .map(|count| (user_id, count))
        })
        .collect()
}

/// Partial admin update for a user account; `None` fields are left unchanged.
#[derive(Debug, Clone, Default)]
pub struct AdminUpdateUserInput {
    /// Replaces the username when set.
    pub username: Option<String>,
    /// Replaces the email when set.
    pub email: Option<String>,
    /// Replaces the stored password hash when set.
    pub password_hash: Option<String>,
    /// Replaces the role when set.
    pub role: Option<UserRole>,
    /// Replaces the account status when set.
    pub status: Option<UserStatus>,
    /// Replaces the must-change-password flag when set.
    pub must_change_password: Option<bool>,
    /// When true, increments `session_version` to invalidate all issued tokens.
    pub bump_session_version: bool,
}

/// Inserts a new active user account.
///
/// Generates a fresh public UUID, starts `session_version` at 1, and marks the email verified
/// immediately (signup flows verify upstream).
pub async fn create<C: ConnectionTrait>(
    db: &C,
    username: &str,
    email: &str,
    password_hash: &str,
    role: UserRole,
) -> Result<user::Model> {
    create_with_options(
        db,
        username,
        email,
        password_hash,
        role,
        UserStatus::Active,
        false,
    )
    .await
}

/// Inserts a user account with explicit status and must-change-password settings.
///
/// Same defaults as [`create`] otherwise: fresh public UUID, `session_version` 1, verified email.
pub async fn create_with_options<C: ConnectionTrait>(
    db: &C,
    username: &str,
    email: &str,
    password_hash: &str,
    role: UserRole,
    status: UserStatus,
    must_change_password: bool,
) -> Result<user::Model> {
    let now = chrono::Utc::now();
    let public_uuid = unique_public_uuid(db).await?;
    user::ActiveModel {
        public_uuid: Set(public_uuid),
        username: Set(username.to_string()),
        email: Set(email.to_string()),
        password_hash: Set(password_hash.to_string()),
        role: Set(role),
        status: Set(status),
        must_change_password: Set(must_change_password),
        session_version: Set(1),
        email_verified_at: Set(Some(now)),
        pending_email: Set(None),
        created_at: Set(now),
        updated_at: Set(now),
        ..Default::default()
    }
    .insert(db)
    .await
    .map_aster_err(AsterError::database_operation)
}

/// Generates a random 32-char hex public UUID, retrying until one is unused.
pub async fn unique_public_uuid<C: ConnectionTrait>(db: &C) -> Result<String> {
    aster_forge_utils::id::new_best_effort_uuid("user public UUID", |candidate| {
        let public_uuid = candidate.simple().to_string();
        async move {
            find_by_public_uuid(db, &public_uuid)
                .await
                .map(|user| user.is_some())
        }
    })
    .await
    .map(|uuid| uuid.simple().to_string())
}

/// Applies an admin update to a user row, stamping `updated_at`.
///
/// Returns the updated user; unknown ids are a `record_not_found` error.
pub async fn update_admin<C: ConnectionTrait>(
    db: &C,
    id: i64,
    input: AdminUpdateUserInput,
) -> Result<user::Model> {
    let existing = find_by_id(db, id).await?;
    let mut active: user::ActiveModel = existing.into();
    if let Some(username) = input.username {
        active.username = Set(username);
    }
    if let Some(email) = input.email {
        active.email = Set(email);
    }
    if let Some(password_hash) = input.password_hash {
        active.password_hash = Set(password_hash);
    }
    if let Some(role) = input.role {
        active.role = Set(role);
    }
    if let Some(status) = input.status {
        active.status = Set(status);
    }
    if let Some(must_change_password) = input.must_change_password {
        active.must_change_password = Set(must_change_password);
    }
    if input.bump_session_version {
        active.session_version = Set(active.session_version.unwrap() + 1);
    }
    active.updated_at = Set(chrono::Utc::now());
    active
        .update(db)
        .await
        .map_aster_err(AsterError::database_operation)
}

/// Revokes every unrevoked auth session of a user, returning how many were revoked.
pub async fn revoke_sessions_for_user<C: ConnectionTrait>(db: &C, user_id: i64) -> Result<u64> {
    let result = auth_session::Entity::update_many()
        .col_expr(
            auth_session::Column::RevokedAt,
            Expr::value(Some(chrono::Utc::now())),
        )
        .filter(auth_session::Column::UserId.eq(user_id))
        .filter(auth_session::Column::RevokedAt.is_null())
        .exec(db)
        .await
        .map_aster_err(AsterError::database_operation)?;
    Ok(result.rows_affected)
}

/// Increments a user's `session_version`, invalidating tokens issued against older versions.
///
/// The increment is atomic (`session_version = session_version + 1` in the
/// UPDATE): two concurrent writers each adding 1 must not stomp each other
/// back to a stale value — a regressed version would re-validate tokens a
/// concurrent bump had already invalidated.
///
/// Unknown ids are a `record_not_found` error.
pub async fn bump_session_version<C: ConnectionTrait>(db: &C, user_id: i64) -> Result<()> {
    use sea_orm::sea_query::Expr;
    let outcome = User::update_many()
        .col_expr(
            user::Column::SessionVersion,
            Expr::col(user::Column::SessionVersion).add(1),
        )
        .col_expr(user::Column::UpdatedAt, Expr::value(chrono::Utc::now()))
        .filter(user::Column::Id.eq(user_id))
        .filter(user::Column::SessionVersion.gte(0))
        .filter(user::Column::SessionVersion.lt(i64::MAX))
        .exec(db)
        .await
        .map_aster_err(AsterError::database_operation)?;
    if outcome.rows_affected == 0 {
        return Err(AsterError::record_not_found(format!("user #{user_id}")));
    }
    Ok(())
}

/// Deletes a user by id, returning the removed row.
///
/// Returns `Err(record_not_found)` when no user with that id exists; related rows (sessions,
/// profiles, identities) are not cascaded here and remain the caller's responsibility.
pub async fn delete_by_id<C: ConnectionTrait>(db: &C, id: i64) -> Result<user::Model> {
    let user = find_by_id(db, id).await?;
    User::delete_by_id(id)
        .exec(db)
        .await
        .map_aster_err(AsterError::database_operation)?;
    Ok(user)
}

#[cfg(test)]
mod tests {
    use super::{
        bump_session_version, count_all, create, delete_by_id, exists_any, find_by_id, find_by_ids,
        find_by_login_identifier, find_by_public_uuid,
    };
    use aster_forge_validation::login::LoginIdentifier;

    fn identifier(input: &str) -> LoginIdentifier {
        LoginIdentifier::parse(input, &crate::config::auth_runtime::USERNAME_POLICY).unwrap()
    }
    use aster_yggdrasil_model::types::user::{UserRole, UserStatus};
    async fn build_test_db() -> sea_orm::DatabaseConnection {
        let test_db = crate::runtime::test_support::memory_database().await;
        let db = test_db.db.clone();
        db
    }

    #[tokio::test]
    async fn create_count_find_and_bump_session_version() {
        let db = build_test_db().await;
        assert_eq!(count_all(&db).await.unwrap(), 0);
        assert!(!exists_any(&db).await.unwrap());

        let user = create(
            &db,
            "repo-user",
            "repo-user@example.com",
            "password-hash",
            UserRole::Admin,
        )
        .await
        .unwrap();

        assert_eq!(count_all(&db).await.unwrap(), 1);
        assert_eq!(user.username, "repo-user");
        assert_eq!(user.email, "repo-user@example.com");
        assert_eq!(user.role, UserRole::Admin);
        assert_eq!(user.status, UserStatus::Active);
        assert_eq!(user.session_version, 1);
        assert!(exists_any(&db).await.unwrap());
        assert_eq!(user.public_uuid.len(), 32);
        assert!(
            user.public_uuid
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit())
        );
        assert!(user.email_verified_at.is_some());

        assert_eq!(
            find_by_id(&db, user.id).await.unwrap().username,
            "repo-user"
        );
        assert_eq!(
            find_by_login_identifier(&db, &identifier(" Repo-User "))
                .await
                .unwrap()
                .unwrap()
                .id,
            user.id
        );
        assert_eq!(
            find_by_login_identifier(&db, &identifier("Repo-User@Example.com"))
                .await
                .unwrap()
                .unwrap()
                .id,
            user.id
        );
        assert_eq!(
            find_by_public_uuid(&db, &user.public_uuid)
                .await
                .unwrap()
                .unwrap()
                .id,
            user.id
        );
        assert!(
            find_by_login_identifier(&db, &identifier("missing"))
                .await
                .unwrap()
                .is_none()
        );
        // A username is never looked up as an email and the other way round.
        assert!(
            find_by_login_identifier(&db, &identifier("repo-user@example.org"))
                .await
                .unwrap()
                .is_none()
        );

        bump_session_version(&db, user.id).await.unwrap();
        let bumped = find_by_id(&db, user.id).await.unwrap();
        assert_eq!(bumped.session_version, 2);
        assert!(bumped.updated_at >= user.updated_at);

        db.close().await.unwrap();
    }

    #[tokio::test]
    async fn find_by_ids_returns_empty_for_empty_input_and_orders_by_id() {
        let db = build_test_db().await;
        assert!(find_by_ids(&db, &[]).await.unwrap().is_empty());

        let first = create(
            &db,
            "repo-user-a",
            "repo-user-a@example.com",
            "password-hash",
            UserRole::User,
        )
        .await
        .unwrap();
        let second = create(
            &db,
            "repo-user-b",
            "repo-user-b@example.com",
            "password-hash",
            UserRole::User,
        )
        .await
        .unwrap();
        let third = create(
            &db,
            "repo-user-c",
            "repo-user-c@example.com",
            "password-hash",
            UserRole::User,
        )
        .await
        .unwrap();

        let users = find_by_ids(&db, &[third.id, first.id, 999_999, second.id])
            .await
            .unwrap();
        assert_eq!(
            users.into_iter().map(|user| user.id).collect::<Vec<_>>(),
            vec![first.id, second.id, third.id]
        );

        db.close().await.unwrap();
    }

    #[tokio::test]
    async fn find_by_id_and_bump_missing_user_return_not_found() {
        let db = build_test_db().await;

        let missing = find_by_id(&db, 404).await.unwrap_err();
        assert!(missing.message().contains("user #404"));
        assert!(
            bump_session_version(&db, 404)
                .await
                .unwrap_err()
                .message()
                .contains("user #404")
        );

        db.close().await.unwrap();
    }

    #[tokio::test]
    async fn delete_by_id_removes_user_and_returns_deleted_model() {
        let db = build_test_db().await;
        let user = create(
            &db,
            "delete-user",
            "delete-user@example.com",
            "password-hash",
            UserRole::User,
        )
        .await
        .unwrap();

        let deleted = delete_by_id(&db, user.id).await.unwrap();

        assert_eq!(deleted.id, user.id);
        assert_eq!(count_all(&db).await.unwrap(), 0);
        assert!(find_by_id(&db, user.id).await.is_err());
        assert!(delete_by_id(&db, user.id).await.is_err());

        db.close().await.unwrap();
    }
}
