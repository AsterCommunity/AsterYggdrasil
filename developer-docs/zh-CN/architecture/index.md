# 架构总览

AsterYggdrasil 构建在 [AsterForge](https://github.com/AsterCommunity/AsterForge) 运行时之上，采用 AsterDrive 的产品布局：薄应用壳承载 API 和业务服务，产品 crate 承载模型、迁移和渲染。

## Workspace Crates

| Crate | 职责 | 依赖 |
| --- | --- | --- |
| `aster_yggdrasil` | 应用壳：API 路由、服务、运行时装配、静态配置加载、管理中间件 | 全部产品 crate 和全部 Forge crate |
| `aster_yggdrasil_protocol` | 与项目无关的 Yggdrasil/authlib-injector 协议 wire 模型和错误状态机（档案、属性、请求/响应体、metadata、Minecraft services 兼容载荷、base64 `textures` 值编码） | `serde`、`serde_json`、`base64`、`http`、`validator`；可选 `utoipa` |
| `aster_yggdrasil_outbound` | 出站 HTTP 策略：用途 profile、超时、遥测 observer——出站 client 的唯一构建点 | `aster_forge_http`、`reqwest`、`tracing` |
| `aster_yggdrasil_model` | SeaORM 实体与领域类型（`UserRole`、`OperatorScope`、`UserBanScope`、任务 payload）。实体所属的 Forge trait 实现（`TaskRecord`、`ClaimableTaskRecord`）也在这里 | Forge crate、SeaORM。绝不依赖应用 crate |
| `aster_yggdrasil_migration` | 只追加的数据库迁移和独立迁移二进制 | Forge DB migration helper |
| `aster_yggdrasil_render` | Minecraft 皮肤/披风预览渲染（2D 和 3D 引擎） | 仅 `image` |

依赖方向单向：产品 crate 不依赖应用壳。服务代码通过 `aster_yggdrasil_model::` 全限定路径引用实体——没有 re-export 薄层。

## 运行时模型

进程运行在 `aster_forge_runtime::AsterRuntime::builder()` 上。组件显式声明依赖和关停顺序（`src/runtime/assembly.rs`）：

```
background_tasks -> mail_outbox -> audit_manager -> audit_logs -> database
```

- `src/runtime/assembly.rs` 装配组件图并运行。
- `src/runtime/shutdown.rs` 是关停收尾：`run()` 返回后 metrics provider 排空；Forge#74 的 audit-recovery 钩子上游落地后挂在这里。
- `src/runtime/bootstrap.rs` 安装 panic hook、初始化 JWT crypto provider、加载静态配置、准备运行时状态。
- `src/runtime/tasks.rs` 注册后台任务消费者和定时运行时任务。
- `src/runtime/test_support.rs` 提供共享测试 fixture（测试里不要手拼 `AppStateParts`）。

## 配置：三轨模型

AsterYggdrasil 与 AsterDrive 使用同一套三轨配置模型，Forge 拥有共享部分：

| 轨道 | 归属 | 位置 |
| --- | --- | --- |
| 静态 TOML 快照 | 产品（`src/config/`，OnceLock + loader） | `config.toml`，schema 在 `src/config/schema.rs` |
| 可热更运行时配置 | `aster_forge_config::SyncRuntimeConfig`，由 `RuntimeConfig` 包装 | `system_config` DB 表 |
| system-config 定义注册表 | 产品定义（`src/config/definitions/`），由 Forge 校验归一化 | `ensure_defaults` 播种 |

Forge 直接拥有共享段的 schema 类型（`aster_forge_cache::CacheConfig`、`aster_forge_config::ConfigSyncConfig`、`aster_forge_logging::LoggingConfig`、`aster_forge_metrics::ObservabilityConfig`、`aster_forge_db::DatabaseConfigInput`）；产品段（`deployment`、`server`、`worker`、`auth`、`network_trust`、`rate_limit`、`frontend`、`secrets`、`texture_storage`）是产品 schema——这是刻意边界。完整段归属表见 [配置模型](config-model.md)。

`RuntimeConfig` = 存储设置缓存（`SyncRuntimeConfig`）+ 从缓存派生的策略值（`DerivedConfig`，自动跟随缓存变化）。Forge 的认证栈（`JwtVerifier`、`PasswordHashRuntime`、`LoginBackoff`）由 `src/runtime/accounts.rs` 在启动时构建。token TTL 是普通 runtime 设置，对下一个签发的 token 生效；JWT 密钥是启动期静态配置。

## 数据库句柄与事务

运行时状态通过 Forge 的 `DbHandles` 暴露两个句柄:

- `writer_db()` 是写句柄。事务、写入以及所有决定写入的读取都在这里执行。
- `reader_db()` 是写事务之外的读取入口,用于列表、详情和响应投影。PostgreSQL、MySQL 与内存 SQLite 下它就是写连接池本身;文件 SQLite 下是同一文件上独立的 `query_only` WAL 连接池。**不存在副本**:读开始前已提交的写入一定可见。不要用复制延迟来论证句柄选择。

需要防范的是「检查与使用之间的时间差」(TOCTOU),而不是延迟:

- 写入的前置条件(存在性、归属、状态、唯一性、冷却、待定值)在该写入的事务**内部**、对行加锁(`lock_by_id`)后读取并复查。事务外的读取只是廉价的提前拒绝。repo 通过 Forge 的 `aster_forge_db::lock::LockingSelect`(`one_for_update`、`all_for_update`)加锁:PostgreSQL/MySQL 生成 `SELECT ... FOR UPDATE`,SQLite 保持普通读取,由单连接写池串行化写事务。不要在调用点 `match` 后端。
- 多步变更在**同一个**事务中提交。参与更大操作的代码提供 `*_on(txn, effects, ..)` 形式,而不是自己开事务(档案删除与账号删除就是这样组合材质删除网关的)。
- 数据库之外的副作用经由 Forge 的 `aster_forge_db::transaction::with_effects(state.writer_db(), CommitEffects::new(state), ..)`。事务边界和 `TransactionOutcome` 由 Forge 负责;副作用本身由 Yggdrasil 的 `services::commit_effects::CommitEffects` 负责:事务中登记的缓存失效在提交**确认成功或结果未知**后执行,物理 blob 清理只在确认提交后执行,已确认回滚两者都不执行。结果未知(`DatabaseCommitOutcomeUnknown`)绝不能跳过失效。测试用 Forge 的 `transaction::test_support::fail_commit`(`test-support` feature,支持 SQLite 与 PostgreSQL)注入结果未知。
- 一个响应由多条必须彼此一致的查询拼成时(选择与投影,例如公开材质库目录),在 `aster_forge_db::transaction::with_read_snapshot(state.reader_db(), ..)` 内读取。
- 唯一冲突通过分类后的数据库错误类型识别,不解析错误消息;具体是哪个约束冲突,在事务结束后通过重新查询判断(PostgreSQL 会拒绝已中止事务里的语句)。

## 响应信封

序列化通过 transparent adapter（`src/api/response.rs`）委托给 Forge 的校验信封：`AsterErrorCode` 实现 `aster_forge_api::response::ApiResponseCode`，包装器把产品 code 注入 `ForgeApiResponse<T, AsterErrorCode>`。构造器在编译期拒绝状态错配（成功码不能带 error 元数据、失败码不能带 data）。

wire 形状：

```json
{ "code": "success", "msg": "", "data": { ... } }
{ "code": "auth.credentials_failed", "msg": "...", "error": { "retryable": false } }
```

失败不携带 retryability 元数据时省略 `error`；信封迁到 Forge 时移除了 error 内层冗余的 `code` 字段。顶层 `code` 是前端 `errors.json` 映射消费的稳定公开契约。`src/api/response.rs` 的 wire-byte 契约测试锁定这些形状。

## 认证模型

身份链、角色、operator 区域授权和玩家能力封禁见 [auth-model.md](auth-model.md)。

## 材质生命周期

材质生命周期(衣柜成员行、公开库审核轮次、profile 绑定)与转移规则见 [texture-lifecycle.md](texture-lifecycle.md)。

## 材质搜索

数据库维护的搜索索引、各后端匹配语义与按相关度分页见 [texture-search.md](texture-search.md)。

## 缓存与失效

进程内缓存的清单、键、TTL 与写路径失效清单见 [caching.md](caching.md)。

## 相关文档

- [服务模块所有权](service-ownership.md)
- [配置模型](config-model.md)
- [认证模型](auth-model.md)
- [缓存与失效](caching.md)
- [材质生命周期](texture-lifecycle.md)
- [材质搜索](texture-search.md)
