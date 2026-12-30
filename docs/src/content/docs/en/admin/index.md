---
title: "Admin Console"
description: "The AsterYggdrasil admin console menu map: what Overview, Users, Groups, Minecraft identities, Texture Library, Audit, Tasks, External Auth, Yggdrasil Forwarding and System Settings each do, plus the scene page for each."
---

:::tip[What this page covers]
This page is the **menu map** of the admin console: what each menu does, when to use it, and which scene page goes deeper. Jump to the entry for what you are trying to do; no need to read it through. Field definitions, defaults and value ranges live in the [configuration reference](/en/reference/config/).
:::

The first account created automatically becomes an administrator. On first run, opening the app entry goes straight into the initialization page, where you create the first account. The full first-run walkthrough is in the [Quick Start](/en/start/quick-start/). After signing in, admins reach the console through the "Admin Console" area in the workspace sidebar.

## Entry quick reference

| What you want to do | Where to go | Read deeper |
| --- | --- | --- |
| Site-wide status, 7-day trends and service health | `Admin Console -> Overview` | [Overview](#overview) on this page |
| Create users, change roles, revoke sessions, maintain identities | `Admin Console -> Users` | [Users and identities](#users-and-identities) on this page |
| Per-group profile and texture limits | `Admin Console -> Groups` | [Users and identities](#users-and-identities) on this page |
| Search Minecraft identities across accounts, check owners and open details | `Admin Console -> Minecraft identities` | [Users and identities](#users-and-identities) on this page |
| Restrict a user by business capability | `Admin Console -> Users -> User detail -> Capability bans` | [Capability Bans](/en/admin/user-bans/) |
| Review, handle reports, maintain public library tags | `Admin Console -> Texture Library` | [Texture Library Administration](/en/admin/texture-library/) |
| Inspect or delete profile-bound textures, clean up by hash | `Admin Console -> Texture Library` | [Textures](#textures) on this page |
| Add OIDC / OAuth2 / GitHub / Google / Microsoft / QQ sign-in | `Admin Console -> External Auth` | [External Auth Providers](/en/admin/external-auth/) |
| Manage launcher session forwarding servers | `Admin Console -> Yggdrasil Forwarding` | [External auth and session forwarding](#external-auth-and-session-forwarding) on this page |
| Change public URLs, registration, token policy, retention | `Admin Console -> System Settings` | [System settings](#system-settings) on this page |
| See who did what, export audit CSV | `Admin Console -> Audit` | [Audit and Tasks](/en/admin/audit-tasks/) |
| Investigate background task failures, retry or cancel | `Admin Console -> Tasks` | [Audit and Tasks](/en/admin/audit-tasks/) |
| Switch the storage backend, configure read CORS | `[object_storage]` in `config.toml` | [Object Storage](/en/admin/object-storage/) |
| Replace the built-in app or landing page | `[frontend]` in `config.toml` | [Custom Frontend](/en/admin/custom-frontend/) |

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

Our division of labour for the console is deliberate: **common actions are a few clicks in the panel**; bulk changes, database migrations and disaster recovery go through APIs and the operations CLI instead of everyday pages; dangerous things are not hidden behind forms — the signing private key has no manual edit field and rotates only through the `rotate_yggdrasil_signature_key` action. If a common action feels roundabout, [open an issue](https://github.com/AsterCommunity/AsterYggdrasil/issues).

## Overview

To see the site's current state first, open `Admin Console -> Overview`.

You will find:

- Total players, identities, textures and active tokens
- 7-day trends for active users, active players, new textures and Yggdrasil API calls
- Recent authentication, account and admin events
- Service status for the database, Yggdrasil auth, site sessions, object storage and texture storage

To check which build is actually running, start with the server version on the Overview page, then confirm under `Admin Console -> About`.

## Users and identities

Users are the site's login identities; Minecraft identities are the in-game identities. One user can own several identities.

`Admin Console -> Users` handles day-to-day account management. You can:

- Create a user, or invite one by email (invitation links are sent only by mail)
- Search and filter users, adjust roles, status and operator permissions
- Open a user's detail page and revoke their sessions
- Maintain the Minecraft identities and textures owned by that account in the detail page
- Revoke invitations that are still pending

`Admin Console -> Groups` sets per-member profile and texture limits by group. 0 means unlimited; duplicate content does not consume quota twice, and deleting frees it again.

`Admin Console -> Minecraft identities` lists every Minecraft identity across accounts with search, cursor pagination and owner hydration when the viewer has the users scope, and opens the identity detail page; the page needs the `profiles` scope.

Day-to-day account work — creating or inviting users, adjusting roles, status and operator permissions, revoking a user's sessions, revoking pending invitations — happens under `Admin Console -> Users`; the Minecraft identities and textures owned by an account are maintained in the user detail page, with renames and deletions handled on the identity page. The complete admin API endpoint list lives in the developer docs' [Admin API quick reference](https://yggdrasil.docs.astercosm.com/developer/en/api/) (Chinese version: /developer/api/).

Profile renames use the rename action on the identity page or the rename API; never edit the database directly, or tokens, launcher caches, allowlists, texture properties and the audit trail desynchronize.

## Textures

Textures have two layers:

- wardrobe: the user's own texture library.
- profile texture: the skin/cape slots bound to a Minecraft identity.

To view the textures bound to an identity or remove a skin/cape slot binding: `Admin Console -> Users -> User detail`, open the identity from its identity list. Viewing, unpublishing and deleting library-side textures happen under `Admin Console -> Texture Library`. Deleting texture references by hash currently exists only as an admin API with no console page; the endpoint is in the developer docs' [Admin API quick reference](https://yggdrasil.docs.astercosm.com/developer/en/api/).

Deletions run through the service layer's reference counting. Never delete storage files directly, or the consistency check will report missing objects.

Review, reports and tags for the public library are handled under `Admin Console -> Texture Library`; see [Texture Library Administration](/en/admin/texture-library/).

## External auth and session forwarding

`Admin Console -> External Auth` manages OIDC/OAuth2/GitHub/Google/Microsoft/QQ providers: callback URLs, account creation modes and trust boundaries are in [External Auth Providers](/en/admin/external-auth/).

`Admin Console -> Yggdrasil Forwarding` manages the launcher session forwarding servers. Both areas are admin-only; there is no operator scope for them.

## System settings

`Admin Console -> System Settings` is grouped by domain: Yggdrasil, textures, account auth, users, site, network, mail, runtime and audit. Changes are saved in one pass; entries marked "restart required" only take effect after a restart.

Day-to-day runtime settings changes happen under `Admin Console -> System Settings`; scripted operations can use the Admin Config API, whose complete endpoint list lives in the developer docs' [Admin API quick reference](https://yggdrasil.docs.astercosm.com/developer/en/api/).

The signing private key should never be edited by hand. Rotation uses the action:

```text
rotate_yggdrasil_signature_key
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

Field definitions, defaults and value ranges live in the [configuration reference](/en/reference/config/).

## Audit and background tasks

`Admin Console -> Audit` shows audit records for admin actions and protocol behavior, with filters and CSV export. `Admin Console -> Tasks` shows how periodic maintenance tasks are doing; failed tasks can be retried or cancelled.

What gets recorded and how to operate the tasks is in [Audit and Tasks](/en/admin/audit-tasks/).

## Admin routine checklist

Check these regularly:

1. `public_site_url` and `yggdrasil_public_base_url` still point at the real addresses; launchers can read `X-Authlib-Injector-API-Location` from the site root
2. `yggdrasil_skin_domains` still covers every skin domain you need
3. `yggdrasil_allow_skin_upload` and `yggdrasil_allow_cape_upload` match your current policy
4. `yggdrasil-texture-cleanup` and `yggdrasil-storage-consistency-check` ran cleanly last time
5. Mail still goes out (invitations, activation and external-login email confirmation all depend on it)
6. Audit and task retention days still fit your needs
7. No background task has been failing or stuck for a long time
8. Operator scopes still match your delegation plan
