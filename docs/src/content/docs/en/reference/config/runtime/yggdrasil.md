---
title: "Yggdrasil Protocol"
description: "The runtime yggdrasil group: protocol policy, upload switches, token policy, public URLs, skinDomains and signing-key rotation."
---

The one thing production deployments must solve in this group is the public URL: configure `public_site_url` (site group) or `yggdrasil_public_base_url`, or profile textures responses will fail. Every other key's default works as-is; signing keys never go through the ordinary config API, only the rotate action.

## Fields

Common keys:

```text
yggdrasil_server_name
yggdrasil_implementation_name
yggdrasil_allow_profile_name_login
yggdrasil_profile_name_policy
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
| `yggdrasil_server_name` | `AsterYggdrasil` | Server name in the authlib-injector metadata |
| `yggdrasil_implementation_name` | `AsterYggdrasil` | authlib-injector metadata `implementationName` (`implementationVersion` is fixed at `1.0.0`, not the deployment version) |
| `yggdrasil_allow_profile_name_login` | `true` | Allow signing into launchers with a Minecraft profile name |
| `yggdrasil_profile_name_policy` | `[A-Za-z0-9_]{3,16}` | Player name matching rule (Rust regex, full-name match) that also drives metadata `meta.feature.username_check`, see [Player Name Rule](#player-name-rule) below |
| `yggdrasil_allow_skin_upload` | `true` | Allow skin uploads on profiles |
| `yggdrasil_allow_cape_upload` | `true` | Allow cape uploads on profiles |
| `yggdrasil_enable_profile_key` | `true` | Expose authlib-injector profile key support and the player certificate endpoint |
| `yggdrasil_enable_mojang_anti_features` | `true` | Expose the authlib-injector Minecraft services anti-features policy endpoint |
| `yggdrasil_token_ttl_days` | `15` | Launcher access token lifetime (days, 1–365) |
| `yggdrasil_max_active_tokens` | `10` | Active launcher tokens kept per user; the oldest is revoked beyond the cap |
| `yggdrasil_max_texture_upload_bytes` | `4194304` (4 MiB) | Upload size cap for texture files (bytes), enforced while streaming the multipart body |
| `yggdrasil_max_texture_pixels` | `16777216` (4096×4096) | Pixel cap for uploaded textures (width×height), checked from dimensions before PNG decode |
| `yggdrasil_skin_domains` | `[".minecraft.net", ".mojang.com"]` | Extra texture-domain allowlist, see [skinDomains](#skindomains) below |
| `yggdrasil_public_base_url` | empty | Yggdrasil API root override, see [public base URL](#public-base-url) below |
| `yggdrasil_texture_public_base_url` | empty | Object store/CDN direct-link override, see [public base URL](#public-base-url) below |
| `yggdrasil_signature_public_key` | empty | RSA public key (PEM) published in metadata; startup and the rotate action keep it matched with the private key |
| `yggdrasil_signature_private_key` | empty (sealed) | RSA private key (PEM) used to sign textures; rotate action only, see [signing keys](#signing-keys) below |

The signing key pair (`yggdrasil_signature_private_key`, `yggdrasil_signature_public_key`) cannot be written through the ordinary config update API. Admins rotate the signing key with the Yggdrasil config action; rotation updates both keys' runtime snapshot and publishes a reload hint through Forge config sync.

## Player Name Rule

In the Yggdrasil settings, enter a [Rust regular expression](https://docs.rs/regex/latest/regex/#syntax) for the entire player name. The default is `[A-Za-z0-9_]{3,16}`. To also allow Chinese characters, use `[A-Za-z0-9_\p{Han}]{2,16}`.

Enter a nonempty expression of up to 1024 bytes. The compiled NFA has a 1 MiB limit. When you save, the server checks all existing names. If any would fail the new rule, rename those profiles first.

On creation and rename, the server removes control and format characters and line and paragraph separators. It then normalizes the name to NFC before validation and duplicate checks. Names must fit in 1–16 UTF-16 code units and exclude whitespace and `§`.

When the expression only allows characters within `[A-Za-z0-9_]`, `meta.feature.username_check` is `true`. Allowing other characters, including Chinese characters or hyphens, sets it to `false`. Have launchers fetch fresh metadata after changing the rule.

## Public base URL

Normal deployments configure `public_site_url` first:

```json
["https://skin.example.com"]
```

When `yggdrasil_public_base_url` is not set, the server derives the Yggdrasil API and texture URLs from the first valid `public_site_url`:

```text
https://skin.example.com/api/yggdrasil/textures/{hash}
```

`yggdrasil_public_base_url` is the advanced override, also a JSON string array, for example:

```json
["https://skin.example.com/api/yggdrasil"]
```

When set, the server prefers the first valid http/https URL for texture URLs. The base URL may carry a path; the final result joins to:

```text
https://skin.example.com/api/yggdrasil/textures/{hash}
```

If neither `yggdrasil_public_base_url` nor `public_site_url` has a usable value, Yggdrasil profile textures responses answer with a configuration error; protocol responses never emit relative texture URLs.

`yggdrasil_texture_public_base_url` is the object store/CDN direct-link override, for deployments where an S3 bucket or CDN serves public reads while the server writes privately. It is a plain string, not an array:

```text
https://cdn.example.com/env/production/textures
```

When set, uploaded textures use `{yggdrasil_texture_public_base_url}/{storage_key}`, e.g. `https://cdn.example.com/env/production/textures/ab/abcdef...png`. Default skins are not in object storage and still come back through Yggdrasil API URLs.

If this URL points at an S3 bucket or CDN, texture previews in the frontend load images from that domain directly. The bucket/CDN must allow anonymous `GET`/`HEAD` CORS reads from the serving site origins in `public_site_url`. Browser upload CORS is not needed here — uploads always stream to object storage from the server.

> **The direct-link tradeoff.** With a direct link configured, uploaded textures are served straight from the bucket/CDN, bypassing the server: withdrawal, visibility and moderation decisions only apply to the server-routed URL (`/api/yggdrasil/textures/{hash}`) and no longer to the bucket's content — content-addressed objects are immutable, so a "withdrawn" texture stays reachable as long as its object exists. Startup logs a `tracing` warning stating this while the setting is configured. Deployments that need origin-level revocation must not configure it.

For the validation mechanics of texture URLs and skinDomains, see [Texture Processing](/en/reference/textures/).

## skinDomains

`yggdrasil_skin_domains` is also a JSON string array — the extra texture-domain allowlist. authlib-injector validates that the texture URL's host is in the metadata `skinDomains`.

Rules can be:

- An exact domain, e.g. `skin.example.com`.
- A dot-prefixed domain, e.g. `.example.com`.

The metadata response automatically includes the official Mojang domains `.minecraft.net` and `.mojang.com`, plus the hosts of currently valid texture URLs. You only need `yggdrasil_skin_domains` to allow extra CDN or external texture domains.

## Signing keys

authlib-injector requires the server to sign some profile properties:

- `hasJoined` responses.
- `profile/{uuid}?unsigned=false` responses.

AsterYggdrasil signs with an RSA private key and publishes the public key in metadata.

The private key cannot be changed through the ordinary config set API. Rotation uses the config action:

```text
POST /api/v1/admin/config/yggdrasil/action
```

Action type:

```text
rotate_yggdrasil_signature_key
```

After rotation:

- Newly generated textures properties are signed with the new private key.
- Metadata returns the new public key stored alongside the private key.
- Old tokens do not need re-issuing; signatures are computed each time a profile property is generated, not stored inside tokens.
- If a launcher or server cached the old metadata, verification may fail briefly; it should re-fetch the metadata.
