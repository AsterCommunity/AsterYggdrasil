---
title: "升级与版本迁移"
description: "AsterYggdrasil 升级与版本迁移：升级前备份、Docker 与 systemd 升级步骤、beta.3 账号内核迁移清单、升级后验证和回滚方法。"
---

这一篇覆盖 AsterYggdrasil 的版本升级流程：升级前要备份什么、Docker 和 systemd 各自怎么升、从 beta.2 及更早升级的迁移清单、升级后怎么验证、出问题怎么回滚。按你的部署方式和版本往下找对应章节即可。

:::caution[升级前先备份]
升级可能包含数据库 migration 和配置项迁移；beta.3 的账号内核迁移不可回滚，出问题只能恢复备份。升级前请把数据库、`config.toml` 和对象存储作为一组完整备份，步骤见[备份与恢复](/ops/backup/)。
:::

## 升级前先做这几件事

不管用哪种部署方式，升级前都该做：

1. **看 [更新日志](https://github.com/AsterCommunity/AsterYggdrasil/blob/master/CHANGELOG.md) 对应版本段**——重点看 Changed / Removed / Deprecated 三节。
2. **完整备份一次**——数据库、`config.toml`（含 `secrets.master_key`）、对象存储要作为一组备份，见[备份与恢复](/ops/backup/)。
3. **安排停机窗口**——停掉所有实例再升级，不支持滚动升级；cluster 多实例要在同一个窗口统一升级，避免新旧版本混跑。旧版本停止时正在发送的邮件会被丢弃，不会重试。
4. **先在测试环境完整跑一遍升级流程**，再动生产实例。

## Docker 升级

最常见也最简单的场景。固定版本 tag 或 digest 的实例，升级就是有意识地修改 digest：

```bash
docker pull ghcr.io/astercommunity/asteryggdrasil:v0.1.0-beta.3
docker inspect --format '{{index .RepoDigests 0}}' ghcr.io/astercommunity/asteryggdrasil:v0.1.0-beta.3
# 把 compose 里的 image 改成新 tag 或 digest，然后：
docker compose up -d
docker compose logs -f asteryggdrasil
```

跟随 `edge` 的实例 `docker compose pull && docker compose up -d` 即可。tag 分类、digest 钉扎和 cosign 验签见 [Docker 部署](/deploy/docker/#选择镜像-tag)。启动日志里会看到 migration 阶段的输出；确认没有 migration 错误、服务正常监听之后再把流量放回来。

## systemd / 二进制升级

```bash
# 1. 停服务
sudo systemctl stop asteryggdrasil

# 2. 备份当前二进制（万一要回滚）
sudo cp /usr/local/bin/aster_yggdrasil /usr/local/bin/aster_yggdrasil.bak

# 3. 替换二进制
sudo install -m 0755 ./aster_yggdrasil /usr/local/bin/aster_yggdrasil

# 4. 启动
sudo systemctl start asteryggdrasil

# 5. 看日志，确认 migration 跑完
sudo journalctl -u asteryggdrasil -f
```

启动时 schema migration 自动执行，migration 报错会让启动失败，按[故障排查](/ops/troubleshooting/)对照。unit 写法与 `TimeoutStopSec` 见[单实例 systemd](/deploy/systemd/)。

## 页面和服务端来自同一个程序

站点前端、管理后台和服务端编译在同一个二进制里。正常升级就是升级同一个镜像或二进制，页面和服务端一起更新，不需要单独部署静态资源。用[自定义前端](/admin/custom-frontend/)替换过内置页面的，升级时让页面资源和服务端来自同一个版本——混用会出现"页面还是旧的、服务已经是新的"半更新状态。升级后页面看起来不对时，先确认服务到了预期版本，再强制刷新浏览器缓存。

## 从 beta.2 及更早升级到 beta.3

beta.3 是第一个运行在 Forge 账号内核上的版本：账号、会话、邮件、审计、配置和后台任务迁到 AsterForge 的共享表，首次启动就地迁移数据库。这不是一次换个镜像重启就完事的升级：迁移不可回滚，出问题只能恢复备份；升级后所有人要在面板和每个启动器里重新登录，升级前寄出的激活、密码重置、邮箱更换链接都不再可用。请把这一节从头读完，逐条确认"升级前"清单，再动手。

> **AsterForge 依赖。** 这个版本通过 git 提交依赖 AsterForge，等 AsterForge 0.1.0-beta.1 发布后切回 crates.io。这不影响下面的升级步骤。生产实例请只升级到已发布的版本；开发分支的构建只用于测试。

### 升级前清单

1. **停掉所有实例。** 不支持滚动升级。请安排维护窗口：旧版本停止时正在发送的邮件会被丢弃，不会重试。
2. **备份数据库和对象存储。** 迁移不可回滚；回滚只能恢复备份。
3. **检查只有大小写不同的用户名。** 用户名会变为小写。如果两个账号会冲突（`Steve` 和 `steve`），升级拒绝启动，列出每组冲突，不做任何修改。请先在旧版本中把每对里的一个改名。
4. **检查只有大小写不同的玩家名（Minecraft 档案名）。** 玩家名从这个版本起不区分大小写唯一。如果两个档案的名字只差大小写（`Steve` 和 `steve`），升级拒绝启动：报错列出每组冲突的档案 id 和名字，和用户名冲突一起报出，不做任何修改，也不会自动改名。可以提前查出这些档案和所属账号（`user_id`）：`SELECT id, user_id, name FROM minecraft_profiles WHERE LOWER(name) IN (SELECT LOWER(name) FROM minecraft_profiles GROUP BY LOWER(name) HAVING COUNT(*) > 1) ORDER BY LOWER(name), id;` 请把每组里除一个以外的档案改名后再升级：在旧版本的管理后台改，或执行 `UPDATE minecraft_profiles SET name = '<新名字>' WHERE id = <id>;`（3 到 16 个 ASCII 字母、数字或 `_`，不区分大小写唯一）。如果升级已被拒绝，需要改名的账号和档案会打印到 stderr，不写入日志（用 `docker logs` 或服务管理器的日志查看）；这时请用数据库客户端改名，因为旧版本可能读不了这次启动补全过的 `config.toml`。
5. **检查主密钥。** 首尾带空白的主密钥会在启动时被拒绝。请去掉密钥（以及设置它的环境变量）里的空白。
6. **按新的取值范围检查已保存的设置**（见下）。超出范围的已存值会拒绝启动，并给出键名。
7. **从环境中删除 `ASTER__CONFIG_SYNC__TOPIC`**：配置重载主题不再是可配置项，该变量会被拒绝。
8. **为新的主密钥 `[secrets] master_key` 做好准备。** 首次启动会生成它并保存到 `config.toml`（环境变量 `ASTER__SECRETS__MASTER_KEY` 已设置时除外）。请和数据库一起备份：共用同一个数据库的所有实例必须使用同一个密钥。SMTP 密码、Yggdrasil 签名密钥和外部登录提供方的客户端密钥都用它加密存储，首次启动会把已有的值加密。密钥丢失后，需要重新填写 SMTP 密码和客户端密钥，并轮换签名密钥（启动器随后从 metadata 获取新的公钥）；用其他密钥启动会被拒绝，并指明 `secrets.master_key`。`database-migrate` 需要同一个密钥，通过 `--master-key`（或 `ASTER_CLI_MASTER_KEY`）传入。
9. **检查密钥是否还是示例值。** `config.toml` 中或经 `ASTER__AUTH__JWT_SECRET`、`ASTER__SECRETS__MASTER_KEY` 设置的 `auth.jwt_secret`、`secrets.master_key`,如果仍是 `config.example.toml` 附带的示例值，启动会被拒绝。删掉该值(或取消设置该变量),下次启动会随机生成并写入 `config.toml`。多实例部署时，所有实例要设成同一个值。
10. **`auth.mfa_secret_key` 会自动移除，无需处理。** 这个密钥从未被任何功能使用。下次启动会自动把它从 `config.toml` 中删除（原文件备份为 `config.toml.bak-*`）。仍设置环境变量 `ASTER__AUTH__MFA_SECRET_KEY` 会拒绝启动，请取消设置该变量。
11. **登记新的外部登录回调 URL。** 所有提供方现在都回到同一个回调 `https://<公开站点地址>/api/v1/auth/external-auth/callback`，不再是 `/api/v1/auth/external-auth/{kind}/{provider}/callback`。升级前，把它加进身份提供方处登记的每个 OIDC/OAuth2 客户端的重定向 URI（用户登录所用的每个公开站点 URL 来源各登记一次）；升级后再删掉旧的按提供方区分的 URI。旧的回调路径返回 404。

拿不准就先用一份备份在测试环境把整个升级流程跑一遍，再动生产实例。

### 用户可见的变化

- **所有人需要重新登录**，包括面板和每个启动器。旧的面板会话和启动器令牌都不再有效。
- **面板移到 `/app`，旧面板地址失效。** 面板页面现在在 `/app/*` 下（如 `/app/account`、`/app/admin/users`），其余路径属于首页一侧；指向 `/account`、`/admin/*`、`/login` 等旧地址的书签和链接不再有效，也不会自动重定向。公开材质库仍在 `/textures`。
- **待处理的链接失效。** 升级前寄出的激活、密码重置、邮箱更换链接都不再可用；升级时还没发出去的激活、重置、邮箱更换邮件会被丢弃，需要用户重新申请。待确认的邮箱更换会被丢弃，请重新更换。仍在等待激活的账号请重新申请激活邮件。
- **尚未被接受的邀请在升级时作废。** 未发出的邀请邮件也会被丢弃，管理员需要重新发送。
- **邀请只通过邮件发送。** 邀请链接只发到受邀地址，不会出现在其他地方；管理后台不再提供复制链接。未配置邮件发送（`mail.not_configured`）或 `public_site_url`（`config.public_site_url_required`）时，发邀请会被拒绝：请先把两者都配置好。
- **通过邀请创建的账号，邮箱状态为“已证明”。** 只有发到该地址的邮件带有这条链接，接受邀请即证明了地址。
- **邮件中的链接需要公开站点地址。** 激活、重置、邮箱更换和邀请链接指向请求所用的已配置 `public_site_url`，密钥放在 URL 片段里（`#token=…`）。未配置 `public_site_url` 时，这些流程返回 `500 config.public_site_url_required`。
- **进行中的外部登录需要重新开始。**
- **用户名统一为小写。** `CarolCrafts` 和 `carolcrafts` 是同一个名字，两种写法都能登录。
- **玩家名不区分大小写。** `Steve` 和 `steve` 是同一个玩家：只差大小写的名字不能再新建或改成，按名字查找、按玩家名登录都不区分大小写；显示的仍是玩家自己的写法。
- **激活需要密码。** 激活链接打开的页面会要求输入账号密码，并直接登录。
- **注册不暴露已占用的邮箱。** 开启激活时，用已有账号的邮箱注册，回答和其他注册一样是"请查收邮件"；该邮箱的主人会收到一封提醒，而不是激活链接。关闭激活时，已占用的用户名或邮箱会直接提示。
- **重置密码后会登录，以便检查账号的访问方式。** 如果邮箱从未确认过，重置还会移除账号的通行密钥、关联登录和启动器会话；重置页面会在设置新密码前说明。完成检查（一个按钮）会让该账号的其他所有会话退出登录（包括启动器），并取消正在等待第二步验证的登录；当前会话继续有效。
- **确认邮箱更换需要已登录的会话。** 链接打开的页面会先要求登录（如尚未登录），再由你确认；面板不再显示待确认的新邮箱，但可以在设置中重发或取消。
- **修改自己的密码会保留当前会话**，其他会话全部结束。
- **添加通行密钥需要最近登录过**（10 分钟内），否则请先重新登录。
- **登录设备列表只显示有效会话。** 已退出和已过期的会话不再出现。
- **登录拒绝只有一种回答。** 密码错误、账号不存在、账号被禁用或等待激活，都回答"凭据无效"。
- **登录退避按用户名和客户端来源分别计数。** 来自同一来源（一个 IPv4 地址，或一个 IPv6 /64）的连续失败，不再拖慢其他来源的登录。启动器 `authenticate` 前的按用户名限流仍跨来源生效。
- **旧的密码哈希**会在下次登录时自动升级。
- **未配置邮件发送时，不再提供只能靠邮件完成的操作。** 在 SMTP 主机和发件地址都配置好、并且设置了邮件链接要指向的 `public_site_url` 之前，登录页没有"忘记密码"链接，重置密码页会说明无法通过邮件重置（请联系管理员设置临时密码），账号设置中也不提供更换邮箱（取消之前发起的更换仍然可用）。
- **验证码图片外观会变化。** 验证码改用重写后的 captcha-rs 1.x 引擎渲染（多字体池、新的干扰与波浪效果）；作答方式和校验规则不变。

### 管理员可见的变化

- **只能靠邮件工作的设置需要先配置邮件发送。** 在配置好邮件发送（`mail_smtp_host` 和 `mail_from_address`）之前，开启注册激活（`auth_register_activation_enabled`）或邮箱登录验证码（`auth_email_code_login_enabled`）会被拒绝；其中任一开关开启时，清空这两项邮件设置也会被拒绝。错误信息会指出需要先修改哪一项。
- **升级时，若这类开关已开启但未配置邮件发送，会被自动关闭**，并在服务器日志中输出一条警告，写明是哪项设置。这种状态在升级前就从未生效：激活邮件根本发不出去，新注册的账号一直停在等待激活。已经在等待激活的账号，可以在管理后台的用户页面点击**激活账号**恢复：其邮箱不经邮件确认直接被接受，随后即可登录。
- **第一个账号不再特殊。** 管理员之间可以互相管理；只有最后一个活跃管理员不能被禁用、降级或删除。
- **操作员只管理普通用户。** 有用户管理权限的操作员可以修改、禁用、删除、登出和封禁普通用户，也可以创建和邀请普通用户；不能通过管理接口修改管理员、其他操作员或自己的账号，不能修改任何人的角色和权限，也不能创建管理员或操作员（这些返回 `403`）。同样的规则覆盖账号拥有的资源（Minecraft 档案、档案材质、材质库材质）：对管理员或操作员的资源，相应接口返回 `403`。操作员不再持有设置权限：设置和会话转发服务器仅限管理员，升级时会从持有它的操作员身上移除该权限（其他权限保留）。
- **删除用户分两步。** 账号的会话、启动器会话、通行密钥和关联登录立即结束，用户名立即释放；随后由后台任务（账号清理，任务列表中的 `com.astercosm.forge.auth.account_purge`）删除其 Minecraft 档案、材质和头像。
- **管理操作由账号内核审计**，记录操作的管理员，并与操作在同一事务中写入。
- **外部登录：**
  - 不再按邮箱自动关联账号；邮箱已被占用时提示"先登录再关联"；
  - `auto_provision_enabled` 改为账号创建方式（`true` → 立即创建，`false` → 邮件确认后创建）；`auto_link_verified_email_enabled` 已移除；
  - 受信任的 Microsoft 租户改为保存租户 UUID；请在应用注册中启用 `xms_edov` 可选声明；
  - 提供方管理接口仅限管理员：运营人员失去外部认证提供方权限；
  - 提供方的客户端密钥加密保存。
  - 所有提供方共用同一个回调 URL，即公开站点 URL 下的 `/api/v1/auth/external-auth/callback`；提供方列表和提供方页面会显示它，管理 API 以 `callback_url` 返回（未配置公开站点 URL 时为 `null`）。
  - 已保存的选项损坏的外部登录提供方会拒绝登录，直到管理员修复：提供方列表会把它的选项标记为无法读取，重新保存该提供方的选项即可修复。
- **用户列表显示每个账号的邮箱状态**（等待激活、未核实、假定、已确认），不再显示活跃会话数。
- **管理员可以断言或撤回地址的证明。** 用户详情页在状态徽章旁提供 `prove` 和 `unprove` 两个操作：prove 从任意状态断言地址由本人控制（等待激活的账号可立即登录），unprove 撤回证明——账号回退到未核实，所有会话和未完成的重置、邮箱更换链接全部结束，登录保持开放（把账号锁在外面是禁用，不是 unprove）。首个管理员的证明只能断言、不能撤回（返回 `403 auth.initial_admin_email_standing_blocked`）。
- **管理员移动地址会丢弃待确认的邮箱更换。** 有更换待确认时，管理员改写账号邮箱（`PATCH /api/v1/admin/users/{id}` 传 `email`），待确认的更换和它的链接一起作废：确认返回 `400 auth.link_not_valid`，重发返回 `404 auth.email_change_not_pending`，账号保留管理员设置的地址；用户重新登录后再发起新的更换。
- **邮件审计记录带有 `details.correlation_id`。**
- **永久性投递失败不再重试。** SMTP 服务器永久拒收的邮件（除认证失败外的 5xx 回复），或收件人地址无法解析的邮件，在第一次尝试时即判为失败。
- **管理概览把暂时失效的启动器令牌计为活跃。** 因档案改名而暂时失效的启动器令牌仍是有效会话，所以计入活跃启动器令牌数。
- **数据库错误不再在响应中暴露驱动文本。**
- **API 客户端：** 新增错误码 `auth.access_review_required`、`auth.access_review_not_due`、`auth.recent_sign_in_required`、`auth.sign_in_again`、`auth.link_not_valid`、`auth.email_change_limited`；没有待确认的更换时重发邮箱更换返回 `404 auth.email_change_not_pending`；管理员传 `must_change_password: false` 会取消已要求的改密；`POST /api/v1/auth/logout` 不再读取请求体；激活改为 `POST /api/v1/auth/register/activate`（附带密码），邮箱更换用 `POST /api/v1/auth/email/change/confirm` 确认、用 `DELETE /api/v1/auth/email/change` 取消，重置链接可用 `GET /api/v1/auth/password/reset/preview` 预检，重置后的访问检查用 `POST /api/v1/auth/access-review/finish` 完成（没有待完成的检查时返回 HTTP 409 `auth.access_review_not_due`，不改任何 cookie，客户端直接继续）；`GET /api/v1/auth/contact-verification/confirm` 已移除。
- **首次启动会把 `config.toml` 重写为新格式**，原文件保留为 `config.toml.bak-*`。`[rate_limit.write]` 一节会被删除：管理 API 现在走 `[rate_limit.api]` 档。仍写着旧节名 `[texture_storage]` 的配置会被拒绝（改名在 v0.1.0-alpha.6 公告过，兼容别名已移除）：请把该节改名为 `[object_storage]`。

### 设置取值范围

| 设置 | 范围 |
|---|---|
| 访问令牌和刷新令牌有效期 | 不超过 365 天 |
| 链接有效期（密码重置、邮箱更换、邀请、邮件验证码） | 不超过 30 天 |
| **激活链接有效期**（`auth_register_activation_ttl_secs`） | **10 分钟到 30 天**；修改对之后的注册生效 |
| 冷却时间 | 不超过 1 天 |
| 验证码有效期 | 不超过 1 小时 |
| 审计保留（`audit_log_retention_days`） | 不超过 36500 天；`0` 表示永久保留 |
| 邮件 outbox 保留（`mail_outbox_retention_days`） | 不超过 36500 天；`0` 表示永久保留 |
| 任务保留（`task_retention_days`，原 `task_retention_hours`） | 整数天；`0` 表示永久保留 |
| 维护间隔（`maintenance_cleanup_interval_secs`） | 60 秒到 1 天 |

已存值超出范围会拒绝启动并给出键名，升级会先转换的除外（见 CHANGELOG 中维护类设置一条）：维护间隔会钳到范围内（读不出的值改为 3600），审计保留保持旧版本的实际效果（`0`、负数、非整数改为 90 天），任务保留的小时数向上取整为天数。

无效的 `network_trust.trusted_proxies` 条目和无法表示的限流档位会拒绝启动。使用 Redis 作为缓存时，启动时会检查其淘汰策略。

### 升级后验证

升级完成后按这个清单走一遍：

1. 以管理员身份重新登录，检查设置页。
2. 把 `config.toml`（现在含 `[secrets] master_key`）和数据库一起备份。
3. **设置公开站点地址**（`public_site_url`），如果它是空的。在此之前，注册激活、重置密码等会返回配置错误（`config.public_site_url_required`），启动时服务器日志也会输出一条写明相关设置的 ERROR。设置页会拒绝在地址为空时开启激活，也会拒绝在激活开启时清空地址。
4. 重新发送尚未被接受的邀请（它们已作废）。
5. 用真实启动器重新登录一次：旧令牌已全部失效，这次登录同时确认了 metadata 获取和材质加载两条链路。
6. 通知用户在启动器中重新登录。

## 升级后验证

任何版本升级完，按这个清单走一遍：

1. `/health` 返回 200。
2. `/health/ready` 返回 200。
3. 管理后台能正常打开。
4. 用真实启动器登录一次，进一次测试服务器，皮肤能加载。
5. 到`管理 -> 任务`确认没有持续失败的任务。

这些验证不是流程，是**给自己的安心检查**——确认升级没把哪个边角功能弄坏。行为异常但没报错的，按[故障排查](/ops/troubleshooting/)处理。

## 升级失败怎么办

按失败阶段分：

### 启动被拒绝

看日志里的具体报错和它指出的键名。数据库版本不支持、cluster 共享依赖缺失、密钥问题、已存设置超范围、大小写冲突这些拒绝各有对应处理，按[故障排查](/ops/troubleshooting/)的"服务起不来"一节对照；beta.3 升级的大小写冲突处理见上文[升级前清单](#升级前清单)。

### 升级后某些功能"消失"了

通常不是消失，是位置或名字改了。先看[更新日志](https://github.com/AsterCommunity/AsterYggdrasil/blob/master/CHANGELOG.md)对应版本段；changelog 里没有提到的，开 issue。

### 启动后行为异常但没报错

按[故障排查](/ops/troubleshooting/)处理。

## 回滚

:::danger[回滚的安全做法是从备份恢复]
新版本已经跑过 schema migration 之后，直接换回旧二进制通常会启动失败（旧版本不认新 schema），或者更糟——能启动但数据被静默截断。beta.3 的账号内核迁移不可回滚。
:::

回滚步骤：

1. 停服务
2. 从备份把 `config.toml`、数据库和对象存储恢复到升级前的时间点
3. 换回旧版本的镜像或二进制
4. 启动，按[备份与恢复](/ops/backup/#恢复顺序)的验证确认状态
