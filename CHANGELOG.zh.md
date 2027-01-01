# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- **玩家名规则** — 管理员可通过 `yggdrasil_profile_name_policy` 设置玩家名正则，默认值为 `[A-Za-z0-9_]{3,16}`。服务器保存前会清理和归一化名字，并根据允许的字符范围决定是否启用 authlib-injector 的用户名检查。 (#325)

## [v0.1.0-beta.6] - 2026-12-30

### Added

- **材质审核证据不随删除消失，举报跟随内容**——审核轮次与材质举报现在保存内容 hash、所有者与关键元数据快照（`texture_hash`、`texture_owner_user_id`、`texture_type`、`texture_model`、`texture_display_name`），不再随材质资产级联删除；硬删除仍在最后一个引用消失后释放存储 blob，但存在 pending 举报时会保留该内容的 blob 与预览，直到该内容最后一条 pending 举报处理完成，确保管理端仍能查看被举报图片。举报生命周期改为显式状态机（`Absent`/`Pending`/`Accepted`/`Rejected`，事件 `File`/`Accept`/`Reject`/`Inherit`），pending 举报会在同所有者重新上传相同 hash（原资产已删除时）或同一资产重新提交审核时跟随内容（仍指向同 hash 另一存活资产的举报留在原资产上），已处理举报保持历史记录。举报响应新增 `texture_snapshot`（含管理端证据 `image_url`），管理端举报队列在材质不存在时展示该快照与保留的图片。(#114)
- **通过 HTML meta 配置运行时后端端点** —— 构建后的应用在页面加载时解析后端 API 根地址（`asteryggdrasil-api-base-url`，默认 `/api/v1`）与站点根地址（`asteryggdrasil-root-base-url`，默认同源），同一份构建只需修改 HTML meta 标签即可指向另一个后端，无需重新构建：优先级为 meta > `VITE_API_BASE_URL` / `VITE_ROOT_BASE_URL` > 默认值。取值必须是绝对 `http(s)` URL 或以单个 `/` 开头的根相对路径；占位符（`%ASTERYGGDRASIL_*%`）、空内容、无效值、协议相对 URL 以及带凭据、query 或 fragment 的值会被忽略并回退到下一来源，末尾斜杠会被归一化。解析后的端点驱动 axios 的 versioned/root 客户端、头像 URL、Yggdrasil metadata/session/texture 路径（现在在配置的站点根下包含 `/api/yggdrasil`），以及根相对的材质图片与预览 URL。自定义前端参考文档与新增的“前端部署到 CDN”指南记录了 meta 名称、优先级、CORS/凭据/Cookie/CSRF 与 CSP/PWA 要求，并明确跨源时带 cookie 的写请求与会话刷新仍需同源 `/api` 代理，直到后端向其他源提供 CSRF token 交接。过时未用的 CSRF 回退 meta 标签已移除。(#371)
- **管理端 Minecraft 玩家身份列表** —— 拥有 `profiles` scope 的管理员与操作员新增可分页、可搜索的玩家身份列表页（`/app/admin/minecraft-profiles`），补全拥有者信息并链接到身份详情页。共享的 `UserIdentity` 组件（圆形头像、显示名、`@username · #id`）现在用于材质上传者、Minecraft 身份拥有者和审计操作者，按唯一用户 id 经 `useAdminUsersByIds` 补全头像与显示名；没有 `users` scope 的操作员回退到头像首字母与 id 标签。(#380)
- **`/auth/me` 返回账户配额** —— `GET /api/v1/auth/me` 新增 `quotas`（`UserQuotaInfo`：`max_profiles`、`max_textures`、`used_profiles`、`used_textures`、`remaining_profiles`、`remaining_textures`），沿用档案与材质配额闸门使用的同一套计数；上限 `0` 表示不限制，对应的 `remaining_*` 为 `null`。面板在创建玩家身份表单里显示剩余身份配额，在共享上传对话框里显示材质配额，配额为零时阻止创建、上传与公共材质库复制。schema 与生成的 SDK 包含新结构。(#369)
- **官方 Grafana dashboard 与产品指标覆盖** — 仓库新增 `docs/public/grafana/asteryggdrasil-overview.json`（Aster Metrics v1），覆盖 Yggdrasil 协议流量与延迟、安全事件（登录/刷新、CAPTCHA、限流决策、能力 ban）、材质存储与一致性、运行时任务/邮件/审计/数据库/缓存以及集群就绪与配置同步；监控文档补充 Prometheus 抓取配置、最小 Prometheus + Grafana Compose 示例和导入步骤。产品指标与 Forge 基础设施指标注册在同一实例级 provider 上（`aster_yggdrasil_*`）：协议动作结果、CAPTCHA 事件、ban 拒绝、材质存储操作与耗时、进程内缓存查找、计划任务运行/耗时/目录状态、存储一致性检查与材质清理计数、邮件 outbox 积压、审计写入器积压/落库/拒绝快照，以及外部调用耗时（SMTP、outbox 投递、外部登录交换、会话转发查询）。`aster_role` 现在携带进程服务角色（`all` / `api` / `worker`）而不再是固定值 `server`，维护采样器每 30 秒发布一次数据库连接池快照。(#360)
- **Kubernetes 部署交付物** — 新增 `deploy/helm/asteryggdrasil/` Helm Chart 与 `deploy/kubernetes/` Kustomize manifests，覆盖 cluster profile 多副本部署：单 `serve all` Deployment 或 API / worker 拆分 Deployment、HPA、PDB、Ingress、只限制入站的 NetworkPolicy、非 root UID 10001 + 只读根文件系统、preStop 摘流量排空，以及通过 values/Secret 声明外部 PostgreSQL/MySQL、Redis（cache 与 config-sync）和 S3/MinIO 端点，不内嵌任何有状态依赖。模板拒绝覆盖 Chart 管理/敏感环境变量及其别名、非法 PDB、非法对象存储设置和缺少镜像 tag/digest。新增中英文 `deploy/kubernetes.md` 文档、Kubernetes CI workflow（helm lint/template、kustomize 和 kubeconform 校验）、`scripts/test-role-manifests.py`、`scripts/smoke-role-runtime.py`，并把 Chart `appVersion`、镜像 tag 和生产 overlay tag 纳入 release 版本守卫。(#361)

### Changed

- **用户侧能力封禁状态改到概览 Hero 与账户与安全页** —— 生效中的能力封禁不再占用概览页顶部独立提示卡，而是并入个人概览 Hero：受限摘要放在欢迎语下方，每条生效封禁（范围标签、原因、开始/结束时间）列在右侧面板。账户与安全页在安全摘要卡下方新增能力状态卡，展示生效封禁或正常状态，并带加载骨架与读取失败时的不可用提示。
- **破坏性：能力封禁原因简化** —— 管理端创建/更新请求、管理端与用户自查响应、审计详情和 `user_bans` 表移除 `public_reason`；`reason` 现在是唯一对用户可见的封禁原因，长度上限从 128 放宽到 1000 字符，`admin_note` 仍仅管理员可见。迁移 `m20261230_000003_user_ban_reason_text` 删除 `public_reason` 并把 `reason` 扩到 1000 字符（不可逆）。封禁弹窗只保留原因和管理备注，用户端直接展示 `reason`。
- **破坏性：profile 行不再保存材质上传元数据** —— `minecraft_profiles.texture_model` 与 `minecraft_profiles.uploadable_textures` 从表、实体和管理端 profile API 中移除。Yggdrasil `uploadableTextures` 与材质上传校验现在实时读取全局 `yggdrasil_allow_skin_upload` / `yggdrasil_allow_cape_upload` 开关，profile properties 缓存指纹包含这两个开关，切换后已有 profile 立即生效。迁移 `m20261230_000004_drop_profile_texture_model` 删除两列（可按旧默认值恢复）。管理端玩家身份列表移除皮肤模型和可上传材质列，并新增操作列。
- **管理端列表操作列统一** —— 用户组列表改用与用户列表一致的图标操作按钮加 tooltip，Minecraft 玩家身份列表新增同样的右对齐操作列打开详情。材质库的快速操作保留带文字按钮，因为这些操作没有可互换的图标。
- **前端测试体系加固** —— 面板补齐管理端、账户、认证、公共页、外壳、路由、hook、service 与 store 的单元与组件边界测试，并新增覆盖公共材质库、账户设置、管理流程与路由守卫的 Playwright e2e 用例：语句覆盖率 77.85% → 92.72%，分支 73.23% → 87.77%，函数 73.66% → 91.86%，行 79.23% → 94.14%（227 个文件 / 1784 个用例）。协议路由守卫的 allowlist 明确登记 Yggdrasil 协议客户端及其 URL 构造测试，面板测试夹具改用站点路由。(#390)
- **公开页与登录页首屏不再等待启动请求** —— 应用级的配置、主题、初始化状态与认证引导从模块顶层移入渲染后 effect，公开首页与未登录的认证入口路由首屏不再等待 `/auth/me` 或被 `/auth/check` 阻塞；依赖会话的路由（受保护页与外部登录绑定页）在进入时自行补全状态，`InitializedGate` 改为异步检查初始化状态，而不是占住首屏。入口静态依赖图不再包含延后加载的配置、主题、公共外壳、错误页与应用外壳模块；`index.html` 按主题预加载对应的 wordmark（模板渲染时丢弃空的 preload 标签），启动审计预算收紧到入口 20/7 KiB、登录 12/5 KiB，并移除未使用的 `asteryggdrasil-version` meta 标签及 `%ASTERYGGDRASIL_VERSION%` 替换。入口 chunk 从 37.60 KiB 原始 / 10.56 KiB gzip 降到 16.78 KiB 原始 / 5.27 KiB gzip（静态依赖图 38 → 26 个文件）。(#376)
- **前端统一的防抖、请求取消与资源缓存** —— 前端读取路径现在走统一请求层：共享防抖工具（`createDebouncedTask`、`useDebouncedValue`、`useDebouncedQueryDraft`）取代各页面自带的定时器；`AbortSignal` 贯穿 service 读取，被新请求覆盖或组件卸载后的请求会被取消，取消不再触发 toast 或重试；`ResourceCache` / `useResourceQuery` 层为账户、玩家身份、材质衣柜、公共材质库、管理端列表与详情、lookup、标签和配置读取提供 TTL、LRU 容量上限、并发 in-flight 请求合并、消费者级取消、强制刷新和精准失效。认证与外部登录缓存迁移到按会话隔离的内存缓存，变更后精准失效，旧的 `ttlPromiseCache` 已删除。(#367)
- **`cors_allowed_origins` 改为 JSON 数组** —— CORS 来源设置现在是 JSON 字符串数组（`value_type = "string_array"`）：`["*"]` 表示全部来源，`[]` 表示不信任任何来源；除 `http(s)` origin 外还接受浏览器扩展 origin（`chrome-extension://`、`moz-extension://`、`safari-web-extension://`），通配符与具体 origin 混用或与凭据同时使用会被拒绝。新迁移 `m20261230_000001_cors_origins_array` 把存储的逗号分隔列表转换为数组（逐项去空白、丢弃空项；空值变成 `[]`；已是 JSON 数组或键不存在时保持不变）并更新值类型；迁移不可逆（down 直接拒绝，请恢复升级前的备份）。文档与设置说明同步为新形态。(#382)
- **管理端、设置页与公共材质库细化** —— 管理端详情页、用户与详情弹窗、展开/弹窗生命周期与设置控件做了打磨（审计动作改用分组的 Drive 风格选择器，支持全选/清空），修复操作员 scope 的路由守卫和管理端用户菜单项（包括管理面板标签），管理端总览趋势图不再裁切 Y 轴标签，公开材质详情页去掉重复页头与次级元数据，被裁切的输入框焦点环通过共享 `focus-ring-space` 工具类修复，重复的 `FormField` 组件合并到 `FormControls`。(#382)
- **结构化的请求与生命周期日志** —— 每个 `/api/` 请求（包括失败、未匹配路由、CORS 预检与被 CORS 拒绝的请求）现在恰好输出一条 `debug` 级别的 `request finished` 事件，携带 `request_id`、方法、匹配的路由模板（绝不记录原始 path 或 query）、状态码、耗时、认证后的 `user_id` 与错误码；63 处 handler 手写的 `request received/completed` 日志被删除，各服务域与后台/定时任务补齐生命周期事件（started/attempt failed/completed/stopped，入队 record_inserted/commit/wake）。中英文日志契约文档记录了事件字段、错误码取值与排除路径，`check-log-events.py` 在 CI 守卫事件形态与中间件顺序。(#379)
- **管理后台重设计** —— 管理后台现在使用无边框表面、扁平外壳、分组的侧边导航（Access / Content / System）与纯 token 样式，设计 token baseline 清零，并重建了管理端总览。管理交互统一为点击行编辑、页头筛选工具栏、共享操作 tooltip 与表格横向滚动；邀请入口移到用户下；详情与编辑页统一使用左上角返回导航；外部登录的创建与编辑从弹窗改为独立路由（`/app/admin/external-auth/new` 与 `/app/admin/external-auth/:providerId`）；材质上传的类型切换加入动画。(#380)
- **细粒度 API 错误码** —— 项目 API 现在回答具体稳定的错误码而不是粗粒度的码：DTO 校验规则各自携带错误码（`validation.field_required`、`validation.query_too_long`、`validation.cursor_invalid`、`auth.username_invalid`、`auth.email_invalid` 以及各领域规则；多字段混合失败仍回落到 `bad_request`），既有但此前未接线的 `config.*`、`task.*`、`texture_library.*`、`user_ban.*`、`user_group.*`、`permission.not_admin_area` 与 `minecraft_texture.invalid_dimensions` 错误码现在会被发出，此前使用通用 `validation_error` / `record_not_found` / `auth_forbidden` 的站点现在回答 `auth.*`、`user.*`、`user_invitation.*`、`passkey.*`、`external_auth.*`、`mail.*`、`minecraft_profile.*`、`minecraft_texture.*`、`wardrobe.*`、`texture_library.*`、`texture_report.*` 以及新的 `session_forward.*` 错误码。`validation.failed` 已移除（破坏性；`bad_request` 仍是通用回退）。遮蔽具体服务错误码的重复 DTO 校验器（封禁、用户组、材质标签、审核备注、举报消息）被删除，由服务规则独自负责检查。登录凭据失败故意保留通用 `auth.credentials_failed`，所有权拒绝保留 `forbidden`（防枚举）。CORS 策略/响应错误现在回答 500 而不是 400。OpenAPI schema、生成的 TypeScript SDK 以及两侧前端错误文案都覆盖了每个错误码（删除未使用的通用翻译）。(#366)
- **认证流程页面共用登录布局；上传自动识别材质类型** —— 初始化、重置密码、邀请、外部登录绑定/确认邮箱、激活、强制改密与访问审查页面现在共用登录页的分栏布局、hero 与页脚；认证表单的状态提示重新可见（确认邮箱的确认/粘贴/重新开始，改邮箱确认），外部登录发送邮件成功后返回登录页并弹出成功 toast，管理端外壳的 `main` 成为唯一滚动容器并在导航时重置滚动，材质衣柜网格在任意视口下至少保持两列，衣柜与玩家身份弹窗共用的上传流程自动识别皮肤与披风（兼容 22x17 比例及更宽的 64x32 披风布局）以及手臂模型。(#374)
- **发布二进制改为归档包** —— 发布工作流现在与 AsterDrive 一致，Linux 与 macOS 发布 `.tar.gz`，Windows 发布 `.zip`，不再上传裸可执行文件；`checksums.txt` 与其 cosign 签名覆盖归档包，未产出归档时上传直接失败，发布说明的下载表格链接归档包并附解压步骤。目标平台、feature、二进制命名与 draft/prerelease 流程不变。(#368)
- **Passkey 登录以 passkey 本身为准** —— 登录表单的标识符不再参与 passkey 登录。`POST /api/v1/auth/passkeys/login/start` 不再在 `PasskeyLoginStartReq` 中接受 `identifier` 字段（破坏性：已从 OpenAPI schema 和生成的 SDK 中移除），完成步骤也不再拿它与账号比对；账号由 passkey 的 user handle 和凭据决定，与 AsterDrive 以及 GitHub、Google 的 passkey 优先模型一致。表单里填着另一个用户名或邮箱不再把有效的 passkey 变成 `401 auth.credentials_failed`，登录页的 passkey 登录发送空请求体。(#372)
- **Personal Space 前端重建与公开入口** —— 面板按 Personal Space 设计体系重建：天空蓝/深夜星空双主题（默认浅色，浅色/深色/跟随系统）落在语义 token 上并接入只允许收缩的设计 token 守卫，无边框 D9 表面，重建总览（问候 hero、身份、快速开始、最近外观、帮助）、玩家身份、材质衣柜（右键菜单、绑定弹窗预览、筛选与分页对齐）、账户与安全页（安全状况卡、滑动 Tab）、新的帮助页（`/app/account/help`：启动器接入、常见问题、玩家文档）、共享筛选弹窗与列表分页；导航拆成工作区/个人分组并在侧栏提供账户/管理区域切换，精简后的顶栏只保留侧栏开关与用户菜单（主题、语言、账户与安全）。公开入口同样重建：六区块首页、登录/注册/邀请共享的认证外壳、统一的公共材质库与详情页、落地页一侧的新法务页以及重做的错误页。玩家身份详情现在提供复制 UUID 按钮和皮肤/披风槽位条目，材质弹窗有皮肤/披风标签、可绑定现有材质的衣柜选择器和只添加到衣柜的上传，上传时会自动识别皮肤手臂模型并显示缩略图预览。skinview3d 依赖与 `StaticSkinPreview` 已移除，内置渲染器落地前 `MinecraftPreview` 先回退为 2D 材质舞台。中英文术语统一为玩家身份、材质衣柜、账户与安全、个人空间，管理端关于页与文档链接指向 yggdrasil.docs.astercosm.com，内置落地页接受 `/tos` 与 `/privacy`。(#369)
- **破坏性：法务页迁移到 `/tos` 与 `/privacy`** —— 法务页从 `/app/tos` 与 `/app/privacy` 移到落地页一侧的 `/tos` 与 `/privacy`，默认 `builtin` 落地页与公共材质库一起提供这两个页面，旧地址按设计不设重定向。使用目录或重定向自定义落地页的站点需要自行提供或重定向这两个路径。(#369)
- **authlib-injector 元数据身份** —— `meta.implementationVersion` 现在是固定的实现标识 `1.0.0`，不再是 `CARGO_PKG_VERSION`，未认证调用者因此无法再借此指纹识别运行中的发布版本。`meta.implementationName` 来自新的运行时设置 `yggdrasil_implementation_name`（默认 `AsterYggdrasil`，位于 `yggdrasil.metadata` 分类，带管理端表单标签与描述）；省略该项的部署看到的值与之前相同。中英文开发者文档与文档站现在把 `implementationVersion` 描述为固定值而不是服务版本，并记录了新设置。(#363)
- **破坏性：管理端外部登录 provider 响应不再返回脱敏的 `client_secret` 字段** —— `GET`/`POST`/`PATCH` 管理端 provider 响应不再携带 `client_secret`（此前只要存有密钥就返回 `***REDACTED***` 占位符），请改读 `client_secret_configured`。更新输入保持明确契约：提供值会替换已存密钥，`null` 或空白值会清除，省略字段则保留。旧的占位符不再有任何特殊含义：真实密钥恰好是 `***REDACTED***` 的 provider 会和普通值一样存储与使用。OpenAPI 文档与前端 SDK 已重新生成，面板不再在更新和连通性测试请求里剥掉该占位符。(#381)

### Fixed

- **管理端用户详情区块保持垂直间距** —— 详情右栏从 `space-y-8` 改为 flex gap，避免 fieldset 的 `m-0` 重置把能力封禁和 Minecraft 资产区块之间的间距取消。
- **管理端详情页的进入动画只在打开页面时播放** —— 在 `/app/admin/users/:id` 保存资料或注销会话，以及刷新 `/app/admin/texture-library/:textureId` 时，不再重新挂载已显示的区块并重播进入动画；原地刷新会保留当前内容，材质详情刷新失败时也保留已加载的详情，不再退回到“不可用”状态。
- **验证码预览首帧进入加载状态** —— `CaptchaPreviewPanel` 不再在挂载 effect 发起请求前的首帧渲染“验证码不可用”兜底；初始状态改为加载中，请求完成前始终显示骨架。 (#392)
- **外部登录绑定列表使用安全归一化后的 provider 图标** —— 账户安全区现在通过共享的 `normalizeExternalAuthIconUrl` 校验 `provider_icon_url`，URL 非法或图片加载失败时回退到 provider kind 默认图标，与登录页和管理端保持一致。 (#392)
- **带方括号的 IPv6 回环地址不再触发 HTTP 警告** —— `InitPage` 在处理 `URL.hostname` 返回的 `[::1]` 时去掉方括号，`http://[::1]:port` 现在按本地来源对待，不再误报为远程不安全 HTTP。 (#392)
- **任务行操作按钮不再误开详情弹窗** —— 点击禁用的取消/重试按钮，或在聚焦的行内操作按钮上按 Enter/空格，不会再冒泡触发可展开任务行的详情处理；点击行内非交互内容仍会打开详情弹窗。 (#392)
- **管理端任务列表识别 Forge 账号清理任务** — 删除账号排队的清理任务（kind `com.astercosm.forge.auth.account_purge`）此前在任务页显示为“无法读取的任务 #id”（`entry: "undecodable"`），因为 `BackgroundTaskKind` 只枚举了 `texture_preview_generate`。现在该类型为 `account_purge`，从 Forge 自己的 `AccountPurge` 类型解码 payload（`account_id`）、result（`batches`）、五次尝试上限和标题行（“账号清理 #id”），`kind=account_purge` 筛选也能匹配。重试或取消清理任务返回其任务信息，不再因行无法解码而失败。OpenAPI schema 与生成的 SDK 包含新的 kind、payload 和 result，管理端任务页的中英文文案覆盖类型、标题与状态。(#380)
- **落地页上的 PWA 更新** —— Service Worker 现在从每个 bundle 路由注册（包括内置的 `/`、`/textures`、`/tos` 与 `/privacy` 页面），更新提示也在所有页面挂载，而不再仅限 `/app`；点击更新时按 Worker 的 scope 从注册信息解析等待中的 Worker，在 `skipWaiting` 之前挂上激活监听，直接向 Worker 发送消息，并在新 Worker 激活后重载一次（页面不在 Worker 控制范围内时带兜底定时器）。在落地页点击更新不再看起来毫无反应。(#369)
- **日志不再记录个人数据** —— 此前有多处日志泄露个人数据：SMTP 测试邮件记录了收件人与触发人，Yggdrasil `hasJoined`/按名查档案/创建与改名记录了玩家名或 `server_id`/缓存档案名，配置邮件动作记录了管理员用户名与目标邮箱，不支持的 agent 记录了原始值，前端越界警告记录了请求路径，转发材质重写记录了带 ticket 的路径。这些位置改为记录数字 id、长度、存在性布尔值或闭集分类，并在 `tests/test_log_redaction.rs` 补上脱敏回归测试。(#379)

## [v0.1.0-beta.5] - 2026-12-29

### Added

- **`/auth/me` 返回重新验证方式** — `GET /api/v1/auth/me` 新增 `reverify`（`password`、`passkey`、`totp`、`provider_only` 或 `unavailable`）：操作要求近期登录而会话已过期时，账号能在原地确认身份的第一个方式；没有任何可确认方式且已绑定外部登录时为 `provider_only`，客户端引导用户回到 provider 重新登录；什么都不可用时为 `unavailable`。无锁读取的提示：操作与确认会再次核对该方式。
- **用户组与档案/材质配额** — 管理员可管理用户组（`GET/POST /api/v1/admin/user-groups`、`GET/PATCH/DELETE /api/v1/admin/user-groups/{id}`），每个组设置 Minecraft 角色档案上限与材质上传上限；`0` 表示不限制，初始默认组（`默认用户组`）为 `0`/`0`。每个账号归属一个用户组，未显式分组时回落到不可删除的默认组；其他组只有在没有成员时才能删除（`user_group.not_empty`）。创建档案以及衣柜上传、启动器上传、公共材质库复制路径在达到上限时分别返回 `minecraft_profile.limit_exceeded` / `minecraft_texture.limit_exceeded`（启动器材质上传回答 `403 ForbiddenOperationException`）；重复内容复用不占额度，删除后释放额度。管理后台新增“用户组”页面，用户详情页可调整账号所属用户组。
- **`/auth/me` 返回会话限制** — `GET /api/v1/auth/me` 新增 `session_status`（`AuthTokenStatus`：`authenticated`、`password_change_required`、`access_review_required`），与登录和刷新响应里的 `status` 是同一个值。客户端从服务端读取会话的下一步，而不是从用户字段推导或自己在客户端保存标记。
- **外部登录创建的账号可设置首个密码** — 外部 provider 创建的账号没有本地密码。现在可通过 `PUT /api/v1/auth/password` 不携带 `current_password` 设置首个密码；近期登录证明该请求（超过 Forge 的 10 分钟近期窗口回答 `401 auth.sign_in_again`）。账号没有密码时 `AuthUserInfo.has_password` 为 `false`，个人设置页显示没有当前密码栏的“设置密码”表单。`GET /api/v1/auth/external-auth/links` 现要求完整会话，因此外部登录新建的账号会先被送到强制设置密码页。新增运行时设置 `auth_external_first_password_required`（默认 `true`）：外部登录新建的账号起始即要求修改密码，登录后跳到 `/app/force-password-change`；设为 `false` 则保持无密码，由用户随时设置。账号已有密码却省略 `current_password` 的请求回答 `400 auth.current_password_required`。

### Changed

- **Forge pin 移到 mail 域修订（`a1294ec6a`）** —— 两项所有权变更落在 Yggdrasil 实际使用的地方。邮件域在事务边界拥有 outbox 调度器唤醒（AsterForge #1010）：`MailOutboxStore::create_in` 新增从进程 `TaskWakeup` 构造的 `MailOutboxWake` 参数，行写入（或已存在）时 arm，边界只对可能已发生的提交唤醒调度器——回滚与失败的 create 不唤醒，提交后手写 `state.mail_outbox_wakeup().notify()` 的调用全部删除。邀请签发与两个管理员流程改经 `with_transaction_effects`，直接把 wake 作为事务的 effects——这三个事务都不记录产品侧效果，由边界独自持有并在提交时唤醒。Forge 的 `administer_in`/`issue_invitation_in` 收 `&mut MailOutboxWake`。每个 Forge 域现在拥有它能够知道的幂等键（AsterForge #1011）：缓冲审计写入器的 `record` 改收无键的 `AuditLogDraft`，每次接纳的事件 mint 一个键（`record` 重试是新事件——产品不再命名键；原子 `create_in` 保留显式键），auth hook 的 `flow_mail`/`flow_audit` 返回 `MailOutboxDraft`/`Option<AuditLogDraft>`，键、收件地址与 supersede 由 Forge 填充（产品只构造自己拥有的内容），站点自己的邮件键仍归产品（重试复用键，重发换新键）。无用户可见流程变化；邮件与审计条目保持至少一次投递与稳定条目。
- **Forge pin 移到 tier set 修订（`c972aaa80`）** —— 三批 Forge 改动落在 Yggdrasil 实际使用的地方。Forge #991 的 tier set 重建 `IpRateLimits`：五个 tier 由 `RateLimits::add` 生成并携带 enforcement（`rate_limit.enabled` 开关一次性映射为 enforced/disabled，逐层 `Condition` 包装与结构体的 `enabled` 字段删除），重复的 tier id 是配置错误（同 id 两层会在共享缓存上共用水桶），限流请求缺 `ClientAddress` 时（未安装 client-address 中间件）改答 Yggdrasil 的 JSON `500` 错误信封而不是 actix 裸文本；禁用的 tier 仍放行每个请求且不解析键。tier id、限额、fallback 与 `429` 响应体保持不变。Forge #988 的 `Clock::time_source()` 消灭第二个进程时间源：启动与测试支持只建一个 `Clock`，所有 Forge 构造器读它的 source（`AppStateParts.time_source` 字段删除），测试态的 GCRA 限流器、JWT 过期与登录退避改由与存储相同的手动时钟驱动——此前它们读独立的系统时钟，推进手动时钟不会移动它们。Forge #987 的 `ConfigSyncRuntime::disabled_for` 替换测试态的显式 runtime id；它点名的 commit-outcome 工作点在这里不存在（Yggdrasil 的测试从没有需要替换的硬编码 backend 检查）。
- **Forge pin 移到登录路径评审修订（`09446543`）** —— pin 从 legacy-recovery-codes 修订直接跳到 Forge master 头，接入三批改动。API 形态批（AsterForge #974/#978/#980/#981/#982/#983/#985）落在 Yggdrasil 实际使用的地方：产品的写检查经核心的带键转换读取兄弟设置（存储值解析失败时保留键名，成为 `InvalidTypedValue`）；passkey、封禁、材质举报和衣柜材质列表改用 Forge 的 keyset 辅助（`after_value`、`order_by_column_with_id`）分页，退役手写谓词——三段的标签游标保持手写，Forge 的辅助尚不覆盖；管理端配置和 passkey 列表复用 Forge 的 `IdCursorQuery`/`CreatedAtCursorQuery`（会话与外部登录列表保留自己的查询参数名，改用 Forge 类型会改前端 query 参数）；provider 补丁用 `NullablePatch::into_option()` 转换，不再本地匹配；管理端任务清理把截止时间直接交给 `purge_finished_before`（Forge 对活跃状态给出 typed 的 `NonFinishedPurgeStatus`，映射为同样的校验错误，替代手算 retention 窗口和预检），任务读取用 `TaskView` 的访问器；审计健康检查读 `snapshot.refusals()`/`delta.refused`；CSV 导出的产品列用 `Row`/`lookup` 形状。登录路径评审批（AsterForge #1013）在 Forge 补上缺口的地方改变行为：邮件发送与注册开关的判定收进 Forge 的 provider 策略（`MailDelivery` 与产品的 `require_mail_delivery` 检查删除——Forge 在存储 pending 行之前拒绝需要邮件步骤的登录，邮件步骤的请求在写入或发信前拒绝已关闭的注册）；`SessionProofError::Restricted` 携带限制本身，拒绝映射不再重读请求；OIDC 驱动读取配置的 `email_verified_claim`（管理端表单早已发送该配置；新增集成测试覆盖自定义声明取代标准声明）。`/auth/me` 携带重新验证方式（见上）。行为变化见 Assumed 重置与 trusted_proxies 两条。
- **Assumed 账号的重置保留凭据** —— 地址被实例无邮件接受的账号（assumed：管理员创建的账号、关闭激活邮件时的注册）重置密码不再移除其其他进入方式：重置只设置密码，passkey 保留（Forge 不再对 assumed 账号发送凭据移除 hook）。仍在等待激活邮件、或账号从未确认过的地址照旧重置并移除。重置预览对 assumed 地址改答 `keeps_credentials`（此前答 `removes_credentials`）；流程其余不变——确认仍签发受限于访问审查的会话、旧密码失效、其他登录等待审查完成。
- **破坏性：`trusted_proxies` 默认为 `private` 预设** —— 省略 `[network_trust].trusted_proxies` 的配置（以及 `NetworkTrustConfig::default()`）现在信任 private 预设（RFC 1918、平台转发面所在的 RFC 6598 共享段、RFC 4193 唯一本地地址），全新部署在终结 TLS 的反向代理后开箱即接受同源请求，而不是把首个 session POST 当作不可信来源拒绝；直连公网的部署行为不变（公网对端不在预设里）。生成配置与示例配置写 `trusted_proxies = ["private"]`。显式 `[]` 依旧谁都不信——共享网络部署的退出项；预设已覆盖的条目（`["private", "10.0.0.0/8"]`）在加载时拒绝。
- **Forge API 形态接入（#1015/#1017）** —— Forge pin 移到 legacy-recovery-codes 修订（`b834cf119`），随之接入一批 API 形态修复：邮件安全开关与 CORS 策略改为 Forge 枚举（`MailSecurity::{Auto, Plaintext}` 在同一个存储布尔之后，`CorsGrant::{Disabled, Wildcard, List}` 取代 enabled/origins/credentials 三元组——通配符带凭据的组合现在在配置解析处拒绝，fail-fast），邮件 outbox 的幂等键以文本传递（在 `create_in` 校验，typed 错误照旧映射），数据库 `NotFound` 直接回答 `record_not_found`，运行时配置通知传输不可达回答可重试的 `503 runtime.unavailable` 而非内部错误，master key 的手写 serde helper 换成 Forge 自带的（同样的存储形态、同样的拒绝）。无用户可见流程变化。
- **批量写按键序执行** —— 产品的多行写现在按主键序取行（Forge 的 `KeyOrdered`，AsterForge #543），两个事务写同一批行时不再可能以相反的计划顺序相遇：profile 改名的会话失效、profile 与材质资产删除的成对写、以及 passkey 重置的批量删除。单行和带栅栏的写保留原语句，逐处带理由豁免于共享 lint 契约，clippy 契约同步到 aster-automation v0.1.15 清单。行为无变化：同样的行、同样的结果。
- **CAPTCHA 迁移到 Forge 内核** —— 图片验证码服务改跑 Forge 的 captcha 内核(`aster_forge_auth::captcha` 加 `aster_forge_captcha` 的 image 驱动；Forge pin 移到 #1008 修订），不再自己维护挑战缓存、尝试预算和渲染器。线上契约不变——端点、DTO 字段、错误码、preset 参数全部保持——渲染器保留同一字符集、preset 表和答案归一化。新增：管理端配置动作的预览和每次挑战渲染失败回答 `503 auth.captcha_unavailable`（此前是内部错误），Turnstile 这类 token 提供方成为构建期选项。挑战缓存条目改存 `com.astercosm.yggdrasil.captcha:challenge:{id}`（尝试桶在 `:attempts:{id}`）；升级前版本存在 `auth:captcha:` 下的条目不再被读取、按 TTL 自然过期，升级无需迁移。
- **S3 材质存储** — 启动时拒绝不合规的存储桶名。桶名须为 3–63 个 ASCII 小写字母、数字、点或连字符，以字母或数字开头和结尾，且不能有连续的点。

### Fixed

- **受限会话的错误码** — 访问审查受限会话调用 `PUT /api/v1/auth/password` 现在回答 `403 auth.access_review_required` 而不是 `401 auth.token_invalid`；仅限改密的受限会话调用 `POST /api/v1/auth/access-review/finish` 现在回答 `403 auth.password_change_required` 而不是 `401 auth.token_invalid`。外部登录回调与邮件确认步骤读取的邮件发送策略（`MailDelivery`）现在只有从运行时设置读出的一份值，随 provider 策略一起返回，两处共用。
- **未配置邮件发送时的外部登录** — 未配置邮件发送（`mail_smtp_host` 与 `mail_from_address`）时，设置为“通过邮件确认后创建账号”的提供方在提供方为地址担保时于首次登录直接创建账号；提供方不为地址担保（无邮箱、邮箱未验证，或没有受信任的租户/权威域名）时回调以 `mail.not_configured` 失败，不再跳转到邮件确认页；邮件确认步骤的发送路由回答 `503 mail.not_configured` 且不排队邮件。管理端表单使用新增的公开 `mail_configured` 标志（与还需公开站点地址的 `mail_links_available` 区分）注明邮件发送不可用时创建账号开关按立即创建生效。修改密码和设置首个密码现在带同步提交门闩，请求未完成时的再次提交会被忽略。
- **外部登录** — 删除登录提供方时，在删除事务内重新核验操作者的会话和管理员角色。解绑外部身份仍要求所有者的会话有效；两项操作都不要求近期重新登录。
- **PWA 更新提示** — 更新提示现在只在 `/app`（Service Worker 的 scope）内挂载；内置落地页（`/`、`/textures`）用同一份前端包渲染但在 scope 之外，等待中的 worker 永远无法接管或重载这类页面，提示此前会留在页面上而更新不生效。toast 使用固定 id，懒加载 i18n 合并 locale 包时只更新同一个提示而不再叠加重复 toast，提示组件卸载时一并关闭。在 worker 接管页面之前已经加载的页面（首次访问或从落地页客户端跳转进入）会在等待中的 worker 激活后自行重载，不再依赖对它不会触发的 workbox `controlling` 事件。
- **衣柜上传列表** — 上传材质后不再显示两张新材质卡片或把分页总数多加一：上传成功后重载的服务端第一页已包含新行，列表通过刷新键重载第一页而不在本地额外插入响应，因此上传进行中切过的 tab 也会刷新。
- **关于页许可证** — 管理端关于页现在显示项目双许可 `MIT OR Apache-2.0`，并分别链接 `LICENSE-MIT` 与 `LICENSE-APACHE`，取代原先的单一 `MIT` 以及不存在的 `/blob/master/LICENSE` 链接。

## [v0.1.0-beta.4] - 2026-12-22

### Added

- **站点自身的公开材质图片路由；面板停止加载协议路由** — 面板的库卡片和 profile 材质视图仍在从启动器协议对（`/api/yggdrasil/textures/<hash>`）加载图片：#270 修好了衣柜拥有者与管理端审核读取，但公开库投影仍在发出协议对，面向面板的 profile DTO 同样如此，站点表面因此依赖启动器专属路由。新增按哈希寻址的公开端点 `GET /api/v1/texture-images/{hash}`，应用与协议路由完全一致的 serving 判定——活跃 profile 绑定或 Published 库轮次、逐请求判定、内嵌默认皮肤继续提供——沿用同一 `public, max-age=86400, immutable` 缓存策略与 ETag 纪律；被拒哈希回答不带可缓存头的裸 404。公开库投影（`TextureImageUrlAudience::PublicLibrary`）与面向面板的 `MinecraftTextureMetadata` URL（绑定材质与默认皮肤替身）现在发出站点路由；Yggdrasil 协议响应本身不变——启动器继续消费同样的 URL。CI 守卫（`scripts/check-frontend-protocol-routes.py`，接入 Frontend CI 与自动化契约）对 `frontend-panel/src` 中任何不在收缩白名单内的 `api/yggdrasil` 出现直接失败（白名单只剩生成的 OpenAPI SDK 与启动器服务器地址展示配置）。(#272)

- **面板新增站点自身的材质图片端点（带鉴权）** — 此前 web 面板借用 Yggdrasil 协议字节路由，#258 之后用户自己的私有未绑定衣柜材质、以及管理员的 PendingReview / Rejected / Withdrawn 审核素材都会渲染成裂图（serving 判定在那里正确回答 404——面板一直在蹭启动器的协议面）。新增四个按材质 id 寻址、按身份而非公开 serving 判定的鉴权端点：`GET /api/v1/wardrobe/textures/{id}/image` 与 `/preview`（会话鉴权加所有权校验，`texture.user_id == 调用者`）对拥有者的材质无视可见性与库状态渲染；`GET /api/v1/admin/textures/{id}/image` 与 `/preview`（材质库运营 scope）对任意状态的审核素材渲染。四者一律返回 `Cache-Control: private, max-age=86400`（绝不进共享缓存或 CDN），并带基于材质哈希的 ETag；预览在渲染任务执行期间保留公开路由的 202 + `Retry-After` 契约。面向面板的元数据投影不再发出协议 URL：衣柜元数据改带站点自身的一对 URL，管理端库列表与举报快照投影改带管理端一对，公开目录保留协议一对（其内容为 Published，协议路由本来就会提供），Yggdrasil profile 响应与绑定 profile 的 DTO 保持不动——启动器继续消费同样的 URL。面板页面无需改动：DTO 字段名不变，`<img>` 请求走同源 cookie 会话。(#261)

### Changed

- **Forge git pin 前进至包含 AsterForge#947–#951** — test-support 可为产品测试铸造 bearer session,logging runtime 暴露 sink drop 与写错误信号,metrics 观测获得免锁写入的预绑定序列句柄,runtime 租约续约在本地截止时间内重试瞬态租约错误而不是中途失败。(#951)
- **Breaking: `POST /me/wardrobe/textures/{id}/copy` 现在要求 JSON body** — 拷贝端点此前手动解析请求字节,把裸 `POST`(无 body)静默当作"按默认值拷贝";现改用标准 `web::Json` extractor,调用方发送显式的 `{}`(或 `{"display_name": ...}`)。畸形 JSON body 现在经由共享的 `JsonConfig` 错误处理器(1 MiB body 上限)返回与其他 JSON 路由一致的 `request.malformed` envelope(顺带统一了此前其他 JSON 路由泄漏 actix 纯文本默认格式的畸形响应)。该改动同时消除 CodeQL 在该路由上的"反序列化用户控制数据"发现。
- **Breaking:外部身份解绑改走 Forge 的 flow;Forge pin 前进到包含 AsterForge#946** — 解绑路由此前在 Forge store 之上保留两处产品侧权宜：翻页遍历做快照（`find_link_by_id` 走遍账号身份的每一页，让审计能点名排不进 store 首页的链接），删除后自己写 `user_external_auth_unlink` 审计条目——因为这个 pin 的 store 没有 flow 级解绑。AsterForge#946 补齐两个缺口（`ExternalFlows::unlink_in`、`ExternalIdentityStore::find_for_account`）并从公共 API 移除 store 级 `unlink_in`，git pin 因此前进。解绑现在走 flow：路由锁会话（`Recency::Any`，不变），Forge 在同一事务里删除身份并审计移除，经产品的 `flow_audit` 钩子点名身份——条目保持管理端统计所用的 `user_external_auth_unlink` 动作，但形状变化：`entity_type` 为 `user`（账号，与所有 flow 事件条目一致），`entity_id`/`entity_name` 为账号的，身份细节移到 `details.identity`（provider 行 id、issuer、subject）；link 事件的条目现在同样点名身份。`external_auth_identity` 仍是合法的存量实体类型——已有审计行照常解析——只是不再有新写入方。注册激活邮件不再绕道 `request_activation` 换取拒绝报告：注册路径直接排队从事务里拿到的邮件，`queue_registration_mail` 现在报告 `WorkerStopped` 与新增的 `RequestRefused::Full`（延迟队列容量满），拒绝照旧落为审计中的投递失败——resend 端点可恢复。占址通知的排队拒绝只是一行日志、不落审计（Yggdrasil 不发占址通知，没有丢失的邮件可恢复）。resend 端点对队列满回答可重试的 `503`，与 worker 停止同类，消息各自准确。(#290)

- **转发材质票据改用按用途派生的密钥签名** — 转发材质 URL（`/sessionserver/session/minecraft/forwardedTextures/…`）中的票据此前直接用实例 JWT 密钥（`auth.jwt_secret`）签名，启动器会话签名钥与材质代理票据钥是同一份材料身兼两职。票据现在改为对 JWT 密钥做 HMAC-SHA256 域分隔派生（标签 `forwarded-texture-ticket-v1`）后签名；签名与验证经由同一函数派生，用原始密钥或其他标签签出的票据一律拒绝（内部评审 2026-12-21 m1）。与 `exp` 必填（#251）一样，升级前签发的票据就此作废：票据是短时效代理凭证（一天），只存在于已下发给启动器的 profile URL 里，不做新旧钥双轨过渡——启动器拿着升级前的在途票据会得到一次查询未命中，并在下一次 `hasJoined`/profile 响应后自愈。修改标签即未来的轮换手段，会一次性作废全部已签发票据。

- **Breaking:当前用户与公开读路由树收敛到 `/api/v1/me` 与 `/api/v1/pub`** — 当前用户表面散落在四个兄弟前缀（`/account/*`、`/profiles/minecraft…`、`/wardrobe/**`、`/permissions…`）里，甚至有两个鉴权动作住在公开的 `/texture-library/**` scope 内；公开读则分散在 `/texture-library`、`/texture-previews` 与 `/public/frontend-config`。路由树现在按其服务对象命名：`/api/v1/me/**` 是当前用户人格——单一 scope 携带 `JwtAuth` 加每 IP 的 `api` 档（档在鉴权检查外层包裹，超限客户端不会消耗一次 token 校验），handler 读取已解析的用户而不是重新鉴权；`/api/v1/pub/**` 是匿名读，按子树分档（`texture-library` 与 `frontend-config` 带 `public` 档；`texture-previews` 不设档）。两个动作按语义而非旧前缀移动：复制进衣柜是创建衣柜条目的动作（`POST /api/v1/me/wardrobe/textures/{texture_id}/copy`），举报以当前用户树为目标、材质 ID 放进请求体（`POST /api/v1/me/texture-reports`，body 新增 `texture_id`）。`GET /api/v1/me/wardrobe/tags` 留在原地但按其服务内容命名：衣柜过滤用的共享库标签字典。所有旧 URL 消失——没有重定向、没有别名：

  | 旧 | 新 |
  |---|---|
  | `GET/POST /api/v1/account/overview` … | `… /api/v1/me/overview`（另有 `me/audit-logs`、`me/bans`） |
  | `GET/POST /api/v1/profiles/minecraft` | `GET/POST /api/v1/me/minecraft-profiles` |
  | `PUT /api/v1/profiles/minecraft/{uuid}/name` | `PUT /api/v1/me/minecraft-profiles/{uuid}/name` |
  | `GET /api/v1/profiles/minecraft/{uuid}/textures` | `GET /api/v1/me/minecraft-profiles/{uuid}/textures` |
  | `PUT/DELETE /api/v1/profiles/minecraft/{uuid}/textures/{texture_type}` | `PUT/DELETE /api/v1/me/minecraft-profiles/{uuid}/textures/{texture_type}` |
  | `DELETE /api/v1/profiles/minecraft/{uuid}` | `DELETE /api/v1/me/minecraft-profiles/{uuid}` |
  | `GET /api/v1/wardrobe/tags` | `GET /api/v1/me/wardrobe/tags`（衣柜过滤用的库标签字典） |
  | `GET/POST /api/v1/wardrobe/textures…`、`PATCH/DELETE …/{texture_id}`、`PUT …/{texture_id}/tags`、`GET …/{texture_id}/image`/`/preview`、`POST/DELETE …/{texture_id}/library-submission` | 同形状，移至 `/api/v1/me/wardrobe/…` |
  | `POST /api/v1/texture-library/textures/{texture_id}/copy` | `POST /api/v1/me/wardrobe/textures/{texture_id}/copy` |
  | `POST /api/v1/texture-library/textures/{texture_id}/reports` | `POST /api/v1/me/texture-reports`（body 新增 `texture_id`） |
  | `GET /api/v1/texture-library/tags`/`textures`/`textures/{texture_id}` | `GET /api/v1/pub/texture-library/…` |
  | `GET /api/v1/texture-previews/{hash}/{file_name}` | `GET /api/v1/pub/texture-previews/{hash}/{file_name}` |
  | `GET /api/v1/public/frontend-config` | `GET /api/v1/pub/frontend-config` |
  | `GET /api/v1/permissions[/localizations]` | `GET /api/v1/me/permissions[/localizations]`（两个端点一直都要求会话） |

  `/api/yggdrasil/**`、`/api/v1/auth/**`（含 `/auth/external-auth/**`，其 URL 逐字节不变——该子树现在嵌套进 `/auth` scope，actix 的前缀优先匹配不再依赖兄弟注册顺序）、`/api/v1/admin/**` 与 `/api/v1/texture-images/{hash}` 不变。衣柜元数据投影（`url`/`preview_url`）与预览 URL 构造器现在发出新路径，面板页面除服务层外无需代码改动即可渲染。随附面板是这些路由的唯一已知消费者并与本变更同波发布；启动器不受影响——协议树逐字节一致。`scripts/check-route-doc-paths.py` 守卫（PR #279）把每个文档路径钉到注册树上，注解与注册不再可能漂移。(#277)

- **Breaking:存储的「通配符 + 凭据」CORS 组合现在拒绝配置，而不是静默降级** — 运行时配置里对这个会把凭据泄露给所有 origin 的组合存在三处本地防护：两个写检查（每个键一个，各自读同组值），以及 `build_cors_policy` 里一处静默降级——它让已存储的 `*` + 凭据组合继续运行但拒绝一切 origin。该规则现在归 AsterForge 所有（#911）：内核的 `RuntimeCorsPolicy::validate()` 在策略构建处运行，被拒绝的组合通过内核的 fail-closed 引擎使配置变更失败——启动期拒绝启动，运行期继续使用上一个良好值。两个写检查、其 `.validated_with` 接线、降级分支和 `SettingValueProblem::CredentialsWithWildcard` 变体一并退役；拒绝以点名 `cors_allow_credentials` 的键控配置错误呈现，附内核的可操作文本。存储中已有该组合的部署（只有绕过存储自身检查才写得进去）必须在升级前列出明确的 origin 列表或关闭凭据。Forge git 修订前进到包含 AsterForge#911 与 #933。(#254)

- **Breaking:材质 `visibility` 字段移除——公开与否由库轮次决定** — `minecraft_textures` 上的 `visibility` 列（Public/Private）承诺了一种 serving 判定从未兑现的公开性：#258 使 serving 变为「活跃绑定 OR Published 轮次」，于是 Public 未发布未绑定的材质回答 404，而 Private 已绑定的正常提供。该列、`MinecraftTextureVisibility` 枚举与所有携带它的 wire 面全部移除：迁移 `m20261220_000002_remove_texture_visibility` 删除该列（beta.3 发布时它是 `m20261129`，因此这是新迁移；down 以 `private` 默认值恢复该列），材质 payload 不再携带 `visibility`，衣柜 PATCH 既不拒绝也不理会该字段——它从更新请求、衣柜上传 multipart 表单和管理端库列表查询中消失，生成的 API 类型随之变化。向公共库提交本身就是发布意图：`texture_library.texture_not_public` wire 码连同其前置条件一并退役，把可见性切回 private 不再撤回库条目——撤回是显式的库提交 `DELETE`。前端上传对话框去掉可见性开关，衣柜/管理端界面去掉可见性徽章、过滤器和列。(#264)

- **直连对象存储的材质链接改为启动时告警，而不是静默通过** — `yggdrasil_texture_public_base_url` 设置继续可用（上传材质的 properties 返回 `{base}/{storage_key}` URL，即带宽卸载路径），但直链绕过服务器，撤回、可见性与审核决定都不再作用于桶内内容——在内容寻址下，被撤回的材质只要对象存在就一直可达。该设置被配置时，启动会记录一条显著的 `tracing` 告警说明此事，配置指南（中/英）也明确写出取舍：需要源站级撤回能力的部署不得配置它。(#245)

- **Breaking:移除 `.env` 加载** — 进程启动不再加载 `.env` 文件。配置只有两条受支持通道：`config.toml` 与 `ASTER__*` 环境变量覆盖；`.env` 是通过改写进程环境绕过配置系统的第三条通道，不可读的 `.env` 可能让进程带着运维意料之外的环境启动（内部评审 2026-12）。请把条目移入 `config.toml` 或服务环境（`ASTER__SERVER__PORT=…` 等）。`dotenvy` crate 已在依赖层被禁（`cargo-deny`），重新引入 dotenv 加载器会直接构建失败。

- **种子库升级测试网退役，合成升级 fixture 接管覆盖** — 七个 `#[ignore]` 升级测试只能跑在一份 gitignore 的本机数据库 dump（`tmp/ygg-pre-adoption-db`）上，且种子无法重建；驱动它们的守卫脚本（`scripts/check-seeded-adoption.sh`）从未被任何 CI 任务调用过——一张跑不起来的网只会制造覆盖的假象。beta.3 已发布，所有实例都完成了同一次已验证的迁移；进 tag 的发布 DDL 是冻结物（进 tag 后不再修改），采纳迁移的一次性验证已经成立，不需要常设网。此前只有真实 dump 覆盖的两类断言——基础设施表（设置、审计日志、邮件 outbox、租约、计划任务、后台任务）导入的逐字节保真，以及签名密钥升级（存量明文 PEM 在升级中被密封、仍以不变的已发布公钥验签、换 master key 启动被拒绝且零改动）——现在以合成测试的形式对着 migration crate `adoption_fixture` 写下的同一批 legacy 形态运行，进 CI、三后端矩阵全跑；它们的定位是未来新增迁移的开发期保底，而不是退役的真实库网的等价替代。用户名 collision 场景保留其合成形态（本来就有）；MySQL 的 legacy collation 天然存不下大小写不同的对，矩阵中该分支照旧按设计跳过。（内部评审 2026-12-21 M6）

### Fixed

- **面板 CSP 不再放行内联脚本** — 启动占位屏曾带一个语言探测的内联 `<script>`(在应用 bundle 加载前把占位屏的无障碍名称改写为中文访客的“加载中”),迫使两个 CSP 载体的 `script-src` 都带着 `'unsafe-inline'`,CSP 对脚本的核心 XSS 防线因此失效。探测脚本整体删除——占位屏保持静态的 "Loading" 标签,读屏用户与 Minecraft 启动器皮肤站的人群交集撑不起一个专用脚本(评审 2026-12-21 m19;Drive 无同款物)。`index.html` 现在零脚本,meta 与 header 两个载体的 `script-src` 收紧为 `'self'`。
- **以邮箱固定的 passkey 登录匹配大小写输错的地址** — passkey 登录 `finish` 此前把固定的邮箱标识符与存储地址逐字节比对：用大小写输错的地址登录，断言会被 "passkey does not match requested identifier" 拒绝，尽管账号毫无歧义就是这把 passkey 的。固定标识符现在按注册与改邮箱时存储地址的同一方式归一化（`NormalizedEmail::parse`）：大小写输错的形态可以匹配，解析不了的地址永不匹配。用户名固定行为不变（用户名是规范小写 ASCII，按不区分大小写比对）。

- **改写失败的转发 profile 改为拒绝，而不是带着上游原始 URL 应答** — 转发 `hasJoined` 在开启了材质转发的上游命中 profile 后，若改写其材质 URL 失败（上游 textures 属性解析不了、公开 base URL 或签名钥缺失），响应此前仍带着上游的原始材质 URL 下发，只有一条服务端 WARN：启动器就此绕开本实例的材质代理策略直连上游，forward-check 审计照记 `matched`，上游行照记健康成功。改写失败现在按该上游检查失败判定：不下发该 profile，编排转向下一个上游（与上游检查失败同一路径），上游行记录失败与改写错误，forward-check 审计以 `failed` 携带同一错误。只有配置出问题时才会走到这条路径，而把未改写的 profile 应答出去本来就是错误答案。(内部评审 2026-12-21 m2)

- **公开材质预览解析共享哈希的每个模型** — 公开预览路由此前从哈希的任意单行材质推导渲染模型，并把请求的 file name 与该行模型单独比对：当多个玩家以不同皮肤模型绑定同一张图时，除首行模型外的所有模型 URL 都会永久 404。serving 判定是按哈希的决策，而预览 file name 本身已两重编码模型（模型段与渲染指纹），因此模型现在来自请求本身：路由将 file name 与每个模型的规范名全等比对，要求获准行中存在皮肤行，然后渲染声明变体。行模型继续驱动元数据投影的 URL；这些 URL 指到的每个模型 URL 现在都能解析。无 file name 格式变化，也不双轨接受新旧两种名字。(internal review 2026-12-21 m6)

- **撤回拒绝判定移入绑定事务内** — 两条新绑定路径（衣柜绑定、上传+绑定）此前在写操作之外读取最新库轮次：撤回或重新提交若落在读取与 upsert 之间，判定在检查之后翻转，绑定照样落库。每次库轮次写入都持有材质行锁，因此绑定决策现在在单一事务内执行：锁材质行、读判定、写槽位；墙钟在锁后读取。语义不变：既有绑定继续穿着，`NotFound` / `wardrobe.texture_library_withdrawn` 错误形态与状态码相同，空槽并发绑定依旧互不冲突。(internal review 2026-12-21 m7)

- **公开材质字节与预览遵循消费与撤回语义** — `GET /api/yggdrasil/textures/{hash}` 之前按哈希返回任意已上传材质的字节，并带一年期 `immutable` 缓存：被撤回的材质永远可下载，Private、未发布或被驳回的内容对任何持有哈希者泄露。字节层现在判定消费语义而非裸可见性：哈希在活跃 profile 绑定引用它（协议消费——上传默认 Private，启动器加载 Private 绑定的皮肤）或其库轮次为 Published 时提供，逐请求判定、先于任何缓存查询；其余一律回答不带可缓存头的 404。`/api/v1/texture-previews/{hash}/…` 路由在提供或入队渲染前执行同一判定；内嵌默认皮肤继续提供。面向拥有者的衣柜与管理端路径维持各自的鉴权。材质与预览响应改为缓存一天（`public, max-age=86400, immutable`）：哈希 URL 保持内容寻址与内容不可变，更短的时间窗限制被撤回内容在新响应下驻留缓存的时长——按上一年期响应已持有的副本维持原 TTL（RFC 9111），需要更早清除的部署应在边缘主动驱逐。(#245)

- **管理端库下架现在释放 profile 绑定** — 管理员下架已发布材质时所有 profile 绑定原样保留：违规内容仍被穿着、URL 仍可解析。两条管理端下架路径——`POST /api/v1/admin/texture-library/rounds/{round_id}/unpublish` 与被采纳的材质举报（`…/reports/{id}/accept`）——现在都在下架同一事务中释放该材质的全部 profile 绑定，并逐出受影响 profile 的缓存 textures 属性；unpublish 审计条目记录 `released_profile_binding_count`。用户自己对库条目的撤回不影响穿着。重新装备已撤回的库材质会被拒绝（bind 与 upload+bind 返回 `403 wardrobe.texture_library_withdrawn`）直至重新提交——轮次状态不区分审核下架与自行撤回，因此被刻意解绑的自行撤回材质同样需要重新提交才能再绑定；已绑定槽位不受影响。配置了公开对象存储 base URL（`texture_public_base_url`）的部署对字节完全绕过服务器；源站级撤回在那里无法生效。(#245)

- **转发材质票据现在会过期** — 转发材质 URL（`/sessionserver/session/minecraft/forwardedTextures/...`）中的签名票据不带 `exp` 声明且解码器关闭了过期校验，泄露的票据永远可以为代理抓取背书。票据现在签发一天后过期——启动器在 profile 响应后立即抓取材质，抓到的 PNG 响应被长期缓存，票据只需覆盖首次抓取——并且校验强制要求该声明，这也使本变更之前签发的票据全部失效。(#251)
- **Yggdrasil 协议错误不再携带内部错误文本** — 协议端点上的内部失败会把内部错误自身的消息（驱动、配置或校验文本）放进 `InternalServerError` 响应体暴露给启动器。现在每个内部错误都映射为协议的稳定 internal-error 名称与规范文本；完整细节在映射点写入服务端日志，同时记录启动器可见的消息，服务端日志能解释启动器看到了什么。响应信封不变。(#251)
- **被丢弃的审计条目在诊断健康报告中可见** — Forge 的审计 writer 会统计它拒绝的记录（队列满、writer 已停止），但此前没有任何代码读取该状态，静默丢弃的审计条目无法被发现。诊断健康 scope 现在基于 writer 的计数器报告 `audit` 组件：任何拒绝或写通道失败都会降级该组件，并在报告中点名计数。(#251)
- **邮件模板注册表不一致拒绝启动** — 内置邮件模板目录的一致性检查文档写的是启动步骤，实际只有测试在跑。启动现在校验注册表并以可操作的配置错误拒绝启动，注册表缺陷在启动时失败一次，而不是在每个受影响的邮件流程上失败。(#251)
- **管理端 PATCH 显式 `null` 按文档语义清空可空 provider 字段** — 外部认证 provider 更新的十六个可空字段此前把显式 JSON `null` 反序列化为「保留存储值」：serde 的 `Option` 路径抢在三态 `NullablePatch` 语义之前截获了 `null`（#236）。现在每个可空 PATCH DTO——provider 更新、用户封禁更新（`public_reason`、`admin_note`、`expires_at`）和衣柜材质展示名字段——都携带裸 `aster_forge_api::NullablePatch<T>` 加 `#[serde(default)]`，即 Forge 删除 `deserialize_nullable_patch_option`（AsterForge#897）后保留的唯一形态：缺失 default 在 `{}` 上响亮失败，显式 `null` 到达 `NullablePatch::Null`（清空），省略字段保持 `Absent`（保留）。wire 层反序列化测试钉住两类管理端请求体的三态。
- **启动器 clientToken 密封存储，不再落明文** — `yggdrasil_session_extras.client_token` 列逐字保存每个启动器的 `clientToken`，是静态存储中最后一个明文秘密（AGENTS.md 要求令牌静态存储为哈希或加密形式；评审发现 M1）。authlib-injector 协议需要取回原值（`refresh` 会回传），因此像其他产品秘密一样用 `secrets.master_key` 密封并绑定会话 `sid`——不是哈希。迁移 `m20261220_000001_seal_client_tokens` 将存量明文 token 暂存、清空该列、加宽到信封的尺寸类别（`text`/`mediumtext`），同一次启动再密封暂存 token；beta.3 数据库首次启动即升级，行为无可见变化。协议测试（authenticate/refresh/validate/invalidate 的回传与比对）原样通过。(#244)
- **按类型列公开 provider 不再虚报总数** — `GET /api/v1/auth/external-auth/{kind}/providers` 把已注册驱动的过滤放进查询内，`total` 与 `items` 出自同一过滤。此前一个没有已注册驱动的 provider 类型（编译进更少 provider feature 的构建中可能出现）会让该页报告计入其全部启用 provider 的 `total` 却不返回任何条目。(#237)
- **captcha 尝试预算改为原子执行** — 挑战的错误答案上限此前存在缓存的挑战条目内部，经读-改-写循环更新：并发错误答案读到同一计数，并行猜测可以超过 `auth_captcha_max_attempts`，拓宽爆破窗口。预算现在放在进程限流器上每个挑战一个的 GCRA 桶里（`com.astercosm.yggdrasil.captcha-attempts`），由缓存后端原子执行，计数不可能竞态；共享缓存不可用时按配置的 `GcraFallback::Local` 回退，每实例仍各自有预算。上限在校验时从当前策略读取，因此收紧 `auth_captcha_max_attempts` 对已在飞行中的挑战同样生效；升级前版本缓存的挑战会回答一次 expired，让客户端取一个新挑战。（内部评审 2026-12-20 m4）
- **令牌吊销审计条目携带调用方地址与 User-Agent** — `authserver/invalidate` 与 `authserver/signout` 写审计条目时不带请求的客户端地址与 User-Agent，审计链无法回答「谁从哪里吊销了令牌」。两个端点现在像 `authenticate` 与 `refresh` 一样采集请求元数据。（内部评审 2026-12-20 m6）
- **已删除材质的预览会被清扫出对象存储** — 孤儿对象清扫的模式过滤器只匹配内容寻址的材质 blob，从不匹配 `texture-previews/{hash}/…` 前缀，删除链路也只清 blob 不清预览：每删除一张皮肤就按生成的预览各泄漏一张 PNG，在磁盘或桶中无界累积。清扫现在覆盖预览前缀：当没有任何 `minecraft_texture` 行携带其哈希、且该哈希不是内嵌默认皮肤时删除该预览；维护任务的执行结果以 `preview_deleted` 报告数量。（内部评审 2026-12-20 m8）
- **渲染 crate 强制像素预算与解码上限** — `aster_yggdrasil_render` 的公共入口此前接受任意输出尺寸，并在校验前解码任意 PNG：调用方可控的 `width × height`、或声明了巨大尺寸的恶意皮肤 PNG，都会无界分配缓冲。现在每次渲染都拒绝最终或超采样画布超过 4,194,304 像素（`RenderError::OutputBudgetExceeded`），PNG 解码器把尺寸封顶在 16384 像素、解码分配封顶在 64 MiB，超限按既有的无效 PNG 错误回答。内置预设（430×430、超采样至 3）不受影响。（内部评审 2026-12-20 m9）
- **管理端封禁更新不再可能因未设置字段 panic** — 封禁更新仓储此前构建 SeaORM `ActiveModel` 并用 sea-orm 的 `ActiveValue::unwrap` 逐列取值：它对 not-set 值会 panic，且对 workspace 的 `unwrap_used` deny 不可见（那是 sea-orm 的固有方法，不是 `Option::unwrap`）。更新现在把每一列从补丁或已加载快照一次解析出来，不建 ActiveModel、无 panic 取值路径。（内部评审 2026-12-20 m19）
- **激活关闭时注册会记录告警日志** — 激活关闭时，注册端点直接回答用户名或地址已被占用（文档化的账号存在性取舍）。每次此类注册现在记录一条显著的 `tracing` 告警点明该取舍，使从未主动选择它的运维能看到该端点的回答可以区分账号是否存在。（内部评审 2026-12-20 m5）
- **转发上游响应体在有界预算下读取** — session-forward 的出站读取此前对上游响应体无大小上限：`GET /api/yggdrasil/sessionserver/session/minecraft/forwardedTextures/...` 用 `response.bytes()` 全量缓冲上游 PNG，`hasJoined` 的上游 profile 读取同样经 `.json()` 无界读取。上游是第三方皮肤站，恶意或被攻陷的上游可以用单个匿名请求推送任意大的响应体把实例打 OOM，而上传侧早已封顶 4 MiB——预算只防了一个方向。（内部评审 2026-12-21 M1）现在每次出站读取都经过同一个有界读取器：声明的 `Content-Length` 超过预算时在缓冲任何字节前拒绝，流式读取复检同一预算，撒谎或缺失的 Content-Length 无法绕过。预算取材质上传默认值（4 MiB），并且有意不做成配置项——它约束的是本实例对敌意上游的内存面，不是产品策略。材质代理回答 502；profile 读取把超限记为上游失败并在消息里点名预算，轮转继续走向下一个上游，攻击者得到的是明确拒绝而不是崩溃。
- **随附的 docker-compose 引用流水线真正产出的镜像 tag** — `docker-compose.yml` 随附的是 `ghcr.io/astercommunity/asteryggdrasil:latest`，但镜像流水线只对非预发布 tag 推送 `latest` 与 `stable`，而本仓库只发布过预发布版本，因此引用的 tag 从不随发布更新——全新部署最多拉到旧流水线规则的遗留镜像，`docker compose pull` 完全不可依赖。（内部评审 2026-12-21 M7）compose 现在引用 `edge`——流水线在每次预发布时更新的滚动 tag——并注明需要可复现部署时改用版本 tag 或 digest；Docker 部署文档（中/英）补充了 tag 体系与 digest 固定部署的说明。
- **passkey 断言的签名计数器回退会落审计** — webauthn-rs 本就会拒绝签名计数器对存储值回退或持平的断言（凭据被克隆的标志），但它拒绝的方式与任何错误凭据完全相同，安全信号淹没在噪音里。验证现在把该拒绝记录为 `user_passkey_counter_regression` 审计条目——操作者、passkey、存储的计数值、请求来源地址——然后照旧回答既定拒绝；凭据保持可用，吊销仍是运维的裁决，因为计数器持平也可能是认证器固件的怪癖。（内部评审 2026-12-21 m11）
- **外部身份解绑与被拒的注册激活邮件会落审计** — 解绑外部身份此前只回一个成功应答，`user_external_auth_unlink` 审计动作存在却没有任何写入点；解绑现在在存储确认移除后记录操作者与被移除的内容（provider key、issuer、subject），补全链接建立时已留下的审计链。注册激活邮件被延迟邮件 worker 拒绝（worker 已停止）时，此前邮件丢失只留在 Forge 自己的 episode 日志里，应答仍是「检查收件箱」；拒绝现在以邮件投递失败条目落入审计日志并点名账号，账号可经既有的重发端点恢复。占用地址的通知保持 Forge 的静默路径——本 pin 上没有可用的上报 API。passkey 注册与管理端角色更新也改为经各自的 repository 持久化，不再由 services 直写 entity。（内部评审 2026-12-21 m12、m13、m14）

## [v0.1.0-beta.3] - 2026-12-19

### Release Highlights

**beta.3 是第一个跑在 Forge 账号内核上的发布。** 账号、会话、邮件链接、邀请、审计、密封存储的密钥和后台任务现在都落在 AsterForge 的共享表上。升级前请先读升级指南（部署 → 升级到 Forge beta.1）：这是一次需要维护窗口的升级，所有人需要重新登录。

- **Forge 账号内核落地** — 注册、激活、密码重置和邮箱更换跑在 Forge 的账号流程上，外部登录跑在 Forge 的外部流程上，邀请经 Forge 的 outbox 发出，面板和启动器会话都是 Forge 的会话。外部登录、邀请和内核的账号 primitives 就绪（内核的锁顺序已为 MFA 预留阶段；面板尚未使用）。
- **管理员可证明/撤回邮箱状态** — 用户详情页可以对地址的证明做断言或撤回；撤回会结束会话和未完成的链接，首个管理员的证明只能断言、不能撤回（#132）
- **邮件按收件人的档案展示名称呼** — 问候邮件和信封的 To 名先解析展示名，再回退到用户名（#131）
- **严格的邮箱变更绑定** — 待确认的邮箱更换绑定在发起时已确认的地址上；管理员移动地址会丢弃该更换，其链接随之失效（#138）
- **Workspace lint floor** — `arithmetic_side_effects`、`indexing_slicing` 和 `string_slice` 在全 workspace 设为 deny，达标过程中抓出并修复了两个真实的 2D 渲染缺陷

### Added

- **管理端用户列表按邮箱状态过滤** — `GET /api/v1/admin/users` 接受 `standing`（`awaiting_activation` | `unchecked` | `assumed` | `proven`；`proven` 即已确认的地址），可与角色和状态过滤组合使用，列表的 `total` 统计过滤后的页。管理端用户页面在角色和状态旁边新增第四个过滤下拉框。(#132)

- **用户详情显示地址的确认时间** — 管理端用户详情侧栏在地址状态徽章下显示确认时间（`email_verified_at`），地址为已确认状态时展示。该字段本就在管理端用户 payload 里。(#132)

- **管理员可覆盖邮箱状态** — 管理端用户详情页在状态徽章旁新增两个显式操作 `prove` 和 `unprove`：prove 从任意状态断言地址由本人控制（等待激活的账号解除等待、可立即登录，其余不变），unprove 撤回证明——账号回退到 `unchecked`，`email_verified_at` 被清空，该账号的所有会话和未完成的重置、邮箱更换链接全部结束，登录保持开放（把账号锁在外面是禁用，不是 unprove）。状态与地址（或激活）在两个请求里分别决定。撤回首个管理员（实例的第一个账号、恢复锚点）的证明会被拒绝，返回 `403 auth.initial_admin_email_standing_blocked`；其证明可以断言。对已撤回地址的重置走拥有者的重新验证路径：先是不需要登录的凭据路径，寄出的链接再次证明地址。审计记为 `admin_prove_email` / `admin_unprove_email`。`PATCH /api/v1/admin/users/{id}` 请求接受 `email_standing: "prove" | "unprove"`。(#132)

- **审计日志 CSV 导出** — `GET /api/v1/admin/audit-logs/export` 按列表的过滤条件,以 CSV 流式导出全部匹配的审计记录，新的在前，逐页读取，不把日志整体读进内存;权限与列表相同。行、分页和单元格编码(RFC 4180 引号、公式转义)由 AsterForge 负责，列中另加操作者用户名和 details。管理端审计页新增「导出 CSV」按钮。(#93)

- **材质搜索** — 公开材质库、衣柜和管理端材质库列表支持 `q`:作为一个不区分大小写的子串,匹配展示名、标签名以及上传者的用户名和展示名(从不匹配邮箱)。结果按展示名、标签、上传者的相关度排序,同档按最新排序;游标新增 `rank`,翻页时以 `after_rank` 传回(带 `q` 翻页时必填,不带 `q` 时拒绝)。空白的 `q` 保持原有列表;`keyword` 作为过滤条件保留。迁移 `m20261201_000001_texture_search_indexes` 新增由数据库维护的索引(SQLite FTS5 trigram 表及触发器、PostgreSQL `pg_trgm` GIN 索引——会安装 `pg_trgm` 扩展、MySQL 关闭停用词创建的 ngram `FULLTEXT` 索引),可回滚。可见性与审核过滤留在查询层,公开材质库的搜索永远不会显示私有、未发布、被拒或已撤回的材质(拥有者仍能搜到自己的材质,管理端列表可搜到全部)。缺少搜索索引或触发器、或 SQLite 不支持 FTS5 trigram 时拒绝启动。中文在所有后端都可搜索;SQLite 与 PostgreSQL 区分重音,MySQL 取决于列排序规则。材质库页面的搜索框改用 `q`。(#115)

- **可配置的前端目录** — 新增静态配置段 `[frontend]`，取代写死的 `./frontend-override`：`app_dir` 替换内置 app，`landing_mode = "builtin" | "dir" | "disabled" | "redirect"` 配合 `landing_dir` / `landing_redirect_url` 控制首页，`landing_csp` 设置首页的 CSP。配置的目录整体替换对应一侧，不再逐文件回退到内置资源；文件查找限制在规范化后的根目录内（允许根目录本身是符号链接，拒绝越界符号链接和点文件）。详见新增的「自定义前端」文档。本版本仍兼容 `./frontend-override` 并输出弃用警告，下个版本移除；放在其中的构建需要按 `/app/` 公共路径重新构建。

- **离线数据库迁移** — `database-migrate` 在 SQLite、PostgreSQL 与 MySQL 8.0.13+ 之间复制实例的全部表,支持只读预览/校验、显式写入确认、独占目标执行、原子批次检查点与断点续传、序列重置,以及行数/唯一/外键检查。与 Drive 一样,执行时在产品迁移之外按需创建 CLI 私有的检查点表。源库必须是当前的产品 schema 且主键稳定;SQLite 端点必须是持久文件,PostgreSQL 目标需要直连或会话级连接池。SQLite 只读检查可能生成 WAL 附属文件。有损转换、不受支持的 schema 语义和未完成的收尾会阻止迁移或切换就绪。报告区分「跳过了约束检查」与「零冲突」,迁移已被取代时引导改用全新的空目标,而不是无法完成的续传。URL 支持从环境变量输入,并在报告、错误和检查点中脱敏。材质对象不会移动,存储 key 保持不变。(#69)

- **后端持有的权限标签翻译** — 权限标签翻译与描述符一起放在 model crate 中，任何已登录账号都可通过 `GET /api/v1/permissions/localizations?locale=` 获取。locale 依次按精确匹配、父标签（`zh-CN` → `zh`）、`en` 解析；响应返回 `requested_locale` / `resolved_locale`，并带强 ETag、`304 Not Modified` 与 `Cache-Control: private, no-cache`。翻译缺失或 key 不一致时启动直接失败，不会把原始 key 暴露给用户。面板按语言安装该翻译包，缺失时回退到前端静态 key，再回退到描述符的英文 `label`。描述符 `label` 现在也来自同一张表，部分英文标签随之变化（例如 `Overview` → `Admin overview`）。（#47）

- **构建身份** — `aster_yggdrasil version [--json]` 无需加载实例配置，即可查看包版本、Git revision、可判定的工作树状态、目标平台、构建 profile、已编译 feature 和构建时间。与 AsterDrive 一致，Cargo 监听 `src/`、`crates/`、已知 Git 文件及 Git 元数据，提交和显式 revision 覆盖会刷新身份；`target/` 产物及根目录新建的临时文件不触发构建。（#68）

- **确认是你** — 需要近期登录的操作(添加 passkey、关联外部账号、申请更换为新邮箱)不再需要重新登录:用 `POST /api/v1/auth/reverify`(`{password}`),或用账号自己的 passkey 走 `POST /api/v1/auth/reverify/passkey/start` 和 `/finish`,确认当前会话，此后该会话算作刚刚登录，客户端重试原操作即可。不会结束任何会话，cookie 和 token 都不变。密码错误计入登录失败退避;会话已结束时返回 `401 auth.sign_in_again`。审计日志记为 `user_reverify`。`GET /api/v1/auth/me` 新增 `recent_until`(会话在此之前算作近期登录，超过后为 `null`)和 `now`(服务端当前时间，用来和前者比较),客户端可以在打开这类表单之前先请用户确认。修改密码不再要求近期登录：当前密码即可证明身份。

- **验证当前邮箱** — 还没有被证明的地址(首个管理员的邮箱，或管理员创建的账号)可以在设置页验证：系统向当前地址发送一封链接，在登录状态下打开即完成验证：地址保持不变，不会再收到"邮箱已更换"通知，审计日志记为 `user_email_proven`。不要求最近登录。设置页会显示邮箱状态，只在有待确认的更换时才提供重发和取消。

### Breaking Changes

- **移除从未被使用的 `auth.mfa_secret_key`** — 这个密钥在每次首次启动时生成、写进 `config.toml`，并被要求妥善保管备份，但没有任何版本读过它：Yggdrasil 没有 MFA（面板 MFA 继续留给独立的工作）。下次启动会自动把它从 `config.toml` 中删除（原文件备份为 `config.toml.bak-*`）；仍设置环境变量 `ASTER__AUTH__MFA_SECRET_KEY` 会拒绝启动，请取消设置。MFA 回归时会声明自己的、用途明确的密钥，而不是复用这一个。(#172)

- **操作员只管理普通用户** — 拥有用户管理权限的操作员可以管理普通用户：修改、禁用、删除、登出和封禁，以及创建、邀请普通用户。操作员不能通过管理接口修改管理员、其他操作员或自己的账号(自己的账号在个人设置中修改)，不能修改任何人的角色和权限，也不能创建管理员或操作员，这些请求返回 `403`。账号拥有的资源同样适用这条规则：拥有档案或材质库权限的操作员只能对普通用户的 Minecraft 档案改名、删除，移除档案材质，以及删除材质(按哈希或从材质库);对管理员或操作员的这些资源，相应接口返回 `403`。管理员之间可以互相管理，包括密码、邮箱和用户名;只有最后一个活跃管理员不能被禁用、降级或删除。操作员不再获得设置权限：设置(`/api/v1/admin/config`)和会话转发服务器(`/api/v1/admin/yggdrasil/session-forward-servers`)仅限管理员，该权限已从操作员权限中移除，升级时会从持有它的操作员身上删除(其他权限保留)。管理后台只展示当前登录者可以执行的账号操作，并对操作员隐藏设置和会话转发入口。

- **启动时拒绝 config.example.toml 附带的示例密钥** — `auth.jwt_secret` 与 `secrets.master_key` 仍是示例配置附带的值时拒绝启动，无论来自 `config.toml` 还是 `ASTER__AUTH__JWT_SECRET`、`ASTER__SECRETS__MASTER_KEY`;比较时忽略首尾空白和引号，也不区分大小写。错误信息列出每个命中的密钥及其环境变量，不包含取值：从 `config.toml` 删除该项或取消设置该变量，下次启动会随机生成并写回(共用同一数据库的实例需要相同的值)。`config.example.toml` 不再附带这些密钥的值,`database-migrate` 的 `--master-key`(`ASTER_CLI_MASTER_KEY`)同样拒绝这类值。沿用示例 `jwt_secret` 的部署在删掉该行之前无法启动;新生成的密钥会让旧会话失效，而本版本本来就要求所有人重新登录。

- **玩家名不区分大小写唯一；只差大小写的重名会拒绝升级** — 两个 Minecraft 档案的名字只差大小写时（`Steve` 和 `steve`），升级会被拒绝：报错列出每组冲突的档案 id 和存储的名字，和只差大小写的用户名一起报出，不做任何修改，也不会自动改名。请在升级前把每组里除一个以外的档案改名：在旧版本的管理后台改，或用数据库客户端执行 `UPDATE minecraft_profiles SET name = '<新名字>' WHERE id = <id>;`，升级被拒绝后也用后一种方式。需要修改的行打印到 stderr，不写入日志。升级指南列出了这一步。(#174)

- **所有提供方共用一个外部登录回调 URL** — 所有外部登录提供方现在都回到 `GET /api/v1/auth/external-auth/callback`;按提供方区分的 `/api/v1/auth/external-auth/{kind}/{provider}/callback` 已删除（返回 404),也不会从旧地址重定向。提供方取自回调所消费的登录流程，即登录开始时的那个提供方；换取 code 时使用该流程保存的重定向 URI。升级前，请把 `https://<公开站点地址>/api/v1/auth/external-auth/callback` 加进身份提供方处登记的每个 OIDC/OAuth2 客户端的重定向 URI,升级后再删掉旧的按提供方区分的 URI;升级前开始的登录需要重新开始。管理提供方 API 以 `callback_url` 返回该地址（未配置公开站点 URL 时为 `null`),管理面板直接显示并复制它，不再在浏览器里自行拼接。生成的 SDK 中 `auth_external_auth_finish_login` 操作不再有路径参数。(#194)

- **AsterForge beta.1 发布前通过 git 提交引入** — 由于 AsterForge 0.1.0-beta.1 还没有发布到 crates.io，这个版本通过一个 git 提交依赖 AsterForge，所有 `aster_forge_*` crate 在 `Cargo.toml` 中固定到同一个提交。`Cargo.lock` 从该提交解析这些 crate，`deny.toml` 只放行 AsterForge 仓库这一个 git 源。因此从源码构建除了 crates.io，还需要能访问 GitHub。AsterForge 0.1.0-beta.1 发布后，依赖切回 crates.io。

- **MySQL 最低 8.0.19,拒绝 MariaDB 和 TiDB** — 服务连上数据库后、执行任何迁移之前会先检查服务器:低于 8.0.19 的 MySQL、MariaDB(即使用 `mysql://` 连接)、TiDB,以及读不出版本的服务器，都会拒绝启动并在错误中写明原因。AsterForge 依赖 `CHECK` 约束(MySQL 8.0.16 起才真正执行)和派生表行构造器(8.0.19 起支持);MariaDB 和 TiDB 的版本号体系不同，表达式索引和这些特性也不兼容。`database-migrate` 对两端 MySQL 同样要求 8.0.19(此前接受 8.0.13)。PostgreSQL 和 SQLite 不变。详见部署总览里的支持的数据库表。

- **管理 API 改走 `api` 档,`write` 档删除** — 管理后台一个页面会同时加载多个列表，管理 API 自己的 `[rate_limit.write]` 档(默认每个客户端 IP 突发 10 次，之后每 2s 一次)在正常使用中就会返回 `429`。管理 API(`/api/v1/admin/*`)现在和其他需要登录的 API 共用 `rate_limit.api` 的桶(默认突发 120,之后每秒一次),读写都算在内。`[rate_limit.write]` 被删除：首次启动会把它从 `config.toml` 中删掉(备份为 `config.toml.bak-*`),仍设置 `ASTER__RATE_LIMIT__WRITE__*` 环境变量时拒绝启动。依赖原来更紧的管理端限制的站点可以调低 `rate_limit.api`,它作用于全部需要登录的 API。

- **`/auth/me` 返回邮箱状态和待确认的更换** — 当前用户信息(`GET /api/v1/auth/me`,以及接受邀请的返回)删除 `email_verified`,改为 `email_standing`(`awaiting_activation`、`unchecked`、`assumed`、`proven`,与管理后台用户列表已有的取值相同，schema 现名 `UserEmailStanding`)和 `email_change_pending`。首个管理员的邮箱是 `assumed`(初始化时不发邮件),设置页以前把它显示成未验证。没有待确认的更换时重发，现在返回 `404 auth.email_change_not_pending`,不再是通用的 `not_found`;取消返回 `{ "cancelled": bool }`(是否真的有待确认的更换),不再是固定文案。确认邮箱更换(`POST /api/v1/auth/email/change/confirm`)除了 `changed` 和 `choose_another`,现在还可能返回 `proven`(链接指向的是当前地址)。读取 `email_verified` 的客户端改为判断 `email_standing == "proven"`。

- **账号、会话及其流程迁到 AsterForge beta.1** — 请先阅读新的升级指南（部署 → 升级到 Forge beta.1）。升级前停掉所有实例（不支持滚动升级）并安排维护窗口；备份数据库和对象存储（迁移不可回滚）。
  - 所有人需要在面板和启动器中重新登录。升级前寄出的激活、密码重置、邮箱更换链接失效，尚未发出的这类邮件和待确认的邮箱更换被丢弃，请重新申请。尚未被接受的邀请在升级时作废，未发出的邀请邮件被丢弃，管理员需要重新发送。进行中的外部登录需要重新开始。卡在 `processing` 的邮件会被丢弃。
  - 用户名统一为小写。存在仅大小写不同的用户名时拒绝升级并列出冲突，请先手动改名。
  - 第一个账号不再特殊：管理员之间可以互相管理，只有最后一个活跃管理员不能被禁用、降级或删除。
  - 管理员 `PATCH /api/v1/admin/users/{id}` 传 `must_change_password: false` 会取消已要求的改密(同一请求里设置的临时密码登录后也不再要求改密)。
  - 登录已超过十分钟时，添加 passkey、关联外部账号(原为 `401`)和申请更换为新邮箱(原为 `401 auth.sign_in_again`)返回 `403 auth.recent_sign_in_required`;用 `POST /api/v1/auth/reverify` 确认后重试。重发、确认和取消邮箱更换在会话已结束时仍返回 `401 auth.sign_in_again`。
  - 开启激活时，用已占用的邮箱注册与正常注册回答相同（"请查收邮件"，邮箱主人会收到提醒）。激活需要链接和账号密码（`POST /api/v1/auth/register/activate`），并直接登录；`GET /api/v1/auth/contact-verification/confirm` 已移除。重置密码后会登录以检查访问方式；邮箱从未确认过的账号重置时还会移除其通行密钥、关联登录和启动器会话（页面通过 `GET /api/v1/auth/password/reset/preview` 获知）。修改自己的密码保留当前会话并结束其他会话。邮箱更换新增 `DELETE /api/v1/auth/email/change`（取消）和 `POST /api/v1/auth/email/change/confirm`（在已登录会话中确认）。
  - 重置后的访问检查用 `POST /api/v1/auth/access-review/finish` 完成；没有待完成的检查时返回 `409 auth.access_review_not_due`，不改任何 cookie，客户端直接继续。
  - 邀请只通过邮件发送：邀请链接只发到受邀地址，不出现在其他任何地方。创建邀请的响应不再包含 `invitation_url` 和 `mail_queued`，管理后台不再提供复制链接；链接发不出去时发邀请会被拒绝：未配置邮件发送时返回 `503 mail.not_configured`，未配置 `public_site_url` 时返回 `503 config.public_site_url_required`。邀请列表的条目用 `ended_at` 代替 `accepted_at`、`revoked_at` 和 `updated_at`，已接受的邀请不再保留地址（地址归账号所有）。
  - 接受邀请创建的账号，邮箱状态为“已证明”：只有发到该地址的邮件带有这条链接。
  - 邀请的错误码 `auth.invitation_invalid`、`auth.invitation_expired`、`auth.invitation_accepted` 和 `auth.invitation_revoked` 合并为 `auth.link_not_valid`，所有已失效链接都用这个回答。
  - 邮件中的链接把密钥放在 URL 片段里（`/app/activate#token=…`、`/app/reset-password#token=…`、`/app/confirm-email#token=…`、`/app/invite#token=…`），并指向请求所用的公开站点地址。
  - 删除用户会立即结束其会话、启动器会话、通行密钥和关联登录并释放用户名；随后由后台任务（账号清理，任务列表中的 `com.astercosm.forge.auth.account_purge`）删除其档案、材质和头像。管理操作和删除在同一事务中审计，记录操作的管理员。
  - 只能靠邮件工作的设置需要先配置邮件发送：在设置 `mail_smtp_host` 和 `mail_from_address` 之前，开启 `auth_register_activation_enabled` 或 `auth_email_code_login_enabled` 会被拒绝；其中任一开关开启时，清空这两项邮件设置也会被拒绝。升级时，若这类开关已开启但未配置邮件发送，会被关闭一次，并在服务器日志中输出一条写明该设置的警告。已经在等待激活的账号，可在管理后台用户页面用**激活账号**恢复（`PATCH /api/v1/admin/users/{id}` 传 `activate: true`）。
  - 邮件中的链接指向 `public_site_url`。未配置时，需要发送链接的请求（待激活的注册、重置密码、邮箱更换、重发激活邮件）和以前一样返回 `500 config.public_site_url_required`，面板也会隐藏重置密码和更换邮箱的入口（公开标志 `mail_delivery_configured` 改为 `mail_links_available`：邮件发送和 `public_site_url` 都已配置）。设置页在 `public_site_url` 为空时拒绝开启 `auth_register_activation_enabled`，在它开启时拒绝清空 `public_site_url`。已存有这种组合的站点仍能启动，服务器日志会输出一条写明该设置的 ERROR：升级后请设置公开站点地址；在此之前，注册激活、重置密码等会返回配置错误。
  - 邮件已发送和投递失败的审计记录带有 `details.correlation_id`，与触发该邮件的请求审计记录使用同一个键。
  - SMTP 服务器永久拒收的邮件（除认证失败外的 5xx 回复），或收件人地址无法解析的邮件，在第一次尝试时即判为失败，不再重试到次数用尽。
  - 管理概览中的活跃启动器令牌数，包含因档案改名而暂时失效的令牌：它们仍是有效会话。
  - 登录拒绝统一回答 `auth.credentials_failed`；被禁用和待激活的账号不再有单独的错误码，无论密码是否正确。旧密码哈希在下次登录时升级。
  - 设置取值范围：访问令牌和刷新令牌有效期 ≤ 365 天；链接有效期 ≤ 30 天；冷却时间 ≤ 1 天；验证码有效期 ≤ 1 小时；审计保留 ≤ 36500 天（`0` 表示永久保留）；任务保留按整天计（`0` 表示永久保留）；维护间隔 60 秒到 1 天。**激活链接有效期（`auth_register_activation_ttl_secs`）至少 10 分钟，修改对之后的注册生效。** 已存值超出范围会拒绝启动并给出键名，升级会先转换的维护类设置除外（见维护类设置一条）。
  - 无效的 `trusted_proxies` 条目和无法表示的限流档位会拒绝启动；会检查 Redis 淘汰策略。首尾带空白的主密钥会被拒绝。首次启动会重写 `config.toml`（备份为 `config.toml.bak-*`）；`ASTER__CONFIG_SYNC__TOPIC` 会被拒绝。数据库错误不再暴露驱动文本。
  - 外部登录：不再按邮箱自动关联（邮箱已占用时提示"先登录再关联"）；`auto_provision_enabled` 改为账号创建方式，`auto_link_verified_email_enabled` 已移除；受信任的 Microsoft 租户改存租户 UUID（请启用 `xms_edov` 可选声明）；提供方接口仅限管理员，运营人员失去外部认证提供方权限；提供方密钥加密保存。 `require_email_verified` 同样移除（提供方是否为地址担保取决于其已验证声明、新增的权威域名和类型）。提供方密钥用新的 `[secrets] master_key` 加密保存，该密钥首次启动时生成：同一数据库的所有实例必须使用同一把密钥，`database-migrate` 通过 `--master-key` 接收。已绑定的身份随提供方一并删除。
  - 已保存的选项损坏的外部登录提供方会拒绝登录（`external_auth.provider_misconfigured`），直到管理员修复；管理后台的提供方列表会标记它（`options_unreadable`），重新保存其选项即可修复。
  - SMTP 密码和 Yggdrasil 签名密钥同样用 `[secrets] master_key` 加密保存，首次启动会加密已有的值。管理 API 从不返回它们，只报告是否已设置（`sealed`）；SMTP 密码在设置页替换或清除，签名密钥只能通过轮换 action 更换，签名公钥不再能直接写入。主密钥丢失后需要重新填写 SMTP 密码并轮换签名密钥。
  - 外部登录页面：登录页上的密码绑定已移除。本站已有账户使用该邮箱时，账户本人登录后在新的绑定页（`/app/external-auth/link`）绑定外部账户；提供方无法担保的邮箱在 `/app/external-auth/confirm-email` 通过邮件确认，且须在发起登录的浏览器中完成。API：移除 `POST /api/v1/auth/external-auth/password-link`；`email-verification/start` 接收 `{pending, email}`，`email-verification/confirm` 改为携带 `{pending, token}` 的 `POST`；新增 `GET`/`POST /api/v1/auth/external-auth/link`（其描述以 `address: {kind, email}` 给出提供方报告的邮箱，`kind` 为 `none`、`no_other_account` 或 `another_account`）与 `POST /api/v1/auth/external-auth/link/decline`。邮件确认链接的密钥放在 URL 片段中（`#token=…&pending=…`）。外部登录的 cookie 由 AsterForge 设置和清除（HTTPS 下带 `__Host-` 前缀）。
  - 由页面发起的外部登录步骤（`POST /api/v1/auth/external-auth/{kind}/{provider}/start`、`email-verification/start`、`email-verification/confirm` 和 `link/decline`）要求请求来自本站页面：`Origin`、`Referer` 或 `Sec-Fetch-Site` 指向不受信任的来源，或者完全没有这些头时，返回 `403 forbidden`。浏览器会自动带上这些头；直接调用这些步骤的非浏览器客户端会收到 `403`。
- **面板会话改用 AsterForge 的浏览器会话** — 客户端和运维需要相应调整:
  - `POST /api/v1/auth/refresh` 只读取 refresh cookie,不再接受请求体里的 `refresh_token`。
  - 会话 cookie 改名为 `ygg-access`、`ygg-refresh` 和 `ygg-csrf`,HTTPS 下带 `__Host-` 前缀;`GET /api/v1/public/frontend-config` 新增 `csrf_cookie_name`,面板从这里读取 CSRF cookie 名。升级后所有人需要重新登录。
  - 删除了 `auth_cookie_secure` 设置和 `[auth].bootstrap_insecure_cookies`:cookie 属性由每个请求自己的协议决定。
  - 新密码限定为 8 到 128 个可打印 ASCII 字符;已有密码仍然可以登录。
  - 账号处于待完成的访问复核时，登录返回 `409 auth.access_review_pending`,启动器的 `authenticate` 返回同样原因的 `ForbiddenOperationException`。
  - `auth-session-cleanup`、`yggdrasil-token-cleanup` 和 `contact-verification-token-cleanup` 三个任务已删除，改由 AsterForge 的 `com.astercosm.forge.auth.upkeep` 按维护间隔清理已结束的会话、启动器 token 和过期链接。
  - `auth_register_activation_ttl_secs` 修改后不需要重启，下一次注册就生效。

- **维护类设置改由 AsterForge 的 upkeep 执行** — 审计日志和邮件 outbox 的清理改为 AsterForge 的 upkeep 任务，按维护间隔运行;产品自己的审计清理任务已删除。不可逆迁移 `m20261210_000006_legacy_maintenance_settings` 会让已存的值保持旧版本实际执行的效果，并在 INFO 日志里记下每个被修改或新增的值。
  - `audit_log_retention_days`:`0` 现在表示永久保留审计记录;负数和非整数在写入时会被拒绝。旧版本对已存的 `0`、负数、非整数或读不出来的值实际按 90 天执行，所以升级时把这些值改为 `90`;正整数保持原值(最大 36500)。
  - `maintenance_cleanup_interval_secs` 只接受 60 到 86400 秒。升级时把已存的值钳到这个范围内(小于 60 改为 60,大于 86400 改为 86400);0、负数、非整数或读不出来的值改为旧版本实际执行的 `3600`。超出范围的新值在写入时会被拒绝。
  - 新增设置 `mail_outbox_retention_days`(`0` 表示永久保留):超过这个天数的已投递、失败或被取代的邮件 outbox 记录会被删除。已有站点和以前一样保留所有 outbox 记录：升级时为它们写入 `0`;想开始清理的话，把它设成一个天数。全新安装默认 30 天。
  - 管理概览：系统健康状态改为读取定时检查的最近一次运行结果。`system_health.components` 每项对应一个检查(`system_health_check`、`yggdrasil_storage_consistency`);删除了 `system_health.task_id` 和各项的 `details`。

- **后台任务改由 AsterForge 的任务队列执行** — Yggdrasil 自己的任务表和调度器已删除。材质预览作为 AsterForge 队列上的一种任务运行，名称不变，仍是三次尝试。不可逆迁移 `m20261210_000007_import_background_tasks` 把所有任务搬进 AsterForge 的表，保留 id、状态、尝试次数、结果和时间，然后删除 `background_tasks`。定时维护任务的运行历史(`system_runtime` 任务)不搬，由定时任务自己的运行状态取代。升级前请停掉所有实例。
  - `task_retention_hours` 改为 `task_retention_days`(`0` 表示永久保留已结束的任务)。升级时把已存的值向上取整到整天(`ceil(小时 / 24)`:1 到 24 小时变成 1 天，25 小时变成 2 天);0、负数、非整数或读不出来的值写入 1 天，也就是旧版本实际执行的 24 小时。没有存值时默认 1 天。每个被转换的值都会记一条 INFO 日志。
  - 删除 `background_task_max_attempts`:每种任务自己决定尝试次数。启动时会删掉已存的这个键。
  - 管理端任务 API:列表按从新到旧排序，只用 `after_id` 翻页(删除 `after_updated_at`);每项带 `entry` 字段：`"task"` 表示后面是任务的各字段,`"undecodable"` 表示这个版本读不出的已存任务，只带 `id`。新增状态 `canceling`。删除 `expires_at`。删除 `system_runtime` 类型及其 payload、结果和展示码。新增 `POST /api/v1/admin/tasks/{id}/cancel`,请求取消排队中或运行中的任务(审计动作 `task_cancel`)。

- **站点拆分为首页与 `/app` 应用，旧面板地址失效** — 玩家与管理面板移到 `/app/*`，其余路径都属于首页一侧，默认就是原有的公开入口页（在 `/` 提供）。路由只看第一个路径段：未知的 `/app/*` 路由回到 `/app`；首页一侧在默认的 `builtin` 模式下，未匹配的无扩展名路径回到 `/`（`/missing.png` 这类缺失文件返回 404，API 和健康检查路径从不属于首页一侧），`landing_mode = "disabled"` 时则跳到 `/app`。旧面板地址没有指向新地址的兼容重定向，因此指向 `/account`、`/account/*`、`/admin/*`、`/login`、`/settings/security` 等旧地址的书签和链接现在会落到 `/`（首页关闭时落到 `/app`）；新位置是加上 `/app` 前缀的同名路径（`/app/account`、`/app/admin/*`、`/app/login`、`/app/settings/security` 等）；`/` 仍然显示公开入口页。公开材质库保留在以往版本发布的地址 `/textures` 与 `/textures/{id}`，现在属于首页一侧：默认的 `builtin` 首页提供它，换成其他首页模式时这两个路径归该首页处理(自定义首页可基于公开的材质库接口自行实现)。服务端生成的链接（重置密码与邀请邮件、联系方式验证、外部登录的返回与错误跳转、Yggdrasil `meta.links.register`）均改为 `/app/...`。升级前已经发出的重置/邀请邮件仍是旧地址，升级后请重新发送。API 和 Yggdrasil 协议地址不变（外部登录回调改为所有提供方共用一个地址，见上文），`/` 继续返回 `X-Authlib-Injector-API-Location`（现在 `HEAD` 也会返回）。旧版本注册在 `/` 的 Service Worker 会被自注销的 `/sw.js` 自动清理。

- **材质 schema 与审核寻址** — 合并后不可回滚的迁移 `m20261129_000001_texture_assets_and_blobs` 把对象元数据移入 `minecraft_texture_blobs`,收藏关系移入 `wardrobe_items`,审核历史移入 `texture_library_rounds`,并删除被吸收的材质列。启动时的升级沿用现有的 Forge 迁移锁;SQLite 升级使用单个写连接,提交前校验外键,无论成功还是失败都恢复原来的外键约束模式。升级前请备份数据库和对象存储,回滚需要恢复该备份。审核端点改为 `/admin/texture-library/rounds/{round_id}/approve|reject|unpublish`,请重新构建面板并更新客户端。新上传使用不可变的 `{shard}/{hash}/{generation}.png` 对象 key;已有对象 key 仍可读取。

- **登录与衣柜 API 响应变化** — 客户端需要处理以下状态变化:
  - `POST /api/v1/auth/login`:禁用或待激活账号与未知账号一样返回 `401 auth.credentials_failed`,不再有单独的错误码(见上方 AsterForge beta.1 条目)。
  - `POST /api/v1/auth/login` 与 Yggdrasil `POST /authserver/authenticate` 在标识符处于登录失败退避期间可能返回 `429` 并带 `Retry-After` 头(Web API 为 `rate_limited` 信封,Yggdrasil 为 `TooManyRequestsException`)。
  - 把衣柜材质的模型改成拥有者已收藏的材质/模型组合时返回 `400 wardrobe.texture_duplicate`。(#91、#96)

- **凭据与认证流程端点的按 IP 限流** — `rate_limit.auth` 档(默认每个客户端 IP 突发 5 次,之后每 2s 一次)现在真正保护 Web 登录、初始化、注册及重发激活邮件、联系方式验证、密码重置与修改、邀请、邮箱变更及重发、Passkey 登录、外部认证流程端点,以及 Yggdrasil `authenticate` 与 `signout`;此前它没有接到任何路由。超限时返回 `429` 并带 `Retry-After`(Web API 为 `rate_limited` 信封,Yggdrasil 为 `TooManyRequestsException`)。Yggdrasil `refresh`、`validate`、`invalidate` 保持豁免,启动器(HMCL、PCL)刷新和校验 token 不会被限流;站点会话刷新不走此档,改为较宽松的 `api` 档(#122)。客户端 IP 只采信 `network_trust.trusted_proxies` 内对端提供的 `X-Forwarded-For`;部署在反向代理之后时必须把代理列入其中,否则所有玩家会共用代理地址的桶。该限流先于验证码和登录失败退避执行,并跟随 `rate_limit.enabled`。限流状态现由所有 HTTP worker 共享。`[rate_limit.*]` 某一档只写一个字段时,另一个字段现在取该档自己的默认值(此前所有档缺省的 `burst_size` 都变成 60、`seconds_per_request` 变成 1)。共享同一出口地址(NAT、学校、局域网活动)的玩家共用一个桶,此类站点应调大 `rate_limit.auth.burst_size`。(#119)

- **登录退避按标识符与客户端来源计数** — 登录退避现在按提交的标识符与客户端来源(IPv6 取 /64)分别计数,一个来源的失败不再延迟其他来源的登录。每次密码尝试(面板登录、Yggdrasil `authenticate` 与 `signout`)还会跨来源消耗该标识符的一个令牌桶,档位为 `rate_limit.auth`;Yggdrasil 自己为 `authenticate` 和 `signout` 设的按用户名令牌桶已移除(两者现在共用该标识符的额度)。按 IP 的 `rate_limit.auth` 档与 Web 登录验证码不变。

- **按 IP 的 `public` 与 `api` 档已生效** — `rate_limit.public`(默认突发 30 次,之后每秒一次)现在保护站点的匿名读取:材质库浏览(`texture-library/tags`、`/textures`、`/textures/{id}`)、`public/frontend-config`、`auth/check`、验证码策略与签发,以及外部认证 provider 列表。`rate_limit.api`(默认突发 120 次,之后每秒一次)现在保护需要会话认证的站点 API:账号、权限、Minecraft 档案、衣柜、材质库复制与举报、`auth/me`、`auth/refresh`、`auth/logout`、个人资料与头像、会话、Passkey 管理和外部认证绑定;Yggdrasil 材质上传/删除 API(`PUT`/`DELETE /api/user/profile/{uuid}/{type}`)使用相同阈值、独立的桶,并返回 `TooManyRequestsException`。此前这两档没有接到任何路由。每档按客户端 IP 一个桶,由该档全部路由共享,与其他档互不影响;每条路由最多属于一档,限流先于认证执行。超限时返回 `429` 并带 `Retry-After`。启动器与游戏服务器流量(metadata、`join`/`hasJoined`、档案与名称查询、`minecraftservices`、token 的 refresh/validate/invalidate、材质字节)以及生成的材质预览不受任何档限制,游戏服务器从同一地址解析大量玩家时不会被限流。大量用户共享出口地址的站点应调大这两档的 `burst_size`。(#122)

- **`[texture_storage]` 配置节会被拒绝** — `config.toml` 里仍写着 v0.1.0-alpha.6 之前的 `[texture_storage]` 节时，启动按未知字段报错拒绝；请把该节改名为 `[object_storage]`。改名与迁移步骤已在 v0.1.0-alpha.6 公告，兼容别名此后又经历了 v0.1.0-beta.1 与 v0.1.0-beta.2 两个升级窗口。（#170）

- **外部认证请求的旧字段别名已移除** — 管理 provider API 不再接受 `authorization_url` 的旧别名 `authorize_url`（provider 创建、更新和试参）与 `provider_kind` 的旧别名 `kind`（provider 试参）：创建与更新现在按未知字段返回 `400`，试参则直接忽略。请发送 `authorization_url` 与 `provider_kind`，管理面板本就如此。外部登录的 start 请求体（`POST /api/v1/auth/external-auth/{kind}/{provider}/start`）移除从未被读取的 `redirect_uri` 字段——回调跳转目标由服务端从公开站点 URL 推导，仍发送 `redirect_uri` 的旧缓存页面不受影响（未知请求字段会被忽略）。（#170）

- **启动时修复仅早期发布写入的存量数据** — 本次发布后的首次启动会重写两种现行发布不再写入的形态。`branding_description` 仍是服务模板占位文案（"Reusable Aster service foundation" 及其变体）的站点，会被改写为当前默认值，从未自定义描述的站点不再显示模板演示文案；自定义过的描述永远不会命中。早于 per-kind options 写入的 Microsoft 外部登录 provider，会把嵌在存量 `issuer_url` 里的 tenant 回填进 `options.microsoft.tenant` 并清空 URL 列——即管理表单今天保存的形态；无论回填与否登录本就正常。无法解析的行保持原样并给出警告（管理员重新保存该 provider 即可修复），修复过程幂等。（#170）

- **审计枚举改由 Forge 的 `str_enum!` 声明** — `AuditAction` 和 `AuditEntityType` 从本地的 `define_audit_wire_enum!` 宏切换到 AsterForge 的 `str_enum!`,全组织只用一套字符串枚举 API。wire 契约不变:所有存储字符串、`Display` 形式和序列化 JSON 值逐字节相同,由覆盖全部 89 个动作的 golden fixture 钉住。`AuditAction::COUNT`、`AuditAction::index()` 和 `AuditAction::from_str_name()`(以及 `AuditEntityType` 的对应项)已移除——用 `ALL.len()`、对 `ALL` 的位置查找和 `FromStr`。(#193)

### Changed

- **验证码图片改由新的 `captcha-rs` 1.x 引擎绘制** — 可视化验证码改用重写后的 captcha-rs 1.x 引擎渲染(多字体池、新的干扰与波浪效果)，验证码图片外观会有变化。API 契约不变:`challenge_id`、`data:image/jpeg;base64,` 图片载荷、`mime`、`expires_in`、字符集与答案哈希都保持原样，各预设参数(高度、复杂度、扭曲、干扰线/椭圆数量、JPEG 质量)在新引擎下含义不变。上游没有兼容的 0.x 版本；1.x 是重写，不是演进。

- **启动器令牌随账号的会话一起结束** — 网站上的"登出其他会话"(`DELETE /api/v1/auth/sessions/others`)会在同一事务里结束该账号全部的启动器会话，启动器需要重新登录。返回的 `removed` 和审计记录都计入两者(记录里的 `launcher_removed` 是其中启动器会话的数量)。服务器的 `hasJoined` 只在发起 `join` 的启动器会话仍然有效、账号仍可登录且没有被禁止使用 Yggdrasil 时才返回玩家。必须先修改密码的账号在启动器 `authenticate` 时会得到明确提示:`403 ForbiddenOperationException`,errorMessage 为 "Change your password on the website before signing in to the launcher.",不再是"用户名或密码错误"。

- **启动器登录有了自己的限流档** — Yggdrasil `authenticate` 与 `signout` 改读新增的 `[rate_limit.yggdrasil_auth]` 档(默认每个客户端 IP 突发 20 次，之后每秒一次),不再借用 `rate_limit.auth`(突发 5 次，之后每 2s 一次)。同一出口地址后的玩家会一起在启动器里添加账号，站点那档更紧的限制会拒绝他们。站点登录仍走 `rate_limit.auth`,每次密码尝试都要经过的按用户名尝试桶也仍跟随它。`config.toml` 里没有这一节时取默认值。

- **Redis 故障期间的登录限流** — 共享的 Redis 存储不可用时,登录相关限流(面板凭据接口、Yggdrasil `authenticate` 与 `signout`,按地址和按用户名)改为在各实例本地继续计数,不再拒绝请求。单实例部署没有变化;多实例部署在 Redis 恢复前由各实例分别执行限额。

- **显式的材质生命周期** — 逻辑资产共享按引用计数的物理 blob;上传预留、发布与可重试的清理是相互独立的状态,延迟的清理不会删除重新上传的代次。删除资产时在事务内移除依赖记录,即使提交确认丢失也会使缓存投影失效。审核对话框保留打开时的轮次标识,举报指向实际被举报的那次发布,而不是之后的重新提交。历史上重复的资产、档案绑定、标签和审核记录在迁移后都会保留。离线数据库迁移按依赖顺序复制新的产品表,并保持对目标的独占会话。

- **材质 blob 反查命中自校验** — 共享的 hash → blob 反查缓存命中后,先用一条走索引的查询回 DB 确认再返回;陈旧条目会被删除并重新回填。失效丢失或与写入竞争时只多一次读:删除提交之后才开始的反查,在共享缓存的任何节点上都不会再解析到已删除材质或已退役的 blob 代次(提交前已完成校验的在途请求仍可能完成)。内容寻址的字节 LRU 不变。已评估 AsterDrive 的事件总线失效方案并决定不采纳:`CommitEffects` 已按事务结果集中失效(见 `developer-docs/zh-CN/architecture/caching.md`)。(#89)

- **衣柜条目按拥有者与材质指纹唯一** — 迁移 `m20261130_000001_wardrobe_item_fingerprints` 新增 `wardrobe_items.fingerprint`(`{type}:{model}:{hash}`)及 `(user_id, fingerprint)` 唯一索引,覆盖 SQLite、PostgreSQL 与 MySQL。已存在的重复条目保留而不合并:texture id 最小的条目保留指纹,其余条目以 NULL 指纹照常工作。历史绑定注册扫描改为在拥有者行锁下通过「插入或取胜者」的 upsert 完成转化/改绑,扫描顺序与并发上传都不会再产生第二个条目,已有条目的展示名也不会被覆盖。把衣柜材质的模型改成拥有者已收藏的组合时返回 `400 wardrobe.texture_duplicate`。该迁移可回滚。(#91)

- **账号级登录失败退避** — Web 登录与 Yggdrasil `authenticate` 按提交的标识符与客户端来源退避(见破坏性变更):15 分钟内第 3 次失败起拒绝 2s,逐次翻倍至 60s,以各 API 现有的限流形态返回 `429` + `Retry-After`。未知标识符与密码错误同样计数,密码正确但账号被禁用、待激活或封禁时不计数且清零;验证码先于退避校验;被拦截的尝试不计数也不延长退避;登录成功即重置。Yggdrasil `authenticate` 改为先校验密码再判断账号状态,未知、禁用、待激活、被封禁账号的拒绝耗时一致。跟随 `rate_limit.enabled`,需要 memory 或 Redis 缓存。(#96)

- **运维 CLI 构建** — 默认构建、发布二进制和容器镜像均启用 `operations-cli`。使用 `--no-default-features --features server` 构建仍支持 `serve`、`version` 和管道输入的 `hash-password`。终端掩码输入需要 `operations-cli`。（#70）

- **邮件按收件人的档案展示名称呼** — 问候邮件(注册激活、邮箱更换确认、密码重置及其通知、邮箱更换通知、登录邮箱验证码、新增登录方式提醒)此前即使用户有档案展示名也用用户名称呼，信封的 To 名同样如此。现在这些邮件带 `display_name` payload 字段并以此称呼；To 名按同一规则解析：档案展示名已设置且非空白时用它，否则用用户名。`{{username}}` 对自定义模板仍然可用，字段出现之前存量的模板行走 serde 默认值、按用户名称呼，HTML 问候会转义名字，管理端模板目录补充了新变量的说明(中英文)。（#131）

- **文档站迁到 Astro Starlight** — 用户与部署文档、开发者文档构建为两个 Astro Starlight 站点，合并为一个静态产物（`/` 与 `/developer`），使用目录路由、规范化内部链接、跨软导航的稳定外壳，CI 同时构建两个站点。(#171)

- **超长测试文件按领域拆分为子模块** — 3725 行的数据库迁移 CLI 测试二进制拆为薄的根文件加按组划分的模块（apply 与续传、跨后端、预检与端点、索引校验、外键、值保真），共享的测试状态组装、限流/缓存助手和时钟移入独立子模块，每个文件保持 1000 行以内。纯移动：测试列表与 nextest overrides 不变。(#166、#184)

- **依赖升级** — `sysinfo` 对齐 Forge 的 0.40（此前锁文件里 0.39.6 与 Forge metrics pin 拉入的 0.40.4 并存），protocol crate 从 `http` 0.2 升到 1.6（actix-web 4.24 要求协议边界的具体状态码），前端面板 18 个直接依赖在大版本线内升级（React 19.3、Vite 8.4、TypeScript 7.1、Tailwind 4.3、Vitest 5.1 线；`@base-ui/react` 和 `msw` 落后一个版本以遵守 24 小时供应链冷却期）。captcha-rs 1.1 与 rsa 0.10 的升级有各自条目。(#229、#231、#233)

### Fixed

- **所有数据库上玩家名都不区分大小写唯一** — 新建档案或改名时，名字和其他档案只差大小写会被拒绝（`minecraft_profile.name_taken`）。档案带有 Forge 的名字 key 并建了唯一索引，所有按名字的查找（Yggdrasil 按档案名登录、按名字批量查询档案、管理后台名字过滤）都忽略 ASCII 大小写，返回存储的写法。`database-migrate` 会复制这个 key。(#174)

- **被拒绝的管理端材质删除返回 `403`** — 管理端删除材质(档案材质、按哈希删除或材质库材质)被拒绝时，接口现在返回 `403`,不再返回 `500`。

- **待确认的邮箱更换不再跟随被移动的地址** — 待确认的邮箱更换绑定在请求发起时账号已确认的地址上。管理员在有更换待确认时移动地址（`PATCH /api/v1/admin/users/{id}` 传 `email`），该待确认更换会被丢弃、寄出的链接随之失效：确认返回 `400 auth.link_not_valid`，重发返回 `404 auth.email_change_not_pending` 且不寄新邮件，账号保留管理员设置的地址。用户重新登录后再发起新的更换。(#138)

- **衣柜指纹重写会先取拥有者锁** — `update_wardrobe_metadata_for_user` 此前只持有资产行锁就重写条目的指纹，同一拥有者的另一资产并发收藏时会在 `(user_id, fingerprint)` 唯一索引上撞到这次重写，而不是像其他所有拥有者级的衣柜写操作那样在拥有者的档案行上串行化；索引让两行保持不同，但收藏的时间戳排在未提交的重写之后变旧。现在拥有者锁先于资产行锁获取，与上传、绑定资产收藏和材质库复制已有的顺序一致；拥有者已被清理时报资产不存在。(#191)

- **迟到的 `/auth/me` 响应不再覆盖已切换的会话** — `refreshUser()` 在读取 `/auth/me` 前捕获会话代数，请求在途时发生了会话切换就丢弃该响应，与刷新后身份复查已有的守卫相同；面板切换账号后才到达的响应不再覆盖新会话的状态。材质库分页测试也改为先等待第二页行渲染再断言标题，不再让整树角色查询和默认 findBy 超时赛跑。(#177、#179)

### Security

- **服务端错误按类别文本回答** — 响应体此前对每个状态都携带错误自身的 message，包括 5xx 这些 message 是内部诊断文本的类别。错误层现在对每个变体做一次穷尽的分类：服务端故障（数据库、配置、内部）以 error 级记录日志、按类别的固定文本回答；预期内的失败——面向客户端的 4xx message、邮件传输的脱敏展示、后台任务的固定文本——以 warn 级记录并保留其 message。分类是一个不带通配分支的 match，新增变体在编译期就要声明自己的级别和文本。(#149、#219)

- **`rsa` 升级到稳定的 0.10 线** — 候选版本升级为 rsa 0.10.0（经 webauthn-rs 0.6.3 的 crypto-glue 0.2.3 重新接受），修复 RUSTSEC-2023-0071；弃用的 `RsaPrivateKey`/`RsaPublicKey` 别名改为 `PrivateKey`/`PublicKey`，并删除 `deny.toml` 中的 ignore。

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

[Unreleased]: https://github.com/AsterCommunity/AsterYggdrasil/compare/v0.1.0-beta.6...HEAD
[v0.1.0-beta.6]: https://github.com/AsterCommunity/AsterYggdrasil/compare/v0.1.0-beta.5...v0.1.0-beta.6
[v0.1.0-beta.5]: https://github.com/AsterCommunity/AsterYggdrasil/compare/v0.1.0-beta.4...v0.1.0-beta.5
[v0.1.0-beta.4]: https://github.com/AsterCommunity/AsterYggdrasil/compare/v0.1.0-beta.3...v0.1.0-beta.4
[v0.1.0-beta.3]: https://github.com/AsterCommunity/AsterYggdrasil/compare/v0.1.0-beta.2...v0.1.0-beta.3
[v0.1.0-beta.2]: https://github.com/AsterCommunity/AsterYggdrasil/compare/v0.1.0-beta.1...v0.1.0-beta.2
[v0.1.0-beta.1]: https://github.com/AsterCommunity/AsterYggdrasil/compare/v0.1.0-alpha.6...v0.1.0-beta.1
[v0.1.0-alpha.6]: https://github.com/AsterCommunity/AsterYggdrasil/compare/v0.1.0-alpha.5...v0.1.0-alpha.6
[v0.1.0-alpha.5]: https://github.com/AsterCommunity/AsterYggdrasil/compare/v0.1.0-alpha.4...v0.1.0-alpha.5
[v0.1.0-alpha.4]: https://github.com/AsterCommunity/AsterYggdrasil/compare/v0.1.0-alpha.3...v0.1.0-alpha.4
[v0.1.0-alpha.3]: https://github.com/AsterCommunity/AsterYggdrasil/compare/v0.1.0-alpha.2...v0.1.0-alpha.3
[v0.1.0-alpha.2]: https://github.com/AsterCommunity/AsterYggdrasil/compare/v0.1.0-alpha.1...v0.1.0-alpha.2
[v0.1.0-alpha.1]: https://github.com/AsterCommunity/AsterYggdrasil/releases/tag/v0.1.0-alpha.1
