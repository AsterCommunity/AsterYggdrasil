# 服务模块所有权

服务层按**领域平面**组织（对齐 AsterDrive 的 `auth/` / `user/` / `ops/` 结构）：模块名不带 `_service` 后缀，`services/mod.rs` 只声明顶层域。每个域的 `mod.rs` 声明子模块并 re-export 公开面；Handler 只做认证、参数提取、调用 service、返回响应；repository 在 `src/db/repository/`；DTO 在 `src/api/dto/`。

## 领域平面

```text
services/
├── auth/             认证面：local（站点账号）、external（外部登录）、passkey、captcha、
│                     request（协议侧请求读取：bearer token、请求来源）
├── user/             用户域：account（Forge 账号的 Yggdrasil 用户视图）、account_hooks、
│                     admin（含 admin_actor、admin_guard）、ban、invitation、
│                     profile（资料/头像 + Minecraft 档案产品读）
├── ops/              运营面：admin（总览）、audit、config、health、task
├── texture/          材质域：asset、upload、wardrobe、library、preview、builtin、cache
├── yggdrasil/        协议域：session_flow（协议流程）、session_forward、signature
├── mail/             邮件域
└── commit_effects.rs CommitEffects：按提交结果分级的提交后副作用
```

## 服务模块

| 模块 | 域 | 子模块 |
| --- | --- | --- |
| `services/auth/local/` | 站点账号（Forge 账号内核之上）：注册、激活、登录/登出、令牌轮换与验证、会话、邮箱变更、密码重置、密码修改、流控策略、访问复核 | `shared` `sign_in` `signed_in` `session` `tokens` `registration` `activation` `password_change` `password_reset` `email_change` `reverify` `access_review` `flow_policy` |
| `services/auth/external/` | 外部认证 provider、基于 Forge 外部流程的登录(发起、回调、邮件步骤、绑定页)、已绑定身份 | `sign_in` `mail_step` `link_page` `links` `providers` `provider_config` `hooks` `normalize` |
| `services/auth/passkey.rs` | Passkey/WebAuthn 注册与认证 | 单文件 + `passkey/reverify.rs` |
| `services/auth/captcha.rs` | 图形验证码生成与校验 | 单文件 |
| `services/auth/request.rs` | Yggdrasil 侧请求读取：launcher bearer token、请求来源、浏览器请求拒绝 | 单文件 |
| `services/user/account.rs` | Forge 账号 + `account_profiles` 行的用户视图（身份、地址、密码、状态、角色、头像） | 单文件 |
| `services/user/account_hooks/` | 账号内核事件的钩子适配 | 单文件 |
| `services/user/profile/` | 站点用户资料与头像、Minecraft 档案产品读 | `avatar*` `info` `details` `minecraft` `shared` |
| `services/user/admin.rs` | 管理员用户管理（列表/读写走 Forge `AccountFlows` 管理） | 单文件 + `admin/`（`create` `delete` `update`）、`admin_actor.rs`、`admin_guard.rs` |
| `services/user/ban.rs` | 玩家能力封禁：列表/创建/更新/撤销、执行查询 | 单文件 |
| `services/user/invitation.rs` | 邀请创建、撤销、接受 | 单文件 |
| `services/yggdrasil/session_flow/` | Yggdrasil 协议流程：authenticate/refresh/invalidate/signout、join/hasJoined、profile 查询、metadata、材质属性签名、协议错误 | `auth` `login` `session` `token` `profile` `properties` `metadata` `cache` `error` `minecraft_services` |
| `services/yggdrasil/session_forward.rs` | session-forward 服务器管理：内置服务器播种、CRUD、上游检查、审计 details | 单文件 |
| `services/yggdrasil/signature.rs` | Yggdrasil 签名密钥生成与轮换 | 单文件 |
| `services/texture/` | 衣柜材质生命周期：上传、处理、绑定、删除、预览、维护 | `asset`（`image` `deletion` `maintenance` `query`） `upload` `wardrobe` `library`（`catalog` `review` `reports` `tags`） `preview` `builtin` `cache` `shared` `validation` `types` `error` |
| `services/mail/` | 邮件 outbox 派发、模板、发送、邮件审计 | `outbox` `outbox_runtime` `audit` `sender` `template` |
| `services/ops/admin/overview.rs` | 管理员总览聚合与系统健康摘要 | 单文件 |
| `services/ops/audit/` | 审计输入、上下文、查询、CSV 导出与展示 | `context` `details` `export` `filters` `manager` `models` `presentation` `query` `runtime` |
| `services/ops/config/` | 静态配置轨道之上的运行时配置服务层：读写删、config action、公开配置、schema、reload 订阅 | `actions` `public` `runtime` `schema` `system` |
| `services/ops/health/` | readiness 与 diagnostics 健康范围（含 audit 组件报告） | `mod.rs` + `audit.rs` |
| `services/ops/task/` | 后台任务创建、管理端 list/retry/cancel/cleanup、展示 | `admin` `presentation` `texture_preview` `types` |

## State Traits

服务函数接收单个能力 trait，而不是平铺的 bound 列表：

```rust
pub async fn login<S>(state: &impl SharedRuntimeState, ...) -> Result<AuthTokenBundle>
```

能力 trait 通过 `src/runtime/state_traits.rs` 的 supertrait 组合：

- 基础十项（`SharedRuntimeState` 的成员）：`DatabaseRuntimeState`、`AppConfigRuntimeState`、`RuntimeConfigRuntimeState`、`CacheRuntimeState`、`RateLimitRuntimeState`（GCRA 限流器）、`TextureStorageRuntimeState`（texture store）、`MetricsRuntimeState`、`AuditRuntimeState`、`AccountRuntimeState`（Forge 账号内核）、`PermissionRegistryRuntimeState`
- `SharedRuntimeState` = 以上全部
- `MailRuntimeState: SharedRuntimeState` 增加 `mail_sender()`、`mail_outbox_store()`、`mail_outbox_wakeup()`
- `TaskQueueRuntimeState`（独立能力）增加 `task_queue()`
- `ConfigSyncRuntimeState`（独立能力）增加 `config_sync()`
- `YggdrasilSessionForwardRuntimeState: SharedRuntimeState` 增加 forward HTTP client

只有确实只需两个能力的纯查询 helper 保留窄 bound。具体 `AppState` 实现全部能力；测试用 `runtime::test_support::setup_state`。

## Forge 委托

服务**不拥有**的部分（委托给 Forge crate）：

- 账号、会话、密码校验与登录退避 —— `aster_forge_auth` 账号内核（`AccountRuntimeState` 暴露的 `AccountKernel`，`src/runtime/accounts.rs` 启动时连接）
- JWT 签发/验证 —— Forge `aster_forge_auth::tokens`（同一内核）
- Audit 缓冲与排空 —— `aster_forge_audit::AuditWriter`（`AuditRuntimeState`）
- Token/session claims 模型 —— Forge `TokenClaims`
- 邮件 outbox 状态机与投递 —— `aster_forge_mail`（`MailOutboxStore` + `mail_outbox_wakeup`）
- 限流与可信代理 IP 解析 —— `aster_forge_middleware`
- metrics provider 与基础设施记录器 —— `aster_forge_metrics`
- 后台任务 claim/lease/retry 规则 —— `aster_forge_tasks`（`TaskQueue`）
- 出站 HTTP —— `aster_yggdrasil_outbound`（`Profile` + `ClientConfig` 唯一构建点）
