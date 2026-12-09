# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- **材质搜索** — 公开材质库、衣柜和管理端材质库列表支持 `q`:作为一个不区分大小写的子串,匹配展示名、标签名以及上传者的用户名和展示名(从不匹配邮箱)。结果按展示名、标签、上传者的相关度排序,同档按最新排序;游标新增 `rank`,翻页时以 `after_rank` 传回(带 `q` 翻页时必填,不带 `q` 时拒绝)。空白的 `q` 保持原有列表;`keyword` 作为过滤条件保留。迁移 `m20261201_000001_texture_search_indexes` 新增由数据库维护的索引(SQLite FTS5 trigram 表及触发器、PostgreSQL `pg_trgm` GIN 索引——会安装 `pg_trgm` 扩展、MySQL 关闭停用词创建的 ngram `FULLTEXT` 索引),可回滚。可见性与审核过滤留在查询层,公开材质库的搜索永远不会显示私有、未发布、被拒或已撤回的材质(拥有者仍能搜到自己的材质,管理端列表可搜到全部)。缺少搜索索引或触发器、或 SQLite 不支持 FTS5 trigram 时拒绝启动。中文在所有后端都可搜索;SQLite 与 PostgreSQL 区分重音,MySQL 取决于列排序规则。材质库页面的搜索框改用 `q`。(#115)

- **可配置的前端目录** — 新增静态配置段 `[frontend]`，取代写死的 `./frontend-override`：`app_dir` 替换内置 app，`landing_mode = "builtin" | "dir" | "disabled" | "redirect"` 配合 `landing_dir` / `landing_redirect_url` 控制首页，`landing_csp` 设置首页的 CSP。配置的目录整体替换对应一侧，不再逐文件回退到内置资源；文件查找限制在规范化后的根目录内（允许根目录本身是符号链接，拒绝越界符号链接和点文件）。详见新增的「自定义前端」文档。本版本仍兼容 `./frontend-override` 并输出弃用警告，下个版本移除；放在其中的构建需要按 `/app/` 公共路径重新构建。

- **离线数据库迁移** — `database-migrate` 在 SQLite、PostgreSQL 与 MySQL 8.0.13+ 之间复制全部实例表,提供只读预览/校验、显式写入确认、独占目标库写入、原子批次检查点与续传、序列重置,以及行数/唯一约束/外键检查。与 Drive 一样,apply 会在产品迁移之外按需创建 CLI 私有的检查点表。源库必须是当前产品 schema 且主键稳定;SQLite 端必须是持久文件,PostgreSQL 目标需要直连或会话级连接池。SQLite 只读检查可能生成 WAL 附属文件。有损转换、不支持的 schema 语义和未完成的收尾会阻止迁移或切换就绪。报告会区分"跳过的约束检查"与"零冲突",并把已被取代的迁移引导到新的空目标库,而不是不可能的续传。URL 支持从环境变量输入,并在报告、错误和检查点中脱敏。材质对象不会移动,存储 key 保持不变。(#69)

- **后端持有的权限标签翻译** — 权限标签翻译与描述符一起放在 model crate 中，任何已登录账号都可通过 `GET /api/v1/permissions/localizations?locale=` 获取。locale 依次按精确匹配、父标签（`zh-CN` → `zh`）、`en` 解析；响应返回 `requested_locale` / `resolved_locale`，并带强 ETag、`304 Not Modified` 与 `Cache-Control: private, no-cache`。翻译缺失或 key 不一致时启动直接失败，不会把原始 key 暴露给用户。面板按语言安装该翻译包，缺失时回退到前端静态 key，再回退到描述符的英文 `label`。描述符 `label` 现在也来自同一张表，部分英文标签随之变化（例如 `Overview` → `Admin overview`）。（#47）

- **构建身份** — `aster_yggdrasil version [--json]` 无需加载实例配置，即可查看包版本、Git revision、可判定的工作树状态、目标平台、构建 profile、已编译 feature 和构建时间。与 AsterDrive 一致，Cargo 监听 `src/`、`crates/`、已知 Git 文件及 Git 元数据，提交和显式 revision 覆盖会刷新身份；`target/` 产物及根目录新建的临时文件不触发构建。（#68）

### Breaking Changes

升级前请对照[升级清单](https://yggdrasil.astercosm.com/deployment/upgrade):其中列出本版本会拒绝启动的配置变化、启动时自动迁移的配置、需要手动修改的 `config.toml` 项和数据库迁移说明。

- **升级后所有用户需要重新登录一次** — 站点会话 token 改用账号的 public UUID 而不是数字 id 标识账号(AsterForge `0.1.0-beta.1`)。迁移 `m20261208_000006_end_integer_subject_sessions` 会删除所有已保存的 refresh session,每个网页会话都会失效一次,用户需要重新登录;Yggdrasil 启动器 token 不受影响。在下面的 Forge 表导入之前,迁移 `m20261207_000001_require_canonical_public_ids` 会检查每个 `users.public_uuid` 是否为规范的小写 UUID v4;否则升级会在导入旧表之前停止。SQLite 和 PostgreSQL 会回滚整个迁移,数据库保持不变;MySQL 的 DDL 会随执行提交,Forge 的新表和此前待执行的产品迁移会保留,因此启动旧版本前要先恢复备份。错误会列出最多 20 个需要修复的用户 id(不会自动重新生成)。

- **Forge 自有表;升级前停止所有实例** — 运行时配置、邮件 outbox、审计日志、定时任务和运行时租约迁到 AsterForge 自己的表(`aster_forge_system_config`、`aster_forge_mail_outbox`、`aster_forge_audit_logs`、`aster_forge_scheduled_tasks`、`aster_forge_runtime_leases`),这些表由 Forge 的迁移在产品迁移之前创建(记录在 `aster_forge_migrations`)。迁移 `m20261208_000001`–`000005` 复制数据并删除旧表,不可回滚;升级前请先备份数据库,回滚只能恢复备份。这是硬切换:新实例迁移前必须停止所有运行中的实例,否则旧实例会继续使用已删除的表。定时任务改用 `com.astercosm.yggdrasil` 命名空间。离线 `database-migrate` 会复制这些新表。启动以及 `database-migrate` 的预检现在会在改动任何内容之前拒绝:持有安装表(`users`、`user_profiles`、`auth_sessions`)却没有产品迁移历史的数据库,以及本版本不认识或中间有缺口的迁移历史;没有 upgrade floor,所有已发布版本都可直接升级。

- **`[logging]` 配置结构变化** — `level` 取 `off`、`error`、`warn`、`info`、`debug`、`trace` 之一;按模块的级别写在 `targets`;输出改为 `[[logging.outputs]]` 列表,支持 `kind = "console"`(`format`)和 `kind = "file"`(`path`、`format`、`rotation`、`retention`)。旧版本写进生成的 `data/config.toml` 的 `format`、`file`、`enable_rotation`、`max_backups` 会在启动时被迁移为一个 `[[logging.outputs]]` 条目,迁移前先把原文件保存为 `config.toml.bak-<UTC 时间戳>`;对照见升级清单。以下情况会拒绝启动:某个旧 key 无法迁移(同时设置了 `outputs`、`format` 不是 `text` 或 `json`(旧版本按 text 处理)、`max_backups = 0`),`ASTER__LOGGING__*` 环境变量设置了旧 key(环境变量永远不会被改写),或需要迁移的文件是只读的。日志文件打不开或 `RUST_LOG` 无效也会阻止启动;有效的 `RUST_LOG` 会替换 `level` 和 `targets`。Forge 输出的日志改用其统一字段词表(例如 `task.name` 改为 `task`),依赖这些字段的日志查询需要更新。详见配置文档。

- **`ASTER__` 环境变量按原样读取;冲突的变量拒绝启动** — 环境变量覆盖值在反序列化之前不再被强制转换,看起来像数字或布尔值的字符串(`007123`、`1.50`、`TRUE`)会原样到达对应字段;类型化字段仍从字符串解析。以前被强制转换的、通过这种方式设置的 HMAC 密钥(例如 `ASTER__AUTH__JWT_SECRET`)现在读到的值不同,用它们签发的 token 将无法再通过验证;上文的一次性重新登录已覆盖这一影响。两个变量设置同一个键(`ASTER__AUTH__JWT_SECRET` 与 `aster__auth.jwt_secret`),或一个设置某个键、另一个设置它下面的键,现在会拒绝启动,因为 config-rs 会以随机顺序应用它们;错误信息列出变量和键,不含任何值。

- **启动时拒绝无效的网络和限流配置** — `network_trust.trusted_proxies` 中格式错误的条目现在会阻止启动;缓存配置错误(未知 backend、格式错误的 Redis URL、Redis 拒绝登录)在任何部署 profile 下也会阻止启动,`single` 实例只有在 Redis 不可达时才会以内存缓存启动。使用 Redis cache 时限流桶由所有实例共享;`rate_limit.redis_eviction`(默认 `require_no_eviction`)在 Redis 可能淘汰 key 时拒绝启动,设为 `accept_eviction_risk` 可照常启动。这些缓存和 Redis 检查在数据库迁移之前执行,被拒绝的启动不会改动数据库。实例通过 Redis 限流且运行中 Redis 无法响应时,`auth` 层和 Yggdrasil `authenticate`/`signout` 会拒绝请求,其他层退回到进程内限流;启动时已回退到内存缓存的 `single` 实例对所有层都按进程内限流。

- **运行时标识改用反向域名;升级需停掉全部实例** — 定时维护任务的 lease 改为 `com.astercosm.yggdrasil.background-tasks`(原 `aster_yggdrasil.background_tasks`),配置 reload 通道改由命名空间和 `config_sync.endpoint` 的 Redis 数据库编号推导(`com:astercosm:yggdrasil:config_reload:db<N>`;原默认主题为 `aster_yggdrasil.config_reload`),配置 reload 消息与定时任务去重键改用 `com.astercosm.yggdrasil` 命名空间。新旧实例持有不同的 lease,也互相忽略 reload 通知,因此多实例部署升级时要先停掉全部实例,再启动新版本;本版本不支持滚动升级。`config_sync.topic` 配置项已移除:`config.toml` 中的 `topic` 会在启动时被移除(移除前先写备份),`ASTER__CONFIG_SYNC__TOPIC` 环境变量会导致拒绝启动。原先共用一台 Redis、靠不同主题区分的两套部署,现在需要在各自的 `config_sync.endpoint` URL 中使用不同的数据库编号。lease 无需数据迁移;已存储的定时任务在定时任务导入迁移中移到新命名空间。(#140)

- **外部登录失败会指明由谁处理** — 外部登录失败由 AsterForge 分类：提供方暂时无法应答（不可达、故障、HTTP 408、429 或 5xx 且没有说明其他原因的错误码、被限流）返回 `503 external_auth.error`；提供方的设置或回复有误（客户端被拒、discovery 文档缺失或错误、其他没有错误码的 HTTP 状态、回复格式错误）返回 `503 external_auth.provider_misconfigured`，因为只有管理员能修复；授权被拒或身份未通过检查返回 `401 auth.credentials_failed`。提供方的错误码先于 HTTP 状态决定结果，因此以 5xx 拒绝已用过的授权码时仍算登录被拒。管理端的提供方测试在设置有误时改为返回 `400 external_auth.provider_misconfigured`。以前的版本对其中大多数情况返回 `400`，或返回把责任推给用户的 `401`。

- **token 有效期、验证有效期、冷却时间与 Argon2 并发上限有固定范围** — `auth_access_token_ttl_secs` 和 `auth_refresh_token_ttl_secs` 只接受 1 到 31536000（365 天）之间的整数秒；注册激活、联系方式变更、密码重置、邀请和邮件登录验证码的有效期只接受 1 到 2592000（30 天）；验证邮件重发、密码重置请求和邮件登录验证码重发的冷却时间只接受 1 到 86400（一天）。管理端设置会拒绝其他值，已保存的值超出范围时拒绝启动并指出对应的键，以前的版本则改用默认值。运行中的实例读到这样的值时保留上一个有效值并记录警告。`auth.password_hash_max_concurrency` 只接受 1 到 64。详见升级检查清单。

- **登录与衣柜 API 响应变化** — 客户端需要处理以下状态变化:
  - `POST /api/v1/auth/login`:禁用或待激活账号输错密码时,现在与未知账号一样返回 `401 auth.credentials_failed`;只有密码正确时才返回 `403 auth.user_disabled` / `auth.pending_activation`。
  - `POST /api/v1/auth/login` 与 Yggdrasil `POST /authserver/authenticate` 在标识符处于登录失败退避期间可能返回 `429` 并带 `Retry-After` 头(Web API 为 `rate_limited` 信封,Yggdrasil 为 `TooManyRequestsException`)。
  - 把衣柜材质的模型改成拥有者已收藏的材质/模型组合时返回 `400 wardrobe.texture_duplicate`。(#91、#96)

- **站点拆分为首页与 `/app` 应用，旧面板地址失效** — 玩家与管理面板移到 `/app/*`，其余路径都属于首页一侧，默认就是原有的公开入口页（在 `/` 提供）。路由只看第一个路径段：未知的 `/app/*` 路由回到 `/app`；首页一侧在默认的 `builtin` 模式下，未匹配的无扩展名路径回到 `/`（`/missing.png` 这类缺失文件返回 404，API 和健康检查路径从不属于首页一侧），`landing_mode = "disabled"` 时则跳到 `/app`。旧面板地址没有指向新地址的兼容重定向，因此指向 `/account`、`/account/*`、`/admin/*`、`/login`、`/textures/*`、`/settings/security` 等旧地址的书签和链接现在会落到 `/`（首页关闭时落到 `/app`）；新位置是加上 `/app` 前缀的同名路径（`/app/account`、`/app/admin/*`、`/app/login`、`/app/textures/*`、`/app/settings/security` 等）；`/` 仍然显示公开入口页。服务端生成的链接（重置密码与邀请邮件、联系方式验证、外部登录的返回与错误跳转、Yggdrasil `meta.links.register`）均改为 `/app/...`。升级前已经发出的重置/邀请邮件仍是旧地址，升级后请重新发送。API、Yggdrasil 协议和外部登录回调地址不变，`/` 继续返回 `X-Authlib-Injector-API-Location`（现在 `HEAD` 也会返回）。旧版本注册在 `/` 的 Service Worker 会被自注销的 `/sw.js` 自动清理。

- **材质 schema 与审核寻址** — 合并后的不可逆迁移 `m20261129_000001_texture_assets_and_blobs` 把对象元数据移到 `minecraft_texture_blobs`、收藏关系移到 `wardrobe_items`、审核历史移到 `texture_library_rounds`,并删除被吸收的材质列。启动升级沿用现有的 Forge 迁移锁;SQLite 升级使用单写连接,提交前校验外键,并在成功或失败后恢复原来的外键强制模式。升级前请备份数据库和对象存储;回滚需要恢复该备份。审核端点改为 `/admin/texture-library/rounds/{round_id}/approve|reject|unpublish`;请重新构建面板并更新客户端。新上传使用不可变的 `{shard}/{hash}/{generation}.png` 对象 key;已有对象 key 仍可读取。

- **凭据与认证流程端点的按 IP 限流** — `rate_limit.auth` 档(默认每个客户端 IP 突发 5 次,之后每 2s 一次)现在真正保护 Web 登录、初始化、注册及重发激活邮件、联系方式验证、密码重置与修改、邀请、邮箱变更及重发、Passkey 登录、外部认证流程端点,以及 Yggdrasil `authenticate` 与 `signout`;此前它没有接到任何路由。超限时返回 `429` 并带 `Retry-After`(Web API 为 `rate_limited` 信封,Yggdrasil 为 `TooManyRequestsException`)。Yggdrasil `refresh`、`validate`、`invalidate` 保持豁免,启动器(HMCL、PCL)刷新和校验 token 不会被限流;站点会话刷新不走此档,改为较宽松的 `api` 档(#122)。客户端 IP 只采信 `network_trust.trusted_proxies` 内对端提供的 `X-Forwarded-For`;部署在反向代理之后时必须把代理列入其中,否则所有玩家会共用代理地址的桶。该限流先于验证码和登录失败退避执行,并跟随 `rate_limit.enabled`。限流状态现由所有 HTTP worker 共享,管理 API 的 `write` 档也随之按进程而非按 worker 计数。`[rate_limit.*]` 某一档只写一个字段时,另一个字段现在取该档自己的默认值(此前所有档缺省的 `burst_size` 都变成 60、`seconds_per_request` 变成 1)。共享同一出口地址(NAT、学校、局域网活动)的玩家共用一个桶,此类站点应调大 `rate_limit.auth.burst_size`。(#119)

- **按 IP 的 `public` 与 `api` 档已生效** — `rate_limit.public`(默认突发 30 次,之后每秒一次)现在保护站点的匿名读取:材质库浏览(`texture-library/tags`、`/textures`、`/textures/{id}`)、`public/frontend-config`、`auth/check`、验证码策略与签发,以及外部认证 provider 列表。`rate_limit.api`(默认突发 120 次,之后每秒一次)现在保护 `/admin` 之外需要会话认证的站点 API:账号、权限、Minecraft 档案、衣柜、材质库复制与举报、`auth/me`、`auth/refresh`、`auth/logout`、个人资料与头像、会话、Passkey 管理和外部认证绑定;Yggdrasil 材质上传/删除 API(`PUT`/`DELETE /api/user/profile/{uuid}/{type}`)使用相同阈值、独立的桶,并返回 `TooManyRequestsException`。此前这两档没有接到任何路由。每档按客户端 IP 一个桶,由该档全部路由共享,与其他档互不影响;每条路由最多属于一档,限流先于认证执行。超限时返回 `429` 并带 `Retry-After`。启动器与游戏服务器流量(metadata、`join`/`hasJoined`、档案与名称查询、`minecraftservices`、token 的 refresh/validate/invalidate、材质字节)以及生成的材质预览不受任何档限制,游戏服务器从同一地址解析大量玩家时不会被限流。大量用户共享出口地址的站点应调大这两档的 `burst_size`。(#122)

- **Yggdrasil 签名私钥静态加密** — `yggdrasil_signature_private_key` 现在只以 Forge secret envelope 密封后的形式保存,主密钥是新增的静态配置 `[auth].signature_key_secret_key`(环境变量 `ASTER__AUTH__SIGNATURE_KEY_SECRET_KEY`)。首次启动时生成主密钥,并通过 Forge 共享的写回机制写入 `config.toml`(原子写入、文件权限 `0600`、不覆盖已有值、不写回由环境变量提供的值);`jwt_secret` 与 `mfa_secret_key` 也改用同样方式生成,新建的 `config.toml` 从一开始就是私有文件,`config.example.toml` 不再带占位密钥。主密钥缺失或强度不足(短于 32 字节、首尾有空白、不同字符少于 8 个、含不可打印字符)时服务拒绝启动,错误信息只给出设置名,不包含密钥。已有的明文私钥会在首次启动时原地加密:密钥对不变,已签发的签名继续有效,启动过程永远不会自行生成新的密钥对。配置的主密钥无法解开已密封的私钥时拒绝启动。**升级须知:**升级前先停止全部实例(旧版本无法读取密封后的私钥);所有实例必须使用同一主密钥;主密钥必须与数据库一起备份,丢失或替换后存储的签名私钥将无法解开(恢复方式是还原原主密钥,或清空该行后重启生成新的密钥对,之后启动器和服务端需要重新获取 metadata);降级需要升级前的数据库备份。管理 API 仍拒绝直接写入私钥,现在也拒绝明文 PEM;轮换仍使用 `rotate_yggdrasil_signature_key` action,新私钥同样以密封形式保存。(#102)

- **所有密码路径使用同一凭据校验;退避按标识符与来源计数** — Web 登录、Yggdrasil `authenticate` 与 `signout`、外部认证的密码绑定现在都通过 Forge 的 `CredentialVerifier` 校验密码,取代产品自带的退避模块与手写的 dummy hash。登录失败退避(15 分钟内第 3 次失败起,2 秒翻倍至 60 秒)现在按规范化标识符加客户端来源计数(IPv4 完整地址或 IPv6 所在 /64,与按 IP 限流一样经 `network_trust.trusted_proxies` 解析):持续失败的来源只会让自己被退避,不再能让账号主人从其他来源也无法登录。四条路径共享这些桶,因此 `signout` 与密码绑定现在也可能返回 `429` 和 `Retry-After`。未知账号与已有账号花费相同的哈希(按 runtime 哈希策略生成)、以相同方式退避,账号状态仍只对持有正确密码的调用方可见;`signout` 现在对未知账号和非活跃账号的响应也与密码错误完全相同。旧版本的退避状态不会沿用。(#117、#139)
- **用户名与邮箱地址以规范形式保存** — 用户名遵循 Forge 的用户名策略(4 到 16 个 ASCII 字母、数字、`_` 与 `-`),以小写保存,登录标识符的大小写不再影响匹配;邮箱地址按 Forge 的规范化结果保存(去除首尾空白、NFC、ASCII 字母转小写、域名经 UTS46 映射)。迁移 `m20261209_000002_canonical_logins`(Forge 的 `CanonicalColumns`)把 `users.username`、`users.email`、`users.pending_email` 与 `user_invitations.email` 改写为规范形式,并在 MySQL 上把这些列改为按字节比较(`utf8mb4_0900_bin`);该迁移不可回滚。**升级须知:**预检迁移 `m20261128_000001_require_canonical_logins` 会在本版本的任何结构变更之前检查同样的列:只要有已保存的用户名或地址无法解析(例如不符合策略的用户名,外部认证自动创建的账号和更早的版本可能存有这类用户名),或有账号的用户名或地址在规范化后相同(SQLite 与 PostgreSQL 上可能存在),升级就会被拒绝,错误信息按表、列和 id 列出最多 100 行(并说明还有多少行),并给出修正它们的 SQL。**在 SQLite 与 PostgreSQL 上,被拒绝的升级会整体回滚,旧版本仍可运行;在 MySQL 上,Forge 的新表会保留,从 v0.1.0-beta.2 之前的版本升级时更早的迁移也会保留,因此请用给出的 SQL 修正后再启动新版本,或先恢复备份再退回旧版本。**旧版本仍可运行时:重新启动旧版本,在“管理 → 用户”中为列出的账号改名、更正邮箱(`PATCH /api/v1/admin/users/{id}` 并提供 `username`,适用同一规则),或执行错误信息给出的 SQL(`UPDATE users SET username = '<新用户名>' WHERE id = <id>`、`UPDATE users SET email = '<地址>' WHERE id = <id>`、`UPDATE users SET pending_email = NULL WHERE id = <id>`,或 `DELETE FROM user_invitations WHERE id = <id>`),然后再次升级。MySQL 上这些列现在按字节比较,因此管理后台的用户搜索仍不区分大小写,但对用户名和地址中的重音字符不再视为相同(`é` 不再匹配 `e`)。所有实例需要一起升级。外部认证自动创建账号时改用 Forge 的工具派生用户名。Yggdrasil 角色名登录只接受同样符合用户名策略的角色名:3 个字符角色名的所有者请使用用户名或邮箱登录。

- **玩家名在所有数据库上都不区分大小写地保持唯一** — Minecraft 把 `Steve` 和 `steve` 视为同一个玩家。现在所有数据库都会拒绝与已有玩家名仅大小写不同的名字(此前 SQLite 与 PostgreSQL 会接受,MySQL 在区分大小写的排序规则下也会接受),按名字查找(以玩家名登录、`POST /api/profiles/minecraft`、管理端的角色筛选)不区分大小写,并返回保存的拼写。玩家仍然可以只修改自己名字的大小写。迁移 `m20261209_000003_player_name_keys` 新增 `minecraft_profiles.name_key`(AsterForge 的名字键)及其唯一索引;在此之前,只要有两个已保存的名字仅大小写不同,`m20261128_000001_require_canonical_logins` 就会拒绝升级、不改任何名字,列出最多 100 组(每组最多 20 个角色),并与用户名、邮箱冲突一起列出。详见升级检查清单。(#174)

- **邮箱归属以已确认地址为准;验证链接改用 Forge 令牌** — 邮箱地址只有在确认后才属于某个账号:`users.email` 的唯一索引决定归属,进行中的邮箱变更不再预留任何地址(迁移 `m20261209_000001_confirmed_email_ownership` 删除 `users.pending_email` 的唯一索引,该列现在只用于显示最近请求的地址)。注册、管理员创建账号和外部认证自动创建账号不再检查待确认地址,登录、密码重置和找回也不会通过待确认地址解析账号。发起邮箱变更时,无论地址是否已注册,响应都相同:空闲地址收到确认链接,已被其他账号使用的地址收到新的 `contact_change_address_in_use` 通知而非链接(运行时模板键为 `mail_template_contact_change_address_in_use_subject` 与 `mail_template_contact_change_address_in_use_html`)。确认变更时若该地址已被其他账号先行确认,则以 `auth.email_exists` 失败(链接重定向带 `contact_verification=email-in-use`),且不做任何改动。激活、密码重置和邮箱变更链接现在是 Forge 一次性验证令牌:目标地址只存在于服务端令牌中,新请求会使旧链接失效,链接绑定用途且只能使用一次。同一迁移删除 `contact_verification_tokens`:**升级前发出的链接将失效**,请重新请求。过期链接现在与无效或已用链接的响应完全相同(`auth.contact_verification_invalid`,重定向 `contact_verification=invalid`)。发送冷却同样改由 Forge 管理,从每次发送开始计时:冷却期内发起或重发邮箱变更返回 `429` 和 `Retry-After`;冷却期内的密码重置与激活重发按已发送处理。新增静态主密钥 `[auth].verification_secret_key`(`ASTER__AUTH__VERIFICATION_SECRET_KEY`),用于令牌与冷却摘要;与其他认证密钥一样在首次启动时生成,缺失或强度不足时拒绝启动。`database-migrate` 改为复制 Forge 的令牌与冷却表,不再复制 `contact_verification_tokens`。(#134)

### Changed

- **丢失 reload 通知的配置变更也会生效** — 启用配置同步时，每个实例还会大约每 3 分钟把缓存的运行时配置与数据库比较一次，并重新加载不同的部分；因此通知没有送达的变更（发布通知的实例已停止，或每次发布都失败）也会在这段时间内生效，而不必等到下一次变更或重连。

- **显式的材质生命周期** — 逻辑资产共享按引用计数的物理 blob;上传预留、发布和可重试清理是相互独立的状态,延迟的清理不会删除重新上传的新一代对象。删除资产会在事务中移除依赖记录,即使提交确认丢失也会让缓存的投影失效。审核对话框保留打开时的轮次身份,举报指向实际被举报的那次发布,而不是之后的重新提交。历史上的重复资产、角色绑定、标签和审核记录在迁移后保留。离线数据库迁移按依赖顺序复制新的产品表,同时保持独占的目标库会话。

- **材质 blob 反查命中自校验** — 共享的 hash → blob 反查缓存命中后,先用一条走索引的查询回 DB 确认再返回;陈旧条目会被删除并重新回填。失效丢失或与写入竞争时只多一次读:删除提交之后才开始的反查,在共享缓存的任何节点上都不会再解析到已删除材质或已退役的 blob 代次(提交前已完成校验的在途请求仍可能完成)。内容寻址的字节 LRU 不变。已评估 AsterDrive 的事件总线失效方案并决定不采纳:`CommitEffects` 已按事务结果集中失效(见 `developer-docs/zh-CN/architecture/caching.md`)。(#89)

- **衣柜条目按拥有者与材质指纹唯一** — 迁移 `m20261130_000001_wardrobe_item_fingerprints` 新增 `wardrobe_items.fingerprint`(`{type}:{model}:{hash}`)及 `(user_id, fingerprint)` 唯一索引,覆盖 SQLite、PostgreSQL 与 MySQL。已存在的重复条目保留而不合并:texture id 最小的条目保留指纹,其余条目以 NULL 指纹照常工作。历史绑定注册扫描改为在拥有者行锁下通过「插入或取胜者」的 upsert 完成转化/改绑,扫描顺序与并发上传都不会再产生第二个条目,已有条目的展示名也不会被覆盖。把衣柜材质的模型改成拥有者已收藏的组合时返回 `400 wardrobe.texture_duplicate`。该迁移可回滚。(#91)

- **账号级登录失败退避** — Web 登录与 Yggdrasil `authenticate` 按提交的标识符退避:15 分钟内第 3 次失败起拒绝 2s,逐次翻倍至 60s,以各 API 现有的限流形态返回 `429` + `Retry-After`。未知标识符与密码错误同样计数,密码正确但账号被禁用、待激活或封禁时不计数且清零;验证码先于退避校验;被拦截的尝试不计数也不延长退避;登录成功即重置。Yggdrasil `authenticate` 改为先校验密码再判断账号状态,未知、禁用、待激活、被封禁账号的拒绝耗时一致。跟随 `rate_limit.enabled`,需要 memory 或 Redis 缓存。(#96)

- **运维 CLI 构建** — 默认构建、发布二进制和容器镜像均启用 `operations-cli`。使用 `--no-default-features --features server` 构建仍支持 `serve`、`version` 和管道输入的 `hash-password`。终端掩码输入需要 `operations-cli`。（#70）

### Fixed

- **令牌有效期修改无需重启即生效** — 修改 `auth_access_token_ttl_secs` 或 `auth_refresh_token_ttl_secs` 后,下一次登录或刷新即按新值签发:令牌对、会话的刷新过期时间、`expires_in` 与 Cookie 有效期都使用该次签发时读取的值。此前签发的令牌保持原有效期。(#175)

## [v0.1.0-beta.2] - 2026-11-28

### Release Highlights

**beta.2 是一个工程质量版本。** 前端面板在结构上对齐 AsterDrive 范式——统一数据层、feature 目录、质量门禁——后端补齐进程角色分离与正式 CLI。无协议或 schema 变更。

- **前端结构迁移对齐 AsterDrive** — 统一数据获取层、9 个超长页面拆分进 feature 目录、死代码与死依赖清理（#52-#59）
- **authlib-injector 协议 e2e 套件** — authserver / metadata / profile / textures 由独立 Playwright 项目覆盖（22 用例），另有 5 个核心流程 spec 共 29 个 UI 用例
- **UI 规范 + react-doctor 门禁** — 皮肤站/管理端双范式成文规范，由 `doctor.config.ts` 门禁执行
- **i18n 收口与 parity 门禁** — 清除死标签表、复数感知 key、en/zh key-parity 测试与重复 key 合并守卫
- **后端 serve 角色分离与 CLI** — `serve [all|api|worker]`、clap 4 与 `hash-password`、`--config-file` / `--data-dir`，材质预览渲染移出请求路径

### Added

- **正式 clap 4 CLI** — `aster_yggdrasil` 引入 clap 4 命令行框架，无子命令时行为与历史单进程启动完全一致。新增 `hash-password` 子命令：终端输入走 inquire 掩码提示并可在非法输入时重试，管道输入读到 EOF（`take(4099)` 多读 1 字节防止截断后静默接受）并剥离 CRLF，stdout 只输出 Argon2id PHC 串，全程不触碰配置、日志或服务器资源；secret 以 `secrecy::SecretString` 承载，Argon2 使用独立 `PasswordHashRuntime` 实例，不与登录共享工作池。

- **serve 角色进程分离** — `aster_yggdrasil serve [all|api|worker]`（无参数默认 `all`，与历史行为兼容）按角色裁剪进程职责。`api` 角色只服务 HTTP，后台任务留在队列等待 worker；`worker` 角色消费后台任务，HTTP 只挂健康探针（`/health`、`/health/ready` 供编排器探测，`RoleHealth` 基于初始化标志、任务消费运行状态与 shutdown 信号判定 ready/live）。进程级 maintenance（系统指标更新、运行时配置热更新订阅）在所有角色持续运行；shutdown 依赖图按角色裁剪（mail drain 与 database 关闭只在消费角色等待 `task_consumers`）。

- **CLI 支持 `--config-file` / `--data-dir`** — 全局参数（`--config-file` 与 `--data-dir` 互斥，支持 `ASTER_CLI_CONFIG_FILE` / `ASTER_CLI_DATA_DIR` 环境变量），配置解析、默认配置生成、相对路径锚定与 crash log 目录全部跟随 CLI 解析出的实例位置；不传参数时行为与历史完全一致（cwd 下 `data/config.toml`）。

- **Prometheus 抓取端点支持 Basic 认证** — 新增 `[observability.prometheus.basic_auth]`（`enabled` / `username` / `password_hash`）。密码存 Argon2id PHC 验证串，校验走实例独立的 Argon2 运行时（默认并发 2），预算耗尽立即拒绝，与登录验证互不挤占工作内存；未通过时返回 `401`、`WWW-Authenticate: Basic` 和 `Cache-Control: no-store`，响应体为空，成功响应同样禁止缓存。

- **Argon2 并发数可配置** — 静态配置新增 `[auth] password_hash_max_concurrency`，默认 `2`（取自 `aster_forge_auth::DEFAULT_PASSWORD_HASH_MAX_CONCURRENCY`）。每个 Argon2 任务约占用 64 MiB 工作内存，默认最坏并发工作内存约 128 MiB。修改后需要重启。

- **audit 关机恢复** — 进程关闭时审计写入器完成最终 drain；仍有未确认记录时，Forge 将其写入私有恢复目录 `data/audit-recovery/audit-{uuid}.json`（0600 文件、0700 目录），关机以错误收尾并报告路径，等待运维手工核对入库。系统不会自动 replay 这些记录。

- **统一前端数据获取层** — `useCursorList`（语义游标栈、generation 竞态守卫、经 anchor-signature 重置的单一请求路径、行级 `setItems`/`reloadFirstPage`）、schema 驱动的 `useManagedListQueryState`（URL 参数保留、非法参数归一化、移除旧 offset 参数）、`useDebouncedValue`、ref 闩锁的 `usePendingAction`/`usePendingId`、通用 `useConfirmDialog` 与 `ttlPromiseCache` 原语。18 处手写 cursor/debounce/URL-sync 站点迁移到该骨架；错误归一化收敛为单一实现（传输错误种类在 `http.ts`，消息链在 `useApiError`）；材质标签缓存所有权从 `yggdrasilService` 移入 `textureTagStore`，service 层成为纯 adapter。（#57）

- **前端 UI 规范与 react-doctor 门禁** — `frontend-uiux-guidelines.md` 成文二元范式（皮肤站用户区 vs 管理端应用区）、入口/对话框分类、动效预算与状态清单；`doctor.config.ts` 经 react-doctor 执行该规范并带逐文件理由化豁免。顺带修复的违规项：`dark:bg-[...]` 主题切换改为双层透明度交叉淡入、公共区颜色经 `--public-*` / `--shell-sidebar` token 化、`TextureTagFilterPopover` 重建在 Base UI 上（焦点陷阱、aria 属性）、对话框 Close aria-label 本地化、区域 spinner 改为 Skeleton。（#54）

- **前端测试基础设施** — 新增 `src/test/` 支持：类型化 fixture（API 响应 envelope + 实体工厂）、插值 mock `t`、deferred promise、auth 状态 seeding、对未处理 frame 报错的 MSW server；引入 `msw` 与 `@testing-library/user-event`。1577 行的 `App.test.tsx` 拆分为同置测试文件（601 个基线测试全保留），最严重的 admin/audit 测试迁移到类型化 fixture——合计 668 个单元测试。mock 与真实网络边界记录在 `src/test/README.md`。（#53）

- **E2E 套件** — 共享 `e2e/support/` 层（API seeding、页面登录流、基于环境变量的凭据）与为并行 worker 持久化 storageState 的 setup project。5 个 UI spec 覆盖 auth（9）、account（5）、admin（4）、guards（6）、smoke（5）——29 用例全绿。authlib-injector 协议套件跑在独立 Playwright config 与端口上：authserver（6）、metadata（2）、profile（7）、textures（7）——22 用例全绿，经 request context 驱动。（#56）

- **管理表单迁到 zod 与共享交互组件** — `components/common` 新增 `RefreshButton`/`LoadingButton`，替换全部 21 个 spinner 切换刷新按钮，三个刷新图标名统一为图标注册表中的单一 `Refresh` 入口；`useClipboard` 收敛 6 处手写剪贴板调用点；对话框生命周期（DialogPhase 状态机、退出完成信号、jsdom 安全动效）自 AsterDrive 移植并带全套测试。`validation.ts` 新增 `inviteUserSchema`/`banFormSchema`，删除两份重复的 `isValidEmail`，消息保持 key-in-schema 以维持 l10n 响应性。（#58）

### Changed

- **材质预览改为后台任务生成（AsterDrive 缩略图范式）** — `GET /api/v1/texture-previews/{hash}/{file_name}` cache miss 不再在请求路径同步渲染（此前 api 进程内 spawn_blocking 渲染 3D 预览约 76ms），改为幂等入队 `texture_preview_generate` 后台任务并返回 `202 Accepted + Retry-After: 2`；worker 进程的 dispatch lane 渲染并写回对象存储后，下一次请求返回 200 immutable PNG。入队对活跃任务去重（只唤醒 dispatcher）、失败任务不再由请求流量重建（端点转 404，防止重试风暴）、并发首请求由 dedupe key 兜底；api 进程实现零渲染，`serve api` 与 worker 分离的收益覆盖到渲染面。渲染目标（hash + 皮肤模型）与渲染参数（runtime config 的当前 spec）解耦，参数调整由下一个任务自然生效。

- **移除 actix 逐请求访问日志** — HTTP 中间件链删除 `middleware::Logger::default()`（AsterDrive 同款），请求可观测由 Prometheus 指标与 request id 承载；该中间件此前对每个前端静态资源请求输出一条带源码路径的 INFO 日志，service worker 预缓存场景下产生大量噪音。

- **observability 配置接入 Forge 共享校验管线** — 静态配置改用 Forge `aster_forge_metrics::ObservabilityConfig`（删除本地复制的默认值、脱敏 Debug、OTLP 映射与 provider 组装），根配置 derive `aster_forge_config::ValidateConfig`，加载走 `aster_forge_config::load_config`（段级校验 + 跨段部署规则一次执行，未编译 exporter 的配置段在反序列化时置零）。metrics 资源身份经 `MetricsIdentity` 提供，`service_instance_id` 取自 config-sync runtime id，profile namespace `com.astercosm.yggdrasil` 与 `astercosm-metrics/v1` schema token 由 Forge 常量统一。

- **Argon2 默认并发从 8 降到 2** — 现有配置未显式设置 `password_hash_max_concurrency` 时，升级后每个进程的最坏并发 Argon2 工作内存从约 512 MiB 降到约 128 MiB。需要更高并发的部署请显式配置。

- **Forge #90 批次升级** — 全部 `aster_forge_*` 依赖升级到已发布的 crates.io 批次（audit/auth/cache/config/crypto/db/db_migration/external_auth/http/logging/mail/metrics/middleware/observability/panic/runtime/tasks/test/utils）。panic hook 的 crash-log 祖先目录改由 bootstrap 显式创建（`data/`）；Linux 保持私有 crash log 行为，macOS 等平台 Forge 私有文件机制尚未支持，启动时降级为不可用并打印警告（fail closed），不影响正常服务。

- **替换 GPL 限流依赖** — 移除 `actix-governor`（GPL-3.0-or-later），管理端 IP 限流改用 Forge `aster_forge_middleware` 0.1.0-alpha.6 的 GPL-free Actix 中间件（直接包装 MIT OR Apache-2.0 的 `governor` crate）。429 响应 envelope、burst/period 语义、trusted-proxy 客户端 IP 分桶和跨 worker 共享配额行为保持不变。`cargo deny check` 的 licenses 检查在无 exception 的情况下恢复通过。

- **前端工具链迁移到 TypeScript 7 正式版** — `@typescript/native-preview`（tsgo）替换为 `typescript` 7.0.2，`build`/`check` 改走 `tsc`。`generate-api` 依赖 openapi-typescript 的 TS JS API，改用 `bunx` 临时注入 `@typescript/typescript6` 6.0.2 执行生成，项目本体保持 TS7（沿用 AsterDrive 模式）。同步适配 react-i18next 18 的 `TFunction` 类型、jsdom 31 的 `getComputedStyle` 行为、biome schema 2.6.8，前端依赖全量刷新（vitest 5、jsdom 31、vite-plugin-pwa 2、i18next 27、react-i18next 18 等）。

- **前端 feature 目录迁移** — 9 个超长页面按 admin-users-page 模式拆分（页面壳 + controller + 私有组件 + 同置测试），行为零变更：AdminSettingsPage 2444 → 13 个文件（壳 177 行；草稿引擎接 settingsNumberDraftSchema；save-bar/setting-row DOM 保持），TextureWardrobePage 1579 → 11 个文件（壳 266 行；22+ 状态按职责归组进 controller），AdminTextureLibraryTexturesPage 1445 → 8 个文件（壳 373 行），AdminExternalAuthPage 与 887 行 provider 对话框 → 8 个文件（对话框改走 DialogLifecycle；为原本无测试的页面补 5 个测试），AccountSettingsPage 1096 → 6 个文件（壳 128 行），MinecraftProfilesPage 1063 → 6 个文件（壳 33 行；测试按领域拆分），LoginPage 899 → login-page/ 加新 RegisterPage（注册成为独立路由渲染页面；登录仅保留找回流程），AdminYggdrasilForwardingPage 949 → 6 个文件（壳 201 行），PublicTextureLibraryPage 770 → 8 个文件（壳 274 行）。页面壳 ≤ 373 行，无文件超过 800 行，页面私有组件留在各自页面目录内，e2e 选择器（settings-save-bar、auth 表单 label、wardrobe 流程）全部保留。（#59）

- **i18n 收口与 parity 门禁** — 硬编码的 546 行英文展示标签表删除（页面已消费 t-aware 的 `tasks.ts`/`audit.ts`）；损坏的 `t("cancel")` key 修复为 `common.cancel`；时长单位经复数感知的 `time.json` key 渲染；`document.documentElement.lang` 与当前 locale 同步。resources 合并新增重复 key 守卫（抛错并给出 key 路径与涉及文件名），静默遮蔽的 personalSettings 子树移除。修复 6 个死的 en `_plural` key 为 `_one`/`_other`（此前 count ≠ 1 渲染单数形式）。`keyParity.test.ts`（9 用例）强制 en 与 zh 去除复数后的 key 集合一致，并带 cancel/duration/复数的真实回归用例。（#55）

- **死代码与死依赖清理** — 零消费者 hook（`useApiList`、`useAsyncTask`）与 `AdminLayout` 删除；路由别名文件删除，`App.test.tsx` 直接 import 守卫；`react-devicons` 与 `xml-formatter` 移除并清理其 vite chunk/inline/precache 分支；`index.css` 中未使用的 data-theme 颜色预设移除。shadcn 保留：其 CSS export 是 Tailwind 4 主题基础（由 `index.css` import）。（#52）

### Fixed

- **前端竞态与对话框生命周期加固** — 迁移期间的 review 轮次修复：profile 材质加载加 generation 计数守卫，迟到响应不再覆盖选中 profile 的材质或加载标志；admin 关键字草稿不再覆盖恢复的 URL 过滤器（URL 保持权威直到用户编辑；重置采用 URL 状态）；settings 标签与控件关联（`htmlFor` / `fieldset` + `aria-labelledby`），枚举切换按钮暴露 `aria-pressed`，转换成功后钉住显示单位，存在未保存草稿时门禁签名密钥轮换（带中英 dirty 提示）；texture library 详情加载编号化，A 材质的慢响应无法替换 B 材质的详情或加载状态；`usePendingAction`/`usePendingId` 引入操作 token，被清理动作的 `finally` 无法释放属于更新动作的锁；external-auth 保存携带其对话框会话，迟到完成无法关闭新对话框或抹掉其草稿；settings 保存改用 `Promise.allSettled`（部分成功提交已完成的配置且不重发、保留失败草稿）；reviews 模式枚举过滤器接受 `__all__`，用户选择值不再在 URL 往返中弹回默认值；wardrobe 编辑保存端到端会话隔离（迟到的元数据完成只影响自己的会话；标签写入失败保持对话框打开且草稿完整，重试只补标签写入；跳过复用改为比较请求 payload）；forwarding 表单更新只发送相对编辑会话基线有变化的字段；`useCursorList` 在飞行中禁用时重新加载而非短路。（#64）

### Security

- **修复未知账号登录的时序枚举** — 未知标识符的虚拟 Argon2 验证改用与已存在账号相同的等待语义（`verify_password`）。此前使用非阻塞的 `try_verify_password`，许可池饱和时立即返回，攻击者可用并发请求制造饱和并凭响应时间区分账号是否存在。默认并发降为 2 后触发门槛更低。

- **前端依赖供应链加固** — 修复 `brace-expansion`（5.0.11）、`fast-uri`（3.1.7）、`ip-address`（10.7.6）传递依赖漏洞，`bun audit --audit-level=high` 恢复清零；新增 `frontend-panel/bunfig.toml` 设置 1 天发布冷静期（`minimumReleaseAge = "1d"`），`bun install`/`bun update` 不再自动解析发布不足 24 小时的版本，紧急升级可用 `bun update --minimum-release-age=0 <pkg>` 单包豁免。

## [v0.1.0-beta.1] - 2026-06-20

### Release Highlights

**AsterYggdrasil 进入 Beta 阶段！** 经过 6 个 alpha 版本的迭代，核心功能（Yggdrasil 全协议、皮肤站、多登录方式、材质库审核工作流、operator 细粒度管理）已趋于稳定，本版本转向 beta 通道：聚焦运营治理与可扩展性。

- **用户能力封禁系统** — 管理员可按 scope 精确封禁用户的特定能力（Yggdrasil 认证 / 加入服务器 / Profile 管理 / 材质上传 / 材质库互动），支持永久或限时、公开理由、撤销与 append-only 事件审计，无需禁用整个账号
- **Yggdrasil 上游 session 转发** — `hasJoined` 校验可编排本地与远程（含正版 Mojang）Yggdrasil 兼容 session 服务器，按 priority/weight 依次探测、可代理上游材质，支持混合认证架构
- **全系统 cursor 分页** — 所有列表端点从 offset 分页迁移到 cursor 分页，大数据量下性能显著提升（复合索引 + 固定排序）
- **外部认证增强** — 邮箱补验、密码绑定、auto-provisioning/linking、邮箱域名白名单、Microsoft tenant、OIDC claim 映射，第三方登录更灵活可控

### Breaking Changes

- **列表端点统一改为 cursor 分页**：审计日志、后台任务、用户、Profile、材质、会话、Passkey、邀请等列表端点从 offset 分页（`{ items, limit, offset, total }`）改为 cursor 分页。游标基于复合键 `(created_at, id)`（部分表 `(updated_at, id)`），响应新增 `next_cursor` / `has_more` 字段；查询参数移除 `sort_by` / `sort_order`，改为固定 `created_at DESC, id DESC` 排序，分页入参由 `limit` + `after_created_at` / `after_id`（或字符串游标）驱动。迁移 `m20260619_000001_cursor_pagination_indexes` 为受影响表补齐复合索引以支撑游标查询。按旧 offset / 排序参数调用列表端点的第三方脚本与自定义客户端需适配新响应结构与查询参数。

### Added

- **用户能力封禁系统（user capability bans）**：管理员可对用户发起细粒度能力封禁，按 scope 精确阻断特定操作而无需禁用整个账号。封禁 scope 共 5 个：`yggdrasil_access`（Yggdrasil 认证 / token validate）、`yggdrasil_join`（session join / hasJoined）、`minecraft_profile_manage`（profile 重命名）、`texture_upload`（皮肤 / 披风上传）、`texture_library_interact`（公共库复制 / 提交 / 举报）。封禁状态 `UserBanStatus`：`active` / `revoked` / `expired`；响应额外提供 `effective_status`（`active` 但已过 `expires_at` 时返回 `expired`）与 `effective` 布尔。封禁支持时间窗口 `starts_at` / `expires_at`（`expires_at` 留空即永久）、`reason`（必填，≤128 字符）、`public_reason` / `admin_note`（可选，≤1000 字符）、`revoke_note`。管理员 API：`GET /api/v1/admin/user-bans`（cursor 分页，支持 `user_id` / `scope` / `status` / `effective_only` 过滤）、`GET /api/v1/admin/user-bans/{ban_id}`、`POST /api/v1/admin/users/{user_id}/bans`（创建，事务内建封禁 + append-only `created` 事件）、`PATCH /api/v1/admin/user-bans/{ban_id}`（更新，仅 active 可改，改 scope 前校验同 scope 无其他有效封禁）、`POST /api/v1/admin/user-bans/{ban_id}/revoke`（撤销 + `revoked` 事件）、`GET /api/v1/admin/user-bans/{ban_id}/events`（append-only 事件历史）。强制执行：`yggdrasil_access` 在 `authenticate` / `validate` 拦截，`yggdrasil_join` 在 `join` / `hasJoined` / Minecraft Services 拦截，`minecraft_profile_manage` 在 profile 重命名拦截，`texture_upload` / `texture_library_interact` 在衣橱上传、公共库复制 / 提交 / 举报拦截，命中返回 `user_ban.forbidden`（`auth_forbidden` 系列）。审计动作 `AdminCreateUserBan` / `AdminUpdateUserBan` / `AdminRevokeUserBan`，新增 entity type `UserBan`，前端用户详情页新增 `UserDetailBanSection`（中英 i18n）。迁移 `m20260620_000002_user_bans` 新建两张表：`user_bans`（含 `user_id` CASCADE / `created_by` / `revoked_by` SET NULL 三组 FK，索引 `idx_user_bans_user_status` / `idx_user_bans_status_created` / `idx_user_bans_expires_at`）与 append-only `user_ban_events`（`ban_id` CASCADE / `actor` SET NULL，记录 created / updated / revoked 的前后状态 / scope / 过期时间，索引 `idx_user_ban_events_ban_created` / `idx_user_ban_events_actor_created`）。

- **Yggdrasil 上游 session 转发（session forwarding）**：`sessionserver/hasJoined` 校验时可编排本地与远程 Yggdrasil 兼容 session 服务器。新表 `yggdrasil_session_forward_servers`（迁移 `m20260620_000001`，内置本地 provider + 一个禁用的 Mojang 远程条目作为种子）。session forward service 按 `priority` / `weight` 依次选择服务器调用上游 hasJoined，命中后可选经新的 `forwardedTextures` 路由代理上游材质。管理员 CRUD API `GET/POST /api/v1/admin/yggdrasil/session-forward-servers`、`GET/PATCH/DELETE /api/v1/admin/yggdrasil/session-forward-servers/{id}`（统一受 `settings` operator scope 约束），前端新增 `AdminYggdrasilForwardingPage`（排序、健康状态、enable / texture-forward 开关）。审计：forwarding server 的 create / update / delete 及每次转发检查均落审计（中英 i18n）。新增文档页《Yggdrasil Forwarding》（中英）并接入文档站导航。

- **外部认证增强**：外部认证身份补齐已验证邮箱的本地校验流程（provider 回调未带已验证邮箱时走本地邮箱补验）；支持基于密码绑定外部身份；新增 auto-provisioning / auto-linking 配置开关、provider 的 allowed email domains 过滤、Microsoft tenant 配置（`consumers` / `organizations` / `common` / custom）、OIDC claim mappings 自定义；外部认证成功后提供 redirect toast 提示。

- **cursor 分页基础设施**：新增 `DateTimeIdCursor` / `DateTimeStringCursor` 游标类型与 `CursorPage` 响应结构（`items` / `total` / `limit` / `next_cursor` / `has_more`），为全系统列表端点的游标分页提供统一抽象。

- **审计动作与错误码扩展**：新增审计动作 `admin_create_user_ban` / `admin_update_user_ban` / `admin_revoke_user_ban`（group `admin`）与 Yggdrasil session forwarding server 管理及转发检查动作；新增 entity type `UserBan`。新增错误码：`user_ban.not_found` / `user_ban.already_active` / `user_ban.not_active` / `user_ban.duration_invalid` / `user_ban.reason_invalid` / `user_ban.forbidden`。

### Changed

- **依赖升级与 MSRV 调整**：`sysinfo` 升至 0.39，`rust-version`（MSRV）提升至 1.95.0；顺带升级 `aws-sdk-s3` / `redis` / `sea-orm` / `sea-orm-migration` / `@base-ui/react` / `@types/node` / `@typescript/native-preview`，移除未使用的 `papaparse` 依赖及其 vite chunk。

---

**统计数据**：
- 213 files changed, 20810 insertions(+), 4222 deletions(-)
- 4 commits（3 功能 + 1 依赖升级）
- 新增 3 个数据库迁移（`m20260619_000001` cursor 分页索引、`m20260620_000001` `yggdrasil_session_forward_servers`、`m20260620_000002` `user_bans` + `user_ban_events`）

## [v0.1.0-alpha.6] - 2026-06-19

### Breaking Changes

- **存储后端统一，旧头像与本地材质路径需迁移**：texture 与 avatar 存储合并到单一 `ObjectStorage` 后端。① 头像 storage_key 统一加 `avatar/` 前缀（`avatar/user/{id}/v{version}/{size}.webp`），升级后数据库里旧 key 的头像将无法读取（返回 `AvatarNotFound`），**用户需重新上传头像**；② `config.toml` 段 `[texture_storage]` 更名为 `[object_storage]`（旧段名经 `#[serde(alias = "texture_storage")]` 仍可加载），默认 `local_root` 由 `textures` 改为 `storage`——**本地部署升级前需把 `textures/` 目录迁移到 `storage/`，或显式配置 `local_root`**；③ 头像存储现在也支持 S3/MinIO（此前仅本地）。

- **管理员鉴权模型变更**：所有 `/api/v1/admin/*` 端点不再仅要求 `Admin` 角色，改为 `Admin` **或** 持有对应 scope 的 `Operator`。使用普通 admin token 的第三方脚本不受影响；新增 operator 账号可访问原本 admin-only 端点的子集。

- **管理员 avatar 端点路径迁移**：`GET /api/v1/admin/users/{id}/avatar/{size}` → `GET /api/v1/admin/avatars/users/{id}/{size}`，调用方需更新路径（前端 `adminService` 已同步）。

- **系统配置分类细分**：`site` / `auth` / `network` / `audit` / `runtime` / `yggdrasil` 拆为多个子分类（如 `auth.session` / `auth.registration` / `auth.recovery` / `auth.login` / `auth.email_policy` / `yggdrasil.metadata` 等），管理后台设置 UI 分类与 `SYSTEM_CONFIG_ALLOWED_CATEGORIES` 白名单随之变化——按旧分类名查询的外部脚本需适配。

### Added

- **公共材质库（public texture library）**：面向所有用户的公共皮肤 / 披风浏览与选用体系。公共浏览无需登录：`GET /api/v1/texture-library/tags`（标签列表，支持 keyword 搜索 + 分页）、`GET /api/v1/texture-library/textures`（公共材质列表，支持 `keyword`、`texture_type`、`tag_ids` 逗号分隔最多 16 个、`tag_search_method`=`all`|`any` 默认 `all`）、`GET /api/v1/texture-library/textures/{texture_id}`（详情）。公共库过滤条件为 `is_wardrobe_item = true AND visibility = Public`。登录用户可 `POST /api/v1/texture-library/textures/{texture_id}/copy` 将公共材质复制到自己衣橱（body `CopyPublicTextureReq { display_name?: NullablePatch<String> }`，后端按 hash + user_id + texture_type + model 命中既有衣橱条目则复用，否则建 `visibility=Private` 副本并复制源材质全部标签绑定）。衣橱端点扩展：`GET /api/v1/wardrobe/tags`、`PATCH /api/v1/wardrobe/textures/{texture_id}`（更新 display_name / visibility）、`PUT /api/v1/wardrobe/textures/{texture_id}/tags`（批量替换标签），`POST /api/v1/wardrobe/textures/{texture_type}` 上传 multipart 新增可选 `name` / `display_name` 字段。数据层迁移 `m20260618_000004_texture_library_metadata`：给 `minecraft_textures` 加 `display_name`（VARCHAR 96，null）、`library_status`（VARCHAR 24，default `private`，索引 `idx_minecraft_textures_library_status`）；新建 `minecraft_texture_tags`（`normalizedName` unique、`color` default `#64748b`、`sortOrder`，索引 `idx_minecraft_texture_tags_name_unique` / `idx_minecraft_texture_tags_sort`）与 `minecraft_texture_tag_binding`（双向 CASCADE，复合 unique `idx_minecraft_texture_tag_bindings_unique(texture_id, tag_id)`）两张表。

- **材质库审核工作流（review）**：`MinecraftTextureLibraryStatus` 状态机 `private` / `pending_review` / `published` / `rejected`。普通用户提交：`review_required=true` 走 `private`→`pending_review`，`false` 直接 →`published`（立即写 `library_reviewed_at`，reviewer 留空）；撤回回到 `private` 并清空时间戳。管理员（`RequireAdminOrScope(OperatorScope::TextureLibrary)`）端点：`GET /api/v1/admin/texture-library/textures`（支持 keyword / texture_type / visibility / library_status / published / tag_ids / tag_search_method 过滤）、`GET /api/v1/admin/texture-library/textures/{texture_id}`、`POST .../approve`（body `ReviewTextureLibraryTextureReq { review_note?, tag_ids? }`，要求 `visibility=public`）、`POST .../reject`（`review_note` 必填，≤512 字符）、`POST .../unpublish`（note 可选，副作用：调用 `handle_pending_for_texture` 把该材质所有 `pending` 举报自动置为 `accepted`）。迁移 `m20260618_000006_texture_library_review` 给 `minecraft_textures` 加 `library_submitted_at` / `library_reviewed_at` / `library_reviewer_user_id`（i64 null）/ `library_review_note`（text null）四列 + `idx_minecraft_textures_library_public` / `idx_minecraft_textures_library_review_queue` / `idx_minecraft_textures_user_library_status` 三索引。

- **材质库举报工作流（reports）**：新表 `minecraft_texture_reports`（迁移 `m20260618_000007_texture_library_reports`，三 FK：texture CASCADE / reporter CASCADE / handler SET NULL，索引 `idx_texture_reports_status_created` / `idx_texture_reports_texture_status` / `idx_texture_reports_reporter_status`）。`MinecraftTextureReportReason`：`inappropriate` / `offensive` / `copyright` / `misleading` / `broken` / `spam` / `other`；`MinecraftTextureReportStatus`：`pending` / `accepted` / `rejected`。用户端点 `POST /api/v1/texture-library/textures/{texture_id}/reports`（body `CreateTextureReportReq { reason 必填, message? ≤1000 字符 }`），前置校验：材质须 `published` + `visibility=public`、不能举报自己、同用户同材质仅一条 `pending`。管理员端点 `GET /api/v1/admin/texture-library/reports`、`GET .../reports/{report_id}`、`POST .../reports/{report_id}/accept`（副作用：把被举报材质下架 `library_status`→`private`，即 accept = 自动 unpublish）、`POST .../reports/{report_id}/reject`（仅改举报状态）；accept/reject 均要求举报当前为 `pending`。

- **衣橱→公共库提交工作流（wardrobe submission）**：普通用户把衣橱材质提交进公共库，挂 `/api/v1/wardrobe` scope——`POST /api/v1/wardrobe/textures/{texture_id}/library-submission`（前置 `texture_library_enabled=true`、材质须为当前用户衣橱项且 `visibility=public`，按 `texture_library_review_required` 决定进 `pending_review` 还是直接 `published`）、`DELETE /api/v1/wardrobe/textures/{texture_id}/library-submission`（撤回，清空审核字段回 `private`）。

- **Operator 角色与细粒度管理 scope**：`UserRole` 新增 `Operator`（DB 值 `"operator"`），形成 `Admin` > `Operator` > `User` 三级。`OperatorScope` 枚举 8 值（snake_case，DB 长度 32）：`overview` / `users` / `profiles` / `texture_library` / `audit` / `tasks` / `settings` / `external_auth`。迁移 `m20260618_000005_operator_scopes` 新建 `user_operator_scopes` 表（`userId` + `scope` + 复合 unique `(user_id, scope)`，FK→users CASCADE）。新增鉴权中间件 `RequireAdminOrScope(OperatorScope)`：`role.is_admin() || (role == Operator && operator_scopes.contains(scope))`，否则 `auth_admin_required`；`/admin/*` 每个子路由独立挂载对应 scope。安全规则 `normalize_role_and_scopes`：请求同时给 `role=Admin` 且带 `operator_scopes` 时自动降级为 Operator（避免带 scope 的 super admin）；super admin（`id=1`）角色 / 状态 / scopes 修改一律拒绝且不可删除；`AuthUserInfo` 仅对 `Operator` 加载 scopes。前端经 `GET /auth/check` 的 `operator_scopes` 字段驱动导航。

- **自托管图片验证码（captcha）系统**：基于 `captcha-rs` 本地渲染 JPEG base64（180×54~64 px），不依赖第三方服务；字符集剔除易混淆字符（仅 `2-9 A C D E F G H J K M N P Q R T W X Y`）。校验由 `RuntimeCaptchaPolicy` 在 `POST /auth/login`、`POST /auth/register`、`POST /auth/users/invitations/{token}/accept`、`POST /auth/register/resend-activation` 四端点按需触发 `verify_if_required`。挑战端点（公开）：`GET /auth/captcha/policy`（返回 `PublicCaptchaPolicyResp`，各 `*_required` = `enabled && 子开关`）、`POST /auth/captcha`（返回 `CaptchaChallengeResponse { challenge_id, image_base64, mime: "image/jpeg", expires_in }`）。挑战存缓存 key `auth:captcha:{challenge_id}`（SHA-256 answer hash + `attempts`/`max_attempts`/`expires_at`），失败累加达上限删除，answer 归一化（去空白 + 转大写）。配置组 `captcha`：`auth_captcha_enabled`（默认 `false`）、`auth_captcha_login_required` / `auth_captcha_register_required` / `auth_captcha_invitation_accept_required` / `auth_captcha_register_activation_resend_required`（默认均 `true`）、`auth_captcha_preset`（`readable` / `balanced` 默认 / `hardened`）、`auth_captcha_ttl_secs`（默认 120）、`auth_captcha_length`（4–8，默认 5）、`auth_captcha_max_attempts`（1–10，默认 3）。新增 config action `preview_captcha` 供管理后台预览不同参数下的图片（不写审计）。前端 `useCaptchaChallenge` + `CaptchaField` 组件接入登录 / 邀请 / 注册 / 重发激活表单。

- **CPU 材质预览渲染**：新增独立 crate `aster-texture-renderer`（CPU-only，无 GPU 依赖），为材质库提供 2D / 3D 预览 PNG。公开端点 `GET /api/v1/texture-previews/{hash}/{file_name}` 返回 `image/png`（走 `conditional_bytes_response`）。新增 `texture_preview_*` 运行时配置：`texture_preview_engine`（`skin-3d` 默认 / `skin-2d`）、`texture_preview_quality_profile`（`fast` / `default` / `quality`）、`texture_preview_width` / `texture_preview_height` / `texture_preview_background` / `texture_preview_show_outer_layer`，及 3D 参数（`scale` / `pitch` / `front_yaw` / `back_yaw` / `spacing` / `x_offset` / `y_offset` / `center_y` / `supersampling`）与 2D 参数（`padding` / `spacing`）。

- **审计动作与错误码扩展**：新增审计动作 `minecraft_texture_library_submit` / `_withdraw`（group `user`）、`minecraft_texture_library_approve` / `_reject` / `_unpublish`（group `admin`）、`minecraft_texture_report_create`（group `user`）、`minecraft_texture_report_accept` / `_reject`（group `admin`）。新增错误码：`auth.captcha_required` / `auth.captcha_invalid` / `auth.captcha_expired`、`wardrobe.texture_name_invalid` / `wardrobe.texture_name_taken`、`texture_library.tag_not_found` / `tag_name_invalid` / `tag_color_invalid` / `tag_name_taken` / `texture_not_found` / `disabled` / `texture_not_public` / `texture_not_pending` / `texture_not_published` / `review_note_invalid`、`texture_report.texture_not_reportable` / `self_report_not_allowed` / `pending_exists` / `message_invalid` / `not_found` / `not_pending`。

- **材质库运行时配置**：新增 `texture_library_enabled`（默认 `true`）与 `texture_library_review_required`（默认 `true`），经 `PublicTextureLibraryConfig` 暴露到 `/api/v1/frontend-config`，前端据此控制侧栏 / 页脚 / 首页 CTA 可见性。

### Changed

- **存储后端统一（object_storage）**：`TextureStorage` trait 改名为 `ObjectStorage`，metadata 结构 `TextureBlobMetadata` → `ObjectBlobMetadata`，工厂 `create_object_storage()` 接受 `""` / `local` / `s3` / `minio`；`AppState.texture_storage` → `object_storage`，runtime trait `TextureStorageRuntimeState` → `ObjectStorageRuntimeState`。`avatar_storage.rs` 由 174 行瘦身到 74 行，删除本地目录清理逻辑（`cleanup_empty_avatar_dirs` / `normalize_absolute_path`），改用 `object_storage().put_file` / `get_stream` / `delete`。错误码 `MinecraftTextureStorageFailed` → `MinecraftObjectStorageFailed`，wire code 字符串 `minecraft_texture.storage_failed` 保持不变（协议层兼容）。无 schema 迁移，配置层变更经 `ensure_defaults` 的 `delete_deprecated_keys()` 启动清理。升级影响见上方 Breaking Changes。

- **衣橱材质元数据响应结构**：`MinecraftWardrobeTextureMetadata` 新增 `name` / `display_name` / `library_status` / `tags` / `preview_url` 字段；上传 multipart 新增可选 `display_name` / `name` 字段。

- **PWA 更新检测增强**：`usePwaUpdate` 抽出 `requestServiceWorkerUpdate(reg, reason)`（按 `registered` / `interval` / `visibility` reason 打 debug 日志并捕获 `update()` 失败），注册成功后立即检查一次，新增 `visibilitychange` 回前台检查，effect teardown 清理 interval 与监听；`vite.config.ts` 的 `VitePWA.registerType` 由 `prompt` 改为 `autoUpdate`，新版自动应用而非提示用户确认（附带修复了旧版注册 interval 永不清理的资源泄漏）。

- **conditional_bytes_response 增加 `Content-Length` 响应头**，影响所有 bytes 响应（avatar / 静态资源 / texture / 默认皮肤）的客户端缓存与范围请求行为。

- **新增系统配置值类型 `StringEnum`**（含 `string_enum_set` 存储），供 captcha preset 等单选枚举使用；直接读 `system_config` 表的外部工具需感知新类型。

- **孤儿材质清理匹配收紧**：`maintenance.rs` 仅匹配合法的两位 hex 前缀 + 64 位 hex hash 的 storage key，避免误删。

- **健壮性加固**：`src`、`main`、`migration`、`aster-texture-renderer` 四个 crate 启用 `clippy::panic` deny，shutdown / mail sender / rate limiter / external auth providers / config helpers 中的 `expect` / `unwrap` / `panic` 替换为错误传播。

### Removed

- 移除系统配置项 `avatar_dir`（含 `normalize_avatar_dir_config_value`、`DEFAULT_AVATAR_DIR`），启动时由 `delete_deprecated_keys()` 自动清理；头像根目录现由 `[object_storage]` 统一决定。

---

**统计数据**：
- 275 files changed, 33,142 insertions(+), 3,866 deletions(-)
- 4 commits（3 功能 + 1 重构）
- 新增 4 个数据库迁移（`m20260618_000004` ~ `m20260618_000007`），新表 `minecraft_texture_tags` / `minecraft_texture_tag_binding` / `user_operator_scopes` / `minecraft_texture_reports`，新字段 `minecraft_textures.display_name` / `library_status` / `library_submitted_at` / `library_reviewed_at` / `library_reviewer_user_id` / `library_review_note`

## [v0.1.0-alpha.5] - 2026-06-18

### Added

- **S3 / MinIO 存储后端**：`texture_storage.backend` 配置为 `s3` 或 `minio`（两者等价）时启用 `S3TextureStorage`，`local` 保持本地实现。基于 `aws-sdk-s3`，兼容 AWS S3 / MinIO / RustFS 等任意 S3 兼容服务（经 `endpoint` + `force_path_style` 适配），默认 region `us-east-1`，超时 connect 5s / read 30s / operation 60s。新增配置项 `[texture_storage.s3].base_path`（桶内前缀，默认空）。**关键行为：数据库里的 storage_key 永远不含 base_path 前缀**——S3 后端在每次对象存储调用时动态拼接 `base_path/key`，返回上层仍为裸 key，本地与 S3 后端可无损切换。上传走服务端 streaming（`ByteStream::from_path`，content-type 固定 `image/png`），不提供 presigned URL 客户端上传。key 净化拒绝绝对路径 / `\` / 尾斜杠 / `..` / 空段。404 统一映射 `record_not_found`，其余 SDK 错误带 `http_status`/`code`/`message`/`source chain` 完整记录。集成测试用 rustfs testcontainers 验证。

- **管理员概览工作台**：新增 `GET /api/v1/admin/overview`（`JwtAuth` + `RequireAdmin`），返回汇总 / 服务状态 / 系统健康 / 活跃趋势 / 最近活动 / 系统信息。汇总含 7 个计数（总用户、Minecraft profile 数、材质数、活跃 session、活跃 Yggdrasil token、processing / pending 后台任务）；服务状态含 5 项固定巡检（database / yggdrasil / session / texture_storage 显示 backend 名 / background_tasks，pending>0 降级 warning）；活跃趋势固定 7 天 UTC 日聚合，每天 4 指标（活跃用户去重、活跃玩家按 Yggdrasil 认证动作、新增材质、Yggdrasil API 调用次数）；系统健康合并最新 `SystemHealthCheck` 与 `YggdrasilStorageConsistencyCheck` 任务结果（worst status 合并，failed→Unhealthy、pending→Degraded）。前端新增 `AdminOverviewPage`（路由 `/admin`：hero 健康状态 + 健康横幅 + 汇总卡片 + 趋势图 + 最近审计 + 服务状态 + 快捷入口 + 系统信息）与 `OverviewTrendChartContent`（Recharts 折线图，4 条线 lazy 加载），配套 `StatusIndicator` 组件与中英 i18n。

- **CDN / 对象存储 texture URL**：新增运行时配置 `yggdrasil_texture_public_base_url`（默认空，`requires_restart=false`）。对已上传材质（有 storage_key），textures property 的 URL 优先使用 `{texture_public_base_url}/{storage_key}`，未配置则回退既有 `{public_base_url}/textures/{hash}` 或 `/api/yggdrasil/textures/{hash}`，三者全空时报 config error。`texture_public_base_url` 的 host 自动并入 skinDomains 白名单（去重）。配合 S3/MinIO 后端可将材质直走 CDN / 对象存储公网域名，绕开 Yggdrasil API 路由。

- **通用 HTTP base URL 规范化工具**：新增 `utils/url.rs::normalize_http_base_url`（trim + 去尾斜杠 + 校验 http/https + host，可选禁止 query/fragment）。`normalize_public_base_url`、`normalize_required_public_base_url`、`normalize_gravatar_base_url_config_value`、S3 `endpoint` 规范化统一改用该工具。

- **审计日志活跃聚合索引**：新增迁移 `m20260618_000003_audit_log_activity_indexes`，在 `audit_logs` 上创建复合索引 `idx_audit_logs_action_created_user(action, created_at, user_id)`，覆盖管理员概览 7 天活跃趋势的 `COUNT(DISTINCT user_id) WHERE action IN (...) AND created_at BETWEEN ...` 等聚合查询，避免全表扫描。

- **文档站导航重排**：文档站从 2 大组拆为 6 大组（开始 / 玩家使用 / 接入协议 / 管理维护 / 部署 / 项目参考），新增双语页面：使用指南总览、管理员指南、常见问题速查、故障排查（按症状分流）、启动器填写、文档贡献说明、部署总览（上线前检查 / 公开 URL / 反向代理 / 持久化 / 备份 / 验收）。`storage.md` S3/minio 从「预留未实现」补全为完整使用说明（含 base_path、CORS 要求、CDN URL），`configuration.md` 补充 `yggdrasil_texture_public_base_url` 与 CORS 要求。

### Changed

- **存储一致性检查改为只校验 storage key 格式**（性能 + 安全）：旧实现逐个 texture 调 `exists()` + `get_stream()` 重算 SHA-256 比对（N 次 streaming）；新实现改用一次 `list_keys("")` 拉全量 key 集 + `HashSet` 判存在性，hash 比对改为只校验 storage_key 是否符合 `{hash前2位}/{hash}.png` 格式。S3 后端下避免 N+1 次 head/get_object，大幅提速。`TextureErrorKind::Storage` 的 protocol_message 统一为 "Texture storage failed."，不再透传 endpoint/bucket 等内部细节（安全加固）。

- **textures property URL 优先级变化**：已上传材质的 URL 现在优先走对象存储 URL——配置 `yggdrasil_texture_public_base_url` 后路径形态从 `/textures/{hash}` 变为 `{base}/{storage_key}`，客户端 / 启动器缓存的旧 property 会自然刷新，skinDomains 已自动覆盖新 host。

- **base URL 校验收紧（breaking）**：`public_site_url`、`yggdrasil_public_base_url`、gravatar base URL、S3 endpoint 现在统一拒绝带 query 或 fragment 的 URL（此前 public_base_url 会静默忽略）。既有带 `?` / `#` 的配置在保存时会报校验错误。

- **gravatar base URL 空白回退默认值**：runtime 空白值现在回退 `https://www.gravatar.com/avatar`，此前只 trim 返回空串。

- **一致性检查失败摘要增强**：失败 summary 现在列出最多 5 条具体 issue（`missing object: texture #N, key K, expected hash H` / `hash/key mismatch: ...`），超出显示 "and N more"。

- **failed runtime task 健康状态回退**：`system_health` 为 None 时回退错误状态文案，不再显示空状态。

### Fixed

- **外部认证 provider 查询 N+1**：`external_auth_provider_repo` 新增 `find_by_ids`，`list_links_paginated` 由原 `find_all`（全表扫描）+ 内存过滤改为单次 `WHERE id IN (...)` 查询，provider 表较大时性能显著改善。

---

**统计数据**：
- 126 files changed, 8,042 insertions(+), 401 deletions(-)
- 3 commits（1 功能 + 1 重构 + 1 文档）
- 新增 1 个数据库迁移（`m20260618_000003`）

## [v0.1.0-alpha.4] - 2026-06-18

### Added

- **邮箱注册激活流程**：`POST /auth/register` 按 `auth_policy.register_activation_enabled` 分叉——开启且非首位用户时创建 `Active` 但 `email_verified_at` 为空的用户，事务内签发 `RegisterActivation` 校验 token 并 outbox 投递激活邮件，返回 `{ expires_in: 0, requires_activation: true }` 且不下发 cookie；首位用户（自动成为 Admin）与关闭激活的部署仍走旧即时登录路径。新增 `POST /auth/register/resend`（带 `register_activation_resend` 节流，响应不泄露账号是否存在），`GET /auth/contact-verification/confirm` 按 `VerificationPurpose` 分发：`RegisterActivation` 激活账号写 `UserConfirmRegistration` 审计并 302 到 `/login?contact_verification=register-activated`，`ContactChange` 提交 `pending_email`，`PasswordReset` 不在此消费。

- **密码重置与改密**：新增 `POST /auth/password/reset/request`（按 email 发 `PasswordReset` token，受 `auth_password_reset_request_cooldown` 节流，响应固定文案不泄露账号存在性）、`POST /auth/password/reset/confirm`（消费 token，token 过期返回 410，写 `UserConfirmPasswordReset`）、`PUT /auth/password`（已登录改密，需账号已验证邮箱、校验当前密码、禁止新旧相同，事务内 `update_password_in_connection` + `revoke_sessions_for_user` 并重发 token，逻辑集中在新模块 `auth_service/password_change`，审计 `UserChangePassword`）。配套前端 `/reset-password`、`/force-password-change` 路由与状态横幅。

- **用户邀请系统**：仅管理员可发起。新表 `user_invitations`（`token_hash` 唯一、`status` pending/accepted/expired/revoked、`invited_by` Cascade、`accepted_user_id` Set Null、四组索引），TTL 由新配置 `auth_user_invitation_ttl_secs`（默认 7 天）控制。管理端 `POST/GET /admin/users/invitations` 与 `POST /admin/users/invitations/{id}/revoke`，创建时事务内归一化邮箱 + 校验本地邮箱策略 + 生成 token + 吊销同邮箱旧 pending + outbox 投递邀请邮件，响应含 `invitation_url` 与 `mail_queued`；公开端 `GET /auth/invitations/{token}`（无需登录，返回 email / expires_at）、`POST /auth/invitations/{token}/accept`（无需登录，事务内校验 pending/未过期/邮箱策略/邮箱未占用，创建 `Active` 且邮箱已验证的普通用户，CAS `mark_accepted_if_pending` 防并发，审计 `UserRegister`，HTTP 201）。错误码 `AuthInvitationInvalid/Expired/Accepted/Revoked`。审计动作 `AdminCreateInvitation`/`AdminRevokeInvitation`，新增 `AuditEntityType::Invitation`。

- **邀请邮件模板**：新增 `MailTemplateCode::UserInvitation`（`user_invitation`），模板文件 `user_invitation.html` + `user_invitation.subject.txt`，占位符 `{{email}}`、`{{invitation_url}}`、`{{site_name}}`、`{{expires_in}}`；新增可配置项 `mail_template_user_invitation_subject`（String）与 `mail_template_user_invitation_html`（Multiline），管理后台邮件模板分组可编辑，过期时长用 `format_mail_duration_seconds` 渲染。

- **Contact verification token 基础设施**：新表 `contact_verification_tokens`（`channel` email / `purpose` register_activation|contact_change|password_reset / `token_hash` 唯一 / `consumed_at`），含 `idx_contact_verification_tokens_single_active` 表达式唯一索引（每用户每 channel+purpose 同时仅一个未消费 token，三库兼容写法）。Repository `contact_verification_token_repo` 提供 `create`/`find_by_token_hash`/`find_latest_active_for_user`/`delete_active_for_user`/`mark_consumed_if_unused`（CAS 防并发消费）/`delete_expired`。`VerificationChannel`、`VerificationPurpose` 落 `DeriveActiveEnum`。

- **邮箱修改流程**：`users` 表新增 `pending_email`（唯一索引）。`POST /auth/email/change` 校验当前账号已验证邮箱、新邮箱通过本地策略且未被占用，事务内写 `pending_email` + 签发 `ContactChange` token + outbox 投递确认邮件，审计 `UserRequestEmailChange`；`POST /auth/email/change/resend` 带 resend 节流，审计 `UserResendEmailChange`；在 `confirm` 端点完成验证后提交 `pending_email` 为正式 email 并清空，审计 `UserConfirmEmailChange`。

- **强制改密（must_change_password）**：`users` 表新增 `must_change_password`（独立迁移 `m20260618_000002`）。新模块 `auth_service/token_scope`：`must_change_password=true` 时签发的 token 带 `password_change` claim，请求仅放行 `(GET /auth/me, PUT /auth/password, POST /auth/logout)` 白名单，其余返回 `AuthPasswordChangeRequired`（错误码 `auth.password_change_required`）；`auth_service` 双向校验 claim 与 DB 状态一致。前端 `/force-password-change` 路由 + `AuthenticatedGate`/`GuestOnlyGate` 在检测到该标记时引导跳转。

- **管理员创建用户：生成密码 + 强制改密**：`POST /admin/users` 的 `CreateAdminUserReq.password` 改为 `Option<String>`（不传则后端生成临时密码并强制 `must_change_password=true`），username 校验改用 `validate_auth_username`（与普通注册一致的 4-16 位规则）。响应改为 `CreateAdminUserOutput { user, generated_password }`。审计 details 增加 `temporary_password_generated`。前端 `GeneratedPasswordDialog` 一次性展示明文临时密码（只读 + 复制，提示不再展示）。`UpdateAdminUserReq` 同步支持 `must_change_password` 与统一的 8-128 密码上下限。admin user 写路径从 `auth_service` 抽到新模块 `admin_user_service`，并保护 `id=1` 超管不可改 role/status。

- **用户删除（硬删 + 级联）**：`DELETE /admin/users/{id}` 调 `admin_user_service::delete_user`，`id=1` 超管禁止删除。级联清理顺序：删本地 avatar 文件 + 清字段 → 遍历该用户 minecraft profile 逐个 `delete_profile_for_user`（含解绑并清无引用 texture blob、撤销选中该 profile 的 yggdrasil token）→ 删全部衣柜材质（含 blob）→ 撤销所有浏览器 session → 撤销所有 launcher token → `users` 表删除（其余表由 FK `on_delete` 级联）。响应 `DeleteAdminUserOutput` 返回各级联清理计数。审计 `AdminDeleteUser`，前端 `audit.ts` 标为 `danger` tone。

- **Yggdrasil 默认皮肤**：`steve.png` / `alex.png` 经 `include_bytes!` 内嵌进二进制（`texture_service/default_skin`），`for_profile_uuid` 按 UUID 最低位奇偶返回 Alex（Slim）/ Steve（Default），解析失败回退 Steve。`texture_metadata_for_profile` 在无 skin binding 时自动追加默认皮肤（`source = Default`），`properties.rs::texture_property_value` 改为无条件推 textures property 保证协议层可见，`texture_by_hash` 在 DB 未命中时以内嵌默认皮肤兜底返回（200 + `image/png` + immutable ETag + 304 支持）。默认皮肤 SHA-256 常量由测试守护。

- **Minecraft Services 兼容层**：新增 Bearer token 鉴权、Mojang 风格 `{"path": "..."}` 错误体的兼容端点——`POST /minecraftservices/player/certificates`（即时生成 2048 位 RSA profile key，`expiresAt = now+48h`、`refreshedAfter = now+36h`，签名项用 dummy）、`GET /minecraftservices/privileges`（`permissive_privileges` 默认全开）、`GET /minecraftservices/player/attributes`、`GET /minecraftservices/privacy/blocklist`（空）、`GET /sessionserver/blockedservers`（404），未匹配路径统一 404。新增运行时配置开关 `yggdrasil_enable_profile_key`（默认 true）与 `yggdrasil_enable_mojang_anti_features`（默认 true）。

- **Yggdrasil metadata 扩展**：`YggdrasilMeta` 新增 `links: { homepage, register? }`（homepage 基于 public_site_url；register 仅当 `allow_user_registration` 时出现），`feature` 新增 `enable_profile_key`、`enable_mojang_anti_features`、`username_check`（固定 true）。

- **材质 source 字段 + ETag/条件请求**：`MinecraftTextureMetadata` 新增 `source`（`bound` / `default`）枚举。新模块 `api/cache` 提供 `weak_etag_for_*`、`request_etag_matches`（认弱/强 ETag、`*`、列表）、`conditional_bytes_response`（自动 ETag、命中 304）。前端静态资源、avatar、texture、默认皮肤全部接入 ETag + `If-None-Match` 304。

- **材质尺寸校验**：后端 `validate_texture_dimensions` 按 type 校验——skin 需 64×32 或 64×64 等比放大，cape 需 64×32 或 22×17（22×17 旧式 cape 仍自动 padding 到 64×32）。新增前端 `minecraftTextureValidation.ts` 上传前预校验（MIME/大小/PNG 签名/像素数/尺寸，镜像后端规则），`PublicYggdrasilConfig` 新增 `max_texture_upload_bytes` 与 `max_texture_pixels` 透传给前端预校验。

- **Profile / Wardrobe 搜索过滤**：`GET /profiles/minecraft` 新增 `query`（最多 64）走名字模糊匹配；`GET /wardrobe/textures` 新增 `keyword`（最多 96）与 `texture_type`，keyword 走 hash/mimetype 模糊 + 归一化后类型/模型名快捷匹配（输入 `skin`/`slim` 等触发对应列过滤）。query 解析错误经 `project_query_config` 转为 `RequestMalformed`，避免泄露 actix 原始错误体。

- **皮肤头像组件**：新增 `MinecraftSkinAvatar`（从 skin texture URL 用两个 8 倍放大 + 像素化的 `<img>` 叠加裁出头部 8×8 区域，失败回退 User 图标并防重复重试），用于 account profiles 与 admin 用户/Profile 详情页；`MinecraftPreview` 改为 `lazy` 加载（three/skinview3d 拆独立 vendor chunk），`MinecraftPreviewPanel` 提供 Suspense + Skeleton 占位。

- **公开法律页面**：新增 `/tos`、`/privacy` 路由与通用 `LegalPage`（含目录、Last updated 标签、中英 i18n `public.json.legal.*`），Footer 增加链接。

- **侧边栏折叠**：桌面端 shell 侧边栏支持折叠/展开并持久化到 localStorage，新增 `AnimatedCollapsible` 高度动画容器用于 filter toolbar 与子项。

- **前端基础设施**：新增 `lib/storage.ts`（统一 localStorage/sessionStorage JSON 访问 + SSR 守护）、`lib/validation.ts`（基于 `zod/v4` 的 username/email/password schema 集合）、`lib/contactVerificationRedirect.ts` / `passwordResetRedirect.ts`（URL 状态解析横幅）、`lib/user.ts`（`getUserDisplayName`）、`DateTimeText`（`<time dateTime title>` 包装的可访问时间组件，替换全站内联 `formatDateTime`）、`AuthFormPrimitives`（登录/初始化/重置/强制改密/邀请表单共享原子）、`GeneratedPasswordDialog`。

- **Yggdrasil API 文档**：新增 `developer-docs/{en,zh-CN}/yggdrasil-api.md`（完整协议实现指南：路由根、metadata、authserver/sessionserver/texture API、Minecraft Services 兼容层、wire 字段、错误形状、运行时配置、OpenAPI、测试边界），`docs/guide/profiles.md` 改为推荐 controlled rename API 并警告禁止直改数据库。

### Changed

- **密码长度上限收紧（breaking）**：`validate_password` 由 8-256 改为 8-128（前端 `passwordSchema` 同步），admin 创建/更新用户密码校验统一走 `validate_optional_auth_password`。

- **管理员创建用户响应结构（breaking）**：`POST /admin/users` 响应由 `AdminUserInfo` 改为 `CreateAdminUserOutput { user, generated_password }`，前端消费方需改读 `.user`。

- **邮箱统一小写（breaking）**：`normalize_email` 在注册、邀请、admin 创建用户、email change 等入口统一归一化为小写后再落库与查询。

- **Yggdrasil 认证要求已验证邮箱（breaking）**：`yggdrasil_service/auth::authenticate` 在密码校验前拒绝 `email_verified_at` 为空的账号（未激活账号无法走 Yggdrasil 登录），对外仍返回 `InvalidCredentials` 避免泄露状态。

- **移除粗粒度外部认证开关（breaking）**：移除运行时配置项 `external_auth_enabled`、`external_auth_auto_register` 及 `external_auth` 分类常量（i18n key 同步删除）。外部认证 provider 本身的管理（AdminExternalAuthPage、相关路由与 repo）仍保留可用，依赖这两个 key 的现有部署需迁移。

- **缓存策略统一**：`avatar_image_response` helper 删除，`AVATAR_CACHE_CONTROL`/`AVATAR_CONTENT_TYPE`/`TEXTURE_CACHE_CONTROL` 提升可见性，所有 avatar、静态资源、texture 路由改走 `conditional_bytes_response`。

- **公开 Yggdrasil 配置**：`PublicYggdrasilConfig` 新增 `max_texture_upload_bytes`、`max_texture_pixels`，前端 `frontendConfigStore` 同步暴露驱动预校验。

- **本地邮箱策略错误码**：allowlist/blocklist 拒绝改用带错误码的 `validation_error_code`（`AuthEmailNotAllowlisted`/`AuthEmailBlocked`），前端可针对性提示。

- **审计动作扩展**：新增 9 个审计动作（`user_confirm_registration`、`user_request_email_change`、`user_resend_email_change`、`user_confirm_email_change`、`user_request_password_reset`、`user_confirm_password_reset`、`admin_create_invitation`、`admin_revoke_invitation`、`admin_delete_user`）与 `Invitation` entity type。

- **注册端点响应类型**：前端 `authService.register` 由 `AuthTokenResponse` 改为 `RegisterResponse { expires_in, requires_activation }`，调用方需按 `requires_activation` 决定展示激活提示还是进工作台。

- **properties 构建**：`build_profile_properties` 不再判断 `textures.is_empty()`，无条件构建 textures property 以支持默认皮肤注入。

- **Admin settings / about 页面**：settings 页移除分类描述卡片与每个 group 标题旁的数量 Badge；about 页改链外部文档站、调整 brand mark 尺寸与资源链接图标。

### Fixed

- **错误响应一致性**：列表 query 解析错误统一经 `project_query_config` 转 `RequestMalformed`；本地邮箱策略拒绝改用带错误码响应，避免泄露 actix 原始错误体。

- **可访问性**：全站时间戳改用 `<time dateTime title>` 包装（`DateTimeText`），屏幕阅读器与浏览器可获取机器可读时间，可见文本仍按 i18n locale 格式化。

- **路由滚动行为**：`AppLayout` 路由切换（无 hash）自动滚顶，带 hash 锚点的链接保留位置。

- **认证链路日志**：`auth::check`/`auth::me` 新增 `tracing::debug!`，便于排查 token 链路。

### Removed

- 移除配置项 `external_auth_enabled`、`external_auth_auto_register` 与 `external_auth` 分类（含对应 i18n key）。
- 移除 `avatar_image_response` 内联 helper、全站内联 `formatDateTime` 调用（统一改 `DateTimeText`）。

---

**统计数据**：
- 258 files changed, 29,992 insertions(+), 5,818 deletions(-)
- 4 commits（4 功能）
- 新增 2 个数据库迁移（`m20260618_000001`、`m20260618_000002`），新表 `contact_verification_tokens`、`user_invitations`，新字段 `users.pending_email`、`users.must_change_password`

## [v0.1.0-alpha.3] - 2026-06-16

### Added

- **列表端点统一分页**：将 profiles、wardrobe、会话、passkey、外部认证 link / provider 等列表端点从裸数组改为 offset 分页响应。受影响端点返回 `OffsetPage<T>`（含 `items` / `limit` / `offset` / `total`）：`GET /profiles/minecraft`、`GET /wardrobe/textures`、`GET /auth/external-auth/providers`、`GET /auth/external-auth/links`、`GET /admin/users/{id}/minecraft-profiles`；auth_session / minecraft_texture / external_auth_identity / passkey 仓储新增 `list_by_user_paginated`，并补对应服务层分页包装。

- **账户区 API 与工作台**：新增 `/account` 路由组。`GET /account/overview` 返回当前用户的 profile 数量与最近 5 条活动（审计日志）；`GET /account/audit-logs` 提供当前用户审计日志的分页 + 过滤（action / entity_type / entity_id / 时间范围）+ 排序查询，user_id 边界在服务端强制，不被前端覆盖。前端配套 `accountService`、`AccountOverviewPage` 工作台与 `AccountAuditPage`（`/account/audit`），中英 i18n 同步。

- **前端导航与路由架构重构**：统一 shell —— `AccountShell` 与 `AdminShell` 合并为单一参数化 `AppShell`；路由守卫抽成独立组件 `AuthenticatedGate` / `GuestOnlyGate` / `AdminOnlyGate` / `InitGate`；用 `RouteAccessState` 取代静默 redirect，访问被拒时展示上下文提示而非无感跳转；所有路径集中到 `routePaths.ts` 并提供动态段助手。导航改为按账户 / 管理分区的 `ShellNavSection` 可折叠结构。主题切换改为双图标交叉淡入动画并补 `data-theme-surface`（AsterDrive 风格柔和过渡）；密码强度计改为红 / 琥珀 / 翠绿分档配色；移除 topbar 搜索栏并为大体积 chunk 配置 PWA precache 排除清单。

### Changed

- **路由与命名规范化（breaking）**：`/dashboard` → `/account`，`/dashboard/admin/*` → `/admin/*`；移除 `/auth`、`/dashboard/launcher`、legacy `/app/*` 等旧路由，不再保留自动重定向。页面命名统一：`ProfilesPage` → `MinecraftProfilesPage`、`WardrobePage` → `TextureWardrobePage` 等；通用组件从 `panel/` 命名空间迁到 `common/`；i18n 由 `dashboard.json` 拆出 `account.json`，并新增路由状态文案。

- **列表响应格式（breaking）**：上述列表端点响应从裸数组变为 `{ items, limit, offset, total }` 分页对象，第三方 / 自定义客户端需适配。

- **审计排序类型共享**：`AdminAuditLogSortBy` 重命名为 `AuditLogSortBy`，排序查询处理移入 `audit_service::filters`，用户与管理端共用同一套排序定义。

### Removed

- 移除面向开发者的旧概念页面：Yggdrasil 信息页、诊断面板（`ServiceDiagnosticsPanel` / `useServiceDiagnostics` / `diagnosticsService`）、API catalog（`EndpointCard` / `SectionTitle` / `AccessBadge`）、forge 引导（`FoundationSummary` / `ModuleRail`）、`ExternalAuthPage`、`AuthPage`、`AdminConfigPage`、`AdminYggdrasilPage`、`WorkbenchPage`，以及 `legacyRedirects`。

---

**统计数据**：
- 148 files changed, 6,840 insertions(+), 4,050 deletions(-)
- 2 commits（2 功能）
- 无新增数据库迁移

## [v0.1.0-alpha.2] - 2026-06-16

### Added

- **Profile 重命名与 token 临时失效**：用户与管理员均可重命名 Minecraft profile（用户端 `PUT /api/v1/profiles/minecraft/{uuid}/name`，管理端 `PUT /api/v1/admin/minecraft-profiles/{uuid}/name`）。重命名时绑定该 profile 的 Yggdrasil token 进入临时失效态——阻止 `validate` / `join`，但允许 `refresh`（清除失效并签发带新名字的新 token），强制启动器在游戏前拉取更新后的 profile 元数据。名称唯一性校验（拒绝重复、同名视为 no-op），新增 `m20260616_000001` 迁移给 `yggdrasil_tokens` 加 `temporarily_invalidated_at` 列，记录 `MinecraftProfileRename` 审计事件（旧名 / 新名 / 失效 token 数）；前端用户 profile 页与管理员 profile 详情页加重命名对话框，配套中英 i18n 与审计展示。

- **Yggdrasil 协议限流**：为 `authserver/authenticate` 与 `authserver/signout` 新增独立令牌桶限流（防暴力撞库）。基于 governor keyed 限流器，按规范化用户名（trim + 小写）分桶，`authenticate` 与 `signout` 各自独立桶互不影响；触发时返回 `429` + `Retry-After` 头，错误体遵循 authlib-injector 协议格式（`TooManyRequestsException`）。复用 `rate_limit.auth` 档位配置。

### Fixed

- **Yggdrasil 协议**：`uploadableTextures` profile property 此前硬编码 `signature: None`，违反 authlib-injector 规范。现在 `unsigned=false` 与 sessionserver `hasJoined` 服务端验证场景下，该 property 会与 textures property 一样经 RSA 私钥签名，服务端可完整验证全部 profile properties。

### Changed

- **限流默认开启**：`RateLimitConfig.enabled` 默认值由 `false` 改为 `true`，`config.example.toml` 同步。新部署默认对认证类请求启用限流；已有部署 `config.toml` 的显式值优先，不受影响。

- **文档**：修正 `clientToken` 在 `invalidate` 中的行为描述 —— invalidate 按 Yggdrasil 规范只校验 `accessToken`，`clientToken` 不参与吊销判定（端点行为未变，仅修正此前误导性文档，中英同步）。
- **文档**：`hasJoined` 与 `profile/{uuid}` 的签名表述由「textures property 签名」泛化为「profile properties 签名」，与新签名行为对齐（中英同步）。

---

**统计数据**：
- 64 files changed, 2,108 insertions(+), 50 deletions(-)
- 4 commits（3 功能 + 1 CI）
- 新增 1 个数据库迁移（`m20260616_000001`）

## [v0.1.0-alpha.1] - 2026-06-16

### Release Highlights

**AsterYggdrasil 第一个公开版本！** 自托管 Minecraft 皮肤站与 Yggdrasil 认证服务器，单二进制分发，Rust 编写，MIT 许可证，authlib-injector 全协议兼容。

- **完整 Yggdrasil 协议** — authserver（authenticate / refresh / validate / invalidate / signout）+ sessionserver（join / hasJoined / profile），RSA 4096 签名材质 properties
- **皮肤站与衣柜系统** — skin / cape 上传（1.8 + legacy 尺寸校验、PNG 净化）、SHA-256 去重、头像 WebP 生成、Profile 多材质槽位管理
- **多种登录方式** — 账号密码（argon2）+ Passkey / WebAuthn + 第三方（OIDC / OAuth2 / GitHub / Google / Microsoft / QQ）
- **多数据库支持** — SQLite / MySQL / PostgreSQL，SeaORM 迁移统一时间列
- **企业级基础设施** — 运行时热配置、Redis / 内存缓存、Prometheus 指标、审计日志、后台任务引擎、SMTP outbox 邮件
- **前端面板** — React 19 + Vite 8 + Tailwind 4，skinview3d 3D 预览，rust-embed 内嵌进单二进制

### Added

- **Yggdrasil 认证协议**
  - 完整实现 authlib-injector 协议：authserver（authenticate / refresh / validate / invalidate / signout）与 sessionserver（minecraft/join、minecraft/hasJoined、minecraft/profile/{uuid}、api/profiles/minecraft）
  - access token 以 SHA-256 哈希存储，支持 client token 比对、用户活跃 token 上限裁剪、过期 / 吊销清理
  - join 流程用 serverId SHA-256 做缓存键（共享缓存，TTL 30s），hasJoined 可选校验客户端 IP 防代理穿透
  - RSA 4096 + SHA-1 PKCS#1 v1.5 签名 textures property，私钥首启自动生成并持久化，无私钥时优雅降级
  - `/api/yggdrasil` metadata 端点返回 signaturePublickey / skinDomains / serverName / feature.nonEmailLogin
  - 材质 property 按 authlib-injector 规范 base64 JSON 序列化（含 timestamp / model），独立 YggdrasilError 错误映射层不污染全局 envelope

- **账户认证与会话**
  - `/auth/setup` 零用户引导创建首位管理员，`/auth/register` 普通注册（可运行时禁用），首个注册用户自动成为 Admin
  - 登录支持邮箱或用户名标识，argon2 密码校验，超级管理员（id=1）角色 / 状态不可被降级
  - JWT 双 token（HS256）：access 默认 15 分钟、refresh 默认 7 天，基于 auth_sessions 表轮换 jti 并检测重放
  - session_version 全量会话失效：改密 / 禁用用户 / revoke_all 立即作废所有现存 token
  - 会话列表、单会话撤销、撤销除当前外所有、过期会话后台清理，全部写审计

- **Passkey / WebAuthn 无密码登录**
  - 基于 webauthn-rs，强制 Discoverable Credential（resident_key=Required）+ user_verification=Required
  - 注册 / 登录两段式（challenge 写缓存 TTL 300s），支持 conditional UI（autofill）二次校验
  - Relying Party 由 public_site_url 推导 rp_id / rp_name，多 origin 白名单，localhost 允许 HTTP
  - 用户自助列出 / 重命名 / 删除 passkey，登录成功签发与密码登录相同的 JWT 双 token

- **第三方登录 / 外部认证**
  - 六种 provider：OIDC、通用 OAuth2、GitHub、Google、Microsoft、QQ，统一 trait + registry 注册派发
  - OIDC 走 openidconnect 4.0，支持 issuer 发现、PKCE、nonce 校验、ID Token claims
  - 登录 flow（state / nonce / pkce 持久化，TTL 5 分钟）支持自动开通用户与已验证邮箱自动绑定
  - 账号绑定 / 解绑（密码验证用恒定时间 argon2 + dummy hash 防枚举），邮箱域名白名单
  - provider 回调未带已验证邮箱时触发本地邮箱补验流程（TTL 30 分钟，幂等 confirm）

- **邮件系统**
  - lettre 0.11 SMTP（隐式 TLS 465 / STARTTLS / 明文），outbox 模式事务内只写表、后台批量 claim 投递
  - 阶梯退避重试（5 / 15 / 60 / 300 / 900 / 1800s，最多 6 次），stale 行多 worker 安全 claim
  - 七种内置模板（注册激活 / 邮箱变更确认 / 密码重置 / 重置通知 / 变更通知 / 邮箱补验 / 登录验证码），subject / html / text 三段式
  - 模板存 system_config 可运行时修改，投递成功 / 失败均写邮件审计，管理员可发测试邮件

- **材质 / 皮肤 / Profile / 衣柜**
  - skin + cape 上传，支持 default / slim model，multipart 流式落盘 + 实时超大小拒绝
  - image crate 解码后重写干净 RGBA8 PNG（防恶意元数据 / APNG），PNG bomb 像素数预检
  - 1.8（64x64）+ legacy（64x32）皮肤尺寸校验，legacy 22x17 cape 自动补齐到 64x32
  - SHA-256 内容指纹去重，引用计数删除（0 引用才删 blob），衣柜材质可绑定多 profile 复用
  - 头像支持 none / Gravatar / 本地上传，居中裁正方形生成 512 / 1024 WebP，版本化 + immutable 缓存
  - 维护工具：旧材质转衣柜、重复指纹合并、存储一致性巡检（缺失 / 不一致 / 孤儿 blob）

- **存储后端**
  - TextureStorage async trait 抽象（put / get_stream / delete / exists / metadata / list_keys）
  - LocalTextureStorage 本地文件系统实现，storage key 路径净化防目录穿越
  - S3 / minio 配置结构预留（显式拒绝初始化，接口契约与测试骨架就位）

- **数据库与迁移**
  - sea-orm-migration 组织 4 个迁移（foundation / Yggdrasil profiles / 材质 / Passkey）
  - 完整建模 18 张表，全部带外键级联与唯一索引
  - 多 DB 兼容：time.rs 统一时间列（MySQL datetime(6) / PG+SQLite timestamptz），迁移不写后端专属 SQL
  - Yggdrasil 域强约束：profile UUID / name 唯一、token 仅存哈希、ON DELETE SET NULL / CASCADE

- **后台任务引擎**
  - 持久化 background_tasks 表（kind / status / payload / result / steps / progress / attempt / lease）
  - lease-based 并发：processing_token CAS 认领 + 心跳续约 + lane 容量复核防超卖
  - 重试三档（Auto / Manual / Never），自动重试 5 / 15 / 60 / 300s 递增，优雅关闭释放回 Retry
  - 步骤级进度（TaskStepInfo），cleanup_expired 清理终态过期任务临时目录

- **审计日志**
  - 全异步 fire-and-forget：4096 缓冲 + 100 批量刷库，满则降级直写，不阻塞业务
  - 47 种 AuditAction × 14 种 EntityType，覆盖九大组（登录 / 配置 / 用户 / 管理 / 任务 / 邮件 / 外部认证 / Minecraft / Yggdrasil）
  - build_audit_presentation 生成 summary / target / detail 结构化消息供前端渲染
  - 运行时控制 recorded_actions + retention_days（默认 90）自动清理，管理端多维过滤分页

- **配置系统**
  - 静态 toml（data/config.toml，首启自动生成）+ ASTER\_\_SECTION\_\_KEY 环境变量覆盖 + 自动类型推断
  - 80+ 运行时配置持久化 system_config，ConfigDef 集中定义类型 / 默认 / requires_restart / is_sensitive，parking_lot::RwLock 内存热应用
  - normalize_system_value 做 trim / 类型 / 范围 / 跨字段校验（如 credentials=true 禁止 origins=*）
  - 路径沙箱（超 base_dir / SQLite URL 拒绝）、弃用键拒绝、Primary / Follower 节点模式

- **缓存**
  - 统一 CacheBackend trait + 三后端：memory（moka 64MiB + weigher + TTL）/ redis（ConnectionManager + 250ms 超时）/ Noop
  - set_bytes_if_absent 原子占位（ReservationSet + dashmap），once-only 抢占语义
  - Redis 故障熔断：5s 冷却期跳过 Redis 走内存，恢复只输出一次 transition 日志

- **监控指标**
  - metrics feature 下 Prometheus：HTTP 请求 / 耗时、DB 查询、认证事件、后台任务、pending 数等指标族
  - sysinfo 周期采集 RSS / CPU / uptime（primary 节点）
  - MetricsMiddleware 按 match_pattern 路由标签记录，关闭时短路跳过

- **运行时与日志**
  - tracing 结构化日志（text / json），级别 / 文件输出 / 按天轮转 / max_backups 可配
  - 优雅关停（SIGINT / SIGTERM）：后台任务（30s grace）→ audit flush → DB 关闭
  - panic hook 双通道记录，后台任务 catch_unwind 转 failed 结果
  - primary 启动 9+ 周期任务（mail / token / audit / task / texture 清理等），指数退避 + wakeup event + jitter
  - 可选 jemalloc 全局分配器（含 stats / profiling），默认 TrackingAlloc 统计堆峰值

- **HTTP 中间件**
  - 运行时 CORS（实时从 RuntimeConfig 构造策略，Vary 维护）
  - actix-governor 四档限流（auth / public / api / write），trusted_proxies CIDR 解析 XFF 取键，429 带 Retry-After
  - 安全响应头（X-Frame-Options / Referrer-Policy / X-Content-Type-Options）
  - Request-ID（UUID v4 + X-Request-ID 响应头 + info_span 关联日志）
  - CSRF 双提交（cookie vs X-CSRF-Token）+ Origin / Referer / Sec-Fetch-Site 来源校验
  - JWT cookie 优先 + Bearer 兜底，JwtAuth / RequireAdmin 中间件

- **错误处理**
  - 统一 AsterError + 稳定 AsterErrorCode（80+ snake_case 码，如 auth.credentials_failed / config.validation_failed）
  - Yggdrasil 协议端点走独立错误映射，不污染全局 envelope

- **管理后台 Admin API**
  - 用户管理（过滤 / 排序 / 分页 / CRUD / 头像 / 一键吊销全部会话）
  - Minecraft Profile 管理（查看 / 删除 / 按 hash 批量删材质）
  - 系统配置管理（列表 / 写入 / Schema / 模板变量元数据 / 动作如发测试邮件）
  - 审计日志查询、后台任务管理（重试 / 清理）、外部认证提供商 CRUD + 连接测试
  - 系统信息（版本 / 构建时间），Admin scope 强制 JWT + 管理员 + 可信代理限流

- **前端面板**
  - React 19 + TypeScript（tsgo 原生预览）+ Vite 8 + Tailwind CSS 4 + @base-ui/react（shadcn）
  - Zustand 5 状态、react-router-dom 7 路由、axios HTTP、vite-plugin-pwa 离线
  - skinview3d 3D 皮肤预览、react-image-crop 头像裁剪、i18next 中英双语
  - 页面：登录 / 初始化 / 外部认证回跳 / 个人设置 / Profile / 衣柜 / 工作台；管理端用户 / Profile / 配置 / 审计 / 任务 / 外部认证 / Yggdrasil 信息 / 关于
  - Vitest 单测 + Playwright E2E，openapi-typescript 反向生成 API 类型

- **API 文档**
  - utoipa 5 + utoipa-swagger-ui 9，debug + openapi feature 下挂载 Swagger UI 与 OpenAPI JSON
  - api-docs-macros 逐路由 path 注解，静态 openapi.json 生成 + 前端类型反向生成

- **测试套件**
  - Rust 集成测试 ~200+ 用例 / ~15000 行，覆盖认证（含 Passkey）/ OAuth2 / OIDC / Yggdrasil（47 用例）/ CORS / 缓存 / 配置 / 审计 / 管理任务 / 多数据库后端
  - 前端单测（stores / 页面 / i18n / CSS）+ Playwright E2E 全流程

- **部署与构建**
  - 多阶段 Dockerfile：Node 24 + Bun 构建前端，Rust 1 Alpine 构建后端（预编译依赖缓存层 + strip）
  - 最终基于 alpine:3.23，内置 SQLite，非 root（UID 10001）运行，内置 HEALTHCHECK
  - docker-compose 开箱即用（挂载 ./data），镜像 ghcr.io/astercommunity/asteryggdrasil
  - 前端 rust-embed 内嵌进二进制，支持 ./frontend-override 运行时覆盖，CSP / PWA / SPA fallback / 分级缓存
  - 文档站点中英双语（快速上手 / 配置 / 存储 / Profile / Yggdrasil API / 材质 / 启动器登录 / 审计任务 / Docker）

### Dependencies

- **Web**: actix-web 4.13, actix-governor 0.10, actix-multipart 0.7
- **ORM**: sea-orm 2.0.0-rc.40（SQLite / MySQL / PostgreSQL）+ sea-orm-migration
- **认证**: jsonwebtoken 10, argon2 0.5, webauthn-rs 0.6.1-dev, openidconnect 4.0
- **邮件**: lettre 0.11（rustls）
- **加密 / 签名**: rsa 0.10, sha1 0.11, sha2 0.11, md-5 0.11
- **缓存**: moka 0.12, redis 1.2
- **图像**: image 0.25（jpeg / png / gif / webp）
- **API 文档**: utoipa 5.5, utoipa-swagger-ui 9.0
- **运行时**: tokio 1, tracing 0.1, tracing-subscriber 0.3
- **分配器**: tikv-jemallocator 0.7（可选）
- **前端**: React 19, Vite 8, Tailwind CSS 4, @base-ui/react, Zustand 5, react-router-dom 7, skinview3d 3.4, axios, i18next 26

---

**统计数据**：
- 596 files changed, 130,592 insertions(+)
- 2 commits
- Rust ~55,500 行（src + migration + 宏），测试 ~15,300 行
- 前端 189 个 TS/TSX 文件
- Rust Edition 2024, MSRV 1.94.0

[Unreleased]: https://github.com/AsterCommunity/AsterYggdrasil/compare/v0.1.0-beta.2...HEAD
[v0.1.0-beta.2]: https://github.com/AsterCommunity/AsterYggdrasil/compare/v0.1.0-beta.1...v0.1.0-beta.2
[v0.1.0-beta.1]: https://github.com/AsterCommunity/AsterYggdrasil/compare/v0.1.0-alpha.6...v0.1.0-beta.1
[v0.1.0-alpha.6]: https://github.com/AsterCommunity/AsterYggdrasil/compare/v0.1.0-alpha.5...v0.1.0-alpha.6
[v0.1.0-alpha.5]: https://github.com/AsterCommunity/AsterYggdrasil/compare/v0.1.0-alpha.4...v0.1.0-alpha.5
[v0.1.0-alpha.4]: https://github.com/AsterCommunity/AsterYggdrasil/compare/v0.1.0-alpha.3...v0.1.0-alpha.4
[v0.1.0-alpha.3]: https://github.com/AsterCommunity/AsterYggdrasil/compare/v0.1.0-alpha.2...v0.1.0-alpha.3
[v0.1.0-alpha.2]: https://github.com/AsterCommunity/AsterYggdrasil/compare/v0.1.0-alpha.1...v0.1.0-alpha.2
[v0.1.0-alpha.1]: https://github.com/AsterCommunity/AsterYggdrasil/releases/tag/v0.1.0-alpha.1
