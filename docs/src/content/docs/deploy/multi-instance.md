---
title: "多实例与负载均衡"
description: "AsterYggdrasil 多实例（cluster）部署契约：四个共享依赖、配置同步 reload hint、健康检查与流量摘除、后台任务协调和上线验收。"
---

:::caution[先把 profile 切到 cluster]
只有在所有实例都设置 `[deployment].profile = "cluster"`、并通过启动检查与 readiness 检查之后，才应该把它们放进同一个负载均衡 upstream。`cluster` 在启动时逐条检查四个共享依赖，缺任何一个拒绝启动并指出缺的是哪一项。
:::

## 什么时候需要多实例

第一次部署优先选单实例。能接受 SQLite + 本机文件就留在单实例；要横向扩容或多实例容灾才上 cluster——四个共享依赖缺任何一个拒绝启动，没有真实的多实例需求就不要为它引入这四个依赖。形态分流见[部署方式选择](/start/choose-deployment/)。

`profile = "single"`（默认）是单进程部署，允许实例本地依赖（SQLite、内存缓存、本地文件），cache 失败后可回退到 memory；多实例共享状态必须用 `cluster`。字段定义见[部署形态与配置同步](/reference/config/deployment/)。

## 所有实例必须共享什么

| 项目 | 要求 |
| --- | --- |
| 权威数据库 | 同一份 PostgreSQL 或 MySQL；cluster 不接受 SQLite（版本要求见[部署概览](/deploy/#支持的数据库)） |
| 缓存 | `[cache].backend = "redis"`，所有实例连接同一份 Redis；cluster 不接受 SQLite、memory 回退 |
| 配置同步 | `[config_sync].backend = "redis"`（含 `endpoint`），所有实例使用相同 endpoint |
| 对象存储 | `[object_storage].backend = "s3"` 或 `"minio"`；材质和头像必须落在所有实例都能读写的后端上 |
| 静态密钥 | `secrets.master_key` 与 `auth.jwt_secret` 在所有实例上同值，见[认证密钥与主密钥](/reference/config/auth/) |

四项共享依赖在启动时逐条检查，缺任何一个拒绝启动。`config_sync` 只通知其他进程重新读取数据库里的运行时配置，不会同步 `config.toml` 和环境变量——除监听地址这类实例专属值外，建议所有实例使用同一份静态配置模板。

## 配置同步：reload hint

运行时配置（`system_config` 表）以数据库为权威，保存即生效。多实例部署时，写入实例保存后会通过 Redis pub/sub 发出 reload hint，通知其他实例"哪些 key 变了"：

- 通知只携带 key 名，不携带配置值；收到 hint 的实例自己从数据库重载完整快照。
- 进程级 runtime ID 由 Forge 自动生成，用于忽略本进程发出的 reload 回声，不需要在业务配置里指定。
- `config_sync.topic` 键已移除，reload 通道由产品命名空间和 `endpoint` 的 Redis database 编号派生。

字段与迁移说明见[部署形态与配置同步](/reference/config/deployment/)；运行时配置的修改入口见[运行时配置总览](/reference/config/runtime/)。

## 健康检查与流量摘除

| 探针 | 用途 | 语义 |
| --- | --- | --- |
| `/health` | 存活 | 进程角色存活即 200；初始化或排空中 503 |
| `/health/ready` | 就绪 | 数据库与缓存检查通过才 200；依赖不可用时 503 |

负载均衡器只应把 `/health/ready` 成功的实例放进 upstream，不要用 `/health` 代替 readiness。就绪探针有一处随部署形态变化：`single` 允许缓存降级回退到 memory，缓存组件出问题不影响就绪；`cluster` 下缓存是共享依赖，Redis degraded/unhealthy 直接 503。

503 响应带稳定错误码（`database.error` / `runtime.unavailable`，标 retryable），编排器可以直接按它摘流量。优雅关闭分两段收尾（排空在途请求默认 20 秒 + 后台任务收尾默认 5 秒），排空开始时就绪探针转 503、存活探针保持 200；编排器的停止宽限期要覆盖两段预算之和。完整语义见[运行架构](/reference/runtime-architecture/#关闭时发生什么)。

## 后台任务谁在跑

周期维护任务、邮件 outbox、审计清理和材质一致性检查都带有全局副作用。cluster 下 Forge runtime lease/claim 保证同一时刻只有一个实例执行这些任务——多个实例运行完整服务，每个实例都有 HTTP、任务消费和全部能力，不存在产品级主从分支。

任务清单与观察方式见[审计与后台任务](/admin/audit-tasks/)。

## 负载均衡器要求

- 只把 `/health/ready` 成功的实例加入 upstream，并在终止前先摘流量再优雅关闭
- 保留真实 `Host` 与公网协议，按可信代理链传递客户端 IP；`trusted_proxies` 取值见[网络信任](/reference/config/network-trust/)
- 请求体上限覆盖材质上传上限（运行时默认 4 MiB），见[反向代理](/deploy/reverse-proxy/)
- 不需要为长连接做特殊配置：服务端没有 SSE 或 WebSocket 端点，普通超时即可

代理示例与请求头细节见[反向代理](/deploy/reverse-proxy/)。

## 上线验收

至少完成以下验证：

1. 两个实例都通过启动检查并进入 upstream，`/health/ready` 在两边都返回 200。
2. 通过负载均衡入口重复登录、上传材质、读取公开材质，确认请求切换实例后仍正确。
3. 在实例 A 修改一项运行时配置（例如 `public_site_url`），确认实例 B 无需重启即使用新值。
4. 停止 Redis，确认 `/health` 保持 200、`/health/ready` 变为 503；恢复 Redis 后确认 readiness 自动回到 200。
5. 到`管理后台 -> 任务`观察周期任务，确认同一轮次只有一个实例产出执行记录，没有重复执行。

完整生产检查清单见[生产上线检查](/ops/launch-checklist/)。Kubernetes 集群上的 Helm/Kustomize 部署形态见 [Kubernetes 部署](/deploy/kubernetes/)。
