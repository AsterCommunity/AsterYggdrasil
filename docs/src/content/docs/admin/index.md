---
title: "管理后台"
description: AsterYggdrasil 管理员任务地图：用户、profile、材质、公共材质库、封禁、配置、审计和后台任务各自的入口与权威页。
---

:::tip[这一篇覆盖什么]
你在管一个 AsterYggdrasil 站点，想知道“某项管理工作去哪一页做”时，读这页。它是任务地图：每类对象只给入口、边界判断和常用 API，不替代具体页面。配置字段细节看[配置参考](/reference/config/)。
:::

## 管理员要管什么

下面是你日常要管的对象。先在表里找到对象，再进对应的权威页；标“本页”的直接往下读，其余每类有自己的权威页：

| 对象 | 你要关心什么 | 权威页 |
| --- | --- | --- |
| 用户 | 谁能登录站点，谁是管理员，会话是否需要吊销 | 本页[用户和 profile](#用户和-profile) |
| Minecraft profile | 玩家名、UUID、所属用户、改名和删除 | 本页[用户和 profile](#用户和-profile) |
| 材质 | skin/cape 上传、绑定、公开读取和孤儿清理 | 本页[材质](#材质) |
| 公共材质库 | 审核轮次、举报队列、标签和下架 | [公共材质库管理](/admin/texture-library/) |
| 外部登录 | OIDC/OAuth2 提供方、回调 URL、账号创建方式 | [外部登录提供方](/admin/external-auth/) |
| 能力封禁 | 按 scope 限制用户使用特定能力 | [能力封禁](/admin/user-bans/) |
| Yggdrasil 配置 | 公开 URL、profile name 登录、上传开关、token 策略 | [配置参考](/reference/config/) |
| 签名密钥 | metadata 公钥、textures property 签名、key rotate | [配置参考](/reference/config/) |
| 审计和任务 | 管理操作、登录协议行为、清理任务和失败重试 | [审计与后台任务](/admin/audit-tasks/) |
| 对象存储 | 材质与头像的实际存放位置、CORS、一致性 | [对象存储](/admin/object-storage/) |

还没有第一个管理员账号的话，先从下一节的 setup 开始。

## 第一次管理员账号

第一次运行时，你通过 setup 流程创建首个账号：

```text
POST /api/v1/auth/setup
```

第一个账号会成为管理员。完整首次跑通流程见[快速开始](/start/quick-start/)。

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

## 用户和 profile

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

## 材质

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

公共材质库的审核、举报和标签管理见[公共材质库管理](/admin/texture-library/)。

## 配置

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

字段定义、默认值和取值范围见[配置参考](/reference/config/)。

## 审计和后台任务

管理员操作、Yggdrasil 登录行为、材质上传/删除、profile 创建/删除/改名都会写入审计；周期维护以 runtime task 记录。入口和运维建议见[审计与后台任务](/admin/audit-tasks/)。
