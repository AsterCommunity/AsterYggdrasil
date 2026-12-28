---
title: "玩家使用"
description: AsterYggdrasil 玩家使用总览：站点账号与 Minecraft profile 的关系、两条材质路线，以及玩家常见任务的入口。
---

这一页是玩家分区的入口。阅读完整个 Yggdrasil 协议不是前置条件；先理解账号、角色名、皮肤和启动器登录分别在哪里发挥作用即可。

如果你是部署者或服主，建议也先看一遍普通用户流程。许多接入问题来自 profile 未创建、公开 URL 未正确配置，或启动器仍在使用旧 token。

## 站点账号和 Minecraft profile

AsterYggdrasil 使用站点账号作为登录身份。第一次运行时，系统还没有用户，需要先创建第一个管理员账号。

常见情况：

- 系统还没有任何用户：第一次创建的账号会成为管理员。
- 已经有账号：用用户名或邮箱登录。
- 管理员允许公开注册：新用户可以自己注册。
- 管理员启用了注册激活或密码重置：邮件配置必须能正常投递。

站点账号不是 Minecraft profile。一个站点账号下面可以有一个或多个 Minecraft profile，启动器登录后会看到这些 profile。

## 两条材质路线

材质有两条使用路线，详见[材质与衣柜](/players/textures/)：

- **衣柜（wardrobe）路线**：先把材质上传到自己的 wardrobe，再把其中一张绑定到某个 profile。适合网页端管理，也适合给同一账号下多个 profile 复用材质。
- **Yggdrasil 直接上传路线**：把材质直接写到目标 profile 上，启动器和兼容工具走这条路线。

## 玩家常见任务

| 你想做什么 | 去哪里 |
| --- | --- |
| 创建、改名或删除 Minecraft profile | [玩家档案](/players/profiles/) |
| 上传皮肤披风、管理衣柜、使用公共材质库 | [材质与衣柜](/players/textures/) |
| 用启动器登录、理解 token 行为 | [启动器登录](/integration/launcher-login/) |
| 在启动器里填服务器地址 | [接入总览](/integration/) |
| 登录成功但不能进服、皮肤不显示 | [故障排查](/integration/troubleshooting/) |
| 查一个具体问题的答案 | [常见问题速查](/reference/faq/) |
