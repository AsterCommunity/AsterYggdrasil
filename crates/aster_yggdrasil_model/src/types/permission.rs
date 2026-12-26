//! Open permission identifiers for admin-area grants and player capability
//! bans.
//!
//! Both authorization systems share one identifier syntax: a reversed-DNS
//! namespace split by a semantic boundary segment — `*.permission.*` for
//! staff-facing admin-panel areas (grant semantics, no expiry) and
//! `*.capability.*` for player abilities (ban deny targets, may expire).
//! The namespace boundary is the semantic boundary, so the two systems can
//! never be confused at the identifier level.
//!
//! Built-in permissions live in the [`BUILTIN_NAMESPACE`] namespace and are
//! exposed as `const` items under [`permission`] and [`capability`]. Third
//! parties will later own their own namespaces; until the plugin registry
//! ships, only built-in identifiers are accepted by [`PermissionRegistry`].

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};
#[cfg(all(debug_assertions, feature = "openapi"))]
use utoipa::ToSchema;

use super::permission_localization::{
    DEFAULT_PERMISSION_LOCALE, PermissionLocalization, PermissionLocalizationError,
    PermissionLocalizationMessage,
};

/// Reverse-DNS namespace reserved for permissions defined in this codebase.
pub const BUILTIN_NAMESPACE: &str = "com.astercosm.yggdrasil";

/// Maximum byte length of a permission identifier.
pub const PERMISSION_ID_MAX_LEN: usize = 256;

/// Semantic boundary segment separating the owner namespace from the
/// admin-area suffix.
const PERMISSION_BOUNDARY: &str = ".permission.";

/// Semantic boundary segment separating the owner namespace from the player
/// capability suffix.
const CAPABILITY_BOUNDARY: &str = ".capability.";

mod id;

pub use id::{PermissionId, PermissionIdError, PermissionKind};

/// Metadata describing one registered permission.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
pub struct PermissionDescriptor {
    /// Validated permission identifier.
    pub id: PermissionId,
    /// Semantic class; must agree with the namespace boundary of `id`.
    pub kind: PermissionKind,
    /// Message key of the label in the backend-owned permission label
    /// translation table; the frontend renders it through i18n.
    pub label_i18n_key: &'static str,
    /// UI grouping hint (for example `admin_panel` or the capability domain).
    pub group: &'static str,
}

/// Failure modes when constructing a [`PermissionRegistry`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PermissionRegistryError {
    /// Two descriptors carried the same identifier.
    Duplicate {
        /// The duplicated identifier.
        id: PermissionId,
    },
    /// A descriptor's declared kind disagreed with the namespace boundary of
    /// its identifier.
    KindMismatch {
        /// The offending identifier.
        id: PermissionId,
        /// The kind declared on the descriptor.
        declared: PermissionKind,
    },
    /// An extra descriptor occupied the built-in namespace, which only
    /// compile-time built-ins may use.
    ReservedNamespace {
        /// The offending identifier.
        id: PermissionId,
    },
    /// The label translation table violated localization invariants.
    Localization(PermissionLocalizationError),
    /// A descriptor's `label_i18n_key` has no translation.
    MissingLabelTranslation {
        /// The offending identifier.
        id: PermissionId,
        /// The untranslated message key.
        key: &'static str,
    },
}

impl fmt::Display for PermissionRegistryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Duplicate { id } => write!(f, "duplicate permission id '{id}'"),
            Self::KindMismatch { id, declared } => write!(
                f,
                "permission '{id}' declares kind '{}' that contradicts its namespace",
                declared.as_str()
            ),
            Self::ReservedNamespace { id } => write!(
                f,
                "permission '{id}' occupies the reserved '{BUILTIN_NAMESPACE}' namespace"
            ),
            Self::Localization(error) => write!(f, "invalid permission localization: {error}"),
            Self::MissingLabelTranslation { id, key } => {
                write!(f, "permission '{id}' label key '{key}' has no translation")
            }
        }
    }
}

impl std::error::Error for PermissionRegistryError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Localization(error) => Some(error),
            Self::Duplicate { .. }
            | Self::KindMismatch { .. }
            | Self::ReservedNamespace { .. }
            | Self::MissingLabelTranslation { .. } => None,
        }
    }
}

impl From<PermissionLocalizationError> for PermissionRegistryError {
    fn from(error: PermissionLocalizationError) -> Self {
        Self::Localization(error)
    }
}

/// Descriptor table of the built-in permissions.
///
/// Kept as a `const` array so the whole table is compile-time data; the unit
/// tests re-validate every identifier through [`PermissionId::new`].
pub const BUILTIN_DESCRIPTORS: [PermissionDescriptor; 11] = [
    PermissionDescriptor {
        id: permission::admin::OVERVIEW,
        kind: PermissionKind::AdminArea,
        label_i18n_key: "admin.users.operatorScope.overview",
        group: "admin_panel",
    },
    PermissionDescriptor {
        id: permission::admin::USERS,
        kind: PermissionKind::AdminArea,
        label_i18n_key: "admin.users.operatorScope.users",
        group: "admin_panel",
    },
    PermissionDescriptor {
        id: permission::admin::PROFILES,
        kind: PermissionKind::AdminArea,
        label_i18n_key: "admin.users.operatorScope.profiles",
        group: "admin_panel",
    },
    PermissionDescriptor {
        id: permission::admin::TEXTURE_LIBRARY,
        kind: PermissionKind::AdminArea,
        label_i18n_key: "admin.users.operatorScope.texture_library",
        group: "admin_panel",
    },
    PermissionDescriptor {
        id: permission::admin::AUDIT,
        kind: PermissionKind::AdminArea,
        label_i18n_key: "admin.users.operatorScope.audit",
        group: "admin_panel",
    },
    PermissionDescriptor {
        id: permission::admin::TASKS,
        kind: PermissionKind::AdminArea,
        label_i18n_key: "admin.users.operatorScope.tasks",
        group: "admin_panel",
    },
    PermissionDescriptor {
        id: capability::yggdrasil::ACCESS,
        kind: PermissionKind::Capability,
        label_i18n_key: "admin.users.bans.scope.yggdrasil_access",
        group: "yggdrasil",
    },
    PermissionDescriptor {
        id: capability::yggdrasil::JOIN,
        kind: PermissionKind::Capability,
        label_i18n_key: "admin.users.bans.scope.yggdrasil_join",
        group: "yggdrasil",
    },
    PermissionDescriptor {
        id: capability::profile::MANAGE,
        kind: PermissionKind::Capability,
        label_i18n_key: "admin.users.bans.scope.minecraft_profile_manage",
        group: "profile",
    },
    PermissionDescriptor {
        id: capability::texture::UPLOAD,
        kind: PermissionKind::Capability,
        label_i18n_key: "admin.users.bans.scope.texture_upload",
        group: "texture",
    },
    PermissionDescriptor {
        id: capability::texture_library::INTERACT,
        kind: PermissionKind::Capability,
        label_i18n_key: "admin.users.bans.scope.texture_library_interact",
        group: "texture_library",
    },
];

/// Label translations of the built-in permissions, keyed by each
/// descriptor's `label_i18n_key`.
///
/// This is the single source of truth for permission labels: the descriptor
/// endpoint takes its English `label` from here and the localization endpoint
/// serves every locale. [`PermissionRegistry`] construction fails when any
/// descriptor key is missing or a locale drifts from the default key set.
pub const BUILTIN_PERMISSION_MESSAGES: &[PermissionLocalizationMessage<'static>] = &[
    crate::permission_message!(
        "admin.users.operatorScope.overview",
        "Admin overview",
        "后台概览"
    ),
    crate::permission_message!("admin.users.operatorScope.users", "Users", "用户管理"),
    crate::permission_message!("admin.users.operatorScope.profiles", "Profiles", "角色档案"),
    crate::permission_message!(
        "admin.users.operatorScope.texture_library",
        "Texture library",
        "材质库"
    ),
    crate::permission_message!("admin.users.operatorScope.audit", "Audit logs", "审计日志"),
    crate::permission_message!(
        "admin.users.operatorScope.tasks",
        "Background tasks",
        "后台任务"
    ),
    crate::permission_message!(
        "admin.users.bans.scope.yggdrasil_access",
        "Yggdrasil login access",
        "Yggdrasil 登录访问"
    ),
    crate::permission_message!(
        "admin.users.bans.scope.yggdrasil_join",
        "Yggdrasil server join",
        "Yggdrasil 加入服务器"
    ),
    crate::permission_message!(
        "admin.users.bans.scope.minecraft_profile_manage",
        "Profile management",
        "角色档案管理"
    ),
    crate::permission_message!(
        "admin.users.bans.scope.texture_upload",
        "Texture upload and wardrobe",
        "材质上传与衣柜管理"
    ),
    crate::permission_message!(
        "admin.users.bans.scope.texture_library_interact",
        "Texture library interaction",
        "材质库交互"
    ),
];

/// Caller-owned registry of valid permission descriptors and their label
/// translations.
///
/// Built-in permissions are always present; [`PermissionRegistry::new`]
/// accepts additional descriptors so a future plugin system can register its
/// own namespaces without reshaping the call sites. Every descriptor's label
/// key must resolve in the registry's [`PermissionLocalization`], so a
/// registry instance never holds an untranslated permission. Registry
/// instances hold no global state.
#[derive(Debug, Clone)]
pub struct PermissionRegistry {
    entries: BTreeMap<PermissionId, RegisteredPermission>,
    localization: PermissionLocalization,
}

/// One descriptor together with its default-locale label, resolved once at
/// registry construction.
#[derive(Debug, Clone)]
struct RegisteredPermission {
    descriptor: PermissionDescriptor,
    label: String,
}

impl PermissionRegistry {
    /// Builds a registry from the built-in tables plus `extra` descriptors,
    /// rejecting duplicates, kind mismatches, extras occupying the reserved
    /// built-in namespace, an invalid translation table, and descriptors
    /// whose label key has no translation.
    ///
    /// # Errors
    ///
    /// Returns [`PermissionRegistryError`] on the first violation.
    pub fn new(extra: Vec<PermissionDescriptor>) -> Result<Self, PermissionRegistryError> {
        Self::from_tables(&BUILTIN_DESCRIPTORS, BUILTIN_PERMISSION_MESSAGES, extra)
    }

    /// Registry holding exactly the built-in permissions.
    ///
    /// # Errors
    ///
    /// Returns the registry error when the compile-time built-in tables
    /// violate registry invariants; the unit tests keep the tables valid.
    pub fn builtin() -> Result<Self, PermissionRegistryError> {
        Self::new(Vec::new())
    }

    fn from_tables(
        builtins: &[PermissionDescriptor],
        messages: &[PermissionLocalizationMessage<'_>],
        extra: Vec<PermissionDescriptor>,
    ) -> Result<Self, PermissionRegistryError> {
        let localization =
            PermissionLocalization::from_messages(DEFAULT_PERMISSION_LOCALE, messages)?;
        let mut entries = BTreeMap::new();
        for descriptor in builtins.iter().cloned() {
            insert_descriptor(&mut entries, &localization, descriptor)?;
        }
        for descriptor in extra {
            if descriptor.id.is_builtin() {
                return Err(PermissionRegistryError::ReservedNamespace { id: descriptor.id });
            }
            insert_descriptor(&mut entries, &localization, descriptor)?;
        }
        Ok(Self {
            entries,
            localization,
        })
    }

    /// Descriptor registered under `id`, if any.
    #[must_use]
    pub fn get(&self, id: &PermissionId) -> Option<&PermissionDescriptor> {
        self.entries.get(id).map(|entry| &entry.descriptor)
    }

    /// Whether `id` is registered.
    #[must_use]
    pub fn contains(&self, id: &PermissionId) -> bool {
        self.entries.contains_key(id)
    }

    /// All registered descriptors ordered by identifier.
    pub fn all(&self) -> impl Iterator<Item = &PermissionDescriptor> {
        self.entries.values().map(|entry| &entry.descriptor)
    }

    /// All registered descriptors with their default-locale label, ordered
    /// by identifier.
    pub fn labeled(&self) -> impl Iterator<Item = (&PermissionDescriptor, &str)> {
        self.entries
            .values()
            .map(|entry| (&entry.descriptor, entry.label.as_str()))
    }

    /// Descriptors of one semantic kind ordered by identifier.
    pub fn by_kind(&self, kind: PermissionKind) -> impl Iterator<Item = &PermissionDescriptor> {
        self.all().filter(move |descriptor| descriptor.kind == kind)
    }

    /// Validated label translations of every registered descriptor.
    #[must_use]
    pub fn localization(&self) -> &PermissionLocalization {
        &self.localization
    }

    /// Number of registered descriptors.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether no descriptor is registered.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// Inserts one descriptor after checking kind agreement, duplicates, and
/// that its label key is translated.
fn insert_descriptor(
    entries: &mut BTreeMap<PermissionId, RegisteredPermission>,
    localization: &PermissionLocalization,
    descriptor: PermissionDescriptor,
) -> Result<(), PermissionRegistryError> {
    let actual_kind = descriptor.id.kind();
    if actual_kind != descriptor.kind {
        return Err(PermissionRegistryError::KindMismatch {
            id: descriptor.id,
            declared: descriptor.kind,
        });
    }
    if entries.contains_key(&descriptor.id) {
        return Err(PermissionRegistryError::Duplicate { id: descriptor.id });
    }
    // Every locale carries the default locale's key set, so a default-locale
    // hit proves the key is translated everywhere.
    let Some(label) = localization.default_text(descriptor.label_i18n_key) else {
        return Err(PermissionRegistryError::MissingLabelTranslation {
            id: descriptor.id,
            key: descriptor.label_i18n_key,
        });
    };
    let label = label.to_string();
    entries.insert(
        descriptor.id.clone(),
        RegisteredPermission { descriptor, label },
    );
    Ok(())
}

/// Built-in admin-area permission identifiers
/// (`com.astercosm.yggdrasil.permission.admin.*`).
///
/// These are grant-scoped panel areas assigned to operator accounts; full
/// admins pass every gate without holding any of them.
#[expect(
    clippy::module_inception,
    reason = "the identifier trees are permission::admin.* and capability.* by design; \
              the outer module owns the shared newtype, kinds, and registry"
)]
pub mod permission {
    /// Admin-panel area permissions.
    pub mod admin {
        use super::super::PermissionId;

        /// Dashboard and server overview pages.
        pub const OVERVIEW: PermissionId =
            PermissionId::builtin("com.astercosm.yggdrasil.permission.admin.overview");
        /// User account management.
        pub const USERS: PermissionId =
            PermissionId::builtin("com.astercosm.yggdrasil.permission.admin.users");
        /// Minecraft profile management.
        pub const PROFILES: PermissionId =
            PermissionId::builtin("com.astercosm.yggdrasil.permission.admin.profiles");
        /// Texture library moderation.
        pub const TEXTURE_LIBRARY: PermissionId =
            PermissionId::builtin("com.astercosm.yggdrasil.permission.admin.texture_library");
        /// Audit log access.
        pub const AUDIT: PermissionId =
            PermissionId::builtin("com.astercosm.yggdrasil.permission.admin.audit");
        /// Background task management.
        pub const TASKS: PermissionId =
            PermissionId::builtin("com.astercosm.yggdrasil.permission.admin.tasks");
    }
}

/// Built-in player capability identifiers
/// (`com.astercosm.yggdrasil.capability.*`).
///
/// These are deny-scoped abilities targeted by user bans.
pub mod capability {
    /// Yggdrasil protocol capabilities.
    pub mod yggdrasil {
        use super::super::PermissionId;

        /// Blocks Yggdrasil authenticate/refresh/token operations.
        pub const ACCESS: PermissionId =
            PermissionId::builtin("com.astercosm.yggdrasil.capability.yggdrasil.access");
        /// Blocks the multiplayer join handshake for this account.
        pub const JOIN: PermissionId =
            PermissionId::builtin("com.astercosm.yggdrasil.capability.yggdrasil.join");
    }

    /// Minecraft profile capabilities.
    pub mod profile {
        use super::super::PermissionId;

        /// Blocks creating, renaming, or deleting Minecraft profiles.
        pub const MANAGE: PermissionId =
            PermissionId::builtin("com.astercosm.yggdrasil.capability.profile.manage");
    }

    /// Texture capabilities.
    pub mod texture {
        use super::super::PermissionId;

        /// Blocks uploading new textures.
        pub const UPLOAD: PermissionId =
            PermissionId::builtin("com.astercosm.yggdrasil.capability.texture.upload");
    }

    /// Shared texture library capabilities.
    pub mod texture_library {
        use super::super::PermissionId;

        /// Blocks interacting with the shared texture library.
        pub const INTERACT: PermissionId =
            PermissionId::builtin("com.astercosm.yggdrasil.capability.texture_library.interact");
    }
}

#[cfg(test)]
mod tests;
