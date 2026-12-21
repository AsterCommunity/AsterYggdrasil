# 邮件运行时扩展

邮件系统是 AsterYggdrasil 账号和运行时能力的一部分。它提供 SMTP 发送、模板渲染、持久化 outbox、primary-only 投递、Admin 测试邮件和 audit 集成。注册激活、密码重置、联系方式变更、外部认证邮箱验证和登录验证码都应复用这套路径，不要在请求路径里直接打 SMTP。

## 代码结构

主要模块：

| 路径 | 职责 |
| --- | --- |
| `src/config/mail.rs` | 邮件运行时配置读取、默认模板、normalizer。 |
| `src/config/mail_templates/` | 内置 subject 和 HTML 模板。 |
| `src/services/mail/template.rs` | 模板 payload、变量列表、渲染和链接构造。 |
| `src/services/mail/sender.rs` | SMTP sender、测试邮件发送。 |
| `aster_forge_mail`（Forge） | `mail_outbox` 表与实体、outbox store 的 claim、mark sent、retry、failed 查询和更新；产品没有本地 outbox 实体或 repository。 |
| `src/services/mail/outbox.rs` | `MailTemplatePayload::outbox_create` 入队助手、`OutboxMailHandler` 发送、成功/失败 audit。 |
| `src/services/mail/audit.rs` | 邮件审计 details 和写入入口。 |
| `src/runtime/tasks.rs` | Forge 邮件 outbox 组件的 upkeep 注册与 config reload 订阅。 |
| `src/runtime/startup/` | runtime 组装 SMTP sender、mail outbox drain 和 shutdown 依赖。 |

## 运行时配置

邮件配置项的 typed key 定义在 `src/config/mail.rs`（`define_config_group!`），注册进 `CONFIG_REGISTRY`，类别为：

- `mail.config`
- `mail.template`
- `runtime.mail`

新增配置项时，需要同步：

1. 在 `src/config/mail.rs` 增加 key、值类型、默认值和敏感标记。
2. 在同一模块补读取函数或 normalizer。
3. 如果配置会影响 Admin UI，更新前端设置页对应展示。
4. 如果配置 API contract 改变，重新生成 OpenAPI 和前端类型。

SMTP username/password 的现有契约是二者必须同时为空或同时非空。不要在业务层绕过这个判断。

## 模板和 payload

邮件模板 code 由 Forge 的 `aster_forge_mail::MailTemplateCode` 承载，产品侧在 `src/config/mail.rs` 维护 code 与模板文件/配置键的对应。当前共享 code：

```text
register_activation
contact_change_confirmation
password_reset
password_reset_notice
contact_change_notice
external_auth_email_verification
login_email_code
```

新增模板时，需要同步：

1. 先在 AsterForge 的 `MailTemplateCode` 增加枚举值、SeaORM string value 和 `as_str()`。
2. 在 `src/config/mail_templates/` 增加 subject 和 HTML 模板文件。
3. 在 `src/config/mail.rs` 的 `template_subject_key()`、`template_html_key()`、默认模板函数里注册。
4. 在同一模块增加 subject/html runtime config key（注册进 `Mail` 组）。
5. 在 `src/services/mail/template.rs` 增加 payload 类型、变量列表、render 分支和单元测试。
6. 在 `src/api/openapi.rs` 确认 `MailTemplateCode` 和相关 DTO/schema 已注册。
7. 重新生成前端 API 类型，必要时补前端文案。

`mail_outbox.template_code` 的共享 schema 上限是 64 字节。历史库通过
`m20260626_000004_widen_mail_outbox_template_code` 放宽到 64；不要再改旧 foundation migration。

模板渲染必须区分 text 值和 HTML 值。用户输入进入 HTML body 前要走 escaping，不要直接拼。

## Outbox 和投递

AsterYggdrasil 业务流程不要直接在请求路径里发 SMTP。应该在业务事务里调用：

```text
MailTemplatePayload::outbox_create(...)
```

它内部走 Forge 的 `MailOutboxStore::create_in`，把外部副作用移到 background runtime，避免请求阻塞和瞬时 SMTP 故障导致业务状态不可恢复；事务提交后用 `mail_outbox_wakeup()` 通知消费者。

投递语义（Forge 的 outbox store，`aster_forge_mail`）：

- `list_claimable()` 只取 `pending`、到期 `retry`、过期 `processing`。
- `try_claim()` 把记录置为 `processing`。
- SMTP 成功后调用 `mark_sent_with_retry()`，只有标记成功才写 `mail_send` audit。
- 失败未耗尽次数时写 `retry`，按 `retry_delay_secs()` 退避。
- 耗尽次数后写 `failed`，再写 `mail_delivery_failed` audit。

这里最容易出问题的是“双发窗口”：SMTP 已经成功，但数据库 `mark_sent` 失败。现有实现会对 `mark_sent` 做短重试，减少下一轮重新发送的概率。修改这段逻辑时必须补回归测试。

## Runtime 集成

邮件投递跑在 AsterForge 的邮件 outbox 组件(`mail_outbox`)上，不是后台任务。消费任务的角色在
`src/services/mail/outbox_runtime.rs` 里挂载它,`src/services/mail/outbox.rs` 的 `OutboxMailHandler`
发送每一条被认领的记录。Forge 的 outbox store 每次只把一条记录交给一个认领它的实例，所以多个实例可以同时投递。邮件投递是外部
副作用，不要绕过 outbox 直接发送。

## Admin action 和 OpenAPI

管理员测试邮件走 config action：

```text
POST /api/v1/admin/config/mail/action
```

相关代码：

- `src/services/ops/config/actions.rs`
- `src/api/dto/admin.rs`
- `src/api/routes/admin/config.rs`
- `src/api/openapi.rs`

新增 config action 时，必须：

1. 扩展 `ConfigActionType`。
2. 在 service 层实现 action，并决定是否需要 audit。
3. 给 route 写 OpenAPI 注解。
4. 在 `src/api/openapi.rs` 注册 schema。
5. 重新生成 OpenAPI 和前端类型。
6. 更新 Admin UI 调用。

## Audit 契约

邮件 audit action：

- `mail_send`
- `mail_delivery_failed`

相关注册点：

- `crates/aster_yggdrasil_model/src/types/audit.rs`（`AuditAction::MailSend` / `MailDeliveryFailed`）
- `src/services/ops/audit/details.rs`
- `src/services/ops/audit/presentation.rs`
- `src/services/mail/audit.rs`
- `frontend-panel/src/lib/audit.ts`

邮件 details 当前字段：

```text
to_address
template_code
to_name
subject
outbox_id
attempt_count
error
```

新增字段时，后端 presentation 和前端 presentation fallback 都要一起更新。前端不要解析 raw details 字符串。

## 测试和生成

常用命令：

```bash
cargo nextest run --profile ci mail_template
cargo nextest run --profile ci --test test_audit mail_outbox_dispatch_records_delivery_audit_logs
cargo nextest run --profile ci --features openapi --test generate_openapi

cd frontend-panel
bun run generate-api
bun run check
```

改 outbox dispatch 语义时，至少覆盖：

- 成功投递后记录 `mail_send`。
- 最终失败后记录 `mail_delivery_failed`。
- retry 失败不会提前写最终失败审计。
- `mark_sent` 失败时不会写成功审计。
- OpenAPI 生成和前端类型仍然通过。

代码不测就是不负责，尤其是邮件这种会打到外部系统的东西。
