# 认证模型

## 身份链

每个请求按以下链路解析：

1. **JWT access token**（Forge `aster_forge_auth`）：claims 携带 `sub`（字符串化的 `users.id`）、`sid`（会话 id）、`session_version`（代际围栏）、`token_type`（access/refresh）、`restriction`（密码修改门）和 `jti`（仅 refresh）。
2. **`AuthenticatedClaims`**（`src/services/auth_service/tokens.rs`）：Forge claims 的产品视图——数值 `user_id`、`session_version`、`jti`、`password_change`、`token_type`。**角色和 operator scope 不进 token**；每请求从数据库现查，因此 scope 和 role 变更立即生效。
3. **数据库查找**：按 `sub` 查 `users.id`；`session_version` 与 `users.session_version` 比对；`restriction` 必须与 `users.must_change_password` 完全一致。

Refresh 轮换用 refresh `jti` 对照 `auth_sessions.current_refresh_jti`，记录前一个 jti（重放检测）并 bump `last_seen`。`session_version` bump 会使所有未决 token 失效（密码修改、管理员禁用、管理员 scope 变更）。

## 角色

`UserRole`（SeaORM active enum，`users.role`）：`Admin`、`Operator`、`User`。

- `Admin` —— 全部后台访问；受保护，其他管理员不可修改。
- `Operator` —— 后台访问限于被授予区域。
- `User` —— 玩家；仅 `/api/v1/account/*` 和 Yggdrasil 协议面。

## Operator 区域授权

Operator scope 授权以命名空间标识符存于 `user_operator_scopes`（每授权一行）：

```
com.astercosm.yggdrasil.permission.admin.{overview|users|profiles|texture_library|audit|tasks|settings|external_auth}
```

强制点是每个 admin 路由组上的 `RequireAdminOrScope`（`src/api/middleware/admin.rs`）：

```rust
user.role.is_admin()
    || (user.role == UserRole::Operator && user.operator_scopes.contains(&scope))
```

计划中的迁移（issue #13）：授权从裸区域名迁移为上面的完整命名空间 id，由 `PermissionRegistry` 承载（descriptor 优先，参照 AsterACME 的 `ProviderRegistry`），构造期校验 id，管理端从 descriptor 渲染未知条目。role/scope 变更 bump `session_version`，未决 token 立即失效。

descriptor 标签由后端持有。每个 descriptor 的 `label_i18n_key` 都必须在 `BUILTIN_PERMISSION_MESSAGES` 中有翻译（用 `permission_message!` 声明），且每个 locale 的 key 集合都必须与默认 `en` 一致，否则构造 registry 时直接导致启动失败。`GET /api/v1/permissions/localizations?locale=` 返回单个 locale 的翻译包，按精确匹配、父标签、`en` 依次解析，响应带强 ETag。面板把翻译包安装到 i18n 命名空间 `aster_permissions`，缺失时先回退到前端静态 key，再回退到 descriptor 的英文 `label`。该机制沿用 AsterDrive 存储连接器本地化的做法。

## 玩家能力封禁

`UserBanScope` 值是玩家能力标识符，存于带可选过期的 `user_ban` 行：

```
com.astercosm.yggdrasil.capability.yggdrasil.{access|join}
com.astercosm.yggdrasil.capability.profile.manage
com.astercosm.yggdrasil.capability.texture.upload
com.astercosm.yggdrasil.capability.texture_library.interact
```

`ban_service` 在能力使用点（Yggdrasil 端点、材质上传、档案管理、材质库）执行 deny 规则。封禁作用于玩家；后台访问由上面的授权管理——两个词汇表（`permission.admin.*` vs `capability.*`）从不相交。

## 密码处理

哈希与验证经 `aster_forge_auth::PasswordHashRuntime`（有上限的 argon2 worker pool），宿主在 `RuntimeConfig::AuthRuntimes`。登录遇到未知标识符时燃烧 runtime 的 dummy hash，使响应时序不暴露账号是否存在。`must_change_password` 映射为 token 上的 Forge `Restriction::MustChangePassword`，并在 `current_user` 中逐请求再校验。

## 按 IP 限流

静态配置 `rate_limit.auth` 档(默认:突发 5 次,每 2s 回填 1 次,即持续每分钟 30 次)是按客户端 IP 的令牌桶,以路由中间件形式安装(`api::middleware::rate_limit::IpRateLimits`,在 `AppState` 中只构建一次,所有 HTTP worker 共享配额)。客户端 IP 使用 Forge 的可信代理感知提取:只有直连对端位于 `network_trust.trusted_proxies` 内时才采信 `X-Forwarded-For`,否则以对端地址为键。它跟随 `rate_limit.enabled`;拒绝时返回 `429` 和 `Retry-After`。

- **站点(`/api/v1`),共享一个桶,API envelope(`rate_limited`)。** `auth/setup`、`auth/login`、`auth/register` 与 `auth/register/resend`、`auth/contact-verification/confirm`、`auth/password/reset/request` 与 `/confirm`、`PUT auth/password`(校验当前密码)、`auth/invitations/{token}` 与 `/accept`、`auth/email/change` 与 `/resend`、`auth/passkeys/login/start` 与 `/finish`,以及 `auth/external-auth` 下的 `email-verification/start` 与 `/confirm`、`password-link`、`{kind}/{provider}/start` 与 `/callback`。目前还没有 MFA 校验端点;落地时应接入此档。
- **Yggdrasil,阈值相同但桶独立,协议错误体(`TooManyRequestsException`)。** `authserver/authenticate` 与 `authserver/signout`,即两个接收密码的端点。
- **不受 `auth` 档限制。** Yggdrasil `refresh`、`validate`、`invalidate`:它们携带服务端签发的随机 access token,没有可猜测的内容,也不构成账号存在性探测;而启动器(HMCL、PCL)每次启动和切换账号都会调用 `validate`/`refresh`,常常一次处理多个账号,且多人可能共享 NAT 出口,在这里返回 `429` 会让持有有效会话的玩家无法启动游戏。站点 `auth/refresh`(随机 refresh token,access token 过期即调用,可能多个标签页同时触发)、`auth/logout`、`auth/check`、验证码策略与验证码签发(它们服务的登录本身已限流)、provider 列表,以及需要会话认证的管理类路由同样不走严格的 `auth` 档,而是使用下文较宽松的 `public` 或 `api` 档。
- **默认值与启动器。** token 类端点豁免后,启动器的日常流量不会触及此档;启动器只在玩家添加账号或 token 无法再刷新时才调用 `authenticate`。因此默认值保持不变:每个地址先允许 5 次快速尝试,之后每 2s 一次,高于单个用户或启动器的正常频率,又远低于口令猜测所需的速率。桶按地址而不是按玩家计数:同一 NAT 或运营商级 NAT 后的玩家共用一个桶。桶一次最多放行 `burst_size` 个请求,之后每 `seconds_per_request` 回填一个;按默认值(5、2s),假设这组请求开始时桶是满的、期间也没有该地址的其他请求,第 6 次登录只有在距前 5 次中第一次不到 2s、也就是第一次回填之前到达时才会收到 `429`;此后每 2s 再放行一个。若该地址之前已有请求,桶未回满,第 6 次请求在 2s 之后仍可能被拒绝。大量玩家共享出口地址的站点(学校、局域网活动、网吧)应调大 `rate_limit.auth.burst_size`。某一档配置只写一个字段时,另一个字段取该档自己的默认值。部署在反向代理之后时必须把代理加入 `network_trust.trusted_proxies`,否则所有玩家会共用代理地址的桶。

## 其他按 IP 限流档

同一个 `IpRateLimits` 还持有另外三档,每档按客户端 IP 一个桶,由该档全部路由共享,与其他档互不影响。每条路由最多属于一档,且限流先于认证(`JwtAuth` 或 handler 中的 `current_user`)执行,超限客户端在凭据被检查之前就被拒绝。

- **`rate_limit.public`(默认突发 30,每秒一次),API envelope。** 站点匿名读取:`texture-library/tags`、`texture-library/textures` 与 `/textures/{id}`、`public/frontend-config`、`auth/check`、`auth/captcha/policy` 与 `POST auth/captcha`,以及 `auth/external-auth/providers` 与 `/{kind}/providers`。
- **`rate_limit.api`(默认突发 120,每秒一次),API envelope。** `/admin` 之外需要会话认证的站点 API:`account/*`、`permissions/*`、`profiles/*`、`wardrobe/*`、`texture-library/textures/{id}/copy` 与 `/reports`、`auth/me`、`auth/refresh`、`auth/logout`、`auth/profile/*`、`auth/sessions/*`、Passkey 列表/注册/改名/删除,以及 `auth/external-auth/links/*`。
- **Yggdrasil 材质 API,`rate_limit.api` 阈值、独立的桶、协议错误体。** `PUT`/`DELETE /api/user/profile/{uuid}/{texture_type}`:启动器只在玩家更换皮肤或披风时调用,上传需要解码并存储图片。
- **`rate_limit.write`。** 管理 API(`/api/v1/admin/*`)。
- **不限流。** Yggdrasil 其余端点(metadata、sessionserver `join`/`hasJoined`/`profile`、批量名称查询、`minecraftservices`、`blockedservers`、材质字节):游戏客户端、启动器和游戏服务器在每次启动、进服和渲染玩家时调用,一个游戏服务器会从同一地址解析每个进服玩家和每个可见皮肤,任何按单人设计的按 IP 配额都会拒绝正常游戏。生成的材质预览(`/api/v1/texture-previews/*`)是内容寻址图片,材质库和衣柜网格会批量请求(一页的数量就超过 `public` 突发值);浏览器按 `ETag` 重新验证,未命中时的渲染开销由去重的预览任务队列约束,而不是请求速率。

## 登录失败退避

`POST /api/v1/auth/login` 与 Yggdrasil `authserver/authenticate` 的密码登录共享按标识符计数的失败退避(`services::auth::login_backoff`,对齐 AsterDrive WebDAV 模式):15 分钟内第 3 次失败起,后续尝试被拒绝 2s,每次失败翻倍,上限 60s。状态存放在共享缓存(标识符规范化后哈希作键;Redis 下全集群生效),跟随静态开关 `rate_limit.enabled`,noop 缓存下不生效。

- **顺序。** Web 登录:IP 限流(路由中间件)→ 验证码 → 退避 → 凭据校验。Yggdrasil `authenticate`:IP 限流(路由中间件)→ 按用户名的令牌桶 → 请求校验 → 退避 → 凭据校验。被 IP 限流拒绝的请求到不了验证码和退避,既不计为失败,也不会延长退避。验证码在退避之前:启用登录验证码时,未通过验证码的请求既不能推高也不能探测账号的退避状态,想让真实用户持续处于退避,每次尝试都要解一个验证码。验证码关闭(默认)以及 Yggdrasil 端点上,攻击者维持退避的成本只受 IP 与按用户名令牌桶限制;60s 上限保证每次失败尝试最多让账号主人多等一分钟。
- **不泄露账号存在性。** 键是提交的标识符本身而非解析出的账号,未知标识符与密码错误同样计数,已存在与不存在账号的状态码、响应体和 `Retry-After` 序列完全一致;被拦截的尝试对两者都在任何查询或 Argon2 计算之前返回。Yggdrasil `authenticate` 也改为先校验密码(未知标识符则燃烧 dummy hash)再看账号状态,禁用、待激活、被封禁账号与密码错误耗时一致。代价:同一账号的用户名与邮箱分开计数——合并计数会暴露邮箱与用户名的对应关系。
- **只统计猜测。** 只记录未知标识符和密码错误;密码正确时先清零再执行账号策略检查,禁用、待激活或被封禁的账号主人照旧被拒绝,但不会被推入一个在重新启用后仍未过期的退避。
- **单次延迟有上限,但挡不住持续拒绝。** 被拦截的尝试不计数也不延长退避,退避上限 60s,失败槽位 15 分钟后自行过期,登录成功即清零,因此每次失败尝试最多让真实用户多等一分钟。但攻击者若在每次退避结束时再失败一次(约每分钟一个请求),就能让该标识符一直处于退避;Web 登录开启验证码可抬高成本,Yggdrasil `authenticate` 前有 IP 与按用户名的令牌桶。改为按「标识符 + 来源」退避或豁免最近认证过的来源可以消除这一点,但会削弱对口令喷洒的防护,属于单独的决策。
- **响应。** Web API 与 IP 限流一致(`429`、`rate_limited`、`Retry-After`);Yggdrasil 与其按用户名限流一致(`429 TooManyRequestsException`、`Retry-After`)。

## 外部认证恢复流程

外部登录无法直接对应到账号时(没有可用的邮箱声明,或未开启自动绑定/自动开户),会进入恢复流程:验证一个邮箱,或用已有账号的密码绑定。代码:`src/services/auth/external/{binding,verification,password_link}.rs`。

- **浏览器绑定。** 回调响应设置 `aster_external_recovery_<flow token 哈希>`(HttpOnly;`SameSite=Lax`,让邮件链接的顶层跳转能带上它;Secure 跟随 `auth_cookie_secure`;路径 `/api/v1/auth/external-auth`;30 分钟),值是随机证明;流程行只保存 `browser_binding_hash`。发起、确认和密码绑定都以常量时间比较证明的哈希。没有绑定的行(迁移 `m20261208_000010` 之前创建的)一律拒绝。
- **发起验证** 对提供方域名策略允许的任何地址给出相同回答,账号状态和注册开关在确认时处理。发信量:向某地址发信后,在 `auth_contact_verification_resend_cooldown_secs` 内再次向该地址发信会被静默跳过,同一外部身份在此期间再次请求得到 `429`。这些检查读取之前的请求,没有串行化,同时到达的请求可能各发一次;按 IP 的 `auth` 限流档限制这种突发。
- **确认** 时若邮箱没有账号,在同一事务中消费流程,锁定提供方(仍已启用、域名仍允许)后开户。若邮箱属于已有账号则不绑定:流程换发新的 flow token(证明不变),面板显示 `external_auth=link_pending`,只有密码绑定能完成它。
- **密码绑定** 先校验密码,再在一个事务中锁定账号(状态、已验证邮箱和 `session_version` 未变)、流程(未消费、未过期、绑定相同)和提供方(已启用、域名允许),检查已确认的邮箱仍属于该账号、身份不归其他账号所有,然后绑定、用条件更新消费流程并写入会话。重放或并发的第二次完成会失败并回滚。Passkey 登录不会完成待绑定流程:它不携带流程,绑定 Cookie 也只作用于外部认证路由。

## 协议凭据

Yggdrasil token 是独立凭据族（`yggdrasil_token` 表、sha256 哈希的 access token、`selected_profile` 绑定）。它与站点 JWT 会话相互独立，由档案删除、管理员删号、封禁（`yggdrasil_access`）以及 `invalidate`/`signout` 吊销。
