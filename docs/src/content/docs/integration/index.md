---
title: "接入总览"
description: AsterYggdrasil 接入分区总览：启动器填写、登录协议、Yggdrasil API、session 转发和故障排查的入口。
---

:::tip[这一分区讲什么]
这一分区面向把 AsterYggdrasil 接进真实环境的人：想在启动器里填对地址的玩家和服主、想对齐登录协议的启动器作者、想统一进服验证的服务端集成者。只想最快跑通登录，直接去 [启动器填写](/integration/launcher-setup/)；已经碰到故障，按现象查 [故障排查](/integration/troubleshooting/)。
:::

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

## 分区导航

按任务分流：对上你要做的事就直接进对应页面，不必按顺序通读这一分区。

| 你想做什么 | 去哪里 |
| --- | --- |
| 在启动器里填地址、检查登录 | [启动器填写](/integration/launcher-setup/) |
| 理解登录流程、token 生命周期、进服验证 | [启动器登录](/integration/launcher-login/) |
| 查协议端点的请求和响应 | [Yggdrasil API](/integration/yggdrasil-api/) |
| 搭建或使用 session 转发、材质转发 | [Yggdrasil 转发](/integration/yggdrasil-forwarding/) |
| 登录失败、进服失败、皮肤不显示、验签失败 | [故障排查](/integration/troubleshooting/) |
