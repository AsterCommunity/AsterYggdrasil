---
title: "部署方式选择"
description: 按规模和目的选择 AsterYggdrasil 的运行形态：在线 Demo、本机开发、单实例 Docker 或 cluster，并给出部署完成后的去向。
---

:::tip[这页只负责选路]
完整部署步骤都在 [部署概览](/deploy/)。这一页帮你按规模和环境挑一条主路径，挑完直接跳过去。先排除最简单的两种情况：开发或评估跑在本机，不用选，直接 [快速开始](/start/quick-start/)；只想看看界面和流程，什么都不用装，去 [在线 Demo](https://demo.yggdrasil.astercosm.com/)。
:::

## 形态分流

| 你的情况 | 推荐形态 | 场景页 |
| --- | --- | --- |
| 只想看看界面和流程 | 在线 Demo | 直接访问 [Demo 实例](https://demo.yggdrasil.astercosm.com/)（Railway 托管，PostgreSQL + 持久卷） |
| 想要托管一键部署 | Railway 模板 | [Railway 一键部署](https://railway.com/deploy/asteryggdrasil)（PostgreSQL + 持久卷预配好，上线检查仍需自己做） |
| 开发或评估，跑在本机 | 本机单实例 | [快速开始](/start/quick-start/)（`cargo run`，SQLite + 内存缓存） |
| 正式上线，单台服务器 | 单实例 Docker | [Docker 部署](/deploy/docker/) |
| 多实例共享状态、高可用 | cluster | 先读本页 [cluster 前置条件](#cluster-前置条件)，再看[多实例与负载均衡](/deploy/multi-instance/) |
| 已有 Kubernetes 集群 | cluster + Helm/Kustomize | [Kubernetes 部署](/deploy/kubernetes/) |

第一次正式上线，优先选单实例 Docker。开发或评估就跑在本机，默认的 SQLite + 内存缓存不需要额外装任何服务。能接受 SQLite + 本机文件就留在单实例，要横向扩容或多实例容灾才上 cluster——cluster 要求四个共享依赖同时就位，缺任何一个拒绝启动，没有真实的多实例需求就不要为它引入这四个依赖。不想管服务器就选 Railway 模板，部署完成后仍要按[部署概览](/deploy/)的上线前检查逐项确认。

## 单实例与 cluster

在 `[deployment]` 静态配置中选择运行策略：

- `profile = "single"`（默认）：单进程，允许实例本地依赖（SQLite、内存缓存、本地文件），cache 失败后可回退到 memory。
- `profile = "cluster"`：多实例共享状态，Redis degraded/unhealthy 时 readiness 返回 503。Forge runtime lease/claim 会协调周期任务、邮件 outbox、审计清理和材质一致性任务，不需要产品级 primary/follower 分支。

## cluster 前置条件

`cluster` 要求四个共享依赖同时就位，缺任何一个拒绝启动并逐条列出：

- PostgreSQL/MySQL 数据库（版本要求见[部署概览](/deploy/#支持的数据库)）
- `cache.backend = "redis"`（含 `endpoint`）
- `config_sync.backend = "redis"`（含 `endpoint`）
- `object_storage.backend = "s3"` 或 `"minio"`

字段定义见[配置参考](/reference/config/)的静态配置部分。

## 数据库选择

| 数据库 | 支持情况 |
|---|---|
| SQLite | 支持（默认，适合单实例） |
| PostgreSQL | 支持 |
| MySQL | 支持，最低 **8.0.19** |
| MariaDB | 不支持 |
| TiDB | 不支持 |

服务连上数据库后、执行任何迁移之前，会先检查服务器版本：低于 8.0.19 的 MySQL、MariaDB（即使用 `mysql://` 连接）、TiDB，以及读不出版本的服务器，都会被直接拒绝启动，并在错误里写明原因，不会改动数据库。

原因：AsterForge 依赖 MySQL 8.0.16 起才真正执行的 `CHECK` 约束，以及 8.0.19 起支持的派生表行构造器；MariaDB 和 TiDB 的版本号体系与 MySQL 不同，表达式索引和这些 SQL 特性的行为也不兼容。

## 部署完之后

- 上线前逐项确认什么 → [部署概览](/deploy/)的"上线前先确认"
- 上线之后日常运维 → [运维概览](/ops/)
- 迁移、密码哈希等命令行入口 → [运维 CLI](/ops/cli/)
- 版本升级 → [升级到 beta.3](/ops/upgrade/)
