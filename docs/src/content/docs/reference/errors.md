---
title: "错误码处理"
description: "AsterYggdrasil 错误码权威参考：站点 API envelope 错误码全表、Yggdrasil 协议错误体和运维者常见的 HTTP 状态语义。"
---

这一页帮你看懂 AsterYggdrasil 返回的错误：先分清错误来自哪一端，再看哪个字段、用户能不能自己处理、管理员应该去哪里查。

如果你只是普通用户，不需要记住所有错误码。把界面上看到的错误原文、操作时间和你刚才做了什么发给管理员，通常就够了。
如果你在写脚本、接 API、排查启动器或进服问题，请往下读：两类端点用两套错误格式，混着看会走弯路。

## 先分清错误来自哪一端

| 端点 | 错误格式 | 谁在读 |
| --- | --- | --- |
| `/api/v1`（站点与管理 API） | 统一 envelope：顶层 `code` 字符串 | 前端、脚本、管理员 |
| `/api/yggdrasil`（协议端点） | Yggdrasil/authlib-injector 协议错误体：`error` + `errorMessage` | 启动器、authlib-injector、Minecraft 服务端 |

同一件事在两端表现为不同的错误。能力封禁就是个典型：站点 API 返回 `403` 加 `user_ban.forbidden`，Yggdrasil 端点只返回协议错误体（见 [能力封禁](/admin/user-bans/#错误码)）。判断顺序永远是：先看请求打到了哪一端，再解释错误体。

## 站点 API：envelope 与 code

成功响应：

```json
{ "code": "success", "msg": "", "data": { } }
```

失败响应：

```json
{
  "code": "auth.credentials_failed",
  "msg": "…",
  "error": { "retryable": false }
}
```

| 字段 | 应该怎么用 |
| --- | --- |
| `code` | **稳定字符串错误码**。前端、脚本和第三方客户端都用它做业务判断；成功时是 `success`。新码可能增加，已有码的值不会变。 |
| `msg` | 给人看的说明。不要用它做代码分支，也不要当翻译 key。 |
| `error.retryable` | 是否建议稍后重试。`true` 不代表一定成功，只表示这个失败更像临时的。没有重试语义的失败会省略整个 `error` 字段。 |

### 怎么定位一个错误

1. 先看 HTTP 状态码，排除网关和代理层的错误（那类错误没有这个 envelope）。
2. 再看 `code` 的点号前缀判断领域：`auth.` 是认证，`minecraft_profile.` 是玩家档案，`texture_library.` 是公共材质库。
3. 按完整字符串在下面对照表里找处理方式。匹配完整码，不要按前缀猜行为。
4. 要反馈就带上：`code`、`msg`、出错时间和你在做的操作。

## 错误码全表

表里的处理栏写的是"该谁动、动哪里"：普通用户能自己处理的写用户动作；只能管理员处理的写管理入口。

### 通用请求与运行时

| 错误码 | 含义 | 怎么处理 |
| --- | --- | --- |
| `bad_request` | 请求参数或请求体不合法 | 检查请求格式；脚本调用对照 API 文档 |
| `validation.failed` | 字段级校验失败 | 看 `msg` 里指出的字段，改正后重试 |
| `request.malformed` | 请求体无法解析（如 JSON 格式错误） | 检查请求体编码和 Content-Type |
| `request.payload_too_large` | 请求体超过大小限制 | 减小请求体；代理层同步调大 body 限制 |
| `not_found` | 资源不存在 | 确认标识是否正确、是否已被删除 |
| `internal_server_error` | 服务端内部错误 | 管理员查同时段服务端日志 |
| `database.error` | 数据库连接或操作失败 | 管理员查服务端日志和数据库状态；多半是临时故障 |
| `cache.error` | 缓存后端操作失败 | 管理员查 Redis 状态；重试一次 |
| `storage.error` | 对象存储操作失败 | 管理员查对象存储后端（见[对象存储](/admin/object-storage/)） |
| `config.error` | 静态配置或运行时配置错误 | 管理员核对 `config.toml` 或后台配置；细节在启动/服务日志 |
| `runtime.unavailable` | 运行时组件暂不可用 | 稍后重试；持续出现时管理员查服务和缓存健康 |
| `endpoint.not_found` | API 路由不存在 | 核对 URL 拼写和 API 版本 |
| `endpoint.method_not_allowed` | HTTP 方法不对 | 核对请求方法（GET/PUT/DELETE） |
| `rate_limited` | 触发限流（HTTP 429） | 按 `Retry-After` 等待后重试；频繁触发时管理员调 [限流档位](/reference/config/rate-limit/) |

### 注册与账号资格

| 错误码 | 含义 | 怎么处理 |
| --- | --- | --- |
| `auth.setup_required` | 实例还没有初始账号，需要先完成首次初始化 | 打开站点首页按引导创建第一个账号 |
| `auth.setup_already_completed` | 初始化已完成，不能重复初始化 | 直接用已有账号登录 |
| `auth.registration_disabled` | 站点关闭了自助注册 | 让管理员创建账号或发邀请 |
| `auth.password_policy_failed` | 密码不满足策略要求 | 按提示换一个更强的密码 |
| `auth.current_password_required` | 敏感操作需要先验证当前密码 | 输入当前密码后重试 |
| `auth.username_exists` | 用户名已被占用 | 换一个用户名 |
| `auth.email_exists` | 邮箱已被占用 | 换邮箱，或走密码重置找回账号 |
| `auth.email_blocked` | 邮箱在站点的封禁名单里 | 联系管理员确认或换邮箱 |
| `auth.email_not_allowlisted` | 邮箱不在站点允许的名单里 | 站点开启了邮箱白名单；联系管理员加白或换邮箱 |
| `auth.pending_activation` | 账号还没完成邮件激活 | 去邮箱完成激活，或让管理员重发激活邮件 |
| `auth.contact_verification_invalid` | 邮箱验证链接或验证码不正确 | 重新发起验证；别重复用过期链接 |
| `auth.contact_verification_expired` | 邮箱验证链接或验证码已过期 | 重新发起验证 |

### 图形验证码

| 错误码 | 含义 | 怎么处理 |
| --- | --- | --- |
| `auth.captcha_required` | 当前流程要求先完成验证码 | 先取验证码挑战，答完再提交 |
| `auth.captcha_invalid` | 验证码答案不正确 | 刷新验证码重答；注意每个挑战有次数上限 |
| `auth.captcha_expired` | 验证码挑战已过期 | 刷新验证码重答 |
| `auth.captcha_unavailable` | 验证码服务暂时不可用（HTTP 503） | 稍后重试；持续出现时管理员查验证码配置 |

### 登录、token 与会话

| 错误码 | 含义 | 怎么处理 |
| --- | --- | --- |
| `auth.credentials_failed` | 用户名/邮箱或密码不对（HTTP 401） | 重新输入；确认无误后让管理员查账号状态 |
| `auth.token_expired` | token 已过期（HTTP 401） | 前端刷新会话；启动器走 refresh 或重新登录 |
| `auth.token_invalid` | token 无效（HTTP 401） | 重新登录；不要复用旧 token |
| `auth.session_not_found` | 会话不存在或已被吊销 | 重新登录 |
| `auth.sign_in_again` | 需要重新登录才能继续 | 重新登录 |
| `auth.user_disabled` | 账号已被禁用 | 联系管理员 |
| `auth.password_change_required` | 管理员要求先改密码 | 在站点完成改密后再继续其他操作 |
| `auth.access_review_required` | 账号需要完成访问复核 | 按页面引导完成复核 |
| `auth.access_review_not_due` | 当前没有到期的访问复核 | 直接继续正常流程 |
| `auth.access_review_pending` | 密码重置后访问复核未完成，只有重置当时登录的会话能继续（HTTP 409） | 在网页上完成复核；启动器等旧会话不可恢复，重置完成后重新登录 |
| `auth.recent_sign_in_required` | 距上次登录太久，敏感操作要求重新登录 | 重新登录后再执行该操作 |
| `auth.link_not_valid` | 链接无效、已被使用或已撤销 | 重新发起对应流程（邀请、验证、重置等） |
| `auth.email_change_limited` | 换邮箱请求过于频繁 | 等冷却时间过去再试 |
| `auth.email_change_not_pending` | 没有待确认的换邮箱请求 | 先发起换邮箱流程 |
| `auth.session_revocation_failed` | 吊销会话失败 | 重试一次；仍失败时管理员查日志 |
| `auth.csrf_missing` | 请求缺少 CSRF 凭据 | 刷新页面重新操作；脚本要带上 CSRF 头 |
| `auth.csrf_invalid` | CSRF 校验不通过 | 刷新页面重新操作；别跨标签页复用旧表单 |
| `auth.passkey_login_disabled` | 管理员关闭了 Passkey 登录 | 改用密码或外部登录 |

### 权限

| 错误码 | 含义 | 怎么处理 |
| --- | --- | --- |
| `forbidden` | 无权限做这个操作 | 确认账号角色；需要权限就找管理员 |
| `auth.admin_required` | 需要管理员权限（operator 越界也返回这个码） | operator 需要管理员授予对应 scope；普通用户走管理员通道 |
| `auth.initial_admin_email_standing_blocked` | 初始管理员的邮箱证明是实例的恢复锚点：可以重新证明，不能取消证明 | 不要尝试解除初始管理员邮箱的证明状态 |

### Passkey

| 错误码 | 含义 | 怎么处理 |
| --- | --- | --- |
| `passkey.name_invalid` | Passkey 名称不合法 | 改名后重试 |
| `passkey.name_too_long` | Passkey 名称太长 | 缩短名称 |
| `passkey.not_discoverable` | 浏览器或安全密钥没有创建可发现凭据 | 换支持 Passkey 的设备或浏览器，重新添加 |

### 邮件

| 错误码 | 含义 | 怎么处理 |
| --- | --- | --- |
| `mail.not_configured` | SMTP 还没配置好（HTTP 503） | 管理员在后台配置邮件（见[邮件配置](/reference/config/runtime/mail/)） |
| `mail.delivery_failed` | SMTP 投递失败（HTTP 503，可重试） | 管理员发测试邮件核对 SMTP 配置和日志 |
| `mail.template_invalid` | 邮件模板内容不合法 | 管理员在后台修正模板 |
| `mail.outbox_not_found` | 查询的 outbox 记录不存在 | 确认记录标识；可能已被保留期清理 |

### 外部认证

| 错误码 | 含义 | 怎么处理 |
| --- | --- | --- |
| `external_auth.error` | 外部登录流程失败 | 看 `msg`；重试一次登录 |
| `external_auth.provider_not_found` | 提供方不存在 | 核对 provider 标识；管理员确认已配置 |
| `external_auth.provider_disabled` | 提供方已被禁用 | 改用其他登录方式，或让管理员启用 |
| `external_auth.provider_misconfigured` | 提供方配置不完整 | 管理员核对回调 URL、client 凭据（见[外部登录提供方](/admin/external-auth/)） |
| `external_auth.state_invalid` | 登录流程状态不合法 | 从头重新发起登录 |
| `external_auth.state_expired` | 登录流程状态已过期 | 从头重新发起登录 |
| `external_auth.callback_failed` | 提供方回调处理失败 | 重试一次；仍失败时管理员查日志 |
| `external_auth.identity_conflict` | 该外部身份已绑定到其他账号 | 先解绑旧账号，再绑定当前账号 |
| `external_auth.callback_redirect_uri_required` | 该流程要求提供回调跳转地址 | 按接入文档带上 redirect 参数 |

### 运行时配置

| 错误码 | 含义 | 怎么处理 |
| --- | --- | --- |
| `config.not_found` | 配置键不存在 | 核对键名（见[运行时配置总览](/reference/config/runtime/)） |
| `config.read_only` | 该键只读，不能通过 API 修改 | 密封配置和签名密钥走专用流程，不开放直接写 |
| `config.validation_failed` | 配置值没通过校验 | 看返回说明改成合法值 |
| `config.value_too_large` | 配置值超过大小限制 | 缩短值 |
| `config.action_not_found` | config action 不存在 | 核对 action 名称（如 `rotate_yggdrasil_signature_key`） |
| `config.action_invalid` | action 参数不合法 | 按 action 文档补全参数 |
| `config.action_failed` | action 执行失败 | 看返回说明和服务日志 |
| `config.public_site_url_required` | 该功能需要先配置 `public_site_url`（HTTP 500） | 管理员在后台设置公开站点地址 |
| `config.public_site_url_invalid` | 已配置的站点地址不合法（Passkey 等功能依赖合法来源） | 管理员把 `public_site_url` 改成客户端可达的 http/https 地址 |
| `frontend_config.unavailable` | 前端 bootstrap 配置暂时取不到 | 刷新页面；持续出现时管理员查日志 |

### 审计与后台任务

| 错误码 | 含义 | 怎么处理 |
| --- | --- | --- |
| `audit_log.invalid_filter` | 审计筛选条件不合法 | 核对筛选参数（见[审计与后台任务](/admin/audit-tasks/)） |
| `task.not_found` | 任务不存在 | 核对任务 ID；可能已被保留期清理 |
| `task.invalid_state` | 任务当前状态不允许该操作 | 看任务当前状态再决定重试还是取消 |
| `task.retry_not_allowed` | 该任务不能重试（如仍在运行或已成功） | 只对失败或已取消的任务重试 |
| `task.cleanup_failed` | 历史任务清理失败 | 管理员查日志；缩小清理范围重试 |
| `task.lease_conflict` | 任务租约冲突，别处已在处理 | 不要重复提交；去 `管理后台 -> 任务` 看最新状态 |
| `permission.not_registered` | 引用了未注册的权限标识 | 核对 scope 拼写；只使用后台展示的内置权限 |

### 玩家档案

| 错误码 | 含义 | 怎么处理 |
| --- | --- | --- |
| `minecraft_profile.not_found` | profile 不存在 | 确认 UUID；可能已被删除 |
| `minecraft_profile.uuid_invalid` | UUID 格式不合法 | 核对 UUID 格式（带连字符的小写形式） |
| `minecraft_profile.name_invalid` | 角色名不合法 | 按命名规则换名 |
| `minecraft_profile.name_taken` | 角色名已被使用 | 换一个名字 |
| `minecraft_profile.limit_exceeded` | 达到用户组允许的 profile 数量上限 | 删除不用的 profile，或让管理员调整[用户组上限](/admin/#用户和角色档案) |
| `minecraft_profile.delete_forbidden` | 该 profile 不允许删除 | 看返回说明；有疑问联系管理员 |

### 用户与用户组

| 错误码 | 含义 | 怎么处理 |
| --- | --- | --- |
| `user_ban.not_found` | 封禁记录不存在 | 核对记录；可能已过期或被撤销（见[能力封禁](/admin/user-bans/)） |
| `user_ban.already_active` | 已有覆盖相同 scope 的有效封禁 | 先更新或撤销原记录，不要新建 |
| `user_ban.not_active` | 目标封禁不在生效状态 | 只更新或撤销当前有效的封禁 |
| `user_ban.duration_invalid` | 过期时间不晚于开始时间 | 修正时间范围 |
| `user_ban.reason_invalid` | 原因、备注或 scope 列表不合法 | 按表单要求补全 |
| `user_ban.forbidden` | 被能力封禁拦截（HTTP 403） | 用户看封禁的可见原因；管理员在用户详情里核对记录 |
| `user_group.not_found` | 用户组不存在 | 核对组 ID |
| `user_group.name_invalid` | 组名不合法 | 换一个组名 |
| `user_group.name_taken` | 组名已被使用 | 换一个组名 |
| `user_group.default_protected` | 默认用户组受保护 | 默认组的关键属性不能改；新建组实现自定义上限 |
| `user_group.not_empty` | 用户组还有成员，不能删除 | 先移出成员或转移，再删除 |

### 材质：上传与校验

| 错误码 | 含义 | 怎么处理 |
| --- | --- | --- |
| `minecraft_texture.not_found` | 材质记录不存在 | 确认 hash 或 ID；可能已被删除 |
| `minecraft_texture.invalid_type` | 材质类型不合法 | 只支持 skin / cape |
| `minecraft_texture.upload_disabled` | 管理员关闭了该类型上传 | 联系管理员确认策略 |
| `minecraft_texture.invalid_png` | 文件不是有效 PNG | 重新导出 PNG 再上传（见[材质处理机制](/reference/textures/)） |
| `minecraft_texture.invalid_dimensions` | 尺寸不在允许范围 | skin 用 `64x32`/`64x64` 的整数倍，cape 用 `64x32`/`22x17` 的整数倍 |
| `minecraft_texture.invalid_model` | 材质声明的 model 不合法 | 使用标准 model 值 |
| `minecraft_texture.unsupported_mime` | MIME 不是 `image/png` | 以 PNG 格式重新上传 |
| `minecraft_texture.too_large` | 超过大小或像素上限 | 压缩图片；上限见 [Yggdrasil 协议配置](/reference/config/runtime/yggdrasil/) |
| `minecraft_texture.storage_failed` | 材质写对象存储失败 | 管理员查对象存储后端和日志 |
| `minecraft_texture.bind_conflict` | 绑定冲突 | 刷新后重试；确认槽位状态 |
| `minecraft_texture.limit_exceeded` | 达到用户组的材质数量上限 | 清理不用的材质，或让管理员调整用户组上限 |

### 材质：衣柜

| 错误码 | 含义 | 怎么处理 |
| --- | --- | --- |
| `wardrobe.texture_not_found` | 衣柜里没有这条材质 | 确认材质 ID；可能已被删除 |
| `wardrobe.texture_type_mismatch` | 材质类型和槽位不匹配 | 皮肤绑定皮肤槽位，披风绑定披风槽位 |
| `wardrobe.texture_delete_conflict` | 删除冲突（材质仍被引用或状态变化） | 刷新后重试 |
| `wardrobe.texture_name_invalid` | 衣柜材质命名不合法 | 换一个名称 |
| `wardrobe.texture_name_taken` | 衣柜里已有同名材质 | 换一个名称 |
| `wardrobe.texture_library_withdrawn` | 材质已从公共库撤下（HTTP 403） | 材质仍在衣柜；重新提交审核通过后才能再绑定 |
| `wardrobe.texture_duplicate` | 该材质已在衣柜中，无需重复添加 | 直接使用已有条目 |

### 材质：公共库

| 错误码 | 含义 | 怎么处理 |
| --- | --- | --- |
| `texture_library.tag_not_found` | 标签不存在 | 核对标签；可能已被删除 |
| `texture_library.tag_name_invalid` | 标签名不合法 | 按规则换名 |
| `texture_library.tag_color_invalid` | 标签颜色不合法 | 使用合法颜色值 |
| `texture_library.tag_name_taken` | 标签名已被使用 | 换一个标签名 |
| `texture_library.texture_not_found` | 公共库中不存在该材质 | 确认材质 ID 和当前发布状态 |
| `texture_library.disabled` | 公共材质库功能已关闭 | 管理员可在后台开启（见[材质库与预览](/reference/config/runtime/texture-library/)） |
| `texture_library.texture_not_pending` | 材质不在待审核状态 | 只对待审核提交做审核操作 |
| `texture_library.texture_not_published` | 材质不在已发布状态 | 只对已发布材质做下架等操作 |
| `texture_library.review_note_invalid` | 审核备注不合法 | 补全或修正备注 |

### 材质：举报

| 错误码 | 含义 | 怎么处理 |
| --- | --- | --- |
| `texture_report.texture_not_reportable` | 该材质当前不可举报 | 只能举报已发布的公共材质 |
| `texture_report.self_report_not_allowed` | 不能举报自己的材质 | 让其他用户举报 |
| `texture_report.pending_exists` | 该材质已有待处理的举报 | 等管理员处理现有举报 |
| `texture_report.message_invalid` | 举报说明不合法 | 补全说明后提交 |
| `texture_report.not_found` | 举报记录不存在 | 核对记录；可能已处理或被清理 |
| `texture_report.not_pending` | 举报不在待处理状态 | 只对待处理举报做成立或驳回 |

### 头像

| 错误码 | 含义 | 怎么处理 |
| --- | --- | --- |
| `avatar.not_found` | 头像不存在 | 确认用户是否设置过头像 |
| `avatar.file_required` | 没有提交头像文件 | 选择图片后上传 |
| `avatar.upload_read_failed` | 读取上传的头像失败 | 重新上传 |
| `avatar.empty_image` | 图片为空或读不出有效尺寸 | 换一张图片 |
| `avatar.source_invalid` | 头像来源不合法 | 使用站内上传，不走外链 |
| `avatar.size_invalid` | 头像尺寸或大小不合法 | 换符合要求的图片 |
| `avatar.render_failed` | 头像渲染失败 | 重传一次；仍失败时管理员查日志 |
| `avatar.output_invalid` | 头像输出不合法 | 重传一次；仍失败时管理员查日志 |

## Yggdrasil 协议错误

协议端点不返回 envelope。失败时返回协议错误体：

```json
{
  "error": "ForbiddenOperationException",
  "errorMessage": "Invalid token."
}
```

`error` 是稳定的协议错误名，启动器和 authlib-injector 按它判断失败类型；`errorMessage` 给人看。当前使用的协议错误名：

| 协议错误名 | HTTP | 对应失败 | 启动器用户怎么处理 |
| --- | --- | --- | --- |
| `ForbiddenOperationException` | 403 | token 无效/过期/吊销、凭据错误、profile 不属于当前账号、密码重置后复核未完成、需先改密码 | 重新登录或 refresh；密码问题去网站处理 |
| `IllegalArgumentException` | 400 | 请求参数不合法（材质尺寸不符、`agent` 不支持、批量查询数量超限等） | 核对请求格式和材质尺寸要求 |
| `TooManyRequestsException` | 429 | 触发限流，响应带 `Retry-After` | 按提示等待后重试；见 [限流配置](/reference/config/rate-limit/) |
| `NotFound` | 204 | profile 查询无匹配（响应体为空） | 确认名字或 UUID 是否存在 |
| `InternalServerError` | 500 | 服务端内部错误 | 稍后重试；管理员查服务端日志 |

两个常见场景的边界：

- 材质上传尺寸不符返回 `IllegalArgumentException`，完整规则见[材质处理机制](/reference/textures/)。
- 能力封禁、封禁下的协议端点行为只表现为协议错误体，不携带站点封禁原因；完整对照见[能力封禁](/admin/user-bans/#错误码)。

## 运维者常见的 HTTP 状态

| 状态 | 常见含义 | 管理员去哪看 |
| --- | --- | --- |
| `401` | 未登录或 token 失效（`auth.credentials_failed`、`auth.token_invalid`、`auth.token_expired`） | 让用户重新登录；批量失效时查会话与密钥变更 |
| `403` | 无权限：`forbidden`、operator 越界（`auth.admin_required`）、能力封禁（`user_ban.forbidden`） | 核对角色、operator scope 和封禁记录 |
| `409` | 状态冲突：如 `auth.access_review_pending`、`user_ban.already_active` | 按对应码的表格处理 |
| `410` | 验证链接过期（`auth.contact_verification_expired`） | 让用户重新发起验证 |
| `413` | 请求体超限（`request.payload_too_large`） | 检查反向代理 body 限制与应用配置是否一致 |
| `429` | 限流（`rate_limited` 或协议 `TooManyRequestsException`），带 `Retry-After` | 频繁触发时调 [限流档位](/reference/config/rate-limit/)；代理后部署确认 `trusted_proxies` 配齐 |
| `503` | 暂时不可用：`auth.captcha_unavailable`、`mail.not_configured`、`mail.delivery_failed`、`runtime.unavailable`；就绪探针 `/health/ready` 降级时也返回 503 | 按 `code` 处理；探针语义见[运行架构](/reference/runtime-architecture/) |

## 反馈问题时带上什么

普通用户按这个格式发给管理员：

```text
我在 2026-06-03 21:10 上传皮肤时失败。
接口：/api/yggdrasil/api/user/profile/{uuid}/skin
错误原文：IllegalArgumentException, …
```

站点 API 的失败贴 `code` 和 `msg`；协议错误贴 `error` 和 `errorMessage` 原文，不要翻译或省略。

管理员继续排查：

1. 按本文对应码的处理栏先走一遍。
2. 同一时段查服务端日志；协议错误对照[故障排查](/integration/troubleshooting/)。
3. 涉及存储一致性或后台任务时，看 `管理后台 -> 任务`（见[审计与后台任务](/admin/audit-tasks/)）。
4. 确认是产品问题时，在 [GitHub Issues](https://github.com/AsterCommunity/AsterYggdrasil/issues) 附上上面的反馈格式开 issue。

错误码是定位问题最快的入口。优先贴 `code` 或协议 `error` 原文，别只贴一句界面文案。
