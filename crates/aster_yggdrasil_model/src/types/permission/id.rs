//! Validated permission identifiers and their syntax rules.

use std::borrow::Cow;
use std::fmt;
use std::str::FromStr;

use sea_orm::DeriveValueType;
use serde::{Deserialize, Serialize};
#[cfg(all(debug_assertions, feature = "openapi"))]
use utoipa::ToSchema;

use super::{BUILTIN_NAMESPACE, CAPABILITY_BOUNDARY, PERMISSION_BOUNDARY, PERMISSION_ID_MAX_LEN};

/// Validated permission identifier shared by admin-area grants and player
/// capability bans.
///
/// The syntax is `{namespace}.permission.{segments}` or
/// `{namespace}.capability.{segments}` where `namespace` is at least two
/// reversed-DNS segments and every segment matches `[a-z][a-z0-9_]*`. The
/// total length is capped at [`PERMISSION_ID_MAX_LEN`] bytes.
///
/// Identifiers coming from compile-time built-ins use
/// [`PermissionId::builtin`]; identifiers parsed from external input go
/// through [`PermissionId::new`], which validates the syntax. Semantic
/// registration checks live in [`PermissionRegistry`].
///
/// [`PermissionRegistry`]: super::PermissionRegistry
#[derive(
    Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, DeriveValueType,
)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
#[sea_orm(
    value_type = "String",
    column_type = "String(sea_orm::sea_query::StringLen::N(256))"
)]
#[serde(try_from = "String")]
pub struct PermissionId(Cow<'static, str>);

/// Failure modes when parsing a [`PermissionId`] from raw input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PermissionIdError {
    /// The identifier was empty.
    Empty,
    /// The identifier exceeded [`PERMISSION_ID_MAX_LEN`] bytes.
    TooLong {
        /// Actual byte length.
        len: usize,
    },
    /// The identifier carried no `.permission.` or `.capability.` boundary.
    MissingNamespace,
    /// The identifier carried both semantic boundaries, so its kind is
    /// ambiguous.
    AmbiguousNamespace,
    /// A segment of the identifier did not match `[a-z][a-z0-9_]*`.
    InvalidSegment {
        /// The offending segment.
        segment: String,
    },
}

impl fmt::Display for PermissionIdError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => write!(f, "permission id must not be empty"),
            Self::TooLong { len } => write!(
                f,
                "permission id must not exceed {PERMISSION_ID_MAX_LEN} bytes (got {len})"
            ),
            Self::MissingNamespace => write!(
                f,
                "permission id must contain a '{PERMISSION_BOUNDARY}' or \
                 '{CAPABILITY_BOUNDARY}' namespace boundary"
            ),
            Self::AmbiguousNamespace => write!(
                f,
                "permission id must not contain both the \
                 '{PERMISSION_BOUNDARY}' and '{CAPABILITY_BOUNDARY}' boundaries"
            ),
            Self::InvalidSegment { segment } => {
                write!(f, "permission id segment '{segment}' is invalid")
            }
        }
    }
}

impl std::error::Error for PermissionIdError {}

impl PermissionId {
    /// Wraps a compile-time known built-in identifier without re-validating.
    ///
    /// Built-in constants are proven valid by the unit tests of
    /// [`BUILTIN_DESCRIPTORS`]; this constructor is `const` so built-in
    /// permissions can be declared as `const` items.
    ///
    /// [`BUILTIN_DESCRIPTORS`]: super::BUILTIN_DESCRIPTORS
    #[must_use]
    pub const fn builtin(id: &'static str) -> Self {
        Self(Cow::Borrowed(id))
    }

    /// Parses a permission identifier from raw input, validating the syntax.
    ///
    /// # Errors
    ///
    /// Returns [`PermissionIdError`] when the identifier is empty, too long,
    /// missing its namespace boundary, or carries an invalid segment.
    pub fn new(raw: impl Into<String>) -> Result<Self, PermissionIdError> {
        let raw = raw.into();
        validate_permission_id(&raw)?;
        Ok(Self(Cow::Owned(raw)))
    }

    /// Canonical string form of this identifier.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Semantic kind encoded by the namespace boundary of this identifier.
    ///
    /// The syntax guarantees exactly one boundary, so this never fails.
    #[must_use]
    pub fn kind(&self) -> PermissionKind {
        if self.0.contains(PERMISSION_BOUNDARY) {
            PermissionKind::AdminArea
        } else {
            PermissionKind::Capability
        }
    }

    /// Whether this identifier lives in the built-in
    /// [`BUILTIN_NAMESPACE`] namespace.
    ///
    /// Matches on the segment boundary, so look-alike namespaces such as
    /// `com.astercosm.yggdrasil2` stay external.
    #[must_use]
    pub fn is_builtin(&self) -> bool {
        match self.0.strip_prefix(BUILTIN_NAMESPACE) {
            Some(rest) => rest.starts_with('.'),
            None => false,
        }
    }
}

impl TryFrom<String> for PermissionId {
    type Error = PermissionIdError;

    fn try_from(raw: String) -> Result<Self, Self::Error> {
        Self::new(raw)
    }
}

impl FromStr for PermissionId {
    type Err = PermissionIdError;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        Self::new(raw)
    }
}

impl fmt::Display for PermissionId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Validates the shared permission identifier syntax.
///
/// Returns the semantic kind selected by the namespace boundary.
fn validate_permission_id(raw: &str) -> Result<PermissionKind, PermissionIdError> {
    if raw.is_empty() {
        return Err(PermissionIdError::Empty);
    }
    if raw.len() > PERMISSION_ID_MAX_LEN {
        return Err(PermissionIdError::TooLong { len: raw.len() });
    }

    let permission_split = raw.split_once(PERMISSION_BOUNDARY);
    let capability_split = raw.split_once(CAPABILITY_BOUNDARY);
    let (namespace, suffix, kind) = match (permission_split, capability_split) {
        (Some(_), Some(_)) => return Err(PermissionIdError::AmbiguousNamespace),
        (Some((namespace, suffix)), None) => (namespace, suffix, PermissionKind::AdminArea),
        (None, Some((namespace, suffix))) => (namespace, suffix, PermissionKind::Capability),
        (None, None) => return Err(PermissionIdError::MissingNamespace),
    };

    validate_namespace(namespace)?;
    validate_suffix(suffix)?;
    Ok(kind)
}

/// Validates the reversed-DNS namespace before the semantic boundary.
fn validate_namespace(namespace: &str) -> Result<(), PermissionIdError> {
    for segment in namespace.split('.') {
        if !is_valid_segment(segment) {
            return Err(PermissionIdError::InvalidSegment {
                segment: segment.to_string(),
            });
        }
    }
    if namespace.split('.').count() < 2 {
        // A reversed-DNS namespace needs at least two segments; single
        // segments would collapse the boundary into the first suffix segment.
        return Err(PermissionIdError::InvalidSegment {
            segment: namespace.to_string(),
        });
    }
    Ok(())
}

/// Validates the suffix segments after the semantic boundary.
fn validate_suffix(suffix: &str) -> Result<(), PermissionIdError> {
    for segment in suffix.split('.') {
        if !is_valid_segment(segment) {
            return Err(PermissionIdError::InvalidSegment {
                segment: segment.to_string(),
            });
        }
    }
    Ok(())
}

/// Whether one identifier segment matches `[a-z][a-z0-9_]*`.
fn is_valid_segment(segment: &str) -> bool {
    let mut chars = segment.chars();
    match chars.next() {
        Some(first) if first.is_ascii_lowercase() => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// Semantic class of a permission, encoded by its namespace boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum PermissionKind {
    /// Staff-facing admin-panel area, granted to operator accounts.
    AdminArea,
    /// Player ability targeted by capability bans.
    Capability,
}

impl PermissionKind {
    /// Canonical storage/serialization string for this kind.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::AdminArea => "admin_area",
            Self::Capability => "capability",
        }
    }
}

impl fmt::Display for PermissionKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}
