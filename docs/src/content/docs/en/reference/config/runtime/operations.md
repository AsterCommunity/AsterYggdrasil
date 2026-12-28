---
title: "Tasks and Maintenance"
description: "The runtime operations group: outbox and task dispatch intervals, concurrency cap, retention, and the maintenance sweep interval."
---

These keys set the rhythm of the mail outbox, background task dispatch, and maintenance sweeps; all have defaults. Check the operational guidance in [Audit and Tasks](/en/admin/audit-tasks/) before tuning them.

## Background tasks and maintenance (operations group)

| Key | Default | Meaning |
| --- | --- | --- |
| `mail_outbox_dispatch_interval_secs` | `5` | Mail outbox dispatch polling interval (seconds) |
| `mail_outbox_retention_days` | `30` | Days to keep delivered/failed/superseded outbox records; `0` keeps them forever |
| `background_task_dispatch_interval_secs` | `5` | Background task dispatch loop interval (seconds) |
| `background_task_dispatch_idle_max_interval_secs` | `60` | Maximum backoff interval for the dispatch loop when idle (seconds) |
| `background_task_max_concurrency` | `4` | Tasks running concurrently per lane (1–64); one cap for the process and the whole cluster |
| `task_retention_days` | `1` | Days to keep finished background tasks; `0` keeps them forever |
| `task_list_max_limit` | `100` | Largest page size the task list API accepts |
| `maintenance_cleanup_interval_secs` | `3600` | Maintenance sweep interval (60–86400 seconds); also the interval for every Forge upkeep task |

For the task queue entry points, the tasks worth watching, and operational guidance, see [Audit and Tasks](/en/admin/audit-tasks/).
