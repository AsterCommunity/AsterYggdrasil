//! Test the production build script, including Cargo's incremental-build boundary.
#![expect(
    clippy::indexing_slicing,
    reason = "Test-only code: assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]

#[expect(
    dead_code,
    reason = "include the production build script and its unit tests"
)]
#[path = "../build.rs"]
mod build_script;

use aster_forge_utils::raii::TempDirGuard;
use std::{ffi::OsStr, path::Path, process::Command, time::SystemTime};

struct Fixture(TempDirGuard);

#[derive(Debug, PartialEq, Eq)]
struct Build {
    revision: String,
    dirty: String,
    features: String,
    frontend: String,
    script_run: SystemTime,
}

impl Fixture {
    fn new() -> Self {
        let root = TempDirGuard::new(
            std::env::temp_dir().join(format!("aster-build-watch-{}", uuid::Uuid::new_v4())),
            "production build script fixture",
        );
        let fixture =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/build_identity_watch");
        std::fs::create_dir_all(root.path().join("src")).unwrap();
        for name in ["Cargo.toml", "src/main.rs", "src/lib.rs"] {
            std::fs::copy(fixture.join(name), root.path().join(name)).unwrap();
        }
        std::fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("build.rs"),
            root.path().join("build.rs"),
        )
        .unwrap();
        std::fs::create_dir_all(root.path().join("crates")).unwrap();
        std::fs::create_dir_all(root.path().join("frontend-panel/dist")).unwrap();
        std::fs::write(
            root.path().join("frontend-panel/dist/index.html"),
            "real frontend",
        )
        .unwrap();
        std::fs::write(
            root.path().join(".gitignore"),
            "/target/\n/frontend-panel/dist/\n",
        )
        .unwrap();
        std::fs::write(root.path().join("README.md"), "fixture readme\n").unwrap();
        let fixture = Self(root);
        let output = fixture
            .command(env!("CARGO"))
            .args(["generate-lockfile", "--offline"])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        fixture
    }

    // Sanitize child processes, never the global test environment or caller's index.
    fn command(&self, program: impl AsRef<OsStr>) -> Command {
        let mut command = Command::new(program);
        for (key, _) in std::env::vars_os() {
            let name = key.to_string_lossy();
            if name.starts_with("GIT_")
                || name.starts_with("ASTER_")
                || name.starts_with("LLVM_PROFILE_")
                || name.contains("CARGO_LLVM_COV")
            {
                command.env_remove(key);
            }
        }
        for name in [
            "RUSTFLAGS",
            "CARGO_ENCODED_RUSTFLAGS",
            "CARGO_BUILD_BUILD_DIR",
            "RUSTC_WORKSPACE_WRAPPER",
            "RUSTC_WRAPPER",
        ] {
            command.env_remove(name);
        }
        command
            .current_dir(self.0.path())
            .env(
                "GIT_CONFIG_GLOBAL",
                if cfg!(windows) { "NUL" } else { "/dev/null" },
            )
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_OPTIONAL_LOCKS", "0")
            .env("CARGO_TARGET_DIR", self.0.path().join("target"));
        command
    }

    fn git(&self, args: &[&str]) -> String {
        let output = self
            .command("git")
            .args([
                "-c",
                "user.name=Build Identity Fixture",
                "-c",
                "user.email=build-identity@example.invalid",
                "-c",
                "commit.gpgsign=false",
                "-c",
                "core.hooksPath=empty-hooks",
                "-c",
                "core.fsmonitor=false",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    }

    fn build(&self, revision: Option<&str>) -> Build {
        let mut command = self.command(env!("CARGO"));
        command.args(["build", "--offline", "--locked", "--message-format=json"]);
        if let Some(value) = revision {
            command.env("ASTER_BUILD_REVISION", value);
        }
        let output = command.output().unwrap();
        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stderr),
            String::from_utf8_lossy(&output.stdout)
        );
        let messages: Vec<serde_json::Value> = String::from_utf8(output.stdout)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        let out_dir = messages
            .iter()
            .find(|value| {
                value["reason"] == "build-script-executed"
                    && value["package_id"]
                        .as_str()
                        .unwrap_or_default()
                        .contains("build_identity_watch")
            })
            .unwrap()["out_dir"]
            .as_str()
            .unwrap();
        let executable = messages
            .iter()
            .find(|value| {
                value["reason"] == "compiler-artifact"
                    && value["target"]["name"] == "build_identity_watch"
                    && value["executable"].is_string()
            })
            .unwrap()["executable"]
            .as_str()
            .unwrap();
        // Cargo 1.100 uses run/stdout; earlier versions documented this as output.
        // Use the execution output mtime, not second-resolution ASTER_BUILD_TIME.
        let parent = Path::new(&out_dir).parent().unwrap();
        let script_run = [parent.join("run/stdout"), parent.join("output")]
            .into_iter()
            .find_map(|path| std::fs::metadata(path).ok())
            .unwrap()
            .modified()
            .unwrap();
        let output = self.command(executable).output().unwrap();
        assert!(output.status.success());
        let text = String::from_utf8(output.stdout).unwrap();
        let mut values = text.lines();
        Build {
            revision: values.next().unwrap().into(),
            dirty: values.next().unwrap().into(),
            features: values.next().unwrap().into(),
            frontend: values.next().unwrap().into(),
            script_run,
        }
    }
}

#[test]
fn cargo_refreshes_production_identity_for_source_git_and_override_changes() {
    let f = Fixture::new();
    f.git(&["init", "--quiet"]);
    f.git(&["add", "."]);
    f.git(&["commit", "--quiet", "-m", "fixture"]);
    let initial = f.build(None);
    assert_eq!(initial.revision, f.git(&["rev-parse", "HEAD"]));
    assert_eq!(initial.dirty, "false");
    assert_eq!(initial.features, "operations-cli,server");
    assert_eq!(f.build(None), initial);

    // Drive's agreed input contract does not recursively watch repository root.
    std::fs::write(f.0.path().join("scratch.txt"), "scratch").unwrap();
    assert_eq!(f.build(None), initial);
    std::fs::remove_file(f.0.path().join("scratch.txt")).unwrap();
    std::fs::write(f.0.path().join("target/generated"), "artifact").unwrap();
    assert_eq!(f.build(None), initial);

    for name in ["src/new.rs", "crates/new.rs"] {
        std::fs::write(f.0.path().join(name), "// new source\n").unwrap();
        let dirty = f.build(None);
        assert_eq!(dirty.dirty, "true");
        assert_ne!(dirty.script_run, initial.script_run);
        assert_eq!(f.build(None), dirty);
        f.git(&["add", name]);
        f.git(&["commit", "--quiet", "-m", "add source"]);
        let clean = f.build(None);
        assert_eq!(clean.revision, f.git(&["rev-parse", "HEAD"]));
        assert_eq!(clean.dirty, "false");
    }
    std::fs::write(f.0.path().join("src/lib.rs"), "pub fn changed() {}\n").unwrap();
    assert_eq!(f.build(None).dirty, "true");
    f.git(&["add", "src/lib.rs"]);
    f.git(&["commit", "--quiet", "-m", "update source"]);
    let clean = f.build(None);
    assert_eq!(clean.dirty, "false");
    for revision in ["abcdef012345", "1234567abcd", "unknown"] {
        let overridden = f.build(Some(revision));
        assert_eq!(overridden.revision, revision);
        assert_eq!(overridden.dirty, "unknown");
        assert_eq!(f.build(Some(revision)), overridden);
    }
    assert_eq!(f.build(None).revision, clean.revision);
    f.git(&["pack-refs", "--all", "--prune"]);
    assert_eq!(f.build(None).revision, clean.revision);
    f.git(&["checkout", "--quiet", "--detach"]);
    assert_eq!(f.build(None).revision, clean.revision);
    std::fs::remove_file(f.0.path().join("README.md")).unwrap();
    let deleted_root_file = f.build(None);
    assert_eq!(deleted_root_file.dirty, "true");
    assert_ne!(deleted_root_file.script_run, clean.script_run);
    // Restore the tracked input without a Git command changing the index.
    std::fs::write(f.0.path().join("README.md"), "fixture readme\n").unwrap();
    let restored_root_file = f.build(None);
    assert_eq!(restored_root_file.dirty, "false");
    assert_eq!(restored_root_file.revision, clean.revision);
    assert_ne!(restored_root_file.script_run, deleted_root_file.script_run);
    assert_eq!(f.build(None), restored_root_file);
    std::fs::write(f.0.path().join("target/another-artifact"), "generated").unwrap();
    assert_eq!(f.build(None), restored_root_file);
}

#[test]
fn cargo_recovers_missing_frontend_and_preserves_unknown_archive_identity() {
    let f = Fixture::new();
    let archive = f.build(None);
    assert_eq!(
        (archive.revision.as_str(), archive.dirty.as_str()),
        ("unknown", "unknown")
    );
    assert_eq!(f.build(None), archive);
    std::fs::remove_dir_all(f.0.path().join("frontend-panel/dist")).unwrap();
    let fallback = f.build(None);
    assert_eq!(fallback.frontend, "fallback");
    // Fallback creation changes the watched dist once; subsequent builds settle.
    let settled = f.build(None);
    assert_eq!(f.build(None), settled);
    std::fs::write(
        f.0.path().join("frontend-panel/dist/index.html"),
        "rebuilt frontend",
    )
    .unwrap();
    assert_eq!(f.build(None).frontend, "real");
    assert_eq!(f.build(Some("abcdef0")).revision, "abcdef0");
}
