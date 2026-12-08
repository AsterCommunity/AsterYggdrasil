---
description: AsterYggdrasil upgrade checklist covering backups, config changes that refuse startup, manual config edits, database migration notes, and post-upgrade checks.
---

# Upgrade Checklist

This page lists what to do before and after upgrading an AsterYggdrasil instance. The section for the upcoming release lists every change that needs operator action. Read the [changelog](https://github.com/AsterCommunity/AsterYggdrasil/blob/master/CHANGELOG.md) for the full list of changes.

::: warning Back up before upgrading
Upgrades run irreversible database migrations at startup. Back up `config.toml`, the database and the object storage backend before starting the new release. The only way to roll back is to restore that backup.
:::

## Every Upgrade

1. Read the version's section in the changelog, especially **Breaking Changes**.
2. Back up `config.toml`, the database and the object storage backend as one set (see [What to Back Up](/en/deployment/#what-to-back-up)).
3. Make sure the database account can create and alter tables: startup applies the migrations.
4. Edit `config.toml` for every change listed below **before** starting the new release.
5. Stop the old release, start the new one and watch the logs until the service is listening without migration errors.
6. Run the checks under [After Upgrading](#after-upgrading).

## Next Release (Unreleased)

### Stop Every Instance

This release is a hard cutover; a rolling upgrade is not supported. Stop every API and worker instance before the first new instance starts:

- Runtime config, the mail outbox, audit logs, scheduled tasks and runtime leases move to AsterForge's own tables. The migration copies the rows and drops the old tables, so an old instance still running would lose them.
- The maintenance lease, config reload messages and scheduled task keys move to the `com.astercosm.yggdrasil` namespace. Old and new instances would each take the lease and ignore each other's reload hints.

### Config Changes That Refuse Startup

The new release refuses to start, with an error naming the setting, when any of these applies. Settings checked when the config loads stop startup before any migration runs; the cache and Redis checks run after the database migrations, so fix them and start the new release again rather than the old one.

| Setting | Refused when | Checked | What to do |
| --- | --- | --- | --- |
| `[logging]` `format`, `file`, `enable_rotation`, `max_backups` | Any of these keys is present in `config.toml` or an `ASTER__LOGGING__*` override. Earlier releases wrote them into the generated `data/config.toml`, so almost every instance has them | Config load | Replace them with `[[logging.outputs]]` (table below). The error prints the replacement built from your values |
| `network_trust.trusted_proxies` | An entry is not a valid IP address or CIDR range | Config load | Fix or remove the entry |
| `[cache]` | The backend is unknown, the Redis URL is malformed, or Redis refuses the login, in every deployment profile | After migrations | Fix the setting. A `single` instance still starts on a memory cache while Redis is only unreachable |
| `rate_limit.redis_eviction` (default `require_no_eviction`) | The Redis cache may evict keys (`maxmemory` set with a policy other than `noeviction`) | After migrations | Set `maxmemory-policy noeviction` on Redis, or set `rate_limit.redis_eviction = "accept_eviction_risk"` |

### Config Changes Migrated Automatically

None in this release. Every config change below needs a manual edit.

### Config Changes That Need a Manual Edit

`[logging]` outputs, before → after:

| Before | After |
| --- | --- |
| `format = "text"` with `file = ""` | `[[logging.outputs]]` with `kind = "console"` and `format = "text"` |
| `format = "json"` | `format = "json"` on the output; any other earlier value was text |
| `file = "logs/aster.log"` | `[[logging.outputs]]` with `kind = "file"` and `path = "logs/aster.log"`, in place of the console output (add a console output as well to keep both) |
| `enable_rotation = true` (the earlier default) | `rotation = "daily"` on the file output |
| `enable_rotation = false` | `rotation = "never"`, and no `retention` |
| `max_backups = 5` (the earlier default) | `retention = 5` on a rotated file output |
| `level = "info"` | Unchanged: `level` is one of `off`, `error`, `warn`, `info`, `debug`, `trace`; per-module levels go in `targets` |

For the earlier generated defaults, the result is:

```toml
[logging]
level = "info"

[[logging.outputs]]
kind = "console"
format = "text"
```

Log queries on fields that Forge events emit need updating too, for example `task.name` became `task`.

### Database Migration Notes

- **Public-id check before the imports.** Migration `m20261207_000001_require_canonical_public_ids` stops the upgrade if any `users.public_uuid` is not a canonical lowercase UUID v4, listing up to 20 user ids. At that point Forge's own tables are already created; the product tables and the old tables are untouched. Fix the listed accounts and start again.
- **The Forge table imports are irreversible.** Migrations `m20261208_000001` to `000005` copy the rows into the `aster_forge_*` tables and drop the old ones. Roll back by restoring the backup.
- **Everyone signs in again once.** Migration `m20261208_000006_end_integer_subject_sessions` deletes every stored refresh session, so each web session ends once. Yggdrasil launcher tokens are not affected.
- **Redis must not evict keys.** With the Redis cache, rate limits are shared by every instance, and startup checks the Redis eviction policy (see the table above). Managed Redis services often default to an evicting policy such as `volatile-lru`.
- **Panel URLs moved to `/app`.** Reset and invitation emails sent before upgrading still link to the old paths; request a new email after upgrading.

## After Upgrading

1. `GET /health` returns 200, and `GET /health/ready` reports ready.
2. Sign in to the web panel (expected: once, as above) and open the admin panel.
3. Log in with a real launcher and join a test server once; check that skins load.
4. Check the logs for migration errors and for the configured log outputs.

## If the Upgrade Fails

- **A config load refusal** (`[logging]`, `network_trust`): the error names the setting. Fix `config.toml` and start again; nothing has been migrated yet.
- **A cache or Redis refusal**: the database has already been migrated. Fix the setting and start the new release again; do not go back to the old release without restoring the backup.
- **A migration error**: read the error in the logs. The public-id check stops before any irreversible import. After a later failure, restore the backup before starting the old release again, because the old release does not understand the migrated schema.
