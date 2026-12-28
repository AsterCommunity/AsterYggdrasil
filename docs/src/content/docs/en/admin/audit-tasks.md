---
title: "Audit and Background Tasks"
description: "AsterYggdrasil writes audit logs for admin operations and important protocol actions. Periodic maintenance uses the runtime task record and presentation system…"
---

:::tip[What this page covers]
Read this when you need to confirm whether an admin action or protocol behavior was recorded, check on the periodic maintenance tasks, or find out how long audit and task data is kept.
:::

AsterYggdrasil writes audit logs for admin operations and important Yggdrasil protocol actions. Periodic maintenance uses the runtime task record and presentation system instead of a separate worker stack.

## Audit Scope

Yggdrasil-related audited actions include:

- Creating and deleting Minecraft profiles.
- Uploading and deleting textures.
- authenticate, refresh, invalidate, signout.
- join server.
- Admin profile or texture deletion.
- Yggdrasil signing key rotation config action.

Audit details are generated from structured types, and sensitive values are not written:

- access tokens are not logged in plaintext.
- client tokens are not treated as exposed credentials.
- signing private keys never appear in audit details.
- serverId is recorded as a hash.

## Admin API

APIs for audit queries, CSV export and task management:

```text
GET /api/v1/admin/audit-logs
GET /api/v1/admin/audit-logs/export
GET /api/v1/admin/tasks
POST /api/v1/admin/tasks/cleanup
POST /api/v1/admin/tasks/{id}/retry
POST /api/v1/admin/tasks/{id}/cancel
```

`/audit-logs/export` takes the listing's filters (no pages) and streams every matching entry as CSV, newest first; it needs the same permission as the listing. AsterForge encodes every text cell: a value starting with `=`, `+`, `-`, `@` and the like gets a leading `'`, so a spreadsheet never evaluates it as a formula. The panel's audit page has an Export CSV button that exports with the current filters.

Tasks and audit logs include presentation fields. Frontends should use stable presentation codes, titles, and details instead of parsing internal payloads to build display text.

## Runtime Tasks

The service instance runs periodic tasks:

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

Audit log, mail outbox and finished-task cleanup run as AsterForge's upkeep tasks (`com.astercosm.forge.audit.upkeep`, `com.astercosm.forge.mail.upkeep`, `com.astercosm.forge.tasks.upkeep`) on `maintenance_cleanup_interval_secs`, like the other maintenance tasks; they keep rows for `audit_log_retention_days`, `mail_outbox_retention_days` and `task_retention_days` (0 keeps them forever).

Yggdrasil-specific tasks:

- `com.astercosm.forge.auth.upkeep` (AsterForge): deletes ended sessions and expired or revoked launcher tokens.
- `yggdrasil-storage-consistency-check`: checks whether texture DB rows point to missing objects and whether object storage keys still match their recorded hashes.
- `yggdrasil-texture-cleanup`: deletes orphan objects with no DB references.

## Multiple Instance Boundary

Periodic maintenance, mail outbox dispatch, audit cleanup, and texture consistency checks have global side effects. Set `deployment.profile = "cluster"` for multi-instance deployments; Forge runtime lease/claim coordinates those tasks across instances. Cluster mode requires shared PostgreSQL/MySQL, Redis cache, Redis config-sync, and S3/MinIO, and does not permit cache fallback.

## Operational Advice

- Review failures from `yggdrasil-storage-consistency-check` regularly.
- If consistency check reports missing objects, do not immediately run cleanup; first verify whether storage was manually deleted or unmounted.
- If orphan cleanup deletes an unexpected number of objects, check whether profile or texture deletion was triggered in bulk.
- After key rotation, if servers fail to verify textures properties, refresh metadata on the client or server side first.
