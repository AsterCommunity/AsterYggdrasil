---
title: "前端部署到 CDN"
description: "把 AsterYggdrasil 前端构建产物部署到 CDN 或静态托管：上传目录、SPA 回退、缓存规则、运行时后端端点、CORS、Cookie、CSP 和验收步骤。"
---

AsterYggdrasil 前端是静态的 Vite 构建产物（`frontend-panel/dist`），只通过 HTTP 访问后端。可以把前端放到 CDN 或任意静态托管，后端继续提供 `/api/**`、`/api/yggdrasil/**` 和 `/health/**`。

支持两种拓扑：

| 拓扑 | 适用场景 | 建议 |
| --- | --- | --- |
| **同源代理** | CDN 域名既提供静态前端，又把动态路径代理到后端 | 推荐：无 CORS、无跨源 Cookie，也不需要处理 CSRF 交接 |
| **独立源** | 静态前端一个源、后端另一个源（例如 `panel.example.com` 和 `api.example.com`） | 需要配置运行时端点 meta；注意下面的跨源 CSRF 限制 |

## 构建与上传目录

构建一次前端：

```bash
cd frontend-panel
bun install --frozen-lockfile
bun run build
```

构建产物以 `/app/` 为公共路径。请把 **`dist/` 里的内容上传到 CDN 的 `/app/` 路径**，不要直接放到站点根目录：

| 请求路径 | 对应 `dist/` 文件 |
| --- | --- |
| `/app/index.html`、`/app/account/...` | `index.html` |
| `/app/assets/*` | `assets/*` |
| `/app/static/*` | `static/*` |
| `/app/favicon.svg` | `favicon.svg` |
| `/app/sw.js`、`/app/registerSW.js`、`/app/manifest.webmanifest`、`/app/workbox-*.js` | 对应 PWA 文件 |

CDN 或静态托管需要配置这些规则：

- 把没有扩展名的 `/app/**` 路径重写到 `/app/index.html`，保证客户端路由和深链可用。
- **不要**把缺失的 `/app/assets/**` 或 PWA 文件重写到 HTML，它们必须返回 `404`；否则旧的异步 chunk 会变成 HTML 模块，Service Worker 也会坏掉。
- 如果也想在 CDN 源提供内置公开首页（`/`、`/textures/{id}`、`/tos`、`/privacy`），把这些路径一并重写到 `/app/index.html`；否则交给后端（或外部首页）处理，不要让它们返回 404。
- 按选定的拓扑把 API 路径接到同源或同站后端；不要把 `/api/**`、`/api/yggdrasil/**`、`/health/**` 当静态资源缓存。

### 缓存头

| 内容 | 建议 CDN 缓存策略 |
| --- | --- |
| `/app/index.html` | `no-cache`（或极短 TTL 并在部署时刷新） |
| `/app/assets/*`（带内容 hash） | 长缓存、immutable |
| `/app/static/*` | 中等缓存（例如一天）或在部署时刷新 |
| `/app/sw.js`、`/app/registerSW.js`、`/app/manifest.webmanifest`、`/app/workbox-*` | `no-cache` |
| API、Yggdrasil 和健康检查路径 | 不在 CDN 边缘缓存 |

同时开启 gzip 或 Brotli，并确保 `.js`/`.mjs` chunk 返回 `application/javascript`。

## 同源代理拓扑

让 CDN 域名同时承接静态文件和动态请求：

- `/app/*` 静态文件由 CDN 提供。
- `/api/*`、`/api/yggdrasil/*`、`/health/*` 以及需要交给后端的首页路径代理到后端源站。
- 如果把 `/` 交给后端，保持后端的 `X-Authlib-Injector-API-Location: /api/yggdrasil/` 响应头原样透传。

不需要加运行时 meta：构建产物默认使用 `/api/v1` 和当前源。Cookie 留在前端域名下，页面能读取 CSRF cookie，所有鉴权写请求正常工作。把 `public_site_url` 配成 CDN 源，例如 `["https://skin.example.com"]`。

## 独立源拓扑

如果 CDN 只提供静态文件、后端在另一个源，在部署的 `index.html` 中加入运行时端点 meta：

```html
<meta name="asteryggdrasil-api-base-url" content="https://api.example.com/api/v1" />
<meta name="asteryggdrasil-root-base-url" content="https://api.example.com" />
```

不需要重新构建。优先级为 meta > `VITE_API_BASE_URL` / `VITE_ROOT_BASE_URL` > 默认值；空值、未替换的 `%ASTERYGGDRASIL_*%` 或无效值会继续回退。完整的名称、校验和 URL 规则见[运行时后端端点](/admin/custom-frontend/#运行时后端端点)。

后端需要配置：

- 把两个源都加入 `public_site_url`，例如 `["https://panel.example.com", "https://api.example.com"]`。前端源用于浏览器 CSRF 来源校验；第一项用于外部链接和邮件。
- 把 `yggdrasil_public_base_url` 设成后端 Yggdrasil 根地址，例如 `["https://api.example.com/api/yggdrasil"]`，避免 metadata 和启动器发现指向 CDN 源。
- 启用运行时 CORS（`cors_enabled = true`），把前端源加入 `cors_allowed_origins`，并设置 `cors_allow_credentials = true`；`*` 不能与凭据同时使用。后端已放行 `X-CSRF-Token` 并暴露所需响应头。
- 前后端保持同站（例如同一注册域名的不同子域）或直接用同源代理拓扑。后端 cookie 是 host-only、`Path=/`、`SameSite=Lax`，HTTPS 下带 `Secure` 和 `__Host-` 前缀，没有跨域 `Domain` 配置；真正跨站的 XHR cookie 还会受浏览器第三方 cookie 策略拦截。

:::caution[跨源 CSRF 限制]
内置 app 从 `document.cookie` 读取 CSRF token，而 `document.cookie` 只暴露前端源自己的 cookie。后端在不同源时，页面读不到后端 host-only 的 CSRF cookie，登录后的 cookie 鉴权写请求（会话刷新、登出、改资料/密码、上传等）会报 `auth.csrf_missing`。独立源下，登录（登录请求本身不需要已有会话）、GET 读取和公开 Yggdrasil 调用可以工作；如果要支持完整写操作和会话刷新，请使用同源代理拓扑，或通过前端源代理 `/api`，直到后端提供 CSRF token 交接。
:::

## CSP、PWA 与验收

- 如果 CDN 自己加了 `Content-Security-Policy`，需要在 `connect-src` 放行 API 源，在 `img-src` 放行后端材质图片源，并允许 `'self'` 的脚本和样式。app 内置 CSP 已允许 `http:`/`https:` 连接和图片。
- Service Worker 的 scope 是 `/app/`，导航回退只匹配 `/app/...`，运行时缓存只匹配 `/app/assets/...`，跨源 API 请求不会被拦截或缓存。`/app/sw.js` 要使用 `no-cache`。
- 部署后确认：
  - `curl -I https://panel.example.com/app/` 返回 HTML 且带 `no-cache`。
  - `/app/assets/<entry>.js` 返回 JavaScript，`/app/assets/missing.js` 返回 `404`。
  - `/app/account/profiles` 返回 app HTML，页面无控制台报错。
  - 独立源部署下，来自 `https://panel.example.com` 的 `OPTIONS` 预检成功，返回的 HTML 中包含运行时 meta。
  - 登录、读取个人空间并调用 `/api/yggdrasil` metadata；如果需要写操作，确认同源代理正确转发 `/api/**`。
