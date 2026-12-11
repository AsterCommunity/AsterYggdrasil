//! Startup on a restored pre-adoption database (`tmp/ygg-pre-adoption-db`, see its MANIFEST.md):
//! ignored, run by `crates/aster_yggdrasil_migration/scripts/check-seeded-adoption.sh`, which
//! restores a copy and passes its URL in `YGG_SEEDED_DATABASE_URL`.

use super::observability_startup_tests::{TestRuntimeRoot, isolated_config};
use super::prepare_common_state;
use std::sync::Arc;

/// The variable holding the restored copy's URL, set by the seeded check script.
const SEEDED_URL_VARIABLE: &str = "YGG_SEEDED_DATABASE_URL";

/// The product's real startup path opens an upgraded pre-adoption database: the adoption
/// migrations run and every startup check passes (schema readiness, config defaults, the sealed
/// signing key and SMTP password). A second start with the same configuration opens the upgraded
/// database as it is, so the secrets sealed by the first start open with the same master key.
#[tokio::test]
#[ignore = "needs a restored pre-adoption database: crates/aster_yggdrasil_migration/scripts/check-seeded-adoption.sh"]
async fn a_seeded_pre_adoption_database_starts_and_starts_again() {
    let url = std::env::var(SEEDED_URL_VARIABLE).unwrap_or_else(|_| {
        panic!("{SEEDED_URL_VARIABLE} names the restored copy; see check-seeded-adoption.sh")
    });
    let root = TestRuntimeRoot::create();
    let mut config = isolated_config(root.path());
    config.database.url = Some(url.into());
    let config = Arc::new(config);

    for start in ["the upgrading start", "the start after the upgrade"] {
        let prepared = prepare_common_state(Arc::clone(&config))
            .await
            .unwrap_or_else(|error| panic!("{start} should succeed: {error}"));
        drop(prepared);
    }
}
