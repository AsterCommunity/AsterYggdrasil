# Contributing to AsterYggdrasil

## Community Expectations

Please read and follow the [Code of Conduct](CODE_OF_CONDUCT.md) before participating in issues, pull requests, discussions, and review threads.

## Getting Started

Backend tests use [cargo-nextest](https://nexte.st/). Install it before running the test commands below.

1. Fork the repository
2. Clone your fork:
   ```bash
   git clone https://github.com/<your-github-username>/AsterYggdrasil.git
   cd AsterYggdrasil
   git remote add upstream https://github.com/AsterCommunity/AsterYggdrasil.git
   ```
3. Build and run:
   ```bash
   # Frontend
   cd frontend-panel && bun install --frozen-lockfile && bun run build && cd ..

   # Backend
   cargo run
   ```

## Development Workflow

### AI-Assisted Contributions

The AI-assisted contributions policy lives in [`.github/ai-policy.md`](.github/ai-policy.md); the repository's AI-attribution gate quotes that file verbatim in its review, so it is the single source of the policy text.


### Branch Naming

- `feat/<description>` - New features
- `fix/<description>` - Bug fixes
- `refactor/<description>` - Refactoring
- `docs/<description>` - Documentation

### Commit Messages

Use conventional commits:

```
feat(yggdrasil): add session-forward texture URL rewriting
fix(auth): handle expired refresh token correctly
refactor(texture): split upload pipeline into modules
docs: update launcher setup guide
```

### Before Submitting a PR

```bash
# Backend checks
cargo fmt --all -- --check
cargo check
cargo nextest run --profile ci --workspace --lib
cargo clippy --workspace --all-targets --all-features -- -D warnings

# Frontend checks
cd frontend-panel
bun run check
bun run build
```

Prefer a targeted `cargo nextest run --profile ci --lib <filter>` or `cargo nextest run --profile ci --test <name> <filter>` while iterating; run a
broader suite when the change crosses service, database, texture storage, or protocol boundaries.
For PostgreSQL or MySQL coverage, use the shared container suites rather than switching runners:

```bash
ASTER_TEST_DATABASE_BACKEND=postgres cargo nextest run --profile database --test test_database_backends
ASTER_TEST_DATABASE_BACKEND=mysql cargo nextest run --profile database --test test_database_backends
```

Shared containers are managed by `aster_forge_test` (`TestContainerSuite`), keyed by checkout
directory so parallel clones reuse their own instance; stale per-test databases are pruned
automatically on the next run.

If an API surface or OpenAPI schema changes, also run:

```bash
cargo nextest run --profile ci --features openapi --test generate_openapi
cd frontend-panel
bun run generate-api
```

## Project Conventions

### Error System (Two Layers)

- **Internal**: `AsterError` variants expose `E100`-style internal codes for logs and debugging
- **API**: `AsterErrorCode` exposes stable string wire codes such as `success`, `auth.credentials_failed`, and `minecraft_texture.storage_failed`

### API Response Format

Serialization is delegated to Forge's validated envelope (`ForgeApiResponse`) through the transparent
adapter in `src/api/response.rs`; constructors reject success-code/error-data and failure-code/success-data
mismatches at compile time.

```json
{ "code": "success", "msg": "", "data": { ... } }
{ "code": "auth.credentials_failed", "msg": "Invalid Credentials", "error": { "retryable": false } }
```

### State Traits

- Service functions take a single `state: &impl SharedRuntimeState` (or a narrower capability trait such as `MailRuntimeState`); capability traits compose via supertraits in `src/runtime/state_traits.rs`
- Test states come from `runtime::test_support` fixtures, not hand-assembled `AppStateParts`

### Workspace Layout

- `aster_yggdrasil` — application shell: API routes, services, runtime assembly
- `aster_yggdrasil_model` — SeaORM entities and domain types, no business logic, never depends on the application crate
- `aster_yggdrasil_migration` — database migrations with a standalone CLI binary
- `aster_yggdrasil_render` — skin preview rendering

### Service Module Layout

- Subdomain modules follow the AsterDrive layout: `services/auth_service/{login,registration,session,tokens,...}`, `services/mail/{audit,outbox,sender,template}`
- Service files stay facade-first: `mod.rs` declares submodules and re-exports the public surface, so `crate::services::auth_service::login` paths remain stable across refactors

### Frontend Conventions

- Type checking: TypeScript 7 native `tsgo` with incremental project caches
- Linting: `biome`, not ESLint
- No TS enums (`erasableSyntaxOnly`), use `as const` objects
- Type imports must use `import type` (`verbatimModuleSyntax`)
- Frontend types in `src/types/api.ts` derive from `src/services/api.generated.ts`, which is regenerated from the backend OpenAPI document — never hand-edit the generated file

## Architecture

See the [developer documentation](developer-docs/README.md) for the current module and runtime boundaries, and the [AsterForge documentation](https://forge.docs.astercosm.com/) for the shared runtime mechanics this project consumes.

## License

By contributing, you agree that your contributions will be licensed under either the Apache License, Version 2.0 or the MIT license, at the recipient's option.
