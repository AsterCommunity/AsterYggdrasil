---
title: "术语表"
description: "AsterYggdrasil 术语表：站点账号、Minecraft profile、wardrobe、材质 hash、library_status、operator scope、主密钥等核心概念的定义与权威页入口。"
---

这页解释 AsterYggdrasil 文档里反复出现的词。遇到不熟悉的概念，先来这里确认含义，再跳到对应配置或流程页；不需要从头读完。你不需要背下这些词——每个词条都带权威页链接，查到就走。

## 身份与协议

| 术语 | 解释 | 相关文档 |
| --- | --- | --- |
| 站点账号 | 登录网站和启动器认证的身份。账号负责登录，不直接是进服身份；一个账号可以拥有多个 Minecraft profile。 | [玩家使用](/players/) |
| Minecraft profile | 进服身份：玩家名、UUID 和材质属性都挂在它上面。profile 独立建模，不混在账号表里，所以账号和角色能分清楚。 | [玩家身份](/players/profiles/) |
| profile name | 进服时显示的角色名。支持受控改名：UUID、材质绑定和审计链路保持不变，旧 Yggdrasil token 临时失效，启动器 refresh 后拿到新名。 | [玩家身份](/players/profiles/) |
| UUID | profile 创建时生成的固定标识。改名、换材质都不会变，启动器和服务端用它指认角色。 | [玩家身份](/players/profiles/) |
| Yggdrasil 协议 | Minecraft 启动器、authlib-injector 和服务端使用的认证协议。本站协议根路径是 `/api/yggdrasil`，字段、状态码和错误体按 authlib-injector 规范返回，不套站点 API 的统一 envelope。 | [Yggdrasil API](/integration/yggdrasil-api/) |
| authlib-injector | 让 Minecraft 客户端接入第三方认证服务器的注入器。AsterYggdrasil 的协议端点按它的规范实现。 | [接入总览](/integration/) |
| API Location Indication（ALI） | 站点首页返回的响应头 `X-Authlib-Injector-API-Location: /api/yggdrasil/`。支持 ALI 的启动器只填站点根地址，就能自动发现真正的协议根路径。 | [Yggdrasil API](/integration/yggdrasil-api/) |
| metadata | `GET /api/yggdrasil` 返回的能力发现文档：服务名、feature 开关、`skinDomains` 和 `signaturePublickey`。签名密钥轮换后，客户端要重新获取 metadata，否则验签会失败。 | [Yggdrasil API](/integration/yggdrasil-api/) |
| skinDomains | metadata 里的材质 URL 域名白名单。authlib-injector 校验材质 URL 的 host 是否在名单内；服务端自动包含 Mojang 官方域名和当前有效材质 URL 的 host，额外 CDN 域名才需要配 `yggdrasil_skin_domains`。 | [Yggdrasil 协议配置](/reference/config/runtime/yggdrasil/) |

## 材质

| 术语 | 解释 | 相关文档 |
| --- | --- | --- |
| skin / cape | 皮肤和披风，两种材质类型。skin 画布为 `64x32` 或 `64x64` 的整数倍；cape 为 `64x32` 的整数倍，旧式 `22x17` 上传时自动补透明到标准画布。 | [材质与衣柜](/players/textures/) |
| 材质 hash | 处理后 PNG 内容计算的 SHA-256，作为公开读取 URL 的最后一段：`/api/yggdrasil/textures/{hash}`。重新上传处理后完全一致的图片，会稳定命中同一个 hash。 | [材质处理机制](/reference/textures/) |
| wardrobe（衣柜） | 用户自己的材质库。先上传到衣柜，再绑定到 profile 的 skin/cape 槽位；也可以从公共材质库复制进来。启动器直接上传则绕过衣柜，写到指定 profile。 | [材质与衣柜](/players/textures/) |
| 公共材质库 | wardrobe 之上的发布层。提交即发布意图，没有单独的"公开"开关，是否公开由审核结果决定；其他登录用户可以复制和举报。 | [公共材质库管理](/admin/texture-library/) |
| 审核轮次（round） | 每次提交公共材质库生成的一条记录。审核决定落在轮次上而不是材质本身：同一材质多次提交，每次都有独立的审核结果。 | [公共材质库管理](/admin/texture-library/#审核轮次) |
| library_status | 材质的公共库状态，取值 `private` / `pending_review` / `published` / `rejected`。下架会把已发布材质移回 `private` 并释放全部 profile 绑定。 | [公共材质库管理](/admin/texture-library/#审核轮次) |

## 配置与安全

| 术语 | 解释 | 相关文档 |
| --- | --- | --- |
| 静态配置 | `config.toml` 与 `ASTER__` 环境变量。决定服务怎么启动：监听地址、数据库、缓存、对象存储、限流、部署形态；改完要重启。 | [配置参考](/reference/config/) |
| 运行时配置 | `system_config` 表里的全站规则，管理后台或 Admin Config API 修改，保存即生效，不用重启。 | [运行时配置总览](/reference/config/runtime/) |
| 签名密钥（轮换） | 给 profile properties（`hasJoined`、`profile/{uuid}?unsigned=false`）签名的 RSA 密钥对，公钥经 metadata 发布。不能手改，只能走 `rotate_yggdrasil_signature_key` action 轮换。 | [Yggdrasil 协议配置](/reference/config/runtime/yggdrasil/#签名密钥) |
| 密封存储（sealed） | 敏感配置的落库方式：SMTP 密码、签名私钥等用主密钥加密存放，管理 API 只报告是否已设置，不回显值。 | [认证密钥与主密钥](/reference/config/auth/#敏感配置) |
| 主密钥（master key） | `[secrets] master_key`，加密数据库里的密钥（SMTP 密码、签名私钥、外部登录 client secret）。首次启动自动生成；同一数据库的所有实例必须用同一把，丢了这些密钥随之失效。 | [认证密钥与主密钥](/reference/config/auth/#主密钥) |
| GCRA 限流 | 访问限流的阈值语义：桶满前放行 `burst_size` 个请求，之后每 `seconds_per_request` 秒放行一个，按客户端 IP 计数。限流默认开启。 | [访问限流](/reference/config/rate-limit/) |
| operator scope | 分权角色 `operator` 被授予的后台区域：`overview`、`users`、`profiles`、`texture_library`、`audit`、`tasks`。没有对应 scope，就看不到对应管理入口，API 也会被拒绝。 | [管理后台](/admin/) |
| 能力封禁（capability ban） | 按"用户 + scope"限制具体玩家能力（进服、材质上传、profile 管理、公共库交互），账号、会话和站点登录不受影响。它不是账号禁用。 | [能力封禁](/admin/user-bans/) |

## 运维

| 术语 | 解释 | 相关文档 |
| --- | --- | --- |
| 邮件 outbox | 发件先落库、再由后台循环投递的持久化队列。SMTP 配好后按 `mail_outbox_dispatch_interval_secs` 轮询派发，记录按 `mail_outbox_retention_days` 保留。 | [后台任务与维护](/reference/config/runtime/operations/) |
| 审计日志 | 记录管理员操作和 Yggdrasil 协议关键行为（登录、进服、材质、签名轮换），管理后台可筛选、导出 CSV。token 和私钥不落明文。 | [审计与后台任务](/admin/audit-tasks/) |
| 后台任务 | 周期维护和异步工作走 Forge 任务队列，`管理后台 -> 任务` 可看状态、重试、取消。任务带 lease/claim，多实例不会重复执行。 | [审计与后台任务](/admin/audit-tasks/) |
| 维护任务 | 两个 Yggdrasil 专属周期任务：`yggdrasil-texture-cleanup` 清理没有数据库引用的孤儿对象，`yggdrasil-storage-consistency-check` 检查记录与对象是否一致。 | [审计与后台任务](/admin/audit-tasks/) |
| 对象存储（object storage） | 处理后 PNG 材质和上传头像的落点，`local`、`s3`、`minio` 三种 backend；S3/MinIO 只做服务端 streaming 上传，不提供客户端 presigned 上传。 | [对象存储](/admin/object-storage/) |
| 运维 CLI | 同一个二进制里的子命令：`serve`（启动角色）、`hash-password`（离线生成密码哈希）、`version`（构建信息）、`database-migrate`（跨数据库迁移）。 | [运维 CLI](/ops/cli/) |
| 健康探针 | `/health` 看存活，`/health/ready` 看就绪。编排器用就绪探针决定流量摘除；两个探针的返回语义见 [运行架构](/reference/runtime-architecture/)。 | [运行架构](/reference/runtime-architecture/) |
