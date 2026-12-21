# Config Model

AsterYggdrasil uses the same three-track config model as AsterDrive, with Forge owning the shared pieces.

| Track | Owner | Where |
| --- | --- | --- |
| Static TOML snapshot | Product loader (`src/config/loader.rs`, OnceLock in `src/config/mod.rs`) | `config.toml`, schema in `src/config/schema.rs` |
| Hot-reloadable runtime config | `aster_forge_config::SyncRuntimeConfig` behind `RuntimeConfig` | `system_config` DB table |
| System-config definitions | Product registry (`src/config/definitions/`) validated and normalized by Forge | seeded by `ensure_defaults` |

## Static TOML

Schema sections and their owners (the `Config` struct in `src/config/schema.rs`):

| Section | Schema owner |
| --- | --- |
| `cache` | `aster_forge_cache::CacheConfig` |
| `config_sync` | `aster_forge_config::ConfigSyncConfig` |
| `logging` | `aster_forge_logging::LoggingConfig` |
| `observability` | `aster_forge_metrics::ObservabilityConfig` |
| `database` | `aster_forge_db::DatabaseConfigInput` |
| `object_storage` (Rust domain name `texture_storage`) | product crate `aster_yggdrasil_texture_storage::TextureStorageConfig` |
| `deployment`, `server`, `worker`, `auth`, `network_trust`, `rate_limit`, `frontend`, `secrets` | Product schema (`src/config/<domain>.rs`) |

Notes:

- `texture_storage` keeps the TOML/wire key `object_storage` via `#[serde(rename = "object_storage")]`; the Rust domain name is texture-first.
- `auth` carries the boot-time-only JWT signing secret (`jwt_secret`); rotating it requires a restart.
- `secrets.master_key` seals the secrets stored in the database (external sign-in client secrets, launcher client tokens, the Yggdrasil signature private key), one `SecretContext` per purpose. It is generated on first start, validated when read (a weak or padded key refuses startup), and must be the same on every instance of a database.
- Database credentials accept either a plain URL or an inline table (`base_url`/`username`/`password`) to keep raw credentials out of debug output.

## RuntimeConfig

`RuntimeConfig` (`src/config/runtime_config.rs`) has two parts:

- `values` — the Forge `SyncRuntimeConfig<Product>` cache of the stored settings; each setting is read with its typed key (`KEY.read(runtime_config.values())`).
- `derived` — the policy set that request paths read repeatedly (`AuditLogRuntimeSettings`, `RuntimeAuthPolicy`, `RuntimeCorsPolicy`, `MailSettings`, `RuntimeYggdrasilPolicy`, `RuntimeTextureLibraryPolicy`, and the rest — fifteen `DerivedConfig`s), built from `values` and rebuilt automatically as the cache changes; a stored value a rule refuses keeps the last good derived value.

Startup goes through `RuntimeConfig::load_at_startup`: every stored value is checked the same way a write would check it, and a refused value fails startup (naming the key and the rule, never the value). While running, mutations from the admin config API and the config-sync reload subscription (`run_config_reload_subscription` in `services/ops/config/runtime.rs`) land in the cache and the derived values follow automatically — there is no manual rebuild step.

TTL keys (`auth_access_token_ttl_secs`, `auth_refresh_token_ttl_secs`, ...) are ordinary runtime settings and apply to the next issued token. The JWT signing secret is a boot-time static setting (`auth.jwt_secret`); rotating it requires a restart. Forge's verification stack (`JwtVerifier`, `PasswordHashRuntime`, `LoginBackoff`) is built at startup in `src/runtime/accounts.rs`.

## System-Config Registry

`src/config/definitions/` (`mod.rs` + `categories.rs`) declares every hot-reloadable key with defaults, value types, normalization functions, and visibility; the keys themselves are defined by their domain modules (`src/config/<domain>.rs`) with `define_config_group!`, and `CONFIG_REGISTRY` is composed of ten groups: `site_url`, `branding`, `auth_runtime`, `cors`, `audit`, `mail`, `yggdrasil`, `texture_library`, `texture_preview`, `operations`. `ensure_defaults` (`services/ops/config/system.rs`) seeds missing keys at startup. The admin config API reads/writes through this registry; normalization rejects invalid values before storage.

## Config Sync

Multi-instance deployments enable `config_sync` (`redis` backend). Admin mutations publish reload notifications through `aster_forge_config::ConfigSyncRuntime`; followers apply them into their own `RuntimeConfig` snapshot. The namespace is `aster_yggdrasil.config_reload`.
