---
title: 自定义前端
description: 替换内置 app 或首页、关闭首页、指向外部首页时的配置、路径规则、缓存与 CSP 行为、自定义前端可依赖的公开接口，以及从旧 frontend-override 目录迁移。
---

:::tip[这一篇讲什么]
AsterYggdrasil 的前端是可替换的：内置 app 和首页都可以在不重新编译二进制的情况下换成你自己的产物。本篇讲路径归属、`[frontend]` 配置、缓存与 CSP 行为，以及自定义首页可以依赖的公开接口。
面向的是**想替换或魔改前端**的开发者，不是日常用户或管理员。
:::

AsterYggdrasil 的站点按**第一个路径段**分成两半：

| 路径 | 归属 |
| --- | --- |
| `/app`、`/app/**` | 玩家与管理 app（单页应用） |
| `/api/**`、`/health/**` 以及 Yggdrasil 协议、外部登录回调等后端路由 | 后端，前端永远不接管 |
| `/static/**`、`/favicon.svg` | app 的公共文件（登录提供商图标、品牌图标） |
| `/sw.js`、`/registerSW.js` | 保留：用于清理旧版本注册在 `/` 的 Service Worker |
| 其余所有路径（`/`、`/textures`、`/robots.txt`……） | 首页（landing）；默认是 app 自带的公开入口页和材质库 |

两半都可以在不重新编译二进制的情况下替换。

## 配置

在 `config.toml` 中：

```toml
[frontend]
app_dir = ""                # 替换 /app 的目录；空 = 使用内置 app
landing_mode = "builtin"    # builtin | dir | disabled | redirect
landing_dir = ""            # landing_mode = "dir" 时的静态站目录
landing_redirect_url = ""   # landing_mode = "redirect" 时的外部首页
landing_csp = ""            # dir/redirect 模式首页的 Content-Security-Policy；空 = 内置策略
```

也可以用环境变量覆盖，例如 `ASTER__FRONTEND__LANDING_MODE=disabled`。相对路径相对于配置文件所在目录解析。目录必须存在且包含 `index.html`，否则服务拒绝启动。

### 首页模式

| 模式 | `/` | 其他首页路径 |
| --- | --- | --- |
| `builtin` | app 的 `index.html`，由 app 渲染公开入口页 | `/textures`、`/textures/{id}`、`/tos`、`/privacy`：app 的 `index.html`，由 app 渲染公开材质库与法务页；其他页面 302 回 `/`；文件 404 |
| `dir` | `landing_dir/index.html` | 先找同名文件，再找 `路径/index.html`（不带尾部斜杠时先 302 到 `路径/`）；否则同上 |
| `disabled` | 302 到 `/app` | 302 到 `/app`；文件 404 |
| `redirect` | 200 跳转页（`meta refresh` 到外部地址） | 302 到外部地址；文件 404 |

公开材质库与法务页（`/tos`、`/privacy`，不再位于 `/app/tos` 与 `/app/privacy`）属于首页一侧。内置首页在 `/textures`、`/textures/{id}` 提供材质库（即以往版本发布过的地址），并在 `/tos`、`/privacy` 提供法务页。其他模式下，这些路径和其他首页路径一样归该首页处理，app 里指向材质库的链接(导航、页脚，以及在材质页登录后的回跳)仍然整页跳到那里：

- `dir`:`/textures`、`/textures/{id}`、`/tos`、`/privacy` 按上面的规则由 `landing_dir` 提供：先找同名文件，再找 `textures/index.html`、`textures/{id}/index.html`、`tos/index.html` 或 `privacy/index.html`(先 302 补上尾部斜杠)。都没有时 302 回 `/`。因此静态站点要为想提供的每个地址准备页面，或者用自己的页面从查询参数读取 id。
- `redirect`:302 到外部地址。
- `disabled`:302 到 `/app`。

自定义首页如果想提供材质库，需要基于下文的公开接口自己实现;没有提供时,app 里的材质库链接会落到该首页的首页(首页关闭时落到 app)。法务页同理。

`redirect` 模式下 `/` 不返回 3xx：HMCL、PCL 等启动器会跟随重定向，只读取**最终响应**上的 `X-Authlib-Injector-API-Location` 头，跳到外部站点后就再也找不到 Yggdrasil API。所以 `/` 返回一个带该头的 200 页面，浏览器再由页面跳转。

### 替换 app

`app_dir` 里放的是完整的 app 构建产物，必须以 `/app/` 作为公共路径构建（Vite 的 `base: "/app/"`）。规则：

- 配置了目录就只读这个目录，**不会**逐文件回退到内置资源，避免新旧两套带 hash 的资源混在一起。
- `/app/assets/**` 缺失时返回 404；其他 `/app/**` 路径一律返回 `index.html`，由 app 自己的路由决定渲染什么（未知路由回到 `/app`）。
- `static/` 子目录通过 `/static/**` 提供。

## 运行时后端端点

构建后的 app 在页面加载时从 `index.html` 的 `<meta>` 标签解析后端端点（内置 app、独立部署的 `frontend-panel/dist` 或 `app_dir` 构建产物都适用）。直接修改 HTML 就能让同一份构建指向另一个后端源，不需要重新构建。

| meta 名称 | 构建期回退 | 默认值 |
| --- | --- | --- |
| `asteryggdrasil-api-base-url` | `VITE_API_BASE_URL` | `/api/v1` |
| `asteryggdrasil-root-base-url` | `VITE_ROOT_BASE_URL` | 同源（空） |

```html
<meta name="asteryggdrasil-api-base-url" content="https://api.example.com/api/v1" />
<meta name="asteryggdrasil-root-base-url" content="https://api.example.com" />
```

优先级为 meta > Vite 环境变量 > 默认值。取值必须是绝对 `http(s)://` URL 或以单个 `/` 开头的根相对路径；带 query/fragment、包含凭据、含空白或控制字符、以及 `//` 协议相对 URL 都视为无效。末尾斜杠会被归一化去掉。缺失、空内容、仍未替换的 `%ASTERYGGDRASIL_*%` 占位符和无效值都会忽略并继续回退到下一来源。只读取页面 meta，不提供 query 参数或 localStorage 覆盖入口。

把构建后的前端部署到 CDN 或静态托管见[前端部署到 CDN](/deploy/frontend-cdn/)。API 根地址用于 `/api/v1/...` 请求以及用户头像等根相对 API 资源；站点根地址用于 `/health`、Yggdrasil metadata 与会话调用，以及材质图片、材质预览图这类根相对后端媒体地址。前端 bundle 和静态 UI 资源仍留在前端源。CSRF 名称不属于端点 meta：`X-CSRF-Token` 固定，cookie 名称由 `GET /api/v1/pub/frontend-config` 按请求的源和协议返回（`csrf_cookie_name`）。

### 前后端分离部署

- 把两个源都写进 `public_site_url`（前端源用于浏览器 CSRF 来源校验，第一项用于外部链接和邮件），例如 `["https://panel.example.com", "https://api.example.com"]`。
- 启用运行时 CORS（`cors_enabled = true`），把前端源加入 `cors_allowed_origins`，并设置 `cors_allow_credentials = true`；`*` 不能与凭据同时使用。后端已放行 `X-CSRF-Token` 请求头。
- 前端通过 `withCredentials: true` 发送 cookie。后端 cookie 使用 `Path=/`、`SameSite=Lax`，HTTPS 下带 `Secure` 和 `__Host-` 前缀，没有跨域 `Domain` 配置。请把前后端放在同一个站点（例如同一注册域名的不同子域）或同一源的反向代理后面；真正跨站（不同注册域名）的前端在 XHR 中收不到 `SameSite=Lax` cookie，也会受到浏览器第三方 cookie 拦截影响。
- 内置 app 从 `document.cookie` 读取 CSRF token，而 `document.cookie` 只暴露前端源自己的 cookie；前后端不同源时页面读不到后端 host-only 的 CSRF cookie，登录后的 cookie 鉴权写请求（刷新会话、登出、改资料/密码、上传等）会报 `auth.csrf_missing`。只配置两个端点 meta 时，跨源登录（登录请求本身不需要已有会话）、GET 读取和公开 Yggdrasil 调用可用；如果要跨源完成写操作和会话刷新，请通过前端源反向代理 `/api`，或把内置 app 与后端放回同源，直到后端向其他源提供 CSRF token 交接。
- 内置 app 的 CSP 已允许 `http:`/`https:` 连接和图片；自行托管前端静态页面时，需要把 API 源加入自定义 CSP 的 `connect-src`，把图片源加入 `img-src`。
- PWA Service Worker 的 scope 是 `/app/`，导航回退只匹配 `/app/...`，运行时缓存只匹配 `/app/assets/...`，跨源 API 请求不会被拦截或缓存。

## 缓存、安全头和 ALI

| 内容 | Cache-Control |
| --- | --- |
| 所有 HTML | `no-cache` |
| `/app/assets/**` | `public, max-age=31536000, immutable` |
| `landing_dir` 中的非 HTML 文件 | `public, max-age=3600`，带 ETag |
| `/static/**`、`/favicon.svg` | `public, max-age=86400`，带 ETag |
| `sw.js`、`manifest.webmanifest` 等 PWA 文件 | `no-cache` |

- app 的 HTML（包括 `builtin` 模式下 `/` 返回的页面）永远使用内置 CSP，不能放宽。`dir` 模式的首页和 `redirect` 模式的跳转页可以用 `landing_csp` 单独设置（例如需要外部字体或统计脚本时）；其他模式下配置它会导致启动失败。`landing_csp` 是你唯一能放宽 CSP 的口子。
- `/static/**`、`/favicon.svg`、`/sw.js`、`/registerSW.js` 始终由 app 一侧提供，`landing_dir` 中的同名文件不会生效。
- 所有前端 HTML 响应以及首页的重定向都带 `X-Authlib-Injector-API-Location: /api/yggdrasil/`，玩家可以直接把站点根地址填进启动器。`/` 同时响应 `GET` 和 `HEAD`（部分启动器用 `HEAD` 探测）。

返回 HTML 时会替换这些占位符：

| 占位符 | 来源 | 说明 |
| --- | --- | --- |
| `%ASTERYGGDRASIL_TITLE%` | 站点配置 | 站点标题 |
| `%ASTERYGGDRASIL_DESCRIPTION%` | 站点配置 | 站点描述 |
| `%ASTERYGGDRASIL_FAVICON_URL%` | 站点配置 | favicon 地址 |
| `%ASTERYGGDRASIL_WORDMARK_DARK_URL%` | 站点配置 | 字标资源地址 |
| `%ASTERYGGDRASIL_WORDMARK_LIGHT_URL%` | 站点配置 | 字标资源地址 |
| `%ASTERYGGDRASIL_CSP%` | 内置策略 | 页面基线 `Content-Security-Policy` |

## 路径安全

- 含 `..`、`.`、反斜杠、盘符或以 `.` 开头的路径段（`.well-known` 除外）直接 404，`.env`、`.git` 之类永远不会被返回。
- 目录根本身可以是符号链接；根目录内部的符号链接如果解析到根目录之外，一律拒绝；指向点文件的链接同样不会被提供。只提供普通文件。

## 自定义首页可以依赖的接口

这些接口是公开、匿名可用的稳定契约：

| 接口 | 用途 |
| --- | --- |
| `GET /api/v1/pub/frontend-config` | 站点标题、描述、图标、是否开放注册、材质库开关、Yggdrasil 配置 |
| `GET /api/v1/auth/check` | 站点是否已完成初始化 |
| `GET /api/v1/pub/texture-library/tags`、`/textures`、`/textures/{id}` | 公开材质库：标签、已发布的材质列表、单个材质 |
| `GET /api/v1/pub/texture-previews/{hash}/{file_name}` | 后端渲染的材质预览图 |
| `GET /api/v1/texture-images/{hash}` | 材质图片字节（即材质库条目的 `url`） |
| `/api/yggdrasil/**` | Yggdrasil / authlib-injector 协议 |

其余 `/api/v1/**` 是内置 app 使用的接口，可以调用但不承诺兼容。完整的 OpenAPI 描述作为每个版本的 release 附件发布。

## 从 `./frontend-override` 迁移

旧版本会从进程工作目录下的 `./frontend-override` 读取整站前端。这个目录已弃用，在下一个版本移除：

- 本版本中，如果没有配置 `app_dir`，且 `./frontend-override/index.html` 是目录内的普通文件、其模块入口 `<script src>` 指向 `/app/assets/`（即按 `/app/` 构建），它会被当作 `app_dir` 使用并在日志里警告。不满足这些条件时（例如仍以 `/` 为公共路径的旧构建），服务会记录警告并改用内置 app；请按 `/app/` 重新构建。
- 迁移方式：把产物放到任意目录，在 `[frontend]` 中设置 `app_dir`（或 `landing_dir`）。Docker 可以挂载只读卷并用 `ASTER__FRONTEND__APP_DIR` 指向它。

## 开发建议

- **本地开发** —— 自定义首页直接基于上面的公开接口开发；其余 `/api/v1/**` 能调，但没有兼容承诺，别把关键流程压在它们上面。
- **上线替换** —— 只改 `[frontend]` 的 `app_dir` / `landing_dir`，不改二进制；目录里必须有 `index.html`。
- **不要假设材质库存在** —— `builtin` 之外的首页模式不自带材质库页面；想提供就基于公开接口自己实现，或让链接落回内置页。
- **版本对齐** —— 二进制升级可能带新接口或行为变更；你的自定义前端跟着每个版本测一轮，OpenAPI 描述见 release 附件。
