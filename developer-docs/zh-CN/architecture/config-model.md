# 配置模型

AsterYggdrasil 使用与 AsterDrive 相同的三轨配置模型，Forge 拥有共享部分。

| 轨道 | 归属 | 位置 |
| --- | --- | --- |
| 静态 TOML 快照 | 产品 loader（`src/config/loader.rs`，`src/config/mod.rs` 的 OnceLock） | `config.toml`，schema 在 `src/config/schema.rs` |
| 可热更运行时配置 | `aster_forge_config::SyncRuntimeConfig`，由 `RuntimeConfig` 包装 | `system_config` DB 表 |
| system-config 定义 | 产品注册表（`src/config/definitions.rs`），由 Forge 校验归一化 | `ensure_defaults` 播种 |

## 静态 TOML

各 schema 段及归属：

| 段 | schema 归属 |
| --- | --- |
| `cache` | `aster_forge_cache::CacheConfig` |
| `config_sync` | `aster_forge_config::ConfigSyncConfig` |
| `logging` | `aster_forge_logging::LoggingConfig` |
| `deployment`、`server`、`database`、`auth`、`network_trust`、`rate_limit`、`texture_storage` | 产品 schema |

注意：

- `texture_storage` 通过 `#[serde(rename = "object_storage", alias = "texture_storage")]` 保留 TOML/wire 键 `object_storage`，已部署的配置文件继续可用；Rust 域名以 texture 优先。
- `auth` 承载仅启动期的密钥（`jwt_secret`、`mfa_secret_key`、`signature_key_secret_key`、`verification_secret_key`）；轮换需要重启。这四个密钥中缺失的会在首次启动时生成，并通过 Forge 的 `ensure_generated_secrets` 写回 `config.toml`（原子写入、`0600`、不覆盖已有值、不写回由 `ASTER__AUTH__*` 环境变量提供的值）。`signature_key_secret_key` 是密封 `yggdrasil_signature_private_key` 的 Forge `MasterKey`；`verification_secret_key` 是验证令牌与冷却存储派生密钥所用的 Forge `MasterKey`；缺失或强度不足时服务拒绝启动。
- 数据库凭据接受纯 URL 或 inline table（`base_url`/`username`/`password`），避免原始凭据进入 debug 输出。

## RuntimeConfig

`RuntimeConfig`（`src/config/runtime_config.rs`）包装 `SyncRuntimeConfig<system_config::Model>`，并增加：

- `load_at_startup` —— 首次加载；已保存的 token 有效期超出 Forge `TokenLifetime` 范围时拒绝启动。之后由 `reload` 替换快照并返回变化。
- `install_auth_runtimes` —— 构建 `AuthRuntimes`（Forge `JwtSigner`/`JwtVerifier`，使用启动期密钥；加上有上限的 `PasswordHashRuntime` 和 dummy-hash 凭据）。
- `apply`/`remove` —— 从管理端配置 API 热更单个 key。
- `token_lifetimes` —— 每次签发传给 signer 的 access/refresh 有效期。变更的 key 到达时即解析；无效值保留上一个有效值并记录警告。
- 用 Forge `DerivedConfig` 派生的值（审计日志 allowlist 和 CORS 策略）—— 每次变更后首次使用时由快照构建。

TTL key（`auth_access_token_ttl_secs`、`auth_refresh_token_ttl_secs` 等）热更。JWT secret 不热更。

## System-Config 注册表

`src/config/definitions.rs` 声明每个可热更 key 的默认值、值类型、归一化函数和可见性。`ensure_defaults` 在启动时播种缺失 key。管理端配置 API 通过该注册表读写；归一化在入库前拒绝非法值。

## Config Sync

多实例部署启用 `config_sync`（`redis` backend）。管理端变更通过 `aster_forge_config::ConfigSyncRuntime` 发布 reload 通知；其他实例从数据库重新加载自己的 `RuntimeConfig` 快照，并大约每 3 分钟与数据库比较一次（`ConfigCheck`），以发现丢失的通知。消息命名空间为 `com.astercosm.yggdrasil`（`src/components.rs`）；Forge 由它推导 reload 主题 `com.astercosm.yggdrasil.config_reload`，Redis 通道再加上 endpoint 的数据库编号（`com:astercosm:yggdrasil:config_reload:db<N>`）。没有主题配置项。
