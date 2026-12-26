//! Database helpers for offline operator commands.

use std::path::Path;

use crate::errors::{AsterError, MapAsterErr, Result};
use aster_yggdrasil_migration::MigratorTrait;
use sea_orm::{ConnectionTrait, Database, DatabaseConnection, DbBackend, Statement};
use url::Url;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::cli) enum DatabaseAccess {
    ReadOnly,
    ReadWrite,
}

pub(in crate::cli) fn backend_name(backend: DbBackend) -> &'static str {
    match backend {
        DbBackend::MySql => "mysql",
        DbBackend::Postgres => "postgres",
        DbBackend::Sqlite => "sqlite",
        _ => "unknown",
    }
}

/// Compares database endpoint identity while ignoring URL credentials and open modes.
///
/// In particular, SQLite URLs that differ only by `mode=ro` / `mode=rwc` still refer
/// to the same file and must never be used as both migration endpoints.
pub(in crate::cli) fn same_database_endpoint(source: &str, target: &str) -> bool {
    fn sqlite_path(value: &str) -> Option<std::path::PathBuf> {
        let rest = value
            .strip_prefix("sqlite://")
            .or_else(|| value.strip_prefix("sqlite:"))?;
        let decoded = urlencoding::decode(rest.split('?').next()?).ok()?;
        let path = Path::new(decoded.as_ref());
        if let Ok(path) = path.canonicalize() {
            return Some(path);
        }
        let absolute = if path.is_absolute() {
            path.to_path_buf()
        } else {
            std::env::current_dir().ok()?.join(path)
        };
        Some(
            absolute
                .components()
                .fold(std::path::PathBuf::new(), |mut path, component| {
                    match component {
                        std::path::Component::CurDir => {}
                        std::path::Component::ParentDir => {
                            path.pop();
                        }
                        component @ (std::path::Component::Prefix(_)
                        | std::path::Component::RootDir
                        | std::path::Component::Normal(_)) => {
                            path.push(component.as_os_str());
                        }
                    }
                    path
                }),
        )
    }
    if let (Some(source), Some(target)) = (sqlite_path(source), sqlite_path(target)) {
        #[cfg(unix)]
        if let (Ok(source), Ok(target)) = (source.metadata(), target.metadata()) {
            use std::os::unix::fs::MetadataExt;
            if source.dev() == target.dev() && source.ino() == target.ino() {
                return true;
            }
        }
        return source == target;
    }
    if let (Ok(source), Ok(target)) = (Url::parse(source), Url::parse(target)) {
        let scheme = |url: &Url| match url.scheme() {
            "postgresql" | "postgres" => "postgres",
            "mysql" => "mysql",
            _ => "unknown",
        };
        // The driver has several PostgreSQL connection forms (TCP, aliases,
        // socket host parameters). Resolve those against the live server below.
        if scheme(&source) == "postgres" && scheme(&target) == "postgres" {
            return false;
        }
        let port = |url: &Url| {
            url.port().unwrap_or(if scheme(url) == "postgres" {
                5432
            } else {
                3306
            })
        };
        // MySQL's driver takes the database from the path, not `dbname`.
        let database = |url: &Url| {
            urlencoding::decode(url.path().trim_start_matches('/'))
                .map(|name| name.into_owned())
                .unwrap_or_default()
        };
        let socket = |url: &Url| {
            url.query_pairs()
                .filter(|(key, _)| key == "socket")
                .last()
                .map(|(_, value)| value.into_owned())
                .unwrap_or_default()
        };
        return scheme(&source) == scheme(&target)
            && source.host_str() == target.host_str()
            && port(&source) == port(&target)
            && database(&source) == database(&target)
            && socket(&source) == socket(&target);
    }
    source == target
}

pub(in crate::cli) fn quote_ident(backend: DbBackend, ident: &str) -> String {
    match backend {
        DbBackend::MySql => format!("`{}`", ident.replace('`', "``")),
        DbBackend::Postgres | DbBackend::Sqlite => {
            format!("\"{}\"", ident.replace('"', "\"\""))
        }
        _ => format!("\"{}\"", ident.replace('"', "\"\"")),
    }
}

/// Resolve the server-selected identity as well as comparing the supplied URLs:
/// credentials, host aliases and PostgreSQL `dbname` options may differ.
pub(in crate::cli) async fn reject_connected_same_database(
    source: &DatabaseConnection,
    target: &DatabaseConnection,
) -> Result<()> {
    let backend = source.get_database_backend();
    if backend != target.get_database_backend() || backend == DbBackend::Sqlite {
        return Ok(());
    }
    if backend == DbBackend::Postgres {
        // A server's listening address is not an instance identity (sockets,
        // aliases and forwarded ports all differ). A random live-session marker
        // is visible only on the instance holding that session. These public
        // pg_stat_activity columns also work for SELECT-only nonowner roles.
        let marker = format!("aster-migrate-{}", uuid::Uuid::new_v4().simple());
        let session = aster_forge_db::transaction::begin_write(source)
            .await
            .map_aster_err(migration_database_error)?;
        session
            .query_one_raw(Statement::from_sql_and_values(
                backend,
                "SELECT set_config('application_name', $1, true)",
                [marker.clone().into()],
            ))
            .await
            .map_aster_err(migration_database_error)?;
        let same = scalar_i64(target, backend, &format!(
            "SELECT COUNT(*) FROM pg_stat_activity WHERE application_name={} AND datname=current_database()",
            quote_literal(&marker)
        )).await? > 0;
        aster_forge_db::transaction::rollback(session)
            .await
            .map_aster_err(migration_database_error)?;
        return if same {
            Err(AsterError::validation_error(
                "source and target must refer to different database endpoints",
            ))
        } else {
            Ok(())
        };
    }
    let sql = match backend {
        DbBackend::MySql => "SELECT DATABASE(), CAST(@@server_uuid AS CHAR), 'mysql'",
        DbBackend::Postgres | DbBackend::Sqlite | _ => return Ok(()),
    };
    async fn identity(db: &DatabaseConnection, sql: &str) -> Result<Vec<String>> {
        let row = db
            .query_one_raw(Statement::from_string(db.get_database_backend(), sql))
            .await
            .map_aster_err(migration_database_error)?
            .ok_or_else(|| {
                AsterError::database_operation("database identity query returned no rows")
            })?;
        (0..3)
            .map(|index| {
                row.try_get_by_index::<String>(index)
                    .map_aster_err(migration_database_error)
            })
            .collect()
    }
    let source = identity(source, sql).await?;
    let target = identity(target, sql).await?;
    if source == target {
        return Err(AsterError::validation_error(
            "source and target must refer to different database endpoints",
        ));
    }
    Ok(())
}

pub(in crate::cli) fn quote_literal(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

pub(in crate::cli) async fn scalar_i64<C>(db: &C, backend: DbBackend, sql: &str) -> Result<i64>
where
    C: ConnectionTrait,
{
    let row = db
        .query_one_raw(Statement::from_string(backend, sql))
        .await
        .map_aster_err(migration_database_error)?
        .ok_or_else(|| AsterError::database_operation("database scalar query returned no rows"))?;

    if let Ok(value) = row.try_get_by_index::<i64>(0) {
        return Ok(value);
    }
    if let Ok(value) = row.try_get_by_index::<i32>(0) {
        return Ok(i64::from(value));
    }
    if let Ok(value) = row.try_get_by_index::<u32>(0) {
        return Ok(i64::from(value));
    }
    if let Ok(value) = row.try_get_by_index::<u64>(0) {
        return i64::try_from(value).map_err(|_| {
            AsterError::database_operation("database scalar exceeds signed integer range")
        });
    }
    if let Ok(value) = row.try_get_by_index::<bool>(0) {
        return Ok(if value { 1 } else { 0 });
    }
    Err(AsterError::database_operation(
        "database scalar query returned an unsupported value",
    ))
}

pub(in crate::cli) fn redact_database_url(database_url: &str) -> String {
    if database_url == "sqlite::memory:" {
        return database_url.to_string();
    }
    if database_url.starts_with("sqlite:") {
        return redact_sqlite_database_url(database_url);
    }
    let Ok(mut url) = Url::parse(database_url) else {
        return "<redacted database url>".to_string();
    };
    if !url.username().is_empty() || url.password().is_some() {
        #[expect(
            clippy::let_underscore_must_use,
            reason = "a URL that refuses userinfo carries none to redact"
        )]
        let _ = url.set_username("***");
        #[expect(
            clippy::let_underscore_must_use,
            reason = "a URL that refuses userinfo carries none to redact"
        )]
        let _ = url.set_password(None);
    }
    if let Some(query) = url.query() {
        let redacted = redact_query_string(query);
        url.set_query(Some(&redacted));
    }
    url.set_fragment(None);
    url.to_string()
}

fn redact_sqlite_database_url(database_url: &str) -> String {
    let without_fragment = database_url
        .split_once('#')
        .map_or(database_url, |(value, _)| value);
    let (prefix, remainder) = if let Some(rest) = without_fragment.strip_prefix("sqlite://") {
        ("sqlite://", rest)
    } else if let Some(rest) = without_fragment.strip_prefix("sqlite:") {
        ("sqlite:", rest)
    } else {
        return "sqlite:<redacted>".to_string();
    };
    let (path, query) = remainder
        .split_once('?')
        .map_or((remainder, None), |(path, query)| (path, Some(query)));
    let Ok(path) = urlencoding::decode(path) else {
        return "sqlite:<redacted>".into();
    };
    let path = path.as_ref();
    let file_name = Path::new(path)
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .unwrap_or(":memory:");
    let file_name = file_name
        .replace('%', "%25")
        .replace('#', "%23")
        .replace('?', "%3F");
    match query {
        Some(query) => format!(
            "{prefix}{}.../{file_name}?{}",
            if path.starts_with('/') { "/" } else { "" },
            redact_query_string(query)
        ),
        None => format!(
            "{prefix}{}.../{file_name}",
            if path.starts_with('/') { "/" } else { "" }
        ),
    }
}

fn redact_query_string(query: &str) -> String {
    url::form_urlencoded::parse(query.as_bytes())
        .map(|(key, value)| {
            let normalized = key
                .chars()
                .filter(|character| character.is_ascii_alphanumeric())
                .flat_map(char::to_lowercase)
                .collect::<String>();
            let sensitive = normalized == "options"
                || key.to_ascii_lowercase().starts_with("options[")
                || [
                    "user",
                    "pass",
                    "password",
                    "pwd",
                    "token",
                    "accesstoken",
                    "refreshtoken",
                    "secret",
                    "apikey",
                    "key",
                    "authorization",
                    "credential",
                ]
                .iter()
                .any(|part| normalized.contains(part))
                || normalized.contains(concat!("sec", "ret"));
            (
                key.into_owned(),
                if sensitive {
                    "***".to_string()
                } else {
                    value.into_owned()
                },
            )
        })
        .fold(
            url::form_urlencoded::Serializer::new(String::new()),
            |mut serializer, (key, value)| {
                serializer.append_pair(&key, &value);
                serializer
            },
        )
        .finish()
}

pub(in crate::cli) async fn connect_database(
    database_url: &str,
    access: DatabaseAccess,
) -> Result<DatabaseConnection> {
    let mut url = database_url.to_string();
    if let Some(rest) = url
        .strip_prefix("sqlite://")
        .or_else(|| url.strip_prefix("sqlite:"))
        .map(str::to_string)
    {
        let (path, query) = rest.split_once('?').unwrap_or((&rest, ""));
        let decoded = urlencoding::decode(path)
            .map_err(|_| AsterError::config_error("invalid SQLite path encoding"))?;
        // SQLx passes file: names to SQLite's URI parser. Our file checks and
        // sidecar lock use filesystem paths; refuse nested URIs before opening.
        if decoded.starts_with("file:") {
            return Err(AsterError::config_error(
                "SQLite file: URI paths are unsupported; use sqlite:// followed by a filesystem path",
            ));
        }
        // SQLx strips repeated SQLite prefixes. Refuse ambiguous paths so file
        // identity, read-only checks and the target lock all name the same file.
        if decoded.starts_with("sqlite:") {
            return Err(AsterError::config_error(
                "nested SQLite URL prefixes are unsupported; use a single sqlite:// prefix",
            ));
        }
        if decoded.is_empty()
            || decoded == ":memory:"
            || url::form_urlencoded::parse(query.as_bytes())
                .any(|(key, value)| key == "mode" && value == "memory")
        {
            return Err(AsterError::config_error(
                "offline migration requires a persistent SQLite database file",
            ));
        }
        if access == DatabaseAccess::ReadWrite
            && !url::form_urlencoded::parse(query.as_bytes()).any(|(key, _)| key == "mode")
        {
            url.push_str(if !url.contains('?') {
                "?mode=rwc"
            } else {
                "&mode=rwc"
            });
        }
        if access == DatabaseAccess::ReadOnly {
            if !Path::new(decoded.as_ref()).is_file() {
                return Err(AsterError::config_error(
                    "SQLite database does not exist; check the supplied database URL",
                ));
            }
            let options = query
                .split('&')
                .filter(|part| {
                    !part.is_empty()
                        && !url::form_urlencoded::parse(part.as_bytes())
                            .any(|(key, _)| key == "mode")
                })
                .chain(std::iter::once("mode=ro"))
                .collect::<Vec<_>>()
                .join("&");
            url = format!("sqlite://{path}?{options}");
            let mut options = sea_orm::ConnectOptions::new(&url);
            options
                .max_connections(1)
                .min_connections(1)
                .sqlx_logging(false);
            return sea_orm::SqlxSqliteConnector::connect(options)
                .await
                .map_err(|_| {
                    AsterError::database_connection("failed to connect to SQLite database")
                });
        }
    }

    let options = network_connect_options(&url)?;
    Database::connect(options)
        .await
        .map_err(|_| AsterError::database_connection("failed to connect to database"))
}

fn network_connect_options(url: &str) -> Result<sea_orm::ConnectOptions> {
    use sea_orm::sqlx::ConnectOptions as _;

    // SeaORM's connector TRACE spans format ConnectOptions, including its URL.
    // Keep the actual driver options in the Debug-skipped mapping callback.
    let mut options = if url.starts_with("postgres:") || url.starts_with("postgresql:") {
        let driver = url
            .parse::<sea_orm::sqlx::postgres::PgConnectOptions>()
            .map_err(|_| AsterError::config_error("invalid PostgreSQL database URL"))?
            .disable_statement_logging()
            .options([("row_security", "off")]);
        let mut options = sea_orm::ConnectOptions::new("postgres://localhost");
        options.map_sqlx_postgres_opts(move |_| driver.clone());
        options
    } else if url.starts_with("mysql:") {
        let driver = url
            .parse::<sea_orm::sqlx::mysql::MySqlConnectOptions>()
            .map_err(|_| AsterError::config_error("invalid MySQL database URL"))?
            .disable_statement_logging();
        let mut options = sea_orm::ConnectOptions::new("mysql://localhost");
        options.map_sqlx_mysql_opts(move |_| driver.clone());
        options
    } else {
        sea_orm::ConnectOptions::new(url)
    };
    options
        .max_connections(1)
        .min_connections(1)
        .sqlx_logging(false)
        .record_stmt_in_spans(false);
    Ok(options)
}

pub(in crate::cli) async fn pending_migrations<C>(db: &C) -> Result<Vec<String>>
where
    C: ConnectionTrait,
{
    let backend = db.get_database_backend();
    let table_exists = match backend {
        DbBackend::Sqlite => scalar_i64(
            db,
            backend,
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'seaql_migrations'",
        )
        .await?
            > 0,
        DbBackend::Postgres => scalar_i64(
            db,
            backend,
            "SELECT COUNT(*) FROM information_schema.tables WHERE table_schema = current_schema() AND table_name = 'seaql_migrations'",
        )
        .await?
            > 0,
        DbBackend::MySql => scalar_i64(
            db,
            backend,
            "SELECT COUNT(*) FROM information_schema.tables WHERE table_schema = DATABASE() AND table_name = 'seaql_migrations'",
        )
        .await?
            > 0,
        _ => return Err(AsterError::validation_error("unsupported database backend")),
    };
    let migrations = aster_yggdrasil_migration::Migrator::migrations();
    let current = migrations
        .iter()
        .map(|migration| migration.name().to_string())
        .collect::<Vec<_>>();
    if !table_exists {
        if !source_table_names(db, backend).await?.is_empty() {
            return Err(AsterError::validation_error(
                "database has existing tables but no migration history",
            ));
        }
        return Ok(current);
    }

    let rows = db
        .query_all_raw(Statement::from_string(
            backend,
            format!(
                "SELECT version FROM {} ORDER BY version",
                quote_ident(backend, "seaql_migrations")
            ),
        ))
        .await
        .map_aster_err(migration_database_error)?;
    let applied = rows
        .into_iter()
        .map(|row| {
            row.try_get_by_index::<String>(0)
                .map_aster_err(migration_database_error)
        })
        .collect::<Result<Vec<_>>>()?;
    if applied.is_empty()
        && source_table_names(db, backend)
            .await?
            .iter()
            .any(|table| table != "seaql_migrations")
    {
        return Err(AsterError::validation_error(
            "database has existing tables but empty migration history",
        ));
    }
    if applied.len() > current.len()
        || applied
            .iter()
            .zip(&current)
            .any(|(applied, known)| applied != known)
    {
        return Err(AsterError::validation_error(
            "database migration history is unknown or is not a prefix of this build",
        ));
    }
    Ok(current.into_iter().skip(applied.len()).collect())
}

pub(in crate::cli) async fn source_table_names<C>(
    source: &C,
    backend: DbBackend,
) -> Result<Vec<String>>
where
    C: ConnectionTrait,
{
    let sql = match backend {
        DbBackend::Sqlite => "SELECT name FROM sqlite_master \
                              WHERE type = 'table' AND name NOT GLOB 'sqlite_*' ORDER BY name"
            .to_string(),
        DbBackend::Postgres => "SELECT tablename FROM pg_catalog.pg_tables \
                                WHERE schemaname = current_schema() \
                                ORDER BY tablename"
            .to_string(),
        DbBackend::MySql => "SELECT table_name FROM information_schema.tables \
                             WHERE table_schema = DATABASE() AND table_type = 'BASE TABLE' \
                             ORDER BY table_name"
            .to_string(),
        _ => {
            return Err(AsterError::validation_error(
                "unsupported source backend for table discovery",
            ));
        }
    };

    let rows = source
        .query_all_raw(Statement::from_string(backend, sql))
        .await
        .map_aster_err(migration_database_error)?;
    let names = rows
        .into_iter()
        .map(|row| {
            row.try_get_by_index::<String>(0)
                .map_aster_err(migration_database_error)
        })
        .collect::<Result<Vec<_>>>()?;
    // SQLite lists FTS virtual tables and their shadow tables as tables. They
    // hold derived search state that the target rebuilds from its own triggers
    // (or indexes, on server databases), never product data to copy.
    Ok(names
        .into_iter()
        .filter(|name| {
            backend != DbBackend::Sqlite
                || !aster_yggdrasil_migration::texture_search::is_sqlite_search_table(name)
        })
        .collect())
}

/// Driver errors may contain SQL parameter values, including copied credentials.
pub(in crate::cli) fn migration_database_error(_: String) -> AsterError {
    AsterError::database_operation("database operation failed (driver details redacted)")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn connection_options_debug_does_not_contain_credentials_or_free_form_options() {
        for url in [
            "postgres://private-user:private-password@db/app?options=-capp.token%3Dprivate-token",
            "mysql://private-user:private-password@db/app",
        ] {
            let debug = format!("{:?}", network_connect_options(url).unwrap());
            for sensitive in ["private-user", "private-password", "private-token"] {
                assert!(!debug.contains(sensitive));
            }
        }
    }

    #[test]
    fn mysql_dbname_query_does_not_override_database_path() {
        assert!(!same_database_endpoint(
            "mysql://db/archive?dbname=staging",
            "mysql://db/staging"
        ));
        assert!(same_database_endpoint(
            "mysql://db/archive?dbname=staging",
            "mysql://db/archive"
        ));
    }

    #[test]
    fn free_form_postgres_options_do_not_leak_into_reports() {
        let value = redact_database_url(
            "postgres://db/app?options=-cext.api_token%3Dprivate-value&sslmode=require",
        );
        assert!(!value.contains("private-value"));
        assert!(value.contains("sslmode=require"));
        let value = redact_database_url(
            "postgres://db/app?options%5Bapp.dsn%5D=mysql%3A%2F%2Fprivate%3Avalue%40db%2Fapp&sslmode=require",
        );
        assert!(!value.contains("private"));
        assert!(!value.contains("value"));
        assert!(value.contains("sslmode=require"));
    }

    #[tokio::test]
    async fn mysql_instance_identity_uses_server_uuid() {
        let suite = aster_forge_test::suite::TestContainerSuite::new("asteryggdrasil");
        let other_suite =
            aster_forge_test::suite::TestContainerSuite::new("asteryggdrasil-identity");
        let first = aster_forge_test::mysql::MysqlTestContainer::start(&suite).await;
        let other = aster_forge_test::mysql::MysqlTestContainer::start(&other_suite).await;
        let first_db = Database::connect(first.root_url()).await.unwrap();
        let other_db = Database::connect(other.root_url()).await.unwrap();
        reject_connected_same_database(&first_db, &other_db)
            .await
            .unwrap();
        assert!(
            reject_connected_same_database(&first_db, &first_db)
                .await
                .is_err()
        );
        first_db.close().await.unwrap();
        other_db.close().await.unwrap();
    }

    #[tokio::test]
    async fn postgres_identity_distinguishes_instances_with_identical_database_names() {
        let suite = aster_forge_test::suite::TestContainerSuite::new("asteryggdrasil");
        let other_suite =
            aster_forge_test::suite::TestContainerSuite::new("asteryggdrasil-identity");
        let first = aster_forge_test::postgres::PostgresTestContainer::start(&suite).await;
        let other = aster_forge_test::postgres::PostgresTestContainer::start(&other_suite).await;
        let mut options = sea_orm::ConnectOptions::new(first.admin_url());
        options.max_connections(1).min_connections(1);
        let first_db = Database::connect(options).await.unwrap();
        let other_db = Database::connect(other.admin_url()).await.unwrap();
        reject_connected_same_database(&first_db, &other_db)
            .await
            .unwrap();
        let alias = first.admin_url().replace("127.0.0.1", "localhost");
        let alias_db = Database::connect(&alias).await.unwrap();
        assert!(
            reject_connected_same_database(&first_db, &alias_db)
                .await
                .unwrap_err()
                .message()
                .contains("different database endpoints")
        );
        // The transaction-local identity probe must restore the source session.
        let row = first_db
            .query_one_raw(Statement::from_string(
                DbBackend::Postgres,
                "SELECT current_setting('application_name')",
            ))
            .await
            .unwrap()
            .unwrap();
        assert!(
            !row.try_get_by_index::<String>(0)
                .unwrap()
                .starts_with("aster-migrate-")
        );
        alias_db.close().await.unwrap();
        other_db.close().await.unwrap();
        first_db.close().await.unwrap();
    }

    #[test]
    fn endpoint_identity_ignores_credentials_and_modes_but_retains_database_name() {
        assert!(same_database_endpoint(
            "sqlite://./data.db?mode=ro",
            "sqlite://data.db?mode=rwc"
        ));
        assert!(same_database_endpoint(
            "mysql://a:one@db/test",
            "mysql://b:two@db:3306/test"
        ));
        assert!(!same_database_endpoint("mysql://db/one", "mysql://db/two"));
    }

    #[test]
    fn reports_redact_authority_sensitive_query_values_and_fragments() {
        let value = redact_database_url(
            "mysql://private-user:private-password@db/test?client_secret=secret-value&token=token-value&sslmode=require#fragment-value",
        );
        for sensitive in [
            "private-user",
            "private-password",
            "secret-value",
            "token-value",
            "fragment-value",
        ] {
            assert!(!value.contains(sensitive), "{value}");
        }
        assert!(value.contains("sslmode=require"));
        assert_eq!(
            redact_database_url("invalid password-bearing-url"),
            "<redacted database url>"
        );
        assert_eq!(
            redact_database_url("sqlite://%2Fprivate%2Fhome%2Fsource.db?mode=rw"),
            "sqlite:///.../source.db?mode=rw"
        );
    }

    #[test]
    fn sqlite_redaction_is_idempotent_for_url_delimiters_and_quotes() {
        for name in [
            "tenant%23backup.db",
            "tenant%3Fbackup.db",
            "tenant%25backup.db",
            "source's.db",
            "source.db",
        ] {
            let original = format!("sqlite:///private/instance/{name}?mode=rw");
            let once = redact_database_url(&original);
            assert_eq!(redact_database_url(&once), once);
            assert!(once.contains(name));
        }
    }

    #[test]
    fn query_credentials_are_redacted_and_postgres_identity_is_deferred_to_connection() {
        assert!(!same_database_endpoint(
            "postgres://db/archive",
            "postgres://db/staging?dbname=archive"
        ));
        assert!(!same_database_endpoint(
            "postgres://db/archive",
            "postgres://db/staging?dbname=other"
        ));
        assert!(!same_database_endpoint(
            "postgres://db:5432/archive",
            "postgres://db:5432/archive?port=5433"
        ));
        assert!(!same_database_endpoint(
            "mysql://localhost/archive?socket=%2Ftmp%2Fa.sock",
            "mysql://localhost/archive?socket=%2Ftmp%2Fb.sock"
        ));
        assert!(same_database_endpoint(
            "mysql://localhost/archive?socket=%2Ftmp%2Fa.sock",
            "mysql://localhost/archive?socket=/tmp/a.sock"
        ));
        let redacted =
            redact_database_url("postgres://db/archive?user=private-user&sslmode=require");
        assert!(!redacted.contains("private-user"));
        assert!(redacted.contains("sslmode=require"));
    }

    #[cfg(unix)]
    #[test]
    fn sqlite_hardlinks_are_the_same_database() {
        let root =
            std::env::temp_dir().join(format!("yggdrasil-hardlink-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let _guard =
            aster_forge_utils::raii::TempDirGuard::new(root.clone(), "migration hardlinks");
        let source = root.join("source.db");
        let target = root.join("target.db");
        std::fs::write(&source, []).unwrap();
        std::fs::hard_link(&source, &target).unwrap();
        assert!(same_database_endpoint(
            &format!("sqlite://{}", source.display()),
            &format!("sqlite://{}", target.display())
        ));
    }
}
