---
title: "常见问题速查"
description: AsterYggdrasil 常见问题速查，覆盖账号、profile、启动器、材质、部署和当前功能边界。
---

这页不是完整排障手册，只负责把常见问题一次讲清。正在排查具体故障时，先按现象查 [故障排查](/integration/troubleshooting/)，会比从头翻这页更快。

## AsterYggdrasil 是正版在线模式替代品吗？

不是。它只做自建 Yggdrasil/authlib-injector 接入：托管你自己的站点账号、Minecraft profile 和材质。Mojang 官方在线模式服务器不在这个项目的目标里。

## 站点账号和 Minecraft profile 是什么关系？

一句话：账号管登录，profile 管进服。

站点账号负责登录网站和启动器认证；Minecraft profile 是进服时看到的玩家身份，带 profile name、UUID 和材质属性。一个站点账号可以拥有多个 Minecraft profile。

## 能不能改 profile name？

可以，但只能走用户或管理员 API。受控改名会保留 UUID、材质绑定和审计链路，并临时失效已绑定该 profile 的 Yggdrasil token。

不要直接改数据库。

## 删除 profile 会发生什么？

删的是一整条链，不是一行记录：

- profile 记录。
- 绑定到 profile 的材质记录。
- 不再被引用的材质对象。
- 指向该 profile 的 Yggdrasil token。
- 审计日志。

## 为什么皮肤 URL 必须是公网绝对地址？

因为读这个 URL 的不是你的应用，是 Minecraft 客户端和服务端。它们运行在应用进程之外，只能访问 `textures` property 里的 URL，所以这个 URL 必须能从客户端机器访问。

本机测试可以先跳过，生产部署必须配置 `public_site_url` 或 `yggdrasil_public_base_url`。如果已上传材质由公开读的对象存储或 CDN 直接分发，可以额外配置 `yggdrasil_texture_public_base_url`——注意直链绕过服务器，撤回/可见性/审核对桶上的内容不再生效，需要源站级撤回的部署不要配置。

## `skinDomains` 是干什么的？

authlib-injector 的材质域名白名单。它会检查材质 URL 的 host 是否在 metadata `skinDomains` 里；AsterYggdrasil 自动包含有效材质 URL 的 host，所以只有额外 CDN 或外部材质域名才需要配置 `yggdrasil_skin_domains`。

## S3 或 MinIO 能用吗？

能。`local`、`s3` 和 `minio` 都是可用 object storage backend。注意 S3/MinIO 只做服务端 streaming 上传，不提供客户端 presigned 上传。

## 能不能直接删材质文件？

不建议。材质对象和数据库记录通过 hash 与引用计数关联，直接删 storage 文件会导致公开读取 404 和一致性检查失败。

删除 profile、解绑材质或删除 hash 时都应该走 API。

## 签名 key 轮换后要重登吗？

通常不需要。签名是在生成 profile properties 时才计算的，不存进 token。轮换后客户端或服务端可能需要重新获取一次 `/api/yggdrasil` metadata，拿到新的 `signaturePublickey`。

## 启动器能登录但没有角色怎么办？

先登录站点创建 profile，再让启动器重新登录。启动器能登录说明账号本身没问题，没有角色只是因为账号下还没有 Minecraft profile。

## 我应该先看哪篇？

按你手头的任务走：

- 第一次运行：[快速开始](/start/quick-start/)
- 玩家日常操作：[用户手册](/players/)
- 启动器填服务器地址：[启动器填写](/integration/launcher-setup/)
- 准备上生产：[部署总览](/deploy/)
- 出问题了：[故障排查](/integration/troubleshooting/)
