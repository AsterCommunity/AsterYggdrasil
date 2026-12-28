---
title: "管理后台"
description: "AsterYggdrasil 管理后台菜单地图：概况、用户、用户组、材质库、审计、任务、外部认证、Yggdrasil 转发、系统设置各自能做什么，以及对应场景页入口。"
---

:::tip[这一篇讲什么]
这一篇是管理后台的**菜单地图**：每个菜单能做什么、什么时候用、深入配置看哪篇场景页。按你要做的事翻到对应入口即可，不必通读。配置字段的定义、默认值和取值范围看[配置参考](/reference/config/)。
:::

第一个创建成功的账号会自动成为管理员。第一次运行时，你通过 setup 流程创建它：

```text
POST /api/v1/auth/setup
```

完整首次跑通流程见[快速开始](/start/quick-start/)。管理员登录后，在工作台侧栏进入`管理后台`。

## 后台入口速查

| 你想做什么 | 先打开哪里 | 深入看 |
| --- | --- | --- |
| 看全站状态、7 天趋势和服务健康 | `管理后台 -> 概况` | 本页 [概况](#概况) |
| 创建用户、改角色、吊销会话、维护角色档案 | `管理后台 -> 用户` | 本页 [用户和角色档案](#用户和角色档案) |
| 按组设置角色档案和材质数量上限 | `管理后台 -> 用户组` | 本页 [用户和角色档案](#用户和角色档案) |
| 按业务能力限制某个用户 | `管理后台 -> 用户 -> 用户详情 -> 能力封禁` | [能力封禁](/admin/user-bans/) |
| 审核、处理举报、维护公共材质库标签 | `管理后台 -> 材质库` | [公共材质库管理](/admin/texture-library/) |
| 查看或删除 profile 绑定的材质、按 hash 清理 | `管理后台 -> 材质库` | 本页 [材质](#材质) |
| 接入 OIDC / OAuth2 / GitHub / Google / Microsoft / QQ 登录 | `管理后台 -> 外部认证` | [外部登录提供方](/admin/external-auth/) |
| 管理启动器会话转发服务器 | `管理后台 -> Yggdrasil 转发` | 本页 [外部登录和会话转发](#外部登录和会话转发) |
| 改公开 URL、注册开关、token 策略、保留期 | `管理后台 -> 系统设置` | 本页 [系统设置](#系统设置) |
| 查谁做了什么、导出审计 CSV | `管理后台 -> 审计` | [审计与后台任务](/admin/audit-tasks/) |
| 看后台任务失败原因、重试或取消 | `管理后台 -> 任务` | [审计与后台任务](/admin/audit-tasks/) |
| 换材质和头像的存储后端、配公开读取 CORS | `config.toml` 的 `[object_storage]` | [对象存储](/admin/object-storage/) |
| 替换内置 app 或首页 | `config.toml` 的 `[frontend]` | [自定义前端](/admin/custom-frontend/) |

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

我们对管理后台的分工有一个基本判断：**常见的事在后台点几下就行**；批量调整、数据库迁移和灾难恢复走 API 和运维 CLI，不塞进日常页面；危险的事不藏在表单里——签名私钥就没有手改入口，只能通过 `rotate_yggdrasil_signature_key` 这个 action 轮换。如果你觉得后台里某个常用动作"绕"，[开 issue 告诉我们](https://github.com/AsterCommunity/AsterYggdrasil/issues)。

## 概况

先看全站当前状态时，进`管理后台 -> 概况`。

你会在这里看到：

- 总玩家数、角色档案数、材质数量、活跃令牌
- 最近 7 天的活跃用户、活跃玩家、新增材质和 Yggdrasil API 调用量趋势
- 最近的认证、账号和管理事件
- 数据库、Yggdrasil 认证、站点会话、对象存储和材质存储的服务状态

排查"现在到底跑的是哪个版本"时，先看概况里的服务端版本，再到`管理后台 -> 关于`确认。

## 用户和角色档案

用户是站点登录身份，Minecraft profile 是进服身份。一个用户可以拥有多个 profile。

`管理后台 -> 用户` 负责账号层面的日常管理。你可以在这里：

- 新增用户，或用邮箱邀请用户（邀请链接只通过邮件发送）
- 搜索和筛选用户，调整角色、状态和 operator 权限
- 打开用户详情，吊销该用户的会话
- 在用户详情里维护该账号名下的 Minecraft profile 和材质
- 撤销还在待接受状态的邀请

`管理后台 -> 用户组` 按组设置每位成员可拥有的 profile 和材质数量上限。0 表示不限制；重复内容复用不占额度，删除后释放额度。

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

公共材质库的审核、举报和标签管理在`管理后台 -> 材质库`处理，见[公共材质库管理](/admin/texture-library/)。

## 外部登录和会话转发

`管理后台 -> 外部认证` 管理 OIDC/OAuth2/GitHub/Google/Microsoft/QQ 提供方：回调 URL、账号创建方式和信任边界，见[外部登录提供方](/admin/external-auth/)。

`管理后台 -> Yggdrasil 转发` 管理启动器会话转发服务器。这两块都只有管理员能管理，没有对应的 operator scope。

## 系统设置

`管理后台 -> 系统设置` 按业务域分组：Yggdrasil、材质、账号认证、用户、站点、网络、邮件、运行时、审计。改动确认后一次性保存；标了"需要重启"的配置要重启服务才生效。

运行时配置也可以通过 Admin Config API 修改：

```text
GET    /api/v1/admin/config
GET    /api/v1/admin/config/schema
PUT    /api/v1/admin/config/{key}
DELETE /api/v1/admin/config/{key}
POST   /api/v1/admin/config/{key}/action
```

签名私钥不应手动修改。轮换应使用 action：

```text
rotate_yggdrasil_signature_key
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

字段定义、默认值和取值范围见[配置参考](/reference/config/)。

## 审计与后台任务

`管理后台 -> 审计` 查管理操作和协议行为的审计记录，可以筛选并导出 CSV。`管理后台 -> 任务` 看周期维护任务的运行情况，失败任务可以重试或取消。

记录了哪些动作、任务怎么运维，见[审计与后台任务](/admin/audit-tasks/)。

## 管理员日常检查清单

建议定期确认下面几项：

1. `public_site_url` 和 `yggdrasil_public_base_url` 是否仍然指向真实地址；启动器能不能从站点根地址读到 `X-Authlib-Injector-API-Location`
2. `yggdrasil_skin_domains` 是否覆盖所有需要的皮肤域名
3. `yggdrasil_allow_skin_upload` 和 `yggdrasil_allow_cape_upload` 是否符合当前策略
4. `yggdrasil-texture-cleanup` 和 `yggdrasil-storage-consistency-check` 最近一次运行是否正常
5. 邮件是否还能正常发出（邀请、激活和外部登录邮箱确认都依赖它）
6. 审计和任务的保留天数是否符合当前需要
7. 是否有长期失败或卡住的后台任务
8. operator 的 scope 是否仍然符合当前分权
