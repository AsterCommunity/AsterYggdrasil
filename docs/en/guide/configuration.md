# Config and Keys

AsterYggdrasil separates static config from runtime config.

- Static config lives in `data/config.toml` and controls database, bind address, cache, object storage, and startup-time settings.
- Runtime config lives in the `aster_forge_system_config` table and controls Yggdrasil policy, public URLs, upload switches, token policy, and signing keys.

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

[object_storage]
backend = "local"
local_root = "storage"
```

Relative paths resolve against the directory containing `data/config.toml`. The default `local_root = "storage"` resolves to `data/storage`. Textures and uploaded user avatars both use this object storage config.

### Generated Secrets

Missing `[auth]` keys `jwt_secret`, `mfa_secret_key`, `signature_key_secret_key` and `verification_secret_key` are generated on the first start and written back to `config.toml` (atomically, mode `0600`, never overwriting a value, and never written back when an `ASTER__AUTH__*` variable supplies them). `signature_key_secret_key` seals the Yggdrasil signature private key (see Signing Keys below); `verification_secret_key` keys the activation, password reset and email change links and their send cooldowns, and replacing it only ends running cooldowns early: links already mailed stay valid. Both must be at least 32 printable ASCII characters, or the server refuses to start.

### Argon2 Concurrency

`auth.password_hash_max_concurrency` caps the number of Argon2 hash/verify jobs per process. The default is `2`, sourced from Forge's `DEFAULT_PASSWORD_HASH_MAX_CONCURRENCY`. Each job reserves about 64 MiB of working memory, so the default allows roughly 128 MiB of concurrent Argon2 memory. Small instances can use `1`; before increasing it, account for instance memory and concurrent logins. Values from 1 to 64 are accepted; anything else refuses startup. This is static config and requires a restart.

`config_sync` synchronizes runtime-config reload hints in multi-process deployments. It is disabled by
default and is not needed for single-process deployments. The currently implemented backend is
`redis`: `endpoint` is the Redis URL. The reload channel is derived from the product namespace and
the Redis database number in `endpoint` (`com:astercosm:yggdrasil:config_reload:db<N>`), so two
deployments sharing one Redis server stay apart by using different database numbers. There is no
`topic` setting: a `topic` in `config.toml` is removed at startup, and `ASTER__CONFIG_SYNC__TOPIC`
refuses startup. Notifications only carry reload hints and changed keys; other
processes reload runtime config from the database instead of trusting values from pub/sub. Every
process also compares its cached runtime config with the database about every 3 minutes, so a change
whose notification was lost still applies within that time. Forge
generates a process-level runtime ID automatically to ignore local notification echoes; products do
not configure it.
When the metrics feature is enabled, config writes, deletes, signing-key rotation, and remote reload
handling emit low-cardinality metrics. Labels include source, operation or decision, status, and
changed-key count; concrete config key names are not used as labels.

### Logging

`[logging]` sets one `level` (`off`, `error`, `warn`, `info`, `debug`, `trace`; default `info`), optional per-module `targets`, and the `[[logging.outputs]]` list. Each output is one of:

- `kind = "console"` with `format = "text"` or `"json"`.
- `kind = "file"` with `path`, `format`, `rotation` (`never`, `hourly`, `daily`; default `daily`) and `retention` (rotated files kept, default `5`, or `"all"`). With rotation, the date goes between the stem and the extension: `logs/aster.log` becomes `logs/aster.2026-12-08.log`.

At most one output of each kind is allowed. Unknown keys are refused. A section still using the earlier `format`, `file`, `enable_rotation` or `max_backups` keys is migrated to `[[logging.outputs]]` at startup, after a backup of `config.toml` is saved (see the [upgrade checklist](/en/deployment/upgrade)); an `ASTER__LOGGING__*` variable for one of those keys stops startup. A log file that cannot be opened and an invalid `RUST_LOG` also stop startup. A valid `RUST_LOG` (`target=level` directives) replaces `level` and `targets`.

```toml
[logging]
level = "info"
targets = { aster_forge_db = "debug" }

[[logging.outputs]]
kind = "console"
format = "text"

[[logging.outputs]]
kind = "file"
path = "logs/aster.log"
format = "json"
rotation = "daily"
retention = 7
```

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

`yggdrasil_signature_private_key` cannot be written through the normal config update endpoint. Admins
should rotate signing keys through the Yggdrasil config action; the action updates both public/private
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

Config writes go through typed normalizers and validators. Do not bypass the service layer and write `aster_forge_system_config` directly.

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
- Metadata derives and returns the new public key.
- Existing tokens do not need to be reissued; signatures are generated when profile properties are built and are not stored in tokens.
- If launchers or servers cached old metadata, verification may fail briefly until metadata is fetched again.

### Private key encryption at rest and the master key

`yggdrasil_signature_private_key` is stored in the database only sealed (encrypted). The master key is the static setting `[auth].signature_key_secret_key` (or the environment variable `ASTER__AUTH__SIGNATURE_KEY_SECRET_KEY`):

- The first start generates a 64-character hex master key and writes it back to `config.toml` (file mode `0600`). An existing value is never overwritten, and a key supplied through the environment is never written back.
- The master key must be at least 32 printable ASCII characters, with no surrounding whitespace and at least 8 distinct characters. A missing or weak key refuses startup; the error names the setting and the fix, never the key.
- When upgrading from an earlier release, the plaintext PEM key in the database is sealed in place at startup. The key pair stays the same, so signatures already issued keep verifying.
- **Back up the master key together with the database.** If it is lost or replaced, the stored private key cannot be opened: startup refuses and never generates a new key on its own. Restore the original master key, or deliberately clear the row and restart to generate a new key pair (the metadata signature public key then changes, and every launcher and server must fetch the metadata again).
- Every instance of a multi-instance deployment needs the same master key. Values copied by `database-migrate` open on the target with the same master key.
- Stop every instance before upgrading: older releases cannot read the sealed key. A downgrade needs the database backup from before the upgrade.

## Sensitive Config

`yggdrasil_signature_private_key` is sensitive:

- It cannot be directly changed from the frontend.
- It must not appear in normal API responses, audit details, or error messages.
- It should be changed only through the rotate action.

`yggdrasil_signature_public_key` mainly exists as a fallback when no private key is available. In normal operation, the public key derived from the private key is authoritative.
