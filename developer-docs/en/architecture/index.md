# Architecture Overview

AsterYggdrasil is built on the [AsterForge](https://github.com/AsterCommunity/AsterForge) runtime and follows the AsterDrive product layout: a thin application shell owning API and business services, plus product crates for models, migrations, and rendering.

## Workspace Crates

| Crate | Owns | Depends on |
| --- | --- | --- |
| `aster_yggdrasil` | Application shell: API routes, services, runtime assembly, static config loader, admin middleware | All product crates and all Forge crates |
| `aster_yggdrasil_protocol` | Project-agnostic Yggdrasil/authlib-injector wire model and error state machine (profiles, properties, request/response bodies, metadata, Minecraft services payloads, base64 `textures` value encoding) | `serde`, `serde_json`, `base64`, `http`, `validator`; optional `utoipa` |
| `aster_yggdrasil_outbound` | Outbound HTTP policy: purpose profiles, timeouts, telemetry observer — the only place outbound clients are built | `aster_forge_http`, `reqwest`, `tracing` |
| `aster_yggdrasil_model` | SeaORM entities and domain types (`UserRole`, `OperatorScope`, `UserBanScope`, task payloads). Forge trait impls that belong to entities (`TaskRecord`, `ClaimableTaskRecord`) live here | Forge crates, SeaORM. Never depends on the application crate |
| `aster_yggdrasil_migration` | Append-only database migrations and the standalone migration binary | Forge DB migration helpers |
| `aster_yggdrasil_render` | Minecraft skin/cape preview rendering (2D and 3D engines) | `image` only |

Dependency direction is one-way: product crates never depend on the application shell. Service code imports entities through `aster_yggdrasil_model::` full paths — there is no re-export shim.

## Runtime Model

The process runs on `aster_forge_runtime::AsterRuntime::builder()`. Components declare dependencies and shutdown order explicitly (`src/runtime/assembly.rs`):

```
background_tasks -> mail_outbox -> audit_manager -> audit_logs -> database
```

- `src/runtime/assembly.rs` assembles the component graph and runs it.
- `src/runtime/shutdown.rs` is the shutdown tail: after `run()` returns, the audit writer drains first and any records it could not confirm are preserved to `data/audit-recovery` (`src/runtime/audit_recovery.rs`, Forge's `finish_audit`), then the metrics provider drains. Nothing replays the recovery file automatically, since an interrupted commit may already be stored: the operator reconciles it with `aster_forge_audit::recovered` and `AuditLogStore::create_many`, which skips entries already stored and keeps each record's original time.
- `src/runtime/bootstrap.rs` installs panic hooks, initializes the JWT crypto provider, loads static config, and prepares runtime state.
- `src/runtime/tasks.rs` registers background task consumers and scheduled runtime tasks.
- `src/runtime/test_support.rs` provides shared test fixtures (never hand-assemble `AppStateParts` in tests).

## Config: Three Tracks

Both AsterDrive and AsterYggdrasil use the same three-track model, with Forge owning the shared pieces:

| Track | Owner | Lives in |
| --- | --- | --- |
| Static TOML snapshot | Product (`src/config/`, OnceLock + loader) | `config.toml`, schema in `src/config/schema.rs` |
| Hot-reloadable runtime config | `aster_forge_config::SyncRuntimeConfig` behind `RuntimeConfig` | `system_config` DB table |
| System-config registry | Product definitions (`src/config/definitions.rs`) validated by Forge | seeded by `ensure_defaults` |

Forge owns the schema types for shared sections directly (`aster_forge_cache::CacheConfig`, `aster_forge_config::ConfigSyncConfig`, `aster_forge_logging::LoggingConfig`); product sections (`server`, `auth`, `texture_storage`, `rate_limit`, `network_trust`, `deployment`) are product schemas — a deliberate boundary.

`RuntimeConfig` also hosts process runtimes: `AuthRuntimes` (Forge `JwtSigner`/`JwtVerifier` plus a bounded `PasswordHashRuntime` and a dummy-hash credential) and the config-sync runtime. TTL keys hot-reload; the JWT secret is boot-time only.

## Database Handles and Transactions

Runtime state exposes two handles through Forge's `DbHandles`:

- `writer_db()` is the writer. Transactions, writes, and every read that
  decides a write run here.
- `reader_db()` is the read entry point for lists, details, and responses
  outside a write transaction. On PostgreSQL, MySQL, and in-memory SQLite it
  is the writer pool itself; on file SQLite it is an independent
  `query_only` WAL pool on the same file. **There is no replica**: a write
  committed before the read starts is visible. Do not justify a handle
  choice with replication lag.

The hazard to design against is time-of-check/time-of-use, not lag:

- A precondition of a write (existence, ownership, status, uniqueness,
  cooldown, pending value) is read **inside** the write's transaction, after
  locking the row (`lock_by_id`), and re-checked there. A read outside the
  transaction is only a cheap early rejection. Repositories lock through
  Forge's `aster_forge_db::lock::LockingSelect` (`one_for_update`,
  `all_for_update`): `SELECT ... FOR UPDATE` on PostgreSQL/MySQL, a plain
  read on SQLite, where the single-connection writer pool serializes write
  transactions. Never match on the backend at the call site.
- A multi-step mutation commits in **one** transaction. Code that takes part
  in a larger operation exposes an `*_on(txn, effects, ..)` form instead of
  opening its own transaction (profile and account deletion compose the
  texture deletion gateway this way).
- Side effects outside the database run through Forge's
  `aster_forge_db::transaction::with_effects(state.writer_db(),
  CommitEffects::new(state), ..)`. Forge owns the boundary and reports the
  `TransactionOutcome`; Yggdrasil owns the effects in
  `services::commit_effects::CommitEffects`: cache invalidations recorded
  during the transaction run after a confirmed **or unknown** commit outcome,
  physical blob cleanup runs only after a confirmed commit, and a known
  rollback runs neither. An unknown outcome (`DatabaseCommitOutcomeUnknown`)
  must never skip an invalidation. Tests inject it with Forge's
  `transaction::test_support::fail_commit` (`test-support` feature; SQLite
  and PostgreSQL).
- A response assembled from several queries that must agree (a selection and
  its projection, such as the public texture catalog) reads inside
  `aster_forge_db::transaction::with_read_snapshot(state.reader_db(), ..)`.
- Unique violations are recognized from the classified database error kind,
  never from message text; which constraint collided is decided by a fresh
  lookup after the transaction ended (PostgreSQL rejects statements in an
  aborted transaction).

## Response Envelope

Serialization is delegated to Forge's validated envelope through a transparent adapter (`src/api/response.rs`): `AsterErrorCode` implements `aster_forge_api::response::ApiResponseCode`, and the wrapper injects the product code into `ForgeApiResponse<T, AsterErrorCode>`. Constructors reject mismatched states at compile time (a success code cannot carry error metadata; a failure code cannot carry data).

Wire shape:

```json
{ "code": "success", "msg": "", "data": { ... } }
{ "code": "auth.credentials_failed", "msg": "...", "error": { "retryable": false } }
```

`error` is omitted when the failure carries no retryability metadata; the per-error redundant `code` field was removed when the envelope moved to Forge. The top-level `code` is the stable public contract consumed by the frontend `errors.json` mapping. Wire-byte contract tests in `src/api/response.rs` lock these shapes.

## Auth Model

See [auth-model.md](auth-model.md) for the identity chain, roles, operator area grants, and player capability bans.

## Texture Lifecycle

The material lifecycle state machine (`is_wardrobe_item`, `library_status`, profile bindings) and its transition rules live in [texture-lifecycle.md](texture-lifecycle.md).

## Texture Search

Database-maintained search indexes, matching semantics per backend and ranked pagination live in [texture-search.md](texture-search.md).

## Caching and Invalidation

The process-local cache inventory and the write-path invalidation checklist live in [caching.md](caching.md).

## Related

- [service ownership](service-ownership.md)
- [config model](config-model.md)
- [auth model](auth-model.md)
- [caching and invalidation](caching.md)
- [texture lifecycle](texture-lifecycle.md)
- [texture search](texture-search.md)
