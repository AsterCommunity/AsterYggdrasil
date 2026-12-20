//! Build script: refuse to compile this crate's test-only `test-support` feature into a
//! release-profile build.
//!
//! The `test-support` feature exposes the synthetic pre-adoption fixture rows
//! (`adoption_fixture`) the application's upgrade tests seed. Those rows belong in test
//! binaries only. The application enables the feature through its `[dev-dependencies]`, but
//! Cargo unifies features across the dependency graph, so a crate that enabled it through
//! normal `[dependencies]` would compile the fixture into its shipping binary. A
//! release-profile build with the feature on fails here (the same guard `aster_forge_db`
//! runs for its test hooks).
//!
//! Cargo sets `PROFILE` to `release` for the `release` and `bench` profiles and every custom
//! profile that inherits from `release`, and to `debug` for `dev` and `test`. Optimization
//! level and debug assertions are deliberately not read: dev profiles raise `opt-level` for
//! faster test runs and release-derived profiles may turn debug assertions back on.
//!
//! # Escape hatch
//!
//! Release-profile test runs that legitimately need the feature (`cargo test --release`)
//! set `ASTER_YGG_MIGRATION_ALLOW_TEST_SUPPORT_IN_RELEASE=1`. Any other value is rejected so
//! a typo cannot silently disable the guard. The variable is test-only: never set it for a
//! build that ships.

use std::env;

const FEATURE_ENV: &str = "CARGO_FEATURE_TEST_SUPPORT";
const ESCAPE_HATCH_ENV: &str = "ASTER_YGG_MIGRATION_ALLOW_TEST_SUPPORT_IN_RELEASE";

fn main() {
    // Any explicit `rerun-if` directive replaces Cargo's default "rerun when any package file
    // changes", so name the script itself too. `PROFILE` and `CARGO_FEATURE_*` need no
    // directive: a different profile or feature set is already a separate build-script
    // fingerprint.
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-env-changed={ESCAPE_HATCH_ENV}");

    let test_support = env::var_os(FEATURE_ENV).is_some();
    let release_profile = env::var("PROFILE").is_ok_and(|profile| profile == "release");
    if !(test_support && release_profile) {
        return;
    }

    let escape_hatch = env::var(ESCAPE_HATCH_ENV).ok();
    if escape_hatch.as_deref() == Some("1") {
        println!(
            "cargo::warning=the test-only `test-support` feature of `aster_yggdrasil_migration` \
             is enabled in a release-profile build because {ESCAPE_HATCH_ENV}=1; the result \
             contains the synthetic fixture rows and must not ship"
        );
        return;
    }

    for line in violation_message(escape_hatch.as_deref()) {
        println!("cargo::error={line}");
    }
}

/// One line per `cargo::error` directive: Cargo fails the build after the script exits and
/// prints every line, also for registry and git dependencies whose warnings it hides.
fn violation_message(escape_hatch: Option<&str>) -> Vec<String> {
    let mut lines = vec![
        "the test-only `test-support` feature of `aster_yggdrasil_migration` is enabled in a \
         release-profile build"
            .to_owned(),
        "`test-support` compiles the synthetic `adoption_fixture` rows into the binary".to_owned(),
        "enable it only through `[dev-dependencies]`, never through `[dependencies]` of a \
         crate that ships"
            .to_owned(),
        "find the dependency edge that enables it with: cargo tree -e features -i \
         aster_yggdrasil_migration"
            .to_owned(),
        format!(
            "release-profile test runs (`cargo test --release`) that need the feature may set \
             {ESCAPE_HATCH_ENV}=1; never set it for a build that ships"
        ),
    ];
    if let Some(value) = escape_hatch {
        lines.push(format!(
            "{ESCAPE_HATCH_ENV} is set to `{value}`, which is not `1`, so it is ignored"
        ));
    }
    lines
}
