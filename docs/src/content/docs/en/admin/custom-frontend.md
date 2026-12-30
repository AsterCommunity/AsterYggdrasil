---
title: Custom Frontend
description: Configuration, path rules, cache and CSP behaviour for replacing the built-in app or landing page, disabling the landing page or pointing it at an external site, the public API a custom frontend can rely on, and migrating from the old frontend-override directory.
---

:::tip[What this page covers]
The AsterYggdrasil frontend is replaceable: both the built-in app and the landing page can be swapped for your own build without recompiling the binary. This page covers path ownership, the `[frontend]` configuration, caching and CSP behaviour, and the public endpoints a custom landing can rely on.
It is written for **developers who want to replace or hack on the frontend**, not for everyday users or administrators.
:::

AsterYggdrasil splits the site by the **first path segment**:

| Path | Owner |
| --- | --- |
| `/app`, `/app/**` | The player and admin app (single-page app) |
| `/api/**`, `/health/**`, the Yggdrasil protocol, external-login callbacks and other backend routes | The backend; the frontend never answers them |
| `/static/**`, `/favicon.svg` | App public files (login provider logos, brand icon) |
| `/sw.js`, `/registerSW.js` | Reserved: retire the service worker that older releases registered at `/` |
| Every other path (`/`, `/textures`, `/robots.txt`, ...) | The landing page; by default the app's own public entry page and texture library |

Both halves can be replaced without recompiling the binary.

## Configuration

In `config.toml`:

```toml
[frontend]
app_dir = ""                # directory replacing /app; empty = embedded app
landing_mode = "builtin"    # builtin | dir | disabled | redirect
landing_dir = ""            # static site for landing_mode = "dir"
landing_redirect_url = ""   # external landing page for landing_mode = "redirect"
landing_csp = ""            # CSP for a dir landing or the redirect bridge page; empty = built-in policy
```

Environment overrides work as usual, e.g. `ASTER__FRONTEND__LANDING_MODE=disabled`. Relative paths resolve against the config file's directory. Configured directories must exist and contain `index.html`, otherwise the server refuses to start.

### Landing modes

| Mode | `/` | Other landing paths |
| --- | --- | --- |
| `builtin` | The app's `index.html`, which renders the public entry page | `/textures`, `/textures/{id}`, `/tos` and `/privacy`: the app's `index.html`, which renders the public texture library and the legal pages; other pages 302 to `/`; files 404 |
| `dir` | `landing_dir/index.html` | Exact file, then `path/index.html` (a request without the trailing slash first gets a 302 to `path/`); otherwise as above |
| `disabled` | 302 to `/app` | 302 to `/app`; files 404 |
| `redirect` | 200 bridge page (`meta refresh` to the external URL) | 302 to the external URL; files 404 |

The public texture library and the legal pages (`/tos` and `/privacy`, no longer under `/app/tos` and `/app/privacy`) belong to the landing side. The built-in landing serves the library at `/textures` and `/textures/{id}`, the addresses earlier releases published, and the legal pages at `/tos` and `/privacy`. In the other modes those paths belong to that landing like any other path, and the app's links to the library (navigation, footer, and the return after signing in from a library page) still lead there, as full page loads:

- `dir`: `/textures`, `/textures/{id}`, `/tos` and `/privacy` are served by `landing_dir` with the rules above: the exact file, then `textures/index.html`, `textures/{id}/index.html`, `tos/index.html` or `privacy/index.html` (after the 302 that adds the trailing slash). Without one, the page 302s to `/`. A static site therefore needs a page per address it wants to serve, or a page of its own that reads the id from the query.
- `redirect`: they 302 to the external URL.
- `disabled`: they 302 to `/app`.

A custom landing page that wants a texture library builds it on the public endpoints below; without one, the app's library links end on that landing's home page (or the app, when the landing page is disabled). The legal pages follow the same rule.

In `redirect` mode `/` deliberately does not answer with a 3xx: launchers such as HMCL and PCL follow redirects and only read `X-Authlib-Injector-API-Location` from the **final** response, so a redirect to another site would hide the Yggdrasil API. `/` therefore returns a 200 page carrying that header and lets the browser move on.

### Replacing the app

`app_dir` holds a complete app build made with `/app/` as its public base (Vite `base: "/app/"`). Rules:

- A configured directory is the only source; files are **not** filled in from the embedded build, so two builds' hashed assets never mix.
- Missing `/app/assets/**` files answer 404; every other `/app/**` path gets `index.html` and the app's router decides what to render (unknown routes go back to `/app`).
- Its `static/` subdirectory is served at `/static/**`.

## Runtime backend endpoints

The built app resolves its backend endpoints at page load from `<meta>` tags in `index.html` (the embedded app, a standalone `frontend-panel/dist`, or an `app_dir` build). Editing the HTML points the same build at another backend origin without rebuilding.

| Meta name | Build-time fallback | Default |
| --- | --- | --- |
| `asteryggdrasil-api-base-url` | `VITE_API_BASE_URL` | `/api/v1` |
| `asteryggdrasil-root-base-url` | `VITE_ROOT_BASE_URL` | same origin (empty) |

```html
<meta name="asteryggdrasil-api-base-url" content="https://api.example.com/api/v1" />
<meta name="asteryggdrasil-root-base-url" content="https://api.example.com" />
```

Precedence is meta > Vite env > default. A value must be an absolute `http(s)://` URL or a root-relative path starting with a single `/`; query/fragment suffixes, credentials, whitespace or control characters, and protocol-relative `//` URLs are invalid. Trailing slashes are removed. Missing, empty, still-unreplaced `%ASTERYGGDRASIL_*%` placeholders and invalid values are ignored and fall back to the next source. Only page meta is read — there is no query-string or local-storage override.

For hosting the built frontend on a CDN or static host, see [Frontend on a CDN](/en/deploy/frontend-cdn/). The API base serves `/api/v1/...` requests and root-relative API resources such as user avatar URLs. The root base serves `/health`, Yggdrasil metadata and session calls, and root-relative backend media URLs such as texture image and texture preview URLs. Frontend bundles and static UI assets stay on the frontend origin. CSRF names are not endpoint meta: `X-CSRF-Token` is fixed and the cookie name comes from `GET /api/v1/pub/frontend-config` for the requesting origin and scheme (`csrf_cookie_name`).

### Separate frontend and backend origins

- Put both origins in `public_site_url` (the frontend origin is a trusted source for browser CSRF checks; the first entry is used for links and mail), for example `["https://panel.example.com", "https://api.example.com"]`.
- Enable runtime CORS (`cors_enabled = true`), list the frontend origin in `cors_allowed_origins`, and set `cors_allow_credentials = true`; `*` cannot be combined with credentials. The backend already allows the `X-CSRF-Token` header.
- The frontend sends cookies with `withCredentials: true`. Backend cookies use `Path=/` and `SameSite=Lax`, and over HTTPS `Secure` with the `__Host-` prefix; there is no cross-domain `Domain` option. Deploy the frontend and backend on the same site (for example subdomains of one registrable domain) or on one origin behind a reverse proxy. A truly cross-site frontend (different registrable domain) will not receive `SameSite=Lax` cookies on XHR and is also subject to browser third-party-cookie blocking.
- The built-in app reads the CSRF token from `document.cookie`, which only exposes cookies on the frontend origin. On a different backend origin the page cannot read the backend's host-only CSRF cookie, so cookie-authenticated unsafe requests (session refresh, logout, profile/password changes, uploads) fail with `auth.csrf_missing` after sign-in. With only the two endpoint meta tags, cross-origin sign-in (the login request itself needs no existing session), GET reads and public Yggdrasil calls work; for full cross-origin writes and session refresh, route `/api` through the frontend origin or use the built-in app on the backend origin until the backend exposes a CSRF token handoff to the frontend origin.
- The built-in app CSP already allows `http:`/`https:` connections and images; a custom host serving the app must allow the API origin in `connect-src` and image origins in `img-src`.
- The PWA service worker is scoped to `/app/`; its navigation fallback matches only `/app/...` and runtime caching matches `/app/assets/...`, so cross-origin API requests are neither intercepted nor cached.

## Caching, security headers and ALI

| Content | Cache-Control |
| --- | --- |
| All HTML | `no-cache` |
| `/app/assets/**` | `public, max-age=31536000, immutable` |
| Non-HTML files from `landing_dir` | `public, max-age=3600`, with ETag |
| `/static/**`, `/favicon.svg` | `public, max-age=86400`, with ETag |
| PWA files (`sw.js`, `manifest.webmanifest`, ...) | `no-cache` |

- App HTML (including what `/` returns in `builtin` mode) always uses the built-in CSP and cannot be relaxed. A `dir` landing page and the `redirect` bridge page can set their own with `landing_csp` (for example for external fonts or analytics); setting it in any other mode fails startup. `landing_csp` is the only place where the CSP can be relaxed.
- `/static/**`, `/favicon.svg`, `/sw.js` and `/registerSW.js` always come from the app side; same-named files in `landing_dir` are not served.
- Every frontend HTML response and every landing redirect carries `X-Authlib-Injector-API-Location: /api/yggdrasil/`, so players can paste the bare site URL into a launcher. `/` answers both `GET` and `HEAD` (some launchers probe with `HEAD`).

These placeholders are replaced when HTML is served:

| Placeholder | Source | Meaning |
| --- | --- | --- |
| `%ASTERYGGDRASIL_TITLE%` | Site settings | Site title |
| `%ASTERYGGDRASIL_DESCRIPTION%` | Site settings | Site description |
| `%ASTERYGGDRASIL_FAVICON_URL%` | Site settings | Favicon URL |
| `%ASTERYGGDRASIL_WORDMARK_DARK_URL%` | Site settings | Wordmark resource URL |
| `%ASTERYGGDRASIL_WORDMARK_LIGHT_URL%` | Site settings | Wordmark resource URL |
| `%ASTERYGGDRASIL_CSP%` | Built-in policy | The page's baseline `Content-Security-Policy` |

## Path safety

- Segments that are `.`/`..`, contain backslashes or drive separators, or start with `.` (except `.well-known`) answer 404; files such as `.env` or `.git` are never served.
- The root directory itself may be a symlink; symlinks inside it that resolve outside the root are refused, and links to dot-files are not served either. Only regular files are served.

## Public API a custom landing page can rely on

These anonymous endpoints are a stable contract:

| Endpoint | Purpose |
| --- | --- |
| `GET /api/v1/pub/frontend-config` | Site title, description, icons, registration switch, texture library switch, Yggdrasil settings |
| `GET /api/v1/auth/check` | Whether the site has been initialized |
| `GET /api/v1/pub/texture-library/tags`, `/textures`, `/textures/{id}` | Public texture library: tags, the published textures, one texture |
| `GET /api/v1/pub/texture-previews/{hash}/{file_name}` | Server-rendered texture previews |
| `GET /api/v1/texture-images/{hash}` | Texture image bytes (a library texture's `url`) |
| `/api/yggdrasil/**` | The Yggdrasil / authlib-injector protocol |

Other `/api/v1/**` endpoints serve the built-in app; they can be called but carry no compatibility promise. The full OpenAPI description is attached to every release.

## Migrating from `./frontend-override`

Older releases read the whole frontend from `./frontend-override` in the process working directory. That directory is deprecated and will be removed in the next release:

- In this release, when `app_dir` is unset and `./frontend-override/index.html` is a regular file inside the directory whose module entry `<script src>` points at `/app/assets/` (that is, it was built for `/app/`), it is used as `app_dir` with a warning in the log. Otherwise, for example for an old build that still uses `/` as its base, the server logs a warning and uses the embedded app; rebuild for `/app/`.
- To migrate, put the build anywhere and set `app_dir` (or `landing_dir`) under `[frontend]`. In Docker, mount a read-only volume and point `ASTER__FRONTEND__APP_DIR` at it.

## Practical advice

- **Local development** — build the custom landing directly on the public endpoints above; the rest of `/api/v1/**` can be called but carries no compatibility promise, so keep critical flows off it.
- **Go-live replacement** — change only `app_dir` / `landing_dir` under `[frontend]`, not the binary; the directory must contain `index.html`.
- **Never assume the texture library exists** — landing modes other than `builtin` ship no library page; build one on the public endpoints if you want it, or let the links fall back to the built-in pages.
- **Version alignment** — binary upgrades can bring new endpoints or behaviour changes; re-test your custom frontend with every release, using the OpenAPI description attached to it.
