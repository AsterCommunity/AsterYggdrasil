//! What the adoption must keep: the legacy accounts and every key to them read before, and the
//! comparison with what the account table, `account_profiles` and the product's tables hold after.
#![expect(
    clippy::arithmetic_side_effects,
    reason = "Test assertions compare small counter values against literal offsets."
)]

use std::collections::{BTreeMap, BTreeSet};

use aster_forge_auth::accounts::{AccountFilter, AccountSearch, StandingKind};
use aster_forge_auth::{ACCOUNT_PROFILES_TABLE, ACCOUNTS_TABLE};
use sea_orm_migration::prelude::{Alias, Expr, ExprTrait as _, Order, Query};
use sea_orm_migration::sea_orm::{ConnectionTrait, DatabaseBackend, DatabaseConnection, Statement};

use super::database::{has_table, scalar};

/// The legacy tables the migrations drop by the end of the account adoption: the adoption's own,
/// and `background_tasks`, which the task import (`m20261210_000007`) drops before it.
pub(super) const DROPPED: [&str; 9] = [
    crate::m20261211_000005_session_extras::LEGACY_YGGDRASIL_TOKENS,
    crate::m20261211_000003_discard_short_lived_auth_state::INVITATIONS,
    "auth_sessions",
    "background_tasks",
    "contact_verification_tokens",
    "external_auth_identities",
    "external_auth_login_flows",
    "external_auth_email_verification_flows",
    "user_profiles",
];

/// One legacy `users` row, as stored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct LegacyUser {
    pub(super) id: i64,
    pub(super) public_uuid: String,
    pub(super) username: String,
    pub(super) email: String,
    pub(super) password_hash: String,
    pub(super) role: String,
    pub(super) status: String,
    pub(super) must_change_password: bool,
    pub(super) session_version: i64,
    pub(super) verified: bool,
    pub(super) display_name: Option<String>,
}

/// One linked external identity: `(id, account, provider, namespace, subject, email snapshot,
/// display name snapshot)`.
pub(super) type Identity = (
    i64,
    i64,
    i64,
    String,
    String,
    Option<String>,
    Option<String>,
);

/// Forge's identity table.
const FORGE_IDENTITIES: &str = "aster_forge_external_auth_identities";

/// The legacy database before the adoption: its accounts and every value of every key to them.
pub(super) struct Before {
    pub(super) users: Vec<LegacyUser>,
    /// Accounts with a linked external identity.
    pub(super) linked: BTreeSet<i64>,
    /// The linked external identities, by id.
    pub(super) identities: Vec<Identity>,
    /// `(table, column)` of every key to `users`, with its values (sorted, `NULL` left out), the
    /// tables the adoption drops left out.
    pub(super) keys: BTreeMap<(String, String), Vec<i64>>,
}

impl Before {
    /// Reads the legacy state.
    pub(super) async fn read(db: &DatabaseConnection) -> Self {
        let rows = db
            .query_all_raw(Statement::from_string(
                db.get_database_backend(),
                "SELECT u.id, u.public_uuid, u.username, u.email, u.password_hash, u.role, \
                 u.status, u.must_change_password, u.session_version, \
                 CASE WHEN u.email_verified_at IS NULL THEN 'no' ELSE 'yes' END, p.display_name \
                 FROM users u LEFT JOIN user_profiles p ON p.user_id = u.id ORDER BY u.id",
            ))
            .await
            .unwrap();
        let users = rows
            .iter()
            .map(|row| LegacyUser {
                id: row.try_get_by_index(0).unwrap(),
                public_uuid: row.try_get_by_index(1).unwrap(),
                username: row.try_get_by_index(2).unwrap(),
                email: row.try_get_by_index(3).unwrap(),
                password_hash: row.try_get_by_index(4).unwrap(),
                role: row.try_get_by_index(5).unwrap(),
                status: row.try_get_by_index(6).unwrap(),
                must_change_password: row.try_get_by_index(7).unwrap(),
                session_version: row.try_get_by_index(8).unwrap(),
                verified: row.try_get_by_index::<String>(9).unwrap() == "yes",
                display_name: row.try_get_by_index(10).unwrap(),
            })
            .collect();
        let identities = identities(db, "external_auth_identities", "user_id").await;
        let linked = identities.iter().map(|identity| identity.1).collect();
        let mut keys = BTreeMap::new();
        for (table, column) in referencing(db, "users").await {
            if DROPPED.contains(&table.as_str()) {
                continue;
            }
            let values = key_values(db, &table, &column).await;
            keys.insert((table, column), values);
        }
        Self {
            users,
            linked,
            identities,
            keys,
        }
    }

    /// Asserts the adopted state against this one.
    pub(super) async fn assert_adopted(&self, db: &DatabaseConnection) {
        let accounts = Adopted::read(db).await;
        assert_eq!(
            accounts
                .iter()
                .map(|account| account.id)
                .collect::<Vec<_>>(),
            self.users.iter().map(|user| user.id).collect::<Vec<_>>(),
            "every account keeps its id"
        );
        for (user, account) in self.users.iter().zip(&accounts) {
            let id = user.id;
            assert_eq!(
                account.public_id.replace('-', ""),
                user.public_uuid,
                "public id of {id}"
            );
            assert_eq!(
                account.username,
                user.username.to_ascii_lowercase(),
                "username of {id}"
            );
            assert_eq!(
                account.email.as_deref(),
                Some(user.email.as_str()),
                "email of {id}"
            );
            let linked = self.linked.contains(&id);
            let (standing, hash) = match (user.verified, linked) {
                (true, _) => (StandingKind::Assumed, Some(&user.password_hash)),
                (false, true) => (StandingKind::Unchecked, None),
                (false, false) => (StandingKind::AwaitingActivation, Some(&user.password_hash)),
            };
            assert_eq!(
                account.standing.as_deref(),
                Some(standing.as_str()),
                "standing of {id}"
            );
            assert_eq!(
                account.password_hash.as_ref(),
                hash,
                "password hash of {id}"
            );
            assert_eq!(account.status, user.status, "status of {id}");
            assert_eq!(
                account.must_change_password, user.must_change_password,
                "must_change_password of {id}"
            );
            assert_eq!(
                account.session_version,
                user.session_version + 1,
                "session version of {id}: moved on by one, so every earlier session ends"
            );
            assert_eq!(account.pending_email, None, "pending email of {id}");
            assert_eq!(account.role, user.role, "role of {id}");
            assert_eq!(
                account.display_name, user.display_name,
                "display name of {id}"
            );
        }
        assert_eq!(
            identities(db, FORGE_IDENTITIES, "account_id").await,
            self.identities,
            "every linked identity is in Forge's table, unchanged"
        );
        for table in DROPPED.into_iter().chain(["users", "users_search_fts"]) {
            assert!(!has_table(db, table).await, "{table} is gone");
        }
        let mut after = BTreeMap::new();
        for (table, column) in referencing(db, ACCOUNT_PROFILES_TABLE).await {
            let values = key_values(db, &table, &column).await;
            let orphans = scalar(
                db,
                &format!(
                    "SELECT COUNT(*) FROM {table} WHERE {column} IS NOT NULL AND {column} NOT IN \
                     (SELECT id FROM {ACCOUNTS_TABLE})"
                ),
            )
            .await;
            assert_eq!(orphans, 0, "{table}.{column} names only accounts");
            after.insert((table, column), values);
        }
        assert_eq!(
            after, self.keys,
            "every key to an account names the same account"
        );
        assert_eq!(
            referencing(db, "users").await,
            Vec::<(String, String)>::new(),
            "no key names users any more"
        );
    }
}

/// One account after the adoption: its row in the account table with its profile.
struct Adopted {
    id: i64,
    public_id: String,
    username: String,
    email: Option<String>,
    standing: Option<String>,
    password_hash: Option<String>,
    status: String,
    must_change_password: bool,
    session_version: i64,
    pending_email: Option<String>,
    role: String,
    display_name: Option<String>,
}

impl Adopted {
    async fn read(db: &DatabaseConnection) -> Vec<Self> {
        let rows = db
            .query_all_raw(Statement::from_string(
                db.get_database_backend(),
                format!(
                    "SELECT a.id, a.public_id, a.username, a.email, a.email_standing, \
                     a.password_hash, a.status, a.must_change_password, a.session_version, \
                     a.pending_email, p.role, p.display_name \
                     FROM {ACCOUNTS_TABLE} a JOIN {ACCOUNT_PROFILES_TABLE} p ON p.id = a.id \
                     ORDER BY a.id"
                ),
            ))
            .await
            .unwrap();
        let profiles = scalar(
            db,
            &format!("SELECT COUNT(*) FROM {ACCOUNT_PROFILES_TABLE}"),
        )
        .await;
        let accounts = scalar(db, &format!("SELECT COUNT(*) FROM {ACCOUNTS_TABLE}")).await;
        assert_eq!(profiles, accounts, "every account has exactly one profile");
        rows.iter()
            .map(|row| Self {
                id: row.try_get_by_index(0).unwrap(),
                public_id: row.try_get_by_index(1).unwrap(),
                username: row.try_get_by_index(2).unwrap(),
                email: row.try_get_by_index(3).unwrap(),
                standing: row.try_get_by_index(4).unwrap(),
                password_hash: row.try_get_by_index(5).unwrap(),
                status: row.try_get_by_index(6).unwrap(),
                must_change_password: row.try_get_by_index(7).unwrap(),
                session_version: row.try_get_by_index(8).unwrap(),
                pending_email: row.try_get_by_index(9).unwrap(),
                role: row.try_get_by_index(10).unwrap(),
                display_name: row.try_get_by_index(11).unwrap(),
            })
            .collect()
    }
}

/// The ids of the profiles whose account's username contains `term`, through Forge's search: the
/// product's own query restricted by `AccountFilter`.
pub(super) async fn search_usernames(db: &DatabaseConnection, term: &str) -> Vec<i64> {
    let filter = AccountFilter {
        search: AccountSearch::username(term),
        ..AccountFilter::default()
    };
    let profiles = Alias::new(ACCOUNT_PROFILES_TABLE);
    let select = Query::select()
        .column((profiles.clone(), Alias::new("id")))
        .from(profiles.clone())
        .cond_where(filter.restrict((profiles.clone(), Alias::new("id"))))
        .order_by((profiles, Alias::new("id")), Order::Asc)
        .to_owned();
    db.query_all(&select)
        .await
        .unwrap()
        .iter()
        .map(|row| row.try_get_by_index(0).unwrap())
        .collect()
}

/// Every `(table, column)` whose foreign key references `parent`, sorted.
pub(super) async fn referencing(db: &DatabaseConnection, parent: &str) -> Vec<(String, String)> {
    let backend = db.get_database_backend();
    let statement = match backend {
        DatabaseBackend::Postgres => Statement::from_sql_and_values(
            backend,
            "SELECT c.conrelid::regclass::text, a.attname::text FROM pg_constraint c \
             JOIN pg_attribute a ON a.attrelid = c.conrelid AND a.attnum = ANY (c.conkey) \
             WHERE c.contype = 'f' AND c.confrelid = to_regclass($1)",
            [parent.into()],
        ),
        DatabaseBackend::MySql => Statement::from_sql_and_values(
            backend,
            "SELECT TABLE_NAME, COLUMN_NAME FROM information_schema.KEY_COLUMN_USAGE \
             WHERE TABLE_SCHEMA = DATABASE() AND REFERENCED_TABLE_NAME = ?",
            [parent.into()],
        ),
        DatabaseBackend::Sqlite | _ => Statement::from_sql_and_values(
            backend,
            "SELECT m.name, f.\"from\" FROM sqlite_master m, pragma_foreign_key_list(m.name) f \
             WHERE m.type = 'table' AND f.\"table\" = ?",
            [parent.into()],
        ),
    };
    if backend == DatabaseBackend::Postgres && !has_table(db, parent).await {
        return Vec::new();
    }
    let mut found: Vec<(String, String)> = db
        .query_all_raw(statement)
        .await
        .unwrap()
        .iter()
        .map(|row| {
            (
                row.try_get_by_index(0).unwrap(),
                row.try_get_by_index(1).unwrap(),
            )
        })
        .collect();
    found.sort();
    found.dedup();
    found
}

/// The non-`NULL` values of `table.column`, sorted.
async fn key_values(db: &DatabaseConnection, table: &str, column: &str) -> Vec<i64> {
    let mut select = Query::select();
    select
        .column(Alias::new(column))
        .from(Alias::new(table))
        .and_where(Expr::col(Alias::new(column)).is_not_null())
        .order_by(Alias::new(column), Order::Asc);
    db.query_all(&select)
        .await
        .unwrap()
        .iter()
        .map(|row| row.try_get_by_index(0).unwrap())
        .collect()
}

/// The identities in `table`, whose account column is `account`, by id.
async fn identities(db: &DatabaseConnection, table: &str, account: &str) -> Vec<Identity> {
    db.query_all_raw(Statement::from_string(
        db.get_database_backend(),
        format!(
            "SELECT id, {account}, provider_id, identity_namespace, subject, email_snapshot, \
             display_name_snapshot FROM {table} ORDER BY id"
        ),
    ))
    .await
    .unwrap()
    .iter()
    .map(|row| {
        (
            row.try_get_by_index(0).unwrap(),
            row.try_get_by_index(1).unwrap(),
            row.try_get_by_index(2).unwrap(),
            row.try_get_by_index(3).unwrap(),
            row.try_get_by_index(4).unwrap(),
            row.try_get_by_index(5).unwrap(),
            row.try_get_by_index(6).unwrap(),
        )
    })
    .collect()
}

/// The first column of every row of `sql`, as integers.
pub(super) async fn ids(db: &DatabaseConnection, sql: &str) -> Vec<i64> {
    db.query_all_raw(Statement::from_string(db.get_database_backend(), sql))
        .await
        .unwrap()
        .iter()
        .map(|row| row.try_get_by_index(0).unwrap())
        .collect()
}
