# 日志规范

本文定义 AsterYggdrasil 的日志纪律：什么进日志、什么绝不进日志、级别怎么选、日志和审计的分工。新代码按这里执行；review 里发现违规按本文纠正。

机制层（声明式字段合同、错误分类、稳定 JSON 封套）由 Forge 负责：跟踪 [AsterForge#50](https://github.com/AsterCommunity/AsterForge/issues/50)（字段合同与封套）与 [#45](https://github.com/AsterCommunity/AsterForge/issues/45)（OTEL tracing 与生命周期）。本页是产品侧策略——#50 明确不定义产品字段语义与隐私策略，那部分归我们。

## 日志和审计是两个系统

| | 日志（tracing） | 审计（`audit_writer`） |
| --- | --- | --- |
| 受众 | 运维（排障进程行为） | 管理员/用户（谁对什么做了什么） |
| 载体 | stdout / 日志文件，易失 | DB 表，管理端可查 |
| 标识 | 技术上下文（task_id、user_id） | actor + entity + action |
| 内容 | 技术事件与失败 | 业务与安全事件 |

同一个事件两边都可能记，但字段和受众不同。绝不用日志替代审计，也不把审计内容搬进日志流。

## 基础设施

`aster_forge_logging::init_logging`（bootstrap 调用，全局只装一次）：

- `level` 默认 `info`；`RUST_LOG` 优先级更高，且冲突时以 warning 说明哪个生效
- `format`：`text` / `json`
- `file` 为空写 stdout；非空走日轮转 + `max_backups` 保留数
- 文件写失败降级 stdout 并报告 warning；重复安装 subscriber 不 panic，只 warning

不需要为单条日志做任何配置；排障调 `RUST_LOG` 级别即可。

## 级别语义

| 级别 | 用法 | 例子 |
| --- | --- | --- |
| `warn` | 可恢复异常、降级、忽略的输入——运维要看见但不用报警 | mail outbox dispatch 失败后重试、配置项解析失败被忽略、scheduled task 运行失败 |
| `debug` | 日常操作细节；排障时 `RUST_LOG` 打开 | 登录拒绝、每条请求的完成事件、服务用例结果、后台任务生命周期 |
| `info` | 进程里程碑，**默认部署下 info 日志要能讲清进程的一生** | 启动、配置加载、密码哈希策略升级 |
| `error` | 需要报警的失败 | 运行时组件启动失败 |
| `trace` | 几乎不用 | — |

纪律基线：`info` 极少（进程/迁移里程碑或一次性状态声明）；`debug` 是主力；`warn` 用于一切"失败了但进程继续"。逐请求日志只有一个受控例外——下面每条 `/api/*` 请求的一条 `debug` 完成事件。Prometheus 指标（`MetricsMiddleware`）和 request id 中间件保持不变，不要重新引入 `middleware::Logger`。

## 请求结果事件

路径以 `/api/` 开头的每条请求（`/api/v1` 项目树和 `/api/yggdrasil` 协议树）完成时**恰好**输出一条 `debug` 事件，message 为 `request finished`。产品中间件 `RequestResultLog`（`src/api/middleware/request_log.rs`）在 `product_app` 中包在 Forge 的 `RequestIdMiddleware` span 之内，读取匹配到的路由模板、响应状态与响应扩展；绝不打原始 path 或 query。

| 字段 | 出现时机 | 含义 |
| --- | --- | --- |
| `request_id` | 总是 | Forge request id（UUID v4），同时回写 `X-Request-ID` 并由 request span 携带 |
| `method` | 总是 | HTTP method |
| `route` | 总是 | 匹配到的 actix 路由模板（如 `/api/v1/admin/tasks/{id}/retry`），绝不含原始路径；未匹配到路由时为 `unmatched` |
| `status` | 总是 | HTTP 状态码 |
| `duration_ms` | 总是 | 从中间件进入到响应的墙钟时间，截断饱和毫秒 |
| `user_id` | 仅认证会话 | `JwtAuth` 解析出的数字用户 ID（同时以 `account_id` 记在 request span 上） |
| `error_code` | 仅错误状态 | 稳定的失败分类，见下 |

`error_code` 的取值：

- 站点 API 错误：`AsterErrorCode` 的线上值（`auth.credentials_failed`、`validation.field_required` 等，API 404 兜底为 `endpoint.not_found`）；
- Yggdrasil 协议错误：协议错误名（`ForbiddenOperationException`、`IllegalArgumentException`、`InternalServerError` 等），协议限流为 `TooManyRequestsException`；
- 站点限流拒绝：`rate_limited`；
- 只有状态码、没有错误体的裸响应：通用状态分类 `bad_request`、`unauthorized`、`forbidden`、`not_found`、`method_not_allowed`、`conflict`、`payload_too_large`、`rate_limited`、`internal_server_error`、`bad_gateway`、`service_unavailable`，其余回退 `client_error` / `server_error`。

`/api/` 下被放行的 CORS 预检与 CORS 拒绝请求同样产生该事件：`RequestResultLog` 位于 `RuntimeCors` 外层、`RequestIdMiddleware` 内层。不产生完成事件的路径：`/api/` 之外的一切——`/health`、`/health/ready`、`/health/metrics`、前端静态资源、内嵌前端路由以及（debug 构建的）`/api-docs`。失败请求仍会由 `AsterError::error_response`（或 Yggdrasil 错误映射）输出自己的 `warn` / `error` 行，因此一次失败会看到失败行加上唯一一条完成事件。

handler 不再自己写请求进入或完成日志（禁止 `request received` / `request completed` 文案），只保留领域事件。`scripts/check-log-events.py` 在 CI 中检查没有残留文案，并检查 `product_app` 在 `RequestIdMiddleware` 内包裹了 `RequestResultLog`；脚本带 self-test。

## 字段纪律

- **结构化字段优先于字符串插值**：`tracing::debug!(user_id, "login rejected")`，不要 `tracing::debug!("login rejected for user {username}")`。
- **标识只用数字 ID**（`user_id` / `task_id` / `texture_id`），不用 username / email / profile name，任何字段都不带它们的值。需要人的信息去审计表关联；闭集分类（`reason = "name_taken"`）和长度（`name_len`、`username_len`）可以。
- **存在性代替值**：敏感上下文只记是否存在，不记内容——`has_user_agent = user_agent.is_some()`、`has_ip_address = ip_address.is_some()`（token/session 路径已是此做法）。
- **错误对象进 warn/error**：`error = %error`，让 tracing 结构化承载，不要手工拼接。
- **生命周期阶段命名**：事务边界要可见——任务入队与唤醒记录 `phase = "record_inserted"`（事务内写入、仍可能回滚）、`phase = "enqueue_committed"`（提交后）、`phase = "wake_signaled"`（通知消费者后）。

## 服务与后台任务生命周期事件

- 每个 service use case 在 `debug` 记录结果：成功带数字入参 ID 与结果布尔/分类，每个拒绝分支带静态 `reason` 分类；被拒绝的值本身永不进日志。
- fire-and-forget 与降级路径一律 `warn!(error = %error, …)`；静默吞错按 review 缺陷处理。审计条目留在审计里，日志不搬运审计 payload。
- 后台任务 handler（`TexturePreview`）：`background task started`（`task_id`、`task_kind`、`attempt`）、`background task completed`（`task_id`、`task_kind`、`attempt`、`duration_ms`、结果标记）、`background task attempt failed`（`task_id`、`task_kind`、`attempt`、`error_code`、`reason` = retry class）、`background task stopped`（`outcome = "interrupted"`）、`background task failure classified`（`task_kind`、`retry_class`、`error_code`、`error`）。
- 产品 scheduled task（系统健康检查、存储一致性检查、材质清理）：`scheduled task started`（`task`）与 `scheduled task completed` / `scheduled task degraded` / `scheduled task failed`（`task`、`outcome`、失败时的 `code`、`duration_ms`）。Forge 的 account purge handler 和队列自身的 claim/lease 日志归 Forge；产品 `purge_deleted_in` hook 输出自己的完成事件。
- Forge 的 `TaskQueue::ensure` 返回前已提交，因此预览任务的 ensure 新入队记 `phase = "enqueue_committed"`，已有活跃任务记 `phase = "existing_task"`。

## 禁记清单

以下内容不进日志、错误消息、审计明文（与 AGENTS.md 安全约定一致）：

- access/refresh/client token、会话 secret、JWT、签名私钥、转发材质 ticket
- 密码、MFA secret、外部认证凭据、SMTP/存储凭据
- 邮箱地址、IP 地址、User-Agent、username、玩家/profile 名的**值**（存在性布尔和长度可以）
- 业务 payload、文件名、原始请求 path/query、材质 hash 之外的存储 key 内容

**两个已知的坑，新代码必须避开：**

1. **错误文本会嵌输入原文。** `aster_forge_validation::ValidationError` 的 Display 形如 `invalid email policy domain '{value}'`；serde_json 的 invalid-type 分支也嵌值片段。透传 `error = %error` 等于把输入原文写进日志。对含个人数据的输入（邮箱、玩家名），记闭集分类（如 `parse/empty/length/non_ascii/malformed`）+ 长度/序号，不透传错误全文。参考 `src/config/local_email_policy.rs` 的做法与它的 `redaction_tests`。
2. **Debug 输出不是脱敏边界。** `SecretString` 的 Debug 是脱敏的，但普通结构体的 Debug 会带出全部字段——不要用 `%?` / `{:?}` 打印含用户数据的结构体。

## 脱敏回归测试

涉及"日志里不能出现 X"的行为，用 `aster_forge_logging::test_support::CapturedLogs` 写回归测试：捕获日志文本，断言不含敏感原文。request log、mail 与 Yggdrasil 日志的捕获测试会断言不出现原始 path、query、邮箱地址或玩家名。改日志字段时先跑对应的捕获测试。

## 机制层路线（Forge）

- **#50 字段合同**：字段白名单（未声明字段不进记录）、resource/scope/record 三层 JSON 封套 + 版本化 mapping 标识、错误以类别/错误码出现、落盘失败有界计数。产品侧在本页维护字段语义与隐私策略，落地时把它们映射进声明。
- **#45 OTEL tracing**：trace provider/propagator/生命周期与本地日志关联。产品负责 service 身份、采样信任与业务 span。
- 两票交付前，本页的运行时纪律就是全部防线；交付后按其迁移说明切换，本页保留产品策略部分。
