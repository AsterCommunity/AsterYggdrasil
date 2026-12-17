use std::collections::BTreeMap;

use sea_orm::{DatabaseConnection, DbBackend, MockDatabase, Value};

use crate::errors::AsterError;

/// A `mysql://` server whose first answer to Forge's server check is `version`, without the
/// Aria engine.
fn mysql_server(version: &str) -> DatabaseConnection {
    // A mock row reads its columns in key order: the version, then the Aria engine count.
    MockDatabase::new(DbBackend::MySql)
        .append_query_results([vec![BTreeMap::from([
            ("a_version", Value::from(version)),
            ("b_aria", Value::BigInt(Some(0))),
        ])]])
        .into_connection()
}

/// The server check is Forge's (`aster_forge_db::check_server`, whose versions and servers Forge
/// tests): the offline migration carries its refusal through the CLI's error unchanged, as a
/// configuration error.
#[tokio::test]
async fn a_refused_server_carries_forges_reason() {
    let refusal = aster_forge_db::check_server(&mysql_server("8.0.18"))
        .await
        .expect_err("Forge refuses MySQL 8.0.18");
    let carried = aster_forge_db::check_server(&mysql_server("8.0.18"))
        .await
        .map_err(AsterError::from)
        .expect_err("the CLI carries the refusal");

    assert_eq!(carried.to_string(), refusal.to_string());
    assert!(
        carried.to_string().contains("8.0.18") && carried.to_string().contains("8.0.19"),
        "the reason names the server's version and Forge's minimum: {carried}"
    );
    assert_eq!(carried.code(), AsterError::config_error("").code());
}
