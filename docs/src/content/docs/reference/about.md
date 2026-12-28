---
title: "关于 AsterYggdrasil"
description: AsterYggdrasil 解决什么问题、适合谁、不适合谁、许可与 beta 现状，以及部署前应该知道的边界。
---

:::tip[这一页没有教你怎么操作]
这一篇更像作者自述。

想先把服务跑起来，直接去 [快速开始](/start/quick-start/)，这页帮不了你。想判断这个项目现在能不能交给你的服、哪些地方还嫩着，往下看。
:::

## 它解决什么问题

给玩家发账号、皮肤和披风这件事，摆在服主面前的通常只有两条路：把玩家身份交给第三方皮肤站，或者自己拼一套 PHP 皮肤站加一堆临时脚本。前一条把玩家数据和材质文件放到别人手里；后一条的维护成本迟早把人耗干。

我写 AsterYggdrasil，是想给第三条路：一个自托管的 Minecraft 皮肤站和 Yggdrasil/authlib-injector 认证服务器。账号登录、玩家档案、皮肤/披风材质、启动器认证、服务端进服验证，全部收进你自己的服务里——数据库、材质文件、签名密钥都在你手上。

它已经不是空壳。当前代码里真实存在的有：

- 站点账号的注册、登录、刷新、退出和管理员初始化。
- `/api/yggdrasil` 协议根路径，包含 metadata、authserver、sessionserver、profile lookup 和公开材质读取。
- Minecraft profile 独立建模，一个站点账号可以拥有多个 profile。
- skin/cape 上传、PNG 重编码、旧式 cape 兼容、hash 公开读取和 local/S3/MinIO 对象存储。
- wardrobe 和公共材质库，支持提交、审核、标签、复制、举报和下架。
- 分权 operator 和图形验证码策略。
- 运行时配置、签名密钥轮换、审计日志和周期维护任务。

这些能力是后端真实存在的，不是路线图上的愿望。这份文档也按这个边界写：没落地的能力不会写成可用的功能。

## 适合谁

如果你在运营 authlib-injector 或离线登录生态下的 Minecraft 服务器，想让玩家有自己的账号、角色名、皮肤和披风，AsterYggdrasil 可能适合你。

如果你不想把玩家身份和材质托管在不受控的平台上，希望自己掌握数据库、材质文件、签名密钥和备份，AsterYggdrasil 可能适合你。

如果你在做自己的皮肤站、启动器或服务器面板，需要一个 Rust 后端当 Yggdrasil 协议的二开起点，AsterYggdrasil 可能适合你。

如果你想要单一二进制直接部署，不想维护 PHP 运行环境、Web 服务器插件和一堆扩展依赖，AsterYggdrasil 可能适合你。

这几个“可能”是故意写的。皮肤站很贴近每个服的运营习惯，部署起来试一次，比读十页介绍都更诚实。

## 不适合谁

如果你需要一个打磨完整的商业级运营后台，又不打算自己做上线前验证，当前版本还不能当最终产品交给你。产品前端已经覆盖账号、profile、wardrobe、公共材质库和管理后台核心流程——但它是 beta，这是现状，不是谦虚。

如果你需要多主高可用、复杂封禁系统或完整的商业运营后台，现在的版本承担不了这些场景。对象存储支持 local、S3 和 MinIO，材质和上传头像走同一个 backend；S3/MinIO 只做服务端 streaming 上传，不支持客户端 presigned 上传。

如果你的目标是运行 Mojang 官方在线模式服务器，这个项目不面向这个场景：它只做自建 Yggdrasil/authlib-injector 接入。

承认这些边界很重要。皮肤站承诺太多，最后受伤的是玩家的数据。

## 双许可，没有付费版

许可先说清楚：MIT / Apache-2.0 双许可，没有付费版，也没有功能墙——所有能力都随开源仓库发布。想评估就 fork 下来自己跑，想改就改。

我不想让一个皮肤站项目只有在我手里才算活着。它是因为“自己拼皮肤站太耗人”才诞生的；如果有一天别的服主也遇到同样的耗干，我希望他不需要从零开始。

## 现在的边界

玩家档案名支持受控改名。要换名，必须走用户或管理员 API；服务端会保留 UUID、材质绑定和审计链路，并临时失效相关 Yggdrasil token。不要直接改数据库——启动器缓存、token、服务端白名单和材质签名会出现不一致。

材质上传只接受 PNG。服务端会重编码为安全 PNG，并以处理后的内容计算 hash。你上传的原始文件不会长期保存。

公开材质 URL 必须是客户端能访问的绝对 URL。生产部署时应配置 `public_site_url` 或 `yggdrasil_public_base_url`；公开读对象存储/CDN 可以额外配置 `yggdrasil_texture_public_base_url`（直链绕过服务器：撤回/可见性/审核对桶上的内容不再生效）。如果缺少可用公开 URL，profile textures 响应会因为无法生成公网 URL 而失败。

签名私钥不应手动写入数据库。生产环境应通过管理端 config action 轮换，让服务端生成并维护成对的 RSA 私钥和公钥。

## 从哪里开始

- 想先跑起来：看 [快速开始](/start/quick-start/)。
- 想知道普通用户怎么用：看 [用户手册](/players/)。
- 想接启动器或服务端：看 [Yggdrasil API](/integration/yggdrasil-api/) 和 [启动器登录](/integration/launcher-login/)。
- 想上线部署：看 [Docker 部署](/deploy/docker/)。
