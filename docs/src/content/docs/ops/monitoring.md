---
title: "监控"
description: "AsterYggdrasil 的观测入口：健康探针、Prometheus/OTLP metrics 配置指针、管理后台观察点和审计健康检查。"
---

:::tip[这一篇覆盖什么]
这一页讲 AsterYggdrasil 自带的观测入口有哪些、metrics 怎么打开、上线后平时看什么。字段和取值的完整定义在[可观测性](/reference/config/observability/)，本页只做指针和观察清单。
:::

AsterYggdrasil 的观测入口分两层：进程探针和 metrics 端点回答"服务现在能不能用"，管理后台的概况、任务和审计回答"业务跑得正不正常"。

## 观测入口一览

| 观察点 | 看什么 | 语义 |
| --- | --- | --- |
| `GET /health` | 存活 | 进程角色存活即 200；初始化、排空中或本地任务 worker 停止时 503 |
| `GET /health/ready` | 就绪 | 数据库与缓存检查通过才 200；503 带稳定错误码（`database.error` / `runtime.unavailable`，标 retryable），编排器可直接按它摘流量 |
| `GET /health/metrics` | Prometheus 抓取 | 需要 `--features metrics` 构建；可加 Basic 认证 |
| `管理后台 -> 概况` | 服务健康摘要 | 数据库、Yggdrasil 认证、会话、对象存储、材质存储的服务状态 |
| `管理后台 -> 任务` | 后台任务 | 周期任务有没有在跑、失败原因、重试记录 |
| `管理后台 -> 审计` | 管理与协议行为 | 谁对什么做了什么；可筛选、导出 CSV |

这张表来自[运行架构](/reference/runtime-architecture/#观察点)。核对运行身份用`管理后台 -> 关于`或运维 CLI 的 `version`。

## 打开 metrics：先对齐构建和配置

AsterYggdrasil 支持两种 metrics 出口，相互独立：**Prometheus**（pull，服务在 `/health/metrics` 暴露抓取端点）和 **OTLP metrics**（push，按固定间隔推给 collector）。两者都由 `[observability]` 静态配置段控制，修改后需要重启。

关键语义是**配置不会逼构建编译它没有的 exporter**：

| 构建 | 能力 |
| --- | --- |
| 默认构建 / 默认镜像 | 都没有——配置写了 `enabled = true` 也只会得到一条启动 `warn` |
| `-metrics` 镜像变体 | 只补 Prometheus；OTLP 需要含 `otlp-metrics` 的自行构建 |

"配置写了、指标没生效"的唯一线索就是那条启动 warn；发现抓不到指标先核对构建 feature。镜像 tag 与 feature 的对应关系见 [Docker 部署](/deploy/docker/#选择镜像-tag)，配置字段、Basic 认证和 OTLP 的完整定义见[可观测性](/reference/config/observability/)。

抓取端点默认只受网络边界保护，两类手段建议同时用：反向代理限制 `/health/metrics` 只允许采集端来源访问（或只在私网抓取），再加 Basic 认证。`password_hash` 用自带命令离线生成：

```bash
printf '%s' 'YOUR_SCRAPER_PASSWORD' | aster_yggdrasil hash-password
```

生成规则与端点行为见[可观测性](/reference/config/observability/)与[运维 CLI](/ops/cli/#离线生成密码哈希hash-password)。

## 审计健康检查

审计写入是异步缓冲、批量落库的；排空失败会告警进日志，**审计写入器健康纳入健康检查**——`/health/ready` 不只看数据库，审计链路异常同样会反映在探针和管理后台概况的服务状态里。

## 上线后看什么

定期确认（完整运维建议见[审计与后台任务](/admin/audit-tasks/#观察重点)）：

- `yggdrasil-storage-consistency-check` 有没有失败记录
- `yggdrasil-texture-cleanup` 的删除数量是不是异常增大——先检查 profile/texture 删除流程是否被批量触发，不要当作正常波动
- 有没有长期排队、反复重试或一直取消不掉的任务
- key rotate 之后启动器验签是否正常——验签失败优先让客户端或服务端刷新 metadata
- 审计和任务的保留天数（`audit_log_retention_days`、`task_retention_days`）是否符合当前需要
- 邮件 outbox 有没有持续失败的投递

出现异常时按[故障排查](/ops/troubleshooting/)对照处理；上线前最后一轮监控相关检查见[生产上线检查](/ops/launch-checklist/)。
