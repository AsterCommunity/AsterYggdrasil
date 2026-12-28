---
title: "Config and Keys"
description: "AsterYggdrasil separates static config from runtime config."
---

AsterYggdrasil separates static config from runtime config.

- Static config lives in `data/config.toml` and decides how the service starts: deployment shape, bind address, database, cache, object storage, logging, rate limits, and more. Changes require a restart.
- Runtime config lives in the `system_config` table and holds site-wide rules adjusted after startup through the admin panel: Yggdrasil policy, public URLs, upload switches, token policy, and signing keys. Saving applies immediately (hot reload), no restart needed.

## Which config goes where

| What you want to do | Where to change it |
| --- | --- |
| Bind address, database, cache, object storage, logging, rate limits, deployment shape | [Static config](#static-config) on this page |
| Prometheus scraping or OTLP export | [Observability](/en/reference/config/observability/) |
| Public site URLs, Yggdrasil URLs, skinDomains, signing keys | [Runtime config](#yggdrasil-runtime-config) and the sections below |
| Registration, login, captcha, email policy | [Runtime config](#yggdrasil-runtime-config) |
| SMTP and mail templates | [Runtime config](#yggdrasil-runtime-config) (the admin panel's mail page works too) |
| S3/MinIO buckets and public-read CORS | [Object Storage](/en/admin/object-storage/) |
| Custom frontend or landing page | `[frontend]` on this page and [Custom Frontend](/en/admin/custom-frontend/) |
| Multi-instance deployments sharing state | `[deployment]` on this page and [Docker Deployment](/en/deploy/docker/) |

Rule of thumb: things the service must know before it starts go into `config.toml`; site-wide rules adjusted while the service is running go through the admin panel or the Admin Config API.

## The configuration file

On first startup, if there is no `data/config.toml` in the working directory, a default file is generated and two auto-generated secrets are written back into it: `auth.jwt_secret` and `secrets.master_key`.

Config precedence:

```text
ASTER__ environment variables  >  config.toml  >  built-in defaults
```

- Environment variables follow `ASTER__<SECTION>__<KEY>`; nested sections keep chaining double underscores, such as `ASTER__OBSERVABILITY__PROMETHEUS__ENABLED`. Values are parsed as TOML scalars where possible (`true`, numbers); everything else is read as a string.
- There are no other config channels: `.env` file loading has been removed, do not use it. `ASTER_CLI_*` variables (such as `ASTER_CLI_CONFIG_FILE`, `ASTER_CLI_DATA_DIR`, `ASTER_CLI_MASTER_KEY`) are inputs to the operations CLI itself, not service config.
- `--config-file` names the config file directly; `--data-dir` points at the instance data directory (its `config.toml` is used). The two are mutually exclusive.

Relative paths (`server.temp_dir`, `object_storage.local_root`, `frontend.app_dir`, `frontend.landing_dir`, the file part of SQLite URLs) resolve against the directory containing the config file; a resolved path may not escape the instance root, or startup is refused. For `data/config.toml` the instance root is the parent of `data/`.

## Static Config

Every section has defaults, so `config.toml` only needs the values you want to override — an empty file boots. Unknown sections and unknown keys refuse startup; typos are never silently ignored.

Configuration keys written by earlier releases migrate at startup and the file is rewritten in the new shape (the original is backed up as `config.toml.bak-*`) — the flat `[logging]` keys of older releases and the removed `[config_sync].topic` among them. A deprecated key set through the environment (`ASTER__*`) refuses startup instead; unset it. The migration table is `src/config/loader/migrations.rs`.

Minimal example:

```toml
[server]
host = "127.0.0.1"
port = 3000

[database]
url = "sqlite://asteryggdrasil.db?mode=rwc"

[cache]
backend = "memory"
```

### [deployment]

```toml
[deployment]
profile = "single"
```

| Option | Default | Meaning |
| --- | --- | --- |
| `profile` | `"single"` | `single`: one process, instance-local dependencies allowed (SQLite, memory cache, local files). `cluster`: multiple instances sharing state |

`cluster` requires all four shared dependencies at once, and startup lists anything missing and refuses: a PostgreSQL/MySQL database, `cache.backend = "redis"` (with `endpoint`), `config_sync.backend = "redis"` (with `endpoint`), and `object_storage.backend = "s3"` or `"minio"`.

### [server]

```toml
[server]
host = "127.0.0.1"
port = 3000
workers = 0
temp_dir = ".tmp"
```

| Option | Default | Meaning |
| --- | --- | --- |
| `host` | `"127.0.0.1"` | Bind address. The loopback default keeps a fresh install off all interfaces |
| `port` | `3000` | Bind port |
| `workers` | `0` | HTTP worker count; `0` means the number of CPUs |
| `temp_dir` | `".tmp"` | Scratch directory for uploads and other transient files; relative values resolve against the instance root, defaulting to `<data>/.tmp` |

### [worker]

```toml
[worker]
drain_timeout_secs = 20
cancellation_timeout_secs = 5
```

| Option | Default | Meaning |
| --- | --- | --- |
| `drain_timeout_secs` | `20` | Graceful-shutdown budget for finishing in-flight HTTP requests |
| `cancellation_timeout_secs` | `5` | Follow-up budget for background workers before the remaining ones are aborted |

Their sum must not exceed 24 hours (86400 seconds), or startup is refused.

### [database]

```toml
[database]
url = "sqlite://asteryggdrasil.db?mode=rwc"
pool_size = 10
retry_count = 3
```

| Option | Default | Meaning |
| --- | --- | --- |
| `url` | omitted = the instance's own SQLite file | Database URL: `sqlite://`, `postgres://` (or `postgresql://`), `mysql://`; an unsupported scheme or a backend this build lacks refuses startup |
| `pool_size` | `10` | Connection pool size (non-SQLite connections and SQLite reader pools) |
| `retry_count` | `3` | Connection-establishment retries at startup |

Credentials may also be structured, keeping raw credentials out of debug output:

```toml
[database]
url = { base_url = "postgres://db:5432/asteryggdrasil", username = "RAW_USERNAME", password = "RAW_PASSWORD" }
```

### [auth]

```toml
[auth]
password_hash_max_concurrency = 2
```

| Option | Default | Meaning |
| --- | --- | --- |
| `jwt_secret` | generated on first startup (32 bytes in hex) and written back to `config.toml` | HMAC secret for signing and verifying JWTs. Every instance sharing the database needs the same value; rotating it invalidates every outstanding token |
| `password_hash_max_concurrency` | `2` | Per-process cap on concurrent Argon2 hash/verify jobs |

Each `password_hash_max_concurrency` job reserves about 64 MiB of working memory, so the default peaks at roughly 128 MiB; small instances can use `1`. A value of `0` is refused while the file is read. Evaluate instance memory and login concurrency before raising it; changes require a restart.

### [secrets]

```toml
[secrets]
master_key = "…64 hex characters…"
```

`master_key` seals the secrets stored in the database (the SMTP password, the Yggdrasil signing key, and external sign-in providers' client secrets). See [Master Key](#master-key) below.

### [cache]

```toml
[cache]
backend = "memory"
endpoint = ""
default_ttl = 3600
```

| Option | Default | Meaning |
| --- | --- | --- |
| `backend` | `"memory"` | `memory` or `redis` (case-insensitive) |
| `endpoint` | empty | Redis connection URL; required when `backend = "redis"`. The URL's database number isolates deployments sharing a server |
| `default_ttl` | `3600` | Default time-to-live in seconds for cache entries without an explicit TTL |

The GCRA rate-limit buckets live here too: on Redis every instance enforces one shared quota; on memory each instance counts on its own.

### [config_sync]

```toml
[config_sync]
backend = "disabled"
endpoint = ""
```

| Option | Default | Meaning |
| --- | --- | --- |
| `backend` | `"disabled"` | `disabled`: one instance, no sync. `redis`: runtime-config reload signals over Redis pub/sub (required for multi-instance deployments; the `cluster` profile enforces it) |
| `endpoint` | empty | Redis URL; required when `backend = "redis"` |

The `topic` key has been removed: the reload channel is derived from the product namespace and the Redis database number of `endpoint`. A `topic` line left in `config.toml` is migrated away at startup (the file is rewritten after a backup); the environment variable `ASTER__CONFIG_SYNC__TOPIC` refuses startup — unset it.

Notifications only carry reload hints naming the changed keys, never config values; other processes reload runtime config from the database. Forge generates a process-level runtime ID automatically to ignore local notification echoes; products do not configure it.

### [object_storage]

```toml
[object_storage]
backend = "local"
local_root = "storage"
```

| Option | Default | Meaning |
| --- | --- | --- |
| `backend` | `"local"` | `local` (filesystem), `s3`, or `minio` (object storage; the `cluster` profile enforces an object backend) |
| `local_root` | `"storage"` | File root for the `local` backend; relative values resolve against the instance root, defaulting to `<data>/storage` |

Textures and uploaded user avatars both use this object storage config. The `[object_storage.s3]` connection fields (endpoint, region, bucket, base_path, access_key_id, secret_access_key, force_path_style) are covered in [Object Storage](/en/admin/object-storage/).

### [logging]

```toml
[logging]
level = "info"
targets = { aster_forge_db = "warn" }

[[logging.outputs]]
kind = "console"
format = "text"
```

| Option | Default | Meaning |
| --- | --- | --- |
| `level` | `"info"` | Level for every target not listed in `targets`: `trace` / `debug` / `info` / `warn` / `error` |
| `targets` | empty | Per-target levels keyed by module path (such as `aster_forge_db`, `sqlx::query`); a target matches itself and every module below it, longest match wins |
| `outputs` | one text console output | Where events go, see below |

Each entry of `outputs` is an array-of-tables entry with `kind` set to `console` or `file` (at most one of each `kind`):

```toml
[[logging.outputs]]
kind = "file"
path = "logs/aster.log"
format = "json"
rotation = "daily"
retention = 7
```

| file output option | Default | Meaning |
| --- | --- | --- |
| `path` | required | Log file path; missing directories are created. With rotation, the date goes between the stem and the extension (`logs/aster.2026-12-06.log`) |
| `format` | `"text"` | `text` or `json` |
| `rotation` | `"daily"` | `never` / `hourly` / `daily` |
| `retention` | `5` | Rotated files kept; only allowed when `rotation` is not `never` |

Validation rules: `outputs` must not be empty; each `kind` may appear at most once; `path` must end in a file name; `retention` only applies to rotating outputs; `targets` keys must be module paths. The earlier top-level keys (`format`, `file`, `enable_rotation`, `max_backups`) migrate to the `outputs` form at startup (backup, then rewrite); their environment-variable equivalents refuse startup.

### [observability]

Prometheus scraping and OTLP export, including feature gating and Basic authentication, are covered in [Observability](/en/reference/config/observability/).

### [network_trust]

```toml
[network_trust]
trusted_proxies = []
```

| Option | Default | Meaning |
| --- | --- | --- |
| `trusted_proxies` | `[]` | Trusted upstream proxy IP ranges, each a CIDR (`10.0.0.0/8`, `2001:db8::/32`) or a single IP (`192.0.2.1`, `::1`). Only `X-Forwarded-For`/`X-Forwarded-Proto`/`X-Forwarded-Host` headers from these addresses are honored, so request-bound modules (rate limiting, audit, …) see the real client IP |

Keep this empty when the service faces the internet directly. Behind a reverse proxy or CDN, list every proxy hop in front of this service (the proxy's address as this service sees it, plus the CDN's published ranges), or all players share the proxy's IP. An empty or malformed entry refuses the whole configuration at load. See [Docker Deployment](/en/deploy/docker/).

### [rate_limit]

```toml
[rate_limit]
enabled = true

[rate_limit.auth]
seconds_per_request = 2
burst_size = 5
```

| Option | Default | Meaning |
| --- | --- | --- |
| `enabled` | `true` | Rate-limit master switch, on by default to protect authentication endpoints |
| `redis_eviction` | `"require_no_eviction"` | Policy for a Redis that may evict keys, see below |
| `[rate_limit.auth]` | 2 seconds/request, burst 5 | Site credential and auth-flow endpoints (login, registration, password/email flows, passkey login, external-auth flows), per client IP; also the per-username attempt bucket every password attempt (site and launcher) draws from |
| `[rate_limit.yggdrasil_auth]` | 1 second/request, burst 20 | The launcher's password endpoints (Yggdrasil `authenticate` and `signout`), per client IP. Looser than `auth`: players behind one address add accounts in their launchers together. Yggdrasil `refresh`/`validate`/`invalidate` are exempt |
| `[rate_limit.public]` | 1 second/request, burst 30 | Anonymous public reads: texture library browsing, the frontend bootstrap config, session check, captcha and external-auth provider discovery. Launcher and game-server protocol traffic and texture previews are exempt |
| `[rate_limit.api]` | 1 second/request, burst 120 | Signed-in site API (account, profiles, wardrobe, profile and session management) and the admin API; the Yggdrasil texture upload/delete API has its own bucket |

A tier section that sets only one field takes the other from that tier's own default (for example, `[rate_limit.auth]` with just `seconds_per_request = 1` keeps the auth burst of 5). The thresholds are GCRA: a full bucket admits `burst_size` requests at once, then one more every `seconds_per_request`. Both `seconds_per_request` and `burst_size` must be positive.

`redis_eviction` states what the shared limiter requires of a Redis cache's eviction setting:

- `require_no_eviction` (the default): at startup the limiter checks Redis's `maxmemory`/`maxmemory-policy` and refuses to start when Redis may evict rate-limit buckets (or the fields cannot be read).
- `accept_eviction_risk`: start whatever the eviction setting; under memory pressure Redis may drop a bucket, which admits up to `burst_size` extra requests, and startup logs one warning.

The setting does not apply to the memory backend (per-instance counting).

### [frontend]

The site is split by the first path segment: `/app/**` belongs to the player/admin app, every other non-API path belongs to the landing page. Each side can be replaced without recompiling.

```toml
[frontend]
app_dir = ""
landing_mode = "builtin"
landing_dir = ""
landing_redirect_url = ""
landing_csp = ""
```

| Option | Default | Meaning |
| --- | --- | --- |
| `app_dir` | empty (embedded app) | Directory replacing the embedded app under `/app/**`; the build must use `/app/` as its public base path. Relative values resolve against the config file's directory |
| `landing_mode` | `"builtin"` | `builtin`: `/` serves the app shell rendering the built-in home page. `dir`: serve a deployment-provided static site from `landing_dir`. `disabled`: no landing page, landing paths send visitors to the app. `redirect`: the landing page lives on another site |
| `landing_dir` | empty | Required when `landing_mode = "dir"`; the static site directory |
| `landing_redirect_url` | empty | Required when `landing_mode = "redirect"`; must be an absolute `http(s)` URL with a host |
| `landing_csp` | empty (built-in policy) | `Content-Security-Policy` header for a landing directory or the redirect bridge page. Only allowed with `dir`/`redirect`, refused in the other modes; must not contain control characters (a header is one line) |

:::caution[Legacy directory]
When `frontend.app_dir` is unset, the old working-directory `./frontend-override` is still honored once, with a deprecation warning. That compatibility is removed from v0.1.0-beta.4 on; use `frontend.app_dir`.
:::

See [Custom Frontend](/en/admin/custom-frontend/) for the full customization story.

## Yggdrasil Runtime Config

Runtime config is organized in groups and edited through the Admin Config API; saving applies immediately:

```text
GET    /api/v1/admin/config
GET    /api/v1/admin/config/schema
PUT    /api/v1/admin/config/{key}
DELETE /api/v1/admin/config/{key}
POST   /api/v1/admin/config/yggdrasil/action
```

Config writes go through typed normalizers and validators. Do not bypass the service layer and write `system_config` directly.

### Public site (site group)

| Key | Default | Meaning |
| --- | --- | --- |
| `public_site_url` | empty | The site's public origins (JSON string array, http(s), no path, no wildcards, in order). Every externally visible application URL is built from it; see [public base URL](#public-base-url) |
| `gravatar_base_url` | `https://www.gravatar.com/avatar` | Base URL for Gravatar avatar URLs; point it at a mirror such as `https://cravatar.cn/avatar`. Writes trim surrounding whitespace and trailing slashes; non-empty values must be `http`/`https` base URLs with a host and without query/fragment; blank falls back to the default |

### Branding (branding group)

| Key | Default | Meaning |
| --- | --- | --- |
| `branding_title` | `AsterYggdrasil` | Site title shown in the frontend (≤120 bytes, no control characters; empty falls back to the default) |
| `branding_description` | built-in text | Site description (≤300 bytes; empty falls back to the default) |
| `branding_favicon_url` | `/favicon.svg` | Favicon URL (root-relative path or absolute http(s) URL, ≤2048 bytes) |
| `branding_wordmark_dark_url` | empty | Dark-theme wordmark URL (optional) |
| `branding_wordmark_light_url` | empty | Light-theme wordmark URL (optional) |

### Yggdrasil protocol (yggdrasil group)

Common keys:

```text
yggdrasil_server_name
yggdrasil_allow_profile_name_login
yggdrasil_allow_skin_upload
yggdrasil_allow_cape_upload
yggdrasil_enable_profile_key
yggdrasil_enable_mojang_anti_features
yggdrasil_token_ttl_days
yggdrasil_max_active_tokens
yggdrasil_max_texture_upload_bytes
yggdrasil_max_texture_pixels
yggdrasil_skin_domains
yggdrasil_public_base_url
yggdrasil_texture_public_base_url
yggdrasil_signature_public_key
yggdrasil_signature_private_key
```

| Key | Default | Meaning |
| --- | --- | --- |
| `yggdrasil_server_name` | `AsterYggdrasil` | Server name exposed in authlib-injector metadata |
| `yggdrasil_allow_profile_name_login` | `true` | Allow launcher login using Minecraft profile names |
| `yggdrasil_allow_skin_upload` | `true` | Allow profiles to upload skin textures |
| `yggdrasil_allow_cape_upload` | `true` | Allow profiles to upload cape textures |
| `yggdrasil_enable_profile_key` | `true` | Expose authlib-injector profile key support and serve player certificate endpoints |
| `yggdrasil_enable_mojang_anti_features` | `true` | Expose authlib-injector Minecraft services anti-feature policy endpoints |
| `yggdrasil_token_ttl_days` | `15` | Launcher access token lifetime (days, 1–365) |
| `yggdrasil_max_active_tokens` | `10` | Active launcher tokens kept per user; issuing one beyond the cap revokes the oldest |
| `yggdrasil_max_texture_upload_bytes` | `4194304` (4 MiB) | Maximum uploaded texture file size in bytes, enforced while streaming multipart data |
| `yggdrasil_max_texture_pixels` | `16777216` (4096×4096) | Maximum texture pixel count (width×height), checked from PNG dimensions before decode |
| `yggdrasil_skin_domains` | `[".minecraft.net", ".mojang.com"]` | Extra texture domain allowlist, see [skinDomains](#skindomains) |
| `yggdrasil_public_base_url` | empty | Yggdrasil API root override, see [public base URL](#public-base-url) |
| `yggdrasil_texture_public_base_url` | empty | Object-storage/CDN direct-link override, see [public base URL](#public-base-url) |
| `yggdrasil_signature_public_key` | empty | RSA public key (PEM) published in metadata; startup and the rotate action keep it matching the private key |
| `yggdrasil_signature_private_key` | empty (sealed) | RSA private key (PEM) signing texture properties, rotate-only action, see [Signing Keys](#signing-keys) |

The signing key pair (`yggdrasil_signature_private_key`, `yggdrasil_signature_public_key`) cannot be written through the normal config update endpoint. Admins should rotate signing keys through the Yggdrasil config action; the action updates both public/private key runtime snapshots and publishes a Forge config-sync reload hint.

### Public authentication and sessions (auth group)

| Key | Default | Meaning |
| --- | --- | --- |
| `auth_access_token_ttl_secs` | `900` | Site access token lifetime (seconds); changes apply to tokens issued afterwards |
| `auth_refresh_token_ttl_secs` | `604800` (7 days) | Site refresh token lifetime (seconds) |
| `auth_allow_user_registration` | `true` | Allow users to register after the initial setup |
| `auth_register_activation_enabled` | `false` | Newly registered users must activate via emailed link before signing in (requires mail) |
| `auth_register_activation_ttl_secs` | `86400` (1 day) | How long a registration waits for activation (600–2592000 seconds) |
| `auth_user_invitation_ttl_secs` | `604800` | User invitation token lifetime (seconds) |
| `auth_contact_change_ttl_secs` | `86400` | Contact-change confirmation token lifetime (seconds) |
| `auth_password_reset_ttl_secs` | `3600` | Password reset token lifetime (seconds) |
| `auth_contact_verification_resend_cooldown_secs` | `60` | Minimum cooldown between contact verification sends (seconds) |
| `auth_password_reset_request_cooldown_secs` | `60` | Minimum cooldown between password reset requests (seconds) |
| `auth_email_code_login_enabled` | `false` | Enable email-code login (requires mail) |
| `auth_passkey_login_enabled` | `true` | Enable passkey (WebAuthn) login |
| `auth_external_first_password_required` | `true` | Require an account created by an external sign-in provider to set a local password at its first sign-in |
| `auth_email_code_login_allow_totp_fallback` | `false` | Allow an email code as a fallback for TOTP challenges |
| `auth_email_code_login_ttl_secs` | `600` | Login email code lifetime (seconds) |
| `auth_email_code_login_resend_cooldown_secs` | `60` | Minimum cooldown between login code sends (seconds) |
| `auth_local_email_allowlist` | empty | Email addresses and exact ASCII domains allowed for local accounts; empty = no restriction |
| `auth_local_email_blocklist` | empty | Blocked email addresses and exact ASCII domains; blocklist wins over allowlist |

### Visual captcha (auth_captcha_* keys)

```text
auth_captcha_enabled
auth_captcha_login_required
auth_captcha_register_required
auth_captcha_invitation_accept_required
auth_captcha_register_activation_resend_required
auth_captcha_preset
auth_captcha_ttl_secs
auth_captcha_length
auth_captcha_max_attempts
```

| Key | Default | Meaning |
| --- | --- | --- |
| `auth_captcha_enabled` | `false` | Captcha master switch |
| `auth_captcha_login_required` | `true` | Local password login requires a captcha |
| `auth_captcha_register_required` | `true` | Public self-registration requires a captcha |
| `auth_captcha_invitation_accept_required` | `true` | Invitation acceptance requires a captcha |
| `auth_captcha_register_activation_resend_required` | `true` | Resending the registration activation email requires a captcha |
| `auth_captcha_preset` | `balanced` | Rendering strength: `readable` / `balanced` / `hardened` |
| `auth_captcha_ttl_secs` | `120` | Captcha challenge lifetime (1–3600 seconds) |
| `auth_captcha_length` | `5` | Captcha character count (4–8) |
| `auth_captcha_max_attempts` | `3` | Attempts allowed per challenge (1–10) |

Each flow requires a captcha only while the master switch is on. Captcha challenges are generated by the server. The frontend reads the public captcha policy to decide whether a flow should show the captcha field. Administrators can preview current captcha rendering through the config action:

```text
POST /api/v1/admin/config/auth_captcha/action
```

### Cross-origin (cors group)

| Key | Default | Meaning |
| --- | --- | --- |
| `cors_enabled` | `false` | Enable runtime CORS handling |
| `cors_allowed_origins` | empty | Allowed origins, comma-separated http(s) origins; a lone `*` admits every origin; stored lower-cased, sorted and deduplicated |
| `cors_allow_credentials` | `false` | Whether responses include `Access-Control-Allow-Credentials` |
| `cors_max_age_secs` | `3600` | Preflight cache duration (seconds) |

The combination of `*` with `cors_allow_credentials = true` is refused at write time. The site's own origins from `public_site_url` always count as same-site pages.

### Audit (audit group)

| Key | Default | Meaning |
| --- | --- | --- |
| `audit_log_enabled` | `true` | Audit recording master switch |
| `audit_log_retention_days` | `180` | Audit retention in days; `0` keeps records forever |
| `audit_log_recorded_actions` | all actions | Allowlist of recorded audit actions (JSON string array). An explicit list is executed as it is: actions a later release adds are not recorded until an admin adds them |

### Mail (mail group)

SMTP settings:

| Key | Default | Meaning |
| --- | --- | --- |
| `mail_smtp_host` | empty | SMTP server hostname |
| `mail_smtp_port` | `587` | SMTP port |
| `mail_smtp_username` | empty | SMTP username for authenticated delivery |
| `mail_smtp_password` | empty (sealed, write-only) | SMTP password, encrypted with `secrets.master_key` |
| `mail_from_address` | empty | From address |
| `mail_from_name` | `AsterYggdrasil` | From display name |
| `mail_security` | `true` | Whether SMTP uses encryption: port 465 uses implicit TLS, other ports use STARTTLS when enabled |

Mail delivery counts as configured only when both `mail_smtp_host` and `mail_from_address` are set (the public `mail_configured` flag; `mail_links_available` also needs `public_site_url`). While it is not configured, an external sign-in provider's "create the account after mail confirmation" takes effect as "create the account at the first sign-in", and a sign-in that needs the address confirmed by mail fails with `mail.not_configured`.

Mail templates: each of the ten mails (registration activation, contact-change confirmation/notice, password reset/notice, external-auth email verification, login email code, user invitation, address-in-use notice, sign-in-method-added notice) has a `mail_template_<code>_subject` / `mail_template_<code>_html` pair, defaulting to the templates bundled with the binary. The admin panel's mail page edits templates and sends test mails.

### Public texture library (texture_library group)

```text
texture_library_enabled
texture_library_review_required
```

`texture_library_enabled` is the public texture library master switch. When disabled, public texture library entry points, lists, detail pages, copy flow, and report flow should be hidden or disabled by the frontend; backend public texture library APIs also reject related business requests.

`texture_library_review_required` controls whether publishing requires review:

- `true`: user submissions enter `pending_review` and require administrator approval before appearing in the public library.
- `false`: user submissions become `published` immediately.

Both settings are exposed through public frontend config so the frontend can control public entry points, footer links, and user-side texture library actions. Do not hard-code this only in the frontend; backend config remains the source of truth.

### Texture preview rendering (texture_preview group)

Server-side texture preview parameters. Common keys:

| Key | Default | Meaning |
| --- | --- | --- |
| `texture_preview_engine` | `skin-3d` | Render engine: `skin-3d` (isometric front/back views) or `skin-2d` (flat face layout) |
| `texture_preview_profile` | `default` | 3D quality profile: `fast` / `default` / `quality` (supersampling 1/2/3) |
| `texture_preview_width` | `430` | Preview width in pixels |
| `texture_preview_height` | `430` | Preview height in pixels |
| `texture_preview_background` | `transparent` | Background: `transparent`/`none`, `white`, `black`, `#RRGGBB`, `#RRGGBBAA` |
| `texture_preview_show_outer_layer` | `true` | Whether the skin's second (hat) layer is drawn |
| `texture_preview_3d_scale` | `11.5` | 3D model scale |
| `texture_preview_3d_pitch` | `30` | 3D camera pitch in degrees |
| `texture_preview_3d_front_yaw` | `-45` | 3D front-view yaw in degrees |
| `texture_preview_3d_back_yaw` | `135` | 3D back-view yaw in degrees |
| `texture_preview_3d_spacing` | `35` | 3D front/back view spacing |
| `texture_preview_3d_x_offset` / `texture_preview_3d_y_offset` | `0` / `-24` | 3D view group offset in pixels |
| `texture_preview_3d_center_y` | `0.56` | 3D vertical center anchor ratio |
| `texture_preview_3d_supersampling` | `2` | 3D supersampling factor (1–4); a stored non-default value overrides the profile's |
| `texture_preview_2d_padding` | `24` | 2D layout padding in pixels |
| `texture_preview_2d_spacing` | `35` | 2D face spacing in pixels |

### Background tasks and maintenance (operations group)

| Key | Default | Meaning |
| --- | --- | --- |
| `mail_outbox_dispatch_interval_secs` | `5` | Seconds between mail outbox dispatch polls |
| `mail_outbox_retention_days` | `30` | Days delivered/failed/superseded outbox rows are kept; `0` forever |
| `background_task_dispatch_interval_secs` | `5` | Default interval for background task dispatch loops (seconds) |
| `background_task_dispatch_idle_max_interval_secs` | `60` | Maximum idle backoff interval for dispatch loops (seconds) |
| `background_task_max_concurrency` | `4` | Tasks of a lane running at once (1–64), the same cap per process and across the cluster |
| `task_retention_days` | `1` | Days finished background tasks are kept; `0` forever |
| `task_list_max_limit` | `100` | Maximum page size accepted by background task list APIs |
| `maintenance_cleanup_interval_secs` | `3600` | Maintenance sweep interval (60–86400 seconds); also the interval of every Forge upkeep task |

## public base URL

For normal deployments, configure `public_site_url` first:

```json
["https://skin.example.com"]
```

When `yggdrasil_public_base_url` is not configured, the server derives the Yggdrasil API root and texture URLs from the first valid `public_site_url`:

```text
https://skin.example.com/api/yggdrasil/textures/{hash}
```

`yggdrasil_public_base_url` is an advanced override. It is also a JSON string array:

```json
["https://skin.example.com/api/yggdrasil"]
```

When configured, the server uses the first valid http/https URL to build texture URLs. Base URLs may include a path:

```text
https://skin.example.com/api/yggdrasil/textures/{hash}
```

If neither `yggdrasil_public_base_url` nor `public_site_url` has a usable value, Yggdrasil profile texture responses return a configuration error. Protocol responses do not emit relative texture URLs.

`yggdrasil_texture_public_base_url` is an object-storage/CDN direct URL override for publicly readable, privately writable S3 buckets or CDNs. It is a plain string, not an array:

```text
https://cdn.example.com/env/production/textures
```

When configured, uploaded textures use `{yggdrasil_texture_public_base_url}/{storage_key}`, such as `https://cdn.example.com/env/production/textures/ab/abcdef...png`. Default skins are not stored in object storage and still use the Yggdrasil API URL.

If this URL points to an S3 bucket or CDN, the frontend texture preview loads images directly from that domain. The bucket/CDN must allow anonymous `GET`/`HEAD` CORS reads from the public site origins in `public_site_url`. Browser upload CORS is not needed here because uploads always stream from the server to object storage.

> **The direct-link tradeoff.** With direct links configured, uploaded textures are served straight from the bucket/CDN, bypassing the server: withdrawal, visibility and moderation decisions apply only to server-served URLs (`/api/yggdrasil/textures/{hash}`) and no longer to the bucket's content — under content addressing a "withdrawn" texture stays reachable as long as its object exists. Startup logs a `tracing` warning stating this while the setting is configured. Deployments that need origin-level revocation must not configure it.

## skinDomains

`yggdrasil_skin_domains` is also a JSON string array. It is an extra texture domain allowlist. authlib-injector validates that texture URL hosts are covered by metadata `skinDomains`.

Rules can be:

- Exact domains, such as `skin.example.com`.
- Dot-prefixed domains, such as `.example.com`.

Metadata responses automatically include Mojang's official domains `.minecraft.net` and `.mojang.com`, plus the current effective texture URL host. Configure `yggdrasil_skin_domains` only when allowing additional CDN or external texture domains.

## Signing Keys

authlib-injector requires the server to sign some profile properties:

- `hasJoined` responses.
- `profile/{uuid}?unsigned=false` responses.

AsterYggdrasil signs with an RSA private key and exposes the public key in metadata.

The private key cannot be changed through the normal config set API. Rotate it with the config action:

```text
POST /api/v1/admin/config/yggdrasil/action
```

Action type:

```text
rotate_yggdrasil_signature_key
```

After rotation:

- Newly generated textures properties use the new private key.
- Metadata returns the new public key, stored with the private key.
- Existing tokens do not need to be reissued; signatures are generated when profile properties are built and are not stored in tokens.
- If launchers or servers cached old metadata, verification may fail briefly until metadata is fetched again.

## Master Key

`[secrets] master_key` encrypts the secrets stored in the database: the SMTP password, the Yggdrasil signing key and the external sign-in providers' client secrets. It is generated on the first start and written to `config.toml`.

- Every instance using the same database needs the same key; keep it with your backups. Losing it loses those secrets: set the SMTP password and the client secrets again in the admin panel, and rotate the signing key. A stored secret the key does not open refuses startup, naming `secrets.master_key`.
- It must be 32 to 1024 printable ASCII characters with no leading or trailing whitespace and at least 8 distinct characters; a weak or malformed key refuses startup, naming `secrets.master_key`.
- `database-migrate` takes the same key (`--master-key` or `ASTER_CLI_MASTER_KEY`); the server on the target must use it too.

## Sensitive Config

`mail_smtp_password` and `yggdrasil_signature_private_key` are stored encrypted (sealed settings):

- The admin API never returns them; it reports only whether each is set (`sealed`: `set` / `not_set`).
- The SMTP password is write-only: typing a value replaces it, "Clear" removes it.
- The signing key cannot be directly changed from the frontend.
- They must not appear in normal API responses, audit details, or error messages.
- They should be changed only through the rotate action.

`yggdrasil_signature_public_key` is what the metadata publishes. Startup and the rotate action keep it matching the private key.
