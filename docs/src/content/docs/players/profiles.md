---
title: "玩家档案"
description: "玩家视角的 Minecraft profile 管理：创建、改名、删除，与 wardrobe 的分工，以及对应的管理员 API。"
---

:::tip[这一篇讲什么]
你账号下 Minecraft profile 的创建、改名和删除，以及 profile 和 wardrobe 怎么分工。profile 是你进服时的身份：玩家名、UUID 和材质属性都挂在它上面；登录用的仍然是站点账号，两者不是一回事。
:::

AsterYggdrasil 把 profile 单独建模，不混在用户表里，所以一个站点账号可以有多个 Minecraft profile，管理员也能清楚地看到“账号”和“角色身份”之间的关系。

## 创建和列表

管理自己账号下的 profile，走当前用户 API：

```text
GET    /api/v1/me/minecraft-profiles
POST   /api/v1/me/minecraft-profiles
PUT    /api/v1/me/minecraft-profiles/{uuid}/name
GET    /api/v1/me/minecraft-profiles/{uuid}/textures
PUT    /api/v1/me/minecraft-profiles/{uuid}/textures/{skin|cape}
DELETE /api/v1/me/minecraft-profiles/{uuid}/textures/{skin|cape}
DELETE /api/v1/me/minecraft-profiles/{uuid}
```

管理员侧：查全站、按用户查、改名、删材质、删 profile，走管理 API：

```text
GET    /api/v1/admin/minecraft-profiles
GET    /api/v1/admin/minecraft-profiles/{uuid}
PUT    /api/v1/admin/minecraft-profiles/{uuid}/name
GET    /api/v1/admin/users/{user_id}/minecraft-profiles
GET    /api/v1/admin/minecraft-profiles/{uuid}/textures
DELETE /api/v1/admin/minecraft-profiles/{uuid}/textures/{skin|cape}
DELETE /api/v1/admin/minecraft-textures/{hash}
DELETE /api/v1/admin/minecraft-profiles/{uuid}
```

管理员列表支持按 name、uuid、user 相关条件筛选。

## 和 wardrobe 的关系

想在网页端上传并复用材质，先把 skin/cape 传进 wardrobe：

```text
GET    /api/v1/me/wardrobe/textures
POST   /api/v1/me/wardrobe/textures/{skin|cape}
DELETE /api/v1/me/wardrobe/textures/{texture_id}
```

再把其中一张绑定到 profile 的 skin 或 cape 槽位。

这和 Yggdrasil 直接上传不冲突：直接上传把处理后的材质写到指定 profile，是启动器走的路线；wardrobe 是你的个人材质库，适合复用和管理。上传要求、公共材质库和两条路线的完整说明见 [材质与衣柜](/players/textures/)。

## 名称规则

profile name 支持通过 API 受控改名。要换名，走用户或管理员的 rename API。改名后服务端保留原 profile UUID、材质绑定和审计链路；已绑定该 profile 的 Yggdrasil token 会被标记为暂时失效，启动器通过 refresh 获取带有新名称的新 token。

:::caution[不要直接改数据库]
启动器缓存、token、审计、服务端白名单和材质属性都挂着这个名字。绕过 API 直接改数据库，这些地方不会跟着更新。
:::

当前没有名称历史表。

## 删除语义

删除一个 profile 不只是删一行记录，下面这些会一起发生：

- 删除 profile 记录。
- 删除 profile 关联的 texture 记录。
- 按引用计数清理不再被引用的 texture 对象。
- 吊销 selectedProfile 指向该 profile 的 Yggdrasil token。
- 写入 audit log。

如果多个 profile 引用同一材质 hash，删除其中一个 profile 不会误删仍被其他 profile 使用的对象。

## 禁用和封禁

想临时停用一个 profile，当前版本没有这个开关：没有 `profile.disabled` 字段。profile 禁用牵动登录、join、hasJoined、材质读取、管理端展示和审计策略，要由后续统一的封禁系统一起定义。

在封禁系统落地前，想收回一个角色就只能删除，走上面“删除语义”的完整流程；不要加临时禁用字段，也不要绕过删除。
