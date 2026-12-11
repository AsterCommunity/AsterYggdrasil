//! Test database provisioning: the configured backend, shared containers, isolated
//! databases and the PostgreSQL/MySQL schema templates.

const TEST_DATABASE_BACKEND_ENV: &str = "ASTER_TEST_DATABASE_BACKEND";
const TEST_DATABASE_BACKEND_ALIAS_ENV: &str = "ASTER_DATABASE_BACKEND";
const SHARED_TEST_CONTAINER_STATE_DIR: &str = "/tmp/asteryggdrasil-testcontainers";

pub async fn set_foreign_key_checks(
    db: &sea_orm::DatabaseConnection,
    enabled: bool,
) -> Result<(), sea_orm::DbErr> {
    use sea_orm::ConnectionTrait;

    let sql = match (db.get_database_backend(), enabled) {
        (sea_orm::DbBackend::Sqlite, true) => "PRAGMA foreign_keys=ON;",
        (sea_orm::DbBackend::Sqlite, false) => "PRAGMA foreign_keys=OFF;",
        (sea_orm::DbBackend::Postgres, true) => "SET session_replication_role = origin;",
        (sea_orm::DbBackend::Postgres, false) => "SET session_replication_role = replica;",
        (sea_orm::DbBackend::MySql, true) => "SET FOREIGN_KEY_CHECKS = 1;",
        (sea_orm::DbBackend::MySql, false) => "SET FOREIGN_KEY_CHECKS = 0;",
        _ => return Ok(()),
    };

    db.execute_unprepared(sql).await.map(|_| ())
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum TestDatabaseBackend {
    Sqlite,
    Postgres,
    MySql,
}

struct MySqlSchemaTemplate {
    database_name: String,
    create_table_sql: Vec<String>,
}

struct PostgresDatabaseTemplate {
    database_name: String,
}

static POSTGRES_TEST_CONTAINER: tokio::sync::OnceCell<
    aster_forge_test::postgres::PostgresTestContainer,
> = tokio::sync::OnceCell::const_new();
static MYSQL_TEST_CONTAINER: tokio::sync::OnceCell<aster_forge_test::mysql::MysqlTestContainer> =
    tokio::sync::OnceCell::const_new();
const POSTGRES_TEST_SESSION_OPTIONS: &str =
    "-c max_parallel_workers_per_gather=0 -c max_parallel_maintenance_workers=0";

fn test_container_suite() -> &'static aster_forge_test::suite::TestContainerSuite {
    static SUITE: OnceLock<aster_forge_test::suite::TestContainerSuite> = OnceLock::new();
    SUITE.get_or_init(|| aster_forge_test::suite::TestContainerSuite::new("asteryggdrasil"))
}
static POSTGRES_DATABASE_TEMPLATE: tokio::sync::OnceCell<PostgresDatabaseTemplate> =
    tokio::sync::OnceCell::const_new();
static MYSQL_SCHEMA_TEMPLATE: tokio::sync::OnceCell<MySqlSchemaTemplate> =
    tokio::sync::OnceCell::const_new();

impl TestDatabaseBackend {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Sqlite => "sqlite",
            Self::Postgres => "postgres",
            Self::MySql => "mysql",
        }
    }
}

fn test_backend_from_database_backend(backend: sea_orm::DbBackend) -> Option<TestDatabaseBackend> {
    match backend {
        sea_orm::DbBackend::Postgres => Some(TestDatabaseBackend::Postgres),
        sea_orm::DbBackend::MySql => Some(TestDatabaseBackend::MySql),
        _ => None,
    }
}

/// The pool-of-one, no-retry configuration every test connection uses.
pub(super) fn test_database_config(url: &str) -> aster_forge_db::DatabaseConfig {
    aster_forge_db::DatabaseConfig {
        url: url.into(),
        pool_size: 1,
        retry_count: 0,
    }
}

/// Opens the writer of `url` as startup opens it, without metrics.
pub(super) async fn open_writer(url: &str) -> aster_forge_db::DbWriter {
    aster_yggdrasil::db::connection::open(
        &test_database_config(url),
        &aster_forge_metrics::NoopMetrics::arc(),
    )
    .await
    .expect("the test database should open")
}

/// A plain connection to `url`, for administrative statements.
async fn open_connection(url: &str) -> sea_orm::DatabaseConnection {
    open_writer(url).await.writer().clone()
}

async fn drop_stale_test_databases(
    backend: sea_orm::DbBackend,
    admin_database_url: &str,
    database_names: &[String],
) {
    if database_names.is_empty() {
        return;
    }

    use sea_orm::ConnectionTrait;

    let admin_db = open_connection(&admin_database_url).await;

    for database_name in database_names {
        let drop_sql = format!(
            "DROP DATABASE IF EXISTS {}",
            quote_database_identifier(backend, database_name)
        );
        admin_db
            .execute_unprepared(&drop_sql)
            .await
            .expect("stale test database should drop");
    }
}

async fn ensure_mysql_test_user_access(admin_database_url: &str, username: &str) {
    use sea_orm::ConnectionTrait;

    let admin_db = open_connection(&admin_database_url).await;

    let username = quote_mysql_string(username);
    let password = quote_mysql_string("asterpass");
    admin_db
        .execute_unprepared(&format!(
            "CREATE USER IF NOT EXISTS {username}@'%' IDENTIFIED BY {password}"
        ))
        .await
        .expect("mysql test user should exist");
    admin_db
        .execute_unprepared(&format!(
            "ALTER USER {username}@'%' IDENTIFIED BY {password}"
        ))
        .await
        .expect("mysql test user password should be current");

    let grant_sql = format!("GRANT ALL PRIVILEGES ON *.* TO {username}@'%'");
    admin_db
        .execute_unprepared(&grant_sql)
        .await
        .expect("mysql test user grant should succeed");
    admin_db
        .close()
        .await
        .expect("mysql test user setup connection should close");
}

fn configured_database_backend_env_value() -> Option<String> {
    std::env::var(TEST_DATABASE_BACKEND_ENV)
        .ok()
        .or_else(|| std::env::var(TEST_DATABASE_BACKEND_ALIAS_ENV).ok())
}

pub(super) fn configured_test_database_backend() -> TestDatabaseBackend {
    match configured_database_backend_env_value()
        .map(|value| value.trim().to_ascii_lowercase())
        .as_deref()
    {
        None | Some("") | Some("sqlite") => TestDatabaseBackend::Sqlite,
        Some("postgres") | Some("postgresql") => TestDatabaseBackend::Postgres,
        Some("mysql") => TestDatabaseBackend::MySql,
        Some(other) => panic!(
            "unsupported {TEST_DATABASE_BACKEND_ENV}/{TEST_DATABASE_BACKEND_ALIAS_ENV} value '{other}', expected sqlite/postgres/mysql"
        ),
    }
}

async fn start_mysql_test_container() -> aster_forge_test::mysql::MysqlTestContainer {
    let container =
        aster_forge_test::mysql::MysqlTestContainer::start(test_container_suite()).await;
    ensure_mysql_test_user_access(container.root_url(), "aster").await;
    drop_stale_test_databases(
        sea_orm::DbBackend::MySql,
        container.root_url(),
        container.stale_resources(),
    )
    .await;
    container.forget_resources(container.stale_resources());
    container
}

fn postgres_test_session_url(database_url: &str) -> String {
    let mut url = url::Url::parse(database_url).expect("postgres test URL should parse");
    url.query_pairs_mut()
        .append_pair("options", POSTGRES_TEST_SESSION_OPTIONS);
    url.to_string()
}

/// Builds the product database URL with backend-specific test credentials and limits.
fn product_database_url(database_url: &str, backend: TestDatabaseBackend) -> String {
    let mut url = url::Url::parse(database_url).expect("test database URL should parse");
    url.set_path("/asteryggdrasil");
    if backend == TestDatabaseBackend::MySql {
        url.set_username("aster")
            .expect("MySQL test URL should accept a username");
        url.set_password(Some("asterpass"))
            .expect("MySQL test URL should accept a password");
    }
    let database_url = url.to_string();
    if backend == TestDatabaseBackend::Postgres {
        postgres_test_session_url(&database_url)
    } else {
        database_url
    }
}

async fn shared_test_database_urls(backend: TestDatabaseBackend) -> (String, String) {
    match backend {
        TestDatabaseBackend::Sqlite => {
            ("sqlite::memory:".to_string(), "sqlite::memory:".to_string())
        }
        TestDatabaseBackend::Postgres => {
            let container = POSTGRES_TEST_CONTAINER
                .get_or_init(|| {
                    aster_forge_test::postgres::PostgresTestContainer::start(test_container_suite())
                })
                .await;
            (
                container.admin_url().to_string(),
                product_database_url(container.admin_url(), backend),
            )
        }
        TestDatabaseBackend::MySql => {
            let container = MYSQL_TEST_CONTAINER
                .get_or_init(start_mysql_test_container)
                .await;
            (
                container.root_url().to_string(),
                product_database_url(container.root_url(), backend),
            )
        }
    }
}

fn sanitized_database_name_prefix(name: &str) -> String {
    let sanitized = name
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() {
                ch.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect::<String>();

    let trimmed = sanitized.trim_matches('_');
    if trimmed.is_empty() {
        "asteryggdrasil".to_string()
    } else {
        trimmed.to_string()
    }
}

fn isolated_database_name(base_name: &str, max_len: usize) -> String {
    let suffix = uuid::Uuid::new_v4().simple().to_string();
    let reserved = "_it_".len() + suffix.len();
    let max_prefix_len = max_len.saturating_sub(reserved).max(1);
    let prefix = sanitized_database_name_prefix(base_name)
        .chars()
        .take(max_prefix_len)
        .collect::<String>();

    format!("{prefix}_it_{suffix}")
}

fn database_name_from_url(url: &url::Url) -> Option<String> {
    url.path_segments()
        .and_then(|segments| {
            segments
                .filter(|segment| !segment.is_empty())
                .rfind(|segment| !segment.is_empty())
                .map(str::to_string)
        })
        .filter(|value| !value.is_empty())
}

fn replace_database_name(mut url: url::Url, database_name: &str) -> String {
    url.set_path(&format!("/{database_name}"));
    url.to_string()
}

fn quote_database_identifier(backend: sea_orm::DbBackend, database_name: &str) -> String {
    match backend {
        sea_orm::DbBackend::Postgres => format!("\"{}\"", database_name.replace('"', "\"\"")),
        sea_orm::DbBackend::MySql => format!("`{}`", database_name.replace('`', "``")),
        _ => database_name.to_string(),
    }
}

fn quote_mysql_string(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

async fn provision_isolated_test_database_url_with_template(
    admin_database_url: &str,
    database_url: &str,
    template_database_name: Option<&str>,
) -> String {
    if database_url == "sqlite::memory:" || database_url.starts_with("sqlite://") {
        return database_url.to_string();
    }

    let parsed_url = url::Url::parse(database_url).expect("test database url should parse");
    let base_name =
        database_name_from_url(&parsed_url).unwrap_or_else(|| "asteryggdrasil".to_string());
    let backend = match parsed_url.scheme() {
        "postgres" | "postgresql" => sea_orm::DbBackend::Postgres,
        "mysql" => sea_orm::DbBackend::MySql,
        scheme => panic!("unsupported isolated test database URL scheme: {scheme}"),
    };

    let isolated_name = match backend {
        sea_orm::DbBackend::Postgres => isolated_database_name(&base_name, 63),
        sea_orm::DbBackend::MySql => isolated_database_name(&base_name, 64),
        _ => unreachable!("isolated database provisioning only supports postgres/mysql"),
    };

    match backend {
        sea_orm::DbBackend::Postgres => {
            let container = POSTGRES_TEST_CONTAINER
                .get_or_init(|| {
                    aster_forge_test::postgres::PostgresTestContainer::start(test_container_suite())
                })
                .await;
            let database = match template_database_name {
                Some(template) => {
                    container
                        .create_database_from_template(&isolated_name, template)
                        .await
                }
                None => container.create_database(&isolated_name).await,
            };
            postgres_test_session_url(database.url())
        }
        sea_orm::DbBackend::MySql => {
            use sea_orm::ConnectionTrait;

            let container = MYSQL_TEST_CONTAINER
                .get_or_init(start_mysql_test_container)
                .await;
            container.remember_resource(&isolated_name);

            let admin_db = open_connection(&admin_database_url).await;
            admin_db
                .execute_unprepared(&format!(
                    "CREATE DATABASE {}",
                    quote_database_identifier(backend, &isolated_name)
                ))
                .await
                .expect("isolated MySQL test database should be created");
            admin_db
                .close()
                .await
                .expect("MySQL test admin connection should close");

            replace_database_name(parsed_url, &isolated_name)
        }
        _ => unreachable!("isolated database provisioning only supports postgres/mysql"),
    }
}

async fn provision_isolated_test_database_url(
    admin_database_url: &str,
    database_url: &str,
) -> String {
    provision_isolated_test_database_url_with_template(admin_database_url, database_url, None).await
}

async fn build_postgres_database_template() -> PostgresDatabaseTemplate {
    let (admin_database_url, database_url) =
        shared_test_database_urls(TestDatabaseBackend::Postgres).await;
    let template_database_url =
        provision_isolated_test_database_url(&admin_database_url, &database_url).await;

    let db = open_connection(&template_database_url).await;

    aster_yggdrasil_migration::Migrator::run(
        &db,
        aster_yggdrasil::runtime::clock::system_clock(),
        &super::client_secret_keys(),
    )
        .await
        .map(drop)
        .expect("postgres template database migrations should succeed");
    db.close()
        .await
        .expect("postgres template database should close cleanly");

    let template_database_name = url::Url::parse(&template_database_url)
        .ok()
        .and_then(|url| database_name_from_url(&url))
        .expect("postgres template database name should exist");

    PostgresDatabaseTemplate {
        database_name: template_database_name,
    }
}

async fn resolve_test_database_url_for(backend: TestDatabaseBackend) -> String {
    let (admin_database_url, database_url) = shared_test_database_urls(backend).await;
    match backend {
        TestDatabaseBackend::Postgres => {
            let template = POSTGRES_DATABASE_TEMPLATE
                .get_or_init(build_postgres_database_template)
                .await;
            provision_isolated_test_database_url_with_template(
                &admin_database_url,
                &database_url,
                Some(&template.database_name),
            )
            .await
        }
        _ => provision_isolated_test_database_url(&admin_database_url, &database_url).await,
    }
}

pub(super) async fn resolve_test_database_url() -> String {
    resolve_test_database_url_for(configured_test_database_backend()).await
}

pub async fn postgres_test_database_url() -> String {
    resolve_test_database_url_for(TestDatabaseBackend::Postgres).await
}

pub async fn mysql_test_database_url() -> String {
    resolve_test_database_url_for(TestDatabaseBackend::MySql).await
}

/// Provisions an isolated PostgreSQL database with **no** migrations applied,
/// for tests that replay partial migration sequences against legacy data.
pub async fn empty_postgres_test_database_url() -> String {
    let (admin_database_url, database_url) =
        shared_test_database_urls(TestDatabaseBackend::Postgres).await;
    provision_isolated_test_database_url(&admin_database_url, &database_url).await
}

/// Provisions an isolated MySQL database with **no** migrations applied.
pub async fn empty_mysql_test_database_url() -> String {
    let (admin_database_url, database_url) =
        shared_test_database_urls(TestDatabaseBackend::MySql).await;
    provision_isolated_test_database_url(&admin_database_url, &database_url).await
}

pub(super) fn should_use_mysql_schema_template(database_url: &str) -> bool {
    database_url.starts_with("mysql://")
        && configured_test_database_backend() == TestDatabaseBackend::MySql
}

async fn load_mysql_schema_template(
    db: &sea_orm::DatabaseConnection,
    database_name: String,
) -> MySqlSchemaTemplate {
    use sea_orm::{ConnectionTrait, Statement};

    let tables = db
        .query_all_raw(Statement::from_string(
            sea_orm::DbBackend::MySql,
            "SHOW FULL TABLES WHERE Table_type = 'BASE TABLE'",
        ))
        .await
        .expect("mysql schema template should list tables");

    let mut table_names: Vec<String> = tables
        .into_iter()
        .map(|row| {
            row.try_get_by_index(0)
                .expect("mysql schema template table name should exist")
        })
        .collect();
    table_names.sort();

    let mut create_table_sql = Vec::with_capacity(table_names.len());
    for table_name in &table_names {
        let ddl_row = db
            .query_one_raw(Statement::from_string(
                sea_orm::DbBackend::MySql,
                format!(
                    "SHOW CREATE TABLE {}",
                    quote_database_identifier(sea_orm::DbBackend::MySql, table_name)
                ),
            ))
            .await
            .expect("mysql schema template should load table ddl")
            .expect("mysql schema template show create table should return one row");

        let ddl: String = ddl_row
            .try_get_by_index(1)
            .expect("mysql schema template ddl should exist");
        create_table_sql.push(ddl);
    }

    MySqlSchemaTemplate {
        database_name,
        create_table_sql,
    }
}

async fn build_mysql_schema_template() -> MySqlSchemaTemplate {
    let (admin_database_url, database_url) =
        shared_test_database_urls(TestDatabaseBackend::MySql).await;
    let template_database_url =
        provision_isolated_test_database_url(&admin_database_url, &database_url).await;

    let db = open_connection(&template_database_url).await;

    aster_yggdrasil_migration::Migrator::run(
        &db,
        aster_yggdrasil::runtime::clock::system_clock(),
        &super::client_secret_keys(),
    )
        .await
        .map(drop)
        .expect("mysql schema template migrations should succeed");

    let template_database_name = url::Url::parse(&template_database_url)
        .ok()
        .and_then(|url| database_name_from_url(&url))
        .expect("mysql schema template database name should exist");

    load_mysql_schema_template(&db, template_database_name).await
}

pub(super) async fn clone_mysql_schema_from_template(db: &sea_orm::DatabaseConnection) {
    use sea_orm::ConnectionTrait;

    let template = MYSQL_SCHEMA_TEMPLATE
        .get_or_init(build_mysql_schema_template)
        .await;

    set_foreign_key_checks(db, false)
        .await
        .expect("mysql schema clone should disable foreign key checks");

    // FULLTEXT indexes take the session's stopword setting when created;
    // match the search migration, which creates them with stopwords off.
    db.execute_unprepared("SET SESSION innodb_ft_enable_stopword = OFF")
        .await
        .expect("mysql schema clone should disable full-text stopwords");
    for ddl in &template.create_table_sql {
        db.execute_unprepared(ddl)
            .await
            .expect("mysql schema clone should create table");
    }
    db.execute_unprepared("SET SESSION innodb_ft_enable_stopword = ON")
        .await
        .expect("mysql schema clone should restore full-text stopwords");

    // The schema is copied without data; the migration histories (Forge's, then the
    // product's) are copied too, so the clone reads as fully migrated.
    for history in ["aster_forge_migrations", "seaql_migrations"] {
        db.execute_unprepared(&format!(
            "INSERT INTO {history} SELECT * FROM {}.{history}",
            quote_database_identifier(sea_orm::DbBackend::MySql, &template.database_name)
        ))
        .await
        .expect("mysql schema clone should copy the migration history rows");
    }

    set_foreign_key_checks(db, true)
        .await
        .expect("mysql schema clone should restore foreign key checks");
}
