//! First-run setup writes the site URL first, in a transaction of its own, then runs the
//! first-account flow: a setup whose account step fails is not complete, and its retry
//! overwrites the URL.
#![expect(
    clippy::indexing_slicing,
    reason = "Test-only code: assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]

use actix_web::http::Method;
use aster_forge_db::ExecuteSql;
use sea_orm::DbBackend;
use serde_json::json;

use super::{PASSWORD, post_from, send};

const FAIL_PROFILE_INSERTS: &str = "aster_test_fail_profile_inserts";

/// Makes every `account_profiles` insert fail, so the first-account step fails after the site
/// URL was saved; with `fail` false, lifts it again.
async fn profile_inserts_fail(db: &sea_orm::DatabaseConnection, fail: bool) {
    let backend = db.get_database_backend();
    let statements: Vec<String> = match (backend, fail) {
        (DbBackend::Sqlite, true) => vec![format!(
            "CREATE TRIGGER {FAIL_PROFILE_INSERTS} BEFORE INSERT ON account_profiles \
             BEGIN SELECT RAISE(ABORT, 'injected'); END"
        )],
        (DbBackend::Sqlite | DbBackend::MySql, false) => {
            vec![format!("DROP TRIGGER {FAIL_PROFILE_INSERTS}")]
        }
        (DbBackend::MySql, true) => vec![format!(
            "CREATE TRIGGER {FAIL_PROFILE_INSERTS} BEFORE INSERT ON account_profiles \
             FOR EACH ROW SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'injected'"
        )],
        (DbBackend::Postgres, true) => vec![
            format!(
                "CREATE FUNCTION {FAIL_PROFILE_INSERTS}() RETURNS trigger AS $$ \
                 BEGIN RAISE EXCEPTION 'injected'; END; $$ LANGUAGE plpgsql"
            ),
            format!(
                "CREATE TRIGGER {FAIL_PROFILE_INSERTS} BEFORE INSERT ON account_profiles \
                 FOR EACH ROW EXECUTE FUNCTION {FAIL_PROFILE_INSERTS}()"
            ),
        ],
        (DbBackend::Postgres, false) => vec![
            format!("DROP TRIGGER {FAIL_PROFILE_INSERTS} ON account_profiles"),
            format!("DROP FUNCTION {FAIL_PROFILE_INSERTS}()"),
        ],
        (other, _) => panic!("no test trigger for {other:?}"),
    };
    // MySQL runs CREATE/DROP TRIGGER only outside the prepared-statement protocol (error 1295).
    for sql in statements {
        db.execute_unprepared_sql(&sql, None)
            .await
            .expect("test trigger statement");
    }
}

fn setup_body(site: &str) -> serde_json::Value {
    json!({
        "username": "admin",
        "email": "admin@example.com",
        "password": PASSWORD,
        "public_site_url": site,
    })
}

#[actix_web::test]
async fn a_failed_setup_stays_open_and_its_retry_overwrites_the_site_url() {
    let state = crate::common::setup().await;
    let app = create_test_app!(state.clone());

    profile_inserts_fail(state.writer_db(), true).await;
    let failed = post_from(
        &app,
        "/api/v1/auth/setup",
        crate::common::BROWSER_ORIGIN,
        setup_body("https://a.example.org"),
    )
    .await;
    assert!(
        failed.status >= 500,
        "the account step failed: {}",
        failed.body
    );
    assert!(failed.access.is_none());
    let check = send(&app, Method::GET, "/api/v1/auth/check", None).await;
    assert_eq!(check.body["data"]["initialized"], false, "{}", check.body);

    profile_inserts_fail(state.writer_db(), false).await;
    // The failed setup saved its site URL: the retry comes from that site.
    let retried = post_from(
        &app,
        "/api/v1/auth/setup",
        "https://a.example.org",
        setup_body("https://b.example.org"),
    )
    .await;
    assert_eq!(retried.status, 200, "{}", retried.body);
    let admin = retried.access.expect("the setup signs in");
    let check = send(&app, Method::GET, "/api/v1/auth/check", None).await;
    assert_eq!(check.body["data"]["initialized"], true);

    let site = send(
        &app,
        Method::GET,
        "/api/v1/admin/config/public_site_url",
        Some(&admin),
    )
    .await;
    assert_eq!(site.status, 200, "{}", site.body);
    let stored = site.body["data"].to_string();
    assert!(
        stored.contains("https://b.example.org"),
        "overwritten: {stored}"
    );
    assert!(!stored.contains("https://a.example.org"), "{stored}");

    // A completed setup never runs again, and never rewrites the URL.
    let late = post_from(
        &app,
        "/api/v1/auth/setup",
        "https://b.example.org",
        setup_body("https://c.example.org"),
    )
    .await;
    assert_eq!(late.status, 400, "{}", late.body);
    let site = send(
        &app,
        Method::GET,
        "/api/v1/admin/config/public_site_url",
        Some(&admin),
    )
    .await;
    assert!(
        !site.body["data"]
            .to_string()
            .contains("https://c.example.org")
    );
}
