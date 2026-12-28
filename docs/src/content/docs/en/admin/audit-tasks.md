---
title: "Audit and Background Tasks"
description: "What AsterYggdrasil audits, what never lands in audit details, the admin entry points and CSV export, the runtime task list, retention settings, the multi-instance boundary, and what to watch routinely."
---

:::tip[What this page covers]
Read this when you need to confirm whether an admin action or protocol behavior was recorded, check on the periodic maintenance tasks, or find out how long audit and task data is kept. If you are doing a final pass before launch, start with [What to watch](#what-to-watch).
:::

AsterYggdrasil writes audit logs for admin operations and important Yggdrasil protocol actions. Periodic maintenance uses the runtime task record and presentation system instead of a separate worker stack.

## Where to look

```text
Admin Console -> Audit
Admin Console -> Tasks
```

The `Audit` page lists records under the current filters and has an Export CSV button that exports with them. The `Tasks` page lists background tasks, supports status filters, lets you retry failed tasks or cancel running ones, and cleans up finished history by condition.

## What gets audited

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

Audit filtering, CSV export and task retry, cancel and cleanup happen under `Admin Console -> Audit` and `Admin Console -> Tasks` (entry points in [Where to look](#where-to-look)). The complete admin API endpoint list lives in the developer docs' [Admin API quick reference](https://yggdrasil.docs.astercosm.com/developer/en/api/) (Chinese version: /developer/api/).

`/audit-logs/export` takes the listing's filters (no pages) and streams every matching entry as CSV, newest first; it needs the same permission as the listing. AsterForge encodes every text cell: a value starting with `=`, `+`, `-`, `@` and the like gets a leading `'`, so a spreadsheet never evaluates it as a formula.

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

## How to confirm tasks are running

Filter the history by status under `Admin Console -> Tasks`. The page answers two questions best: whether a periodic task is actually running, and whether a batch of tasks has been failing lately.

Check in this order:

1. Read the summary row: status, last activity time and the error summary
2. Expand the task for step-by-step details, durations and retry information
3. Retry re-queues a failed task; cancel stops one that is still running
4. Cleaning history only removes finished, failed or cancelled records; queued, processing and retrying tasks are never deleted

If the task is `yggdrasil-storage-consistency-check` and it reported missing objects, follow [What to watch](#what-to-watch) instead of rerunning cleanup right away.

## Multiple Instance Boundary

Periodic maintenance, mail outbox dispatch, audit cleanup, and texture consistency checks have global side effects. Set `deployment.profile = "cluster"` for multi-instance deployments; Forge runtime lease/claim coordinates those tasks across instances. Cluster mode requires shared PostgreSQL/MySQL, Redis cache, Redis config-sync, and S3/MinIO, and does not permit cache fallback.

## What to watch

After launch, check regularly:

- Whether `yggdrasil-storage-consistency-check` has failed runs
- Whether `yggdrasil-texture-cleanup` deletes an unusual number of objects
- Whether the retention days (`audit_log_retention_days`, `task_retention_days`) still fit
- Whether any task stays queued, retries repeatedly, or refuses to cancel
- Whether launcher signature verification still works after a key rotation

When `yggdrasil-texture-cleanup` deletes an unusual number of objects, check whether profile/texture deletion was triggered in bulk first — do not read it as normal variance. When `yggdrasil-storage-consistency-check` reports missing objects, do not rerun cleanup right away — first verify whether storage was manually deleted or unmounted. After a key rotation, if servers fail to verify textures properties, refresh metadata on the client or server side first.
