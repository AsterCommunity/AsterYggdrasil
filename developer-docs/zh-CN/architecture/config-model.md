# 配置模型

AsterYggdrasil 使用与 AsterDrive 相同的三轨配置模型，Forge 拥有共享部分。

| 轨道 | 归属 | 位置 |
| --- | --- | --- |
| 静态 TOML 快照 | 产品 loader（`src/config/loader.rs`，`src/config/mod.rs` 的 OnceLock） | `config.toml`，schema 在 `src/config/schema.rs` |
| 可热更运行时配置 | `aster_forge_config::SyncRuntimeConfig`，由 `RuntimeConfig` 包装 | `system_config` DB 表 |
| system-config 定义 | 产品注册表（`src/config/definitions/`），由 Forge 校验归一化 | `ensure_defaults` 播种 |

## 静态 TOML

各 schema 段及归属（`src/config/schema.rs` 的 `Config`）：

| 段 | schema 归属 |
| --- | --- |
| `cache` | `aster_forge_cache::CacheConfig` |
| `config_sync` | `aster_forge_config::ConfigSyncConfig` |
| `logging` | `aster_forge_logging::LoggingConfig` |
| `observability` | `aster_forge_metrics::ObservabilityConfig` |
| `database` | `aster_forge_db::DatabaseConfigInput` |
| `object_storage`（Rust 域名 `texture_storage`） | 产品 crate `aster_yggdrasil_texture_storage::TextureStorageConfig` |
| `deployment`、`server`、`worker`、`auth`、`network_trust`、`rate_limit`、`frontend`、`secrets` | 产品 schema（`src/config/<domain>.rs`） |

注意：

- `texture_storage` 通过 `#[serde(rename = "object_storage")]` 保留 TOML/wire 键 `object_storage`；Rust 域名以 texture 优先。
- `auth` 承载仅启动期的 JWT 签名密钥（`jwt_secret`）；轮换需要重启。
- `secrets.master_key` 加密存放在数据库里的密钥（外部登录的 client 凭据、启动器 client token、Yggdrasil 签名私钥），每种用途各用一个 `SecretContext`。首次启动时生成，读取时校验（弱密钥或带首尾空白会拒绝启动），同一数据库的所有实例必须使用同一把。
- 数据库凭据接受纯 URL 或 inline table（`base_url`/`username`/`password`），避免原始凭据进入 debug 输出。

## RuntimeConfig

`RuntimeConfig`（`src/config/runtime_config.rs`）由两部分组成：

- `values` —— Forge `SyncRuntimeConfig<Product>` 的存储设置缓存；每项设置用它自己的 typed key 读（`KEY.read(runtime_config.values())`）。
- `derived` —— 请求路径上反复读的策略集合（`AuditLogRuntimeSettings`、`RuntimeAuthPolicy`、`RuntimeCorsPolicy`、`MailSettings`、`RuntimeYggdrasilPolicy`、`RuntimeTextureLibraryPolicy` 等十五个 `DerivedConfig`），从 `values` 构建并自动跟随缓存变化；某个存储值被规则拒绝时，派生值保持上一个可用值。

启动走 `RuntimeConfig::load_at_startup`：每个存储值按与写入相同的检查校验，被拒绝的值让启动失败（报 key 和规则，不报值）。运行中的变更由管理端配置 API 和 config-sync reload 订阅（`services/ops/config/runtime.rs` 的 `run_config_reload_subscription`）写进缓存，派生值自动跟随——没有手工重建步骤。

TTL 类 key（`auth_access_token_ttl_secs`、`auth_refresh_token_ttl_secs` 等）是普通 runtime 设置，对下一个签发的 token 生效。JWT 签名密钥是启动期静态配置（`auth.jwt_secret`），轮换要重启；Forge 的验证栈（`JwtVerifier`、`PasswordHashRuntime`、`LoginBackoff`）在 `src/runtime/accounts.rs` 启动时构建。

## System-Config 注册表

`src/config/definitions/`（`mod.rs` + `categories.rs`）声明每个可热更 key 的默认值、值类型、归一化函数和可见性；key 本身由各领域模块（`src/config/<domain>.rs`）用 `define_config_group!` 定义，`CONFIG_REGISTRY` 由 10 个组组成：`site_url`、`branding`、`auth_runtime`、`cors`、`audit`、`mail`、`yggdrasil`、`texture_library`、`texture_preview`、`operations`。`ensure_defaults`（`services/ops/config/system.rs`）在启动时播种缺失 key。管理端配置 API 通过该注册表读写；归一化在入库前拒绝非法值。

## Config Sync

多实例部署启用 `config_sync`（`redis` backend）。管理端变更通过 `aster_forge_config::ConfigSyncRuntime` 发布 reload 通知；follower 应用到自己的 `RuntimeConfig` 快照。命名空间为 `aster_yggdrasil.config_reload`。
