//! Test application state assembly: the migrated-and-seeded database handles, the
//! integration test configuration and the [`AppState`] built the way startup does.

use aster_forge_audit::{AuditLogStore, AuditWriter};
use aster_forge_config::system::{ConfigSyncRuntime, SystemConfigStore, SystemConfigStoreConfig};
use aster_forge_db::schema::{ForgeReady, ForgeStore};
use aster_forge_mail::MailOutboxStore;
use aster_forge_utils::id::RuntimeId;
use aster_yggdrasil::config::definitions::DEPRECATED_SYSTEM_CONFIG_KEYS;
use aster_yggdrasil::config::mail::{MAIL_FROM_ADDRESS, MAIL_SMTP_HOST};
use aster_yggdrasil::config::{Config, PRODUCT_NAMESPACE};
use aster_yggdrasil::runtime::accounts::{AccountKernel, AccountKernelInputs};
use aster_yggdrasil::runtime::{AppState, AppStateParts};
use aster_yggdrasil::services::mail::outbox::{
    OutboxMailHandler, OutboxMailHandlerParts, mail_outbox,
};
use std::sync::Arc;

use super::{rate_limit, secret_keys};

/// An opened, migrated database: the handles, Forge's proof its tables were migrated, and the
/// clock the stores connected from that proof read.
pub(super) struct TestDatabase {
    handles: aster_forge_db::DbHandles,
    ready: ForgeReady,
    clock: aster_forge_db::clock::Clock,
}

/// Opens `database_url` and runs the migrations as startup does. On an already migrated
/// database (a peer instance, a MySQL schema clone) the run applies nothing and only returns
/// the proof the stores connect from.
pub(super) async fn open_database(
    database_url: &str,
    clock: aster_forge_db::clock::Clock,
) -> TestDatabase {
    let writer = super::database::open_writer(database_url).await;
    let ready =
        aster_yggdrasil_migration::Migrator::run(writer.writer(), clock.clone(), &secret_keys())
            .await
            .expect("test database migrations should run");
    let handles = writer
        .attach_reader()
        .await
        .expect("the test database reader should attach");
    TestDatabase {
        handles,
        ready,
        clock,
    }
}

/// A fresh database for `database_url`, migrated and seeded as a first start seeds it:
/// the setting defaults, the built-in session forward servers and the signature key.
pub(super) async fn migrated_database(
    database_url: &str,
    clock: aster_forge_db::clock::Clock,
) -> TestDatabase {
    if super::database::should_use_mysql_schema_template(database_url) {
        let writer = super::database::open_writer(database_url).await;
        super::database::clone_mysql_schema_from_template(writer.writer()).await;
        writer
            .close()
            .await
            .expect("the schema clone connection should close");
    }
    let database = open_database(database_url, clock).await;
    let system_config = system_config_store(&database.ready);
    let writer = database.handles.writer();
    aster_yggdrasil::services::ops::config::ensure_defaults(&system_config)
        .await
        .expect("system config defaults should seed");
    aster_yggdrasil::services::yggdrasil::session_forward::ensure_builtin_servers(
        writer,
        aster_yggdrasil::runtime::clock::system_clock()
            .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
            .expect("the system clock should read"),
    )
    .await
    .expect("yggdrasil session forward defaults should seed");
    aster_yggdrasil::services::user::group::ensure_default_group(
        writer,
        aster_yggdrasil::runtime::clock::system_clock()
            .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
            .expect("the system clock should read"),
    )
    .await
    .expect("the default user group should seed");
    aster_yggdrasil::services::yggdrasil::signature::ensure_signature_key(
        &system_config,
        writer,
        &secret_keys(),
    )
    .await
    .expect("yggdrasil signature key should initialize");
    database
}

/// Forge's system config store with the product registry, as startup connects it.
fn system_config_store(ready: &ForgeReady) -> SystemConfigStore {
    SystemConfigStore::connect(
        ready,
        SystemConfigStoreConfig::new(&super::CONFIG_REGISTRY, DEPRECATED_SYSTEM_CONFIG_KEYS),
    )
    .expect("the test system config store should connect")
}

/// The integration test configuration: a per-test temp dir, a fixed JWT secret, insecure
/// bootstrap cookies (plain HTTP test requests) and no per-IP rate limits.
pub(super) fn test_config(database_url: &str) -> Config {
    let test_dir = format!("/tmp/asteryggdrasil-test-{}", uuid::Uuid::new_v4());
    let temp_dir = format!("{test_dir}/temp");
    std::fs::create_dir_all(&temp_dir).expect("test temp dir should exist");
    Config {
        server: aster_yggdrasil::config::ServerConfig {
            temp_dir,
            ..Default::default()
        },
        database: aster_forge_db::DatabaseConfigInput {
            url: Some(database_url.into()),
            pool_size: 1,
            retry_count: 0,
        },
        auth: aster_yggdrasil::config::AuthConfig {
            jwt_secret: secrecy::SecretString::from(
                "test-secret-key-for-integration-tests".to_string(),
            ),
            ..Default::default()
        },
        // The key the test databases' migrations sealed with, as one configuration holds it.
        secrets: aster_yggdrasil::config::secrets::SecretsConfig {
            master_key: aster_forge_crypto::MasterKey::new(super::TEST_MASTER_KEY)
                .expect("the test master key is valid"),
        },
        rate_limit: aster_yggdrasil::config::RateLimitConfig {
            enabled: false,
            ..Default::default()
        },
        ..Default::default()
    }
}

/// What [`build_state_inner`] does with the account flows' worker it connects.
#[derive(Clone, Copy)]
pub(super) enum FlowWorkerStart {
    /// The worker runs on the test's runtime until the runtime ends, as the role's component
    /// runs it in a server process.
    Run,
    /// The worker starts and ends at once: every request the flows queue is refused, which is
    /// what a process whose mail worker stopped looks like.
    StopAgain,
}

/// Builds the state the way startup does, on `database`: the Forge stores from its proof,
/// the runtime settings loaded from the stored rows, and mail going to `mailbox`.
pub(super) async fn build_state(
    database: TestDatabase,
    config: Config,
    mail_sender: Arc<dyn aster_forge_mail::MailSender>,
    time_source: Arc<dyn aster_forge_utils::time::TimeSource>,
) -> AppState {
    build_state_inner(
        database,
        config,
        mail_sender,
        time_source,
        FlowWorkerStart::Run,
    )
    .await
}

/// [`build_state`], with the account flows' worker ended again: a flow that queues a mail
/// gets `RequestRefused::WorkerStopped` for it.
pub(super) async fn build_state_without_flow_worker(
    database: TestDatabase,
    config: Config,
    mail_sender: Arc<dyn aster_forge_mail::MailSender>,
    time_source: Arc<dyn aster_forge_utils::time::TimeSource>,
) -> AppState {
    build_state_inner(
        database,
        config,
        mail_sender,
        time_source,
        FlowWorkerStart::StopAgain,
    )
    .await
}

async fn build_state_inner(
    database: TestDatabase,
    config: Config,
    mail_sender: Arc<dyn aster_forge_mail::MailSender>,
    time_source: Arc<dyn aster_forge_utils::time::TimeSource>,
    flow_worker_start: FlowWorkerStart,
) -> AppState {
    let TestDatabase {
        handles,
        ready,
        clock,
    } = database;
    let config = Arc::new(config);
    drop(aster_yggdrasil::config::set_config_for_test(Arc::clone(
        &config,
    )));

    let system_config = system_config_store(&ready);
    let runtime_config = Arc::new(
        aster_yggdrasil::config::RuntimeConfig::load_at_startup(
            system_config
                .list_all()
                .await
                .expect("the stored settings should list"),
        )
        .expect("the stored settings should load"),
    );
    let audit_store = AuditLogStore::connect(&ready, handles.clone())
        .expect("the test audit store should connect");
    let mail_outbox_store = MailOutboxStore::connect(&ready, RuntimeId::generate())
        .expect("the test mail outbox store should connect");
    let cache = rate_limit::test_cache(&config.cache).await;
    let audit_writer = Arc::new(AuditWriter::new(audit_store.clone()));
    let mail_outbox = mail_outbox(
        mail_outbox_store.clone(),
        OutboxMailHandler::new(OutboxMailHandlerParts {
            runtime_config: Arc::clone(&runtime_config),
            system_config: system_config.clone(),
            mail_sender: Arc::clone(&mail_sender),
            audit_writer: Arc::clone(&audit_writer),
            audit_store: audit_store.clone(),
        }),
    );
    let rate_limiter =
        rate_limit::rate_limiter_for(&cache, &config.rate_limit, Arc::clone(&time_source)).await;
    let task_queue = aster_forge_tasks::TaskQueue::new(
        aster_forge_tasks::TaskStore::connect(&ready, RuntimeId::generate())
            .expect("the test task store should connect"),
        PRODUCT_NAMESPACE,
    );
    let texture_storage =
        aster_yggdrasil::texture_storage::create_texture_store(&config.texture_storage)
            .expect("test object storage should initialize");
    let (accounts, flow_worker) = AccountKernel::connect(
        &ready,
        AccountKernelInputs {
            auth: &config.auth,
            master_key: &config.secrets.master_key,
            runtime_config: &runtime_config,
            runtime_id: RuntimeId::generate(),
            audit_store: &audit_store,
            mail_wakeup: mail_outbox.wakeup().clone(),
            rate_limit: &config.rate_limit,
            cache: Arc::clone(&cache),
            rate_limiter: rate_limiter.clone(),
            tasks: task_queue.clone(),
            purge_effects: aster_yggdrasil::services::commit_effects::EffectHandles::new(
                Arc::clone(&cache),
                handles.writer().clone(),
                clock.clone(),
                Arc::clone(&texture_storage),
            ),
            time_source: Arc::new(aster_forge_utils::time::SystemClock),
        },
    )
    .await
    .expect("the test account kernel should connect");
    let state = AppState::from_parts(AppStateParts {
        rate_limiter,
        time_source,
        db_handles: handles,
        config: Arc::clone(&config),
        runtime_config,
        cache,
        texture_storage,
        mail_sender,
        config_sync: ConfigSyncRuntime::disabled(PRODUCT_NAMESPACE, RuntimeId::generate()),
        metrics: aster_forge_metrics::NoopMetrics::arc(),
        audit_writer,
        audit_store,
        system_config,
        mail_outbox_store,
        clock,
        runtime_lease_store: aster_forge_runtime::RuntimeLeaseDbStore::connect(&ready, ())
            .expect("the test runtime lease store should connect"),
        scheduled_task_store: aster_forge_tasks::ScheduledTaskDbStore::connect(&ready, ())
            .expect("the test scheduled task store should connect"),
        mail_outbox,
        accounts,
        task_queue,
        logging_health: Arc::new(aster_forge_logging::SinkHealth::default),
    })
    .expect("integration test AppState should build");

    // Mail goes to the in-memory mailbox; SMTP settings only have to be complete for the
    // outbox to deliver. They are stored, as an administrator saves them, so the mail-only
    // switches (activation, sign-in codes) accept being turned on.
    super::store_setting(&state, MAIL_SMTP_HOST.key(), "smtp.example.com").await;
    super::store_setting(&state, MAIL_FROM_ADDRESS.key(), "noreply@example.com").await;

    // The runtime component bundle never runs in this process, so start the
    // writer here for audit-writing endpoints under test.
    state
        .audit_writer()
        .start()
        .await
        .expect("integration test audit writer should start");
    match flow_worker_start {
        FlowWorkerStart::Run => {
            // The account flows' worker runs on the test's runtime until the runtime ends, as
            // the role's component runs it in a server process.
            tokio::spawn(flow_worker.run(std::future::pending()));
        }
        FlowWorkerStart::StopAgain => {
            // Started, then ended at once: every request the flows queue from here on is
            // refused (the queue's `Stopped` answer), as in a process whose worker stopped.
            drop(flow_worker.run(std::future::pending::<()>()));
        }
    }

    state
}
