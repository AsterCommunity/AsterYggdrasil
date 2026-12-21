# AsterYggdrasil

AsterYggdrasil 是自建 Minecraft 皮肤站 + Yggdrasil 认证服务器项目。

产品域已落地并有发版：Yggdrasil/authlib-injector 协议端点、玩家档案（创建/受控改名/删除）、材质系统（上传、衣柜、公共库、FTS 搜索）、管理后台与站点前端都在 `src/services/`、`src/api/routes/` 和 `frontend-panel/` 里按领域组织；当前发布版本以 `CHANGELOG.md` 为准（beta.3，2026-12-19）。新增能力继续复用 Forge runtime 与既有认证、配置、任务、邮件基础设施，不要另起一套；动协议或前端前先读对应领域的现有实现。

## 工作前必须先看

- 先读现有代码模式，再动手。看不清模式就停下问 1547，别凭感觉硬写。
- Yggdrasil/API 行为以 `tmp/authlib-injector/wiki` 为参考入口（mdBook 规范目录）。该目录不随 git 分发（已 gitignore）；涉及协议细节时必须补齐依据，不要臆造字段或响应——规范入口里找不到出处的字段名要先停下确认。
- `frontend-panel/` 是 beta.2 重写后的产品前端：管理后台、账号中心、公共材质库都在其中。改动遵循现有信息架构与设计语言，照相邻页面组织，不要回退成通用模板风。
- 修改时区分“基础设施能力”和“产品域能力”：基础设施归 Forge 与 `src/runtime`、`src/config`，产品域归 `src/services` 与 `crates/`；不要把云盘、文件管理、团队分享之类旧模板概念带回来。

## 项目结构

```text
src/                         Rust 后端
src/api/                     路由、DTO、OpenAPI 注册、中间件、响应封装
src/cli/                     运维 CLI：app/dispatch + commands/（build-info、hash-password、
                             database-migration 的 plan/checkpoint/execute）；feature operations-cli
src/components.rs            runtime 组件身份常量（shutdown 依赖图与健康报告的跨模块契约）
src/config/                  静态配置 schema（TOML）、运行时配置、配置定义注册表；纯定义层，不调用 services
src/db/                      数据库连接、重试、事务、repository；不依赖 runtime；启动迁移入口 prepare_database 在 db/runtime.rs
src/errors.rs                统一错误类型（AsterError）、稳定错误码映射；转换层在 src/errors/（convert）
src/runtime/                 AppState、启动装配（startup/）、runtime 组件图组装、关闭、后台任务循环、进程角色（role）
src/services/                领域平面：auth/（local、external、passkey、captcha、request——access token 提取）、
                             user/（account、account_hooks、admin（含 admin_actor、admin_guard）、ban、invitation、
                             profile 含 Minecraft 档案产品读）、ops/（admin、audit、config、health、task）、
                             texture/、yggdrasil/（session_flow、session_forward、signature）、mail/、
                             commit_effects.rs（CommitEffects：按提交结果分级的提交后副作用）
src/texture_storage/         TextureStore 的具体 local/S3 实现与后端选择；契约（trait、错误、配置类型）在 aster_yggdrasil_texture_storage crate
src/utils/                   出站 UA 常量、Yggdrasil 默认路径包装
crates/                      产品 crate（都不依赖应用壳）：
                             model（SeaORM entities + 共享强类型，原 src/entities、src/types）
                             migration（SeaORM migrations；Migrator 与跨进程锁协调在 coordination.rs）
                             protocol（Yggdrasil/authlib-injector 纯 wire 模型与错误状态机，无 DB/HTTP 依赖）
                             render（纯 CPU 皮肤渲染器）
                             outbound（出站 HTTP 策略）
                             texture_storage（材质对象存储契约：TextureStore trait、TextureStoreError、object_storage 配置类型；对齐 AsterDrive 的 aster_drive_storage 模式）
frontend-panel/              React 19 + Vite 产品前端（beta.2 重写）：管理后台、账号中心、公共材质库
scripts/                     CI 守卫脚本（check-layering.py、check-file-length.py、check-texture-deletion-gateway.py、
                             check-crates-alone.py），全部带 self-test；豁免/BASELINE 表只允许收缩
developer-docs/              开发说明
docs/                        用户/部署文档站
tests/                       集成测试和 OpenAPI 导出测试
tmp/authlib-injector/wiki/   authlib-injector/Yggdrasil 参考资料入口（gitignore，不随 git 分发）
```

分层方向（`scripts/check-layering.py` 在 CI 强制，BASELINE 当前为空；`#[cfg(test)]` 读 runtime 测试支持的文件登记在脚本的 TEST_RUNTIME_ALLOW，豁免只覆盖测试模块，生产违例照炸）：`api → services → db/repository → model crate`；`db` 不得 import `runtime`，`config` 不得 import `services`，`services` 只允许 import `api::error_code`，`api` handler 不得直查 `db/repository`（薄查询走对应 service）。服务层自有响应类型跟随现有模式（如 `AdminOverviewResp`），api 层只做认证、参数提取、调用 service、组装响应。

文件长度硬线 1000 行由 `scripts/check-file-length.py` 在 CI 强制；唯一豁免是冻结的 foundation_schema 迁移。材质删除网关（哪些文件可以直删 storage blob）由 `scripts/check-texture-deletion-gateway.py` 强制。守卫的豁免条目修完必须删，stale 条目会让守卫反向失败。

## 技术栈

- 后端: Rust 2024, actix-web 4, SeaORM 2.0, tokio, jsonwebtoken, argon2
- 数据库: SQLite 默认，兼容 MySQL/PostgreSQL
- 缓存: memory/noop/Redis 后端
- 前端: React 19, Vite, TypeScript, Tailwind CSS 4, shadcn/ui, Biome, Vitest, Playwright
- OpenAPI: `utoipa` + `aster_forge_api_docs_macros`
- 嵌入: `rust-embed` 将 `frontend-panel/dist/` 编译进二进制

## 开发命令

```bash
# 后端
cargo run
cargo check
cargo nextest run --profile ci
cargo nextest run --profile ci --lib <test_filter>
cargo nextest run --profile ci --test <test_name> <test_filter>
cargo nextest run --profile ci --features openapi --test generate_openapi
cargo nextest run --profile ci --features metrics

# 指定集成测试数据库后端
ASTER_TEST_DATABASE_BACKEND=sqlite cargo nextest run --profile ci --test test_database_backends
ASTER_TEST_DATABASE_BACKEND=postgres cargo nextest run --profile database --test test_database_backends
ASTER_TEST_DATABASE_BACKEND=mysql cargo nextest run --profile database --test test_database_backends

# 前端
cd frontend-panel
bun install
bun run dev
bun run build
bun run check
bun run test
bun run test:e2e
```

跑单元测试时优先缩小范围，避免没必要地编译全包。批量修复后再跑 `cargo check` 和相关测试。

改 CLI 子命令或 feature 门控时，default 与 server-only（`--no-default-features --features server`）两个形态都要能编译——CI 的 cli-feature-matrix 用同一口径。

## 当前已有能力

- Yggdrasil/authlib-injector 协议服务: metadata、authenticate、refresh、validate、invalidate、signout、join/hasJoined（`services/yggdrasil/session_flow/`），材质转发网关（`session_forward`），材质签名与公钥轮换（`signature`），协议错误走独立映射层
- 玩家档案: 创建、受控改名（保持 UUID 与材质绑定、token 暂时失效让启动器 refresh）、删除，名称唯一性与友好冲突错误
- 材质系统: 上传（哈希、MIME/尺寸校验）、衣柜、公共库（标签、审核、FTS 搜索）、公开读取与缓存头、渲染与预览
- 前端: 登录/注册/账号中心/邀请/法律页、管理后台（用户、档案、材质、审计、配置）、公共材质库与连接页
- 本地认证: Forge 账号内核上的 setup/register/login/refresh/logout/me/sessions、passkey、邀请、邮件激活与改邮箱
- 外部认证: provider 配置（OIDC/OAuth2/GitHub/Google/Microsoft/QQ）、登录流程、sealed client secret
- 管理 API: runtime config、audit logs、external auth providers、background tasks、用户与封禁
- 邮件: SMTP runtime 配置、模板变量、持久 outbox、测试邮件、邮件审计
- 审计: buffered async audit、展示层元数据、管理端查询、CSV 导出
- 后台任务: AsterForge 任务队列上的任务类型（`TaskKind` + `TaskHandler`）、ensure、管理端 list/retry/cancel/cleanup、presentation
- 运维 CLI: build-info、hash-password、database-migration（plan/checkpoint/execute），feature `operations-cli`
- 运行时: Forge runtime 组件装配、优雅关闭、健康检查、metrics、CORS、CSRF、安全头、限流

新增能力继续复用这些设施，而不是另起一套认证、配置、任务或邮件系统。

## 产品域边界

- 协议端点以 `tmp/authlib-injector/wiki` 为规范入口；新增协议能力先对齐规范再实现，不要臆造字段或响应。
- 领域命名面向 Minecraft：`yggdrasil`、`minecraft_profile`、`texture`、`skin`、`cape`；不要用“文件存储/分享/团队/回收站/缩略图”这类旧云盘领域名表达业务，材质文件从 Minecraft 材质域建模。
- 未决的产品语义（如名称历史、软删除后的旧名释放）先在 issue 里定再动手，不顺手加表。

## 材质与集成模块归属

- `services/texture/` 按 `asset`、`upload`、`wardrobe`、`library`、`preview`、`builtin`、`cache` 组织完整 use case；内置默认皮肤位于 `builtin/assets/`。不保留旧目录路径的转发模块。
- 提交后副作用（缓存失效、storage 物理删除）统一走 `services/commit_effects.rs` 的 `CommitEffects`：缓存失效在 committed/unknown 都执行，物理删除只在确认提交后执行，unknown 交给维护扫描；新领域不要自创提交后钩子。
- 外部认证 provider driver/registry 直接使用 Forge；产品持久化配置和枚举转换在 `services/auth/external/providers.rs` 完成，错误由 `AsterError::from` 映射。
- Prometheus HTTP 路由归 `api/routes/health.rs`，健康指标记录归 `services/ops/health/`；recorder 的创建和关闭仍归 `runtime/metrics.rs`。

## 玩家档案生命周期

- Minecraft profile name 当前支持受控改名。用户和管理员 rename API 必须保持 UUID、材质绑定和审计链路不变，并临时失效已绑定该 profile 的 Yggdrasil token，让启动器通过 refresh 获取新名称。
- 删除 profile 时必须同时处理材质记录、存储对象、启动器 token 失效和审计。
- profile name 唯一性以当前存活 profile 为准。当前没有名称历史表；后续如果引入软删除、保留删除记录或名称历史，必须先明确旧名称是否释放，不能顺手加表。

## API 约定

### 项目 API

站点与项目自身的管理 API 使用统一响应体：

```json
{ "code": "success", "msg": "", "data": { } }
```

失败使用稳定字符串错误码，定义在 `src/api/error_code.rs` 的 `AsterErrorCode`。内部错误类型是 `src/errors.rs` 的 `AsterError`，通过 `ResponseError` 统一转 HTTP 响应和日志。

新增项目后台/管理 API 应继续使用这套 envelope 和 `AsterErrorCode`。

### Yggdrasil 协议 API

Yggdrasil/authlib-injector 兼容端点必须优先满足协议响应格式，不能为了项目内部 envelope 破坏客户端兼容性。也就是说：

- 协议端点按 Yggdrasil/authlib-injector 规范返回字段、状态码和错误体。
- 管理端和站点自身 API 才使用 Aster envelope。
- 如果协议错误格式与 `AsterError` 不一致，单独建协议错误映射层，不要污染全局错误系统。
- 所有协议字段必须有测试覆盖，尤其是 UUID 格式、accessToken/clientToken 行为、selectedProfile、textures property、签名和时间戳。

## 约束优先级：能编译器挡就编译器挡，不能再用 clippy

规则能机械检查的，就放到能表达它的**最强一层**，不要只停留在文档或 review：

1. **编译器**：类型和所有权（让错误状态无法表示：newtype、私有构造、typestate、`#[must_use]`、sealed trait、穷尽 match）、`cfg` + `compile_error!`、`build.rs` 检查 feature 和 profile。例：Forge 的 `aster_forge_db` 在 release profile 下开启 `test-support` 时拒绝编译。
2. **clippy**：编译器表达不了的，用共享的 `disallowed-methods` 契约（由 aster-automation 管理）和 workspace 级 `deny` lint；例外只能写 `#[expect(..., reason = "...")]`。
3. **CI 守卫**：需要整个仓库或依赖图才能判断的，交给 aster-automation 仓库契约（workflow 与 Gate 漂移、按错误消息分类守卫、test-only feature 守卫）和仓库脚本（`scripts/check-layering.py`、`check-file-length.py`、`check-texture-deletion-gateway.py`、`check-crates-alone.py`，均带 self-test 进 CI）。
4. **文档和 review**：只用于任何工具都查不了的规则，并且要写明"这条只靠文档"。

review 第二次发现同一类 bug 时，在同一个改动里把机械检查加到能拦住它的最高一层（或开 issue 跟踪），不要只修这一处。

## 后端代码约定

- 路由模块放在 `src/api/routes/`，每个模块暴露 `configure(cfg: &mut web::ServiceConfig)` 或 `routes()`，按现有注册方式接入 `src/api/routes/mod.rs`。
- DTO 放在 `src/api/dto/`，领域共享类型放在 `crates/aster_yggdrasil_model/src/types/`，不要在 handler 里散落匿名 JSON 拼装。
- 业务逻辑放 `src/services/`，数据库访问放 `src/db/repository/`，handler 只做认证、参数提取、调用 service、返回响应。
- 新表必须有 SeaORM entity 和 migration，测试覆盖 SQLite；涉及数据库差异时同时考虑 MySQL/PostgreSQL。
- 启动迁移统一走 migration crate 的 `Migrator::run(connection, clock, keys)`（产品封装在 `src/db/runtime.rs` 的 `prepare_database`：开 writer、跨进程锁内跑迁移、拒收纹理搜索索引缺失的 schema、再挂 reader；refused data 的待修行打 stderr，不进日志）。`clock` 是进程唯一时钟，`keys` 供迁移第二步密封暂存密钥，密封失败拒绝启动。锁命名空间保留 `aster_yggdrasil:database_migrations`（migration crate `coordination.rs`）。CLI 的 `database-migration` 命令族走同一个 `Migrator::run` 并自带 SQLite 外键检查/原状态恢复；绕过锁直接跑 SeaORM 历史迁移的入口只用于历史 schema 和测试，不用于启动升级。
- 运行时配置项由各自领域模块（`src/config/<domain>.rs`）用 `aster_forge_config::define_config_group!` 声明键和默认值，`src/config/definitions/mod.rs` 只列出 group 组成 `CONFIG_REGISTRY`。启动时 `RuntimeConfig::load_at_startup` 读取并校验存储值。默认值用 const 构造，不要在业务代码里写散落默认值。
- 运行时共享状态走现有 `AppState`/runtime 初始化路径，不要引入全局可变单例。
- 需要后台异步处理的用户可见任务，在 `services::ops::task` 里实现 AsterForge 的 `TaskKind` + `TaskHandler`,在业务事务里用 `TaskQueue::enqueue_in` 排队、提交后 `wake()`,不要另起任务表或调度器。
- fire-and-forget 操作用 `if let Err(error) = ... { tracing::warn!(...) }`，不要静默 `let _ =`。清理失败的错误不盖原始结果；降级必须可观测（warn 进日志，语义性降级进审计）。
- 数据库事务失败不用手写多余 `rollback()`；SeaORM transaction drop 会自动回滚。

## 类型和数据库约定

- 枚举字段优先使用 `DeriveActiveEnum` 或明确的强类型 wrapper，禁止魔法字符串在 service/repo 间传来传去。
- 数据库列不要为了省事直接上 JSON。除非确实需要数据库侧 JSON 查询、索引或约束，否则结构化内容用 `TEXT` 存储，并在代码层用强类型 DTO + serde 校验。
- 禁止跨层裸写 `as i32` / `as usize` / `as i64` 做静默截断；使用 `aster_forge_utils::numbers` 的 checked conversion helper。
- 多数据库 SQL 要保守：
  - 不用 SQLite-only 标量 `MAX(a, b)`，改用 `CASE WHEN ...`
  - 多表 join 下 `COUNT`/`GROUP BY` 必须显式限定列来源
  - 原子计数优先封装在 repo 函数里
- UUID、token、hash、key id 等安全敏感字段要用专门类型或清晰命名，避免 `String` 到处裸传导致用错。

## 安全约定

- access token、refresh token、client token、会话 secret、签名私钥只能存哈希或加密后的必要形式；日志、审计、错误消息不得泄露明文。
- Yggdrasil 材质签名涉及私钥管理。私钥加载、轮换、导出公钥、签名算法必须有明确配置和测试。
- 登录、注册、认证协议端点必须接入现有限流/安全头/CORS/CSRF 策略；协议兼容需要豁免时必须写清楚理由并加测试。
- 用户名、玩家名、邮箱、URL、MIME、图片尺寸、文件大小都要在 DTO/service 边界校验。
- 公开材质读取接口要设置合理 Cache-Control，但不能让私有或未发布资源被缓存泄露。

## 前端约定

`frontend-panel/` 是 beta.2 重写后的产品前端。技术栈约定：

- Vite + React + TypeScript
- Biome lint/format
- Vitest/jsdom
- Playwright e2e
- shadcn/ui 基础组件
- 生成的 OpenAPI 类型和 service 层思路

页面围绕皮肤站和认证服务器的真实工作流组织，已有信息架构保持稳定：

- 新页面跟随相邻领域的现有结构（管理后台、账号中心、公共材质库），不要另起信息架构。
- 不要做营销落地页当首屏；这是一个工具/管理系统，首屏应该是可用工作台或认证入口。
- 管理界面要信息密度适中、可扫描、可重复操作，不要堆装饰性卡片。
- 图标优先用项目已有 icon 封装或组件库，不要手写 SVG。
- TypeScript 保持 `erasableSyntaxOnly` 思路：不要用 TS enum，用 `as const` 对象；类型导入使用 `import type`。

## 测试要求

- 新增后端行为至少补对应单元测试或集成测试。协议兼容、鉴权、安全、数据库迁移必须有测试。
- 新增 Yggdrasil 端点时，测试要覆盖成功响应、错误响应、token 生命周期、profile/texture 字段、兼容性边界。
- 修改迁移、repo 或 SQL 时，至少跑 SQLite 相关测试；跨数据库逻辑要考虑 `ASTER_TEST_DATABASE_BACKEND=postgres|mysql`。
- 改动升级路径（migration、合成采纳 fixture、密封/恢复）时，保持合成 legacy fixture 在三后端矩阵每次跑通。历史种子库网（真实旧库 dump、守卫脚本与七个 `#[ignore]` seeded 测试）已于 2026-12-21 移除：beta.3 已带着验证过的迁移发布，进 tag 的 DDL 是冻结物，一次性验证已完成；升级保真断言由合成 fixture 接管并进 CI。
- 修改前端服务层或关键 UI 流程时，跑 `bun run test`；涉及页面流程时补/跑 Playwright。
- code review comments 进来时，先分辨真问题还是误报；真实问题分批修，修完每批都编译/测试。别被机器人牵着鼻子走。

## 文档和命名

- 文档可以更新，但不要主动写长篇使用说明，除非任务明确要求。
- README/docs 里仍有模板描述时，修改相关功能时顺手纠正直接相关部分，不做无关大清洗。
- 命名要面向领域：`yggdrasil`, `minecraft_profile`, `texture`, `skin`, `cape`, `authlib_injector`。不要使用旧云盘词汇伪装新业务。
- 保留 MIT 许可证约束。可参考 Cloudreve 等项目的领域概念，但不得复制 GPL 代码。

## 参考资料

- authlib-injector wiki: `tmp/authlib-injector/wiki`
- authlib-injector 拖拽添加示例: `tmp/authlib-injector/wiki/src/yggdrasil-server-dnd-example.html`
- 开发文档: `developer-docs/README.md`
- 用户文档: `docs/src/content/docs/index.mdx`
- 配置示例: `config.example.toml`
