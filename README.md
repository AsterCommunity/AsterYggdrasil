<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/readme/asteryggdrasil-on-dark.svg" />
    <img src="assets/readme/asteryggdrasil-on-light.svg" alt="AsterYggdrasil" width="320" />
  </picture>
</p>

<p align="center">
  A self-hosted Minecraft skin site and Yggdrasil/authlib-injector authentication server in Rust.
  <br />
  Site accounts, player profiles, launcher login, join/hasJoined verification, skin and cape hosting, and a public texture library — one dual-licensed single-binary service built on AsterForge.
</p>

<p align="center">
  <a href="https://railway.com/deploy/asteryggdrasil"><img src="https://railway.com/button.svg" alt="Deploy on Railway" height="42"></a>
</p>

<p align="center">
  <a href="https://yggdrasil.docs.astercosm.com/"><img alt="Documentation Site" src="https://img.shields.io/badge/docs-Astro-0F766E?style=for-the-badge&logo=astro&logoColor=white"></a>
  <a href="https://demo.yggdrasil.astercosm.com/"><img alt="Demo" src="https://img.shields.io/badge/demo-live-15803D?style=for-the-badge"></a>
  <a href="README.zh.md"><img alt="中文 README" src="https://img.shields.io/badge/README-%E4%B8%AD%E6%96%87-E11D48?style=for-the-badge"></a>
  <a href="docs/src/content/docs/en/start/quick-start.md"><img alt="Getting Started" src="https://img.shields.io/badge/getting%20started-guide-2563EB?style=for-the-badge"></a>
  <a href="docs/src/content/docs/en/integration/launcher-setup.md"><img alt="Launcher Setup" src="https://img.shields.io/badge/authlib--injector-setup-0EA5E9?style=for-the-badge"></a>
  <a href="docs/src/content/docs/en/deploy/docker.md"><img alt="Docker" src="https://img.shields.io/badge/docker-deployment-2496ED?style=for-the-badge&logo=docker&logoColor=white"></a>
  <a href="developer-docs/README.md"><img alt="Developer Docs" src="https://img.shields.io/badge/developer-docs-059669?style=for-the-badge"></a>
  <img alt="Rust 1.95+" src="https://img.shields.io/badge/rust-1.95%2B-B7410E?style=for-the-badge&logo=rust&logoColor=white">
  <img alt="License MIT OR Apache-2.0" src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-0F172A?style=for-the-badge">
</p>

## What is AsterYggdrasil?

AsterYggdrasil is a self-hosted identity and texture service for private Minecraft deployments, built on the [AsterForge](https://github.com/AsterCommunity/AsterForge) runtime. It covers the full skin-site workflow: site accounts with captcha-protected auth flows, Minecraft player profiles, launcher login through the Yggdrasil/authlib-injector protocol, server join verification, skin and cape uploads with PNG re-encoding, hash-based public texture reads, a moderated public texture library, and scoped admin/operator workflows.

It focuses on the Minecraft/Yggdrasil domain. It is not a Minecraft server manager, not a Mojang replacement for arbitrary online-mode clients, and not a plugin ecosystem.

## Where it fits

AsterYggdrasil is a good fit when you:

- operate Minecraft servers in the authlib-injector or offline-login ecosystem and want your own auth source
- want full control of player accounts, profiles, texture files, signing keys, the database, and backups
- need Yggdrasil/authlib-injector-compatible protocol endpoints your launchers already speak
- want to start with SQLite and local storage, then move to PostgreSQL/MySQL and S3/MinIO later
- want a single Rust binary with an embedded frontend instead of a PHP runtime stack
- want a codebase meant to be read, modified, and self-deployed

It is probably not the right first choice when you need:

- a commercial-grade operations panel validated for large public traffic, without your own review
- client-side presigned uploads to S3/MinIO (uploads are server-side streaming)
- multi-instance high availability with automatic failover
- Minecraft server lifecycle management (world hosting, plugins, console)
- a public replacement for Mojang online-mode auth

## Capabilities

- **Site accounts** — registration, login, refresh, logout, first-admin setup, invitations, access-review flows, passkeys, external authentication (OIDC/OAuth2/GitHub/Google/Microsoft/QQ), bans, and scoped operators.
- **Yggdrasil protocol** — `authenticate`/`refresh`/`validate`/`invalidate`/`signout`, `join`/`hasJoined`, profile lookup, and signed texture properties with a rotatable signing key.
- **Minecraft profiles** — multiple profiles per account, controlled renames that keep UUIDs and textures while invalidating launcher tokens.
- **Textures** — skin/cape upload with PNG re-encoding and dimension checks, legacy cape compatibility, hash-addressed public reads, local/S3/MinIO storage, and forwarded-texture URLs for session-forward servers.
- **Texture library** — public submission, review/publish/unpublish moderation, tags, copying to wardrobe, and reporting.
- **Operations** — runtime config with hot reload, background tasks with health reporting, Prometheus metrics, CSRF/security headers/rate limiting, and structured error codes.

## Quick start

### Run from source

```bash
git clone https://github.com/AsterCommunity/AsterYggdrasil.git
cd AsterYggdrasil
cargo run
```

The server boots with SQLite and local storage, seeds defaults, and prints the listen address. The embedded frontend is served from the same port; the Yggdrasil API root lives at `/api/yggdrasil`.

### Railway

One-click deploy with the hosted template (PostgreSQL + persistent volume included):

<a href="https://railway.com/deploy/asteryggdrasil"><img src="https://railway.com/button.svg" alt="Deploy on Railway" height="36"></a>

After the template finishes provisioning, work through the pre-launch checks in the [deployment overview](docs/src/content/docs/en/deploy/index.md) — public URLs, skinDomains and backups still need your attention.

### Docker

See [Docker deployment](docs/src/content/docs/en/deploy/docker.md) for the container deployment and volume layout.

### Configure a launcher

Point your authlib-injector launcher at `http://<host>:<port>/api/yggdrasil` (or your reverse-proxied domain). See [launcher setup](docs/src/content/docs/en/guide/launcher-setup.md) for per-launcher instructions.

## Documentation

- [Documentation site](https://yggdrasil.docs.astercosm.com/) — Chinese-first, English source under `docs/src/content/docs/en/`
- [Live demo](https://demo.yggdrasil.astercosm.com/) — hosted demo instance (Railway, PostgreSQL)
- [Getting started](docs/src/content/docs/en/start/quick-start.md) · [launcher setup](docs/src/content/docs/en/integration/launcher-setup.md) · [profiles](docs/src/content/docs/en/players/profiles.md) · [configuration reference](docs/src/content/docs/en/reference/config/index.md)
- [Admin console](docs/src/content/docs/en/admin/index.md) · [background tasks](docs/src/content/docs/en/admin/audit-tasks.md) · [user bans](docs/src/content/docs/en/admin/user-bans.md)
- [Docker deployment](docs/src/content/docs/en/deploy/docker.md) · [Railway template](https://railway.com/deploy/asteryggdrasil) · [example config](config.example.toml)
- [Developer docs](developer-docs/README.md) · [OpenAPI export](tests/generate_openapi.rs) (`cargo nextest run --profile ci --features openapi --test generate_openapi`)

## Development

Test commands use [cargo-nextest](https://nexte.st/) (`cargo install cargo-nextest`); setup details are in [CONTRIBUTING.md](CONTRIBUTING.md).

```bash
# backend
cargo check
cargo nextest run --profile ci --workspace --lib
cargo clippy --workspace --all-targets --all-features -- -D warnings

# frontend
cd frontend-panel
bun install
bun run check
bun run test

# docs site
cd docs && bun install && bun run dev
```

Project layout: the `aster_yggdrasil` crate owns the application (API, services, runtime assembly); `aster_yggdrasil_model` owns SeaORM entities and domain types; `aster_yggdrasil_migration` owns database migrations; `aster_yggdrasil_render` renders skin previews; `aster_yggdrasil_protocol` owns the project-agnostic Yggdrasil wire model and error state machine; `aster_yggdrasil_outbound` centralizes outbound HTTP policy; and `aster_yggdrasil_texture_storage` owns the texture object-storage contract (the `TextureStore` trait, its error type, and object-storage configuration types). Shared runtime mechanics come from [`AsterForge`](https://github.com/AsterCommunity/AsterForge) crates pinned on crates.io.

## License

Dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.
