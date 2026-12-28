---
title: "部署形态与配置同步"
description: "[deployment] 选择 single/cluster 运行策略；[config_sync] 用 Redis pub/sub 在多实例间同步运行时配置 reload 信号。"
---

单实例部署这两节都不用动：`single` + `disabled` 就是默认值。准备跑多实例时才需要改，而且 `cluster` 会逐条检查四个共享依赖是否就位，缺一个都拒绝启动。

## [deployment]

```toml
[deployment]
profile = "single"
```

| 选项 | 默认值 | 作用 |
| --- | --- | --- |
| `profile` | `"single"` | `single`：单进程，允许实例本地依赖（SQLite、内存缓存、本地文件）。`cluster`：多实例共享状态 |

`cluster` 要求四个共享依赖同时就位，缺任何一个拒绝启动并逐条列出：PostgreSQL/MySQL 数据库、`cache.backend = "redis"`（含 `endpoint`）、`config_sync.backend = "redis"`（含 `endpoint`）、`object_storage.backend = "s3"` 或 `"minio"`。

形态选择的场景分流见[部署形态选择](/start/choose-deployment/)。

## [config_sync]

```toml
[config_sync]
backend = "disabled"
endpoint = ""
```

| 选项 | 默认值 | 作用 |
| --- | --- | --- |
| `backend` | `"disabled"` | `disabled`：单实例，不同步。`redis`：通过 Redis pub/sub 同步运行时配置 reload 信号（多实例部署必开，`cluster` profile 强制） |
| `endpoint` | 空 | Redis URL；`backend = "redis"` 时必填 |

`topic` 键已移除：reload 通道由产品命名空间和 `endpoint` 的 Redis database 编号派生。`config.toml` 里遗留的 `topic` 行会在启动时自动删除（原文件备份后重写）；环境变量 `ASTER__CONFIG_SYNC__TOPIC` 则会拒绝启动，请取消设置。

通知只携带"哪些 key 变了"的 reload hint，不携带配置值；其他进程收到后从数据库重新加载 runtime config。进程级 runtime ID 由 Forge 自动生成，用于忽略本进程发出的 reload 回声，不需要在业务配置里指定。
