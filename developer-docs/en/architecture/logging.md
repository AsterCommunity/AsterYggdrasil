# Logging Conventions

This page defines AsterYggdrasil's logging discipline: what goes into logs, what never does, how to pick levels, and how logging differs from audit. New code follows this page; review findings are corrected against it.

The mechanism layer (declarative field contracts, error classification, stable JSON envelopes) is owned by Forge: track [AsterForge#50](https://github.com/AsterCommunity/AsterForge/issues/50) (field contract and envelope) and [#45](https://github.com/AsterCommunity/AsterForge/issues/45) (OTEL tracing and lifecycle). This page is the product-side policy — #50 explicitly does not define product field semantics or privacy policy; that part is ours.

## Logging and audit are two systems

| | Logs (tracing) | Audit (`audit_writer`) |
| --- | --- | --- |
| Audience | Operators (process behavior) | Admins/users (who did what to what) |
| Carrier | stdout / log files, ephemeral | DB tables, queryable in the admin panel |
| Identity | Technical context (task_id, user_id) | actor + entity + action |
| Content | Technical events and failures | Business and security events |

The same event may appear in both, with different fields and audiences. Never substitute logs for audit, and never carry audit content into the log stream.

## Infrastructure

`aster_forge_logging::init_logging` (called from bootstrap, installed once):

- `level` defaults to `info`; `RUST_LOG` takes precedence and a warning names the winner on conflict
- `format`: `text` / `json`
- Empty `file` writes stdout; a non-empty value enables daily rotation with `max_backups` retention
- File writer failures fall back to stdout with a warning; a second subscriber install warns instead of panicking

No per-log configuration is needed; tune `RUST_LOG` when debugging.

## Level semantics

| Level | Use | Examples |
| --- | --- | --- |
| `warn` | Recoverable failures, degradations, ignored input — visible to operators, not page-worthy | mail outbox dispatch failure with retry, config value parse failure skipped, a scheduled task run that failed |
| `debug` | Routine operation detail; enable via `RUST_LOG` when debugging | login rejections, the one request completion event, service use-case outcomes, background task lifecycle |
| `info` | Process milestones — **at default level, info logs must narrate the process's life** | startup, config load, password hash policy upgrade |
| `error` | Failures that should page someone | runtime component startup failure |
| `trace` | Almost never | — |

Baseline: `info` stays rare (process/migration milestones or one-time state declarations); `debug` is the workhorse; `warn` covers everything "failed but the process continues". Per-request access logging is the single controlled exception below: one `debug` completion event per `/api/*` request. Prometheus metrics (`MetricsMiddleware`) and the request id middleware stay in place, and actix's `middleware::Logger` is never reintroduced.

## Request result events

Every request whose path starts with `/api/` (the `/api/v1` project tree and the `/api/yggdrasil` protocol tree) produces **exactly one** `debug` event when it finishes, with message `request finished`. The product middleware `RequestResultLog` (`src/api/middleware/request_log.rs`) is wrapped inside Forge's `RequestIdMiddleware` span in `product_app`; it reads the matched route pattern, the response status and the response extensions. It never writes the raw path or query.

| Field | Present | Meaning |
| --- | --- | --- |
| `request_id` | always | Forge request id (UUID v4), echoed as `X-Request-ID` and carried by the request span |
| `method` | always | HTTP method |
| `route` | always | matched actix route template (for example `/api/v1/admin/tasks/{id}/retry`), never the raw path; `unmatched` when no route matched |
| `status` | always | HTTP status code |
| `duration_ms` | always | wall time from middleware entry to the response, truncated saturating milliseconds |
| `user_id` | authenticated sessions only | numeric user id resolved by `JwtAuth` (also recorded on the request span as `account_id`) |
| `error_code` | error statuses only | stable failure classification, below |

`error_code` is the failure classification:

- the `AsterErrorCode` wire value for site API errors (`auth.credentials_failed`, `validation.field_required`, …, including `endpoint.not_found` for the API 404 fallback);
- the Yggdrasil protocol error name for protocol errors (`ForbiddenOperationException`, `IllegalArgumentException`, `InternalServerError`, …), and `TooManyRequestsException` for protocol rate limits;
- `rate_limited` for site rate-limit rejections;
- a generic status class for bare status-only responses that carry no error body: `bad_request`, `unauthorized`, `forbidden`, `not_found`, `method_not_allowed`, `conflict`, `payload_too_large`, `rate_limited`, `internal_server_error`, `bad_gateway`, `service_unavailable`, falling back to `client_error` / `server_error`.

Permitted CORS preflight responses and CORS-refused requests under `/api/` emit the event too: `RequestResultLog` wraps outside `RuntimeCors` and inside `RequestIdMiddleware`. Excluded from the completion event: everything outside `/api/` — `/health`, `/health/ready`, `/health/metrics`, static frontend assets, the embedded frontend routes and (debug builds) `/api-docs`. A failed request still emits its own `warn` / `error` line from `AsterError::error_response` (or the Yggdrasil error mapper), so a failure shows the failure line plus the single completion event.

Handlers never write request-entry or request-completion lines of their own (`request received` / `request completed` are forbidden); they emit only domain events. `scripts/check-log-events.py` enforces that no such string remains and that `product_app` wraps `RequestResultLog` inside `RequestIdMiddleware`; its self-test runs in CI next to the other guards.

## Field discipline

- **Structured fields over string interpolation**: `tracing::debug!(user_id, "login rejected")`, not `tracing::debug!("login rejected for user {username}")`.
- **Numeric IDs only** for identity (`user_id` / `task_id` / `texture_id`); never username, email, or profile names, and never their values in any field. Human context comes from joining audit tables. Closed-set classifications (`reason = "name_taken"`) and lengths (`name_len`, `username_len`) are fine.
- **Existence over value** for sensitive context: `has_user_agent = user_agent.is_some()`, `has_ip_address = ip_address.is_some()` (the token/session paths already do this).
- **Error objects into warn/error**: `error = %error`; let tracing carry the structure instead of hand-building strings.
- **Lifecycle phase names**: transaction boundaries must be visible — task enqueue and wake log `phase = "record_inserted"` (the row is written inside a transaction that may still roll back), `phase = "enqueue_committed"` (after commit) and `phase = "wake_signaled"` (after telling the consumers).

## Service and background-task lifecycle events

- Each service use case logs its outcome at `debug`: completion with numeric input IDs and outcome flags, and each rejection branch with a static `reason` classification. Rejected values are never logged.
- Fire-and-forget and degraded paths always log `warn!(error = %error, …)`; swallowing an error silently is a review finding. Audit entries stay in audit; logs never copy audit payloads.
- Background task handlers (`TexturePreview`): `background task started` (`task_id`, `task_kind`, `attempt`), `background task completed` (`task_id`, `task_kind`, `attempt`, `duration_ms`, result flags), `background task attempt failed` (`task_id`, `task_kind`, `attempt`, `error_code`, `reason` = retry class), `background task stopped` (`outcome = "interrupted"`), and `background task failure classified` (`task_kind`, `retry_class`, `error_code`, `error`).
- Scheduled product tasks (system health check, storage consistency check, texture cleanup): `scheduled task started` (`task`) and `scheduled task completed` / `scheduled task degraded` / `scheduled task failed` (`task`, `outcome`, `code` on failures, `duration_ms`). Forge's account-purge handler and the queue's own claim and lease logs stay Forge-owned; the product's `purge_deleted_in` hook emits its own completion event.
- Forge's `TaskQueue::ensure` commits before returning, so the preview task ensure logs `phase = "enqueue_committed"` for a new row and `phase = "existing_task"` when a live task already holds the target.

## Never log

The following never appear in logs, error messages, or audit plaintext (matches the AGENTS.md security rules):

- access/refresh/client tokens, session secrets, JWTs, signing private keys, forwarded texture tickets
- passwords, MFA secrets, external auth credentials, SMTP/storage credentials
- the **values** of email addresses, IP addresses, user agents, usernames and player/profile names (existence booleans and lengths are fine)
- business payloads, file names, raw request paths or queries, or storage-key contents beyond texture hashes

**Two known traps new code must avoid:**

1. **Error text embeds input.** `aster_forge_validation::ValidationError`'s Display looks like `invalid email policy domain '{value}'`; serde_json's invalid-type branch embeds value fragments too. Passing `error = %error` through writes the raw input into logs. For inputs containing personal data (emails, player names), log a closed-set classification (e.g. `parse/empty/length/non_ascii/malformed`) plus length/position, never the error text. See `src/config/local_email_policy.rs` and its `redaction_tests`.
2. **Debug output is not a redaction boundary.** `SecretString`'s Debug is redacted, but ordinary structs Debug-print every field — do not use `%?` / `{:?}` on structs carrying user data.

## Redaction regression tests

For any "X must not appear in logs" behavior, write a regression test with `aster_forge_logging::test_support::CapturedLogs`: capture the log text and assert it does not contain the sensitive original. The request-log, mail and Yggdrasil log tests assert no raw path, query, email address or player name leaks. Run the matching capture test when changing log fields.

## Mechanism roadmap (Forge)

- **#50 field contract**: field whitelist (undeclared fields never enter records), resource/scope/record JSON envelope with a versioned mapping id, errors as classes/codes, bounded flush-failure counters. This page keeps the product-side field semantics and privacy policy, to be mapped into declarations when it lands.
- **#45 OTEL tracing**: trace provider/propagator/lifecycle and local log correlation. The product owns service identity, sampling trust, and business spans.
- Until both land, the runtime discipline on this page is the entire defense; migrate per their guides afterwards, keeping the product-policy sections of this page.
