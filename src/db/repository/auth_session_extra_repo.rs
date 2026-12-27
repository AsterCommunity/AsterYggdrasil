//! Repository of `auth_session_extras`: a panel session's client address, user agent and last
//! activity for the device list, keyed by the `sid` of its session in Forge's session table and
//! deleted with it. Forge lists the live sessions (`Sessions::list_in`); this table only adds
//! what the device list shows beside them.

use crate::errors::{AsterError, Result};
use aster_forge_db::transaction::InTransaction;
use aster_yggdrasil_model::entities::auth_session_extra::{self, Entity as AuthSessionExtra};
use chrono::{DateTime, Utc};
use sea_orm::sea_query::{Expr, OnConflict};
use sea_orm::{ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter, Set};
use std::collections::HashMap;

/// What a sign-in or refresh records about the client.
pub struct SessionClient<'a> {
    /// The user agent.
    pub user_agent: Option<&'a str>,
    /// The client address.
    pub ip_address: Option<&'a str>,
}

/// Writes a session's extras: at sign-in, in the transaction that issued the session.
pub async fn create<T: InTransaction>(
    txn: &T,
    session_id: &str,
    client: &SessionClient<'_>,
    now: DateTime<Utc>,
) -> Result<()> {
    AuthSessionExtra::insert(auth_session_extra::ActiveModel {
        session_id: Set(session_id.to_owned()),
        user_agent: Set(client.user_agent.map(str::to_owned)),
        ip_address: Set(client.ip_address.map(str::to_owned)),
        last_seen_at: Set(now),
    })
    .on_conflict(
        OnConflict::column(auth_session_extra::Column::SessionId)
            .update_columns([
                auth_session_extra::Column::UserAgent,
                auth_session_extra::Column::IpAddress,
                auth_session_extra::Column::LastSeenAt,
            ])
            .to_owned(),
    )
    .exec_without_returning(txn)
    .await
    .map_err(AsterError::from)?;
    Ok(())
}

/// Records a refresh: the client and the time, on the session's row. A session without a row
/// (issued before the row existed) gets none; the device list shows it without them.
pub async fn touch<C: ConnectionTrait>(
    db: &C,
    session_id: &str,
    client: &SessionClient<'_>,
    now: DateTime<Utc>,
) -> Result<()> {
    #[expect(
        clippy::disallowed_methods,
        reason = "a single row by its unique key; nothing to order against another multi-row writer (AsterForge #543)"
    )]
    AuthSessionExtra::update_many()
        .col_expr(
            auth_session_extra::Column::UserAgent,
            Expr::value(client.user_agent.map(str::to_owned)),
        )
        .col_expr(
            auth_session_extra::Column::IpAddress,
            Expr::value(client.ip_address.map(str::to_owned)),
        )
        .col_expr(auth_session_extra::Column::LastSeenAt, Expr::value(now))
        .filter(auth_session_extra::Column::SessionId.eq(session_id))
        .exec(db)
        .await
        .map_err(AsterError::from)?;
    Ok(())
}

/// The extras of the listed sessions, keyed by `sid`. An empty slice runs no query.
pub async fn find_by_session_ids<C: ConnectionTrait>(
    db: &C,
    session_ids: &[&str],
) -> Result<HashMap<String, auth_session_extra::Model>> {
    if session_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows = AuthSessionExtra::find()
        .filter(auth_session_extra::Column::SessionId.is_in(session_ids.iter().copied()))
        .all(db)
        .await
        .map_err(AsterError::from)?;
    Ok(rows
        .into_iter()
        .map(|row| (row.session_id.clone(), row))
        .collect())
}
