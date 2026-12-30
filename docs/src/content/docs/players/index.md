---
title: "玩家使用"
description: AsterYggdrasil 玩家使用分区首页：账号与 profile 的心智模型、两条材质路线，以及按任务找页面。
---

这个分区写给在 AsterYggdrasil 上玩 Minecraft 的你：注册登录、创建角色（profile）、上传皮肤披风、用启动器进服。不需要按顺序读完，看到哪一块不清楚，直接翻对应任务页，也不需要先读懂 Yggdrasil 协议。

如果你是部署者或服主，建议把普通用户的流程过一遍，再去看 [管理后台](/admin/)。很多接入问题的根因是 profile 没建、公开 URL 配错，或者启动器还在用旧 token。

## 一个心智模型：账号和 profile 是两层身份

登录后先记住一件事：**账号负责登录，进服时用的玩家名和 UUID 挂在 profile 上**，两者不是一回事。一个站点账号下面可以有一个或多个 profile，启动器登录后会看到这些 profile。

第一次使用时，系统还没有任何用户，需要先创建第一个账号：

- 系统还没有任何用户：第一次创建的账号会成为管理员。
- 已经有账号：用用户名或邮箱登录。
- 管理员允许公开注册：新用户可以自己注册。
- 管理员启用了注册激活或密码重置：邮件配置必须能正常投递。

排查"为什么我看不到某个 profile / 材质"时，第一步永远是：先确认自己登录的是哪个账号。profile 的创建、改名和删除见 [玩家身份](/players/profiles/)。

## 两条材质路线

材质有两条使用路线，详见[材质与衣柜](/players/textures/)：

- **衣柜（wardrobe）路线**：先把材质上传到自己的 wardrobe，再把其中一张绑定到某个 profile。适合网页端管理，也适合给同一账号下多个 profile 复用材质。
- **Yggdrasil 直接上传路线**：把材质直接写到目标 profile 上，启动器和兼容工具走这条路线。

## 按任务找页面

| 你想做什么 | 去哪里 |
| --- | --- |
| 创建、改名或删除 Minecraft profile | [玩家身份](/players/profiles/) |
| 上传皮肤披风、管理衣柜、使用公共材质库 | [材质与衣柜](/players/textures/) |
| 用启动器登录、理解 token 行为 | [启动器登录](/integration/launcher-login/) |
| 在启动器里填服务器地址 | [接入总览](/integration/) |
| 登录成功但不能进服、皮肤不显示 | [故障排查](/integration/troubleshooting/) |
| 查一个具体问题的答案 | [常见问题速查](/reference/faq/) |
