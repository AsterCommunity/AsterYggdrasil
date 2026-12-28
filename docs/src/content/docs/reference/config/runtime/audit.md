---
title: "审计"
description: "运行时配置的 audit 组：审计开关、保留期和记录动作白名单。"
---

## 审计（audit 组）

| 键 | 默认值 | 作用 |
| --- | --- | --- |
| `audit_log_enabled` | `true` | 审计记录总开关 |
| `audit_log_retention_days` | `180` | 审计记录保留天数；`0` 表示永久保留 |
| `audit_log_recorded_actions` | 全部动作 | 要记录的审计动作白名单（JSON 字符串数组）。显式列表按原样执行：后续版本新增的动作在管理员加入之前不会被记录 |

审计内容的查询入口和后台任务的运维建议见[审计与后台任务](/admin/audit-tasks/)。
