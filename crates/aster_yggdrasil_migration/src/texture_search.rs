//! Schema objects behind texture text search.
//!
//! The search indexes are pure derivatives the database maintains: SQLite FTS5
//! trigram tables kept in sync by triggers, PostgreSQL `pg_trgm` GIN indexes
//! and MySQL ngram `FULLTEXT` indexes. The migration that creates them and the
//! application (query layer and startup readiness check) share these names so
//! neither can drift from the other.

use aster_forge_db_migration::SqliteFtsConfig;

/// One SQLite FTS5 trigram table mirroring one text column of a source table,
/// keyed by the source row's `id` (the FTS `rowid`).
#[derive(Debug, Clone, Copy)]
pub struct SqliteSearchTable {
    /// FTS5 virtual table name.
    pub virtual_table: &'static str,
    /// Source table whose rows the virtual table mirrors.
    pub source_table: &'static str,
    /// Mirrored source column (one-element slice for the Forge builder).
    pub columns: &'static [&'static str],
    /// `AFTER INSERT` synchronization trigger.
    pub insert_trigger: &'static str,
    /// `AFTER DELETE` synchronization trigger.
    pub delete_trigger: &'static str,
    /// `AFTER UPDATE OF <column>` synchronization trigger.
    pub update_trigger: &'static str,
}

impl SqliteSearchTable {
    /// The Forge FTS builder configuration for this table.
    pub fn fts_config(&self) -> SqliteFtsConfig<'static> {
        SqliteFtsConfig {
            virtual_table: self.virtual_table,
            source_table: self.source_table,
            columns: self.columns,
            insert_trigger: self.insert_trigger,
            delete_trigger: self.delete_trigger,
            update_trigger: self.update_trigger,
        }
    }

    /// Every schema object this table owns: the virtual table and its triggers.
    pub fn objects(&self) -> [&'static str; 4] {
        [
            self.virtual_table,
            self.insert_trigger,
            self.delete_trigger,
            self.update_trigger,
        ]
    }
}

/// Wardrobe display names (the texture name shown in listings).
pub const SQLITE_WARDROBE_DISPLAY_NAME: SqliteSearchTable = SqliteSearchTable {
    virtual_table: "wardrobe_items_search_fts",
    source_table: "wardrobe_items",
    columns: &["display_name"],
    insert_trigger: "trg_wardrobe_items_search_fts_ai",
    delete_trigger: "trg_wardrobe_items_search_fts_ad",
    update_trigger: "trg_wardrobe_items_search_fts_au",
};

/// Texture library tag names.
pub const SQLITE_TEXTURE_TAG_NAME: SqliteSearchTable = SqliteSearchTable {
    virtual_table: "minecraft_texture_tags_search_fts",
    source_table: "minecraft_texture_tags",
    columns: &["name"],
    insert_trigger: "trg_minecraft_texture_tags_search_fts_ai",
    delete_trigger: "trg_minecraft_texture_tags_search_fts_ad",
    update_trigger: "trg_minecraft_texture_tags_search_fts_au",
};

/// Account usernames (the uploader's login name).
pub const SQLITE_USER_USERNAME: SqliteSearchTable = SqliteSearchTable {
    virtual_table: "users_search_fts",
    source_table: "users",
    columns: &["username"],
    insert_trigger: "trg_users_search_fts_ai",
    delete_trigger: "trg_users_search_fts_ad",
    update_trigger: "trg_users_search_fts_au",
};

/// Every SQLite FTS table texture search reads.
///
/// `user_profiles.display_name` has none: the Forge FTS builder keys the
/// virtual table by an `id` column and `user_profiles` is keyed by `user_id`,
/// so that one column is matched with `LIKE` on SQLite (one row per account)
/// until AsterCommunity/AsterForge#146 adds a rowid column option.
pub const SQLITE_SEARCH_TABLES: [SqliteSearchTable; 3] = [
    SQLITE_WARDROBE_DISPLAY_NAME,
    SQLITE_TEXTURE_TAG_NAME,
    SQLITE_USER_USERNAME,
];

/// Shadow tables SQLite creates next to every FTS5 virtual table.
pub const SQLITE_FTS_SHADOW_TABLE_SUFFIXES: [&str; 5] =
    ["_config", "_content", "_data", "_docsize", "_idx"];

/// Returns `true` for an FTS virtual table of texture search or one of its
/// shadow tables: derived search state, never product data to copy.
pub fn is_sqlite_search_table(name: &str) -> bool {
    SQLITE_SEARCH_TABLES.iter().any(|table| {
        name == table.virtual_table
            || name
                .strip_prefix(table.virtual_table)
                .is_some_and(|suffix| SQLITE_FTS_SHADOW_TABLE_SUFFIXES.contains(&suffix))
    })
}

/// One single-column search index on PostgreSQL or MySQL.
#[derive(Debug, Clone, Copy)]
pub struct SearchIndex {
    /// Index name.
    pub name: &'static str,
    /// Indexed table.
    pub table: &'static str,
    /// Indexed text column.
    pub column: &'static str,
}

/// PostgreSQL extension providing the trigram operator classes.
pub const POSTGRES_TRIGRAM_EXTENSION: &str = "pg_trgm";

/// PostgreSQL `pg_trgm` GIN indexes; they accelerate `ILIKE '%q%'`.
pub const POSTGRES_TRIGRAM_INDEXES: [SearchIndex; 4] = [
    SearchIndex {
        name: "idx_wardrobe_items_display_name_trgm",
        table: "wardrobe_items",
        column: "display_name",
    },
    SearchIndex {
        name: "idx_minecraft_texture_tags_name_trgm",
        table: "minecraft_texture_tags",
        column: "name",
    },
    SearchIndex {
        name: "idx_users_username_trgm",
        table: "users",
        column: "username",
    },
    SearchIndex {
        name: "idx_user_profiles_display_name_trgm",
        table: "user_profiles",
        column: "display_name",
    },
];

/// MySQL ngram `FULLTEXT` indexes; `MATCH(column)` must name exactly one of
/// them.
pub const MYSQL_FULLTEXT_INDEXES: [SearchIndex; 4] = [
    SearchIndex {
        name: "ftx_wardrobe_items_display_name",
        table: "wardrobe_items",
        column: "display_name",
    },
    SearchIndex {
        name: "ftx_minecraft_texture_tags_name",
        table: "minecraft_texture_tags",
        column: "name",
    },
    SearchIndex {
        name: "ftx_users_username",
        table: "users",
        column: "username",
    },
    SearchIndex {
        name: "ftx_user_profiles_display_name",
        table: "user_profiles",
        column: "display_name",
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sqlite_search_table_detection_covers_virtual_and_shadow_tables_only() {
        for table in SQLITE_SEARCH_TABLES {
            assert!(is_sqlite_search_table(table.virtual_table));
            for suffix in SQLITE_FTS_SHADOW_TABLE_SUFFIXES {
                assert!(is_sqlite_search_table(&format!(
                    "{}{suffix}",
                    table.virtual_table
                )));
            }
            assert!(!is_sqlite_search_table(table.source_table));
            assert!(!is_sqlite_search_table(&format!(
                "{}_segments",
                table.virtual_table
            )));
        }
        assert!(!is_sqlite_search_table("users_search"));
    }

    #[test]
    fn search_builders_accept_every_configured_name() {
        for table in SQLITE_SEARCH_TABLES {
            aster_forge_db_migration::sqlite_fts_up_statements(&table.fts_config())
                .expect("configured SQLite FTS names must be valid identifiers");
        }
        for index in MYSQL_FULLTEXT_INDEXES {
            aster_forge_db_migration::mysql_fulltext_index_sql(
                index.name,
                index.table,
                &[index.column],
            )
            .expect("configured MySQL FULLTEXT names must be valid identifiers");
        }
    }
}
