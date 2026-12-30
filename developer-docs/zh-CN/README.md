# AsterYggdrasil 开发者指南

AsterYggdrasil 是自建 Minecraft 皮肤站和 Yggdrasil 认证服务器，不再是通用 Rust + React 模板。当前代码已经包含账号系统、外部认证、passkey、用户资料、Minecraft 玩家身份、衣柜材质、authlib-injector 兼容接口、运行时配置、后台任务、审计和管理后台。

这些文档描述当前实现和扩展约定。新增内容要围绕 Minecraft/Yggdrasil 业务建模，不要把旧模板里的云盘、文件分享、团队协作或通用 starter 叙事带回来。

## 架构

- [架构总览](./architecture/index.md) —— workspace crate、运行时模型、配置三轨、响应信封
- [日志规范](./architecture/logging.md) —— 日志/审计分工、级别语义、字段纪律、禁记清单、脱敏回归
- [服务模块所有权](./architecture/service-ownership.md) —— 子域布局、state trait、Forge 委托
- [配置模型](./architecture/config-model.md) —— 三轨及其归属
- [认证模型](./architecture/auth-model.md) —— 身份链、角色、operator 区域授权、玩家能力封禁
- [缓存与失效](./architecture/caching.md) —— 缓存清单、写路径失效清单、删除网关护栏
- [材质生命周期](./architecture/texture-lifecycle.md) —— 衣柜成员关系、公开库审核轮次、删除规则
- [材质搜索](./architecture/texture-search.md) —— 数据库维护的搜索索引、各后端匹配语义、按相关度分页

## 核心原则

- 先读现有 service、repository、DTO、OpenAPI、前端 service/page pattern，再动手。
- 产品域命名要直接表达 `yggdrasil`、`minecraft_profile`、`texture`、`skin`、`cape`、`wardrobe`、`authlib_injector` 等语义。
- 项目后台和站点自身 API 使用统一 response envelope；Yggdrasil 协议端点必须保持协议原生响应格式。
- 新公开错误原因时扩展 `AsterErrorCode`，不要新增第二套客户端可见 subcode。
- 管理员操作、安全敏感变更、Minecraft 玩家身份/材质变更、Yggdrasil token/session 行为和运行时生命周期事件要接 audit。
- API contract 改动必须同步 OpenAPI schema 和前端生成类型。
- 已发布后的 migration 只追加，不改已经应用过的迁移。
- `frontend-panel/` 已经是产品前端，不要再按模板/demo 的信息架构扩展。

## 当前产品域

后端已经落地这些主要域：

- 本地账号、注册、登录、refresh/logout、会话管理和用户资料。
- Passkey/WebAuthn 登录与凭据管理。
- 外部认证 provider、OAuth/OIDC 登录、账号绑定和邮箱验证流程。
- Minecraft 玩家身份创建、查询、删除和材质绑定。
- Wardrobe 材质库，支持皮肤/披风上传、校验、存储、绑定和删除。
- 公共材质库，支持 wardrobe 材质提交、审核、发布、下架、标签和登录用户举报。
- Yggdrasil/authlib-injector 协议接口，包括 metadata、authenticate、refresh、validate、invalidate、signout、join、hasJoined、profile、textures，以及可选的会话转发（管理员配置的上游与 `forwardedTextures` 代理）。
- 管理后台 API，包括配置、用户、Minecraft 玩家身份、审计、外部认证 provider、后台任务、Yggdrasil 会话转发和系统信息。
- 运行时配置、邮件 outbox、审计、后台任务、metrics、CORS/CSRF、安全头和限流。

前端已经落地这些主要页面：

- `/` 公共接入页和 authlib-injector 连接信息。
- `/app/init` 初始化首个管理员。
- `/app/login`、`/app/register` 账号入口，包含外部认证和 passkey 登录。
- `/app/reset-password`、`/app/invite/:token` 密码重置和邀请注册入口。
- `/app/force-password-change` 强制改密入口。
- `/app/account` 个人空间首页（问候、当前身份、快捷开始、最近的外观）。
- `/app/account/profiles` 玩家身份：创建、改名、删除，以及为每个身份绑定皮肤与披风。
- `/app/account/wardrobe` 当前用户材质衣柜、公共材质库提交状态和审核/下架意见。
- `/app/account/help` 帮助与指南：启动器接入（API Root、拖拽接入、服务端 JVM 参数）与常见问题。
- `/app/account/audit` 当前用户审计记录。
- `/app/account/settings` 账户与安全、会话和 passkey；`/app/settings/security` 兼容旧安全设置入口。
- `/app/admin/*` 管理配置、用户、用户邀请、Minecraft 玩家身份、公共材质库、外部认证、审计、任务和关于页。
- `/tos`、`/privacy` 法务页面。

## 后端扩展路径

离线数据库迁移入口是 `src/cli/commands/database_migration/`，沿用 Drive 的 `Args → execute → Report → render` 与 plan/apply/verify/checkpoint 分层。产品保留 `plan.rs` 的完整表清单和依赖顺序、migration history、CLI 确认与呈现；共享复制内核下沉跟踪 [Forge #104](https://github.com/AsterCommunity/AsterForge/issues/104)。增加数据库表时同时更新 `plan.rs`、`tests/fixtures/database_migration.sql` 和 `tests/database_migration_cli/mod.rs` 中的 `TABLES`；真实 CLI 测试会检查全部表非空并逐列比较迁移结果。

与 Drive 一致，apply 在目标库懒创建 `aster_cli_database_migrations`。此 CLI 私有检查点表不进入产品 entity/migration 集合，普通服务启动和只读预览不会创建它；MySQL 使用 InnoDB，保证数据与检查点进度一起提交。

迁移测试使用 `cargo nextest run --locked --profile database --test test_database_migration_cli`，包含真实 PostgreSQL/MySQL 容器、六个跨库方向及其中断恢复；完整测试目标在 nextest 中串行执行。不同 Cargo feature 构建必须串行执行，或分别设置 `CARGO_TARGET_DIR`；这些 E2E 会启动 `target/debug/aster_yggdrasil`，其他 feature 构建可能在测试期间覆盖该二进制。日常全量回归使用 `cargo nextest run --locked --profile ci --workspace`。运维步骤见[部署总览](https://yggdrasil.docs.astercosm.com/deploy/)。

新增后端能力时按这个形状走：

```text
src/db/repository/             数据库访问
src/services/                  业务行为
src/api/dto/                   request/response DTO
src/api/routes/                HTTP handler 和路由注册
src/api/openapi.rs             OpenAPI path 和 schema
crates/aster_yggdrasil_model/  SeaORM model（实体 + 共享强类型）
crates/aster_yggdrasil_migration/  schema migration
tests/                         集成测试
frontend-panel/src/services/   前端 service wrapper
frontend-panel/src/pages/      需要时增加页面
```

材质文件存储走 `src/texture_storage/`，不要复活旧云盘文件模型。Yggdrasil 业务逻辑集中在 `src/services/yggdrasil/`（协议流程在 `session_flow/`），材质业务逻辑集中在 `src/services/texture/`，handler 只做认证、参数提取、调用 service、返回响应。

## Runtime Startup

启动拆在 `src/runtime/startup/`：

- `common.rs` 准备运行时目录、metrics、数据库句柄、migration、runtime config、cache、audit manager。
- `src/runtime/state.rs` 构建 `AppState` 需要的产品运行时资源。
- `mod.rs` 串行执行 startup phase，并记录 `server_start`。

进程入口在 `src/runtime/entrypoint.rs`，实际装配在 `src/runtime/assembly.rs`：

1. bootstrap 加载静态配置、日志、panic hook 和 startup state。
2. assembly 创建 shutdown token、Actix HTTP service component。
3. `src/components.rs` 构建产品 runtime bundle，并注册后台任务、mail outbox、audit 和 database component。
4. `AsterRuntime::builder().component(http).component(product_components).run().await` 运行服务，等待退出信号并按 component dependency graph 关闭。

当前使用 `[deployment].profile = "single" | "cluster"` 选择部署策略，不维护 primary/follower 启动分支。`cluster` 要求 PostgreSQL/MySQL、Redis cache、Redis config-sync 和 S3/MinIO；Forge runtime 的 lease/claim 负责协调多实例后台任务：定时维护任务组只在持有 `aster_yggdrasil.background_tasks` runtime lease 的实例上运行（其他实例 standby 重试），队列消费者以带 token 栅栏的租约认领单个任务。`tests/test_scheduled_lease_takeover.rs` 用两个应用实例（各自的连接池与缓存、共享一个数据库）钉住这一点：同时运行时只有一个主实例，主实例优雅停止会把 lease 交给 standby，崩溃的持有者在 TTL 过期后被接管。lease 没有 fencing：续租卡住超过 TTL 的主实例会一直运行到续租返回，因此需要保持实例时钟同步，且数据库在 TTL 内可达。配置同步断线重连后会从 writer DB 全量 reconcile。不要重新引入本地启动模式分支。

## 优雅退出

关闭流程由 `aster_forge_runtime::AsterRuntime` 和 Yggdrasil product component graph 协调：

1. Forge 等待 SIGINT/SIGTERM/Ctrl+C，并调用 HTTP service stop hook。
2. Actix 停止后，Forge 按 component dependency graph 运行 shutdown phase。
3. `background_tasks` 先取消并等待后台任务。
4. `mail_outbox` drain 可发送的邮件。
5. `audit_logs` 记录 `server_shutdown`。
6. `audit_manager` flush 全局 audit buffer。
7. `database` 关闭 writer/reader 句柄。

新增长跑 worker 时，必须监听 shutdown token，并保证持久化状态可恢复。新增有生命周期副作用的子系统时，优先在自己的模块暴露 component 构造函数，再由 `src/components.rs` 统一组合，不要把 shutdown 顺序散落到入口。

audit runtime component、`audit_logs` 共享 schema、基础写入、批量写入、通用 cursor 查询、统计和删除 helper 来自 AsterForge。Yggdrasil 只保留 typed `AuditAction`、detail schema、权限、presentation 和业务统计口径。

## 数据库 helper 与事务

数据库代码仍然放在 `src/db/`，但共享机械逻辑应该接 AsterForge，不要在产品仓库继续维护本地重复实现。

- Repository 搜索 helper 使用 `aster_forge_db::search_query`。
- 事务 begin、commit、rollback、tracing 和 rollback guard 行为由 `aster_forge_db::transaction` 提供。
- `src/db/transaction.rs` 只保留产品本地路径，默认把事务边界错误映射成 `AsterError`。
- 传给 `with_transaction` 的 service 回调应该返回 `AsterError` 或子系统错误类型，不要返回 `DbError`。
- `From<aster_forge_db::DbError> for AsterError` 是 Forge 数据库基础设施失败进入产品错误系统的边界。
- 只有协议或子系统需要跨回调保留自己的错误类型时，才使用显式的子系统错误事务入口。

不要因为校验、权限、协议或业务状态失败发生在事务里，就把它们包装成数据库错误。`with_transaction` 会保留回调错误，只把 begin/commit/rollback 失败映射进产品错误类型。

## 后台任务

后台任务跑在 AsterForge 的任务队列(`aster_forge_tasks::TaskQueue`)上：表(`aster_forge_tasks`)、claim、租约和心跳、重试、取消和保留期都归 Forge。Yggdrasil 这一侧在 `src/services/ops/task/`(任务类型、请求路径上的 ensure、管理 API)和 `src/runtime/tasks.rs`(消费者和队列的 upkeep)。

目前只有一种任务 `texture_preview_generate`(`TexturePreview`):在 `fallback` lane 上的 `TaskKind` 加 `TaskHandler`,三次尝试，只有数据库和存储故障会自动重试。预览端点用 `TaskQueue::ensure` 排队，同一个 hash 和渲染变体最多一个活动任务。Forge 自己的任务类型(账号清除，`com.astercosm.forge.auth.account_purge`)跑在 `TaskLaneName::MAINTENANCE` 上，管理 API 把它当作 `account_purge` 任务列出，而不是 undecodable。每个 lane 每个进程最多同时跑 `background_task_max_concurrency` 个任务，整个集群也是这个上限；消费者每 `background_task_dispatch_interval_secs` 秒轮询一次，空闲时退避到 `background_task_dispatch_idle_max_interval_secs`。

定时维护任务在 `src/runtime/tasks.rs` 里注册到 AsterForge 的租约组；它们的运行状态记在 AsterForge 的定时任务目录(`ScheduledTaskDbStore::statuses`),管理概览读的就是它。审计日志、邮件 outbox 和已结束任务的清理是同一组里的 AsterForge upkeep 任务(`com.astercosm.forge.audit.upkeep`、`com.astercosm.forge.mail.upkeep`、`com.astercosm.forge.tasks.upkeep`),保留天数分别是 `audit_log_retention_days`、`mail_outbox_retention_days` 和 `task_retention_days`;账号流程对已结束会话、启动器 token 和过期链接的清理也是同一组里的 upkeep(`com.astercosm.forge.auth.upkeep`);过期的外部登录流程同样由 AsterForge upkeep 清理(`com.astercosm.forge.auth.external.upkeep`)。

Admin API 可以 list、retry、cancel、cleanup；普通用户任务 API 当前没有。新增任务类型时，实现 `TaskKind` 和 `TaskHandler`(payload、output、steps、lane、尝试次数、失败分类),在业务事务里用 `enqueue_in` 排队、提交后调用 `wake()`,把它加进 `BackgroundTaskKind` 和管理端展示，并在 `task_consumers` 里把 handler 注册到它的 lane 上。

关键契约：

- 任务至少执行一次，不保证恰好一次：租约丢失或结果提交前崩溃都会让 handler 再跑一次，所以副作用要幂等，或者放进 `on_finished_in` 和结果一起提交。
- `TaskContext` 要求停下时 handler 就停(`ctx.ensure_active()?`);这次停止意味着什么由 Forge 根据自己的租约守卫决定。
- Task presentation 使用稳定 message code，前端不解析 task payload 或 result blob。

邮件 outbox 投递跑在 AsterForge 的邮件 outbox 组件上，具体扩展规则见 [邮件运行时扩展](./mail-runtime.md)。

Yggdrasil/authlib-injector 协议端点、鉴权、错误形状、Minecraft services 兼容层和测试要求见 [Yggdrasil API 实现说明](./yggdrasil-api.md)。

用户能力封禁的 scope 模型、存储 wrapper、API、错误映射和测试要求见 [用户能力封禁实现说明](./user-bans.md)。

## Audit Service

Audit 代码在 `src/services/ops/audit/`，稳定枚举在 `crates/aster_yggdrasil_model/src/types/audit.rs`。

这些场景要写 audit：

- server start 和 shutdown
- setup、register、login、logout、refresh token、session revoke
- passkey register、rename、delete、login
- admin config 变更和 config action
- admin user 变更和 session revoke
- admin external auth provider 创建、更新、删除、测试
- external auth 登录、绑定、解绑
- admin task retry 和 cleanup
- admin user capability ban 创建、更新和撤销
- mail send 和 mail delivery failure
- Minecraft 玩家身份创建和删除
- Minecraft texture 上传、绑定和删除
- 公共材质库提交、撤回、审核通过、打回、下架和举报处理
- Yggdrasil authenticate、refresh、invalidate、signout、join server

Audit entry 应包含结构化 details 和 presentation metadata。前端优先展示 `presentation`，raw `details` 只作为 fallback/debug 信息。

邮件 audit 的 details、presentation 和测试要求见 [邮件运行时扩展](./mail-runtime.md)。

## API 与错误

项目 API 响应使用 `src/api/response.rs` 里的统一 envelope：

```json
{ "code": "success", "msg": "", "data": {} }
```

客户端可见失败暴露稳定的 `AsterErrorCode`。错误码覆盖 auth、validation、external auth、mail、config、audit log、task、Minecraft 玩家身份、Minecraft texture、wardrobe、公共材质库与举报、passkey、用户、邀请、会话转发、avatar 和 frontend config。DTO 校验规则通过 `ValidationError.code` 携带同一套码（多字段混合校验失败回退 `bad_request`）；新的失败路径返回具体码，不再回落到通用码。

Yggdrasil/authlib-injector 协议端点是例外：它们按协议返回状态码、字段和错误体，不包项目 envelope。协议错误映射留在 `crates/aster_yggdrasil_protocol/src/error.rs`，由 `src/api/routes/yggdrasil.rs` 周边的路由层落成响应，不要污染全局错误系统。

API contract 改动流程：

1. 更新 DTO 和路由注解。
2. 在 `src/api/openapi.rs` 注册 path 和 schema。
3. 生成 OpenAPI。
4. 重新生成前端 API 类型。
5. 更新前端 service/page。

命令：

```bash
cargo nextest run --profile ci --features openapi --test generate_openapi
cd frontend-panel
bun run generate-api
```

## 前端扩展路径

前端在 `frontend-panel/`，当前不是营销站，也不是模板 demo。

约定：

- `src/services/` 放 API wrapper。
- `src/services/api.generated.ts` 是生成类型，`src/types/api.ts` 做统一 re-export 和别名。
- `src/lib/audit.ts` 放稳定 audit 展示格式化，`src/lib/tasks.ts` 放任务展示。
- `src/pages/account/` 放登录后账号页面。
- `src/pages/admin/` 放管理员页面。
- `src/components/yggdrasil/` 放 launcher、Minecraft preview、复制字段等 Yggdrasil/Minecraft 组件。
- `src/components/account/` 放账号域页面组合件。
- `src/components/admin/`、`src/components/common/`、`src/components/layout/` 放后台和通用 UI 组合件。

Admin screen 应该保持信息密度适中、可扫描、可重复操作。Profile/wardrobe 页面要围绕真实 Minecraft 工作流，不要回到模板式 feature card 或云盘式文件管理。

## 测试

常用命令（测试需要先安装 [cargo-nextest](https://nexte.st/)，见 [CONTRIBUTING.md](https://github.com/AsterCommunity/AsterYggdrasil/blob/master/CONTRIBUTING.md)）：

```bash
cargo fmt
cargo check
cargo nextest run --profile ci
cargo nextest run --profile ci --features openapi --test generate_openapi

cd frontend-panel
bun run check
bun run test
bun run build
```

常用目标测试：

```bash
cargo nextest run --profile ci --test test_yggdrasil
cargo nextest run --profile ci --test test_admin_tasks
cargo nextest run --profile ci --test test_audit
cargo nextest run --profile ci --test test_auth
cargo nextest run --profile ci --test test_external_sign_in
cargo nextest run --profile ci --test test_database_backends
cargo nextest run --profile ci mail_template
cargo nextest run --profile ci services::texture::
cargo nextest run --profile ci task::presentation
```

改 migration、repository 或 SQL 时至少跑 SQLite 相关测试；涉及跨库语义时，对两个容器各跑一遍同一目标：

```bash
ASTER_TEST_DATABASE_BACKEND=postgres cargo nextest run --profile database --test test_database_backends
ASTER_TEST_DATABASE_BACKEND=mysql cargo nextest run --profile database --test test_database_backends
```

改前端 service 或关键页面流程时跑 `bun run test`，涉及页面交互再跑对应 Playwright。

`.config/nextest.toml` 定义了上面命令使用的 profile。`ci` 是 OpenAPI 与 coverage job 使用的 profile：只输出失败与慢测试、不重试、不 fail-fast。`database` 是集成 job 使用的 profile：固定 4 个测试线程，并为 testcontainers 启动保留慢测试超时窗口——单个测试跑满 4 个 120 s 周期仍未结束时会被终止并记为 `TIMEOUT`。

渲染基准基线、参考环境和可比性规则见 [渲染基准基线](./render-benchmarks.md)。

## 产品边界检查清单

往 AsterYggdrasil 加模块前先问：

- 这个能力是不是 Minecraft 皮肤站、Yggdrasil 认证、账号安全、运行时运维或管理后台需要的？
- 命名是否直接表达产品域，而不是旧模板/云盘/团队协作概念？
- 协议端点是否保持 authlib-injector/Yggdrasil 兼容格式？
- 项目 API 是否继续使用 envelope 和稳定 `AsterErrorCode`？
- 安全敏感数据是否避免明文落库、日志、审计和错误消息？
- 测试是否覆盖对应 service/repository/API 风险？
- 前端拿到的是稳定 presentation 或 DTO，而不是被迫解析后端内部结构？

如果答案是否定的，先停下确认需求，别把无关能力塞进这个产品。代码不测就是不负责，文档不对齐也一样。
