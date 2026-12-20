use aster_forge_external_auth::provider::parse_external_auth_provider_options;
use aster_yggdrasil_model::entities::external_auth_provider;
use aster_yggdrasil_model::types::external_auth::{
    ExternalAuthAccountCreation, ExternalAuthProtocol, ExternalAuthProviderKind,
    StoredExternalAuthProviderOptions,
};
use sea_orm::{ActiveModelTrait as _, ActiveValue::Set};

use super::ensure_microsoft_tenant_options;
use crate::db::repository::external_auth_provider_repo;

const LEGACY_ISSUER_URL: &str =
    "https://login.microsoftonline.com/01234567-89ab-cdef-0123-456789abcdef/v2.0";
const LEGACY_TENANT: &str = "01234567-89ab-cdef-0123-456789abcdef";
const NO_OPTIONS: &str = "{}";

async fn migrated_test_db() -> sea_orm::DatabaseConnection {
    let db_cfg = aster_forge_db::DatabaseConfig {
        url: "sqlite::memory:".into(),
        pool_size: 1,
        retry_count: 0,
    };
    let db = crate::db::connection::open_test_writer(&db_cfg)
        .await
        .expect("test database should connect");
    aster_yggdrasil_migration::Migrator::run(
        &db,
        crate::runtime::clock::system_clock(),
        &crate::runtime::test_support::secret_keys(),
    )
    .await
    .expect("test database migrations should run");
    db
}

fn microsoft_row(
    key: &'static str,
    options: &str,
    issuer_url: Option<String>,
) -> external_auth_provider::ActiveModel {
    let now = crate::runtime::clock::system_clock()
        .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
        .expect("the system clock should read");
    external_auth_provider::ActiveModel {
        id: sea_orm::ActiveValue::NotSet,
        key: Set(key.to_string()),
        display_name: Set(key.to_string()),
        icon_url: Set(None),
        provider_kind: Set(ExternalAuthProviderKind::Microsoft),
        protocol: Set(ExternalAuthProtocol::Oidc),
        options: Set(StoredExternalAuthProviderOptions(options.to_string())),
        issuer_url: Set(issuer_url),
        authorization_url: Set(None),
        token_url: Set(None),
        userinfo_url: Set(None),
        client_id: Set("client".to_string()),
        sealed_client_secret: Set(None),
        scopes: Set("openid".to_string()),
        enabled: Set(true),
        account_creation: Set(ExternalAuthAccountCreation::AfterMailConfirmation),
        subject_claim: Set(None),
        username_claim: Set(None),
        display_name_claim: Set(None),
        email_claim: Set(None),
        email_verified_claim: Set(None),
        groups_claim: Set(None),
        avatar_url_claim: Set(None),
        allowed_domains: Set(None),
        authoritative_domains: Set(None),
        trusted_tenant: Set(None),
        created_at: Set(now),
        updated_at: Set(now),
    }
}

async fn find_row(
    db: &sea_orm::DatabaseConnection,
    kind: ExternalAuthProviderKind,
    key: &str,
) -> external_auth_provider::Model {
    external_auth_provider_repo::find_by_kind_key(db, kind, key)
        .await
        .expect("the provider lookup should succeed")
        .expect("the provider row should exist")
}

fn stored_tenant(row: &external_auth_provider::Model) -> Option<String> {
    parse_external_auth_provider_options(row.options.as_ref())
        .expect("the stored options should parse")
        .microsoft
        .map(|options| options.tenant)
}

#[tokio::test]
async fn backfills_the_tenant_of_a_pre_options_row_and_clears_the_issuer_url() {
    let db = migrated_test_db().await;
    microsoft_row("legacy", NO_OPTIONS, Some(LEGACY_ISSUER_URL.to_string()))
        .insert(&db)
        .await
        .expect("the legacy provider row should insert");

    let migrated = ensure_microsoft_tenant_options(&db)
        .await
        .expect("the backfill should succeed");
    assert_eq!(migrated, 1);

    let row = find_row(&db, ExternalAuthProviderKind::Microsoft, "legacy").await;
    assert_eq!(row.issuer_url, None);
    assert_eq!(stored_tenant(&row).as_deref(), Some(LEGACY_TENANT));

    // The next boot finds nothing left to rewrite.
    let migrated_again = ensure_microsoft_tenant_options(&db)
        .await
        .expect("the second backfill should succeed");
    assert_eq!(migrated_again, 0);
}

#[tokio::test]
async fn leaves_rows_that_already_carry_options_untouched() {
    let db = migrated_test_db().await;
    microsoft_row("modern", r#"{"microsoft":{"tenant":"fabrikam"}}"#, None)
        .insert(&db)
        .await
        .expect("the modern provider row should insert");

    let migrated = ensure_microsoft_tenant_options(&db)
        .await
        .expect("the backfill should succeed");
    assert_eq!(migrated, 0);

    let row = find_row(&db, ExternalAuthProviderKind::Microsoft, "modern").await;
    assert_eq!(row.issuer_url, None);
    assert_eq!(stored_tenant(&row).as_deref(), Some("fabrikam"));
}

#[tokio::test]
async fn leaves_unreadable_options_and_unusable_issuer_urls_untouched() {
    let db = migrated_test_db().await;
    microsoft_row(
        "unreadable",
        "not-json",
        Some(LEGACY_ISSUER_URL.to_string()),
    )
    .insert(&db)
    .await
    .expect("the unreadable provider row should insert");
    microsoft_row("no-issuer", NO_OPTIONS, None)
        .insert(&db)
        .await
        .expect("the issuer-less provider row should insert");
    microsoft_row("bad-issuer", NO_OPTIONS, Some("not-a-url".to_string()))
        .insert(&db)
        .await
        .expect("the bad-issuer provider row should insert");

    let migrated = ensure_microsoft_tenant_options(&db)
        .await
        .expect("the backfill should succeed and set the broken rows aside");
    assert_eq!(migrated, 0);

    let unreadable = find_row(&db, ExternalAuthProviderKind::Microsoft, "unreadable").await;
    assert_eq!(unreadable.issuer_url.as_deref(), Some(LEGACY_ISSUER_URL));
    // The stored options stay byte-for-byte: the repair never rewrites a row it cannot read.
    assert_eq!(unreadable.options.as_ref(), "not-json");

    let no_issuer = find_row(&db, ExternalAuthProviderKind::Microsoft, "no-issuer").await;
    assert_eq!(no_issuer.issuer_url, None);
    assert_eq!(stored_tenant(&no_issuer), None);

    let bad_issuer = find_row(&db, ExternalAuthProviderKind::Microsoft, "bad-issuer").await;
    assert_eq!(bad_issuer.issuer_url.as_deref(), Some("not-a-url"));
    assert_eq!(stored_tenant(&bad_issuer), None);
}

#[tokio::test]
async fn only_scans_microsoft_rows() {
    let db = migrated_test_db().await;
    let mut github = microsoft_row(
        "gh",
        NO_OPTIONS,
        Some("https://github.example/.well-known/openid-configuration".to_string()),
    );
    github.provider_kind = Set(ExternalAuthProviderKind::GitHub);
    github
        .insert(&db)
        .await
        .expect("the github provider row should insert");

    let migrated = ensure_microsoft_tenant_options(&db)
        .await
        .expect("the backfill should succeed");
    assert_eq!(migrated, 0);

    let row = find_row(&db, ExternalAuthProviderKind::GitHub, "gh").await;
    assert_eq!(
        row.issuer_url.as_deref(),
        Some("https://github.example/.well-known/openid-configuration")
    );
    assert_eq!(stored_tenant(&row), None);
}

fn oidc_row(key: &'static str) -> external_auth_provider::ActiveModel {
    let now = crate::runtime::clock::system_clock()
        .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
        .expect("the system clock should read");
    external_auth_provider::ActiveModel {
        id: sea_orm::ActiveValue::NotSet,
        key: Set(key.to_string()),
        display_name: Set(key.to_string()),
        icon_url: Set(None),
        provider_kind: Set(ExternalAuthProviderKind::Oidc),
        protocol: Set(ExternalAuthProtocol::Oidc),
        options: Set(StoredExternalAuthProviderOptions(NO_OPTIONS.to_string())),
        issuer_url: Set(None),
        authorization_url: Set(None),
        token_url: Set(None),
        userinfo_url: Set(None),
        client_id: Set("client".to_string()),
        sealed_client_secret: Set(None),
        scopes: Set("openid".to_string()),
        enabled: Set(true),
        account_creation: Set(ExternalAuthAccountCreation::AfterMailConfirmation),
        subject_claim: Set(None),
        username_claim: Set(None),
        display_name_claim: Set(None),
        email_claim: Set(None),
        email_verified_claim: Set(None),
        groups_claim: Set(None),
        avatar_url_claim: Set(None),
        allowed_domains: Set(None),
        authoritative_domains: Set(None),
        trusted_tenant: Set(None),
        created_at: Set(now),
        updated_at: Set(now),
    }
}

#[tokio::test]
async fn the_by_kind_page_counts_and_items_come_from_one_filter() {
    use aster_forge_api::PageLimit;

    let db = migrated_test_db().await;
    oidc_row("oidc")
        .insert(&db)
        .await
        .expect("the oidc provider row should insert");

    // A kind outside the supported set yields an empty page: the SQL count and the items
    // share one filter, so `total` never counts rows the service would hide (#237).
    let page = external_auth_provider_repo::find_enabled_by_kind_cursor(
        &db,
        ExternalAuthProviderKind::Oidc,
        PageLimit::new(10, 100),
        None,
        std::iter::empty::<ExternalAuthProviderKind>(),
    )
    .await
    .expect("the restricted page should query");
    assert_eq!(page.total, 0);
    assert!(page.items.is_empty());
    assert!(page.next_cursor.is_none());

    let page = external_auth_provider_repo::find_enabled_by_kind_cursor(
        &db,
        ExternalAuthProviderKind::Oidc,
        PageLimit::new(10, 100),
        None,
        [ExternalAuthProviderKind::Oidc],
    )
    .await
    .expect("the supported page should query");
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.total, 1);
    assert!(
        page.items.iter().any(|provider| provider.key == "oidc"),
        "the supported page should carry the enabled provider"
    );
}
