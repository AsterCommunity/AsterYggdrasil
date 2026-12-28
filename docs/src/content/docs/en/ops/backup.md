---
title: "Backup and Restore"
description: "AsterYggdrasil backup and restore: the database, config.toml, and object-storage trio, consistency principles, restore order, and pre-upgrade backup requirements."
---

AsterYggdrasil currently ships **no unified `backup` / `restore` command**. The sturdier approach is to use the database's and the object store's own backup capabilities, then let the service's built-in check task verify the restored result.

The reasons are simple:

- SQLite, PostgreSQL, and MySQL all have mature backup tooling and restore flows
- Local directories and S3/MinIO have different consistency boundaries, not a good fit for one unified command
- Backing up only the database is not a complete backup — texture objects live in object storage, and the database never stores texture bytes

## Sort out the backup boundary first

Keep at least the three-piece set together:

- **The database**: the authority for accounts, profiles, texture records, audit, and config.
- **`config.toml`**: contains the `secrets.master_key` and `auth.jwt_secret` generated at first start.
- **The object storage backend**: for the local backend that is `data/storage` (textures sharded by hash plus avatars); for S3/MinIO it is the bucket objects plus the matching config.

:::caution[Do not lose `secrets.master_key`]
The master key encrypts the keys stored in the database: the SMTP password, the Yggdrasil signing key, and external-login client secrets. Losing it invalidates all of them — you must re-enter the SMTP password and client secrets in the admin panel and rotate the signing key; starting with a different key is refused. Restore with the same backed-up `config.toml`; do not point an old database at a freshly generated default config. See [Auth Keys and Master Key](/en/reference/config/auth/).
:::

The runtime temp directory (`temp_dir`, default `<data>/.tmp`) is not long-term data and does not belong in a formal backup. Whether to keep logs depends on your audit, debugging, and compliance needs.

## Consistency principles

A few rules to keep in mind before backing up:

- The database and object storage are backed up and restored **as a set**: restoring only the database produces missing objects (records without objects); restoring only the objects produces orphan objects (objects without records).
- The sturdiest approach is a maintenance window: stop writes, then back up the database and object storage together.
- When online backup is unavoidable, prefer the database backend's own online backup semantics (snapshots, `--single-transaction`, and the like) instead of guessing a point in time by hand.
- Never restore a "new database backup" together with an "old object store"; mismatched points in time are the classic source of reference drift.
- `database-migrate` is a cross-database migration tool, not a daily backup tool; it copies database data and never moves texture objects, see [Operations CLI](/en/ops/cli/).

## Recommended practice by deployment shape

### SQLite + local (the Docker / single-machine default)

1. Stop the service or container (`docker compose stop`)
2. Archive the data directory: `config.toml`, the SQLite file, and `storage/` all live in the one mounted directory
3. Start the service again

With the mount owned by UID/GID `10001:10001`, one `data/` archive usually covers the whole trio.

### PostgreSQL / MySQL

- PostgreSQL: prefer `pg_dump`, physical backups, or your managed backup service
- MySQL: prefer `mysqldump`, physical backups, or your managed backup service
- Object storage keeps relying on the bucket's own backup capabilities; keep the database and the bucket inside the same maintenance window where possible

### S3 / MinIO object storage

Object data itself relies on object-store-side capabilities: bucket versioning, lifecycle rules, cross-region replication, or managed snapshots. Without versioning or replication on the bucket, backing up only the database is not a complete plan. `config.toml` and the database are backed up as usual.

## Restore order

Recommended order:

1. Stop the service
2. Restore `config.toml` (it must be the same file: the master key has to match the ciphertext in the database)
3. Restore the database to the same backup point in time
4. Restore object storage to the same point in time (restore the local directory wholesale, or switch the bucket back to the matching version)
5. Start the service
6. Verify the restore

Verification needs no manual object diffing: confirm under `Admin -> Tasks` that `yggdrasil-storage-consistency-check` has run without missing-object reports, and confirm the object-storage and texture-storage service states look healthy under `Admin -> Overview`. How to observe tasks is in [Audit and Tasks](/en/admin/audit-tasks/).

## The pre-upgrade backup is a hard requirement

Upgrading from beta.2 or earlier to beta.3 runs a migration that cannot be rolled back — recovery means restoring the backup. The upgrade checklist lists "back up the database and object storage" as step one, and after the upgrade the `config.toml` (now containing `secrets.master_key`) must be backed up again together with the database. The full checklist is in [Upgrade and Version Migration](/en/ops/upgrade/).

## One last thing

Do not stop at "we can back up" — rehearse "we can restore" regularly: set a fixed backup cadence, keep at least one offline copy, periodically restore a backup into a test environment, run the consistency check, and then sign in with a real account and upload a texture as a spot check.
