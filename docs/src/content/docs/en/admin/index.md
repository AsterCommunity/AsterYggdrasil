---
title: "Admin Console"
description: "The AsterYggdrasil administrator task map: where users, profiles, textures, the public library, bans, configuration, audit and background tasks are covered."
---

:::tip[What this page covers]
You run an AsterYggdrasil site and want to know where a given admin task lives. This page is the task map: each object gets its entry point, boundary notes and common APIs, not the full walkthrough. Configuration field details live in the [configuration reference](/en/reference/config/).
:::

## What admins maintain

These are the objects you maintain day to day. Find the object in the table, then follow its authoritative page; entries marked "on this page" are right below, everything else has its own page:

| Object | What you care about | Authoritative page |
| --- | --- | --- |
| Users | Who can sign in, who is an admin, whether sessions need revoking | [Users and profiles](#users-and-profiles) on this page |
| Minecraft profiles | Player names, UUIDs, owning users, renames and deletion | [Users and profiles](#users-and-profiles) on this page |
| Textures | skin/cape uploads, bindings, public reads, orphan cleanup | [Textures](#textures) on this page |
| Public texture library | Review rounds, report queue, tags, unpublishing | [Texture Library Administration](/en/admin/texture-library/) |
| External login | OIDC/OAuth2 providers, callback URLs, account creation modes | [External Auth Providers](/en/admin/external-auth/) |
| Capability bans | Scoping which abilities a user may use | [Capability Bans](/en/admin/user-bans/) |
| Yggdrasil configuration | Public URLs, profile-name login, upload switches, token policy | [Configuration reference](/en/reference/config/) |
| Signing keys | Metadata public key, textures property signatures, key rotation | [Configuration reference](/en/reference/config/) |
| Audit and tasks | Admin actions, login protocol behavior, cleanup tasks and retries | [Audit and Tasks](/en/admin/audit-tasks/) |
| Object storage | Where textures and avatars actually live, CORS, consistency | [Object Storage](/en/admin/object-storage/) |

If the site does not have its first admin account yet, start with the setup in the next section.

## The first admin account

On first run, you create the first account through the setup flow:

```text
POST /api/v1/auth/setup
```

The first account becomes an administrator. The full first-run walkthrough is in the [Quick Start](/en/start/quick-start/).

## Admins and operators

`admin` holds every management permission. `operator` is a scoped delegation role and can only reach the scopes it was granted. Current scopes:

- `overview`
- `users`
- `profiles`
- `texture_library`
- `audit`
- `tasks`

Runtime configuration, external auth providers and the Yggdrasil session forwarding servers are admin-only; there is no operator scope for them.

Creating or updating a user sets the role and operator scopes. An operator without a scope cannot reach the related admin APIs and does not see the corresponding entries in the frontend.

## Users and profiles

Users are the site's login identities; Minecraft profiles are the in-game identities. One user can own several profiles.

Common admin APIs:

```text
GET    /api/v1/admin/users
GET    /api/v1/admin/users/{id}
PATCH  /api/v1/admin/users/{id}
POST   /api/v1/admin/users/{id}/sessions/revoke
GET    /api/v1/admin/users/{user_id}/minecraft-profiles
GET    /api/v1/admin/minecraft-profiles
GET    /api/v1/admin/minecraft-profiles/{uuid}
PUT    /api/v1/admin/minecraft-profiles/{uuid}/name
DELETE /api/v1/admin/minecraft-profiles/{uuid}
```

Profile renames must go through the API. Editing the database directly desynchronizes tokens, launcher caches, allowlists, texture properties and the audit trail.

## Textures

Textures have two layers:

- wardrobe: the user's own texture library.
- profile texture: the skin/cape slots bound to a Minecraft profile.

Admins can view the textures bound to a profile and remove bindings or delete texture references by hash:

```text
GET    /api/v1/admin/minecraft-profiles/{uuid}/textures
DELETE /api/v1/admin/minecraft-profiles/{uuid}/textures/{skin|cape}
DELETE /api/v1/admin/minecraft-textures/{hash}
```

Deletions run through the service layer's reference counting. Never delete storage files directly, or the consistency check will report missing objects.

For review, reports and tags in the public library, see [Texture Library Administration](/en/admin/texture-library/).

## Configuration

Runtime settings are changed through the Admin Config API:

```text
GET    /api/v1/admin/config
GET    /api/v1/admin/config/schema
PUT    /api/v1/admin/config/{key}
DELETE /api/v1/admin/config/{key}
POST   /api/v1/admin/config/{key}/action
```

Before launch, confirm at least:

- `public_site_url`
- `yggdrasil_public_base_url`
- `yggdrasil_skin_domains`
- `texture_library_enabled`
- `texture_library_review_required`
- `auth_captcha_enabled`
- `yggdrasil_allow_skin_upload`
- `yggdrasil_allow_cape_upload`
- `yggdrasil_token_ttl_days`
- `yggdrasil_max_active_tokens`

The signing private key should never be edited by hand. Rotation uses the action:

```text
rotate_yggdrasil_signature_key
```

Field definitions, defaults and value ranges live in the [configuration reference](/en/reference/config/).

## Audit and background tasks

Admin actions, Yggdrasil login behavior, texture uploads/deletions and profile creation/deletion/renames all land in the audit log; periodic maintenance is recorded as runtime tasks. Entry points and operational guidance are in [Audit and Tasks](/en/admin/audit-tasks/).
