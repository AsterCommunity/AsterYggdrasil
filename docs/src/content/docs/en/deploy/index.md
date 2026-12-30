---
title: "Deployment Overview"
description: AsterYggdrasil deployment overview organized as scenario routing, pre-launch checks, supported databases, the multi-instance boundary, and offline database migration.
---

:::tip[What this page does]
Pick a main path for your situation first, then follow its page:

| Situation | Fits | Main path |
| --- | --- | --- |
| First contact, get the chain working | Want to see a skin on your own server locally | [Getting Started](/en/start/quick-start/) |
| Single-instance Docker | One server, a small skin site | [Docker Deployment](/en/deploy/docker/) |
| Long-lived Linux servers | No container runtime on the host | [Single-Instance systemd](/en/deploy/systemd/) |
| Rather not manage a server | Hand it to a hosting platform | The [Railway template](https://railway.com/deploy/asteryggdrasil) (PostgreSQL + persistent volume provisioned) |
| Multi-instance shared state, high availability | Horizontal scaling or instance resilience | [Multi-Instance and Load Balancing](/en/deploy/multi-instance/) |
| Already running a Kubernetes cluster | Helm/Kustomize replicas and HPA | [Kubernetes Deployment](/en/deploy/kubernetes/) |
| Frontend on a CDN or static host | Split static assets from the backend process | [Frontend on a CDN](/en/deploy/frontend-cdn/) |
| Deployed already, going live | Work through the launch checks | [Check Before Launch](#check-before-launch) on this page |
| Operations from the shell | Switching database backends, scripting operations | The [Operations CLI](/en/ops/cli/) |
| Upgrading from beta.2 or earlier | Existing instances | [Upgrading to beta.3](/en/ops/upgrade/) |

Want to see it running first? Try the [live demo](https://demo.yggdrasil.astercosm.com/) (Railway-hosted demo instance, PostgreSQL + persistent volume).
Undecided? Read [Choosing a Deployment Shape](/en/start/choose-deployment/) first.
:::

AsterYggdrasil ships as a single service: the admin panel, the public texture library, and the Yggdrasil API are all provided by one process.
Three things matter most in a deployment:

- Keep the service running steadily.
- Make texture URLs and the launcher discovery entry genuinely reachable from clients.
- Keep the database and the texture objects safe, together.

## Check Before Launch

A container that starts is not a site that is live. Launchers, Minecraft clients, and servers all reach AsterYggdrasil over the network, and every item below is a real promise: the site answers on its HTTPS domain, texture URLs resolve for clients, and data can be restored. Going live with an unchecked item means the gap surfaces when a player signs in or loads a skin.

### Public URLs and launcher discovery

- The site is reachable through an HTTPS domain.
- `/api/yggdrasil` returns metadata.
- The homepage `/` keeps the `X-Authlib-Injector-API-Location` response header.
- `public_site_url` or `yggdrasil_public_base_url` can produce client-reachable texture URLs.
- `skinDomains` covers the host used by texture URLs.

Texture URLs are written into the Yggdrasil `textures` property, and clients load skins from whatever address they receive, so the address must be an absolute URL the client can reach, for example:

```text
https://skin.example.com/api/yggdrasil/textures/{hash}
```

If that address resolves only on the server host itself, launchers and Minecraft clients cannot load skins. When skins fail to load, check the public URL and reverse proxy configuration first.

### Restorable data

- The database, `config.toml`, and the object storage backend are persisted or recoverable.

Back up at least:

- Database.
- `config.toml` or equivalent secret/config records.
- Object storage backend. The local backend usually uses a path similar to `data/storage`; S3/MinIO deployments must back up bucket objects and matching config.

Restore the database and object storage as a set. Restoring only the database can produce missing objects; restoring only objects can produce orphan objects.

## Supported Databases

| Database | Support |
|---|---|
| SQLite | Supported (the default, for a single instance) |
| PostgreSQL | Supported |
| MySQL | Supported, **8.0.19** or newer |
| MariaDB | Not supported |
| TiDB | Not supported |

After connecting and before running any migration, the service checks the database server's version. MySQL older than 8.0.19, MariaDB (even behind a `mysql://` URL), TiDB, and a server whose version cannot be read are refused at startup with an error that says why, and the database is left untouched.

Why: AsterForge relies on `CHECK` constraints, which MySQL enforces only from 8.0.16, and on row constructors in derived tables, which need 8.0.19. MariaDB and TiDB number their versions differently from MySQL, and their expression indexes and these SQL features do not behave compatibly.

## Recommended Path

1. Complete [Getting Started](/en/start/quick-start/) locally for accounts, profiles, and textures.
2. Prepare a domain name and HTTPS.
3. Mount `/data` using [Docker Deployment](/en/deploy/docker/).
4. Configure `public_site_url`; use `yggdrasil_public_base_url` only when you need an advanced path or host override.
5. Log in with a real launcher and join a test server once.
6. Back up the database, `config.toml`, and object storage backend.

## Multiple Instance Boundary

Periodic maintenance, mail outbox dispatch, audit cleanup, and texture consistency checks have global side effects. Keep the default `profile = "single"` for a single instance, which allows the cache to fall back to memory on failure; use `profile = "cluster"` for horizontal scaling or multi-instance resilience — it requires PostgreSQL/MySQL, Redis cache, Redis config-sync, and S3/MinIO all in place, refuses to start with any of them missing, and returns 503 on readiness when Redis is degraded or unhealthy. Forge runtime lease/claim coordinates periodic tasks, mail outbox dispatch, audit cleanup, and texture consistency tasks without a product-level primary/follower branch.

The full shared-dependency list, config sync, traffic draining, and acceptance are in [Multi-Instance and Load Balancing](/en/deploy/multi-instance/).

## Offline Database Migration

This section is the dense operating procedure for `aster_yggdrasil database-migrate`; read it end to end before running anything. The command ships in default builds and copies all database data between SQLite, PostgreSQL, and MySQL. The full command reference — options, output formats, confirmation semantics, exit codes — is in the [Operations CLI](/en/ops/cli/). Stop all API and worker instances, back up the source, and prepare an empty target database. Keep both database services reachable throughout migration and verification, while all API instances, workers, and other writers remain stopped.

Keep the source unchanged during interruptions as well, until resume and verification finish. Checkpoints compare schema and row counts, not a data snapshot or field-by-field fingerprint. If source writes resumed during an interruption, migrate again into a new empty target rather than resuming the old checkpoint.

The source must already have every schema migration from the current build applied. Stop other instances and writers, then run the current binary with the original configuration, for example: `aster_yggdrasil --config-file /path/to/existing/config.toml serve api`. Deployments using `ASTER_CLI_DATA_DIR` or `--data-dir` should retain that setting without adding the conflicting `--config-file` option. Startup applies schema migrations before serving. Confirm the service is listening without migration errors, stop this process, and take a fresh source backup before copying. Docker deployments must retain the original `/data` mount and configuration while running the current binary.

Supply `ASTER_CLI_SOURCE_DATABASE_URL` and `ASTER_CLI_TARGET_DATABASE_URL` through your existing secret manager. Alternatively, in Bash read each URL without echoing it or typing it into shell history:

```bash
read -r -s -p "Source database URL: " ASTER_CLI_SOURCE_DATABASE_URL; printf '\n'
read -r -s -p "Target database URL: " ASTER_CLI_TARGET_DATABASE_URL; printf '\n'
export ASTER_CLI_SOURCE_DATABASE_URL ASTER_CLI_TARGET_DATABASE_URL
```

The command also needs the instance's `secrets.master_key` (the key generated with the Forge beta.1 upgrade and backed up alongside the database): the target's schema migrations seal with it. Supply it with `--master-key` or `ASTER_CLI_MASTER_KEY`. The instance that later serves the target must use the same key; a shipped sample value, a key padded with whitespace, or a malformed key is refused before any database is contacted.

Typing a full URL in an `export` command can still save its password in shell history. Start with a preview:

```bash
aster_yggdrasil database-migrate --dry-run --output-format pretty-json
```

Confirm that preview succeeded and review its report before running apply separately:

```bash
aster_yggdrasil database-migrate --yes --output-format pretty-json
```

After apply succeeds, run the read-only verification:

```bash
aster_yggdrasil database-migrate --verify-only --output-format pretty-json
```

Explicit `--source-database-url` / `--target-database-url` flags are also supported. SQLite previews require an existing target file, which may be empty; previews create no tables. Apply can create a target SQLite file. SQLite endpoints must be persistent files; memory modes and nested URL prefixes are rejected. After a failure, rerun with the same URLs to resume from the target checkpoint. Relative SQLite URLs resolve against the working directory, so resume from the original directory or use an absolute path from the first run. Change the deployment database configuration and restart only after reviewing a report with `ready_to_cutover = true`. Verification checks row counts, unique constraints, and foreign-key definitions (including delete/update actions) and integrity; it does not compare every field value.

This command targets the schemas created by this product; it does not certify the equivalence of manually customized collations or deferred SQLite constraints. Both MySQL endpoints must be MySQL 8.0.19 or newer, the same requirement as the service itself (see [Supported Databases](#supported-databases)); MariaDB, TiDB, and older MySQL versions are refused before target writes. Custom partial/expression unique indexes, MySQL prefix unique indexes, cross-database/cross-schema foreign keys, PostgreSQL non-MATCH-SIMPLE or deferrable foreign keys, PostgreSQL NULLS NOT DISTINCT unique indexes, and exact-decimal source columns are rejected explicitly. MySQL JSON conversions are compared with the database's actual parsed result; numeric changes or duplicate object keys reject the batch.

PostgreSQL targets must use a direct connection or session pooling. PgBouncer transaction/statement pooling is unsupported because migration exclusion depends on the same database session; the command does not guess the proxy deployment mode. SQLite read-only connections perform no product-table, checkpoint, or schema writes, but SQLite may create `-wal` / `-shm` sidecar files in WAL mode. Read-only preview is not a directory-level zero-write guarantee. Cross-backend collation equivalence certification, proxy detection, and WAL snapshot policy are deferred to [Forge #104](https://github.com/AsterCommunity/AsterForge/issues/104), retaining Drive's product-schema migration boundary for now. Same-backend MySQL verification compares the actual collations of unique-key columns.

This command migrates the database only. Texture objects are not moved, and their `storage_key` values remain unchanged.

If schema initialization fails before creating a checkpoint, first confirm that the target is dedicated to this migration, then recreate an empty target database. Rerun apply with the same URLs and original working directory whenever this migration has a valid, unfinished checkpoint. Relative SQLite URLs resolve against the working directory; use an absolute path from the first run if the command may be resumed elsewhere. This includes interruptions after the last data batch or before sequence reset/final checkpoint persistence. If a retry reports that the checkpoint is already completed, the final commit may have succeeded while its response was lost; do not recreate the target, and use `--verify-only` instead.

Only one apply can hold a target at a time. SQLite retains a `.migration.lock` file beside the database; the OS releases the lock when the process exits. Do not delete that file during migration. On Unix, SQLite targets with multiple hard links are rejected so alternate paths cannot bypass this lock. Copy tables require primary keys for deterministic batch/resume ordering.

## After Deployment: the Operations Life Cycle

Going live is the beginning. What to verify after startup, what to watch day to day, how to back up, and where to look when something breaks all live in the [Operations Overview](/en/ops/) section, organized by life cycle:

- [Operations Overview](/en/ops/): the entry to first-start checks, the launch checklist, monitoring, backup and restore, upgrades, and troubleshooting
- [Upgrading to beta.3](/en/ops/upgrade/): the Forge account kernel migration cannot be rolled back; read the whole pre-upgrade checklist before touching anything
- The [Operations CLI](/en/ops/cli/): serve roles, password hashing, and the database-migrate reference
- [Troubleshooting](/en/ops/troubleshooting/): service won't start, readiness 503, and consistency-check failures by symptom; launcher, skin, and join issues in the integration-side [Troubleshooting](/en/integration/troubleshooting/)
- [Object Storage](/en/admin/object-storage/): where textures and uploaded avatars live
- [Config and Keys](/en/reference/config/): the full reference for public URLs and other settings
