---
title: "Operations CLI"
description: "AsterYggdrasil operations CLI reference: serve roles, hash-password offline password hashing, version build identity, and database-migrate cross-database migration."
---

:::tip[What this covers]
This is the reference page for the `aster_yggdrasil` operations subcommands: `serve` (startup role), `hash-password` (offline password hashing), `version` (build identity), and `database-migrate` (cross-database migration). Look commands up here; there is no need to read it cover to cover.
**For day-to-day settings, prefer the admin panel**; come here when you want an operation in a script, need to switch database backends, or need to identify the deployed binary.
:::

Every operations subcommand lives in the same `aster_yggdrasil` executable: running it without a subcommand starts the service (all roles); with a subcommand it performs an operations task. With `cargo run`, pass subcommands after `--`, for example `cargo run -- serve api`.

When the working directory is not the instance directory, always pass `--config-file /srv/asteryggdrasil/data/config.toml` or `--data-dir /srv/asteryggdrasil/data`.

## Startup Roles: `serve`

`aster_yggdrasil [serve [all|api|worker]]`. No arguments, or `serve` without a value, defaults to `all`.

| Role | Responsibility |
| --- | --- |
| `all` (default) | One process serves product HTTP traffic and consumes background tasks |
| `api` | Serves product HTTP traffic only; background tasks stay queued for workers |
| `worker` | Consumes background tasks only; HTTP serves health probes only |

- How many processes of each role run is a deployment decision; no configuration field chooses for you. A single instance keeps the default `all`.
- An `api` process claims no tasks; a `worker` process answers only the health probes (`GET /health` for liveness, `GET /health/ready` for readiness).
- The readiness probe returns 503 until startup assembly completes. Once graceful shutdown begins, liveness keeps returning 200 while readiness turns 503, so orchestrators drain the process out of rotation.
- The multi-instance and cluster-profile boundary is covered in the "Multiple Instance Boundary" section of the [Deployment Overview](/en/deploy/).

## Output Channels and Exit Codes in Scripts

- Command results go to stdout; errors, interactive prompts, and migration progress go to stderr. Redirecting stdout does not silence stderr prompts, so automated writes still need explicit confirmation.
- `database-migrate` supports `--output-format auto|json|pretty-json|human`: `auto` (the default) is `human` on a terminal and `json` when redirected.
- A JSON success is `{"ok":true,"data":{…}}`; a failure is `{"ok":false,"error":{"code":"…","message":"…"}}`.
- Exit codes: `0` success; `1` failure (including a non-interactive terminal refused for missing `--yes`); `130` user cancellation (Ctrl+C / Esc at the confirmation prompt).
- Terminal colors honor `NO_COLOR`, `CLICOLOR_FORCE`, and `TERM=dumb`.

## Command Quick Reference

| What you want to do | Command | When to use it |
| --- | --- | --- |
| Start the service (all / API-only / worker-only) | `serve [all\|api\|worker]` | Deployment, separating API from background tasks |
| Generate an Argon2id password hash offline | `hash-password` | Setting the metrics Basic-auth `password_hash` |
| Show the build identity | `version [--json]` | Identifying the deployed binary's version, revision, and features |
| Copy data between SQLite / PostgreSQL / MySQL | `database-migrate` | Switching database backends or rehearsing a migration |

:::caution[Back up before write operations]
`database-migrate` writes the target database. Back up the source first and confirm the target is a dedicated empty database before applying.
:::

## Locating the Configuration File

The two global options are mutually exclusive and may appear before or after the subcommand:

| Option | Environment variable | Effect |
| --- | --- | --- |
| `--config-file <PATH>` | `ASTER_CLI_CONFIG_FILE` | Name the configuration file directly |
| `--data-dir <PATH>` | `ASTER_CLI_DATA_DIR` | Name the instance directory; the config is `<dir>/data/config.toml` |

- With neither, the config is `data/config.toml` in the current working directory; relative paths resolve against it.
- `serve` (including a bare start) generates `data/config.toml` from the default template and writes the generated secrets when the file is missing; operations subcommands only read an existing instance and fail without creating one.
- Relative config values (`temp_dir`, `local_root`, SQLite URLs) resolve against the directory containing the config file; when the config lives in a directory named `data`, the instance root is its parent.

## Feature Gating

The default Cargo features are `server` + `operations-cli`:

- `serve`, `version`, and a bare start are available in every build.
- `hash-password`: piped input works in every build; masked terminal input needs `operations-cli`.
- `database-migrate`: needs `operations-cli` (included by default).

Build a service-only binary with `cargo build --no-default-features --features server`; in that form `database-migrate` is unavailable and `hash-password` only accepts piped input.

## Replacing Common Options with Environment Variables

Operations scripts can supply option defaults through `ASTER_CLI_*`; explicit command-line arguments win over the environment.

| Environment variable | Equivalent option | Applies to |
| --- | --- | --- |
| `ASTER_CLI_CONFIG_FILE` | `--config-file` | Server startup, every command |
| `ASTER_CLI_DATA_DIR` | `--data-dir` | Server startup, every command |
| `ASTER_CLI_SOURCE_DATABASE_URL` | `database-migrate --source-database-url` | `database-migrate` |
| `ASTER_CLI_TARGET_DATABASE_URL` | `database-migrate --target-database-url` | `database-migrate` |
| `ASTER_CLI_MASTER_KEY` | `database-migrate --master-key` | `database-migrate` |
| `ASTER_CLI_DRY_RUN` | `database-migrate --dry-run` | `database-migrate` |
| `ASTER_CLI_VERIFY_ONLY` | `database-migrate --verify-only` | `database-migrate` |
| `ASTER_CLI_YES` | `database-migrate --yes` | `database-migrate` |

Two tuning variables affect the database migration:

- `ASTER_CLI_PROGRESS=1`: emit migration progress even when stderr is not a terminal.
- `ASTER_CLI_COPY_BATCH_SIZE`: copy batch size (default 200).

:::tip[Service Config and CLI Options Are Two Separate ENV Families]
`ASTER__*` (such as `ASTER__DATABASE__URL`, `ASTER__SERVER__HOST`, `ASTER__SECRETS__MASTER_KEY`) overrides the service's static config on top of `config.toml`. `ASTER_CLI_*` only defaults CLI options and never changes service configuration. When one shell both starts the service and runs commands, keep the two families apart; future troubleshooting will thank you.
:::

## Showing the Build Identity: `version`

```bash
aster_yggdrasil version
aster_yggdrasil version --json
```

The text output lists the product name and version, the git revision (with a `dirty` marker), the target triple, the build profile, the compiled-in features, and the build time. `--json` prints the same information as a JSON object (fields: `product`, `version`, `revision`, `dirty`, `target`, `profile`, `features`, `build_time`). Run it after every upgrade or rollback to confirm which binary is actually serving.

## Offline Password Hashing: `hash-password`

```bash
printf '%s' "$PW" | aster_yggdrasil hash-password
```

- The output is a single-line Argon2id PHC verifier on stdout; prompts and errors go to stderr.
- On an interactive terminal (requires `operations-cli`) the input is masked and invalid entries can be retried.
- Piped input is read to EOF with one trailing newline stripped; it must be 1–4096 bytes of valid UTF-8 without control characters. Oversized or control-bearing input is rejected, not truncated.
- The command never touches the instance configuration, logging, or the database, so it runs on machines that cannot host the service.
- Canceling the interactive prompt prints `Canceled.` to stderr and exits with code `130`.

The output format is compatible with the `password_hash` of `[observability.prometheus.basic_auth]` (both are Argon2id PHC verifiers), so it can be pasted straight into the config. **Paste the hash, not the password itself**; the `username` field still takes the plain username.

## Cross-Database Migration: `database-migrate`

This command exists for switching the database backend.
It is not the automatic schema migration of a normal start; it copies a live instance's database data wholesale to another SQLite / PostgreSQL / MySQL instance and brings the target schema up to the current version. When upgrading an old instance, start it once with the current build to apply schema migrations first, then copy — the full operating procedure is in [Deployment Overview](/en/deploy/#offline-database-migration).

The most common scenarios:

- SQLite to PostgreSQL or MySQL
- Switching between PostgreSQL and MySQL
- Rehearsing a migration

Recommended order:

1. Run a `--dry-run` preview first.
2. Apply for real with `--yes`.
3. Re-check read-only with `--verify-only`.
4. Switch the deployment configuration only after the report shows `ready_to_cutover = true` and you have reviewed the results.

Options:

| Option | Environment variable | Meaning |
| --- | --- | --- |
| `--source-database-url <URL>` | `ASTER_CLI_SOURCE_DATABASE_URL` | Required. The source database URL |
| `--target-database-url <URL>` | `ASTER_CLI_TARGET_DATABASE_URL` | Required. The target database URL; apply initializes and writes it |
| `--master-key <KEY>` | `ASTER_CLI_MASTER_KEY` | Required. The instance's `secrets.master_key`: the target's schema migrations seal with it, so the instance that later serves the target must use the same key |
| `--dry-run` | `ASTER_CLI_DRY_RUN` | Read-only preview: copy plan and verification results, writes nothing |
| `--verify-only` | `ASTER_CLI_VERIFY_ONLY` | Read-only verification of an already-copied target; mutually exclusive with `--dry-run` |
| `--yes` | `ASTER_CLI_YES` | Skip the interactive confirmation; automation must pass it explicitly |
| `--output-format <FMT>` | — | `auto` (default) / `json` / `pretty-json` / `human` |

Modes and confirmation:

- The default is apply (write) mode. `--dry-run` and `--verify-only` are read-only modes and cannot be combined; the source and target also cannot be the same endpoint.
- On an interactive terminal, apply asks for confirmation first (default: no); a non-interactive terminal without `--yes` fails before writing anything. `--yes` only skips the confirmation, not argument validation or the other safety checks.
- The source must already have every schema migration of the current build applied — pending migrations refuse the run — and the target must be empty.
- A `--master-key` that is a shipped sample value, padded with whitespace, or malformed is refused before any database is contacted; the error never echoes the key.

Report and results:

- Key JSON report fields: `mode`, `ready_to_cutover`, `source` / `target` (with backend and pending migrations), `stages`, `tables`, `verification`, `totals`, `resume`. Only `ready_to_cutover = true` means ready to switch over.
- Rerunning with the same URLs after an interruption resumes from the target's checkpoint; `--verify-only` re-checks an apply whose final commit may have succeeded while its response was lost.
- The command migrates the database only; texture objects are not moved and their `storage_key` values remain unchanged. The MySQL version requirement, PgBouncer limits, SQLite lock files, and other boundaries are covered in the [Deployment Overview](/en/deploy/#offline-database-migration).

Most pitfalls beyond the captcha fonts are covered in the [Deployment Overview](/en/deploy/); before upgrading from an older release, also work through the keys and setting ranges in [Upgrading to beta.3](/en/deploy/upgrade/).

## When This Page Is the Right Place

- You want a startup, password-hash, or migration step in a script.
- You are about to move from SQLite to PostgreSQL / MySQL, or rehearsing the move first.
- You want to identify the binary actually serving after an upgrade or rollback.
- You are configuring metrics Basic auth and need an offline Argon2id hash.
