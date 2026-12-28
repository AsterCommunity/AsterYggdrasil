---
title: "审计与后台任务"
description: "AsterYggdrasil 的管理员操作和协议关键行为会写入 audit log。周期维护工作使用 runtime task 记录和展示，不另起一套 worker。"
---

:::tip[这一篇覆盖什么]
你要确认某个管理操作或协议行为有没有留审计记录、查看周期维护任务的运行情况，或关心审计与任务数据的保留期时，读这页。
:::

管理员操作和 Yggdrasil 协议关键行为会写入 audit log。周期维护工作使用 runtime task 记录和展示，不另起一套 worker。

## 审计范围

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

`/audit-logs/export` 接受和列表相同的过滤参数(不分页),以 CSV 流式下载全部匹配记录，新的在前;权限与列表相同。文本单元格由 AsterForge 统一转义，以 `=`、`+`、`-`、`@` 等开头的值前面会加 `'`,在表格软件里不会被当成公式执行。管理面板的审计页有「导出 CSV」按钮，按当前筛选导出。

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

## 多实例边界

周期维护任务、邮件 outbox、审计清理和材质一致性检查都带有全局副作用。`deployment.profile = "cluster"` 使用 Forge runtime lease/claim 协调这些任务，多个实例可以运行完整服务而不需要产品级主从分支。cluster 还要求共享 PostgreSQL/MySQL、Redis cache、Redis config-sync 和 S3/MinIO，且不允许 cache 降级。

## 运维建议

- 定期查看 `yggdrasil-storage-consistency-check` 的失败记录。
- 如果 consistency check 报 missing object，不要直接重跑清理；先确认 storage 是否被人工删除或挂载丢失。
- 如果 orphan cleanup 删除数量异常增大，检查 profile/texture 删除流程是否被批量触发。
- key rotate 后如果服务端验签失败，优先让客户端或服务端刷新 metadata。
