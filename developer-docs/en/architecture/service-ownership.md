# Service Module Ownership

The service layer is organized by **domain plane** (mirroring AsterDrive's `auth/` / `user/` / `ops/` structure): module names carry no `_service` suffix, and `services/mod.rs` declares only the top-level domains. Each domain's `mod.rs` declares submodules and re-exports the public surface; handlers only authenticate, extract parameters, call the service, and return a response; repositories live in `src/db/repository/`; DTOs live in `src/api/dto/`.

## Domain Planes

```text
services/
├── auth/             Auth plane: local (site accounts), external (federated login), passkey,
│                     captcha, request (protocol-side request reading: bearer token, origin)
├── user/             User domain: account (the Yggdrasil user view of a Forge account),
│                     account_hooks, admin (with admin_actor, admin_guard), ban, invitation,
│                     profile (profiles/avatars + Minecraft profile product reads)
├── ops/              Operations plane: admin (overview), audit, config, health, task
├── texture/          Texture domain: asset, upload, wardrobe, library, preview, builtin, cache
├── yggdrasil/        Protocol domain: session_flow (protocol flows), session_forward, signature
├── mail/             Mail domain
└── commit_effects.rs CommitEffects: post-commit side effects graded by commit outcome
```

## Service Modules

| Module | Domain | Submodules |
| --- | --- | --- |
| `services/auth/local/` | Site accounts on Forge's account kernel: registration, activation, sign-in/sign-out, token rotation and verification, sessions, email change, password reset, password change, flow policy, access review | `shared` `sign_in` `signed_in` `session` `tokens` `registration` `activation` `password_change` `password_reset` `email_change` `reverify` `access_review` `flow_policy` |
| `services/auth/external/` | External auth providers, the sign-in on Forge's external flows (start, callback, mail step, link page), linked identities | `sign_in` `mail_step` `link_page` `links` `providers` `provider_config` `hooks` `normalize` |
| `services/auth/passkey.rs` | Passkey/WebAuthn registration and authentication | single file + `passkey/reverify.rs` |
| `services/auth/captcha.rs` | Captcha generation and verification | single file |
| `services/auth/request.rs` | Yggdrasil-side request reading: launcher bearer tokens, request origin, browser-request refusals | single file |
| `services/user/account.rs` | The user view of a Forge account plus the `account_profiles` row (identity, address, credential, status, role, avatar) | single file |
| `services/user/account_hooks/` | Hook adapters for account kernel events | single file |
| `services/user/profile/` | Site user profiles and avatars, Minecraft profile product reads | `avatar*` `info` `details` `minecraft` `shared` |
| `services/user/admin.rs` | Admin account management (listing and reads, writes through Forge's `AccountFlows` administration) | single file + `admin/` (`create` `delete` `update`), `admin_actor.rs`, `admin_guard.rs` |
| `services/user/ban.rs` | Player capability bans: list/create/update/revoke, enforcement queries | single file |
| `services/user/invitation.rs` | Invitation creation, revocation, acceptance | single file |
| `services/yggdrasil/session_flow/` | Yggdrasil protocol flows: authenticate/refresh/invalidate/signout, join/hasJoined, profile lookup, metadata, texture property signing, protocol errors | `auth` `login` `session` `token` `profile` `properties` `metadata` `cache` `error` `minecraft_services` |
| `services/yggdrasil/session_forward.rs` | Session-forward server management: builtin seeding, CRUD, upstream checks, audit details | single file |
| `services/yggdrasil/signature.rs` | Yggdrasil signing key generation and rotation | single file |
| `services/texture/` | Wardrobe texture lifecycle: upload, processing, binding, deletion, previews, maintenance | `asset` (`image` `deletion` `maintenance` `query`) `upload` `wardrobe` `library` (`catalog` `review` `reports` `tags`) `preview` `builtin` `cache` `shared` `validation` `types` `error` |
| `services/mail/` | Mail outbox dispatch, templates, sending, mail audit | `outbox` `outbox_runtime` `audit` `sender` `template` |
| `services/ops/admin/overview.rs` | Admin overview aggregation and system health summary | single file |
| `services/ops/audit/` | Audit input, context, query, CSV export, and presentation | `context` `details` `export` `filters` `manager` `models` `presentation` `query` `runtime` |
| `services/ops/config/` | Runtime config service layer above the static config track: get/set/delete, config actions, public config, schema, the reload subscription | `actions` `public` `runtime` `schema` `system` |
| `services/ops/health/` | Readiness and diagnostics health scopes (including the audit component report) | `mod.rs` + `audit.rs` |
| `services/ops/task/` | Background task creation, admin list/retry/cancel/cleanup, presentation | `admin` `presentation` `texture_preview` `types` |

## State Traits

Service functions take a single capability trait instead of flat bound lists:

```rust
pub async fn sign_in_with_password<S>(state: &impl SharedRuntimeState, ...) -> Result<...>
```

Capability traits compose via supertraits in `src/runtime/state_traits.rs`:

- The ten base members of `SharedRuntimeState`: `DatabaseRuntimeState`, `AppConfigRuntimeState`, `RuntimeConfigRuntimeState`, `CacheRuntimeState`, `RateLimitRuntimeState` (GCRA limiter), `TextureStorageRuntimeState` (texture store), `MetricsRuntimeState`, `AuditRuntimeState`, `AccountRuntimeState` (Forge account kernel), `PermissionRegistryRuntimeState`
- `SharedRuntimeState` = all of the above
- `MailRuntimeState: SharedRuntimeState` adds `mail_sender()`, `mail_outbox_store()`, `mail_outbox_wakeup()`
- `TaskQueueRuntimeState` (a standalone capability) adds `task_queue()`
- `ConfigSyncRuntimeState` (a standalone capability) adds `config_sync()`
- `YggdrasilSessionForwardRuntimeState: SharedRuntimeState` adds the forwarded HTTP client

Only genuinely narrow helpers keep two-capability bounds. The concrete `AppState` implements everything; tests use `runtime::test_support::setup_state`.

## Forge Delegation

What the services do **not** own (delegated to Forge crates):

- Accounts, sessions, credential verification, and the login backoff — the `aster_forge_auth` account kernel (the `AccountKernel` exposed through `AccountRuntimeState`, connected at startup by `src/runtime/accounts.rs`)
- JWT signing/verification — Forge `aster_forge_auth::tokens` (the same kernel)
- Audit buffering and drain — `aster_forge_audit::AuditWriter` (`AuditRuntimeState`)
- Token/session claims model — Forge `TokenClaims`
- Mail outbox state machine and delivery — `aster_forge_mail` (`MailOutboxStore` + `mail_outbox_wakeup`)
- Rate limiting and trusted-proxy IP resolution — `aster_forge_middleware`
- Metrics provider and infra recorder — `aster_forge_metrics`
- Background task claim/lease/retry rules — `aster_forge_tasks` (`TaskQueue`)
- Outbound HTTP — `aster_yggdrasil_outbound` (single construction point via `Profile` + `ClientConfig`)
