---
title: "Minecraft Profiles"
description: "The player view of Minecraft profiles: creating, renaming and deleting them, how they divide work with the wardrobe, and the matching admin APIs."
---

:::tip[What this page covers]
The Minecraft profiles under your account: creating, renaming, and deleting them, plus how profiles divide work with the wardrobe. A profile is your identity on the server: the player name, UUID, and texture properties all belong to it, while signing in stays with your site account. The two are not interchangeable.
:::

AsterYggdrasil models profiles separately instead of mixing them into the user table, so one site account can own multiple Minecraft profiles and administrators can inspect the account-to-profile relationship clearly.

## Create and List

To manage the profiles under your own account, use the current-user APIs:

```text
GET    /api/v1/me/minecraft-profiles
POST   /api/v1/me/minecraft-profiles
PUT    /api/v1/me/minecraft-profiles/{uuid}/name
GET    /api/v1/me/minecraft-profiles/{uuid}/textures
PUT    /api/v1/me/minecraft-profiles/{uuid}/textures/{skin|cape}
DELETE /api/v1/me/minecraft-profiles/{uuid}/textures/{skin|cape}
DELETE /api/v1/me/minecraft-profiles/{uuid}
```

For the admin side (server-wide listing, per-user lookup, renaming, texture and profile deletion), use the admin APIs:

```text
GET    /api/v1/admin/minecraft-profiles
GET    /api/v1/admin/minecraft-profiles/{uuid}
PUT    /api/v1/admin/minecraft-profiles/{uuid}/name
GET    /api/v1/admin/users/{user_id}/minecraft-profiles
GET    /api/v1/admin/minecraft-profiles/{uuid}/textures
DELETE /api/v1/admin/minecraft-profiles/{uuid}/textures/{skin|cape}
DELETE /api/v1/admin/minecraft-textures/{hash}
DELETE /api/v1/admin/minecraft-profiles/{uuid}
```

The admin list supports filtering by name, uuid, and user-related conditions.

## Relation to Wardrobe

To upload and reuse textures from the web, put skin/cape files into your wardrobe first:

```text
GET    /api/v1/me/wardrobe/textures
POST   /api/v1/me/wardrobe/textures/{skin|cape}
DELETE /api/v1/me/wardrobe/textures/{texture_id}
```

Then bind one of them to a profile's skin or cape slot.

This does not conflict with direct Yggdrasil upload: direct upload writes the processed texture onto the target profile, which is the route launchers take; the wardrobe is your personal texture library, better suited to reuse and management. For upload requirements, the public library, and the full picture of both routes, see [Textures and Wardrobe](/en/players/textures/).

## Name Rules

Profile names support controlled renames through the API. To change a name, use the user or administrator rename API. The server keeps the original profile UUID, texture bindings, and audit trail; Yggdrasil tokens bound to that profile are marked temporarily invalid, and the launcher refreshes to receive a new token with the new name.

:::caution[Never edit the database directly]
Launcher caches, tokens, audit logs, server allowlists, and texture properties all carry the name. Editing the database directly bypasses the API and leaves all of them stale.
:::

There is no name history table in the current model.

## Deletion Semantics

Deleting a profile is more than removing one row; all of the following happen:

- Deletes the profile row.
- Deletes texture rows linked to the profile.
- Deletes unreferenced texture objects by reference count.
- Revokes Yggdrasil tokens whose selectedProfile points to the profile.
- Writes an audit log entry.

If multiple profiles reference the same texture hash, deleting one profile does not remove an object that is still referenced by another profile.

## Disable and Ban

Want to take a profile out of use temporarily? The current version has no switch for that: there is no `profile.disabled` field. Disabling a profile touches login, join, hasJoined, texture reads, admin display, and audit policy, so it should be defined together with a future unified ban system.

Until that system lands, deletion is the only way to retire a profile: follow the full flow under Deletion Semantics above. Do not add temporary disable fields or bypass it.
