---
title: "运行架构"
description: "AsterYggdrasil 运行架构：一个进程里有什么、请求怎么流、后台在跑什么、多实例怎么协同、关闭时发生什么，以及运维观察点。"
---

:::tip[这一篇讲什么]
这一页解释 AsterYggdrasil 跑起来以后各部分怎么协作，写给部署者和管理员：排障时知道该看哪个环节、扩容前知道多实例靠什么协同、升级前知道关闭时会发生什么。它不是源码导览；开发者文档另有 [架构总览](https://yggdrasil.docs.astercosm.com/developer/architecture/)（英文版 /developer/en/architecture/），改代码前读那份。
:::

## 一分钟的版本

- AsterYggdrasil 是单服务交付：站点前端、管理后台、站点 API（`/api/v1`）和 Yggdrasil 协议 API（`/api/yggdrasil`）都由同一个进程提供。`serve` 子命令可以把进程拆成 `api` 和 `worker` 两种角色，见[运维 CLI](/ops/cli/)。
- 元数据在数据库里（默认 SQLite，可接 PostgreSQL/MySQL），材质文件在对象存储里（local/S3/MinIO）。数据库不存材质字节，对象存储不懂权限。
- 配置分两类：启动前决定的 `config.toml` / `ASTER__` 环境变量，和管理后台热更的运行时配置（`system_config` 表）。
- 协议端点和站点 API 同进程、不同错误格式：协议端点按 authlib-injector 规范返回，不套 envelope。
- 多实例（`deployment.profile = "cluster"`）靠共享 PostgreSQL/MySQL、Redis、S3/MinIO 加 Forge 的 lease/claim 协调，没有产品级主从分支。

## 一个进程里有什么

```mermaid
flowchart TB
  Browser["浏览器 / 管理后台"]
  Launcher["启动器 / authlib-injector"]
  McServer["Minecraft 服务端"]
  Proxy["反向代理<br/>HTTPS / trusted proxies"]

  subgraph Process["aster_yggdrasil 进程"]
    Listener["HTTP worker（actix）<br/>/api/v1 · /api/yggdrasil · /health · 前端资源"]
    Services["服务层<br/>auth / user / texture / yggdrasil / ops / mail"]
    TaskQueue["Forge 任务队列<br/>dispatch + lane 并发"]
    Outbox["邮件 outbox<br/>派发循环"]
    AuditBuf["审计缓冲<br/>异步排空"]
    Metrics["metrics provider<br/>Prometheus / OTLP"]
  end

  subgraph Data["数据库（SQLite / PostgreSQL / MySQL）"]
    Writer["writer 连接池<br/>事务与写入"]
    Reader["reader 连接池<br/>纯读投影"]
    Tables["system_config · 任务 · outbox · 审计 · 档案 · 材质记录"]
  end

  Storage["对象存储<br/>local / S3 / MinIO<br/>材质 PNG 与头像"]
  Cache["缓存后端<br/>memory / Redis"]
  Sync["config sync<br/>Redis reload hint（cluster）"]

  Browser --> Proxy
  Launcher --> Proxy
  McServer --> Proxy
  Proxy --> Listener
  Listener --> Services
  Services --> Writer
  Services --> Reader
  Services --> Cache
  Services --> Storage
  TaskQueue --> Services
  Outbox --> Tables
  AuditBuf --> Tables
  Writer --> Tables
  Reader --> Tables
  Sync -.-> Services
```

进程内的常驻部分：

| 组件 | 干什么 | 相关键/入口 |
| --- | --- | --- |
| HTTP worker | 站点 API、协议端点、健康探针、前端资源都在同一监听上 | `[server] workers`（默认按 CPU 数） |
| 数据库双池 | 写事务走 writer；列表、详情等纯读走 reader。PostgreSQL/MySQL 与内存 SQLite 下 reader 就是写池本身；文件 SQLite 下是同一文件上的独立只读 WAL 池。**不存在副本，没有复制延迟** | `[database] pool_size` |
| 缓存后端 | 热点读的可重建投影；不是权限或一致性的权威来源 | `[cache] backend`（memory/Redis） |
| Forge 任务队列 | 周期维护与用户可见异步任务统一走这里，不另起调度器 | `[operations]` 派发间隔与并发 |
| 邮件 outbox | 发件先落库，再由派发循环投递，失败可重试 | `mail_outbox_dispatch_interval_secs`（默认 5 秒） |
| 审计缓冲 | 管理操作和协议关键行为先入缓冲，异步写库 | 保留期见[审计配置](/reference/config/runtime/audit/) |
| config sync 订阅 | cluster 下接收 Redis reload hint，重载运行时配置 | `[config_sync]` |
| metrics provider | Prometheus 拉取或 OTLP 推送，都按构建 feature 门控 | `[observability]` |

## 请求怎么流

```mermaid
flowchart LR
  Client["启动器 / 浏览器 / 服务端"] --> Proxy["反向代理"]
  Proxy --> Listener["HTTP worker"]
  Listener --> Limit["按 IP 限流<br/>四档，先于认证"]
  Limit --> Auth["认证<br/>站点 JWT 会话 / 启动器 bearer token"]
  Auth --> Route{"路由树"}
  Route -->|"/api/v1"| Envelope["站点服务<br/>统一 envelope"]
  Route -->|"/api/yggdrasil"| Protocol["协议服务<br/>authlib-injector 格式"]
  Envelope --> Repo["writer / reader"]
  Protocol --> Repo
  Repo --> DB[("数据库")]
  Envelope --> Store[("对象存储")]
```

普通站点请求的顺序：

1. 反向代理把请求转给服务；直连对端在 `network_trust.trusted_proxies` 内时才采信 `X-Forwarded-For`，否则按对端地址计。
2. 限流中间件按客户端 IP 分档扣桶（`auth`、`yggdrasil_auth`、`public`、`api` 四档），限流先于认证执行。被拒的请求返回 429 和 `Retry-After`。
3. 认证解析凭据：浏览器走 JWT 会话（cookie + CSRF），启动器走协议侧 bearer token。角色、operator scope、邮箱状态都不进 token，每请求从数据库现查，变更立即生效。
4. `/api/v1` 走服务层和统一 envelope；`/api/yggdrasil` 走协议服务，错误由独立的协议映射层按规范返回。
5. 数据库访问按用途分池：决定写入的读取在写事务内部完成（先锁行再复查），纯读走 reader。
6. 材质字节、预览图和 metrics 文本不走 JSON envelope，直接流式返回。

## 后台在跑什么

周期维护和异步工作都在 Forge 任务队列上，`管理后台 -> 任务` 可以看状态、重试、取消（运维细节见[审计与后台任务](/admin/audit-tasks/)）：

```text
system-health-check
com.astercosm.forge.auth.upkeep
com.astercosm.forge.auth.external.upkeep
yggdrasil-storage-consistency-check
yggdrasil-texture-cleanup
com.astercosm.forge.audit.upkeep
com.astercosm.forge.mail.upkeep
com.astercosm.forge.tasks.upkeep
```

四类常驻后台工作的分工：

| 后台工作 | 节律 | 说明 |
| --- | --- | --- |
| 任务派发循环 | 每 `background_task_dispatch_interval_secs`（默认 5 秒）醒一次，空闲退避到 60 秒 | 每个 lane 同时跑 `background_task_max_concurrency`（默认 4）个任务，单进程与整个集群同一上限 |
| 邮件 outbox 派发 | 每 `mail_outbox_dispatch_interval_secs`（默认 5 秒） | 投递成功/失败状态落库，记录按保留期清理 |
| 审计排空 | 异步缓冲，写满或定时落库 | 排空失败会告警进日志；审计写入器健康纳入健康检查 |
| 维护清扫 | 每 `maintenance_cleanup_interval_secs`（默认 1 小时） | 审计、outbox、已结束任务的清理都是 Forge upkeep 任务，保留天数各自有键 |

材质相关的两个专属任务是排障重点：`yggdrasil-texture-cleanup` 删孤儿对象，`yggdrasil-storage-consistency-check` 查记录与对象是否一致。哪个都不要手工替代——直接删 storage 文件会让一致性检查失败。

## 多实例时怎么协同

`deployment.profile = "cluster"` 表示多个完整实例同时服务，不存在主从分工：每个实例都有 HTTP、任务消费和全部能力。启动时逐条检查四个共享依赖，缺任何一个拒绝启动：

- PostgreSQL/MySQL 数据库（SQLite 不支持 cluster）
- `cache.backend = "redis"`
- `config_sync.backend = "redis"`
- `object_storage.backend = "s3"` 或 `"minio"`

协调机制只有两条，都靠数据库和 Redis 这两个权威面：

- **任务 lease/claim**：周期维护、邮件 outbox、审计清理和材质一致性检查都带全局副作用，Forge 的 lease/claim 保证同一时刻只有一个实例执行，不需要产品级主从分支。
- **config sync reload hint**：管理员改配置后，Redis pub/sub 通知其他实例"哪些 key 变了"。通知只携带 key 名不带值，收到 hint 的实例自己从数据库重载完整快照。进程级 runtime ID 用于忽略本进程发出的回声。

配置同步的字段与迁移说明见[部署形态与配置同步](/reference/config/deployment/)；形态选择见[部署方式选择](/start/choose-deployment/)。

## 关闭时发生什么

收到停止信号后，进程分两段收尾，预算都在 `[worker]`：

1. **排空在途请求**（`drain_timeout_secs`，默认 20 秒）：不再接新请求，已接的 HTTP 请求继续完成。就绪探针在排空开始时转为 503，编排器会把实例摘出轮转；存活探针保持 200。
2. **给后台任务收尾**（`cancellation_timeout_secs`，默认 5 秒）：跑着的任务争取在预算内结束；到点未结束的任务被中止，后续按任务状态重试即可。

两段预算之和不得超过 24 小时，否则拒绝启动。单实例平时不用动这两个值；编排器的停止宽限期应覆盖两段之和，否则收尾会被强制切断。

`serve api` / `serve worker` 拆分部署时，api 进程不领取任务，worker 进程只回答健康探针——两段预算对两种角色同样生效。

## 观察点

| 观察点 | 看什么 | 语义 |
| --- | --- | --- |
| `GET /health` | 存活 | 进程角色存活即 200；初始化、排空中或本地任务 worker 停止时 503 |
| `GET /health/ready` | 就绪 | 数据库与缓存检查通过才 200；数据库不可用或缓存不健康时 503（单实例部署允许缓存降级回退 memory，cluster 不允许）。503 响应带稳定错误码（`database.error` / `runtime.unavailable`，标 retryable），编排器可以直接按它摘流量 |
| `GET /health/metrics` | Prometheus 抓取 | 需要 `--features metrics` 构建；可加 Basic 认证（见[可观测性](/reference/config/observability/)） |
| `管理后台 -> 概况` | 服务健康摘要 | 数据库、Yggdrasil 认证、会话、对象存储、材质存储的服务状态 |
| `管理后台 -> 任务` | 后台任务 | 周期任务有没有在跑、失败原因、重试记录 |
| `管理后台 -> 审计` | 管理与协议行为 | 谁对什么做了什么；可筛选、导出 CSV |

运行中还可以核对运行身份：`管理后台 -> 关于` 或运维 CLI 的 `version` 看部署的二进制版本。

## 排障时先定位哪一层

| 现象 | 优先检查 |
| --- | --- |
| 启动器找不到认证服务器 | 协议根路径、ALI 响应头是否被代理移除 |
| 登录失败、429 变多 | 限流档位、`trusted_proxies`、账号状态 |
| 进服失败 | 账号下有没有 profile、token 是否指向已删除或改名的 profile |
| 皮肤不显示 | 材质 URL 公网可达性、`skinDomains`、签名轮换后的 metadata |
| 材质 404 / 一致性检查失败 | 数据库与对象存储是否同组恢复、有没有人直接删文件 |
| 任务堆积或反复失败 | `管理后台 -> 任务` 的失败原因、派发并发配置 |
| 滚动重启流量异常 | 就绪探针接进编排器没有、停止宽限期是否覆盖两段预算 |

具体现象按[故障排查](/ops/troubleshooting/)对照，启动器与进服问题在[接入故障排查](/integration/troubleshooting/)；错误码和协议错误体按[错误码处理](/reference/errors/)查；数据备份与恢复的分组原则见[备份与恢复](/ops/backup/)。
