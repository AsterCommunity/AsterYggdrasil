---
title: "接入总览"
description: AsterYggdrasil 接入分区总览：启动器填写、登录协议、Yggdrasil API、session 转发和故障排查的入口。
---

欢迎来到接入分区。

这一分区是给**要把 AsterYggdrasil 接进真实环境的人**看的——玩家和服主要在启动器里填对地址，启动器作者要对齐登录协议，服务端集成者要统一进服验证。不需要按顺序读完，看到哪一块不清楚，直接翻对应任务页。

只想最快跑通登录，直接去 [启动器填写](/integration/launcher-setup/)；已经碰到故障，按现象查 [故障排查](/integration/troubleshooting/)。

## 我们对"接得上"的定义

AsterYggdrasil 不追求兼容每一种历史填法，接入层只维护一套协议事实：

- **地址只有一种语义** —— 不管启动器界面把这一栏叫什么，填的都是同一个协议根路径；支持 ALI 的启动器可以只填站点根地址，其余填完整 `/api/yggdrasil` 地址
- **协议按 authlib-injector 规范走** —— 协议端点不返回项目管理 API 的统一 envelope，字段、状态码和错误体都对齐规范
- **失败时有明确的信号** —— 协议错误体带 `error` 和 `errorMessage`，按现象查 [故障排查](/integration/troubleshooting/) 能定位到具体环节

## 一个心智模型：账号和 profile

接入前先记住一件事：**账号管登录，profile 管进服**。

- 站点账号：登录网站和启动器认证的身份，一个账号可以拥有多个 Minecraft profile
- Minecraft profile：进服时看到的玩家身份，带 profile name、UUID 和材质属性

排查"为什么能登录账号却进不了服"时，第一步永远是：先确认账号下有没有 Minecraft profile。详见 [启动器登录](/integration/launcher-login/)。

## 按任务找页面

| 你想做什么 | 去哪里 |
| --- | --- |
| 在启动器里填地址、检查登录 | [启动器填写](/integration/launcher-setup/) |
| 理解登录流程、token 生命周期、进服验证 | [启动器登录](/integration/launcher-login/) |
| 查协议端点的请求和响应 | [Yggdrasil API](/integration/yggdrasil-api/) |
| 搭建或使用 session 转发、材质转发 | [Yggdrasil 转发](/integration/yggdrasil-forwarding/) |
| 登录失败、进服失败、皮肤不显示、验签失败 | [故障排查](/integration/troubleshooting/) |

## 协议根路径

启动器通常需要填写协议根路径：

```text
https://你的域名/api/yggdrasil
```

支持 API Location Indication 的启动器也可以只填站点根地址，首页会返回：

```text
X-Authlib-Injector-API-Location: /api/yggdrasil/
```

拿不准你的启动器支持哪一种填法，看 [启动器填写](/integration/launcher-setup/) 的速查表。
