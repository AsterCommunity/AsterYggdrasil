# Admin API Quick Reference

This page consolidates the site and admin `/api/v1` endpoints into per-domain tables for operators and integrators who script against or integrate with the management API; day-to-day administration happens in the [admin console](https://yggdrasil.docs.astercosm.com/en/admin/), and the task pages describe the UI actions. The Yggdrasil/authlib-injector protocol endpoints are not listed here; see the [Yggdrasil API implementation guide](./yggdrasil-api.md).

`/api/v1` endpoints use the common response envelope (`{ "code": "success", "msg": "", "data": {} }`) and answer failures with stable error codes. Admin endpoints require the admin role, or the operator role with the matching scope; runtime configuration and external auth are admin-only.

## Accounts and Auth

| Method | Path | Purpose |
| --- | --- | --- |
| `POST` | `/api/v1/auth/setup` | Create the first administrator account (site initialization only) |

## User Management

| Method | Path | Purpose |
| --- | --- | --- |
| `GET` | `/api/v1/admin/users` | List users (search, filters) |
| `GET` | `/api/v1/admin/users/{id}` | User detail |
| `PATCH` | `/api/v1/admin/users/{id}` | Update a user's role, status and operator scopes |
| `POST` | `/api/v1/admin/users/{id}/sessions/revoke` | Revoke all of a user's sessions |

## Minecraft Profiles

| Method | Path | Purpose |
| --- | --- | --- |
| `GET` | `/api/v1/admin/minecraft-profiles` | Server-wide profile list (filter by name, uuid, user, etc.) |
| `GET` | `/api/v1/admin/minecraft-profiles/{uuid}` | Profile detail |
| `PUT` | `/api/v1/admin/minecraft-profiles/{uuid}/name` | Admin controlled profile rename |
| `DELETE` | `/api/v1/admin/minecraft-profiles/{uuid}` | Admin profile deletion |
| `GET` | `/api/v1/admin/users/{user_id}/minecraft-profiles` | List the profiles owned by one user |
| `GET` | `/api/v1/me/minecraft-profiles` | The current user's profile list |
| `POST` | `/api/v1/me/minecraft-profiles` | Create a profile |
| `PUT` | `/api/v1/me/minecraft-profiles/{uuid}/name` | Controlled rename of an own profile |
| `GET` | `/api/v1/me/minecraft-profiles/{uuid}/textures` | Read the textures bound to a profile |
| `DELETE` | `/api/v1/me/minecraft-profiles/{uuid}` | Delete an own profile |

## Textures and Wardrobe

| Method | Path | Purpose |
| --- | --- | --- |
| `GET` | `/api/v1/me/wardrobe/textures` | The current user's wardrobe list |
| `POST` | `/api/v1/me/wardrobe/textures/{skin\|cape}` | Upload a skin/cape to the wardrobe |
| `DELETE` | `/api/v1/me/wardrobe/textures/{texture_id}` | Delete a wardrobe texture |
| `PUT` | `/api/v1/me/minecraft-profiles/{uuid}/textures/{skin\|cape}` | Bind a texture to a profile's skin/cape slot |
| `DELETE` | `/api/v1/me/minecraft-profiles/{uuid}/textures/{skin\|cape}` | Remove a profile's skin/cape binding |
| `GET` | `/api/v1/admin/minecraft-profiles/{uuid}/textures` | View the textures bound to a profile |
| `DELETE` | `/api/v1/admin/minecraft-profiles/{uuid}/textures/{skin\|cape}` | Admin removal of a profile's skin/cape binding |
| `DELETE` | `/api/v1/admin/minecraft-textures/{hash}` | Delete a texture reference by hash (through the service layer's reference counting) |

## Public Texture Library

| Method | Path | Purpose |
| --- | --- | --- |
| `GET` | `/api/v1/pub/texture-library/tags` | Public tag list |
| `GET` | `/api/v1/pub/texture-library/textures` | Published texture list |
| `GET` | `/api/v1/pub/texture-library/textures/{texture_id}` | One published texture |
| `POST` | `/api/v1/me/wardrobe/textures/{texture_id}/library-submission` | Submit a wardrobe texture for library review |
| `DELETE` | `/api/v1/me/wardrobe/textures/{texture_id}/library-submission` | Withdraw a pending submission |
| `POST` | `/api/v1/me/wardrobe/textures/{texture_id}/copy` | Copy a library texture into the own wardrobe |
| `POST` | `/api/v1/me/texture-reports` | Report a published texture |
| `GET` | `/api/v1/admin/texture-library/textures` | Admin texture list (filter by library status, publication, type, tags) |
| `GET` | `/api/v1/admin/texture-library/textures/{texture_id}` | Admin texture detail |
| `POST` | `/api/v1/admin/texture-library/rounds/{round_id}/approve` | Approve a review round |
| `POST` | `/api/v1/admin/texture-library/rounds/{round_id}/reject` | Reject a review round |
| `POST` | `/api/v1/admin/texture-library/rounds/{round_id}/unpublish` | Unpublish a published texture |
| `GET` | `/api/v1/admin/texture-library/reports` | Report list |
| `GET` | `/api/v1/admin/texture-library/reports/{report_id}` | Report detail |
| `POST` | `/api/v1/admin/texture-library/reports/{report_id}/accept` | Uphold a report, unpublishing the texture |
| `POST` | `/api/v1/admin/texture-library/reports/{report_id}/reject` | Dismiss a report |
| `GET` | `/api/v1/admin/texture-library/tags` | Tag list |
| `POST` | `/api/v1/admin/texture-library/tags` | Create a tag |
| `PATCH` | `/api/v1/admin/texture-library/tags/{tag_id}` | Edit a tag (name, color, ordering) |
| `DELETE` | `/api/v1/admin/texture-library/tags/{tag_id}` | Delete a tag |

## Capability Bans

| Method | Path | Purpose |
| --- | --- | --- |
| `GET` | `/api/v1/admin/user-bans` | Ban list (a single `scope` query finds records containing that scope) |
| `GET` | `/api/v1/admin/user-bans/{ban_id}` | Ban detail |
| `POST` | `/api/v1/admin/users/{user_id}/bans` | Create a ban for a user |
| `PATCH` | `/api/v1/admin/user-bans/{ban_id}` | Update a ban (scope list, reasons, time range) |
| `POST` | `/api/v1/admin/user-bans/{ban_id}/revoke` | Revoke a currently effective ban |
| `GET` | `/api/v1/admin/user-bans/{ban_id}/events` | Ban history (create, update and revoke records) |
| `GET` | `/api/v1/me/bans?effective_only=true` | The current user's effective bans |

Request bodies and query parameters take the full capability ID for scopes (`com.astercosm.yggdrasil.capability.<area>.<name>`); scope semantics and the extension rules live in the [User Capability Bans implementation guide](./user-bans.md).

## Audit

| Method | Path | Purpose |
| --- | --- | --- |
| `GET` | `/api/v1/admin/audit-logs` | Query audit records (filters, pagination) |
| `GET` | `/api/v1/admin/audit-logs/export` | Stream every matching record as CSV with the listing's filters (no pages) |

## Background Tasks

| Method | Path | Purpose |
| --- | --- | --- |
| `GET` | `/api/v1/admin/tasks` | Background task list (filter by status) |
| `POST` | `/api/v1/admin/tasks/cleanup` | Clean up finished task history records |
| `POST` | `/api/v1/admin/tasks/{id}/retry` | Retry a failed task |
| `POST` | `/api/v1/admin/tasks/{id}/cancel` | Cancel a task |

## Runtime Configuration

| Method | Path | Purpose |
| --- | --- | --- |
| `GET` | `/api/v1/admin/config` | Read all runtime settings |
| `GET` | `/api/v1/admin/config/schema` | Read the config schema (key definitions, defaults, visibility) |
| `PUT` | `/api/v1/admin/config/{key}` | Write a single config key |
| `DELETE` | `/api/v1/admin/config/{key}` | Delete a config entry, restoring its default |
| `POST` | `/api/v1/admin/config/{key}/action` | Run a config action (such as `rotate_yggdrasil_signature_key`) |

## External Auth

| Method | Path | Purpose |
| --- | --- | --- |
| `GET` | `/api/v1/auth/external-auth/callback` | The callback shared by every provider; register it as the client's redirect URI at the identity provider |
