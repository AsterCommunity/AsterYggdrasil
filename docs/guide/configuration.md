# 配置和密钥

AsterYggdrasil 的配置分成静态配置和运行时配置。

- 静态配置在 `data/config.toml`，用于数据库、监听地址、cache、object storage 等启动期配置。
- 运行时配置在 `aster_forge_system_config` 表，适合 Yggdrasil 策略、公开 URL、上传开关、token 策略和签名 key。

## 静态配置

静态配置示例：

```toml
[server]
host = "127.0.0.1"
port = 3000
temp_dir = ".tmp"

[database]
url = "sqlite://asteryggdrasil.db?mode=rwc"

[cache]
backend = "memory"

[config_sync]
backend = "disabled"
endpoint = ""

[object_storage]
backend = "local"
local_root = "storage"
```

相对路径按 `data/config.toml` 所在目录解析。默认 `local_root = "storage"` 会落到 `data/storage`。材质和用户上传头像都走这个对象存储配置。

### 自动生成的密钥

`[auth]` 中的 `jwt_secret`、`mfa_secret_key`、`signature_key_secret_key` 与 `verification_secret_key` 缺失时，首次启动会生成并写回 `config.toml`（原子写入、权限 `0600`、不覆盖已有值；由 `ASTER__AUTH__*` 环境变量提供时不写回）。`signature_key_secret_key` 加密存储 Yggdrasil 签名私钥（见下文「签名密钥」）；`verification_secret_key` 用于激活、密码重置和邮箱变更链接及其发送冷却，替换它只会让正在进行的冷却提前结束，已发出的链接仍然有效。两者都必须至少 32 个可打印 ASCII 字符，否则服务拒绝启动。

### Argon2 并发

`auth.password_hash_max_concurrency` 控制每个进程同时执行的 Argon2 哈希/验证任务数，默认 `2`（取自 Forge 的 `DEFAULT_PASSWORD_HASH_MAX_CONCURRENCY`）。每个任务约占用 64 MiB 工作内存，因此默认峰值约 128 MiB；小内存实例可以设为 `1`。提高前请结合实例内存和登录并发评估。可设 1 到 64，超出范围会拒绝启动。该值是静态配置，修改后需要重启。

`config_sync` 用于多进程部署时同步运行时配置 reload 信号。默认 `disabled`，单进程部署不需要配置。
当前可用 backend 是 `redis`，`endpoint` 填 Redis URL。reload 通道由产品命名空间和 `endpoint` 中的 Redis 数据库编号推导（`com:astercosm:yggdrasil:config_reload:db<N>`），共用一台 Redis 的两套部署用不同的数据库编号隔开。没有 `topic` 配置项：`config.toml` 中的 `topic` 会在启动时被移除，`ASTER__CONFIG_SYNC__TOPIC` 会导致拒绝启动。
通知只携带“哪些 key 变了”的 reload hint，不携带配置值；其他进程收到后会从数据库重新加载 runtime config。每个进程还会大约每 3 分钟把缓存的 runtime config 与数据库比较一次，因此通知丢失的变更也会在这段时间内生效。
进程级 runtime ID 由 Forge 自动生成，用于忽略本进程发出的 reload 回声，不需要在业务配置里指定。
启用 metrics feature 时，配置写入、删除、签名 key 轮换和远端 reload 处理都会记录低基数指标；指标只记录来源、操作、结果和 key 数量，不把具体 key 名称放进 label。

### 日志

`[logging]` 设置一个全局 `level`（`off`、`error`、`warn`、`info`、`debug`、`trace`，默认 `info`）、可选的按模块 `targets`，以及 `[[logging.outputs]]` 输出列表。每个输出是以下之一：

- `kind = "console"`，`format = "text"` 或 `"json"`。
- `kind = "file"`，带 `path`、`format`、`rotation`（`never`、`hourly`、`daily`，默认 `daily`）和 `retention`（保留的轮转文件数，默认 `5`，或 `"all"`）。启用轮转时日期插在文件名和扩展名之间：`logs/aster.log` 会写成 `logs/aster.2026-12-08.log`。

每种输出最多配置一个。未知 key 会被拒绝。仍在使用旧的 `format`、`file`、`enable_rotation`、`max_backups` 的配置会在启动时先备份 `config.toml`，再迁移为 `[[logging.outputs]]`（见[升级清单](/deployment/upgrade)）；为这些旧 key 设置的 `ASTER__LOGGING__*` 环境变量会导致拒绝启动。日志文件打不开、`RUST_LOG` 无效也会阻止启动。有效的 `RUST_LOG`（`target=level` 指令）会替换 `level` 和 `targets`。

```toml
[logging]
level = "info"
targets = { aster_forge_db = "debug" }

[[logging.outputs]]
kind = "console"
format = "text"

[[logging.outputs]]
kind = "file"
path = "logs/aster.log"
format = "json"
rotation = "daily"
retention = 7
```

## Yggdrasil 运行时配置

常用 key：

```text
yggdrasil_server_name
yggdrasil_allow_profile_name_login
yggdrasil_allow_skin_upload
yggdrasil_allow_cape_upload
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

`yggdrasil_signature_private_key` 不能通过普通配置更新接口直接写入。管理员应使用 Yggdrasil 配置 action 轮换签名 key；轮换会同时更新 public/private key 的 runtime snapshot，并通过 Forge config sync 发布 reload hint。

公共材质库也使用运行时配置：

```text
texture_library_enabled
texture_library_review_required
```

公开认证流程的图形验证码也使用运行时配置：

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

头像相关设置也走运行时配置：

```text
gravatar_base_url
```

`gravatar_base_url` 控制 Gravatar 头像 URL 的基础地址，默认是 `https://www.gravatar.com/avatar`。
可以改成镜像地址，例如 `https://cravatar.cn/avatar`。保存时会去掉首尾空白和尾部斜杠；
非空值必须是带 host 的 `http`/`https` base URL，不能包含 query 或 fragment。空值会回退默认地址。

管理端通过 Admin Config API 修改：

```text
GET    /api/v1/admin/config
GET    /api/v1/admin/config/schema
PUT    /api/v1/admin/config/{key}
DELETE /api/v1/admin/config/{key}
POST   /api/v1/admin/config/yggdrasil/action
```

配置写入会经过类型化 normalizer/validator。不要绕过服务层直接写 `aster_forge_system_config`。

## 公共材质库配置

`texture_library_enabled` 控制公共材质库总开关。关闭后，公共材质库入口、列表、详情、复制和举报流程都应被前端隐藏或禁用；后端公共材质库接口也会拒绝相关业务请求。

`texture_library_review_required` 控制发布是否需要审核：

- `true`: 用户提交公开材质后进入 `pending_review`，需要管理员审核通过才会出现在公共库。
- `false`: 用户提交公开材质后直接进入 `published`。

这两个配置会通过 public frontend config 返回给前端，用于控制公共入口、Footer 链接和用户侧材质库操作。不要只在前端写死开关，后端配置仍然是最终判断依据。

## 图形验证码配置

`auth_captcha_enabled` 是总开关。启用后，可以分别要求以下公开认证流程完成验证码：

- 本地密码登录。
- 自助注册。
- 接受邀请创建账号。
- 重发注册激活邮件。

验证码挑战由服务端生成，前端通过公开 captcha policy 判断当前流程是否需要显示验证码。验证码渲染强度由 `auth_captcha_preset` 控制，可选值是 `readable`、`balanced`、`hardened`。

管理端可以通过 config action 预览当前验证码渲染效果：

```text
POST /api/v1/admin/config/auth_captcha/action
```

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
- metadata 会派生并返回新公钥。
- 旧 token 不需要重发；签名是每次生成 profile property 时计算的，不是持久存储在 token 里。
- 如果启动器或服务端缓存了旧 metadata，可能短时间验签失败，应重新获取 metadata。

### 私钥的静态加密与主密钥

`yggdrasil_signature_private_key` 在数据库中只以密封（加密）形式保存，主密钥是静态配置 `[auth].signature_key_secret_key`（或环境变量 `ASTER__AUTH__SIGNATURE_KEY_SECRET_KEY`）：

- 首次启动时自动生成 64 位十六进制主密钥并写回 `config.toml`（文件权限 `0600`）；已存在的值永远不会被覆盖；由环境变量提供时不写回文件。
- 主密钥至少 32 个可打印 ASCII 字符、不含首尾空白、至少 8 个不同字符；缺失或不合格时服务拒绝启动，错误信息只说明设置名和修复方式，不包含密钥本身。
- 从旧版本升级时，数据库中的明文 PEM 私钥会在启动时原地加密，密钥对不变，已签发的签名继续有效。
- **数据库备份必须与主密钥一起保存。** 主密钥丢失或被替换后，存储的私钥无法解开，服务会拒绝启动且不会自动生成新密钥；只能恢复原主密钥，或由运维显式清空该行后重启以生成新的密钥对（metadata 的签名公钥随之改变，所有启动器和服务端都需要重新获取 metadata）。
- 多实例部署中每个实例必须使用相同的主密钥。`database-migrate` 复制的密封值在目标实例上用同一主密钥即可解开。
- 升级时先停止全部实例再升级启动：旧版本无法读取密封后的私钥。降级需要升级前的数据库备份。

## 敏感配置

`yggdrasil_signature_private_key` 是敏感配置：

- 不允许前端直接改。
- 不应出现在普通 API 响应、audit details 或错误信息中。
- 需要变更时只能走 rotate action。

`yggdrasil_signature_public_key` 主要作为没有私钥时的 fallback 语义。正常情况下应以 private key 派生出的 public key 为准。
