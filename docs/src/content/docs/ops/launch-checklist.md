---
title: "生产上线检查"
description: "AsterYggdrasil 生产上线检查清单：数据可恢复、公开 URL 与启动器发现、反向代理、密钥、邮件、监控、备份和多实例的最后一轮验收表。"
---

:::tip[这一篇适合什么时候看]
准备把站点对真实玩家开放前，按这页做最后一轮检查。这里不重复每个配置页的细节，只把上线前最容易漏掉的项集中到一张清单里。
:::

## 先看结论

| 检查项 | 通过标准 | 继续看 |
| --- | --- | --- |
| 数据可恢复 | 数据库、`config.toml` 和对象存储三件套已持久化，恢复顺序明确 | [备份与恢复](/ops/backup/) |
| 公开站点地址 | `public_site_url` 是真实 HTTPS 来源 | [站点与跨域](/reference/config/runtime/site/) |
| 启动器发现 | ALI 响应头、metadata、材质 URL 都公网可达，`skinDomains` 覆盖材质 host | 本页[公开 URL 与启动器发现](#2-公开-url-与启动器发现) |
| 反向代理 | HTTPS、trusted proxies、请求体上限对齐，代理不删服务端响应头 | [反向代理](/deploy/reverse-proxy/) |
| 密钥 | `secrets.master_key` 已生成、不是示例值，且和数据库一起备份 | [认证密钥与主密钥](/reference/config/auth/) |
| 邮件 | SMTP 能发通测试邮件；注册激活依赖它 | [邮件](/reference/config/runtime/mail/) |
| 多实例 | cluster 四共享依赖就位，跨实例切换已验收 | [多实例与负载均衡](/deploy/multi-instance/) |
| 监控 | metrics 构建与配置对得上，`/health/metrics` 不暴露公网 | [监控](/ops/monitoring/) |
| 升级 | 从 beta.2 及更早升级的，迁移清单已整个读完 | [升级与版本迁移](/ops/upgrade/) |

## 1. 数据必须能留下来

容器重建、系统重启或升级都不该丢数据。至少持久化：

- 数据库（SQLite 文件或外部数据库实例）
- `config.toml`——里面含自动生成的 `secrets.master_key`，恢复时必须用同一份
- object storage backend（local 目录，或 S3/MinIO 桶）

三件套要作为一组备份和一组恢复：只恢复数据库会出现 missing object，只恢复对象存储会出现 orphan object。备份策略与恢复顺序见[备份与恢复](/ops/backup/)。

## 2. 公开 URL 与启动器发现

AsterYggdrasil 是启动器、Minecraft 客户端和服务端都要访问的认证服务器，公开 URL 是真实承诺：材质 URL 会写进 `textures` property，客户端拿到什么地址就用什么地址加载皮肤。

- `public_site_url` 配成对外真实来源（如 `https://skin.example.com`），材质 URL、邮件和邀请链接都从它派生；在`管理 -> 系统设置`里填写，字段见[站点与跨域](/reference/config/runtime/site/)。**它是必须项**：不配置时注册激活、密码重置、邀请等流程返回 `config.public_site_url_required`。
- `GET /api/yggdrasil` 从公网可达，响应里有 `meta.serverName` 和 `signaturePublickey`。
- 首页 `/` 的 `X-Authlib-Injector-API-Location: /api/yggdrasil/` 响应头原样到达客户端——支持自动发现的启动器只填站点根地址，靠它找到 API。
- `skinDomains` 覆盖材质 URL 的 host（当前 texture URL 的 host 会自动进列表，引入 CDN 或外部材质域名时才需要配 `yggdrasil_skin_domains`）。

## 3. 反向代理与真实客户端 IP

- HTTPS、HTTP 跳转、HSTS 由反代负责；服务端 CSP 等安全响应头不要在代理层覆盖或重复添加
- `[network_trust].trusted_proxies` 列全每一跳代理，否则限流和审计把所有玩家算成代理的 IP
- 代理请求体上限 ≥ 材质上传上限（运行时默认 4 MiB；Nginx 默认 1 MiB 会先把上传挡在代理层）

三套完整示例（Caddy / Nginx / Traefik）和上线后最少验收一次的清单见[反向代理](/deploy/reverse-proxy/)。

## 4. 密钥

- `auth.jwt_secret` 与 `secrets.master_key` 已由首次启动生成；仍是 `config.example.toml` 示例值的实例会被拒绝启动
- 主密钥加密存放在数据库里的 SMTP 密码、签名密钥和外部登录客户端密钥：丢失后这些密钥全部失效，必须和数据库一起备份
- 多实例部署时所有实例使用同一套密钥值

字段规则见[认证密钥与主密钥](/reference/config/auth/)。

## 5. 邮件与账号流程

邀请、注册激活、密码重置都依赖邮件。上线前至少发通一次测试邮件（`管理 -> 系统设置`），确认链接指向的是公开域名；没有配置邮件和 `public_site_url` 时发邀请会被直接拒绝。

## 6. 备份与恢复演练

上线前至少完成一次三件套备份，并且知道恢复顺序；更实际的做法是找测试环境把备份恢复一遍再启动验证。步骤见[备份与恢复](/ops/backup/)。

## 7. 监控与观察点

- 需要 Prometheus 抓取时，确认镜像/构建带 `metrics` feature 且 `[observability.prometheus].enabled = true`——配置写了、构建没编译，启动只留一条 warn
- `/health/metrics` 不直接暴露公网，只允许采集端访问
- 上线后定期看的一致性检查、清理任务和验签状态，清单见[监控](/ops/monitoring/)

## 8. 多实例

只跑一个实例就保持默认 `profile = "single"`。跑多实例时：cluster 四共享依赖就位、负载均衡只挂 readiness 成功的实例、跨实例配置同步已验收，完整契约与验收步骤见[多实例与负载均衡](/deploy/multi-instance/)。

## 9. 最后一轮验收

上线前用真实域名、真实账号、真实客户端跑一遍：

1. `/health` 与 `/health/ready` 都返回 200
2. 用真实启动器只填站点根地址，自动发现并完成一次登录
3. 用真实账号进一次测试服务器，皮肤能加载
4. 上传一张默认上限内的皮肤；调大了上传上限的，再用超限文件确认代理层没拦
5. 用两个不同网络的设备各登录一次，到`管理 -> 审计`看记录的 IP 是各自的公网地址
6. 到`管理 -> 任务`确认没有持续失败的任务

## 上线后第一天重点看什么

- `管理 -> 任务`里 `yggdrasil-storage-consistency-check` 有没有失败记录
- `yggdrasil-texture-cleanup` 的删除数量是否异常增大
- 错误日志里是否持续出现同类 4xx / 5xx，429 是否集中在启动器登录
- 邮件 outbox 有没有持续失败的投递
- 审计和任务的保留天数是否符合当前需要

这些观察点汇总在[监控](/ops/monitoring/)；管理员日常检查项见[管理后台](/admin/#管理员日常检查清单)。
