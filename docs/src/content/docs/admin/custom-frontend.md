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
| `builtin` | app 的 `index.html`，由 app 渲染公开入口页 | `/textures` 与 `/textures/{id}`：app 的 `index.html`，由 app 渲染公开材质库；其他页面 302 回 `/`；文件 404 |
| `dir` | `landing_dir/index.html` | 先找同名文件，再找 `路径/index.html`（不带尾部斜杠时先 302 到 `路径/`）；否则同上 |
| `disabled` | 302 到 `/app` | 302 到 `/app`；文件 404 |
| `redirect` | 200 跳转页（`meta refresh` 到外部地址） | 302 到外部地址；文件 404 |

公开材质库属于首页一侧。内置首页在 `/textures` 与 `/textures/{id}` 提供材质库，即以往版本发布过的地址。其他模式下，这两个路径和其他首页路径一样归该首页处理，app 里指向材质库的链接(导航、页脚，以及在材质页登录后的回跳)仍然整页跳到那里：

- `dir`:`/textures` 与 `/textures/{id}` 按上面的规则由 `landing_dir` 提供：先找同名文件，再找 `textures/index.html` 或 `textures/{id}/index.html`(先 302 补上尾部斜杠)。都没有时 302 回 `/`。因此静态站点要为想提供的每个地址准备页面，或者用自己的页面从查询参数读取 id。
- `redirect`:302 到外部地址。
- `disabled`:302 到 `/app`。

自定义首页如果想提供材质库，需要基于下文的公开接口自己实现;没有提供时,app 里的材质库链接会落到该首页的首页(首页关闭时落到 app)。

`redirect` 模式下 `/` 不返回 3xx：HMCL、PCL 等启动器会跟随重定向，只读取**最终响应**上的 `X-Authlib-Injector-API-Location` 头，跳到外部站点后就再也找不到 Yggdrasil API。所以 `/` 返回一个带该头的 200 页面，浏览器再由页面跳转。

### 替换 app

`app_dir` 里放的是完整的 app 构建产物，必须以 `/app/` 作为公共路径构建（Vite 的 `base: "/app/"`）。规则：

- 配置了目录就只读这个目录，**不会**逐文件回退到内置资源，避免新旧两套带 hash 的资源混在一起。
- `/app/assets/**` 缺失时返回 404；其他 `/app/**` 路径一律返回 `index.html`，由 app 自己的路由决定渲染什么（未知路由回到 `/app`）。
- `static/` 子目录通过 `/static/**` 提供。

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
| `%ASTERYGGDRASIL_VERSION%` | 服务端版本 | 当前部署版本 |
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
