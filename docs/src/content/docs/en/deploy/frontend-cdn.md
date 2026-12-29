---
title: "Frontend on a CDN"
description: "Serve the AsterYggdrasil frontend build from a CDN or static host: upload layout, SPA fallback, cache rules, runtime backend endpoints, CORS, cookies, CSP and verification."
---

AsterYggdrasil's frontend is a static Vite build (`frontend-panel/dist`) that talks to the backend only through HTTP. It can be served from a CDN or any static host while the backend keeps serving `/api/**`, `/api/yggdrasil/**` and `/health/**`.

There are two supported topologies:

| Topology | Use when | Recommendation |
| --- | --- | --- |
| **Same-origin proxy** | The CDN hostname serves the app and proxies dynamic paths to the backend | Recommended: no CORS, no cross-origin cookies, no CSRF handoff needed |
| **Separate origins** | Static frontend on one origin, backend on another (for example `panel.example.com` and `api.example.com`) | Configure the runtime endpoint meta tags; read the cross-origin CSRF limitation below |

## Build and upload layout

Build the frontend once:

```bash
cd frontend-panel
bun install --frozen-lockfile
bun run build
```

The build uses `/app/` as its public base. Upload the **contents of `dist/` to the `/app/` path of the CDN** rather than to the site root:

| Request | File in `dist/` |
| --- | --- |
| `/app/index.html` and `/app/account/...` | `index.html` |
| `/app/assets/*` | `assets/*` |
| `/app/static/*` | `static/*` |
| `/app/favicon.svg` | `favicon.svg` |
| `/app/sw.js`, `/app/registerSW.js`, `/app/manifest.webmanifest`, `/app/workbox-*.js` | matching PWA files |

Configure these CDN/static-host rules:

- Rewrite extensionless `/app/**` paths to `/app/index.html` so client-side routes and deep links work.
- Do **not** rewrite missing `/app/assets/**` or PWA files to HTML; they must return `404`, otherwise a stale chunk becomes an HTML module and breaks the service worker.
- If you also want the built-in public landing (`/`, `/textures/{id}`, `/tos`, `/privacy`) on the CDN origin, rewrite those paths to `/app/index.html` as well. Otherwise let the backend (or an external landing) serve them; do not point them at a 404.
- Serve the **same-site or same-origin API** paths on the topology you choose; never cache `/api/**`, `/api/yggdrasil/**` or `/health/**` as static assets.

### Cache headers

| Content | Suggested CDN cache |
| --- | --- |
| `/app/index.html` | `no-cache` (or a very short TTL plus purge on deploy) |
| `/app/assets/*` (content-hashed) | Long-lived immutable cache |
| `/app/static/*` | Moderate cache, for example one day, or purge on deploy |
| `/app/sw.js`, `/app/registerSW.js`, `/app/manifest.webmanifest`, `/app/workbox-*` | `no-cache` |
| API, Yggdrasil and health paths | Do not cache at the CDN edge |

Enable gzip or Brotli and keep the JavaScript MIME type `application/javascript` for `.js`/`.mjs` chunks.

## Same-origin proxy topology

Put the CDN hostname in front of both static files and the backend:

- `/app/*` static files come from the CDN build.
- `/api/*`, `/api/yggdrasil/*`, `/health/*` and any landing paths you delegate to the backend are proxied to the backend origin.
- Keep the backend's `X-Authlib-Injector-API-Location: /api/yggdrasil/` header intact if you delegate `/` to the backend.

No runtime meta tags are required: the built app defaults to `/api/v1` and the current origin. Cookies stay on the frontend hostname, CSRF cookies are readable by the page and all authenticated writes work normally. Set `public_site_url` to the CDN origin, for example `["https://skin.example.com"]`.

## Separate origins topology

If the CDN serves only static files and the backend lives on another origin, add runtime endpoint meta tags to the deployed `index.html`:

```html
<meta name="asteryggdrasil-api-base-url" content="https://api.example.com/api/v1" />
<meta name="asteryggdrasil-root-base-url" content="https://api.example.com" />
```

No rebuild is needed. Precedence is meta > `VITE_API_BASE_URL` / `VITE_ROOT_BASE_URL` > default; empty, unreplaced `%ASTERYGGDRASIL_*%`, or invalid values fall back to the next source. The full naming, validation and URL rules are in [Runtime backend endpoints](/en/admin/custom-frontend/#runtime-backend-endpoints).

Configure the backend:

- Include both origins in `public_site_url`, for example `["https://panel.example.com", "https://api.example.com"]`. The frontend origin is a trusted browser source for CSRF checks; the first entry is used for external links and mail.
- Set `yggdrasil_public_base_url` to the backend Yggdrasil root, for example `["https://api.example.com/api/yggdrasil"]`, so metadata and launcher discovery advertise the backend origin rather than the CDN origin.
- Enable runtime CORS (`cors_enabled = true`), add the frontend origin to `cors_allowed_origins`, and set `cors_allow_credentials = true`; `*` cannot be combined with credentials. The backend allows `X-CSRF-Token` and exposes the response headers it needs.
- Keep both origins on the same site (for example subdomains of one registrable domain) or use the same-origin topology. Backend cookies are host-only, `Path=/`, `SameSite=Lax`, and over HTTPS `Secure` with the `__Host-` prefix; there is no cross-domain `Domain` setting, and truly cross-site XHR cookies are also blocked by browser third-party-cookie policies.

:::caution[Cross-origin CSRF limitation]
The built-in app reads the CSRF token from `document.cookie`, which only exposes cookies on the frontend origin. On a different backend origin the page cannot read the backend's host-only CSRF cookie, so cookie-authenticated unsafe requests (session refresh, logout, profile/password changes, uploads) fail with `auth.csrf_missing` after sign-in. With separate origins, sign-in (the login request needs no existing session), GET reads and public Yggdrasil calls work; for full writes and refresh, use the same-origin proxy topology or proxy `/api` through the frontend origin until the backend exposes a CSRF token handoff.
:::

## CSP, PWA and verification

- If the CDN adds its own `Content-Security-Policy`, allow the API origin in `connect-src`, the backend origin in `img-src` for texture images, and `'self'` for scripts/styles. The app's built-in CSP already permits `http:`/`https:` connections and images.
- The service worker is scoped to `/app/`; its navigation fallback matches only `/app/...` and runtime caching matches `/app/assets/...`. Cross-origin API requests are neither intercepted nor cached. Serve `/app/sw.js` with `no-cache`.
- Verify after deploying:
  - `curl -I https://panel.example.com/app/` returns HTML with `no-cache`.
  - `/app/assets/<entry>.js` returns JavaScript, and `/app/assets/missing.js` returns `404`.
  - `/app/account/profiles` returns the app HTML, and the page loads without console errors.
  - In the separate-origin setup, `OPTIONS` preflights from `https://panel.example.com` succeed and the runtime meta tags are present in the served HTML.
  - Sign in, read the personal space and call `/api/yggdrasil` metadata; if writes are required, confirm the same-origin proxy routes `/api/**` correctly.
