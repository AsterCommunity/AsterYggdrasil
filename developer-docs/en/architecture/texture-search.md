# Texture Search

Text search (`q`) on the texture listings: the public library (`GET /api/v1/pub/texture-library/textures`), the owner's wardrobe (`GET /api/v1/me/wardrobe/textures`) and the admin library listing (`GET /api/v1/admin/texture-library/textures`). It matches the wardrobe display name, tag names, and the uploader's username and profile display name. E-mail addresses are never searched.

## Indexes Are Database-Maintained

Migration `m20261201_000001_texture_search_indexes` creates the indexes; the names live in `aster_yggdrasil_migration::texture_search` and are shared by the migration, the query layer (`db::repository::texture_search`) and the startup check (`db::texture_search`). No service writes to an index, so no write path can leave one stale. The migration uses Forge's builders (`aster_forge_db_migration::{sqlite_fts_up_statements, postgres_trigram_index, mysql_fulltext_index_sql}`) and is reversible.

| Backend | Index | Maintained by |
| --- | --- | --- |
| SQLite | FTS5 `trigram` tables `wardrobe_items_search_fts`, `minecraft_texture_tags_search_fts`, `users_search_fts` (rowid = source `id`) | `AFTER INSERT/DELETE/UPDATE` triggers; back-filled by the migration |
| PostgreSQL | `pg_trgm` GIN indexes on `wardrobe_items.display_name`, `minecraft_texture_tags.name`, `users.username`, `user_profiles.display_name` | PostgreSQL |
| MySQL | ngram `FULLTEXT` indexes on the same four columns | InnoDB |

`user_profiles.display_name` has no SQLite FTS table: Forge's FTS builder keys the virtual table by an `id` column and `user_profiles` is keyed by `user_id`, so on SQLite that one column is matched with `LIKE` (one row per account) until AsterCommunity/AsterForge#146 lets the builder take another rowid column.

MySQL indexes are created with `innodb_ft_enable_stopword = OFF`. The ngram parser drops every token that *contains* a stopword, and the default InnoDB list holds `a` and `i`, so with stopwords most Latin-script names would lose most of their bigrams and searches like `ali` would miss `Alice`. The setting is fixed per table when its `FULLTEXT` index is created.

Startup (`db::runtime::prepare_database_handles`) runs `ensure_texture_search_ready` after migrations and refuses to start, naming the missing objects, when a table, trigger, index or the `pg_trgm` extension is missing, or when SQLite lacks FTS5 with the trigram tokenizer. The offline `database-migrate` command ignores the SQLite FTS tables and their shadow tables: the target rebuilds its own indexes.

## Visibility Stays in the Query

Indexes only select candidates. Every listing applies its own filters in the same query: the public library returns only public textures with a published library round and a wardrobe entry; the wardrobe returns only the caller's textures; the admin listing covers every collected texture. A stale or corrupted index entry can therefore never surface a private, unpublished, rejected or withdrawn texture (`stale_sqlite_index_entries_cannot_leak_hidden_textures`).

## Matching Semantics

The query is trimmed; a blank `q` means no search. It is at most 96 characters and is matched as **one case-insensitive substring (phrase)** against each field: `red dragon` finds `Big Red Dragon`, `dragon red` does not. `%`, `_`, `\`, quotes and FTS or boolean operators are literal text; a query containing NUL matches nothing.

| Backend | Three or more characters | One or two characters |
| --- | --- | --- |
| SQLite | FTS5 trigram `MATCH` on a quoted phrase; Unicode case folding — except `user_profiles.display_name`, which always uses `LOWER(column) LIKE` (ASCII-only case folding) | `LOWER(column) LIKE`; ASCII-only case folding |
| PostgreSQL | `ILIKE '%q%'` with the trigram index | `ILIKE` (no index) |
| MySQL | `MATCH ... AGAINST` (boolean mode, quoted phrase) when the query is only letters and digits, otherwise `LOWER(column) LIKE` | `LOWER(column) LIKE` |

Accents are significant on SQLite and PostgreSQL (`cafe` does not find `Café`); on MySQL they follow the column collation. Chinese text works on every backend: three or more characters use the index, one or two characters fall back to `LIKE`.

## Ranking and Pagination

With `q`, results are ordered by relevance tier, then `updated_at` and `id` descending: 3 display name, 2 tag, 1 uploader name (a texture takes its highest tier). The page's `next_cursor` (`TextureListCursor`) carries `value` (`updated_at`), `id` and `rank`; send them back as `after_updated_at`, `after_id` and `after_rank`. `after_rank` is required with `q` when paginating and rejected without it. Without `q` the order and cursor are unchanged (no `rank`). `keyword` (substring over hash, MIME type, display name and enum names) is kept as an additional filter.
