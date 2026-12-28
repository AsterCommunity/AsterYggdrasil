---
title: "Troubleshooting"
description: "Service-side troubleshooting for AsterYggdrasil: startup refusals, readiness 503, config not taking effect, storage consistency failures, background task failures, and texture 404s."
---

This page covers the most common **service-operations** failures: the service won't start, `/health/ready` returns 503, config changes don't take effect, storage consistency checks fail, background tasks fail, textures 404.
Find your symptom below; no need to read the page through. **Integration-side** problems — launchers, joining servers, skins — live in the integration-side [Troubleshooting](/en/integration/troubleshooting/); the two pages reference each other instead of repeating content.

Before diagnosing, do two things:

1. Check what `/health` and `/health/ready` return — that alone tells you whether the database is unreachable or the process never finished assembly
2. Check the startup/runtime logs; the `code` in site API responses is a stable error code, and matching it in [Error Codes](/en/reference/errors/) beats reading English stack traces

No matter how urgent, do not edit the database directly or delete files in object storage by hand.

## The service won't start

Startup refusals always name the reason and the keys involved in the startup log. Common refusal causes, roughly by frequency:

### Config loading failures

1. The working directory is not the instance directory: `config.toml` is located by `--config-file` / `--data-dir` or the working directory, rules in [Operations CLI](/en/ops/cli/)
2. A mistyped key in an `ASTER__`-prefixed environment variable — misspelled keys are not ignored, they fail the load
3. The database URL cannot be parsed; a wrong SQLite path counts here too
4. An invalid entry in `network_trust.trusted_proxies`, or `private` written together with a range it already covers (naming the same network twice means nothing), see [Network Trust](/en/reference/config/network-trust/)

### Key-related refusals

- `auth.jwt_secret` or `secrets.master_key` still carries the `config.example.toml` sample value: delete the value and the next start generates a random one and writes it back
- A master key with leading/trailing whitespace, a weak key, or a malformed key: 32 to 1024 printable ASCII characters, no leading/trailing whitespace, at least 8 distinct characters
- Upgrade leftovers: the `ASTER__CONFIG_SYNC__TOPIC` variable, the `ASTER__AUTH__MFA_SECRET_KEY` variable, and the old `[texture_storage]` section name are all refused; handling in [Upgrade and Version Migration](/en/ops/upgrade/)

### Database-related refusals

- MySQL older than 8.0.19, MariaDB (even behind a `mysql://` URL), TiDB, or a server whose version cannot be read: refused at startup with the database untouched, reasons in the [Deployment Overview](/en/deploy/#supported-databases)
- `deployment.profile = "cluster"` with one of the four shared dependencies missing: refused with a per-item list of what is missing, see [Multi-Instance and Load Balancing](/en/deploy/multi-instance/)

### Saved settings out of range

Saved runtime settings whose values exceed the allowed range refuse startup and name the key (except values the upgrade converts first). Back up before touching the system settings table; field ranges live in the [configuration reference](/en/reference/config/).

### Case conflicts during upgrades

When upgrading from beta.2, usernames or profile names differing only in case refuse startup, with the conflicting groups listed; refused names print to stderr and never enter the logs. Handling steps in [Upgrade and Version Migration](/en/ops/upgrade/).

## `/health` 200 but `/health/ready` 503

`/health` only says the process role is alive. `/health/ready` checks the database and cache, and its 503 body carries a stable code — tell the cases apart by `code`:

- `database.error`: the database is unreachable. Check the connection string, network, and credentials first; for external databases confirm the listener and firewall
- `runtime.unavailable` (marked retryable): a dependency component is unhealthy. Single-instance deployments let the cache degrade to memory, so this usually means the database or assembly; in cluster the cache is a shared dependency and a degraded or unhealthy Redis returns 503 directly

Both cases should make the orchestrator drain traffic rather than restart the process: readiness returns to 200 on its own once the database or Redis recovers.

A draining process also reports 503 — readiness flips when graceful shutdown starts while liveness stays 200. That is [by design](/en/reference/runtime-architecture/#what-happens-on-shutdown), not a fault.

## Config changes not taking effect

Two classes:

- Static `config.toml` and `ASTER__` environment variables: a **process restart** is required
- Runtime config (`Admin -> System settings`): takes effect on save, no restart; items marked "requires restart" follow the on-page hint
- `[observability]` is a static section: exporter toggles need a restart

On multi-instance deployments there is no need to change runtime config per instance: save once and the config_sync reload hint tells the other instances to reload, see [Multi-Instance and Load Balancing](/en/deploy/multi-instance/#config-sync-reload-hints).

## Storage consistency check failures

When `yggdrasil-storage-consistency-check` reports missing objects or key mismatches, **do not rerun `yggdrasil-texture-cleanup` right away** — cleanup only removes orphan objects with no database reference; it does nothing for missing objects and can turn a recoverable situation into data loss.

Confirm in this order:

1. Was a backup restored recently, and only half of it (database without objects, or objects without the database)? This is the most common cause — complete the set from the same point in time
2. Did anyone bypass the service layer and delete object-storage files, or did a local mount disappear? Refill the objects from backup
3. Are the database and object storage now at the same point in time?

Once refilled, rerun the task and confirm it is clean. Diagnosis details in [Audit and Tasks](/en/admin/audit-tasks/#how-to-confirm-tasks-are-running) and [Object Storage](/en/admin/object-storage/#cleanup-and-consistency).

## Background tasks failing or retrying

The judgement order under `Admin -> Tasks`:

1. Read the summary row: status, last activity time, and error digest
2. Expand the task for step-by-step details, durations, and retry info
3. Retry failed tasks with the retry button; cancel tasks you confirm are still running
4. History cleanup only removes finished records; queued, processing, and retrying tasks are never deleted

A single failed task retrying is the normal mechanism (at-least-once semantics; timed-out tasks are aborted and retried by status); what deserves attention is **the same task failing repeatedly** and **long queues**. Task cadence and concurrency ceilings in [Tasks and Maintenance](/en/reference/config/runtime/operations/).

## Texture 404s and orphan objects

When players report "skins not loading", start with the texture-404 section of the integration-side [Troubleshooting](/en/integration/troubleshooting/) — that side is usually public URLs and `skinDomains`. On the service side, verify:

- Whether the objects still exist: has the consistency check reported missing objects
- Whether orphan objects exist: `yggdrasil-texture-cleanup` removes objects without database references — **when its deletion count spikes, check first whether bulk deletion was triggered** instead of reading it as normal variance
- Whether the database and object storage were restored as a set (previous section)

Never substitute manual work for these tasks: deleting storage files by hand makes the consistency check fail, see [Object Storage](/en/admin/object-storage/#cleanup-and-consistency).

## Post-upgrade anomalies

Post-upgrade startup errors, setting ranges, and case conflicts all have matching handling in the [Upgrade and Version Migration](/en/ops/upgrade/) checklist; follow the key named in the error instead of improvising in the database.

## Still stuck

Collect the information in this order, then open an issue or hand it to the site admin:

1. Log excerpts from before and after the symptom (about 50 lines each), with the original error codes kept
2. The complete `/health/ready` response body — do not strip its `code` field
3. The failure reason of the related task under `Admin -> Tasks`, as a screenshot or export
4. Open an issue at [GitHub Issues](https://github.com/AsterCommunity/AsterYggdrasil/issues) with the deployment shape (Docker / systemd, single instance / cluster) and a timeline of the symptom
