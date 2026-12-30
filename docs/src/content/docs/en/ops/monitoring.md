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

## Prometheus scrape configuration

When Prometheus runs on the same host or network as AsterYggdrasil, scrape it with:

```yaml
global:
  scrape_interval: 15s

scrape_configs:
  - job_name: asteryggdrasil
    metrics_path: /health/metrics
    static_configs:
      - targets:
          - 127.0.0.1:3000
```

If Prometheus runs in Docker while the service listens on the host, use `host.docker.internal:3000` and add `extra_hosts: ["host.docker.internal:host-gateway"]` to the Prometheus container (Docker Desktop resolves it natively). When scraping requires Basic auth, configure `basic_auth.username` and `basic_auth.password_file` in the scrape job; never put the plaintext password in `prometheus.yml`.

## Docker Compose example

The following is a minimal Prometheus + Grafana compose example for Prometheus and Grafana in Docker with AsterYggdrasil listening on port `3000` on the host. Adjust network, ports, persistence directories, and access control for production.

```yaml
services:
  prometheus:
    image: prom/prometheus:v3.7.3 # Pinned to a verified example version; check config compatibility before upgrading.
    command:
      - --config.file=/etc/prometheus/prometheus.yml
      - --storage.tsdb.path=/prometheus
      - --web.enable-lifecycle
    ports:
      - "9090:9090"
    volumes:
      - ./prometheus.yml:/etc/prometheus/prometheus.yml:ro
      - prometheus-data:/prometheus
    extra_hosts:
      - host.docker.internal:host-gateway

  grafana:
    image: grafana/grafana:12.3.0 # Pinned to a verified example version; check config compatibility before upgrading.
    ports:
      - "3300:3000"
    environment:
      - GF_SECURITY_ADMIN_USER=admin
      - GF_SECURITY_ADMIN_PASSWORD=admin
    volumes:
      - grafana-data:/var/lib/grafana
    depends_on:
      - prometheus

volumes:
  prometheus-data:
  grafana-data:
```

`prometheus.yml`:

```yaml
global:
  scrape_interval: 15s
  evaluation_interval: 15s

scrape_configs:
  - job_name: asteryggdrasil
    metrics_path: /health/metrics
    static_configs:
      - targets:
          - host.docker.internal:3000
```

Once started, access:

- Prometheus: `http://localhost:9090`
- Grafana: `http://localhost:3300`

The example Grafana login is `admin` / `admin`. Change it to a strong dedicated password and restrict access to the Grafana admin UI in production.

## Grafana dashboard

This version uses **Aster Metrics v1**, profile namespace `com.astercosm.yggdrasil`, schema token `astercosm-metrics/v1`. Old metrics are no longer exported; upgrade application, Grafana JSON, collector filters, and custom alerting/recording rules together against the new schema — never add old and new schemas together, and do not rewrite old TSDB history. Product metrics and Forge infrastructure metrics register on the same instance-owned provider with the same resource labels; CPU is a cumulative seconds counter, HTTP volume comes from duration count, the status label is `http_response_status_code`, and DB errors have a non-empty `error_type`.

The docs site serves an importable Grafana dashboard JSON, and self-hosted docs sites distribute the same file under the site root:

```text
/grafana/asteryggdrasil-overview.json
```

Full online docs URL:

```text
https://yggdrasil.docs.astercosm.com/grafana/asteryggdrasil-overview.json
```

Import steps (Grafana's URL import field accepts only Grafana.com dashboard URLs or IDs, not an arbitrary site JSON URL, so download the file or copy the JSON content first):

1. Open Grafana
2. If no Prometheus datasource exists yet, add one under `Connections -> Data sources` with server URL `http://prometheus:9090` (the Prometheus container from the Compose example above), save it, and test the connection
3. Go to `Dashboards -> New -> Import`, download the JSON file above and use `Upload dashboard JSON file`, or paste its contents into `Import dashboard JSON`
4. Select the Prometheus datasource you created
5. Import `AsterYggdrasil Overview`

The dashboard includes:

- Overview: target liveness, process uptime, RSS, CPU, HTTP RPS, HTTP 5xx ratio
- Protocol: authenticate / refresh / validate / invalidate / signout and join / hasJoined traffic, error ratio, Yggdrasil HTTP latency, session-server error rate, session-forward server cache hit ratio
- Security: login and refresh events, login failure ratio, CAPTCHA challenge/verification outcomes, rate-limit decisions (including GCRA rejections and local fallback source), capability ban rejections, login failure reasons
- Texture: texture HTTP requests, storage backend (local/S3) operation rate and latency, consistency-check results, cleanup results, preview/blob cache events
- Runtime: task queue backlog and oldest task age, task transitions/retries/handler duration, mail outbox backlog, external operation latency, audit writer backlog/persisted/refused, database pools and queries, product cache hit ratios, scheduled task runs and failure state, sampler failure counts
- Cluster & Config: role readiness and degraded instances, runtime health status, config reload rate/latency/mutations, config_sync connection events, lease takeovers, process resources

Dashboard queries use these metric labels:

- `job`, `instance` (from Prometheus scrape targets)
- `service_name` (fixed `asteryggdrasil`), `service_namespace`, `service_version`
- `deployment_environment_name`, `aster_role` (`all` / `api` / `worker`)
- `service_instance_id`, `aster_metrics_schema_version`
- `http_request_method`, `http_route`, `http_response_status_code`, `error_type`
- `db_system_name`, `db_operation_name`, `db_client_connection_pool_name`, `db_client_connection_state`
- `action`, `outcome`, `reason`, `event`, `status`, `tier`, `source`
- `driver`, `operation`, `cache`, `result`, `task`, `scope`, `kind`, `component`, `system`, `category`

`job` and `instance` come from Prometheus scrape targets, not business labels written by the service. Some product metrics are periodic samples (database pool connections, mail outbox backlog, audit writer state, scheduled-task last-run timestamp/failure state, sampler failure counts — every 30 seconds); align `scrape_interval` with that cadence. Missing data means unknown or not applicable: the dashboard does not zero-fill. Raw process/backlog gauges stay per instance and must not be summed across instances; the `Scheduled Tasks Failing` summary intentionally sums failure indicators across the selected instances and tasks, and the `Operational Sampler Failures` panel shows failure rates by fixed sampling stage. OTLP users can forward the same metric names and labels through a collector to a Prometheus datasource; the dashboard itself requires a Prometheus datasource.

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
