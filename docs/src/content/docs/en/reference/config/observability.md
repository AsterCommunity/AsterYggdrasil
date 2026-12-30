---
title: "Observability"
description: "AsterYggdrasil's Prometheus scraping and OTLP export, including feature gating and Basic authentication."
---

AsterYggdrasil supports two metrics exports, independent of each other and usable together:

- **Prometheus** (pull): the service exposes a scrape endpoint at `/health/metrics`, pulled by a Prometheus server.
- **OTLP metrics** (push): the service pushes metrics over OTLP HTTP to a collector on a fixed interval.

Both are controlled by the static `[observability]` section; changes take effect at restart. If you are not wiring up monitoring, skip this page entirely. If you are, read the feature gating below first — a section enabled in config but not compiled into the build is ignored wholesale, leaving only a startup `warning`.

## Feature gating

Two build features decide which exporters exist:

| feature | What it provides |
| --- | --- |
| (default build) | neither |
| `--features metrics` | the Prometheus exporter and its Basic authentication |
| `--features otlp-metrics` | the OTLP exporter |
| `--features full` | everything, including metrics and otlp-metrics |

Key semantics: **configuration never forces a build to have an exporter it was not compiled with**. When the config loads, an exporter section this build lacks is zeroed out and ignored — a config file written for a `full` build boots a default build without failing; the corresponding section just does not apply. A build that did compile a feature honors that section's `enabled = true` as usual. The zeroing leaves a startup `warning` (the exporter is configured but this build lacks its feature) — the one signal that configured metrics do not apply. The default images ship without both features: the `-metrics` image variants only add Prometheus, and OTLP needs a self-built image with `otlp-metrics`.

## The base section

```toml
[observability]
# Replaces ASTER_DEPLOYMENT_ENVIRONMENT; override with ASTER__OBSERVABILITY__ENVIRONMENT.
environment = "production"

[observability.prometheus]
# Requires --features metrics. Scrape /health/metrics on the service listener.
# Restrict access to the scrape path with a reverse proxy or a private network.
enabled = false

[observability.otlp_metrics]
# Requires --features otlp-metrics. Use the complete OTLP HTTP metrics URL.
enabled = false
endpoint = "http://127.0.0.1:4318/v1/metrics"
interval_seconds = 60
timeout_seconds = 5

[observability.otlp_metrics.headers]
# Optional HTTP headers, such as Authorization. Use HTTPS with credentials.
```

| Option | Default | Meaning |
| --- | --- | --- |
| `environment` | `"production"` | Deployment environment label reported with the metrics resource (to tell staging and production apart) |
| `[observability.prometheus]` | `enabled = false` | Prometheus exporter switch |
| `[observability.otlp_metrics]` | `enabled = false` | OTLP exporter switch and push settings |

`environment` is validated only when at least one exporter is actually enabled: non-empty after trimming, at most 128 bytes, no control characters. With every exporter disabled the value is not validated and never blocks startup.

## Prometheus

```toml
[observability.prometheus]
enabled = true
```

When enabled (on a `--features metrics` build), the service exposes this on its own HTTP listener:

```text
GET /health/metrics
```

It shares the listener with `/health` and `/health/ready`; no separate port is needed. The route has no browser-session authentication — treat it as an infrastructure endpoint. See [Monitoring](/en/ops/monitoring/) for the official Grafana dashboard, Prometheus scrape configuration, and minimal Docker Compose example.

### Protecting the scrape path

Out of the box the scrape endpoint relies on the network boundary. Use both of these:

- **Network boundary**: restrict `/health/metrics` at a reverse proxy to the Prometheus server's origin, or scrape only over a private network.
- **Basic authentication**: below.

### Basic authentication

```toml
[observability.prometheus]
enabled = true

[observability.prometheus.basic_auth]
enabled = true
username = "prometheus"
password_hash = "$argon2id$v=19$m=19456,t=2,p=1$…"
```

| Option | Default | Meaning |
| --- | --- | --- |
| `[observability.prometheus.basic_auth]` | none (the block may be omitted) | Optional Basic auth; requires `[observability.prometheus]`. Enabling it while the exporter is off refuses startup |
| `enabled` | `false` | Whether scrape requests must carry Basic credentials |
| `username` | `"prometheus"` | Basic username. Non-empty, without `:`, no control characters, at most 256 bytes (`:` would split the Basic payload) |
| `password_hash` | empty | An Argon2id PHC verifier (not the plaintext). Must be a valid Argon2id PHC string of at most 1024 bytes |

Generate `password_hash` with the bundled CLI command (terminal input is masked; piped stdin also works):

```bash
printf '%s' 'YOUR_SCRAPER_PASSWORD' | aster_yggdrasil hash-password
# prints one $argon2id$… PHC string; put it into password_hash
```

Failed credentials get the same empty `401` (with a Basic challenge) whether the username or the password was wrong. Configured values are validated offline at startup (no Argon2 run, no work memory allocated); a malformed or oversized verifier refuses startup without echoing the verifier. `Debug` output redacts both the username and the verifier.

A disabled `[observability.prometheus.basic_auth]` block may hold staged values without blocking startup; validation only applies while `enabled = true`.

## OTLP metrics

```toml
[observability.otlp_metrics]
enabled = true
endpoint = "https://otel.example.com/v1/metrics"
interval_seconds = 60
timeout_seconds = 5

[observability.otlp_metrics.headers]
Authorization = "Bearer YOUR_TOKEN"
```

| Option | Default | Meaning |
| --- | --- | --- |
| `endpoint` | `http://127.0.0.1:4318/v1/metrics` | The complete OTLP HTTP metrics URL (through `/v1/metrics`); `http`/`https`, with a host, without userinfo/query/fragment |
| `interval_seconds` | `60` | Export interval (1 second to 1 hour) |
| `timeout_seconds` | `5` | Per-request export timeout; must be positive, at most 60 seconds, and not exceed the export interval |
| `[observability.otlp_metrics.headers]` | empty | Static HTTP headers attached to every export request (at most 16, values up to 4096 bytes); `content-type`, `content-length`, `host`, `connection`, and `transfer-encoding` are refused |

Pair a credential header such as `Authorization` with an `https` endpoint. An `https` endpoint requires a build with a TLS backend (the organization standardizes on `aws-lc-rs`); a build without one refuses `https` endpoints at startup.

The OTLP exporter connects to the collector directly; the product's outbound HTTP policy does not apply to it.

## Environment overrides

Every `[observability]` key can be overridden with an `ASTER__`-prefixed environment variable; nested sections chain double underscores:

```bash
export ASTER__OBSERVABILITY__ENVIRONMENT=staging
export ASTER__OBSERVABILITY__PROMETHEUS__ENABLED=true
export ASTER__OBSERVABILITY__PROMETHEUS__BASIC_AUTH__USERNAME=prometheus
export ASTER__OBSERVABILITY__OTLP_METRICS__ENDPOINT=https://otel.example.com/v1/metrics
```

Environment variables take precedence over `config.toml`. The legacy `ASTER_DEPLOYMENT_ENVIRONMENT` has been replaced by `ASTER__OBSERVABILITY__ENVIRONMENT`.

## Startup behavior summary

- Every exporter off (the default): the metrics provider is a Noop; nothing is collected and `environment` is not validated.
- The config enables an exporter this build lacks: that section is ignored and the service starts normally; double-check that the build features match the configuration's intent.
- The config enables an exporter this build has: after validation the exporter starts; failed validation (identity fields, endpoint, timeouts, Basic auth dependencies, …) refuses startup and names the field.

Changes to `[observability]` take effect at restart.
