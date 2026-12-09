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
4. Make the manual edits listed for the release **before** starting it, and unset the environment variables it refuses.
5. Stop the old release, start the new one and watch the logs until the service is listening without migration errors.
6. Run the checks under [After Upgrading](#after-upgrading).

## Next Release (Unreleased)

### Stop Every Instance

This release is a hard cutover; a rolling upgrade is not supported. Stop every API and worker instance before the first new instance starts:

- Runtime config, the mail outbox, audit logs, scheduled tasks and runtime leases move to AsterForge's own tables. The migration copies the rows and drops the old tables, so an old instance still running would lose them.
- The maintenance lease, config reload messages and scheduled task keys move to the `com.astercosm.yggdrasil` namespace. Old and new instances would each take the lease and ignore each other's reload hints.

### Upgrade Floor

None: every released version upgrades directly to this one.

### Config Changes That Refuse Startup

The new release refuses to start, with an error naming the setting, when any of these applies. Every one of these checks runs before the database migrations, so a refused start leaves the database as it was.

| Setting | Refused when | What to do |
| --- | --- | --- |
| `ASTER__LOGGING__FORMAT`, `ASTER__LOGGING__FILE`, `ASTER__LOGGING__ENABLE_ROTATION`, `ASTER__LOGGING__MAX_BACKUPS`, `ASTER__CONFIG_SYNC__TOPIC` | The variable is set, in any case and with `__` or `.` between the parts (config-rs reads all of them). Environment variables are never rewritten | Unset it; the error names what replaces it (`[[logging.outputs]]`, or nothing for the topic) |
| Any `ASTER__` variable | Two variables set the same key, or one sets a key and another something below it (`ASTER__AUTH__JWT_SECRET` and `aster__auth.jwt_secret`): config-rs would apply them in random order | Keep one; the error names both variables and the key |
| `[logging]` `format`, `file`, `enable_rotation`, `max_backups` | They cannot be migrated: `outputs` is set as well, `format` is neither `text` nor `json`, `max_backups = 0`, or a value has the wrong type | Rewrite the section by hand (table below) |
| `config.toml` | A migration applies but the file is read-only, a link, or mounted into the container as a single file (startup replaces the file, which such a mount does not allow) | Make the file writable, mount its directory instead of the file, or apply the changes below by hand |
| `[auth]` `jwt_secret`, `mfa_secret_key`, `signature_key_secret_key`, `verification_secret_key` | A key is missing and `config.toml` is read-only, a link or mounted as a single file, or the signature or verification key is weak (under 32 characters, or fewer than 8 different ones) | Make the file writable for one start (or mount its directory), which generates the missing keys and sets the file to mode `0600`, or set the keys yourself, in the file or the environment |
| `network_trust.trusted_proxies` | An entry is not a valid IP address or CIDR range | Fix or remove the entry |
| `[cache]` | The backend is unknown, the Redis URL is malformed, or Redis refuses the login, in every deployment profile | Fix the setting. A `single` instance still starts on a memory cache while Redis is only unreachable |
| `rate_limit.redis_eviction` (default `require_no_eviction`) | The Redis cache may evict keys (`maxmemory` set with a policy other than `noeviction`) | Set `maxmemory-policy noeviction` on Redis, or set `rate_limit.redis_eviction = "accept_eviction_risk"` |
| `auth.password_hash_max_concurrency` | It is outside 1 to 64 (earlier releases refused only 0) | Set a value from 1 to 64; the default is 2 |

One check runs after the database migrations, because it reads the runtime settings from the database:

| Setting | Refused when | What to do |
| --- | --- | --- |
| `auth_access_token_ttl_secs`, `auth_refresh_token_ttl_secs` | The stored value is not a whole number of seconds from 1 to 31536000 (365 days). Earlier releases accepted any positive number and used the default for anything else |
| `auth_register_activation_ttl_secs`, `auth_contact_change_ttl_secs`, `auth_password_reset_ttl_secs`, `auth_user_invitation_ttl_secs`, `auth_email_code_login_ttl_secs` | The stored value is not a whole number of seconds from 1 to 2592000 (30 days) | Same as above |
| `auth_contact_verification_resend_cooldown_secs`, `auth_password_reset_request_cooldown_secs`, `auth_email_code_login_resend_cooldown_secs` | The stored value is not a whole number of seconds from 1 to 86400 (one day) | Same as above | Set a valid value in the `aster_forge_system_config` table (the error names each key and its default), then start again. A running instance that loads such a value keeps its last valid one and logs a warning; the admin settings refuse to save one |

### Config Changes Migrated Automatically

Startup rewrites these keys in `config.toml` before loading it. It first saves the previous file as `config.toml.bak-<UTC timestamp>` next to it, keeps your comments, and prints each change. A file already in the new shape is left alone.

| Before | After |
| --- | --- |
| `[logging]` `format`, `file`, `enable_rotation`, `max_backups`. Earlier releases wrote them into the generated `data/config.toml`, so almost every instance has them | One `[[logging.outputs]]` entry (mapping below); `level` stays |
| `[config_sync]` `topic` | Removed. The reload channel is derived from the product namespace and the Redis database number in `config_sync.endpoint` |

How the `[logging]` keys are carried over:

| Before | After |
| --- | --- |
| `file = ""` (or no `file`) | `kind = "console"` with the same `format` |
| `file = "logs/aster.log"` | `kind = "file"` with `path = "logs/aster.log"` and the same `format`, in place of the console output (add a console output by hand to keep both) |
| `format = "text"` or `"json"` | The same `format` on the output. Earlier releases wrote any other value as text; it is now refused |
| `enable_rotation = true` (the earlier default) | `rotation = "daily"` on the file output |
| `enable_rotation = false` | `rotation = "never"`, and no `retention` |
| `max_backups = 7` | `retention = 7` on a rotated file output; without `max_backups` the default stays 5 files |

The earlier generated defaults become:

```toml
[logging]
level = "info"

[[logging.outputs]]
kind = "console"
format = "text"
```

Log queries on fields that Forge events emit need updating too, for example `task.name` became `task`.

### Config Changes That Need a Manual Edit

- Two deployments that shared one Redis server and told their reload hints apart by `config_sync.topic` now hear each other. Give them different database numbers in their `config_sync.endpoint` URLs (`redis://cache:6379/1`, `redis://cache:6379/2`).

### Database Migration Notes

- **A database without its migration history is refused.** If the database already holds `users`, `user_profiles` or `auth_sessions` but its product migration history (`seaql_migrations`) is empty or missing, as after restoring a dump without that table or when pointing at the wrong database, startup refuses before changing anything. Restore the history or the whole backup, or point at an empty database. A history this release does not know, or one with a gap, is refused the same way.
- **Public-id check before the imports.** Migration `m20261207_000001_require_canonical_public_ids` stops the upgrade if any `users.public_uuid` is not a canonical lowercase UUID v4, listing up to 20 user ids, before the old tables are imported. On SQLite and PostgreSQL the whole run is rolled back and the database is unchanged. On MySQL, whose DDL commits as it runs, Forge's new tables and any product migrations that ran before the check stay applied. Fix the listed accounts and start the new release again; to go back to the old release, restore the backup first.
- **Usernames and email addresses must have a canonical form.** Migration `m20261128_000001_require_canonical_logins` stops the upgrade while a stored username or address does not parse, or two accounts would share one. Usernames are 4 to 16 ASCII letters, digits, `_` and `-`, unique ignoring letter case. The error lists up to 100 rows and the SQL that fixes them. On SQLite and PostgreSQL the run is rolled back. On MySQL, Forge's new tables and any product migrations that ran before the check stay applied: fix the rows with the SQL and start the new release again, or restore the backup before going back.
- **Player names must differ in more than letter case.** Minecraft treats `Steve` and `steve` as one player, and so does this release on every database. The same migration stops the upgrade, renaming nothing, while two player names differ only in letter case. SQLite and PostgreSQL compared names byte by byte, so they can hold such names; MySQL only under a case-sensitive collation. The error lists up to 100 groups (up to 20 profiles each, then how many more) with their ids, together with any username or address conflicts, so one run shows everything to fix. Rename all but one profile of each group (in the old release's admin panel on SQLite and PostgreSQL, or with `UPDATE minecraft_profiles SET name = '<new name>' WHERE id = <id>;`) and start again. To find them before upgrading: `SELECT LOWER(name), COUNT(*) FROM minecraft_profiles GROUP BY LOWER(name) HAVING COUNT(*) > 1;`. Migration `m20261209_000003_player_name_keys` then stores a key of each name and makes it unique; the displayed spelling stays as the player wrote it.
- **Back up `config.toml` with the database.** The Yggdrasil signature key is now stored encrypted under `[auth].signature_key_secret_key`; without that key it cannot be read. The first start generates it. With several instances, start one first and copy its four `[auth]` keys to the others.
- **Links mailed before the upgrade stop working.** Activation, password reset and email change links must be requested again.
- **The Forge table imports are irreversible.** Migrations `m20261208_000001` to `000005` copy the rows into the `aster_forge_*` tables and drop the old ones. Roll back by restoring the backup.
- **Everyone signs in again once.** Migration `m20261208_000006_end_integer_subject_sessions` deletes every stored refresh session, so each web session ends once. Yggdrasil launcher tokens are not affected.
- **Secrets from the environment are read verbatim.** HMAC secrets set via env that look numeric or boolean (e.g. `ASTER__AUTH__JWT_SECRET`) were previously coerced, are now read verbatim, and tokens signed with them stop verifying; this is covered by this release's one-time sign-out.
- **Redis must not evict keys.** With the Redis cache, rate limits are shared by every instance, and startup checks the Redis eviction policy (see the table above). Managed Redis services often default to an evicting policy such as `volatile-lru`.
- **Panel URLs moved to `/app`.** Reset and invitation emails sent before upgrading still link to the old paths; request a new email after upgrading.

## After Upgrading

1. `GET /health` returns 200, and `GET /health/ready` reports ready.
2. Sign in to the web panel (expected: once, as above) and open the admin panel.
3. Log in with a real launcher and join a test server once; check that skins load.
4. Check the logs for migration errors and for the configured log outputs.

## If the Upgrade Fails

- **A config, cache or Redis refusal**: the error names the setting. Fix it and start again; nothing has been migrated yet.
- **A stored token lifetime refused**: this check runs after the migrations. Fix the value in `aster_forge_system_config` and start the new release again. To go back to the old release instead, restore the backup first.
- **A migration error**: read the error in the logs. On SQLite and PostgreSQL a failed run is rolled back as a whole; on MySQL the migrations before the failure stay applied. To start the old release again after any migration error on MySQL, or after the Forge imports have run on any database, restore the backup first: the old release does not understand the migrated schema.
