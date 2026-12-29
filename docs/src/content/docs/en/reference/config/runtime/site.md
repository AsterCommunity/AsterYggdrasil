---
title: "Site and CORS"
description: "Runtime site, branding and cors groups: public site origins, site title and branding, Gravatar mirror, runtime CORS."
---

The only key production deployments genuinely must set is `public_site_url`; branding is decoration and CORS is off by default. Everything here takes effect on save, no restart.

## Site origins (site group)

| Key | Default | Meaning |
| --- | --- | --- |
| `public_site_url` | empty | Public site origins (JSON string array, http(s), no path, no wildcards, ordered). Every externally visible app URL is built from it — see [public base URL](/en/reference/config/runtime/yggdrasil/#public-base-url) |
| `gravatar_base_url` | `https://www.gravatar.com/avatar` | Base URL for Gravatar avatars; can point at a mirror (e.g. `https://cravatar.cn/avatar`). Leading/trailing whitespace and trailing slashes are stripped on save; a non-empty value must be an `http`/`https` base URL with a host, without query/fragment; empty falls back to the default |

## Branding (branding group)

| Key | Default | Meaning |
| --- | --- | --- |
| `branding_title` | `AsterYggdrasil` | Site title shown in the frontend (≤120 bytes, no control characters; empty falls back to the default) |
| `branding_description` | built-in text | Site description (≤300 bytes; empty falls back to the default) |
| `branding_favicon_url` | `/favicon.svg` | Favicon URL (root-relative path or absolute http(s) URL, ≤2048 bytes) |
| `branding_wordmark_dark_url` | empty | Dark-theme wordmark URL (optional) |
| `branding_wordmark_light_url` | empty | Light-theme wordmark URL (optional) |

## CORS (cors group)

| Key | Default | Meaning |
| --- | --- | --- |
| `cors_enabled` | `false` | Enable runtime CORS handling |
| `cors_allowed_origins` | `[]` | JSON array of allowed origins: http(s) origins or `chrome-extension`, `moz-extension`, and `safari-web-extension` origins; a lone `"*"` entry means every origin; stored lowercased, sorted, deduplicated |
| `cors_allow_credentials` | `false` | Whether responses carry `Access-Control-Allow-Credentials` |
| `cors_max_age_secs` | `3600` | Preflight cache duration (seconds) |

The combination of `*` with `cors_allow_credentials = true` is refused at write time. Origins configured through `public_site_url` always count as same-site pages.
