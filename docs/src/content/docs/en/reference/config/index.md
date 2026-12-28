---
title: "Configuration Reference"
description: "AsterYggdrasil configuration splits into static config (config.toml) and runtime settings (system_config). This page is the mental model and field-page index."
---

Before changing anything, work out which side you are touching — the two have completely different mental models:

- Static config lives in `data/config.toml` and decides how the service starts: deployment shape, listen address, database, cache, object storage, logging, rate limiting, and so on. Changes require a process restart.
- Runtime settings live in the `system_config` table: site-wide rules adjusted through the admin surface after startup — Yggdrasil policy, public URLs, upload switches, token policy, and signing keys. Saving takes effect immediately (hot reload), no restart.

## Where to change what

| What you want to do | Where |
| --- | --- |
| Listen address, database, cache, object storage, logging, rate limiting, deployment shape | Static config sections (this section) |
| Wire up Prometheus scraping or OTLP export | [Observability](/en/reference/config/observability/) |
| Public site URLs, Yggdrasil URLs, skinDomains, signing keys | [Yggdrasil Protocol](/en/reference/config/runtime/yggdrasil/) |
| Registration, login, captcha, mail-dependent policies | [Auth and Sessions](/en/reference/config/runtime/auth/) |
| SMTP and mail templates | [Mail](/en/reference/config/runtime/mail/) (also editable on the admin "Mail" page) |
| S3/MinIO buckets and public-read CORS | [Object Storage](/en/admin/object-storage/) |
| Custom frontend or landing page | [Frontend Config](/en/reference/config/frontend/) and [Custom Frontend](/en/admin/custom-frontend/) |
| Multi-instance shared state | [Deployment and Config Sync](/en/reference/config/deployment/) and [Docker Deployment](/en/deploy/docker/) |

Rule of thumb: things the service must know before it starts go into `config.toml`; rules adjusted once the service is up go through the admin console or the Admin Config API. When unsure, ask whether the value must still hold while no process exists.

## The config file

On first start, if there is no `data/config.toml` in the working directory, a default config is generated and two auto-generated secrets are written back into it: `auth.jwt_secret` and `secrets.master_key`.

Config precedence:

```text
ASTER__ environment variables  >  config.toml  >  built-in defaults
```

- Environment variables are named `ASTER__<SECTION>__<KEY>`, with double underscores joining nested sections, e.g. `ASTER__OBSERVABILITY__PROMETHEUS__ENABLED`. Values parse as TOML scalars (`true`/numbers); everything else is read as a string.
- There are no other config channels: `.env` file loading has been removed, do not use it. `ASTER_CLI_*` variables (such as `ASTER_CLI_CONFIG_FILE`, `ASTER_CLI_DATA_DIR`, `ASTER_CLI_MASTER_KEY`) are inputs to the operations CLI, not service config.
- `--config-file` points at a config file directly and `--data-dir` points at an instance data directory (whose `config.toml` is used); the two are mutually exclusive.

Relative paths (`server.temp_dir`, `object_storage.local_root`, `frontend.app_dir`, `frontend.landing_dir`, the file part of SQLite URLs) resolve against the directory containing the config file; a resolution that escapes the instance root refuses to start. For `data/config.toml` the instance root is the parent of `data/`.

## Static config

Every section has defaults, so `config.toml` only needs the overrides; an empty file still starts. Unknown sections or keys refuse to start — typos are never silently ignored.

Config keys written by older releases migrate automatically at startup and rewrite the file (the original is backed up as `config.toml.bak-*`), for example the legacy top-level `[logging]` keys and the removed `[config_sync].topic`; deprecated keys set through environment variables (`ASTER__*`) refuse to start and must be unset instead. The migration list lives in `src/config/loader/migrations.rs`.

Minimal example:

```toml
[server]
host = "127.0.0.1"
port = 3000

[database]
url = "sqlite://asteryggdrasil.db?mode=rwc"

[cache]
backend = "memory"
```

Static section index (one field table per section; enter the page for the section you are changing):

| Section | Page |
| --- | --- |
| `[deployment]`, `[config_sync]` | [Deployment and Config Sync](/en/reference/config/deployment/) |
| `[server]`, `[worker]` | [Server and Processes](/en/reference/config/server/) |
| `[database]` | [Database](/en/reference/config/database/) |
| `[auth]`, `[secrets]` | [Auth Keys and Master Key](/en/reference/config/auth/) |
| `[cache]` | [Cache](/en/reference/config/cache/) |
| `[object_storage]` | [Object Storage](/en/reference/config/object-storage/) |
| `[logging]` | [Logging](/en/reference/config/logging/) |
| `[observability]` | [Observability](/en/reference/config/observability/) |
| `[network_trust]` | [Network Trust](/en/reference/config/network-trust/) |
| `[rate_limit]` | [Rate Limiting](/en/reference/config/rate-limit/) |
| `[frontend]` | [Frontend Config](/en/reference/config/frontend/) |

## Runtime settings

Runtime settings are managed in groups through the Admin Config API and take effect on save (hot reload). The field index is in the [Runtime Overview](/en/reference/config/runtime/).
