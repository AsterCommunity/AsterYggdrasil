---
title: "管理员指南"
description: AsterYggdrasil 管理员指南，说明管理员需要维护的用户、profile、材质、配置、审计和后台任务。
---

:::tip[这一篇覆盖什么]
这页按管理员日常工作组织，不替代具体配置页。配置细节看 [配置和密钥](/guide/configuration/)。
:::

## 管理员要管什么

管理员主要维护六类对象：

| 对象 | 你要关心什么 |
| --- | --- |
| 用户 | 谁能登录站点，谁是管理员，会话是否需要吊销 |
| Minecraft profile | 玩家名、UUID、所属用户、改名和删除 |
| 材质 | skin/cape 上传、绑定、公开读取和孤儿清理 |
| 能力封禁 | 按 scope 限制用户使用 Yggdrasil、profile、材质上传和公共材质库交互能力 |
| Yggdrasil 配置 | 公开 URL、profile name 登录、上传开关、token 策略 |
| 签名密钥 | metadata 公钥、textures property 签名、key rotate |
| 审计和任务 | 管理操作、登录协议行为、清理任务和失败重试 |

## 第一次管理员账号

第一次运行时，通过 setup 流程创建首个账号：

```text
POST /api/v1/auth/setup
```

第一个账号会成为管理员。之后管理员可以管理用户、运行时配置、Minecraft profiles、审计日志和后台任务。

## 管理员和 operator

`admin` 拥有全部管理权限。`operator` 是分权管理角色，只能访问授予的 scope。当前 scope 包括：

- `overview`
- `users`
- `profiles`
- `texture_library`
- `audit`
- `tasks`

运行时配置、外部登录提供方和 Yggdrasil 会话转发服务器只有管理员能管理，没有对应的 operator scope。

创建或更新用户时可以设置角色和 operator scopes。没有对应 scope 的 operator 不能访问相关管理 API，也不会在前端看到对应管理入口。

## 管外部登录提供方

管理员在「管理 → 外部登录」配置提供方（OIDC、OAuth 2.0、GitHub、Google、Microsoft、QQ）。client secret 用 `secrets.master_key` 加密存储，保存后不再显示；不改该字段即保留原值。

请只添加你信任的身份提供方：它们会参与登录流程。

所有提供方都回到同一个回调 URL，即公开站点 URL 下的 `/api/v1/auth/external-auth/callback`（例如 `https://ygg.example.com/api/v1/auth/external-auth/callback`）。把它登记为身份提供方处客户端的重定向 URI；提供方列表和提供方页面会显示它，并可一键复制。它依赖公开站点 URL：未设置前不显示回调 URL，通过提供方登录也会被拒绝。配置了多个公开站点 URL 时，用户在哪个来源登录，就为哪个来源登记回调 URL。

- **创建账号：** 默认关闭，首次登录要等用户通过邮件确认邮箱地址后才创建账号；开启后，提供方为该地址担保时首次登录立即创建账号。未配置邮件发送（SMTP 主机和发件地址）时，此开关始终按开启生效：提供方为地址担保时首次登录立即创建账号；提供方不为地址担保（无邮箱、邮箱未验证，或没有受信任的租户/权威域名）时无法创建账号，登录以 `mail.not_configured` 失败。
- **不会自动绑定：** 已属于某个账号的提供方地址绝不会自动绑定到该账号。用户需登录该账号，在账号设置里绑定提供方。
- **允许的域名** 限制哪些邮箱域名可以通过该提供方登录。
- **权威域名** 是该提供方具有权威性的邮箱域名：这些域名下已验证的地址视为已证明。
- **受信任的租户**（仅 Microsoft）：该提供方所配置的 Microsoft Entra 租户 ID（UUID），对权威域名受信任。需在应用注册中启用 `xms_edov` 可选声明（令牌配置 → 添加可选声明 → ID 令牌），否则任何地址都不会因该租户而视为已证明。

## 管能力封禁

能力封禁用于限制某个用户能否使用特定功能，不会禁用整个账号，也不会只作用于单个 Minecraft profile。

常用管理员 API：

```text
GET    /api/v1/admin/user-bans
GET    /api/v1/admin/user-bans/{ban_id}
POST   /api/v1/admin/users/{user_id}/bans
PATCH  /api/v1/admin/user-bans/{ban_id}
POST   /api/v1/admin/user-bans/{ban_id}/revoke
GET    /api/v1/admin/user-bans/{ban_id}/events
```

一条封禁记录可以包含多个 scope。用户账户页默认只展示当前有效的能力限制，不展示已撤销或已过期记录。详细 scope 和错误码见 [能力封禁](/guide/user-bans/)。

## 管用户和 profile

用户是站点登录身份，Minecraft profile 是进服身份。一个用户可以拥有多个 profile。

常用管理员 API：

```text
GET    /api/v1/admin/users
GET    /api/v1/admin/users/{id}
PATCH  /api/v1/admin/users/{id}
POST   /api/v1/admin/users/{id}/sessions/revoke
GET    /api/v1/admin/users/{user_id}/minecraft-profiles
GET    /api/v1/admin/minecraft-profiles
GET    /api/v1/admin/minecraft-profiles/{uuid}
PUT    /api/v1/admin/minecraft-profiles/{uuid}/name
DELETE /api/v1/admin/minecraft-profiles/{uuid}
```

改 profile name 必须走 API。直接改数据库会让 token、启动器缓存、白名单、材质属性和审计互相不一致。

## 管材质

材质分两层：

- wardrobe：用户自己的材质库。
- profile texture：绑定到某个 Minecraft profile 的 skin/cape 槽位。

管理员可以查看 profile 绑定的材质，也可以删除绑定或按 hash 删除材质引用：

```text
GET    /api/v1/admin/minecraft-profiles/{uuid}/textures
DELETE /api/v1/admin/minecraft-profiles/{uuid}/textures/{skin|cape}
DELETE /api/v1/admin/minecraft-textures/{hash}
```

删除会走服务层引用计数。不要直接删 storage 文件，否则一致性检查会报告 missing object。

## 管公共材质库

公共材质库是 wardrobe 之上的发布层。用户先把材质上传到自己的 wardrobe，再把材质提交到公共库；提交即发布意图，没有单独的"公开"开关，是否公开由审核结果决定。

管理员后台目前分成几类页面：

- 全部材质：查看用户上传到系统的材质，按公开库状态、是否发布、类型和标签等条件筛选。
- 审核队列：处理用户提交的待审核材质。
- 举报队列：处理登录用户对已发布公共材质的举报。
- 标签管理：维护公共材质库标签。

审核针对发布轮次（round）进行，同一材质的多次提交各自有独立的审核结果。管理员 API：

```text
GET  /api/v1/admin/texture-library/textures
GET  /api/v1/admin/texture-library/textures/{texture_id}
POST /api/v1/admin/texture-library/rounds/{round_id}/approve
POST /api/v1/admin/texture-library/rounds/{round_id}/reject
POST /api/v1/admin/texture-library/rounds/{round_id}/unpublish

GET  /api/v1/admin/texture-library/reports
GET  /api/v1/admin/texture-library/reports/{report_id}
POST /api/v1/admin/texture-library/reports/{report_id}/accept
POST /api/v1/admin/texture-library/reports/{report_id}/reject

GET    /api/v1/admin/texture-library/tags
POST   /api/v1/admin/texture-library/tags
PATCH  /api/v1/admin/texture-library/tags/{tag_id}
DELETE /api/v1/admin/texture-library/tags/{tag_id}
```

审核通过会把材质设为 `published`。审核打回会把材质设为 `rejected`，并把审核意见展示给材质所有者。下架会把已发布材质移出公共库，释放该材质的所有 profile 绑定（违规内容不应继续被穿戴）；用户 wardrobe 中仍保留该材质，并能看到下架说明。被下架的材质需要重新提交审核，通过后才能再次绑定。

举报成立会下架对应材质；举报驳回不会改变材质发布状态。如果管理员直接下架一个已发布材质，系统会把该材质尚未处理的 pending 举报同步标记为成立，避免举报队列残留过期记录。

## 管配置

运行时配置通过 Admin Config API 修改：

```text
GET    /api/v1/admin/config
GET    /api/v1/admin/config/schema
PUT    /api/v1/admin/config/{key}
DELETE /api/v1/admin/config/{key}
POST   /api/v1/admin/config/{key}/action
```

上线前优先确认：

- `public_site_url`
- `yggdrasil_public_base_url`
- `yggdrasil_skin_domains`
- `texture_library_enabled`
- `texture_library_review_required`
- `auth_captcha_enabled`
- `yggdrasil_allow_skin_upload`
- `yggdrasil_allow_cape_upload`
- `yggdrasil_token_ttl_days`
- `yggdrasil_max_active_tokens`

签名私钥不应手动修改。轮换应使用 action：

```text
rotate_yggdrasil_signature_key
```

## 看审计和后台任务

管理员操作、Yggdrasil 登录行为、材质上传/删除、profile 创建/删除/改名都会写入审计。

```text
GET /api/v1/admin/audit-logs
GET /api/v1/admin/tasks
POST /api/v1/admin/tasks/cleanup
POST /api/v1/admin/tasks/{id}/retry
```

重点关注：

- `com.astercosm.forge.auth.upkeep`
- `yggdrasil-texture-cleanup`
- `yggdrasil-storage-consistency-check`

如果一致性检查失败，先确认数据库和 object storage 是否被人工改动或只恢复了一半备份。
