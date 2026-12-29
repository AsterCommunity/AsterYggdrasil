//! Frontend asset roots: the embedded app build and deployment-provided
//! directories, plus the path sanitization and confinement rules every
//! lookup goes through.

use crate::api::cache::{weak_etag_for_bytes, weak_etag_for_sha256_hash};
use crate::config::frontend::{APP_BASE_PATH, LEGACY_FRONTEND_OVERRIDE_DIR};
use crate::errors::{AsterError, Result};
use actix_web::web::Bytes;
use rust_embed::Embed;
use std::path::{Path, PathBuf};

#[derive(Embed)]
#[folder = "frontend-panel/dist/"]
struct EmbeddedAppAssets;

/// Source of the app's (or a landing directory's) files.
#[derive(Debug, Clone)]
pub(super) enum AssetRoot {
    /// The app build compiled into the binary.
    Embedded,
    /// A deployment-provided directory, canonicalized at startup; every
    /// served file must resolve inside it.
    Directory(PathBuf),
}

/// A frontend file ready to serve, with its validator.
pub(super) struct LoadedFrontendFile {
    pub(super) bytes: Bytes,
    pub(super) etag: String,
}

impl AssetRoot {
    pub(super) fn is_directory(&self) -> bool {
        matches!(self, Self::Directory(_))
    }

    /// Loads `relative` (already sanitized) from this root.
    pub(super) async fn load(&self, relative: &str) -> Option<LoadedFrontendFile> {
        match self {
            Self::Embedded => {
                let file = EmbeddedAppAssets::get(relative)?;
                let digest = file.metadata.sha256_hash();
                let etag = weak_etag_for_sha256_hash(&hex_digest(&digest));
                let bytes = match file.data {
                    std::borrow::Cow::Borrowed(slice) => Bytes::from_static(slice),
                    std::borrow::Cow::Owned(value) => Bytes::from(value),
                };
                Some(LoadedFrontendFile { bytes, etag })
            }
            Self::Directory(root) => load_from_directory(root, relative).await,
        }
    }
}

fn hex_digest(digest: &[u8]) -> String {
    use std::fmt::Write as _;
    digest.iter().fold(
        // 2 hex chars per byte; a slice this large cannot exist in memory.
        String::with_capacity(digest.len().saturating_mul(2)),
        |mut out, byte| {
            #[expect(
                clippy::let_underscore_must_use,
                reason = "writing to a `String` never fails"
            )]
            let _ = write!(out, "{byte:02x}");
            out
        },
    )
}

/// Reads a file below a canonical root, refusing anything whose real path
/// (after resolving symlinks) leaves the root, lands on a dot-file (so an
/// innocently named in-root symlink cannot serve `.env`), or is not a regular
/// file. The directories are operator-configured, so these request-path
/// checks are the boundary; swaps inside the directory itself are out of
/// scope (whoever can make them can already change what is served).
async fn load_from_directory(root: &Path, relative: &str) -> Option<LoadedFrontendFile> {
    let resolved = tokio::fs::canonicalize(root.join(relative)).await.ok()?;
    let Ok(inside) = resolved.strip_prefix(root) else {
        tracing::warn!(
            path = relative,
            "frontend file resolves outside its configured root; refusing to serve"
        );
        return None;
    };
    if inside
        .components()
        .any(|component| component.as_os_str().to_str().is_none_or(is_hidden_segment))
    {
        return None;
    }
    // Only regular files, checked before opening: opening a FIFO would block.
    if !tokio::fs::metadata(&resolved).await.ok()?.is_file() {
        return None;
    }
    let data = tokio::fs::read(&resolved).await.ok()?;
    // Hash the bytes actually served: size and mtime can repeat across
    // deployments of different content.
    let etag = weak_etag_for_bytes(&data);
    Some(LoadedFrontendFile {
        bytes: Bytes::from(data),
        etag,
    })
}

/// Dot-files are never served, except the `.well-known` directory.
fn is_hidden_segment(segment: &str) -> bool {
    segment.starts_with('.') && segment != ".well-known"
}

/// Normalizes a request tail into a root-relative path.
///
/// Empty segments collapse; `.`/`..`, backslashes, NUL, drive separators and
/// dot-files (except `.well-known`) are rejected outright rather than
/// "cleaned", so a crafted path never maps onto a different file.
pub(super) fn sanitize_relative_path(raw: &str) -> Option<String> {
    let mut segments = Vec::new();
    for segment in raw.split('/') {
        if segment.is_empty() {
            continue;
        }
        if is_hidden_segment(segment) {
            return None;
        }
        if segment.contains(['\\', '\0', ':']) {
            return None;
        }
        segments.push(segment);
    }
    Some(segments.join("/"))
}

/// Whether the last path segment looks like a file name (has an extension).
pub(super) fn looks_like_file(relative: &str) -> bool {
    relative
        .rsplit('/')
        .next()
        .is_some_and(|segment| segment.contains('.'))
}

/// Whether the built-in landing renders `relative` (sanitized, no leading `/`): the public
/// texture library and the legal pages. The other landing modes leave these paths to their
/// own site.
pub(super) fn is_builtin_landing_page(relative: &str) -> bool {
    matches!(relative, "textures" | "tos" | "privacy") || relative.starts_with("textures/")
}

/// Honours the deprecated `./frontend-override` directory for one release,
/// but only for builds made for the `/app/` base: an older build there still
/// loads `/assets/...` and would leave the panel blank, so it is skipped in
/// favour of the embedded app with a warning to rebuild.
pub(super) fn legacy_override_root() -> Result<Option<AssetRoot>> {
    let legacy = Path::new(LEGACY_FRONTEND_OVERRIDE_DIR);
    if !legacy.exists() {
        return Ok(None);
    }
    // Validate the entry (a regular file inside the directory) before reading
    // it, so a special file there cannot block startup.
    let Ok(root) = resolve_root(legacy, "./frontend-override") else {
        tracing::warn!(
            directory = LEGACY_FRONTEND_OVERRIDE_DIR,
            "ignoring ./frontend-override: it has no usable index.html (the directory is deprecated)"
        );
        return Ok(None);
    };
    let index = std::fs::read_to_string(root.join("index.html")).unwrap_or_default();
    if !is_app_base_build(&index) {
        tracing::warn!(
            directory = LEGACY_FRONTEND_OVERRIDE_DIR,
            "ignoring ./frontend-override: it was not built for the /app/ base path; \
             rebuild it with base \"/app/\" and set frontend.app_dir (the directory is deprecated)"
        );
        return Ok(None);
    }
    tracing::warn!(
        directory = LEGACY_FRONTEND_OVERRIDE_DIR,
        "the ./frontend-override directory is deprecated and will be removed in the next release; \
         set frontend.app_dir instead"
    );
    Ok(Some(AssetRoot::Directory(root)))
}

/// Whether an app `index.html` loads its module entry from the `/app/` base:
/// a `<script>` tag (outside comments) whose `src` starts with `/app/assets/`.
pub(super) fn is_app_base_build(index_html: &str) -> bool {
    let mut html = String::with_capacity(index_html.len());
    let mut rest = index_html;
    while let Some((before, after)) = rest.split_once("<!--") {
        html.push_str(before);
        // A comment without a closer drops the rest of the document.
        rest = after.split_once("-->").map_or("", |(_, tail)| tail);
    }
    html.push_str(rest);

    let entry = format!("{APP_BASE_PATH}/assets/");
    html.split("<script").skip(1).any(|tag| {
        let tag = tag.split('>').next().unwrap_or("");
        ["src=\"", "src='"].iter().any(|attr| {
            tag.find(attr).is_some_and(|at| {
                tag.get(at..)
                    .and_then(|tail| tail.strip_prefix(attr))
                    .is_some_and(|after_attr| after_attr.starts_with(&entry))
            })
        })
    })
}

pub(super) fn resolve_root(path: &Path, setting: &str) -> Result<PathBuf> {
    let root = std::fs::canonicalize(path).map_err(|error| {
        AsterError::config_error(format!(
            "{setting} '{}' cannot be resolved: {error}",
            path.display()
        ))
    })?;
    if !root.is_dir() {
        return Err(AsterError::config_error(format!(
            "{setting} '{}' is not a directory",
            root.display()
        )));
    }
    // Same confinement as request-time lookups: an index.html symlinked to a
    // file outside the root would pass `is_file` but never be served.
    // The entry must also pass the dot-file rule requests use, so a link to
    // `.index.html` cannot be accepted here and then 404 at runtime.
    let index_in_root = std::fs::canonicalize(root.join("index.html")).is_ok_and(|index| {
        index.is_file()
            && index.strip_prefix(&root).is_ok_and(|inside| {
                !inside
                    .components()
                    .any(|part| part.as_os_str().to_str().is_none_or(is_hidden_segment))
            })
    });
    if !index_in_root {
        return Err(AsterError::config_error(format!(
            "{setting} '{}' does not contain an index.html inside the directory",
            root.display()
        )));
    }
    Ok(root)
}
