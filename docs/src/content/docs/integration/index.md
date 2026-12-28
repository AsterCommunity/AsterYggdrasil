---
title: "接入总览"
description: AsterYggdrasil 接入分区总览：启动器填写、登录协议、Yggdrasil API、session 转发和故障排查的入口。
---

这一分区面向把 AsterYggdrasil 接进真实环境的读者：玩家、服主、启动器作者和服务端集成者。

## 协议根路径

启动器通常需要填写协议根路径：

```text
https://你的域名/api/yggdrasil
```

支持 API Location Indication 的启动器也可以只填站点根地址，首页会返回：

```text
X-Authlib-Injector-API-Location: /api/yggdrasil/
```

## 分区导航

| 你想做什么 | 去哪里 |
| --- | --- |
| 在启动器里填地址、检查登录 | [启动器填写](/integration/launcher-setup/) |
| 理解登录流程、token 生命周期、进服验证 | [启动器登录](/integration/launcher-login/) |
| 查协议端点的请求和响应 | [Yggdrasil API](/integration/yggdrasil-api/) |
| 搭建或使用 session 转发、材质转发 | [Yggdrasil 转发](/integration/yggdrasil-forwarding/) |
| 登录失败、进服失败、皮肤不显示、验签失败 | [故障排查](/integration/troubleshooting/) |
