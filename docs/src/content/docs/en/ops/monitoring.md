---
title: "Monitoring"
description: "AsterYggdrasil's observation entry points: health probes, Prometheus/OTLP metrics configuration pointers, admin-console watchpoints, and audit health checking."
---

:::tip[What this covers]
Which observation entry points AsterYggdrasil ships with, how to turn metrics on, and what to watch once the site is live. Full field definitions live in [Observability](/en/reference/config/observability/); this page is pointers and a watch list.
:::

AsterYggdrasil's observation story has two layers: process probes and the metrics endpoint answer "is the service usable right now", while the admin console's overview, tasks, and audit answer "is the business behaving".

## Entry points at a glance

| Observation point | What it shows | Semantics |
| --- | --- | --- |
| `GET /health` | Liveness | 200 while the process role is alive; 503 during initialization, draining, or when a local task worker has stopped |
| `GET /health/ready` | Readiness | 200 only when the database and cache checks pass; the 503 body carries a stable code (`database.error` / `runtime.unavailable`, marked retryable), so orchestrators can gate traffic on it directly |
| `GET /health/metrics` | Prometheus scrape | Requires a `--features metrics` build; optional Basic auth |
| `Admin -> Overview` | Service health summary | Service state of the database, Yggdrasil auth, sessions, object storage, and texture storage |
| `Admin -> Tasks` | Background tasks | Whether periodic tasks run, failure reasons, retry history |
| `Admin -> Audit` | Admin and protocol behavior | Who did what to what; filterable, CSV export |

This table comes from [Runtime Architecture](/en/reference/runtime-architecture/#observation-points). Verify the running build identity via `Admin -> About` or the CLI's `version`.

## Turning metrics on: align build and config first

AsterYggdrasil supports two independent metrics exports: **Prometheus** (pull, a scrape endpoint at `/health/metrics`) and **OTLP metrics** (push, sent to a collector at fixed intervals). Both are controlled by the `[observability]` static config section and require a restart after changes.

The key semantic is that **a config never forces a build to compile exporters it lacks**:

| Build | Capability |
| --- | --- |
| Default build / default images | Neither — writing `enabled = true` only produces one startup `warn` |
| `-metrics` image variants | Only Prometheus; OTLP needs a self-built image containing `otlp-metrics` |

That startup `warn` is the only clue for "config written, metrics not working"; when scraping fails, check the build features first. The mapping between image tags and features is in [Docker Deployment](/en/deploy/docker/#choosing-an-image-tag); config fields, Basic auth, and OTLP are fully defined in [Observability](/en/reference/config/observability/).

The scrape endpoint is protected by the network boundary by default; use both measures together: restrict `/health/metrics` at the reverse proxy to scraper source addresses (or scrape only inside a private network), and add Basic auth. Generate `password_hash` offline with the bundled command:

```bash
printf '%s' 'YOUR_SCRAPER_PASSWORD' | aster_yggdrasil hash-password
```

Generation rules and endpoint behaviour are in [Observability](/en/reference/config/observability/) and [Operations CLI](/en/ops/cli/#offline-password-hashing-hash-password).

## Audit health checking

Audit writes go through an async buffer flushed in batches; a failed flush raises a warning in the logs, and **the audit writer's health is part of the health check** — `/health/ready` looks beyond the database, and audit-pipeline trouble surfaces in both the probes and the service states on the admin overview.

## What to watch after launch

Confirm regularly (full operational guidance in [Audit and Tasks](/en/admin/audit-tasks/#what-to-watch)):

- Whether `yggdrasil-storage-consistency-check` has failed runs
- Whether `yggdrasil-texture-cleanup` deletes an unusual number of objects — check first whether profile/texture deletion was triggered in bulk instead of reading it as normal variance
- Whether any task stays queued, retries repeatedly, or refuses to cancel
- Whether launcher signature verification still works after a key rotation — on failure, have the client or server refresh metadata first
- Whether audit and task retention days (`audit_log_retention_days`, `task_retention_days`) still fit
- Whether the mail outbox keeps failing deliveries

When something looks wrong, match it against [Troubleshooting](/en/ops/troubleshooting/); the monitoring slice of the pre-launch checks is in [Production Launch Checklist](/en/ops/launch-checklist/).
