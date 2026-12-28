---
title: "User Capability Bans"
description: "AsterYggdrasil capability ban guide: admin entry point, when to use them, the scope table, creating a ban, updating and revoking, troubleshooting order, API reference and error codes."
---

:::tip[What this page covers]
This page is for site administrators. Capability bans restrict what a user can do in specific product areas. They do not disable the whole account and they do not target a single Minecraft profile; see [When To Use Them](#when-to-use-them) for where that line sits.
:::

A capability ban is enforced by **user + scope**. One ban record can contain multiple scopes, such as texture upload and profile management together. Public texture library browsing is not blocked by capability bans; even restricted users can still browse published textures.

## When To Use Them

Common cases:

- A user repeatedly uploads invalid or abusive textures: restrict texture upload only.
- A user abuses profile names or profile churn: restrict profile management only.
- A user should temporarily stay out of servers while keeping site access: restrict Yggdrasil join only.
- A user should not submit, withdraw, or report public textures: restrict public texture library interaction.

To block the entire site account, use user status or session revocation. Capability bans are for specific business capabilities.

:::tip[A capability ban is not account disabling]
Account disabling blocks sign-in and sessions; a capability ban blocks one specific ability while the account, its sessions and site access all stay untouched. Do not use capability bans as a replacement for account disabling — the two mean different things.
:::

## Scopes

| Scope | Blocks | Does not block |
| --- | --- | --- |
| `yggdrasil_access` (`…capability.yggdrasil.access`) | Yggdrasil/authlib-injector login and token use such as refresh/validate | Site web login |
| `yggdrasil_join` (`…capability.yggdrasil.join`) | `join`, `hasJoined` matches, Minecraft services multiplayer state | Site web login and texture browsing |
| `minecraft_profile_manage` (`…capability.profile.manage`) | Creating, deleting, renaming Minecraft profiles, and operations that rewrite profile texture bindings | Viewing existing own profiles |
| `texture_upload` (`…capability.texture.upload`) | Wardrobe upload, direct Yggdrasil texture upload, wardrobe texture metadata updates, profile texture bind/delete | Public texture library browsing |
| `texture_library_interact` (`…capability.texture_library.interact`) | Submitting or withdrawing public texture library reviews, reporting, and user-side public library interaction actions | Public texture library browsing |

`texture_upload` is checked before receiving the uploaded file. A restricted user cannot write an image to disk or create a texture record before the request fails.

The table above uses short names. API request bodies and query parameters take the full capability ID (`com.astercosm.yggdrasil.capability.<area>.<name>`), for example `com.astercosm.yggdrasil.capability.texture.upload`.

## Admin Entry Point

```text
Admin Console -> Users -> User detail -> Capability bans
```

From this section you can:

- Create and edit bans
- Revoke currently effective bans
- Read the ban history (create, update and revoke records)

To create a ban:

1. Open the user's detail page and go to the capability ban section
2. Create a ban and select one or more scopes
3. Fill the internal reason
4. Optionally set a user-visible reason, start time, expiration time, and internal note
5. Save

An empty start time means the ban starts immediately. An empty expiration time means no scheduled expiration. Expiration must be later than the start time.

The same user cannot have two currently effective bans covering the same scope. If an effective ban already contains `texture_upload`, another effective ban containing `texture_upload` will be rejected. Update or revoke the existing record instead.

## Update And Revoke

Only currently effective bans can be updated or revoked. Expired and revoked records remain as history and should not be edited.

Updating can change scopes, reason, user-visible reason, internal note, and time range. Revoking can include a revoke note. Create, update, and revoke actions are audited, and the event list keeps previous and next scopes, status, and expiration values.

## What Users See

The account overview page shows the user's currently effective capability restrictions. Revoked and expired records are not shown in the default user-facing panel.

Users can see:

- Restricted scopes.
- Current status.
- Start and expiration time.
- User-visible reason; if it is empty, the ban reason is shown.

Users cannot see internal admin notes, operator ids, revoke notes, or other internal fields.

## Troubleshooting Ban Issues

Look at, in this order:

- `Admin Console -> Users -> User detail -> Capability bans`
- The ban history records
- `Admin Console -> Audit`

Common troubleshooting order:

1. Whether the ban's current status is effective, revoked, or expired
2. The previous and next scopes, status, and expiration values in the ban history
3. Whether a user-visible reason was filled in — without one, users see the internal ban reason
4. Where the failure is reported: site APIs blocked by a ban answer `403`, while Yggdrasil endpoints answer with the protocol error body only

When a user says "I cannot upload textures" but the ban list is empty, first confirm they are signed into the same account, then check whether the failing action falls under a restricted scope — wardrobe uploads and direct Yggdrasil uploads are both governed by `texture_upload`.

## API Reference

Admin APIs use the project response envelope.

```text
GET    /api/v1/admin/user-bans
GET    /api/v1/admin/user-bans/{ban_id}
POST   /api/v1/admin/users/{user_id}/bans
PATCH  /api/v1/admin/user-bans/{ban_id}
POST   /api/v1/admin/user-bans/{ban_id}/revoke
GET    /api/v1/admin/user-bans/{ban_id}/events
```

Create request example:

```json
{
  "scopes": [
    "com.astercosm.yggdrasil.capability.texture.upload",
    "com.astercosm.yggdrasil.capability.profile.manage"
  ],
  "reason": "repeated invalid uploads",
  "public_reason": "Texture upload is temporarily restricted.",
  "admin_note": "review again after appeal",
  "starts_at": null,
  "expires_at": "2026-07-01T00:00:00Z"
}
```

`scopes` must be a non-empty array of full capability IDs. The API does not accept the old single `scope` request field.

List endpoints can use one `scope` query parameter to find records that contain that scope:

```text
GET /api/v1/admin/user-bans?user_id=123&scope=com.astercosm.yggdrasil.capability.texture.upload&effective_only=true
```

Current user lookup:

```text
GET /api/v1/me/bans?effective_only=true
```

## Error Codes

Project API requests blocked by a capability ban return `403` with:

```json
{
  "code": "user_ban.forbidden",
  "error": {
    "retryable": false
  }
}
```

Common admin error codes:

| Code | Meaning |
| --- | --- |
| `user_ban.already_active` | The target user already has an effective ban covering one of these scopes |
| `user_ban.not_active` | The request tried to update or revoke an expired/revoked ban |
| `user_ban.duration_invalid` | Expiration is not later than start time |
| `user_ban.reason_invalid` | Reason, notes, or scope list is invalid |
| `user_ban.not_found` | The ban record does not exist |

Yggdrasil protocol endpoints still return protocol-compatible error bodies and do not use the project envelope. Launchers usually see Yggdrasil `ForbiddenOperationException` or invalid token/credentials style errors because that is the compatible protocol surface.

## Before Production

- Operators need the `users` scope to manage capability bans.
- Fill a user-visible reason when the user should know what to fix.
- Do not use capability bans as a replacement for account disabling.
- When testing `texture_upload`, confirm the request fails before uploaded files are written.
- Confirm the user account page does not show revoked records by default.
