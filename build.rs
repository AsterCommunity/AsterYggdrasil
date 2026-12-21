//! Build script: inject build identity, provide fallback frontend assets, and refuse to
//! compile the crate's test-only `test-support` feature into a release-profile build.
//!
//! The `test-support` feature exposes the runtime test support the integration tests need
//! (`runtime::test_support`, the task-consumer wiring, the texture byte-cache reset hook).
//! That support belongs in test binaries only; Cargo unifies features across the dependency
//! graph, so a consumer that enabled it through a normal `[dependencies]` edge would compile
//! it into a shipping binary. A release-profile build with the feature on fails here — the
//! same guard family `aster_forge_db` runs for its test hooks and this repository's
//! `aster_yggdrasil_migration` crate runs for its fixture rows.
//!
//! Cargo sets `PROFILE` to `release` for the `release` and `bench` profiles and every custom
//! profile that inherits from `release`, and to `debug` for `dev` and `test`. Optimization
//! level and debug assertions are deliberately not read: dev profiles raise `opt-level` for
//! faster test runs and release-derived profiles may turn debug assertions back on.
//!
//! # Escape hatch
//!
//! Release-profile test runs that legitimately need the feature (`cargo test --release`) set
//! `ASTER_YGGDRASIL_ALLOW_TEST_SUPPORT_IN_RELEASE=1`. Any other value is rejected so a typo
//! cannot silently disable the guard. The variable is test-only: never set it for a build
//! that ships.

use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

const BUILD_TIME_ENV: &str = "ASTER_BUILD_TIME";
const REVISION_ENV: &str = "ASTER_BUILD_REVISION";
const TEST_SUPPORT_FEATURE_ENV: &str = "CARGO_FEATURE_TEST_SUPPORT";
const ALLOW_TEST_SUPPORT_IN_RELEASE_ENV: &str = "ASTER_YGGDRASIL_ALLOW_TEST_SUPPORT_IN_RELEASE";

fn main() -> Result<(), Box<dyn std::error::Error>> {
    guard_test_support_in_release();
    println!("cargo:rerun-if-env-changed={BUILD_TIME_ENV}");
    configure_build_time()?;

    let manifest_dir = env::var("CARGO_MANIFEST_DIR")
        .map_err(|error| io::Error::other(format!("missing CARGO_MANIFEST_DIR: {error}")))?;
    let manifest_dir = Path::new(&manifest_dir);
    let dist_path = manifest_dir.join("frontend-panel/dist");
    if !dist_path.join("index.html").is_file() {
        create_fallback_files(&dist_path)?;
    }
    configure_build_identity(manifest_dir)?;

    Ok(())
}

/// Refuses a release-profile build with the test-only `test-support` feature on. Any explicit
/// `rerun-if` directive replaces Cargo's default "rerun when any package file changes", so
/// name the script itself too; `PROFILE` and `CARGO_FEATURE_*` need no directive: a different
/// profile or feature set is already a separate build-script fingerprint.
fn guard_test_support_in_release() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-env-changed={ALLOW_TEST_SUPPORT_IN_RELEASE_ENV}");

    let test_support = env::var_os(TEST_SUPPORT_FEATURE_ENV).is_some();
    let release_profile = env::var("PROFILE").is_ok_and(|profile| profile == "release");
    if !(test_support && release_profile) {
        return;
    }

    let escape_hatch = env::var(ALLOW_TEST_SUPPORT_IN_RELEASE_ENV).ok();
    if escape_hatch.as_deref() == Some("1") {
        println!(
            "cargo::warning=the test-only `test-support` feature of `aster_yggdrasil` is \
             enabled in a release-profile build because \
             {ALLOW_TEST_SUPPORT_IN_RELEASE_ENV}=1; the result contains runtime test support \
             and must not ship"
        );
        return;
    }

    for line in test_support_violation_message(escape_hatch.as_deref()) {
        println!("cargo::error={line}");
    }
}

/// One line per `cargo::error` directive: Cargo fails the build after the script exits and
/// prints every line, also for registry and git dependencies whose warnings it hides.
fn test_support_violation_message(escape_hatch: Option<&str>) -> Vec<String> {
    let mut lines = vec![
        "the test-only `test-support` feature of `aster_yggdrasil` is enabled in a \
         release-profile build"
            .to_owned(),
        "`test-support` compiles runtime test support into the binary".to_owned(),
        "enable it only through `[dev-dependencies]`, never through `[dependencies]` of a \
         crate that ships"
            .to_owned(),
        "find the dependency edge that enables it with: cargo tree -e features -i \
         aster_yggdrasil"
            .to_owned(),
        format!(
            "release-profile test runs (`cargo test --release`) that need the feature may set \
             {ALLOW_TEST_SUPPORT_IN_RELEASE_ENV}=1; never set it for a build that ships"
        ),
    ];
    if let Some(value) = escape_hatch {
        lines.push(format!(
            "{ALLOW_TEST_SUPPORT_IN_RELEASE_ENV} is set to `{value}`, which is not `1`, so it \
             is ignored"
        ));
    }
    lines
}

fn configure_build_identity(manifest_dir: &Path) -> io::Result<()> {
    println!("cargo:rerun-if-env-changed={REVISION_ENV}");
    // Match Drive: recursively watch product source roots and the embedded
    // frontend, plus Git metadata and the files Git already knows about below.
    // New root-level scratch files are deliberately outside this contract;
    // never watch the repository root, which would include target artifacts.
    for path in ["src", "crates", "frontend-panel/dist"] {
        println!("cargo:rerun-if-changed={path}");
    }
    let revision_override = match env::var(REVISION_ENV) {
        Ok(value) => Some(value),
        Err(env::VarError::NotPresent) => None,
        Err(env::VarError::NotUnicode(_)) => {
            return Err(io::Error::other(format!(
                "{REVISION_ENV} must contain valid Unicode"
            )));
        }
    };
    let source = source_identity(manifest_dir, revision_override.as_deref())?;
    println!("cargo:rustc-env={REVISION_ENV}={}", source.revision);
    println!(
        "cargo:rustc-env=ASTER_BUILD_DIRTY={}",
        dirty_label(source.dirty)
    );
    for path in source.watch_paths {
        let path = build_watch_path(&path, manifest_dir);
        println!("cargo:rerun-if-changed={}", path.display());
    }
    let features = feature_names(env::vars_os().filter_map(|(key, _)| key.into_string().ok()));
    println!(
        "cargo:rustc-env=ASTER_BUILD_FEATURES={}",
        features.join(",")
    );
    for (cargo_key, aster_key) in [
        ("TARGET", "ASTER_BUILD_TARGET"),
        ("PROFILE", "ASTER_BUILD_PROFILE"),
    ] {
        let value = env::var(cargo_key)
            .map_err(|error| io::Error::other(format!("missing {cargo_key}: {error}")))?;
        if value.is_empty() || value.contains(['\r', '\n']) {
            return Err(io::Error::other(format!(
                "{cargo_key} must be a non-empty single-line value"
            )));
        }
        println!("cargo:rustc-env={aster_key}={value}");
    }
    Ok(())
}

fn create_fallback_files(dist_path: &Path) -> io::Result<()> {
    fs::create_dir_all(dist_path)?;

    let fallback_html = r#"<!DOCTYPE html>
<html lang="en">
<head>
    <meta charset="UTF-8">
    <meta name="viewport" content="width=device-width, initial-scale=1.0">
    <link rel="icon" type="image/svg+xml" href="%ASTERYGGDRASIL_FAVICON_URL%" />
    <link rel="apple-touch-icon" href="%ASTERYGGDRASIL_FAVICON_URL%" />
    <meta name="description" content="%ASTERYGGDRASIL_DESCRIPTION%" />
    <meta http-equiv="Content-Security-Policy" content="%ASTERYGGDRASIL_CSP%" />
    <meta name="asteryggdrasil-version" content="%ASTERYGGDRASIL_VERSION%" />
    <meta name="asteryggdrasil-wordmark-dark" content="%ASTERYGGDRASIL_WORDMARK_DARK_URL%" />
    <meta name="asteryggdrasil-wordmark-light" content="%ASTERYGGDRASIL_WORDMARK_LIGHT_URL%" />
    <meta name="asteryggdrasil-csrf-cookie-name" content="%ASTERYGGDRASIL_CSRF_COOKIE_NAME%" />
    <meta name="asteryggdrasil-csrf-header-name" content="%ASTERYGGDRASIL_CSRF_HEADER_NAME%" />
    <title>%ASTERYGGDRASIL_TITLE% - Frontend Not Built</title>
    <style>
        :root { color-scheme: dark; }
        body {
            margin: 0;
            min-height: 100vh;
            display: grid;
            place-items: center;
            background: #111827;
            color: #f8fafc;
            font-family: ui-sans-serif, system-ui, -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif;
        }
        main {
            width: min(560px, calc(100vw - 48px));
            border: 1px solid #334155;
            border-radius: 8px;
            padding: 28px;
            background: #0f172a;
        }
        h1 { margin: 0 0 10px; font-size: 28px; letter-spacing: 0; }
        p { color: #cbd5e1; line-height: 1.6; }
        code {
            background: #1e293b;
            border: 1px solid #334155;
            border-radius: 6px;
            padding: 2px 6px;
        }
    </style>
</head>
<body>
    <main>
        <h1>%ASTERYGGDRASIL_TITLE%</h1>
        <p>The embedded frontend has not been built yet.</p>
        <p>Run <code>cd frontend-panel && bun install && bun run build</code>, then restart the server.</p>
        <p>API health remains available at <code>/health</code> and <code>/health/ready</code>.</p>
    </main>
</body>
</html>"#;

    fs::write(dist_path.join("index.html"), fallback_html)?;
    fs::create_dir_all(dist_path.join("assets"))?;
    Ok(())
}

fn dirty_label(value: Option<bool>) -> &'static str {
    match value {
        Some(true) => "true",
        Some(false) => "false",
        None => "unknown",
    }
}

fn feature_names(keys: impl IntoIterator<Item = impl AsRef<str>>) -> Vec<String> {
    let mut features: Vec<_> = keys
        .into_iter()
        .filter_map(|key| {
            let feature = key.as_ref().strip_prefix("CARGO_FEATURE_")?;
            if feature.is_empty() || matches!(feature, "DEFAULT" | "FULL") {
                return None;
            }
            Some(feature.to_ascii_lowercase().replace('_', "-"))
        })
        .collect();
    features.sort_unstable();
    features
}

#[derive(Debug)]
struct SourceIdentity {
    revision: String,
    dirty: Option<bool>,
    watch_paths: Vec<PathBuf>,
}

fn source_identity(
    manifest_dir: &Path,
    revision_override: Option<&str>,
) -> io::Result<SourceIdentity> {
    let override_value = revision_override.map(str::trim);
    if let Some(value) = override_value
        && value != "unknown"
        && (!(7..=64).contains(&value.len()) || !value.bytes().all(|byte| byte.is_ascii_hexdigit()))
    {
        return Err(io::Error::other(
            "ASTER_BUILD_REVISION must be 'unknown' or a 7-64 character hexadecimal Git revision",
        ));
    }
    let root = git_output(manifest_dir, &["rev-parse", "--show-toplevel"])
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .map(|value| PathBuf::from(value.trim()));
    let own_repository = root.as_deref().and_then(|path| path.canonicalize().ok())
        == manifest_dir.canonicalize().ok()
        && root.is_some();
    let head = own_repository
        .then(|| git_output(manifest_dir, &["rev-parse", "--verify", "HEAD"]))
        .flatten()
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .map(|value| value.trim().to_owned());
    let revision = override_value
        .map(str::to_owned)
        .or_else(|| head.clone())
        .unwrap_or_else(|| "unknown".into());
    let dirty = head
        .as_deref()
        .filter(|head| {
            head.get(..revision.len())
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case(&revision))
        })
        .and_then(|_| {
            git_output(
                manifest_dir,
                &["status", "--porcelain", "--untracked-files=normal"],
            )
        })
        .map(|status| !status.is_empty());
    let mut watch_paths = Vec::new();
    if own_repository {
        for git_path in ["HEAD", "index", "packed-refs"] {
            if let Some(path) = git_output(manifest_dir, &["rev-parse", "--git-path", git_path])
                .and_then(|bytes| String::from_utf8(bytes).ok())
            {
                let path = PathBuf::from(path.trim());
                watch_paths.push(if path.is_absolute() {
                    path
                } else {
                    manifest_dir.join(path)
                });
            }
        }
        if let Some(reference) = git_output(manifest_dir, &["symbolic-ref", "--quiet", "HEAD"])
            .and_then(|bytes| String::from_utf8(bytes).ok())
            && let Some(path) =
                git_output(manifest_dir, &["rev-parse", "--git-path", reference.trim()])
                    .and_then(|bytes| String::from_utf8(bytes).ok())
        {
            let path = PathBuf::from(path.trim());
            watch_paths.push(if path.is_absolute() {
                path
            } else {
                manifest_dir.join(path)
            });
        }
        if let Some(files) = git_output(
            manifest_dir,
            &[
                "ls-files",
                "--cached",
                "--others",
                "--exclude-standard",
                "-z",
            ],
        ) {
            for file in files
                .split(|byte| *byte == 0)
                .filter(|path| !path.is_empty())
            {
                if let Ok(file) = std::str::from_utf8(file)
                    && !file.contains(['\r', '\n'])
                {
                    watch_paths.push(manifest_dir.join(file));
                }
            }
        }
    }
    Ok(SourceIdentity {
        revision,
        dirty,
        watch_paths,
    })
}

fn git_output(directory: &Path, args: &[&str]) -> Option<Vec<u8>> {
    let output = Command::new("git")
        .args(args)
        .current_dir(directory)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .output()
        .ok()?;
    output.status.success().then_some(output.stdout)
}

fn configure_build_time() -> io::Result<()> {
    let value = match env::var(BUILD_TIME_ENV) {
        Ok(value) => value,
        Err(env::VarError::NotPresent) => {
            #[expect(
                clippy::disallowed_methods,
                reason = "a build script stamps the build time and has no Clock"
            )]
            let now = chrono::Utc::now();
            now.format("%Y-%m-%dT%H:%M:%SZ").to_string()
        }
        Err(env::VarError::NotUnicode(_)) => {
            return Err(io::Error::other(format!(
                "{BUILD_TIME_ENV} must contain valid Unicode"
            )));
        }
    };

    let value = value.trim();
    if value.is_empty() {
        return Err(io::Error::other(format!(
            "{BUILD_TIME_ENV} must not be empty when set"
        )));
    }
    if value.contains('\r') || value.contains('\n') {
        return Err(io::Error::other(format!(
            "{BUILD_TIME_ENV} must be a single-line value"
        )));
    }
    println!("cargo:rustc-env={BUILD_TIME_ENV}={value}");

    Ok(())
}

fn build_watch_path(path: &Path, manifest_dir: &Path) -> PathBuf {
    // Missing Git metadata can watch its nearest existing parent. If that
    // parent is the repository root, keep the exact missing file instead:
    // Cargo may rerun while it is absent, but detects its restoration without
    // recursively watching target/ or newly created root-level scratch files.
    path.ancestors()
        .find(|candidate| candidate.exists())
        .filter(|candidate| *candidate != manifest_dir)
        .unwrap_or(path)
        .to_path_buf()
}

#[cfg(test)]
#[expect(
    clippy::string_slice,
    reason = "Test-only code: string fixtures are ASCII constants sliced at literal offsets."
)]
mod tests {
    use super::*;
    use aster_forge_utils::raii::TempDirGuard;

    fn directory(label: &str) -> TempDirGuard {
        let guard = TempDirGuard::new(
            std::env::temp_dir().join(format!("aster-build-{label}-{}", uuid::Uuid::new_v4())),
            "build identity fixture",
        );
        std::fs::create_dir_all(guard.path()).unwrap();
        guard
    }

    fn git(directory: &Path, args: &[&str]) -> String {
        let mut command = Command::new("git");
        for (key, _) in
            std::env::vars_os().filter(|(key, _)| key.to_string_lossy().starts_with("GIT_"))
        {
            command.env_remove(key);
        }
        let output = command
            .env(
                "GIT_CONFIG_GLOBAL",
                if cfg!(windows) { "NUL" } else { "/dev/null" },
            )
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_OPTIONAL_LOCKS", "0")
            .args([
                "-c",
                "user.name=Build Identity Test",
                "-c",
                "user.email=build-test@example.invalid",
                "-c",
                "commit.gpgsign=false",
                "-c",
                "core.hooksPath=empty-hooks",
                "-c",
                "core.fsmonitor=false",
            ])
            .args(args)
            .current_dir(directory)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "git fixture failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    }

    fn repository(path: &Path) -> String {
        git(path, &["init", "--quiet"]);
        std::fs::create_dir_all(path.join("src")).unwrap();
        std::fs::write(path.join("src/source.rs"), "original\n").unwrap();
        git(path, &["add", "src/source.rs"]);
        git(path, &["commit", "--quiet", "-m", "fixture"]);
        git(path, &["rev-parse", "HEAD"])
    }

    #[test]
    fn feature_names_are_normalized_sorted_and_omit_aggregate_flags() {
        assert_eq!(
            feature_names([
                "CARGO_FEATURE_SERVER",
                "CARGO_FEATURE_OPERATIONS_CLI",
                "CARGO_FEATURE_OTLP_METRICS",
                "CARGO_FEATURE_FULL",
                "CARGO_FEATURE_DEFAULT",
                "CARGO_FEATURE_",
                "CARGO_PKG_NAME",
            ]),
            ["operations-cli", "otlp-metrics", "server"]
        );
        assert!(feature_names(["CARGO_FEATURE_DEFAULT"]).is_empty());
    }

    #[test]
    fn explicit_revisions_accept_inclusive_hex_boundaries() {
        let archive = directory("hex-boundaries");
        for value in ["abcdef0", &"F".repeat(64), "unknown"] {
            let identity = source_identity(archive.path(), Some(value)).unwrap();
            assert_eq!(identity.revision, value);
            assert_eq!(identity.dirty, None);
        }
        for value in ["abcdef", "abcdefg", "åbcdef0", &"a".repeat(65)] {
            assert!(source_identity(archive.path(), Some(value)).is_err());
        }
    }

    #[test]
    fn revision_and_dirty_follow_clean_unstaged_staged_and_untracked_source() {
        let root = directory("repository");
        let head = repository(root.path());
        let clean = source_identity(root.path(), None).unwrap();
        assert_eq!(clean.revision, head);
        assert_eq!(clean.dirty, Some(false));
        assert!(clean.watch_paths.iter().any(|path| path.ends_with("HEAD")));
        assert!(clean.watch_paths.iter().any(|path| path.ends_with("index")));
        assert!(clean.watch_paths.iter().any(|path| {
            path.components()
                .any(|component| component.as_os_str() == "heads")
        }));

        std::fs::write(root.path().join("src/source.rs"), "modified\n").unwrap();
        assert_eq!(
            source_identity(root.path(), None).unwrap().dirty,
            Some(true)
        );
        git(root.path(), &["add", "src/source.rs"]);
        assert_eq!(
            source_identity(root.path(), None).unwrap().dirty,
            Some(true)
        );
        git(root.path(), &["commit", "--quiet", "-m", "update"]);
        let updated = source_identity(root.path(), None).unwrap();
        assert_ne!(updated.revision, head);
        assert_eq!(updated.dirty, Some(false));

        std::fs::write(root.path().join("src/new.rs"), "untracked\n").unwrap();
        let untracked = source_identity(root.path(), None).unwrap();
        assert_eq!(untracked.dirty, Some(true));
    }

    #[test]
    fn dirty_label_preserves_unknown_provenance() {
        assert_eq!(dirty_label(Some(true)), "true");
        assert_eq!(dirty_label(Some(false)), "false");
        assert_eq!(dirty_label(None), "unknown");
    }

    #[test]
    fn build_watch_path_preserves_missing_files_without_watching_the_repository_root() {
        let root = directory("watch-path");
        let git_dir = root.path().join(".git");
        std::fs::create_dir(&git_dir).unwrap();
        assert_eq!(
            build_watch_path(&git_dir.join("packed-refs"), root.path()),
            git_dir
        );
        let tracked = root.path().join("README.md");
        assert_eq!(build_watch_path(&tracked, root.path()), tracked);
        std::fs::write(&tracked, "original\n").unwrap();
        assert_eq!(build_watch_path(&tracked, root.path()), tracked);
        std::fs::remove_file(&tracked).unwrap();
        assert_eq!(build_watch_path(&tracked, root.path()), tracked);
        let nested = root.path().join("missing/file.rs");
        assert_eq!(build_watch_path(&nested, root.path()), nested);
        std::fs::create_dir(root.path().join("missing")).unwrap();
        assert_eq!(
            build_watch_path(&nested, root.path()),
            root.path().join("missing")
        );
    }

    #[test]
    fn revision_override_retains_unknown_provenance_in_archives_and_unrelated_revisions() {
        let root = directory("archive");
        let head = repository(root.path());
        let short = &head[..12];
        assert_eq!(
            source_identity(root.path(), Some(short)).unwrap().dirty,
            Some(false)
        );
        assert_eq!(
            source_identity(root.path(), Some("abcdef012345"))
                .unwrap()
                .dirty,
            None
        );
        assert_eq!(
            source_identity(root.path(), Some("unknown")).unwrap().dirty,
            None
        );
        for invalid in [
            "",
            " ",
            "bad",
            "not-a-git-revision",
            "abcdef0\ncredential-marker",
            &"a".repeat(65),
        ] {
            let error = source_identity(root.path(), Some(invalid))
                .unwrap_err()
                .to_string();
            assert!(!error.contains("credential-marker"));
        }

        // A source archive nested inside another checkout must not inherit that checkout's revision.
        let archive = root.path().join("archive");
        std::fs::create_dir_all(&archive).unwrap();
        let unknown = source_identity(&archive, None).unwrap();
        assert_eq!(unknown.revision, "unknown");
        assert_eq!(unknown.dirty, None);
        let explicit = source_identity(&archive, Some(short)).unwrap();
        assert_eq!(explicit.revision, short);
        assert_eq!(explicit.dirty, None);
    }

    #[test]
    fn linked_worktree_uses_its_own_head_and_index() {
        let root = directory("worktree");
        let repository_path = root.path().join("repository");
        std::fs::create_dir_all(&repository_path).unwrap();
        let head = repository(&repository_path);
        let checkout = root.path().join("linked");
        git(
            &repository_path,
            &[
                "worktree",
                "add",
                "--quiet",
                "--detach",
                checkout.to_str().unwrap(),
                "HEAD",
            ],
        );
        assert!(checkout.join(".git").is_file());
        let clean = source_identity(&checkout, None).unwrap();
        assert_eq!(clean.revision, head);
        assert_eq!(clean.dirty, Some(false));
        std::fs::write(checkout.join("src/source.rs"), "linked changes\n").unwrap();
        assert_eq!(source_identity(&checkout, None).unwrap().dirty, Some(true));
        assert_eq!(
            source_identity(&repository_path, None).unwrap().dirty,
            Some(false)
        );
    }
}
