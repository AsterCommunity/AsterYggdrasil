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
4. 启动新版本**之前**，按下面列出的每一项修改 `config.toml`。
5. 停掉旧版本，启动新版本，观察日志直到服务正常监听且没有迁移错误。
6. 按[升级后检查](#after-upgrading)逐项确认。

## 下一个版本（Unreleased） {#next-release}

### 停掉全部实例 {#stop-every-instance}

本版本是硬切换，不支持滚动升级。第一个新实例启动前，先停掉所有 API 和 worker 实例：

- 运行时配置、邮件 outbox、审计日志、定时任务和运行时 lease 移到 AsterForge 自己的表。迁移会复制数据并删除旧表，仍在运行的旧实例会丢失这些数据。
- 维护任务 lease、配置 reload 消息和定时任务键改用 `com.astercosm.yggdrasil` 命名空间。新旧实例会各自拿到 lease，并互相忽略 reload 通知。

### 会拒绝启动的配置变化 {#config-changes-that-refuse-startup}

出现下列任一情况时，新版本拒绝启动，错误信息会指出对应设置。加载配置时检查的设置会在任何迁移之前阻止启动；缓存和 Redis 检查在数据库迁移之后执行，修好后重新启动新版本，不要退回旧版本。

| 设置 | 何时拒绝 | 检查时机 | 处理方式 |
| --- | --- | --- | --- |
| `[logging]` 的 `format`、`file`、`enable_rotation`、`max_backups` | `config.toml` 或 `ASTER__LOGGING__*` 覆盖中出现其中任一 key。旧版本会把它们写进生成的 `data/config.toml`，所以几乎所有实例都带有这些 key | 加载配置 | 改写为 `[[logging.outputs]]`（见下表）。错误信息会按你的取值给出替换内容 |
| `network_trust.trusted_proxies` | 某一项不是合法的 IP 地址或 CIDR 网段 | 加载配置 | 修正或删除该项 |
| `[cache]` | 任一部署 profile 下，backend 未知、Redis URL 格式错误或 Redis 拒绝登录 | 迁移之后 | 修正配置。Redis 只是不可达时，`single` 实例仍会以 memory cache 启动 |
| `rate_limit.redis_eviction`（默认 `require_no_eviction`） | Redis cache 可能淘汰 key（设置了 `maxmemory` 且策略不是 `noeviction`） | 迁移之后 | 把 Redis 设为 `maxmemory-policy noeviction`，或设置 `rate_limit.redis_eviction = "accept_eviction_risk"` |

### 自动迁移的配置变化 {#config-changes-migrated-automatically}

本版本没有。下面每一项配置变化都需要手动修改。

### 需要手动修改的配置 {#config-changes-that-need-a-manual-edit}

`[logging]` 输出，旧 → 新：

| 旧写法 | 新写法 |
| --- | --- |
| `format = "text"` 且 `file = ""` | `[[logging.outputs]]`，`kind = "console"`、`format = "text"` |
| `format = "json"` | 在输出上写 `format = "json"`；旧版本中其他取值都按 text 处理 |
| `file = "logs/aster.log"` | `[[logging.outputs]]`，`kind = "file"`、`path = "logs/aster.log"`，替换掉 console 输出（想同时保留控制台输出就再加一个 console 输出） |
| `enable_rotation = true`（旧默认值） | 文件输出上写 `rotation = "daily"` |
| `enable_rotation = false` | `rotation = "never"`，不写 `retention` |
| `max_backups = 5`（旧默认值） | 轮转的文件输出上写 `retention = 5` |
| `level = "info"` | 不变：`level` 取 `off`、`error`、`warn`、`info`、`debug`、`trace` 之一；按模块的级别写在 `targets` |

旧版本生成的默认配置改写后为：

```toml
[logging]
level = "info"

[[logging.outputs]]
kind = "console"
format = "text"
```

依赖 Forge 事件字段的日志查询也要更新，例如 `task.name` 改为 `task`。

### 数据库迁移说明 {#database-migration-notes}

- **导入前检查 public id。** 迁移 `m20261207_000001_require_canonical_public_ids` 发现任一 `users.public_uuid` 不是规范的小写 UUID v4 时会停止升级，并列出最多 20 个用户 id。此时 Forge 自己的表已经创建，产品表和旧表保持原样。修正列出的账号后重新启动。
- **Forge 表导入不可逆。** 迁移 `m20261208_000001` 到 `000005` 把数据复制进 `aster_forge_*` 表并删除旧表。回滚只能恢复备份。
- **所有用户需要重新登录一次。** 迁移 `m20261208_000006_end_integer_subject_sessions` 会删除所有已保存的 refresh session，每个网页会话都会失效一次。Yggdrasil 启动器 token 不受影响。
- **Redis 不能淘汰 key。** 使用 Redis cache 时，限流在所有实例间共享，启动时会检查 Redis 的淘汰策略（见上表）。托管 Redis 常默认使用 `volatile-lru` 等会淘汰 key 的策略。
- **面板地址移到 `/app`。** 升级前发出的重置密码和邀请邮件仍指向旧路径，升级后请重新发送。

## 升级后检查 {#after-upgrading}

1. `GET /health` 返回 200，`GET /health/ready` 报告 ready。
2. 登录网页面板（如上所述，需要重新登录一次）并打开管理面板。
3. 用真实启动器登录并进入一次测试服务器，确认皮肤能加载。
4. 检查日志中没有迁移错误，日志输出符合配置。

## 升级失败时 {#if-the-upgrade-fails}

- **加载配置时被拒绝**（`[logging]`、`network_trust`）：错误信息会指出对应设置。修改 `config.toml` 后重新启动；此时还没有执行任何迁移。
- **缓存或 Redis 检查被拒绝**：数据库已经迁移完成。修正配置后重新启动新版本；不恢复备份就不要退回旧版本。
- **迁移出错**：查看日志中的具体错误。public id 检查会在任何不可逆导入之前停止。之后的步骤失败时，先恢复备份再启动旧版本，因为旧版本无法识别迁移后的 schema。
