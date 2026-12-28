---
title: "后台任务与维护"
description: "运行时配置的 operations 组：outbox 与任务派发间隔、并发上限、保留期和维护清扫间隔。"
---

这一组的键控制邮件 outbox、后台任务派发和维护清扫的节律，全部有默认值。调整前先看[审计与后台任务](/admin/audit-tasks/)的运维建议。

## 后台任务与维护（operations 组）

| 键 | 默认值 | 作用 |
| --- | --- | --- |
| `mail_outbox_dispatch_interval_secs` | `5` | 邮件 outbox 派发轮询间隔（秒） |
| `mail_outbox_retention_days` | `30` | 已送达/失败/被取代的 outbox 记录保留天数；`0` 永久 |
| `background_task_dispatch_interval_secs` | `5` | 后台任务派发循环间隔（秒） |
| `background_task_dispatch_idle_max_interval_secs` | `60` | 空闲时派发循环的最大退避间隔（秒） |
| `background_task_max_concurrency` | `4` | 每个 lane 同时运行的任务数（1–64），单进程与整个集群同一上限 |
| `task_retention_days` | `1` | 已完成后台任务的保留天数；`0` 永久 |
| `task_list_max_limit` | `100` | 后台任务列表 API 接受的最大分页大小 |
| `maintenance_cleanup_interval_secs` | `3600` | 维护清扫间隔（60–86400 秒）；也是所有 Forge upkeep 任务的间隔 |

任务队列的入口、重点任务和运维建议见[审计与后台任务](/admin/audit-tasks/)。
