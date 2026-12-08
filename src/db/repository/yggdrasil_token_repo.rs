//! Yggdrasil token repository.

use crate::errors::{AsterError, MapAsterErr, Result};
use aster_yggdrasil_model::entities::yggdrasil_token::{self, Entity as YggdrasilToken};
use chrono::{DateTime, Utc};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, Condition, ConnectionTrait, EntityTrait, PaginatorTrait,
    QueryFilter, QueryOrder, Set,
};
use std::collections::HashSet;

/// Input for issuing a new Yggdrasil access token record.
pub struct CreateYggdrasilToken<'a> {
    /// Owning user account.
    pub user_id: i64,
    /// SHA-style digest of the access token; the plaintext token is never stored.
    pub access_token_hash: &'a str,
    /// Client token presented by the launcher for this session.
    pub client_token: &'a str,
    /// Profile currently selected by the token, when one was chosen at authentication.
    pub selected_profile_id: Option<i64>,
    /// Issue instant.
    pub issued_at: DateTime<Utc>,
    /// Expiry instant after which the token is unusable.
    pub expires_at: DateTime<Utc>,
    /// Launcher User-Agent recorded for auditing.
    pub user_agent: Option<String>,
    /// Client IP recorded for auditing.
    pub ip_address: Option<String>,
}

/// Inserts a new Yggdrasil token row in fully valid state.
pub async fn create<C: ConnectionTrait>(
    db: &C,
    input: CreateYggdrasilToken<'_>,
) -> Result<yggdrasil_token::Model> {
    yggdrasil_token::ActiveModel {
        user_id: Set(input.user_id),
        access_token_hash: Set(input.access_token_hash.to_string()),
        client_token: Set(input.client_token.to_string()),
        selected_profile_id: Set(input.selected_profile_id),
        issued_at: Set(input.issued_at),
        expires_at: Set(input.expires_at),
        revoked_at: Set(None),
        temporarily_invalidated_at: Set(None),
        user_agent: Set(input.user_agent),
        ip_address: Set(input.ip_address),
        ..Default::default()
    }
    .insert(db)
    .await
    .map_aster_err(AsterError::database_operation)
}

/// Looks up a token by its access token hash.
///
/// Returns `None` when no token with that hash exists; revocation and expiry are not filtered
/// here and must be checked by the caller.
pub async fn find_by_access_hash<C: ConnectionTrait>(
    db: &C,
    access_token_hash: &str,
) -> Result<Option<yggdrasil_token::Model>> {
    YggdrasilToken::find()
        .filter(yggdrasil_token::Column::AccessTokenHash.eq(access_token_hash))
        .one(db)
        .await
        .map_aster_err(AsterError::database_operation)
}

/// Lists access token hashes of a user's unrevoked tokens, including temporarily invalidated
/// and expired-but-not-pruned ones.
///
/// Used for cache invalidation when tokens are revoked en masse.
pub async fn list_active_hashes_for_user<C: ConnectionTrait>(
    db: &C,
    user_id: i64,
) -> Result<Vec<String>> {
    let tokens = YggdrasilToken::find()
        .filter(yggdrasil_token::Column::UserId.eq(user_id))
        .filter(yggdrasil_token::Column::RevokedAt.is_null())
        .all(db)
        .await
        .map_aster_err(AsterError::database_operation)?;
    Ok(tokens
        .into_iter()
        .map(|token| token.access_token_hash)
        .collect())
}

/// Lists access token hashes of unrevoked tokens currently selecting a given profile.
///
/// Used to invalidate cached profile data bound to those tokens.
pub async fn list_active_hashes_for_selected_profile<C: ConnectionTrait>(
    db: &C,
    selected_profile_id: i64,
) -> Result<Vec<String>> {
    let tokens = YggdrasilToken::find()
        .filter(yggdrasil_token::Column::SelectedProfileId.eq(selected_profile_id))
        .filter(yggdrasil_token::Column::RevokedAt.is_null())
        .all(db)
        .await
        .map_aster_err(AsterError::database_operation)?;
    Ok(tokens
        .into_iter()
        .map(|token| token.access_token_hash)
        .collect())
}

/// Counts fully usable tokens: not revoked, not temporarily invalidated, and unexpired.
pub async fn count_active<C: ConnectionTrait>(db: &C) -> Result<u64> {
    YggdrasilToken::find()
        .filter(yggdrasil_token::Column::RevokedAt.is_null())
        .filter(yggdrasil_token::Column::TemporarilyInvalidatedAt.is_null())
        .filter(yggdrasil_token::Column::ExpiresAt.gt(Utc::now()))
        .count(db)
        .await
        .map_aster_err(AsterError::database_operation)
}

/// Revokes the token with the given access hash.
///
/// The transition is a conditional UPDATE (`revoked_at IS NULL`), so two
/// concurrent consumers of the same token — e.g. two refreshes racing on
/// the same access token — serialize on the row: exactly one of them wins
/// the revocation and proceeds, and the first revocation's timestamp can
/// never be overwritten. Returns `true` on transition, `false` when the
/// hash is unknown or the token was already revoked (idempotent).
pub async fn revoke_by_access_hash<C: ConnectionTrait>(
    db: &C,
    access_token_hash: &str,
) -> Result<bool> {
    use sea_orm::sea_query::Expr;
    let outcome = YggdrasilToken::update_many()
        .col_expr(
            yggdrasil_token::Column::RevokedAt,
            Expr::value(Some(Utc::now())),
        )
        .filter(yggdrasil_token::Column::AccessTokenHash.eq(access_token_hash))
        .filter(yggdrasil_token::Column::RevokedAt.is_null())
        .exec(db)
        .await
        .map_aster_err(AsterError::database_operation)?;
    Ok(outcome.rows_affected > 0)
}

/// Revokes every unrevoked token of a user, returning how many were revoked.
///
/// See [`revoke_all_for_user_returning_hashes`] for the hash-collecting variant.
pub async fn revoke_all_for_user<C: ConnectionTrait>(db: &C, user_id: i64) -> Result<u64> {
    let (rows_affected, _) = revoke_all_for_user_returning_hashes(db, user_id).await?;
    Ok(rows_affected)
}

/// Revokes every unrevoked token of a user and collects the affected access token hashes.
///
/// Returns the revoked row count plus the hashes of tokens invalidated by this call and
/// within the preceding ten seconds, deduplicated — enough for cache eviction to cover
/// concurrent logouts without racing.
pub async fn revoke_all_for_user_returning_hashes<C: ConnectionTrait>(
    db: &C,
    user_id: i64,
) -> Result<(u64, Vec<String>)> {
    let before_hashes = list_active_hashes_for_user(db, user_id).await?;
    let revoked_since = Utc::now() - chrono::Duration::seconds(10);
    let already_revoked_hashes =
        list_recent_revoked_hashes_for_user(db, user_id, revoked_since).await?;
    let revoked_at = Utc::now();
    let result = YggdrasilToken::update_many()
        .col_expr(
            yggdrasil_token::Column::RevokedAt,
            sea_orm::sea_query::Expr::value(revoked_at),
        )
        .filter(yggdrasil_token::Column::UserId.eq(user_id))
        .filter(yggdrasil_token::Column::RevokedAt.is_null())
        .exec(db)
        .await
        .map_aster_err(AsterError::database_operation)?;
    let recently_revoked_hashes =
        list_recent_revoked_hashes_for_user(db, user_id, revoked_since).await?;
    let already_revoked_hashes = already_revoked_hashes.into_iter().collect::<HashSet<_>>();
    let mut hashes = before_hashes;
    hashes.extend(
        recently_revoked_hashes
            .into_iter()
            .filter(|hash| !already_revoked_hashes.contains(hash)),
    );
    hashes.sort();
    hashes.dedup();
    Ok((result.rows_affected, hashes))
}

async fn list_recent_revoked_hashes_for_user<C: ConnectionTrait>(
    db: &C,
    user_id: i64,
    revoked_since: DateTime<Utc>,
) -> Result<Vec<String>> {
    let tokens = YggdrasilToken::find()
        .filter(yggdrasil_token::Column::UserId.eq(user_id))
        .filter(yggdrasil_token::Column::RevokedAt.gte(revoked_since))
        .all(db)
        .await
        .map_aster_err(AsterError::database_operation)?;
    Ok(tokens
        .into_iter()
        .map(|token| token.access_token_hash)
        .collect())
}

async fn list_recent_revoked_hashes_for_selected_profile<C: ConnectionTrait>(
    db: &C,
    selected_profile_id: i64,
    revoked_since: DateTime<Utc>,
) -> Result<Vec<String>> {
    let tokens = YggdrasilToken::find()
        .filter(yggdrasil_token::Column::SelectedProfileId.eq(selected_profile_id))
        .filter(yggdrasil_token::Column::RevokedAt.gte(revoked_since))
        .all(db)
        .await
        .map_aster_err(AsterError::database_operation)?;
    Ok(tokens
        .into_iter()
        .map(|token| token.access_token_hash)
        .collect())
}

/// Revokes every unrevoked token currently selecting the given profile.
///
/// Returns the number of tokens revoked.
pub async fn revoke_all_for_selected_profile<C: ConnectionTrait>(
    db: &C,
    selected_profile_id: i64,
) -> Result<u64> {
    let now = Utc::now();
    let result = YggdrasilToken::update_many()
        .col_expr(
            yggdrasil_token::Column::RevokedAt,
            sea_orm::sea_query::Expr::value(now),
        )
        .filter(yggdrasil_token::Column::SelectedProfileId.eq(selected_profile_id))
        .filter(yggdrasil_token::Column::RevokedAt.is_null())
        .exec(db)
        .await
        .map_aster_err(AsterError::database_operation)?;
    Ok(result.rows_affected)
}

/// Revokes every unrevoked token bound to a profile and collects the
/// affected access token hashes (same dedup semantics as the per-user
/// variant).
///
/// Returns the revoked row count plus the hashes invalidated by this call,
/// for post-commit cache eviction.
pub async fn revoke_all_for_selected_profile_returning_hashes<C: ConnectionTrait>(
    db: &C,
    selected_profile_id: i64,
) -> Result<(u64, Vec<String>)> {
    let before_hashes = list_active_hashes_for_selected_profile(db, selected_profile_id).await?;
    let revoked_since = Utc::now() - chrono::Duration::seconds(10);
    let revoked_at = Utc::now();
    let result = YggdrasilToken::update_many()
        .col_expr(
            yggdrasil_token::Column::RevokedAt,
            sea_orm::sea_query::Expr::value(revoked_at),
        )
        .filter(yggdrasil_token::Column::SelectedProfileId.eq(selected_profile_id))
        .filter(yggdrasil_token::Column::RevokedAt.is_null())
        .exec(db)
        .await
        .map_aster_err(AsterError::database_operation)?;
    // The UPDATE is a current read: on PostgreSQL READ COMMITTED and MySQL
    // REPEATABLE READ it also revokes tokens committed after the snapshot
    // above. Re-read what was revoked recently so those hashes are evicted
    // too; including tokens revoked concurrently by someone else is harmless.
    let mut hashes = before_hashes;
    hashes.extend(
        list_recent_revoked_hashes_for_selected_profile(db, selected_profile_id, revoked_since)
            .await?,
    );
    hashes.sort();
    hashes.dedup();
    Ok((result.rows_affected, hashes))
}

/// Temporarily invalidates tokens selecting a profile without revoking them.
///
/// Used during controlled renames: launchers must refresh to pick up the new name. Tokens
/// already temporarily invalidated or revoked are skipped. Returns the number of tokens
/// touched.
pub async fn temporarily_invalidate_all_for_selected_profile<C: ConnectionTrait>(
    db: &C,
    selected_profile_id: i64,
) -> Result<u64> {
    let now = Utc::now();
    let result = YggdrasilToken::update_many()
        .col_expr(
            yggdrasil_token::Column::TemporarilyInvalidatedAt,
            sea_orm::sea_query::Expr::value(now),
        )
        .filter(yggdrasil_token::Column::SelectedProfileId.eq(selected_profile_id))
        .filter(yggdrasil_token::Column::RevokedAt.is_null())
        .filter(yggdrasil_token::Column::TemporarilyInvalidatedAt.is_null())
        .exec(db)
        .await
        .map_aster_err(AsterError::database_operation)?;
    Ok(result.rows_affected)
}

/// Deletes tokens that expired before `now`, returning the number of rows removed.
pub async fn delete_expired<C: ConnectionTrait>(db: &C, now: DateTime<Utc>) -> Result<u64> {
    let result = YggdrasilToken::delete_many()
        .filter(yggdrasil_token::Column::ExpiresAt.lt(now))
        .exec(db)
        .await
        .map_aster_err(AsterError::database_operation)?;
    Ok(result.rows_affected)
}

/// Deletes tokens that either expired before `now` or were revoked at any time.
///
/// Revoked tokens are removed regardless of expiry since they can never be reused.
pub async fn delete_expired_or_revoked<C: ConnectionTrait>(
    db: &C,
    now: DateTime<Utc>,
) -> Result<u64> {
    let result = YggdrasilToken::delete_many()
        .filter(
            Condition::any()
                .add(yggdrasil_token::Column::ExpiresAt.lt(now))
                .add(yggdrasil_token::Column::RevokedAt.is_not_null()),
        )
        .exec(db)
        .await
        .map_aster_err(AsterError::database_operation)?;
    Ok(result.rows_affected)
}

/// Enforces a per-user token cap by revoking the oldest unrevoked tokens beyond `keep_count`.
///
/// Tokens are ranked by `issued_at` descending; the surplus is revoked (not deleted) and its
/// hashes returned for cache invalidation. An empty list means nothing needed pruning.
pub async fn prune_oldest_for_user<C: ConnectionTrait>(
    db: &C,
    user_id: i64,
    keep_count: u64,
) -> Result<Vec<String>> {
    let keep_count =
        aster_forge_utils::numbers::u64_to_usize(keep_count, "yggdrasil token keep count")?;
    let tokens = YggdrasilToken::find()
        .filter(yggdrasil_token::Column::UserId.eq(user_id))
        .filter(yggdrasil_token::Column::RevokedAt.is_null())
        .order_by_desc(yggdrasil_token::Column::IssuedAt)
        .all(db)
        .await
        .map_aster_err(AsterError::database_operation)?;

    let mut pruned_hashes = Vec::new();
    for token in tokens.into_iter().skip(keep_count) {
        // Conditional UPDATE: a concurrent logout or expiry sweep may have
        // revoked the token since the listing — the prune must not overwrite
        // that revocation's audit timestamp, and the hash is only collected
        // when this call actually did the revoking (so the returned cache
        // invalidation list stays truthful).
        use sea_orm::sea_query::Expr;
        let outcome = YggdrasilToken::update_many()
            .col_expr(
                yggdrasil_token::Column::RevokedAt,
                Expr::value(Some(Utc::now())),
            )
            .filter(yggdrasil_token::Column::Id.eq(token.id))
            .filter(yggdrasil_token::Column::RevokedAt.is_null())
            .exec(db)
            .await
            .map_aster_err(AsterError::database_operation)?;
        if outcome.rows_affected > 0 {
            pruned_hashes.push(token.access_token_hash);
        }
    }

    Ok(pruned_hashes)
}

#[cfg(test)]
mod tests {
    use super::{
        CreateYggdrasilToken, create, delete_expired_or_revoked,
        revoke_all_for_user_returning_hashes, revoke_by_access_hash,
    };
    use crate::config::DatabaseConfig;
    use crate::db::repository::user_repo;
    use aster_yggdrasil_model::types::user::UserRole;
    use chrono::{Duration, Utc};

    async fn build_test_db() -> sea_orm::DatabaseConnection {
        let db = crate::db::connect_with_metrics(
            &DatabaseConfig {
                url: "sqlite::memory:".into(),
                pool_size: 1,
                retry_count: 0,
            },
            aster_forge_metrics::NoopMetrics::arc(),
        )
        .await
        .expect("yggdrasil token repo test DB should connect");
        aster_yggdrasil_migration::Migrator::up(&db, None)
            .await
            .expect("yggdrasil token repo test migrations should succeed");
        db
    }

    async fn insert_user(db: &sea_orm::DatabaseConnection) -> i64 {
        user_repo::create(
            db,
            "ygg-token-cleanup-user",
            "ygg-token-cleanup@example.com",
            "password-hash",
            UserRole::User,
        )
        .await
        .expect("yggdrasil token cleanup test user should insert")
        .id
    }

    async fn insert_token(
        db: &sea_orm::DatabaseConnection,
        user_id: i64,
        hash: &str,
        expires_at: chrono::DateTime<Utc>,
    ) {
        let now = Utc::now();
        create(
            db,
            CreateYggdrasilToken {
                user_id,
                access_token_hash: hash,
                client_token: hash,
                selected_profile_id: None,
                issued_at: now,
                expires_at,
                user_agent: None,
                ip_address: None,
            },
        )
        .await
        .expect("yggdrasil token cleanup test token should insert");
    }

    #[tokio::test]
    async fn delete_expired_or_revoked_removes_only_unusable_tokens() {
        let db = build_test_db().await;
        let user_id = insert_user(&db).await;
        let now = Utc::now();
        insert_token(&db, user_id, "expired", now - Duration::seconds(1)).await;
        insert_token(&db, user_id, "revoked", now + Duration::hours(1)).await;
        insert_token(&db, user_id, "active", now + Duration::hours(1)).await;
        revoke_by_access_hash(&db, "revoked").await.unwrap();

        let removed = delete_expired_or_revoked(&db, now).await.unwrap();

        assert_eq!(removed, 2);
        assert!(
            super::find_by_access_hash(&db, "expired")
                .await
                .unwrap()
                .is_none()
        );
        assert!(
            super::find_by_access_hash(&db, "revoked")
                .await
                .unwrap()
                .is_none()
        );
        assert!(
            super::find_by_access_hash(&db, "active")
                .await
                .unwrap()
                .is_some()
        );
    }

    #[tokio::test]
    async fn revoke_all_for_user_returning_hashes_revokes_and_returns_user_hashes() {
        let db = build_test_db().await;
        let user_id = insert_user(&db).await;
        let other_user_id = user_repo::create(
            &db,
            "other-ygg-token-user",
            "other-ygg-token@example.com",
            "password-hash",
            UserRole::User,
        )
        .await
        .expect("other user should insert")
        .id;
        let now = Utc::now();
        insert_token(&db, user_id, "active-1", now + Duration::hours(1)).await;
        insert_token(&db, user_id, "active-2", now + Duration::hours(1)).await;
        insert_token(&db, user_id, "already-revoked", now + Duration::hours(1)).await;
        insert_token(&db, other_user_id, "other-active", now + Duration::hours(1)).await;
        revoke_by_access_hash(&db, "already-revoked").await.unwrap();

        let (revoked, hashes) = revoke_all_for_user_returning_hashes(&db, user_id)
            .await
            .unwrap();

        assert_eq!(revoked, 2);
        assert!(hashes.contains(&"active-1".to_string()));
        assert!(hashes.contains(&"active-2".to_string()));
        assert!(!hashes.contains(&"already-revoked".to_string()));
        assert!(!hashes.contains(&"other-active".to_string()));
        assert!(
            super::find_by_access_hash(&db, "active-1")
                .await
                .unwrap()
                .expect("active-1 should still exist")
                .revoked_at
                .is_some()
        );
        assert!(
            super::find_by_access_hash(&db, "active-2")
                .await
                .unwrap()
                .expect("active-2 should still exist")
                .revoked_at
                .is_some()
        );
        assert!(
            super::find_by_access_hash(&db, "other-active")
                .await
                .unwrap()
                .expect("other token should still exist")
                .revoked_at
                .is_none()
        );
    }

    #[tokio::test]
    async fn revoke_all_for_user_returning_hashes_handles_user_without_tokens() {
        let db = build_test_db().await;
        let user_id = insert_user(&db).await;

        let (revoked, hashes) = revoke_all_for_user_returning_hashes(&db, user_id)
            .await
            .unwrap();

        assert_eq!(revoked, 0);
        assert!(hashes.is_empty());
    }
}
