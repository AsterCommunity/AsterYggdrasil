# 材质搜索

材质列表的文本搜索(`q`):公开材质库(`GET /api/v1/pub/texture-library/textures`)、拥有者的衣柜(`GET /api/v1/me/wardrobe/textures`)和管理端材质库列表(`GET /api/v1/admin/texture-library/textures`)。匹配衣柜展示名、标签名,以及上传者的用户名和资料展示名。邮箱地址永远不参与搜索。

## 索引由数据库维护

迁移 `m20261201_000001_texture_search_indexes` 创建索引;名称定义在 `aster_yggdrasil_migration::texture_search`,由迁移、查询层(`db::repository::texture_search`)和启动检查(`db::texture_search`)共用。服务层从不写索引,任何写路径都不可能让索引过期。迁移使用 Forge 的构建器(`aster_forge_db_migration::{sqlite_fts_up_statements, postgres_trigram_index, mysql_fulltext_index_sql}`),可回滚。

| 后端 | 索引 | 维护方 |
| --- | --- | --- |
| SQLite | FTS5 `trigram` 表 `wardrobe_items_search_fts`、`minecraft_texture_tags_search_fts`、`users_search_fts`(rowid = 源表 `id`) | `AFTER INSERT/DELETE/UPDATE` 触发器;迁移时回填 |
| PostgreSQL | `wardrobe_items.display_name`、`minecraft_texture_tags.name`、`users.username`、`user_profiles.display_name` 上的 `pg_trgm` GIN 索引 | PostgreSQL |
| MySQL | 同样四列上的 ngram `FULLTEXT` 索引 | InnoDB |

`user_profiles.display_name` 在 SQLite 上没有 FTS 表:Forge 的 FTS 构建器按 `id` 列作为虚拟表的键,而 `user_profiles` 以 `user_id` 为主键,因此 SQLite 上该列用 `LIKE` 匹配(每个账号一行),待 AsterCommunity/AsterForge#146 支持指定 rowid 列后补上 FTS 表。

MySQL 索引在 `innodb_ft_enable_stopword = OFF` 下创建。ngram 解析器会丢弃所有*包含*停用词的 token,而 InnoDB 默认停用词表含有 `a` 和 `i`,开启停用词时大多数拉丁字母名称会丢掉大部分二元组,`ali` 之类的搜索会找不到 `Alice`。该设置在表的 `FULLTEXT` 索引创建时固定。

启动流程(`db::runtime::prepare_database_handles`)在迁移后执行 `ensure_texture_search_ready`;缺少任何表、触发器、索引或 `pg_trgm` 扩展,或 SQLite 不支持带 trigram 分词器的 FTS5 时,拒绝启动并列出缺失对象。离线 `database-migrate` 命令忽略 SQLite FTS 表及其影子表,目标库自行重建索引。

## 可见性过滤留在查询层

索引只负责筛选候选。每个列表都在同一查询里应用自己的过滤:公开材质库只返回公开、库轮次已发布且在衣柜中的材质;衣柜只返回调用者自己的材质;管理端覆盖所有已收藏的材质。因此过期或损坏的索引条目也不可能暴露私有、未发布、被拒或已撤回的材质(`stale_sqlite_index_entries_cannot_leak_hidden_textures`)。

## 匹配语义

查询先去除首尾空白;空白的 `q` 表示不搜索。最长 96 个字符,作为**一个不区分大小写的子串(短语)**与每个字段匹配:`red dragon` 能找到 `Big Red Dragon`,`dragon red` 不能。`%`、`_`、`\`、引号以及 FTS 或布尔运算符都按字面处理;包含 NUL 的查询不匹配任何内容。

| 后端 | 三个及以上字符 | 一到两个字符 |
| --- | --- | --- |
| SQLite | 对带引号短语执行 FTS5 trigram `MATCH`;Unicode 大小写折叠——`user_profiles.display_name` 除外,它始终用 `LOWER(column) LIKE`(仅 ASCII 大小写折叠) | `LOWER(column) LIKE`;仅 ASCII 大小写折叠 |
| PostgreSQL | `ILIKE '%q%'`,走 trigram 索引 | `ILIKE`(不走索引) |
| MySQL | 查询只含字母和数字时用 `MATCH ... AGAINST`(布尔模式、带引号短语),否则 `LOWER(column) LIKE` | `LOWER(column) LIKE` |

SQLite 与 PostgreSQL 区分重音(`cafe` 找不到 `Café`);MySQL 取决于列排序规则。中文在所有后端都可搜索:三个及以上字符走索引,一到两个字符回退到 `LIKE`。

## 排序与分页

带 `q` 时按相关度档位排序,其次按 `updated_at`、`id` 降序:展示名 3、标签 2、上传者名 1(取材质命中的最高档)。分页的 `next_cursor`(`TextureListCursor`)包含 `value`(`updated_at`)、`id` 和 `rank`,分别以 `after_updated_at`、`after_id`、`after_rank` 传回。带 `q` 翻页时必须提供 `after_rank`,不带 `q` 时传入会被拒绝。不带 `q` 时排序与游标不变(没有 `rank`)。`keyword`(对哈希、MIME 类型、展示名和枚举名的子串匹配)作为附加过滤保留。
