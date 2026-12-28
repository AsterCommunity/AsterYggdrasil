---
title: "启动器填写"
description: 面向玩家和服主的启动器填写指南，说明 API 地址、ALI、javaagent、登录信息和常见验证点。
---

:::tip[先说结论]
不管启动器界面把这一栏叫什么，填的都是同一个协议根路径：支持 API Location Indication（ALI）的启动器填站点根地址，其余填完整 `/api/yggdrasil` 地址。协议字段细节看 [启动器登录](/integration/launcher-login/) 和 [Yggdrasil API](/integration/yggdrasil-api/)。
:::

## 连接前先准备账号

玩家至少需要：

- 一个站点账号。
- 站点账号密码。
- 账号下已经创建好的 Minecraft profile。

账号和 Minecraft profile 是两个东西：账号管登录，profile 才是进服身份。如果账号下没有 Minecraft profile，启动器可能能登录账号，但没有能进服的 `selectedProfile`。先回站点创建 profile。

## 先拿到公开站点地址

管理员先给玩家一个公开站点地址，例如：

```text
https://skin.example.com
```

对应的 Yggdrasil API 根路径通常是在站点地址后面补上 `/api/yggdrasil`：

```text
https://skin.example.com/api/yggdrasil
```

填法只有两种，判断标准只有一条：启动器支持 API Location Indication（ALI）就填站点根地址。AsterYggdrasil 首页会返回：

```text
X-Authlib-Injector-API-Location: /api/yggdrasil/
```

不支持 ALI 的启动器就填写完整 `/api/yggdrasil` 地址。两种填法的前提相同：地址必须是玩家设备能直接访问的公开地址。启动器报“找不到认证服务器”时，按 [故障排查](/integration/troubleshooting/#启动器找不到认证服务器) 的顺序检查。

## 启动器填写速查

| 启动器能力 | 填写方式 |
| --- | --- |
| 支持 ALI | 填 `https://skin.example.com` |
| 不支持 ALI | 填 `https://skin.example.com/api/yggdrasil` |
| 需要账号 | 填站点账号用户名或邮箱 |
| 允许 profile name 登录 | 管理员开启 `yggdrasil_allow_profile_name_login` 后才可用 |

不同启动器对同一栏的叫法不同，常见叫法包括“认证服务器”、“Yggdrasil API”、“第三方登录”、“authlib-injector 服务器”。名字不影响本质：填的都是同一个协议根路径，区别只在于启动器能不能靠 ALI 自己补全 `/api/yggdrasil`。

## javaagent 写法

如果你直接使用 authlib-injector `javaagent`：

```text
-javaagent:authlib-injector.jar=https://skin.example.com/api/yggdrasil
```

服务端也应保持在线模式：

```properties
online-mode=true
enforce-secure-profile=true
```

如果临时关闭了安全档案验证，请先确认影响范围。排障用的临时配置不应长期保留在生产环境中。

## 上线前用一次真实登录验收

上线前建议用你实际采用的启动器验证：

1. 填入地址后，启动器能完成认证服务器添加；
2. 用站点账号登录成功，启动器拿到 `accessToken`、`clientToken`、`availableProfiles` 和 `selectedProfile`；
3. 选一个 profile 启动游戏，能进服；
4. 进服后皮肤和披风正常显示。

第 2 步失败看 [启动器登录失败](/integration/troubleshooting/#启动器登录失败)；第 3 步失败看 [启动器登录成功但不能进服](/integration/troubleshooting/#启动器登录成功但不能进服)；第 4 步失败看 [皮肤或披风不显示](/integration/troubleshooting/#皮肤或披风不显示)。
