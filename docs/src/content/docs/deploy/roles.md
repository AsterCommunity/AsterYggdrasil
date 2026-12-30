---
title: "API 与 worker 分离"
description: "aster_yggdrasil serve all/api/worker 三种进程角色的职责边界、健康探针差异、共享配置和什么时候值得拆分。"
---

`aster_yggdrasil`、`aster_yggdrasil serve`、`aster_yggdrasil serve all` 都是同一个意思：单进程跑完整服务。SQLite + 内存缓存 + 本地存储的单实例部署不需要拆分角色。

| 命令 | 职责 |
| --- | --- |
| `serve all`（默认） | 单进程同时服务产品 HTTP 流量并消费后台任务 |
| `serve api` | 只服务产品 HTTP 流量：站点 API、Yggdrasil 协议端点、面板、材质读取、健康探针。后台任务留在队列里，不领取 |
| `serve worker` | 只消费后台任务；HTTP 仅暴露健康探针 |

运行多少个各角色进程由部署拓扑决定，没有配置字段替你选；用 `cargo run` 时传子命令要加 `--`，例如 `cargo run -- serve api`。

## 什么时候值得拆分

- 单实例保持默认 `all` 即可。拆分**不提高任务并发**：`background_task_max_concurrency`（默认 4）单进程与整个集群同一上限，见[后台任务与维护](/reference/config/runtime/operations/)。
- HTTP 流量增长、想把 API 横向扩容：`api` 角色不领取任务，可以放心加进程，反代 upstream 指向所有 api 实例。
- 任务积压、批量维护想和线上响应隔离：`worker` 角色单独部署，任务执行不占 API 进程的资源预算。

把多个进程指向同一个数据库之前，先确认是不是真的需要多实例：跨机器或共享依赖的部署要走 cluster 前置条件，见[多实例与负载均衡](/deploy/multi-instance/)。

## 探针行为随角色不同

| 探针 | `api` 角色 | `worker` / `all` 角色 |
| --- | --- | --- |
| `/health`（存活） | 初始化完成即 200，排空中保持 200 | 初始化完成且任务消费者正常运行才 200；排空中保持 200 |
| `/health/ready`（就绪） | 初始化完成、未排空即 200 | 还要求队列消费者和 lease 持有的周期任务组正常运行 |

- 初始化完成之前，任何角色的探针都返回 503，编排器不会把流量交给没装配完的进程。
- 任务消费者没起来或领取异常的 `worker` 是配置错误：就绪和存活都不通过，它不会假装健康。
- 优雅关闭开始后，就绪探针转 503（离开轮转），存活探针保持 200（排空不被强杀）。`[worker]` 的两段收尾预算对三种角色同样生效，见[运行架构](/reference/runtime-architecture/#关闭时发生什么)。

## 所有角色共享什么

- **同一份静态配置**：`config.toml`（或同一组 `ASTER__*` 覆盖）。数据库、缓存、对象存储必须指向同一份；`secrets.master_key` 与 `auth.jwt_secret` 在共用同一数据库的所有进程上同值，见[认证密钥与主密钥](/reference/config/auth/)。
- **同一个版本的二进制**：所有进程用同一段构建，升级时一起换，见[升级与版本迁移](/ops/upgrade/)。
- **启动迁移自动协调**：启动时的 schema 迁移有跨进程锁，多进程同时启动会串行执行，不需要手工排序。
- **反向代理只挂 api**：`worker` 的 HTTP 只有健康探针，不要把用户流量或反代 upstream 指向 worker。

## systemd 里怎么拆

systemd 部署时为两种角色各写一个 unit，`ExecStart` 分别用 `serve api` 与 `serve worker`，`User`、`WorkingDirectory`、`TimeoutStopSec` 等其余字段相同。unit 写法和字段讲解见[单实例 systemd 部署](/deploy/systemd/)。Kubernetes 部署使用 Helm `split.enabled=true` 或 Kustomize `overlays/split` 创建两个独立 Deployment，并可用 HPA 分别扩缩容，见 [Kubernetes 部署](/deploy/kubernetes/)。

## 验收

1. `api` 进程：`/health/ready` 返回 200，真实启动器能完成一次登录。
2. `worker` 进程：`/health/ready` 返回 200；到`管理后台 -> 任务`确认周期任务和用户可见任务在执行。
3. 停掉 `worker`：任务在队列里排队，API 的同步操作不受影响；重新启动 `worker` 后任务继续处理。
4. 摘掉一个 `api` 实例：`worker` 继续消费任务，用户请求由其余 `api` 实例承接。
