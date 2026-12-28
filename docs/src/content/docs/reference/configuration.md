---
title: "配置和密钥"
description: "AsterYggdrasil 的配置分成静态配置和运行时配置。"
---

AsterYggdrasil 的配置分成静态配置和运行时配置。

- 静态配置在 `data/config.toml`，决定服务怎么启动：部署形态、监听地址、数据库、缓存、对象存储、日志、限流等。修改后需要重启进程。
- 运行时配置在 `system_config` 表，是服务启动后通过管理端调整的全站规则：Yggdrasil 策略、公开 URL、上传开关、token 策略和签名 key。保存即生效（热更），不需要重启。

## 两类配置去哪改

| 你想做什么 | 去哪里改 |
| --- | --- |
| 改监听地址、数据库、缓存、对象存储、日志、限流、部署形态 | 本页[静态配置](#静态配置) |
| 接 Prometheus 抓取或 OTLP 上报 | [可观测性](/reference/config/observability/) |
| 配公开站点地址、Yggdrasil URL、skinDomains、签名密钥 | 本页[运行时配置](#yggdrasil-运行时配置)及以下各节 |
| 配注册、登录、验证码、邮箱策略 | 本页[运行时配置](#yggdrasil-运行时配置) |
| 配 SMTP 和邮件模板 | 本页[运行时配置](#yggdrasil-运行时配置)（也可在管理后台"邮件"页操作） |
| 配 S3/MinIO 桶和公开读 CORS | [对象存储](/admin/object-storage/) |
| 自定义前端或落地页 | 本页 `[frontend]` 与[自定义前端](/admin/custom-frontend/) |
| 多实例部署共享状态 | 本页 `[deployment]` 与 [Docker 部署](/deploy/docker/) |

判断规则：服务启动前就必须知道的东西写 `config.toml`；服务已经能打开后才调整的规则走管理后台或 Admin Config API。

## 配置文件

首次启动时，如果当前工作目录里没有 `data/config.toml`，会自动生成一份默认配置，并把两个自动生成的密钥写回文件：`auth.jwt_secret` 和 `secrets.master_key`。

配置优先级：

```text
ASTER__ 环境变量  >  config.toml  >  内置默认值
```

- 环境变量命名规则是 `ASTER__<段>__<键>`，嵌套段继续用双下划线连接，例如 `ASTER__OBSERVABILITY__PROMETHEUS__ENABLED`。值会按 TOML 标量解析（`true`/数字），其余按字符串读取。
- 没有其他配置渠道：`.env` 文件加载已移除，不要使用。`ASTER_CLI_*`（如 `ASTER_CLI_CONFIG_FILE`、`ASTER_CLI_DATA_DIR`、`ASTER_CLI_MASTER_KEY`）是运维 CLI 自己的输入参数，不属于服务配置。
- `--config-file` 直接指定配置文件，`--data-dir` 指定实例数据目录（取其中的 `config.toml`），两者互斥。

相对路径（`server.temp_dir`、`object_storage.local_root`、`frontend.app_dir`、`frontend.landing_dir`、SQLite URL 的文件部分）按配置文件所在目录解析；解析结果不能逃出实例根目录，否则拒绝启动。`data/config.toml` 的实例根是 `data/` 的上级目录。

## 静态配置

每一段都有默认值，`config.toml` 只写要覆盖的项即可，空文件也能启动。未知段或未知键会拒绝启动，拼写错误不会被静默忽略。

旧版本写出的配置键在启动时自动迁移并重写文件（原文件备份为 `config.toml.bak-*`），例如旧版 `[logging]` 顶层键和已移除的 `[config_sync].topic`；但通过环境变量（`ASTER__*`）设置的废弃键会拒绝启动，需要取消设置。迁移清单见 `src/config/loader/migrations.rs`。

最小示例：

```toml
[server]
host = "127.0.0.1"
port = 3000

[database]
url = "sqlite://asteryggdrasil.db?mode=rwc"

[cache]
backend = "memory"
```

### [deployment]

```toml
[deployment]
profile = "single"
```

| 选项 | 默认值 | 作用 |
| --- | --- | --- |
| `profile` | `"single"` | `single`：单进程，允许实例本地依赖（SQLite、内存缓存、本地文件）。`cluster`：多实例共享状态 |

`cluster` 要求四个共享依赖同时就位，缺任何一个拒绝启动并逐条列出：PostgreSQL/MySQL 数据库、`cache.backend = "redis"`（含 `endpoint`）、`config_sync.backend = "redis"`（含 `endpoint`）、`object_storage.backend = "s3"` 或 `"minio"`。

### [server]

```toml
[server]
host = "127.0.0.1"
port = 3000
workers = 0
temp_dir = ".tmp"
```

| 选项 | 默认值 | 作用 |
| --- | --- | --- |
| `host` | `"127.0.0.1"` | 监听地址。默认只听本机回环，新装实例不会暴露到所有网卡 |
| `port` | `3000` | 监听端口 |
| `workers` | `0` | HTTP 工作进程数；`0` 表示按 CPU 数量 |
| `temp_dir` | `".tmp"` | 上传等临时文件的暂存目录；相对值按实例根解析，默认落到 `<data>/.tmp` |

### [worker]

```toml
[worker]
drain_timeout_secs = 20
cancellation_timeout_secs = 5
```

| 选项 | 默认值 | 作用 |
| --- | --- | --- |
| `drain_timeout_secs` | `20` | 优雅关闭时，在途 HTTP 请求继续完成的预算 |
| `cancellation_timeout_secs` | `5` | 随后给后台任务的收尾预算；超时的任务被中止 |

两者之和不得超过 24 小时（86400 秒），否则拒绝启动。

### [database]

```toml
[database]
url = "sqlite://asteryggdrasil.db?mode=rwc"
pool_size = 10
retry_count = 3
```

| 选项 | 默认值 | 作用 |
| --- | --- | --- |
| `url` | 省略 = 实例自己的 SQLite 文件 | 数据库连接 URL：`sqlite://`、`postgres://`（或 `postgresql://`）、`mysql://`；不支持的 scheme 或未编译的后端拒绝启动 |
| `pool_size` | `10` | 连接池大小（非 SQLite 连接与 SQLite reader 池） |
| `retry_count` | `3` | 启动时建立连接的重试次数 |

凭据也可以用结构化形式，让原始凭据不进 debug 输出：

```toml
[database]
url = { base_url = "postgres://db:5432/asteryggdrasil", username = "RAW_USERNAME", password = "RAW_PASSWORD" }
```

### [auth]

```toml
[auth]
password_hash_max_concurrency = 2
```

| 选项 | 默认值 | 作用 |
| --- | --- | --- |
| `jwt_secret` | 首次启动自动生成（32 字节十六进制）并写回 `config.toml` | 签发与校验 JWT 的 HMAC 密钥。同一数据库的所有实例必须使用同一个值；轮换它会使所有已发出的 token 失效 |
| `password_hash_max_concurrency` | `2` | 每个进程同时执行的 Argon2 哈希/验证任务数上限 |

`password_hash_max_concurrency` 的每个任务约占用 64 MiB 工作内存，默认峰值约 128 MiB；小内存实例可以设为 `1`。设为 `0` 在读取配置时即被拒绝。提高前请结合实例内存和登录并发评估；该值修改后需要重启。

### [secrets]

```toml
[secrets]
master_key = "…64 hex characters…"
```

`master_key` 用来加密存放在数据库里的密钥（SMTP 密码、Yggdrasil 签名密钥、外部登录提供方的 client secret）。详见下文[主密钥](#主密钥)。

### [cache]

```toml
[cache]
backend = "memory"
endpoint = ""
default_ttl = 3600
```

| 选项 | 默认值 | 作用 |
| --- | --- | --- |
| `backend` | `"memory"` | `memory` 或 `redis`（大小写不敏感） |
| `endpoint` | 空 | Redis 连接 URL；`backend = "redis"` 时必填，URL 中的 database 编号用于隔离 |
| `default_ttl` | `3600` | 未显式指定 TTL 的缓存条目的默认存活秒数 |

限流的 GCRA 桶也放这里：Redis 后端时所有实例共享同一个限流配额，memory 后端时每个实例独立计数。

### [config_sync]

```toml
[config_sync]
backend = "disabled"
endpoint = ""
```

| 选项 | 默认值 | 作用 |
| --- | --- | --- |
| `backend` | `"disabled"` | `disabled`：单实例，不同步。`redis`：通过 Redis pub/sub 同步运行时配置 reload 信号（多实例部署必开，`cluster` profile 强制） |
| `endpoint` | 空 | Redis URL；`backend = "redis"` 时必填 |

`topic` 键已移除：reload 通道由产品命名空间和 `endpoint` 的 Redis database 编号派生。`config.toml` 里遗留的 `topic` 行会在启动时自动删除（原文件备份后重写）；环境变量 `ASTER__CONFIG_SYNC__TOPIC` 则会拒绝启动，请取消设置。

通知只携带"哪些 key 变了"的 reload hint，不携带配置值；其他进程收到后从数据库重新加载 runtime config。进程级 runtime ID 由 Forge 自动生成，用于忽略本进程发出的 reload 回声，不需要在业务配置里指定。

### [object_storage]

```toml
[object_storage]
backend = "local"
local_root = "storage"
```

| 选项 | 默认值 | 作用 |
| --- | --- | --- |
| `backend` | `"local"` | `local`（本地文件系统）、`s3` 或 `minio`（对象存储；`cluster` profile 强制对象后端） |
| `local_root` | `"storage"` | `local` 后端的文件根目录；相对值按实例根解析，默认落到 `<data>/storage` |

材质和用户上传头像都走这个对象存储配置。`[object_storage.s3]` 的连接字段（endpoint、region、bucket、base_path、access_key_id、secret_access_key、force_path_style）见[对象存储](/admin/object-storage/)。

### [logging]

```toml
[logging]
level = "info"
targets = { aster_forge_db = "warn" }

[[logging.outputs]]
kind = "console"
format = "text"
```

| 选项 | 默认值 | 作用 |
| --- | --- | --- |
| `level` | `"info"` | 未在 `targets` 中列出的目标的日志级别：`trace` / `debug` / `info` / `warn` / `error` |
| `targets` | 空 | 按模块路径设置级别（如 `aster_forge_db`、`sqlx::query`）；目标匹配自身及其下所有模块，最长匹配优先 |
| `outputs` | 一个 text 控制台输出 | 事件去向，见下 |

`outputs` 每项用 `[[logging.outputs]]` 数组表声明，`kind` 可选 `console` 或 `file`（同一 `kind` 最多一个）：

```toml
[[logging.outputs]]
kind = "file"
path = "logs/aster.log"
format = "json"
rotation = "daily"
retention = 7
```

| file 输出选项 | 默认值 | 作用 |
| --- | --- | --- |
| `path` | 必填 | 日志文件路径；目录不存在时自动创建。轮转时日期插在文件名主体和扩展名之间（`logs/aster.2026-12-06.log`） |
| `format` | `"text"` | `text` 或 `json` |
| `rotation` | `"daily"` | `never` / `hourly` / `daily` |
| `retention` | `5` | 轮转时保留的历史文件数；仅 `rotation` 非 `never` 时允许设置 |

校验规则：`outputs` 不能为空；每个 `kind` 只能出现一次；`path` 必须以合法文件名结尾；`retention` 只能配在轮转输出上；`targets` 的键必须是模块路径。旧版顶层键（`format`、`file`、`enable_rotation`、`max_backups`）会在启动时自动改写成 `outputs` 形式（原文件备份后重写）；环境变量形式的旧键会拒绝启动。

### [observability]

Prometheus 抓取与 OTLP 上报的配置，包括 feature 门控和 Basic 认证，见[可观测性](/reference/config/observability/)。

### [network_trust]

```toml
[network_trust]
trusted_proxies = []
```

| 选项 | 默认值 | 作用 |
| --- | --- | --- |
| `trusted_proxies` | `[]` | 信任的上游代理 IP 范围，每项是 CIDR（`10.0.0.0/8`、`2001:db8::/32`）或单个 IP（`192.0.2.1`、`::1`）。只有来自这些地址的 `X-Forwarded-For`/`X-Forwarded-Proto`/`X-Forwarded-Host` 会被采信，用于还原真实客户端 IP（限流、审计等按客户端 IP 的模块） |

服务直接面向公网时保持为空。在反向代理或 CDN 之后部署时，把每一跳代理的地址（本服务看到的对端地址，加上 CDN 公布的网段）都列进来，否则所有玩家会共享代理的 IP。空条目或格式错误的条目会在加载时拒绝整个配置。详见 [Docker 部署](/deploy/docker/)。

### [rate_limit]

```toml
[rate_limit]
enabled = true

[rate_limit.auth]
seconds_per_request = 2
burst_size = 5
```

| 选项 | 默认值 | 作用 |
| --- | --- | --- |
| `enabled` | `true` | 限流总开关，默认开启以保护认证端点 |
| `redis_eviction` | `"require_no_eviction"` | Redis 可能驱逐 key 时的策略，见下 |
| `[rate_limit.auth]` | 2 秒/请求，burst 5 | 站点凭据与认证流程端点（登录、注册、密码/邮箱流程、passkey 登录、外部认证流程），按客户端 IP；同时也是每个用户名的尝试桶——站点与启动器的每次密码尝试都从它扣 |
| `[rate_limit.yggdrasil_auth]` | 1 秒/请求，burst 20 | 启动器的密码端点（Yggdrasil `authenticate` 和 `signout`），按客户端 IP。比 `auth` 宽松：同一地址后的玩家会在启动器里一起加账号。Yggdrasil `refresh`/`validate`/`invalidate` 豁免 |
| `[rate_limit.public]` | 1 秒/请求，burst 30 | 匿名公开读取：材质库浏览、前端 bootstrap 配置、session check、验证码与外部认证 provider 发现。启动器与游戏服协议流量、材质预览豁免 |
| `[rate_limit.api]` | 1 秒/请求，burst 120 | 已登录站点 API（账号、档案、衣柜、档案与会话管理）与管理 API；Yggdrasil 材质上传/删除 API 单独一桶 |

每个 tier 只写一个字段时，另一个字段取该 tier 自己的默认值（例如 `[rate_limit.auth]` 只写 `seconds_per_request = 1` 时 burst 仍是 5）。阈值语义是 GCRA：桶满前允许 `burst_size` 个请求，之后每 `seconds_per_request` 秒放行一个。`seconds_per_request` 与 `burst_size` 都必须为正。

`redis_eviction` 控制共享限流器对 Redis 驱逐策略的要求：

- `require_no_eviction`（默认）：启动时检查 Redis 的 `maxmemory`/`maxmemory-policy`，发现可能驱逐限流桶（或读不到字段）就拒绝启动。
- `accept_eviction_risk`：无论驱逐设置如何都启动；Redis 在内存压力下可能丢桶，被驱逐的桶最多额外放行 `burst_size` 个请求，启动时记录一条警告。

缓存是 memory 后端时此项不生效（每实例独立计数）。

### [frontend]

站点按第一段路径拆分：`/app/**` 是玩家/管理应用，其余非 API 路径属于落地页。两侧都可以不重新编译地替换。

```toml
[frontend]
app_dir = ""
landing_mode = "builtin"
landing_dir = ""
landing_redirect_url = ""
landing_csp = ""
```

| 选项 | 默认值 | 作用 |
| --- | --- | --- |
| `app_dir` | 空（用编译进二进制的应用） | 替换 `/app/**` 下的内嵌应用；构建必须以 `/app/` 为公开 base path。相对值按配置文件目录解析 |
| `landing_mode` | `"builtin"` | `builtin`：`/` 由应用壳渲染内置首页。`dir`：从 `landing_dir` 提供部署方静态站点。`disabled`：无落地页，`/` 等路径跳到应用。`redirect`：落地页在外部站点 |
| `landing_dir` | 空 | `landing_mode = "dir"` 时必填；静态站点目录 |
| `landing_redirect_url` | 空 | `landing_mode = "redirect"` 时必填；必须是带 host 的绝对 `http(s)` URL |
| `landing_csp` | 空（用内置策略） | 落地目录或 redirect 桥接页的 `Content-Security-Policy` 响应头。仅 `dir`/`redirect` 模式允许设置，其他模式拒绝；不能包含控制字符（头是单行的） |

:::caution[旧目录兼容]
`frontend.app_dir` 未设置时，旧的工作目录 `./frontend-override` 还会被读取一次（带弃用警告）。该兼容自 v0.1.0-beta.4 起移除，请改用 `frontend.app_dir`。
:::

更多自定义方式见[自定义前端](/admin/custom-frontend/)。

## Yggdrasil 运行时配置

运行时配置按组管理，通过 Admin Config API 修改，保存即生效：

```text
GET    /api/v1/admin/config
GET    /api/v1/admin/config/schema
PUT    /api/v1/admin/config/{key}
DELETE /api/v1/admin/config/{key}
POST   /api/v1/admin/config/yggdrasil/action
```

配置写入会经过类型化 normalizer/validator。不要绕过服务层直接写 `system_config`。

### 站点公开地址（site 组）

| 键 | 默认值 | 作用 |
| --- | --- | --- |
| `public_site_url` | 空 | 站点公开 origins（JSON 字符串数组，http(s)、无 path、无通配符、按序）。外部可见的应用 URL 都由它构建，详见下文[public base URL](#public-base-url) |
| `gravatar_base_url` | `https://www.gravatar.com/avatar` | Gravatar 头像 URL 基址，可换成镜像（如 `https://cravatar.cn/avatar`）。保存时去掉首尾空白和尾部斜杠；非空值必须是带 host 的 `http`/`https` base URL，不能含 query/fragment；空值回退默认 |

### 品牌（branding 组）

| 键 | 默认值 | 作用 |
| --- | --- | --- |
| `branding_title` | `AsterYggdrasil` | 前端展示的站点标题（≤120 字节，无控制字符；空值回退默认） |
| `branding_description` | 内置描述 | 站点描述（≤300 字节；空值回退默认） |
| `branding_favicon_url` | `/favicon.svg` | favicon URL（根相对路径或绝对 http(s) URL，≤2048 字节） |
| `branding_wordmark_dark_url` | 空 | 深色主题 wordmark URL（可选） |
| `branding_wordmark_light_url` | 空 | 浅色主题 wordmark URL（可选） |

### Yggdrasil 协议（yggdrasil 组）

常用 key：

```text
yggdrasil_server_name
yggdrasil_allow_profile_name_login
yggdrasil_allow_skin_upload
yggdrasil_allow_cape_upload
yggdrasil_enable_profile_key
yggdrasil_enable_mojang_anti_features
yggdrasil_token_ttl_days
yggdrasil_max_active_tokens
yggdrasil_max_texture_upload_bytes
yggdrasil_max_texture_pixels
yggdrasil_skin_domains
yggdrasil_public_base_url
yggdrasil_texture_public_base_url
yggdrasil_signature_public_key
yggdrasil_signature_private_key
```

| 键 | 默认值 | 作用 |
| --- | --- | --- |
| `yggdrasil_server_name` | `AsterYggdrasil` | authlib-injector metadata 中的服务器名 |
| `yggdrasil_allow_profile_name_login` | `true` | 允许用 Minecraft 档案名登录启动器 |
| `yggdrasil_allow_skin_upload` | `true` | 允许档案上传皮肤 |
| `yggdrasil_allow_cape_upload` | `true` | 允许档案上传披风 |
| `yggdrasil_enable_profile_key` | `true` | 暴露 authlib-injector profile key 支持并提供玩家证书端点 |
| `yggdrasil_enable_mojang_anti_features` | `true` | 暴露 authlib-injector Minecraft services 反特性策略端点 |
| `yggdrasil_token_ttl_days` | `15` | 启动器 access token 有效期（天，1–365） |
| `yggdrasil_max_active_tokens` | `10` | 每用户保留的活跃启动器 token 上限，超出撤销最旧 |
| `yggdrasil_max_texture_upload_bytes` | `4194304`（4 MiB） | 上传材质文件大小上限（字节），流式接收 multipart 时强制 |
| `yggdrasil_max_texture_pixels` | `16777216`（4096×4096） | 上传材质像素上限（宽×高），PNG 解码前从尺寸检查 |
| `yggdrasil_skin_domains` | `[".minecraft.net", ".mojang.com"]` | 额外材质域名白名单，见下文[skinDomains](#skindomains) |
| `yggdrasil_public_base_url` | 空 | Yggdrasil API 根覆盖项，见下文[public base URL](#public-base-url) |
| `yggdrasil_texture_public_base_url` | 空 | 对象存储/CDN 直链覆盖项，见下文[public base URL](#public-base-url) |
| `yggdrasil_signature_public_key` | 空 | metadata 发布的 RSA 公钥（PEM）；启动与轮换 action 保持其与私钥匹配 |
| `yggdrasil_signature_private_key` | 空（密封存储） | 签名材质用的 RSA 私钥（PEM），只走轮换 action，见下文[签名密钥](#签名密钥) |

签名密钥对（`yggdrasil_signature_private_key`、`yggdrasil_signature_public_key`）不能通过普通配置更新接口直接写入。管理员应使用 Yggdrasil 配置 action 轮换签名 key；轮换会同时更新 public/private key 的 runtime snapshot，并通过 Forge config sync 发布 reload hint。

### 公共认证与会话（auth 组）

| 键 | 默认值 | 作用 |
| --- | --- | --- |
| `auth_access_token_ttl_secs` | `900` | 站点 access token 有效期（秒）；改动作用于之后签发的 token |
| `auth_refresh_token_ttl_secs` | `604800`（7 天） | 站点 refresh token 有效期（秒） |
| `auth_allow_user_registration` | `true` | 初始 setup 之后是否开放自助注册 |
| `auth_register_activation_enabled` | `false` | 新注册用户须先邮件激活才能登录（需要已配置邮件） |
| `auth_register_activation_ttl_secs` | `86400`（1 天） | 注册等待激活的时长（600–2592000 秒） |
| `auth_user_invitation_ttl_secs` | `604800` | 用户邀请 token 有效期（秒） |
| `auth_contact_change_ttl_secs` | `86400` | 邮箱变更确认 token 有效期（秒） |
| `auth_password_reset_ttl_secs` | `3600` | 密码重置 token 有效期（秒） |
| `auth_contact_verification_resend_cooldown_secs` | `60` | 联系方式验证邮件重发最小间隔（秒） |
| `auth_password_reset_request_cooldown_secs` | `60` | 密码重置请求最小间隔（秒） |
| `auth_email_code_login_enabled` | `false` | 启用邮箱验证码登录（需要已配置邮件） |
| `auth_passkey_login_enabled` | `true` | 启用 passkey（WebAuthn）登录 |
| `auth_external_first_password_required` | `true` | 外部登录 provider 创建的账号在首次登录时必须设置本地密码 |
| `auth_email_code_login_allow_totp_fallback` | `false` | TOTP 挑战时允许邮箱验证码回退 |
| `auth_email_code_login_ttl_secs` | `600` | 登录邮箱验证码有效期（秒） |
| `auth_email_code_login_resend_cooldown_secs` | `60` | 登录验证码重发最小间隔（秒） |
| `auth_local_email_allowlist` | 空 | 允许注册/登录本地账号的邮箱与精确 ASCII 域名列表；空 = 不限制 |
| `auth_local_email_blocklist` | 空 | 封禁的邮箱与精确 ASCII 域名列表；blocklist 优先于 allowlist |

### 图形验证码（auth_captcha_* 键）

```text
auth_captcha_enabled
auth_captcha_login_required
auth_captcha_register_required
auth_captcha_invitation_accept_required
auth_captcha_register_activation_resend_required
auth_captcha_preset
auth_captcha_ttl_secs
auth_captcha_length
auth_captcha_max_attempts
```

| 键 | 默认值 | 作用 |
| --- | --- | --- |
| `auth_captcha_enabled` | `false` | 验证码总开关 |
| `auth_captcha_login_required` | `true` | 本地密码登录要求验证码 |
| `auth_captcha_register_required` | `true` | 自助注册要求验证码 |
| `auth_captcha_invitation_accept_required` | `true` | 接受邀请创建账号要求验证码 |
| `auth_captcha_register_activation_resend_required` | `true` | 重发注册激活邮件要求验证码 |
| `auth_captcha_preset` | `balanced` | 渲染强度：`readable` / `balanced` / `hardened` |
| `auth_captcha_ttl_secs` | `120` | 验证码挑战有效期（1–3600 秒） |
| `auth_captcha_length` | `5` | 验证码字符数（4–8） |
| `auth_captcha_max_attempts` | `3` | 每个挑战允许的作答次数（1–10） |

启用后，各流程要求验证码的前提都是总开关打开。验证码挑战由服务端生成，前端通过公开 captcha policy 判断当前流程是否需要显示验证码。管理端可以通过 config action 预览当前验证码渲染效果：

```text
POST /api/v1/admin/config/auth_captcha/action
```

### 跨域（cors 组）

| 键 | 默认值 | 作用 |
| --- | --- | --- |
| `cors_enabled` | `false` | 启用运行时 CORS 处理 |
| `cors_allowed_origins` | 空 | 允许的 origin，逗号分隔 http(s) origin；`*` 单独一个表示全部来源；存储时小写、排序、去重 |
| `cors_allow_credentials` | `false` | 响应是否带 `Access-Control-Allow-Credentials` |
| `cors_max_age_secs` | `3600` | preflight 缓存时长（秒） |

`*` 与 `cors_allow_credentials = true` 的组合在写入时即被拒绝。`public_site_url` 配置的站点自身 origins 始终被视为本站页面。

### 审计（audit 组）

| 键 | 默认值 | 作用 |
| --- | --- | --- |
| `audit_log_enabled` | `true` | 审计记录总开关 |
| `audit_log_retention_days` | `180` | 审计记录保留天数；`0` 表示永久保留 |
| `audit_log_recorded_actions` | 全部动作 | 要记录的审计动作白名单（JSON 字符串数组）。显式列表按原样执行：后续版本新增的动作在管理员加入之前不会被记录 |

### 邮件（mail 组）

SMTP 设置：

| 键 | 默认值 | 作用 |
| --- | --- | --- |
| `mail_smtp_host` | 空 | SMTP 服务器主机名 |
| `mail_smtp_port` | `587` | SMTP 端口 |
| `mail_smtp_username` | 空 | SMTP 认证用户名 |
| `mail_smtp_password` | 空（密封存储，只写） | SMTP 认证密码，用 `secrets.master_key` 加密存储 |
| `mail_from_address` | 空 | 发件地址 |
| `mail_from_name` | `AsterYggdrasil` | 发件显示名 |
| `mail_security` | `true` | 是否加密传输：465 端口使用隐式 TLS，其他端口启用时用 STARTTLS |

`mail_smtp_host` 与 `mail_from_address` 都配置后才视为已配置邮件发送（公开配置里的 `mail_configured` 标志；`mail_links_available` 还需要 `public_site_url`）；未配置时，外部登录提供方的「通过邮件确认后创建账号」按「首次登录时创建账号」生效，需要邮件确认地址的登录以 `mail.not_configured` 失败。

邮件模板：十类邮件（注册激活、邮箱变更确认/通知、密码重置/通知、外部认证邮箱验证、登录邮箱验证码、用户邀请、地址占用通知、登录方式新增通知）各有一对 `mail_template_<code>_subject` / `mail_template_<code>_html` 键，默认值是随二进制打包的模板。管理后台的邮件页可以编辑模板并发送测试邮件。

### 公共材质库（texture_library 组）

```text
texture_library_enabled
texture_library_review_required
```

`texture_library_enabled` 控制公共材质库总开关。关闭后，公共材质库入口、列表、详情、复制和举报流程都应被前端隐藏或禁用；后端公共材质库接口也会拒绝相关业务请求。

`texture_library_review_required` 控制发布是否需要审核：

- `true`: 用户提交公开材质后进入 `pending_review`，需要管理员审核通过才会出现在公共库。
- `false`: 用户提交公开材质后直接进入 `published`。

这两个配置会通过 public frontend config 返回给前端，用于控制公共入口、Footer 链接和用户侧材质库操作。不要只在前端写死开关，后端配置仍然是最终判断依据。

### 材质预览渲染（texture_preview 组）

服务端渲染材质预览的参数。常用键：

| 键 | 默认值 | 作用 |
| --- | --- | --- |
| `texture_preview_engine` | `skin-3d` | 渲染引擎：`skin-3d`（等距 3D 前后视图）或 `skin-2d`（平面脸型排布） |
| `texture_preview_profile` | `default` | 3D 质量档：`fast` / `default` / `quality`（超采样 1/2/3） |
| `texture_preview_width` | `430` | 预览图宽度（像素） |
| `texture_preview_height` | `430` | 预览图高度（像素） |
| `texture_preview_background` | `transparent` | 背景：`transparent`/`none`、`white`、`black`、`#RRGGBB`、`#RRGGBBAA` |
| `texture_preview_show_outer_layer` | `true` | 是否渲染皮肤第二层（帽层） |
| `texture_preview_3d_scale` | `11.5` | 3D 模型缩放 |
| `texture_preview_3d_pitch` | `30` | 3D 相机俯仰角（度） |
| `texture_preview_3d_front_yaw` | `-45` | 3D 正面偏航角（度） |
| `texture_preview_3d_back_yaw` | `135` | 3D 背面偏航角（度） |
| `texture_preview_3d_spacing` | `35` | 3D 前后视图间距 |
| `texture_preview_3d_x_offset` / `texture_preview_3d_y_offset` | `0` / `-24` | 3D 视图组偏移（像素） |
| `texture_preview_3d_center_y` | `0.56` | 3D 垂直居中锚点比例 |
| `texture_preview_3d_supersampling` | `2` | 3D 超采样倍数（1–4）；存了非默认值时覆盖质量档的值 |
| `texture_preview_2d_padding` | `24` | 2D 布局内边距（像素） |
| `texture_preview_2d_spacing` | `35` | 2D 前后脸间距（像素） |

### 后台任务与维护（operations 组）

| 键 | 默认值 | 作用 |
| --- | --- | --- |
| `mail_outbox_dispatch_interval_secs` | `5` | 邮件 outbox 派发轮询间隔（秒） |
| `mail_outbox_retention_days` | `30` | 已送达/失败/被取代的 outbox 记录保留天数；`0` 永久 |
| `background_task_dispatch_interval_secs` | `5` | 后台任务派发循环间隔（秒） |
| `background_task_dispatch_idle_max_interval_secs` | `60` | 空闲时派发循环的最大退避间隔（秒） |
| `background_task_max_concurrency` | `4` | 每个 lane 同时运行的任务数（1–64），单进程与整个集群同一上限 |
| `task_retention_days` | `1` | 已完成后台任务的保留天数；`0` 永久 |
| `task_list_max_limit` | `100` | 后台任务列表 API 接受的最大分页大小 |
| `maintenance_cleanup_interval_secs` | `3600` | 维护清扫间隔（60–86400 秒）；也是所有 Forge upkeep 任务的间隔 |

## public base URL

普通部署优先配置 `public_site_url`：

```json
["https://skin.example.com"]
```

未单独配置 `yggdrasil_public_base_url` 时，服务端会从第一个有效 `public_site_url` 派生 Yggdrasil API 和 texture URL：

```text
https://skin.example.com/api/yggdrasil/textures/{hash}
```

`yggdrasil_public_base_url` 是高级覆盖项，也是 JSON 字符串数组，例如：

```json
["https://skin.example.com/api/yggdrasil"]
```

配置后服务端优先使用第一个有效 http/https URL 生成 texture URL。base URL 可以带 path，最终会拼成：

```text
https://skin.example.com/api/yggdrasil/textures/{hash}
```

如果 `yggdrasil_public_base_url` 和 `public_site_url` 都没有可用值，Yggdrasil profile textures 响应会返回配置错误；协议响应不会输出相对 texture URL。

`yggdrasil_texture_public_base_url` 是对象存储/CDN 直链覆盖项，适用于 S3 bucket 或 CDN 公开读、服务端私有写的部署。它是普通字符串，不是数组：

```text
https://cdn.example.com/env/production/textures
```

配置后，已上传材质会用 `{yggdrasil_texture_public_base_url}/{storage_key}`，例如 `https://cdn.example.com/env/production/textures/ab/abcdef...png`。默认皮肤不在对象存储里，仍通过 Yggdrasil API URL 返回。

如果这个 URL 指向 S3 bucket 或 CDN，前端材质预览会从该域名直接加载图片。bucket/CDN 必须允许 `public_site_url` 中对外服务的站点来源执行匿名 `GET`/`HEAD` CORS 读取。这里不需要开放浏览器上传 CORS，因为上传始终由服务端 streaming 到对象存储。

> **直链的取舍。** 配置直链后，已上传材质直接从桶/CDN 提供，绕过服务器：撤回、可见性和审核决定只作用于服务器路由的 URL（`/api/yggdrasil/textures/{hash}`），对桶上的内容不再生效——内容在对象寻址下不可变，被"撤回"的材质只要对象还在就仍然可达。配置生效时启动会输出 `tracing` 警告说明这一点。需要源站级撤回能力的部署不应配置此项。

## skinDomains

`yggdrasil_skin_domains` 也是 JSON 字符串数组，表示额外材质域名白名单。authlib-injector 会校验材质 URL 的 host 是否在 metadata `skinDomains` 中。

规则可以是：

- 精确域名，例如 `skin.example.com`。
- 点前缀域名，例如 `.example.com`。

metadata 响应会自动包含 Mojang 官方域名 `.minecraft.net`、`.mojang.com`，以及当前有效 texture URL 的 host。用户只需要在允许额外 CDN 或外部材质域名时配置 `yggdrasil_skin_domains`。

## 签名密钥

authlib-injector 要求服务端对部分 profile properties 签名：

- `hasJoined` 响应。
- `profile/{uuid}?unsigned=false` 响应。

AsterYggdrasil 使用 RSA 私钥生成签名，metadata 中公开公钥。

私钥不能通过普通 config set API 直接修改。轮换 key 使用 config action：

```text
POST /api/v1/admin/config/yggdrasil/action
```

action type：

```text
rotate_yggdrasil_signature_key
```

轮换后：

- 新生成的 textures property 会使用新私钥签名。
- metadata 返回与私钥一同保存的新公钥。
- 旧 token 不需要重发；签名是每次生成 profile property 时计算的，不是持久存储在 token 里。
- 如果启动器或服务端缓存了旧 metadata，可能短时间验签失败，应重新获取 metadata。

## 主密钥

`[secrets] master_key` 用来加密存放在数据库里的密钥：SMTP 密码、Yggdrasil 签名密钥和外部登录提供方的 client secret。首次启动时生成并写入 `config.toml`。

- 使用同一数据库的所有实例必须使用同一把密钥，请和备份一起保存。丢失后这些密钥随之失效：需在管理面板重新填写 SMTP 密码和 client secret，并轮换签名密钥。主密钥打不开已存的密钥时会拒绝启动，并指出 `secrets.master_key`。
- 长度 32 到 1024 个可打印 ASCII 字符，首尾不能有空白，至少 8 个不同字符；弱密钥或格式错误会拒绝启动，并指出 `secrets.master_key`。
- `database-migrate` 需要同一把密钥（`--master-key` 或 `ASTER_CLI_MASTER_KEY`），目标库上的服务也必须使用它。

## 敏感配置

`mail_smtp_password` 和 `yggdrasil_signature_private_key` 加密存储（sealed 配置）：

- 管理 API 从不返回它们的值，只报告是否已设置（`sealed`：`set` / `not_set`）。
- SMTP 密码只能写入：输入新值即替换，"清除"即删除。
- 签名密钥不允许前端直接改。
- 不应出现在普通 API 响应、audit details 或错误信息中。
- 需要变更时只能走 rotate action。

`yggdrasil_signature_public_key` 是 metadata 发布的公钥，启动和轮换 action 会让它始终与私钥匹配。
