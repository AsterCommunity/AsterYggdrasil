# AsterYggdrasil Developer Guide

AsterYggdrasil is a self-hosted Minecraft skin site and Yggdrasil authentication server. It is no longer a generic Rust + React template. The current codebase already contains account auth, external auth, passkeys, user profiles, Minecraft identities, wardrobe textures, authlib-injector-compatible protocol routes, runtime config, background tasks, audit, and an administration frontend.

These docs describe the current implementation and extension contracts. New work should model Minecraft/Yggdrasil concepts directly and must not reintroduce old file-drive, team-sharing, or generic starter assumptions.

## Architecture

- [Architecture overview](./architecture/index.md) — workspace crates, runtime model, config tracks, response envelope
- [Logging conventions](./architecture/logging.md) — log/audit split, level semantics, field discipline, redaction regressions
- [Service module ownership](./architecture/service-ownership.md) — subdomain layout, state traits, Forge delegation
- [Config model](./architecture/config-model.md) — three tracks and their owners
- [Auth model](./architecture/auth-model.md) — identity chain, roles, operator area grants, capability bans
- [Caching and invalidation](./architecture/caching.md) — cache inventory, write-path invalidation checklist, deletion gateway guardrail
- [Texture lifecycle](./architecture/texture-lifecycle.md) — wardrobe membership rows, library review rounds, deletion rules
- [Texture search](./architecture/texture-search.md) — database-maintained search indexes, per-backend matching, ranked pagination

## Core Principles

- Read the existing service, repository, DTO, OpenAPI, frontend service, and page patterns before changing code.
- Use product-domain names such as `yggdrasil`, `minecraft_profile`, `texture`, `skin`, `cape`, `wardrobe`, and `authlib_injector`.
- Project and admin APIs use the common response envelope; Yggdrasil protocol endpoints must keep their native protocol response shapes.
- Extend `AsterErrorCode` for new public error reasons. Do not add another client-visible subcode system.
- Add audit records for administrator actions, security-sensitive changes, Minecraft identity/texture changes, Yggdrasil token/session behavior, and runtime lifecycle events.
- Add OpenAPI schemas and generated frontend types whenever an API contract changes.
- Keep migrations append-only once a project has shipped.
- `frontend-panel/` is now product UI. Do not extend it as if it were still a template/demo information architecture.

## Current Product Domains

The backend currently includes:

- Local account setup, registration, login, refresh/logout, session management, and user profile updates.
- Passkey/WebAuthn login and credential management.
- External auth providers, OAuth/OIDC login, account linking, and email verification flows.
- Minecraft identity creation, listing, deletion, and texture binding.
- Wardrobe texture library for skin/cape upload, validation, storage, binding, and deletion.
- Public texture library for wardrobe submission, review, publishing, unpublishing, tags, and signed-in user reports.
- Yggdrasil/authlib-injector protocol routes for metadata, authenticate, refresh, validate, invalidate, signout, join, hasJoined, profile, and textures, plus optional session forwarding (administrator-configured upstreams and the `forwardedTextures` proxy).
- Admin APIs for config, users, Minecraft identities, audit logs, external auth providers, background tasks, Yggdrasil session forwarding, and system info.
- Runtime config, mail outbox, audit, background tasks, metrics, CORS/CSRF, security headers, and rate limiting.

The frontend currently includes:

- `/` public connection page with authlib-injector setup information.
- `/app/init` first administrator setup.
- `/app/login` and `/app/register` account entry with external auth and passkey login.
- `/app/reset-password` and `/app/invite/:token` password-reset and invitation registration entry points.
- `/app/force-password-change` forced password-change entry.
- `/app/account` personal space home (greeting, primary identity, quick starts, recent looks).
- `/app/account/profiles` player identities: create, rename, delete, and bind skins/capes per identity.
- `/app/account/wardrobe` current-user texture library, public library submission state, and review/unpublish notes.
- `/app/account/help` help and guide: launcher setup (API root, drag-to-launcher, server JVM args) and common questions.
- `/app/account/audit` current-user audit log.
- `/app/account/settings` Account & security, sessions, and passkeys; `/app/settings/security` remains as a compatibility route for the old security settings entry.
- `/app/admin/*` config, users, user invitations, Minecraft identities, public texture library, external auth, audit, task, and about pages.
- `/tos` and `/privacy` legal pages.

## Backend Extension Path

Offline migration lives in `src/cli/commands/database_migration/`, following Drive's `Args → execute → Report → render` and plan/apply/verify/checkpoint structure. The product owns the complete ordered table list in `plan.rs`, migration history, CLI confirmation, and presentation. The shared copy engine is tracked in [Forge #104](https://github.com/AsterCommunity/AsterForge/issues/104). When adding a table, update `plan.rs`, `tests/fixtures/database_migration.sql`, and `tests/database_migration_cli/mod.rs`'s `TABLES`; real-binary tests require nonempty fixtures for every table and compare all persisted columns.

Like Drive, apply lazily creates `aster_cli_database_migrations` in the target. This CLI-private checkpoint table stays outside the product entity/migration set; ordinary server startup and read-only preview must not create it. MySQL uses InnoDB so rows and checkpoint progress commit atomically.

Run `cargo nextest run --locked --profile database --test test_database_migration_cli` for real PostgreSQL/MySQL containers, all six cross-backend directions, and interruption/resume. Nextest serializes this test target. Run different Cargo feature configurations sequentially, or use separate `CARGO_TARGET_DIR` directories: these E2Es launch `target/debug/aster_yggdrasil`, which another feature build can replace while tests are running. Run `cargo nextest run --locked --profile ci --workspace` for the workspace regression suite. Operator steps are in the [deployment guide](https://yggdrasil.docs.astercosm.com/en/deploy/).

Use this shape for new backend functionality:

```text
src/db/repository/             database access
src/services/                  business behavior
src/api/dto/                   request/response DTOs
src/api/routes/                HTTP handlers and route registration
src/api/openapi.rs             OpenAPI paths and schemas
crates/aster_yggdrasil_model/  SeaORM model (entities + shared strongly-typed values)
crates/aster_yggdrasil_migration/  schema migration
tests/                         integration coverage
frontend-panel/src/services/   frontend service wrapper
frontend-panel/src/pages/      UI page when needed
```

Object blobs go through `src/texture_storage/`; do not bring back the old file-drive model. Yggdrasil behavior belongs under `src/services/yggdrasil/` (protocol flows in `session_flow/`), texture behavior belongs under `src/services/texture/`, and handlers should only authenticate, extract HTTP input, call services, and return responses.

## Runtime Startup

Startup is split under `src/runtime/startup/`:

- `common.rs` prepares runtime directories, metrics, database handles, migrations, runtime config, cache, and audit manager.
- `src/runtime/state.rs` builds the product runtime resources needed by `AppState`.
- `mod.rs` runs startup phases in order and records `server_start`.

The process entrypoint lives in `src/runtime/entrypoint.rs`, with concrete assembly in `src/runtime/assembly.rs`:

1. Bootstrap loads static config, logging, panic hooks, and startup state.
2. Assembly creates the shutdown token and Actix HTTP service component.
3. `src/components.rs` builds the product runtime bundle and registers background task, mail outbox, audit, and database components.
4. `AsterRuntime::builder().component(http).component(product_components).run().await` runs the service, waits for shutdown, and closes components through the dependency graph.

Deployment uses `[deployment].profile = "single" | "cluster"` to select the deployment strategy; Yggdrasil no longer maintains primary/follower startup branches. `cluster` requires PostgreSQL/MySQL, Redis cache, Redis config-sync and S3/MinIO. Forge runtime lease/claim coordinates multi-instance background tasks: the scheduled maintenance group runs only on the instance holding the `aster_yggdrasil.background_tasks` runtime lease (other instances stand by and retry), and queue consumers claim individual tasks with token-fenced leases. `tests/test_scheduled_lease_takeover.rs` pins this with two application instances (separate pools and caches over one database): exactly one becomes primary while both run, a graceful stop releases the lease to the standby, and a crashed holder is replaced after the TTL. Leadership is not fenced: a primary whose renewal stalls past the TTL keeps running until the renewal returns, so keep instance clocks synchronized and the database reachable within the TTL. Configuration sync reconnects with a full reconcile from the writer DB. Do not bring back a local start-mode branch.

## Graceful Shutdown

Shutdown is coordinated by `aster_forge_runtime::AsterRuntime` and the Yggdrasil product component graph:

1. Forge waits for SIGINT/SIGTERM/Ctrl+C and invokes the HTTP service stop hook.
2. After Actix stops, Forge runs shutdown phases through the component dependency graph.
3. `background_tasks` cancels and joins background workers.
4. `mail_outbox` drains deliverable mail.
5. `audit_logs` records `server_shutdown`.
6. `audit_manager` flushes the global audit buffer.
7. `database` closes writer/reader handles.

When adding long-running workers, they must observe the shutdown token and leave persisted state resumable. Subsystems with lifecycle side effects should expose their own component constructor and be composed from `src/components.rs` instead of spreading shutdown order through the entrypoint.

The audit runtime component, shared `audit_logs` schema, base write helper, batch write helper, cursor query, counts, and retention delete helper come from AsterForge. Yggdrasil only keeps typed `AuditAction`, detail schemas, permissions, presentation, and business aggregation semantics.

## Database Helpers And Transactions

Database code stays under `src/db/`, but shared mechanics should come from AsterForge instead of local copies.

- Repository search helpers use `aster_forge_db::search_query`.
- Transaction begin, commit, rollback, tracing, and rollback guard behavior come from `aster_forge_db::transaction`.
- `src/db/transaction.rs` exists only as a product-local path that maps transaction boundary errors into `AsterError` by default.
- Service callbacks passed to `with_transaction` should return `AsterError` or a subsystem error type, not `DbError`.
- `From<aster_forge_db::DbError> for AsterError` is the product boundary for Forge-created database failures.
- Use the explicit subsystem-error transaction entry only when a protocol or subsystem needs to preserve its own error type across the callback.

Do not wrap validation, authorization, protocol, or business-state failures as database errors just because they happen inside a transaction. `with_transaction` preserves callback errors and only maps begin/commit/rollback failures through the product error type.

## Background Tasks

Background tasks run on AsterForge's task queue (`aster_forge_tasks::TaskQueue`): Forge owns the table (`aster_forge_tasks`), the claim, leases and heartbeats, retries, cancellation and retention. Yggdrasil's side is in `src/services/ops/task/` (the kinds, the request-path ensure, the admin API) and `src/runtime/tasks.rs` (the consumers and the queue's upkeep).

The one kind is `texture_preview_generate` (`TexturePreview`): a `TaskKind` plus a `TaskHandler` on the lane `fallback`, three attempts, retrying only database and storage outages. The preview endpoint queues it with `TaskQueue::ensure`, which keeps at most one live task per hash and render variant. Forge's own kinds (the account purge, `com.astercosm.forge.auth.account_purge`) run on `TaskLaneName::MAINTENANCE` and are listed by the admin API as `account_purge`, as a task instead of undecodable. Each lane runs at most `background_task_max_concurrency` tasks per process and as many in the cluster; the consumers poll every `background_task_dispatch_interval_secs`, backing off to `background_task_dispatch_idle_max_interval_secs` when idle.

The scheduled maintenance tasks register in AsterForge's leased group in `src/runtime/tasks.rs`; their run status is AsterForge's scheduled task catalog (`ScheduledTaskDbStore::statuses`), which the admin overview reads. Audit log, mail outbox and finished-task cleanup are AsterForge's upkeep tasks in the same group (`com.astercosm.forge.audit.upkeep`, `com.astercosm.forge.mail.upkeep`, `com.astercosm.forge.tasks.upkeep`), with the retentions `audit_log_retention_days`, `mail_outbox_retention_days` and `task_retention_days`; so is the account flows' cleanup of ended sessions, launcher tokens and expired links (`com.astercosm.forge.auth.upkeep`), and the external sign-in's cleanup of expired flows (`com.astercosm.forge.auth.external.upkeep`).

Admin APIs can list, retry, cancel and clean up tasks; there is no ordinary user task API right now. To add a kind, implement `TaskKind` and `TaskHandler` (payload, output, steps, lane, attempts, failure classification), queue it with `enqueue_in` in the business transaction and call `wake()` after the commit, add it to `BackgroundTaskKind` and the admin presentation, and register its handler on its lane in `task_consumers`.

Key contracts:

- A task runs at least once, not exactly once: a lost lease or a crash before the outcome commits runs the handler again, so its effects are idempotent or committed with the outcome in `on_finished_in`.
- A handler stops when `TaskContext` tells it to (`ctx.ensure_active()?`); Forge decides from its own lease guard what the stop means.
- Task presentation uses stable message codes so the frontend does not parse task payloads or result blobs.

Mail outbox delivery runs on AsterForge's mail outbox component. See [Mail Runtime Extension](./mail-runtime.md) for the concrete extension rules.

Yggdrasil/authlib-injector protocol endpoints, authentication, error shapes, the Minecraft services compatibility layer, and test expectations are covered in [Yggdrasil API Implementation](./yggdrasil-api.md).

User capability ban scopes, storage wrappers, APIs, error mapping, and test requirements are covered in [User Capability Ban Implementation](./user-bans.md).

## Audit Service

Audit code lives in `src/services/ops/audit/`; stable enums live in `crates/aster_yggdrasil_model/src/types/audit.rs`.

Use audit for:

- server start and shutdown
- setup, register, login, logout, refresh token, and session revoke
- passkey register, rename, delete, and login
- admin config changes and config actions
- admin user changes and session revocation
- admin external auth provider create, update, delete, and test
- external auth login, link, and unlink
- admin task retry and cleanup
- admin user capability ban create, update, and revoke
- mail send and mail delivery failure
- Minecraft identity create and delete
- Minecraft texture upload, bind, and delete
- Public texture library submit, withdraw, approve, reject, unpublish, and report handling
- Yggdrasil authenticate, refresh, invalidate, signout, and join server

Audit entries should include structured details and presentation metadata. Frontend code should display `presentation` first and use raw `details` only as a fallback/debug surface.

Mail audit details, presentation, and tests are covered in [Mail Runtime Extension](./mail-runtime.md).

## API And Errors

Project APIs use the common envelope in `src/api/response.rs`:

```json
{ "code": "success", "msg": "", "data": {} }
```

Client-facing failures expose stable `AsterErrorCode` values. Domains cover auth, validation, external auth, mail, config, audit logs, tasks, Minecraft identities, Minecraft textures, wardrobe, the texture library and reports, passkeys, users, invitations, session forwarding, avatars, and frontend config. DTO validators carry the same codes through `ValidationError.code` (a mixed multi-field validation failure falls back to `bad_request`); new failures answer a specific code rather than a generic one.

Yggdrasil/authlib-injector protocol endpoints are the exception: they return protocol-compatible status codes, fields, and error bodies without the project envelope. Protocol error mapping lives in `crates/aster_yggdrasil_protocol/src/error.rs` and is rendered into responses by the route layer around `src/api/routes/yggdrasil.rs`; do not pollute the global error system with protocol-only shapes.

When changing API contracts:

1. Update DTOs and route annotations.
2. Register paths and schemas in `src/api/openapi.rs`.
3. Run OpenAPI generation.
4. Regenerate frontend API types.
5. Update frontend service/page code.

Commands:

```bash
cargo nextest run --profile ci --features openapi --test generate_openapi
cd frontend-panel
bun run generate-api
```

## Frontend Extension Path

The frontend lives in `frontend-panel/`. It is not a marketing site or a template demo.

Use:

- `src/services/` for API wrappers.
- `src/services/api.generated.ts` for generated API types and `src/types/api.ts` for re-exports and aliases.
- `src/lib/audit.ts` for stable audit display formatting and `src/lib/tasks.ts` for task display.
- `src/pages/account/` for signed-in account pages.
- `src/pages/admin/` for administrator pages.
- `src/components/yggdrasil/` for launcher, Minecraft preview, copy field, and other Yggdrasil/Minecraft components.
- `src/components/account/` for account-domain page composition.
- `src/components/admin/`, `src/components/common/`, and `src/components/layout/` for admin and shared UI composition.

Admin screens should stay dense, predictable, and operational. Profile and wardrobe pages should follow real Minecraft workflows, not template feature cards or file-drive management patterns.

## Testing

Useful commands (tests need [cargo-nextest](https://nexte.st/); see [CONTRIBUTING.md](https://github.com/AsterCommunity/AsterYggdrasil/blob/master/CONTRIBUTING.md)):

```bash
cargo fmt
cargo check
cargo nextest run --profile ci
cargo nextest run --profile ci --features openapi --test generate_openapi

cd frontend-panel
bun run check
bun run test
bun run build
```

Targeted commands used often:

```bash
cargo nextest run --profile ci --test test_yggdrasil
cargo nextest run --profile ci --test test_admin_tasks
cargo nextest run --profile ci --test test_audit
cargo nextest run --profile ci --test test_auth
cargo nextest run --profile ci --test test_external_sign_in
cargo nextest run --profile ci --test test_database_backends
cargo nextest run --profile ci mail_template
cargo nextest run --profile ci services::texture::
cargo nextest run --profile ci task::presentation
```

When changing migrations, repositories, or SQL, at least run the SQLite coverage. For cross-database semantics, run the same target once per container:

```bash
ASTER_TEST_DATABASE_BACKEND=postgres cargo nextest run --profile database --test test_database_backends
ASTER_TEST_DATABASE_BACKEND=mysql cargo nextest run --profile database --test test_database_backends
```

When changing frontend services or key pages, run `bun run test`; for page workflows, run the relevant Playwright tests.

`.config/nextest.toml` defines the profiles named above. `ci` is what the OpenAPI and coverage jobs run: failures and slow tests only, no retries, no fail-fast. `database` is the integration-job profile: 4 test threads, and a slow-test timeout that leaves room for testcontainers bootstrap — a test still running after four 120 s periods is terminated and reported as `TIMEOUT`.

Render benchmark baselines, the reference environment, and the comparability rules are recorded in [Render benchmark baseline](./render-benchmarks.md).

## Product Boundary Checklist

Before adding a module to AsterYggdrasil, ask:

- Is this needed by the Minecraft skin site, Yggdrasil auth, account security, runtime operations, or admin panel?
- Does the name express the product domain instead of old template, file-drive, or team-sharing concepts?
- Do protocol endpoints preserve authlib-injector/Yggdrasil-compatible response formats?
- Do project APIs keep the common envelope and stable `AsterErrorCode` values?
- Are sensitive values kept out of plaintext storage, logs, audit details, and error messages?
- Do tests cover the relevant service/repository/API risk?
- Does the frontend receive stable presentation data or DTOs instead of parsing backend internals?

If the answer is no, stop and confirm the requirement before adding unrelated product surface. Untested code is irresponsible; stale docs are the same problem wearing a different coat.
