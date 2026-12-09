---
description: AsterYggdrasil 升级清单，覆盖升级前备份、会拒绝启动的配置变化、需要手动修改的配置、数据库迁移说明和升级后检查。
---

# 升级清单

这一页列出升级 AsterYggdrasil 实例前后要做的事。下一个版本一节列出了所有需要运维操作的变化；完整变化见[更新日志](https://github.com/AsterCommunity/AsterYggdrasil/blob/master/CHANGELOG.zh.md)。

::: warning 升级前先备份
升级会在启动时执行不可逆的数据库迁移。启动新版本前，先备份 `config.toml`、数据库和对象存储后端。回滚的唯一方式是恢复这份备份。
:::

## 每次升级 {#every-upgrade}

1. 阅读更新日志中对应版本的章节，尤其是 **Breaking Changes**。
2. 把 `config.toml`、数据库和对象存储后端作为一套备份（见[备份对象](/deployment/#备份对象)）。
3. 确认数据库账号可以建表和改表：启动时会执行迁移。
4. 启动新版本**之前**，完成该版本列出的手动修改，并取消它会拒绝的环境变量。
5. 停掉旧版本，启动新版本，观察日志直到服务正常监听且没有迁移错误。
6. 按[升级后检查](#after-upgrading)逐项确认。

## 下一个版本（Unreleased） {#next-release}

### 停掉全部实例 {#stop-every-instance}

本版本是硬切换，不支持滚动升级。第一个新实例启动前，先停掉所有 API 和 worker 实例：

- 运行时配置、邮件 outbox、审计日志、定时任务和运行时 lease 移到 AsterForge 自己的表。迁移会复制数据并删除旧表，仍在运行的旧实例会丢失这些数据。
- 维护任务 lease、配置 reload 消息和定时任务键改用 `com.astercosm.yggdrasil` 命名空间。新旧实例会各自拿到 lease，并互相忽略 reload 通知。

### 升级起点 {#upgrade-floor}

没有限制：所有已发布版本都可以直接升级到本版本。

### 会拒绝启动的配置变化 {#config-changes-that-refuse-startup}

出现下列任一情况时，新版本拒绝启动，错误信息会指出对应设置。这些检查都在数据库迁移之前执行，被拒绝的启动不会改动数据库。

| 设置 | 何时拒绝 | 处理方式 |
| --- | --- | --- |
| `ASTER__LOGGING__FORMAT`、`ASTER__LOGGING__FILE`、`ASTER__LOGGING__ENABLE_ROTATION`、`ASTER__LOGGING__MAX_BACKUPS`、`ASTER__CONFIG_SYNC__TOPIC` | 设置了该环境变量（不区分大小写，各段之间用 `__` 或 `.` 均算，config-rs 都会读取）。环境变量永远不会被自动改写 | 取消该变量；错误信息会说明替代项（`[[logging.outputs]]`，topic 则没有替代项） |
| 任意 `ASTER__` 环境变量 | 两个变量设置了同一个键，或一个设置某个键、另一个设置它下面的键（如 `ASTER__AUTH__JWT_SECRET` 与 `aster__auth.jwt_secret`）：config-rs 会以随机顺序应用它们 | 只保留一个；错误信息会列出两个变量和对应的键 |
| `[logging]` 的 `format`、`file`、`enable_rotation`、`max_backups` | 无法自动迁移：同时设置了 `outputs`、`format` 不是 `text` 或 `json`、`max_backups = 0`，或取值类型不对 | 按下表手动改写该节 |
| `config.toml` | 需要迁移但文件是只读的、是链接，或以单个文件的形式挂载进容器（启动时会替换整个文件，这种挂载不允许替换） | 让文件可写，改为挂载它所在的目录，或按下面的说明手动修改 |
| `[auth]` 的 `jwt_secret`、`mfa_secret_key`、`signature_key_secret_key`、`verification_secret_key` | 缺少某个密钥而 `config.toml` 是只读的、是链接或以单个文件挂载，或者签名密钥、验证密钥太弱（不足 32 个字符，或不同字符少于 8 个） | 让文件在一次启动期间可写（或改为挂载目录），启动会生成缺少的密钥并把文件权限设为 `0600`；也可以在文件或环境变量中自行设置这些密钥 |
| `network_trust.trusted_proxies` | 某一项不是合法的 IP 地址或 CIDR 网段 | 修正或删除该项 |
| `[cache]` | 任一部署 profile 下，backend 未知、Redis URL 格式错误或 Redis 拒绝登录 | 修正配置。Redis 只是不可达时，`single` 实例仍会以 memory cache 启动 |
| `rate_limit.redis_eviction`（默认 `require_no_eviction`） | Redis cache 可能淘汰 key（设置了 `maxmemory` 且策略不是 `noeviction`） | 把 Redis 设为 `maxmemory-policy noeviction`，或设置 `rate_limit.redis_eviction = "accept_eviction_risk"` |
| `auth.password_hash_max_concurrency` | 不在 1 到 64 之间（以前只拒绝 0） | 设为 1 到 64 之间的值；默认值是 2 |

有一项检查在数据库迁移之后执行，因为它从数据库读取运行时设置：

| 设置 | 何时拒绝 | 处理方式 |
| --- | --- | --- |
| `auth_access_token_ttl_secs`、`auth_refresh_token_ttl_secs` | 已保存的值不是 1 到 31536000（365 天）之间的整数秒。以前的版本接受任意正数，其他值则改用默认值 |
| `auth_register_activation_ttl_secs`、`auth_contact_change_ttl_secs`、`auth_password_reset_ttl_secs`、`auth_user_invitation_ttl_secs`、`auth_email_code_login_ttl_secs` | 已保存的值不是 1 到 2592000（30 天）之间的整数秒 | 同上 |
| `auth_contact_verification_resend_cooldown_secs`、`auth_password_reset_request_cooldown_secs`、`auth_email_code_login_resend_cooldown_secs` | 已保存的值不是 1 到 86400（一天）之间的整数秒 | 同上 | 在 `aster_forge_system_config` 表中改成有效值（错误信息会列出每个键及其默认值），然后重新启动。运行中的实例读到这样的值时会保留上一个有效值并记录警告；管理端设置也会拒绝保存这样的值 |

### 自动迁移的配置变化 {#config-changes-migrated-automatically}

启动时会在加载前改写 `config.toml` 中的这些 key。改写前先把原文件保存为同目录下的 `config.toml.bak-<UTC 时间戳>`，保留注释，并逐项打印改动。已经是新结构的文件不会被改动。

| 旧写法 | 新写法 |
| --- | --- |
| `[logging]` 的 `format`、`file`、`enable_rotation`、`max_backups`。旧版本会把它们写进生成的 `data/config.toml`，所以几乎所有实例都带有这些 key | 一个 `[[logging.outputs]]` 条目（对照见下表）；`level` 保留 |
| `[config_sync]` 的 `topic` | 移除。reload 通道由产品命名空间和 `config_sync.endpoint` 中的 Redis 数据库编号推导 |

`[logging]` 各 key 的迁移方式：

| 旧写法 | 新写法 |
| --- | --- |
| `file = ""`（或没有 `file`） | `kind = "console"`，`format` 不变 |
| `file = "logs/aster.log"` | `kind = "file"`、`path = "logs/aster.log"`，`format` 不变，替换掉 console 输出（想同时保留控制台输出需手动再加一个 console 输出） |
| `format = "text"` 或 `"json"` | 输出上写同样的 `format`。旧版本把其他取值都按 text 处理，现在会被拒绝 |
| `enable_rotation = true`（旧默认值） | 文件输出上写 `rotation = "daily"` |
| `enable_rotation = false` | `rotation = "never"`，不写 `retention` |
| `max_backups = 7` | 轮转的文件输出上写 `retention = 7`；没有 `max_backups` 时默认仍保留 5 个文件 |

旧版本生成的默认配置会变为：

```toml
[logging]
level = "info"

[[logging.outputs]]
kind = "console"
format = "text"
```

依赖 Forge 事件字段的日志查询也要更新，例如 `task.name` 改为 `task`。

### 需要手动修改的配置 {#config-changes-that-need-a-manual-edit}

- 原先共用一台 Redis、靠 `config_sync.topic` 区分 reload 通知的两套部署，现在会互相收到通知。请在各自的 `config_sync.endpoint` URL 中使用不同的数据库编号（`redis://cache:6379/1`、`redis://cache:6379/2`）。

### 数据库迁移说明 {#database-migration-notes}

- **缺少迁移历史的数据库会被拒绝。** 如果数据库中已有 `users`、`user_profiles` 或 `auth_sessions`，但产品迁移历史（`seaql_migrations`）为空或不存在（例如恢复的转储缺了这张表，或连错了数据库），启动会在改动任何内容之前拒绝。请恢复迁移历史或整份备份，或改用空数据库。本版本不认识的迁移历史、或中间有缺口的历史同样会被拒绝。
- **导入前检查 public id。** 迁移 `m20261207_000001_require_canonical_public_ids` 发现任一 `users.public_uuid` 不是规范的小写 UUID v4 时会停止升级，并列出最多 20 个用户 id，此时还没有导入旧表。SQLite 和 PostgreSQL 会回滚整个迁移，数据库保持不变。MySQL 的 DDL 会随执行提交，Forge 的新表和检查之前已执行的产品迁移会保留。修正列出的账号后重新启动新版本；如要退回旧版本，请先恢复备份。
- **用户名和邮箱地址必须有规范形式。** 只要有已保存的用户名或地址无法解析，或两个账号规范化后相同，迁移 `m20261128_000001_require_canonical_logins` 就会停止升级。用户名为 4 到 16 个 ASCII 字母、数字、`_` 和 `-`，不区分大小写时也不能重复。错误信息列出最多 100 行，并给出修正它们的 SQL。SQLite 和 PostgreSQL 会回滚整个迁移。MySQL 上，Forge 的新表和检查之前已执行的产品迁移会保留：请用 SQL 修正后重新启动新版本，或先恢复备份再退回旧版本。
- **玩家名不能只在大小写上不同。** Minecraft 把 `Steve` 和 `steve` 视为同一个玩家，本版本在所有数据库上也这样处理。只要有两个玩家名仅大小写不同，同一个迁移就会停止升级，不会自动改名。SQLite 和 PostgreSQL 原先按字节比较玩家名，所以可能存有这样的名字；MySQL 只有在使用区分大小写的排序规则时才会出现。错误信息最多列出 100 组（每组最多 20 个角色，并说明还有多少），附上角色 id，并与用户名、邮箱冲突一起列出，一次运行就能看到所有需要处理的地方。把每组中除一个以外的角色改名（SQLite 和 PostgreSQL 上可以在旧版本的管理面板中改，或执行 `UPDATE minecraft_profiles SET name = '<新名字>' WHERE id = <id>;`），然后重新启动。升级前可用以下查询提前查找：`SELECT LOWER(name), COUNT(*) FROM minecraft_profiles GROUP BY LOWER(name) HAVING COUNT(*) > 1;`。之后迁移 `m20261209_000003_player_name_keys` 为每个名字保存一个键并设为唯一；显示的拼写保持玩家原来的写法。
- **`config.toml` 要和数据库一起备份。** Yggdrasil 签名私钥现在用 `[auth].signature_key_secret_key` 加密保存，丢失这个密钥就无法读取。首次启动会生成它。多实例部署时先启动一个实例，再把它的四个 `[auth]` 密钥复制到其他实例。
- **升级前发出的邮件链接会失效。** 激活、密码重置和邮箱变更链接都需要重新申请。
- **Forge 表导入不可逆。** 迁移 `m20261208_000001` 到 `000005` 把数据复制进 `aster_forge_*` 表并删除旧表。回滚只能恢复备份。
- **所有用户需要重新登录一次。** 迁移 `m20261208_000006_end_integer_subject_sessions` 会删除所有已保存的 refresh session，每个网页会话都会失效一次。Yggdrasil 启动器 token 不受影响。
- **环境变量中的密钥按原样读取。** 通过环境变量设置、看起来像数字或布尔值的 HMAC 密钥（例如 `ASTER__AUTH__JWT_SECRET`）以前会被强制转换，现在按原样读取，用它们签发的 token 将无法再通过验证；本版本的一次性重新登录已覆盖这一影响。
- **Redis 不能淘汰 key。** 使用 Redis cache 时，限流在所有实例间共享，启动时会检查 Redis 的淘汰策略（见上表）。托管 Redis 常默认使用 `volatile-lru` 等会淘汰 key 的策略。
- **面板地址移到 `/app`。** 升级前发出的重置密码和邀请邮件仍指向旧路径，升级后请重新发送。

## 升级后检查 {#after-upgrading}

1. `GET /health` 返回 200，`GET /health/ready` 报告 ready。
2. 登录网页面板（如上所述，需要重新登录一次）并打开管理面板。
3. 用真实启动器登录并进入一次测试服务器，确认皮肤能加载。
4. 检查日志中没有迁移错误，日志输出符合配置。

## 升级失败时 {#if-the-upgrade-fails}

- **配置、缓存或 Redis 检查被拒绝**：错误信息会指出对应设置。修正后重新启动；此时还没有执行任何迁移。
- **已保存的 token 有效期被拒绝**：这项检查在迁移之后执行。在 `aster_forge_system_config` 中修正该值后重新启动新版本；如要退回旧版本，请先恢复备份。
- **迁移出错**：查看日志中的具体错误。SQLite 和 PostgreSQL 上失败的迁移会整体回滚；MySQL 上失败之前的迁移会保留。在 MySQL 上出现任何迁移错误后，或任何数据库上 Forge 导入已经完成后，要启动旧版本都必须先恢复备份，因为旧版本无法识别迁移后的 schema。
