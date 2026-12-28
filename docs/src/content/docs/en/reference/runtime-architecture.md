---
title: "Runtime Architecture"
description: "AsterYggdrasil runtime architecture: what lives in one process, how requests flow, what runs in the background, how instances coordinate, what happens on shutdown, and the operations observation points."
---

:::tip[What this page covers]
This page explains how AsterYggdrasil works once it is running, written for deployers and admins: when troubleshooting, know which stage to inspect; before scaling out, know what coordinates multiple instances; before upgrading, know what happens during shutdown. It is not a source tour — the developer docs carry the [architecture overview](https://yggdrasil.docs.astercosm.com/developer/architecture/) (English under /developer/en/architecture/); read that before changing code.
:::

## The one-minute version

- AsterYggdrasil ships as a single service: the site frontend, the admin panel, the site API (`/api/v1`), and the Yggdrasil protocol API (`/api/yggdrasil`) are all served by one process. The `serve` subcommand can split the process into `api` and `worker` roles — see [Operations CLI](/en/ops/cli/).
- Metadata lives in the database (SQLite by default, PostgreSQL/MySQL supported); texture files live in object storage (local/S3/MinIO). The database never stores texture bytes, and object storage knows nothing about permissions.
- Configuration has two layers: `config.toml` / `ASTER__` environment variables decided before startup, and runtime configuration (the `system_config` table) hot-edited from the admin panel.
- Protocol endpoints and the site API share the process but not the error format: protocol endpoints answer in the authlib-injector shape, not the envelope.
- Multiple instances (`deployment.profile = "cluster"`) coordinate through shared PostgreSQL/MySQL, Redis, and S3/MinIO plus Forge lease/claim — there is no product-level primary/follower split.

## What lives in one process

```mermaid
flowchart TB
  Browser["Browser / Admin panel"]
  Launcher["Launcher / authlib-injector"]
  McServer["Minecraft server"]
  Proxy["Reverse proxy<br/>HTTPS / trusted proxies"]

  subgraph Process["aster_yggdrasil process"]
    Listener["HTTP workers (actix)<br/>/api/v1 · /api/yggdrasil · /health · frontend assets"]
    Services["Service layer<br/>auth / user / texture / yggdrasil / ops / mail"]
    TaskQueue["Forge task queue<br/>dispatch + lane concurrency"]
    Outbox["Mail outbox<br/>dispatch loop"]
    AuditBuf["Audit buffer<br/>async drain"]
    Metrics["Metrics provider<br/>Prometheus / OTLP"]
  end

  subgraph Data["Database (SQLite / PostgreSQL / MySQL)"]
    Writer["writer pool<br/>transactions and writes"]
    Reader["reader pool<br/>pure reads"]
    Tables["system_config · tasks · outbox · audit · profiles · texture records"]
  end

  Storage["Object storage<br/>local / S3 / MinIO<br/>texture PNGs and avatars"]
  Cache["Cache backend<br/>memory / Redis"]
  Sync["config sync<br/>Redis reload hints (cluster)"]

  Browser --> Proxy
  Launcher --> Proxy
  McServer --> Proxy
  Proxy --> Listener
  Listener --> Services
  Services --> Writer
  Services --> Reader
  Services --> Cache
  Services --> Storage
  TaskQueue --> Services
  Outbox --> Tables
  AuditBuf --> Tables
  Writer --> Tables
  Reader --> Tables
  Sync -.-> Services
```

The resident parts inside the process:

| Component | What it does | Keys / entry points |
| --- | --- | --- |
| HTTP workers | Site API, protocol endpoints, health probes, and frontend assets on one listener | `[server] workers` (default: CPU count) |
| Database dual pools | Write transactions go to the writer; list and detail reads go to the reader. Under PostgreSQL/MySQL and in-memory SQLite the reader is the write pool itself; under file SQLite it is a separate read-only WAL pool on the same file. **There is no replica and no replication lag** | `[database] pool_size` |
| Cache backend | A rebuildable projection for hot reads; never the authority for permissions or consistency | `[cache] backend` (memory/Redis) |
| Forge task queue | Periodic maintenance and user-visible async work all run here; no separate scheduler | `[operations]` dispatch interval and concurrency |
| Mail outbox | Outgoing mail is persisted first, then delivered by the dispatch loop with retries | `mail_outbox_dispatch_interval_secs` (default 5s) |
| Audit buffer | Admin actions and key protocol events enter a buffer and drain to the database asynchronously | Retention keys in [Audit config](/en/reference/config/runtime/audit/) |
| config sync subscription | In cluster mode, receives Redis reload hints and reloads runtime config | `[config_sync]` |
| Metrics provider | Prometheus pull or OTLP push, both gated by build features | `[observability]` |

## How requests flow

```mermaid
flowchart LR
  Client["Launcher / browser / server"] --> Proxy["Reverse proxy"]
  Proxy --> Listener["HTTP worker"]
  Listener --> Limit["Per-IP rate limiting<br/>four tiers, before auth"]
  Limit --> Auth["Authentication<br/>site JWT session / launcher bearer token"]
  Auth --> Route{"Route tree"}
  Route -->|"/api/v1"| Envelope["Site services<br/>unified envelope"]
  Route -->|"/api/yggdrasil"| Protocol["Protocol services<br/>authlib-injector format"]
  Envelope --> Repo["writer / reader"]
  Protocol --> Repo
  Repo --> DB[("Database")]
  Envelope --> Store[("Object storage")]
```

The order of an ordinary site request:

1. The reverse proxy forwards the request. `X-Forwarded-For` is trusted only when the direct peer is inside `network_trust.trusted_proxies`; otherwise the peer address is used.
2. The rate-limit middleware charges per-IP buckets in four tiers (`auth`, `yggdrasil_auth`, `public`, `api`), before authentication. Rejected requests get 429 with `Retry-After`.
3. Authentication resolves the credential: browsers use JWT sessions (cookie plus CSRF), launchers use the protocol-side bearer token. Roles, operator scopes, and email standing never enter the token — they are queried from the database on every request, so changes apply immediately.
4. `/api/v1` goes through the service layer and the unified envelope; `/api/yggdrasil` goes through the protocol services, whose errors are mapped by a dedicated protocol layer in the spec-compliant shape.
5. Database access is split by purpose: reads that decide a write happen inside the write transaction (lock the row, then recheck); pure reads use the reader.
6. Texture bytes, previews, and metrics text do not use the JSON envelope — they stream straight back.

## What runs in the background

Periodic maintenance and async work all run on the Forge task queue; `Admin -> Tasks` shows status with retry and cancel (operations detail in [Audit and background tasks](/en/admin/audit-tasks/)):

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

The four resident background workers divide the work like this:

| Background work | Rhythm | Notes |
| --- | --- | --- |
| Task dispatch loop | Wakes every `background_task_dispatch_interval_secs` (default 5s), backing off to 60s when idle | Each lane runs up to `background_task_max_concurrency` (default 4) tasks; the limit is the same for one process and the whole cluster |
| Mail outbox dispatch | Every `mail_outbox_dispatch_interval_secs` (default 5s) | Delivery success/failure states persist; records are cleaned up after their retention period |
| Audit drain | Async buffer, flushed when full or on a timer | Drain failures warn into the log; the audit writer's health is part of the health checks |
| Maintenance sweep | Every `maintenance_cleanup_interval_secs` (default 1 hour) | Audit, outbox, and finished-task cleanup are all Forge upkeep tasks, each with its own retention key |

The two texture-specific tasks matter most for operations: `yggdrasil-texture-cleanup` removes orphaned objects, and `yggdrasil-storage-consistency-check` compares records against stored objects. Never replace either by hand — deleting storage files directly fails the consistency check.

## How instances coordinate

`deployment.profile = "cluster"` means several full instances serve at once, with no primary/follower division: every instance has HTTP, task consumption, and all capabilities. Startup checks the four shared dependencies one by one and refuses to start if any is missing:

- PostgreSQL/MySQL database (SQLite does not support cluster)
- `cache.backend = "redis"`
- `config_sync.backend = "redis"`
- `object_storage.backend = "s3"` or `"minio"`

Coordination has exactly two mechanisms, both anchored on the database and Redis as the authorities:

- **Task lease/claim**: periodic maintenance, the mail outbox, audit cleanup, and the consistency check all have global side effects; Forge lease/claim guarantees one executor at a time, with no product-level primary/follower branches.
- **config sync reload hints**: after an admin saves a config change, Redis pub/sub tells the other instances which keys changed. The hint carries key names only, never values; each receiving instance reloads the full snapshot from the database itself. A process-level runtime ID is used to ignore its own echo.

Config sync fields and migration notes are in [Deployment profile and config sync](/en/reference/config/deployment/); profile selection in [Choosing a deployment profile](/en/start/choose-deployment/).

## What happens on shutdown

After receiving the stop signal, the process finishes in two stages, budgeted in `[worker]`:

1. **Drain in-flight requests** (`drain_timeout_secs`, default 20s): no new requests are accepted; requests already accepted run to completion. The readiness probe flips to 503 when draining starts so orchestrators pull the instance out of rotation; the liveness probe stays 200.
2. **Let background tasks finish** (`cancellation_timeout_secs`, default 5s): running tasks try to end within the budget; tasks still running when it expires are aborted and can be retried afterwards by their state.

The sum of both budgets may not exceed 24 hours, or startup is refused. Single instances rarely need to touch these values; the orchestrator's stop grace period should cover the sum, or shutdown gets cut off forcibly.

With `serve api` / `serve worker` split deployments, api processes claim no tasks and worker processes answer only the health probes — both budgets apply to both roles alike.

## Observation points

| Observation point | What it shows | Semantics |
| --- | --- | --- |
| `GET /health` | Liveness | 200 while the process role is live; 503 during initialization, draining, or when a local task worker has stopped |
| `GET /health/ready` | Readiness | 200 only when the database and cache checks pass; 503 when the database is unavailable or the cache is unhealthy (single deployments accept a degraded cache falling back to memory; cluster does not). The 503 body carries a stable code (`database.error` / `runtime.unavailable`, marked retryable), so orchestrators can gate traffic on it directly |
| `GET /health/metrics` | Prometheus scrape | Requires a `--features metrics` build; optional Basic auth (see [Observability](/en/reference/config/observability/)) |
| `Admin -> Overview` | Service health summary | Service state of the database, Yggdrasil auth, sessions, object storage, and texture storage |
| `Admin -> Tasks` | Background tasks | Whether periodic tasks run, failure reasons, retry history |
| `Admin -> Audit` | Admin and protocol behavior | Who did what to what; filterable, CSV export |

The running build identity can also be verified: `Admin -> About` or the CLI's `version` shows the deployed binary version.

## Which layer to inspect first

| Symptom | Check first |
| --- | --- |
| Launcher cannot find the auth server | Protocol root path, whether the proxy strips the ALI header |
| Login failures or a spike of 429s | Rate-limit tiers, `trusted_proxies`, account state |
| Join fails despite login | Whether the account has a profile, whether the token points at a deleted or renamed profile |
| Skins do not show | Public reachability of the texture URL, `skinDomains`, metadata after a key rotation |
| Texture 404 / consistency check failures | Database and object storage restored as a set, someone deleting files directly |
| Task backlogs or repeated failures | Failure reasons and dispatch concurrency under `Admin -> Tasks` |
| Odd behavior during rolling restarts | Is the readiness probe wired into the orchestrator; does the stop grace period cover both budgets |

Follow [Troubleshooting](/en/ops/troubleshooting/) for service-side symptoms — launcher and join issues live in the integration-side [Troubleshooting](/en/integration/troubleshooting/); look up codes and protocol error bodies in [Error Codes](/en/reference/errors/); backup and restore grouping principles in [Backup and Restore](/en/ops/backup/).
