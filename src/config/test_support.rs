//! Stored rows for the config module's tests.

use aster_forge_config::system::{
    ConfigSource, ConfigValueType, ConfigVisibility, SyncConfigSnapshot, SystemConfigEntry,
};

use crate::config::definitions::{CONFIG_REGISTRY, Product};

/// A stored system row of `key` with the text `value`, with the registry's metadata.
pub(crate) fn entry(key: &str, value: &str) -> SystemConfigEntry {
    CONFIG_REGISTRY.apply_definition(SystemConfigEntry {
        id: 0,
        key: key.to_owned(),
        value: value.to_owned(),
        value_type: ConfigValueType::String,
        requires_restart: false,
        is_sensitive: false,
        source: ConfigSource::System,
        visibility: ConfigVisibility::Private,
        category: String::new(),
        description: String::new(),
        namespace: String::new(),
        updated_at: crate::runtime::clock::system_clock()
            .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
            .expect("the system clock should read"),
        updated_by: None,
    })
}

/// The stored rows `pairs`, as a build function reads them.
pub(crate) fn snapshot(pairs: &[(&str, &str)]) -> SyncConfigSnapshot<Product> {
    SyncConfigSnapshot::from_configs(pairs.iter().map(|(key, value)| entry(key, value)).collect())
}
