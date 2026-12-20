---
title: "Config and Keys"
description: "AsterYggdrasil separates static config from runtime config."
---

AsterYggdrasil separates static config from runtime config.

- Static config lives in `data/config.toml` and controls database, bind address, cache, object storage, and startup-time settings.
- Runtime config lives in the `system_config` table and controls Yggdrasil policy, public URLs, upload switches, token policy, and signing keys.

## Static Config

Example:

```toml
[server]
host = "127.0.0.1"
port = 3000
temp_dir = ".tmp"

[database]
url = "sqlite://asteryggdrasil.db?mode=rwc"

[cache]
backend = "memory"

[config_sync]
backend = "disabled"
endpoint = ""
topic = "aster_yggdrasil.config_reload"

[object_storage]
backend = "local"
local_root = "storage"
```

Relative paths resolve against the directory containing `data/config.toml`. The default `local_root = "storage"` resolves to `data/storage`. Textures and uploaded user avatars both use this object storage config.

### Argon2 Concurrency

`auth.password_hash_max_concurrency` caps the number of Argon2 hash/verify jobs per process. The default is `2`, sourced from Forge's `DEFAULT_PASSWORD_HASH_MAX_CONCURRENCY`. Each job reserves about 64 MiB of working memory, so the default allows roughly 128 MiB of concurrent Argon2 memory. Small instances can use `1`; before increasing it, account for instance memory and concurrent logins. This is static config and requires a restart.

`config_sync` synchronizes runtime-config reload hints in multi-process deployments. It is disabled by
default and is not needed for single-process deployments. The currently implemented backend is
`redis`: `endpoint` is the Redis URL, and `topic` is the logical reload topic that the service maps
to the transport-specific channel name. Notifications only carry reload hints and changed keys; other
processes reload runtime config from the database instead of trusting values from pub/sub. Forge
generates a process-level runtime ID automatically to ignore local notification echoes; products do
not configure it.
When the metrics feature is enabled, config writes, deletes, signing-key rotation, and remote reload
handling emit low-cardinality metrics. Labels include source, operation or decision, status, and
changed-key count; concrete config key names are not used as labels.

## Yggdrasil Runtime Config

Common keys:

```text
yggdrasil_server_name
yggdrasil_allow_profile_name_login
yggdrasil_allow_skin_upload
yggdrasil_allow_cape_upload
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

The signing key pair (`yggdrasil_signature_private_key`, `yggdrasil_signature_public_key`) cannot be
written through the normal config update endpoint. Admins should rotate signing keys through the Yggdrasil config action; the action updates both public/private
key runtime snapshots and publishes a Forge config-sync reload hint.

The public texture library also uses runtime config:

```text
texture_library_enabled
texture_library_review_required
```

Visual captcha for public authentication flows also uses runtime config:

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

Avatar-related settings also use runtime config:

```text
gravatar_base_url
```

`gravatar_base_url` controls the base URL used to generate Gravatar avatar URLs. The default is
`https://www.gravatar.com/avatar`, and deployments can point it to a mirror such as
`https://cravatar.cn/avatar`. Writes trim surrounding whitespace and trailing slashes. Non-empty
values must be `http`/`https` base URLs with a host and must not include query strings or fragments.
Blank values fall back to the default base URL.

Admin Config API:

```text
GET    /api/v1/admin/config
GET    /api/v1/admin/config/schema
PUT    /api/v1/admin/config/{key}
DELETE /api/v1/admin/config/{key}
POST   /api/v1/admin/config/yggdrasil/action
```

Config writes go through typed normalizers and validators. Do not bypass the service layer and write `system_config` directly.

## Public Texture Library Config

`texture_library_enabled` is the public texture library master switch. When disabled, public texture library entry points, lists, detail pages, copy flow, and report flow should be hidden or disabled by the frontend; backend public texture library APIs also reject related business requests.

`texture_library_review_required` controls whether publishing requires review:

- `true`: user submissions enter `pending_review` and require administrator approval before appearing in the public library.
- `false`: user submissions become `published` immediately.

Both settings are exposed through public frontend config so the frontend can control public entry points, footer links, and user-side texture library actions. Do not hard-code this only in the frontend; backend config remains the source of truth.

## Visual Captcha Config

`auth_captcha_enabled` is the master switch. When enabled, captcha can be required separately for these public authentication flows:

- Local password login.
- Public self-registration.
- Invitation acceptance.
- Registration activation email resend.

Captcha challenges are generated by the server. The frontend reads the public captcha policy to decide whether a flow should show the captcha field. Rendering strength is controlled by `auth_captcha_preset`; allowed values are `readable`, `balanced`, and `hardened`.

Administrators can preview current captcha rendering through the config action:

```text
POST /api/v1/admin/config/auth_captcha/action
```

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
- It must be 32 to 1024 printable ASCII characters with no leading or trailing whitespace; a weak or malformed key refuses startup, naming `secrets.master_key`.
- `database-migrate` takes the same key (`--master-key` or `ASTER_CLI_MASTER_KEY`); the server on the target must use it too.

## Sensitive Config

`mail_smtp_password` and `yggdrasil_signature_private_key` are stored encrypted (sealed settings):

- The admin API never returns them; it reports only whether each is set (`sealed`: `set` / `not_set`).
- The SMTP password is write-only: typing a value replaces it, "Clear" removes it.
- The signing key cannot be directly changed from the frontend.
- It must not appear in normal API responses, audit details, or error messages.
- It should be changed only through the rotate action.

`yggdrasil_signature_public_key` is what the metadata publishes. Startup and the rotate action keep it matching the private key.
