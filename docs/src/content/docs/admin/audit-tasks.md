---
title: "审计与后台任务"
description: "AsterYggdrasil 的审计范围、哪些信息不会进审计、管理入口与导出、runtime task 清单、保留期配置、多实例边界和日常观察重点。"
---

:::tip[这一篇讲什么]
你要确认某个管理操作或协议行为有没有留审计记录、查看周期维护任务的运行情况，或关心审计与任务数据的保留期时，读这页。如果你只是上线前做最后检查，也建议重点看[观察重点](#观察重点)一节。
:::

管理员操作和 Yggdrasil 协议关键行为会写入 audit log。周期维护工作使用 runtime task 记录和展示，不另起一套 worker。

## 管理入口

```text
管理后台 -> 审计
管理后台 -> 任务
```

`审计` 页面按筛选条件查看审计记录，并有「导出 CSV」按钮按当前筛选导出。`任务` 页面列出后台任务，支持按状态筛选，失败任务可以重试或取消，已结束的历史记录可以按条件清理。

## 审计里有什么

已接入审计的 Yggdrasil 相关动作包括：

- 创建和删除 Minecraft profile。
- 上传和删除 texture。
- authenticate、refresh、invalidate、signout。
- join server。
- 管理端删除 profile 或 texture。
- Yggdrasil 签名 key rotate config action。

审计 details 使用结构化类型生成，敏感信息不会写入 details：

- access token 不记录明文。
- client token 不作为可泄露凭据记录。
- 签名私钥不出现在 audit details。
- serverId 会使用 hash 形式记录。

## 管理 API

审计查询、CSV 导出和任务管理的 API：

```text
GET /api/v1/admin/audit-logs
GET /api/v1/admin/audit-logs/export
GET /api/v1/admin/tasks
POST /api/v1/admin/tasks/cleanup
POST /api/v1/admin/tasks/{id}/retry
POST /api/v1/admin/tasks/{id}/cancel
```

`/audit-logs/export` 接受和列表相同的过滤参数(不分页),以 CSV 流式下载全部匹配记录，新的在前;权限与列表相同。文本单元格由 AsterForge 统一转义，以 `=`、`+`、`-`、`@` 等开头的值前面会加 `'`,在表格软件里不会被当成公式执行。

任务和审计都有 presentation 字段，前端应使用 presentation 中的稳定 code、title 和 detail，不要解析内部 payload 来判断展示文案。

## Runtime Tasks

服务实例会运行周期任务：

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

审计日志、邮件 outbox 和已结束任务的清理由 AsterForge 的 upkeep 任务执行(`com.astercosm.forge.audit.upkeep`、`com.astercosm.forge.mail.upkeep`、`com.astercosm.forge.tasks.upkeep`),和其他维护任务一样按 `maintenance_cleanup_interval_secs` 运行，保留天数分别读 `audit_log_retention_days`、`mail_outbox_retention_days` 和 `task_retention_days`(0 表示永久保留)。

Yggdrasil 相关任务：

- `com.astercosm.forge.auth.upkeep`(AsterForge):删除已结束的会话和过期或已吊销的启动器 token。
- `yggdrasil-storage-consistency-check`: 检查 texture DB 记录指向的对象是否缺失，以及 object storage key 是否仍匹配记录的 hash。
- `yggdrasil-texture-cleanup`: 删除 storage 中没有 DB 引用的孤儿对象。

## 怎么确认任务在跑

先到`管理后台 -> 任务`按状态筛选历史记录。这个页面最适合回答两类问题：某个周期任务到底有没有在跑；最近是不是有一批任务持续失败。

判断顺序：

1. 看摘要行里的状态、最近活动时间和错误摘要
2. 展开任务看分步执行详情、耗时和重试信息
3. 失败任务用重试按钮重新入队；确认还在跑的任务用取消按钮停止
4. 清理历史任务只会处理已完成、失败或取消的记录；排队中、处理中、重试中的任务不会被删

如果任务是 `yggdrasil-storage-consistency-check` 且报了 missing object，按[观察重点](#观察重点)的顺序处理，不要直接重跑清理。

## 多实例边界

周期维护任务、邮件 outbox、审计清理和材质一致性检查都带有全局副作用。`deployment.profile = "cluster"` 使用 Forge runtime lease/claim 协调这些任务，多个实例可以运行完整服务而不需要产品级主从分支。cluster 还要求共享 PostgreSQL/MySQL、Redis cache、Redis config-sync 和 S3/MinIO，且不允许 cache 降级。

## 观察重点

上线后建议定期确认：

- `yggdrasil-storage-consistency-check` 有没有失败记录
- `yggdrasil-texture-cleanup` 的删除数量是不是异常增大
- 审计和任务的保留天数（`audit_log_retention_days`、`task_retention_days`）是否符合当前需要
- 有没有长期排队、反复重试或一直取消不掉的任务
- key rotate 之后启动器验签是否正常

`yggdrasil-texture-cleanup` 删除数量异常增大时，先检查 profile/texture 删除流程是否被批量触发，而不是当作正常波动。`yggdrasil-storage-consistency-check` 报 missing object 时，不要直接重跑清理——先确认 storage 是不是被人工删除或挂载丢失。key rotate 后服务端验签失败，优先让客户端或服务端刷新 metadata。
