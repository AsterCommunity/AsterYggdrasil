//! Schema objects behind texture text search.
//!
//! The search indexes are pure derivatives the database maintains: SQLite FTS5
//! trigram tables kept in sync by triggers, PostgreSQL `pg_trgm` GIN indexes
//! and MySQL ngram `FULLTEXT` indexes. These are the objects the application
//! reads today (the query layer and the startup readiness check); the
//! adoption tests compare every migrated database with them. Each migration
//! keeps its own frozen list of what it created.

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

/// Every SQLite FTS table texture search reads.
///
/// The account display name (`account_profiles.display_name`) has none: it is matched with
/// `LIKE` on SQLite (one row per account), as before the account adoption.
pub const SQLITE_SEARCH_TABLES: [SqliteSearchTable; 2] =
    [SQLITE_WARDROBE_DISPLAY_NAME, SQLITE_TEXTURE_TAG_NAME];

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

/// PostgreSQL `pg_trgm` GIN indexes texture search reads; they accelerate `ILIKE '%q%'`.
pub const POSTGRES_TRIGRAM_INDEXES: [SearchIndex; 3] = [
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
        name: crate::m20261211_000004_reshape_users::POSTGRES_DISPLAY_NAME_SEARCH,
        table: aster_forge_auth::ACCOUNT_PROFILES_TABLE,
        column: "display_name",
    },
];

/// MySQL ngram `FULLTEXT` indexes texture search reads; `MATCH(column)` must name exactly one of
/// them.
pub const MYSQL_FULLTEXT_INDEXES: [SearchIndex; 3] = [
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
        name: crate::m20261211_000004_reshape_users::MYSQL_DISPLAY_NAME_SEARCH,
        table: aster_forge_auth::ACCOUNT_PROFILES_TABLE,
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
        // The username search the account adoption dropped is not texture search any more.
        assert!(!is_sqlite_search_table("users_search_fts"));
    }

    /// `create_sqlite_fts` validates the SQLite names before it runs anything, and the
    /// migration's own run covers them; the MySQL statement builder is checked here.
    #[test]
    fn mysql_builders_accept_every_configured_name() {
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
