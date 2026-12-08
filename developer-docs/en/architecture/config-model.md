# Config Model

AsterYggdrasil uses the same three-track config model as AsterDrive, with Forge owning the shared pieces.

| Track | Owner | Where |
| --- | --- | --- |
| Static TOML snapshot | Product loader (`src/config/loader.rs`, OnceLock in `src/config/mod.rs`) | `config.toml`, schema in `src/config/schema.rs` |
| Hot-reloadable runtime config | `aster_forge_config::SyncRuntimeConfig` behind `RuntimeConfig` | `system_config` DB table |
| System-config definitions | Product registry (`src/config/definitions.rs`) validated and normalized by Forge | seeded by `ensure_defaults` |

## Static TOML

Schema sections and their owners:

| Section | Schema owner |
| --- | --- |
| `cache` | `aster_forge_cache::CacheConfig` |
| `config_sync` | `aster_forge_config::ConfigSyncConfig` |
| `logging` | `aster_forge_logging::LoggingConfig` |
| `deployment`, `server`, `database`, `auth`, `network_trust`, `rate_limit`, `texture_storage` | Product schema |

Notes:

- `texture_storage` keeps the TOML/wire key `object_storage` via `#[serde(rename = "object_storage", alias = "texture_storage")]` so deployed configuration files keep working; the Rust domain name is texture-first.
- `auth` carries boot-time-only secrets (`jwt_secret`, `mfa_secret_key`, `signature_key_secret_key`, `verification_secret_key`); rotating them requires a restart. Any of the four that is missing is generated on first start and written back to `config.toml` through Forge's `ensure_generated_secrets` (atomic, `0600`, never overwriting a value and never writing back one an `ASTER__AUTH__*` variable supplies). `signature_key_secret_key` is a Forge `MasterKey` sealing `yggdrasil_signature_private_key`; `verification_secret_key` is the Forge `MasterKey` the verification token and cooldown stores derive their keys from; server startup refuses a missing or weak one.
- Database credentials accept either a plain URL or an inline table (`base_url`/`username`/`password`) to keep raw credentials out of debug output.

## RuntimeConfig

`RuntimeConfig` (`src/config/runtime_config.rs`) wraps `SyncRuntimeConfig<system_config::Model>` and adds:

- `load_at_startup` — the first load; refuses startup while a stored token lifetime is outside Forge's `TokenLifetime` range. `reload` replaces the snapshot later and returns what changed.
- `install_auth_runtimes` — builds `AuthRuntimes` (Forge `JwtSigner`/`JwtVerifier` with the boot-time secret, a bounded `PasswordHashRuntime`, and a dummy-hash credential).
- `apply`/`remove` — hot-reload a single key from the admin config API.
- `token_lifetimes` — the access and refresh lifetimes each issuance passes to the signer. A changed key is parsed when it arrives; an invalid one keeps the last valid value and logs a warning.
- Values derived with Forge's `DerivedConfig` (the audit-log allowlist and the CORS policy) — built from the snapshot on first use after each change.

TTL keys (`auth_access_token_ttl_secs`, `auth_refresh_token_ttl_secs`, ...) hot-reload. The JWT secret does not.

## System-Config Registry

`src/config/definitions.rs` declares every hot-reloadable key with defaults, value types, normalization functions, and visibility. `ensure_defaults` seeds missing keys at startup. The admin config API reads/writes through this registry; normalization rejects invalid values before storage.

## Config Sync

Multi-instance deployments enable `config_sync` (`redis` backend). Admin mutations publish reload notifications through `aster_forge_config::ConfigSyncRuntime`; other instances reload their own `RuntimeConfig` snapshot from the database, and also compare it with the database about every 3 minutes (`ConfigCheck`), so a lost notification is caught. The message namespace is `com.astercosm.yggdrasil` (`src/components.rs`); Forge derives the reload topic `com.astercosm.yggdrasil.config_reload` from it, and the Redis channel adds the endpoint's database number (`com:astercosm:yggdrasil:config_reload:db<N>`). There is no topic setting.
