# Caching and Invalidation

Process-local caches exist for hot reads. This page is the change-path
checklist: when you add or modify a write path, walk the invalidation
table below so a stale entry cannot outlive the resource it describes.

## Cache inventory

| Cache | Key | TTL | Invalidation mechanism |
| --- | --- | --- | --- |
| Texture blob byte LRU (`cache::bytes`) | texture SHA-256 | 1h, 64 MiB budget | `invalidate_texture_asset_caches` (deletion/unbind/unreferenced cleanup) |
| Texture preview LRU (`preview::cache`) | storage key (hash + render fingerprint) | 1h, 64 MiB budget | None needed: identity resolution queries the DB before the cache, so a preview 404s only when the hash resolves to no texture row *and* matches no built-in default skin |
| Blob lookup (`state.cache()`) | `minecraft-texture:blob:{hash}` | 600s | `invalidate_texture_asset_caches` |
| Profile properties (textures property) | `yggdrasil:profile-properties:{profile_id}` + `profile.updated_at` stamp | 300s | `invalidate_profile_properties_cache` **plus** `touch_by_id` version stamp (double safeguard) |
| Profile name summary | `yggdrasil:profile-name-summary:{name}` | 300s | Rename flow clears old and new names |
| Yggdrasil token | `yggdrasil:token:{access_token_hash}` | 60s | Rotation, sign-out, rename, admin user delete |
| Session forward servers | `yggdrasil:session-forward:enabled:v1` (fixed key) | 60s | Admin config change calls `session_flow::invalidate_session_forward_server_cache` |
| Join session | `yggdrasil:join:{...}` | 30s | Self-expiring |
| Captcha challenge | `auth:captcha:{id}` | policy TTL | Self-expiring |

Avatar images are not cached server-side: their URLs embed an avatar
version that is bumped on update (URL cache busting).

## Change-path checklist

- **Deleting a texture row** — the deletion must go through
  `services::texture::asset::deletion`. The CI guardrail
  `Guard texture deletion gateway` is a best-effort net: it matches the
  delete functions by bare name (covering grouped imports, where the
  module path would be invisible) and only `deletion.rs` and the repo
  module itself may contain those calls. Aliased imports can evade a
  line-based grep, so code review remains the final line of defense;
  repo-level `minecraft_texture_repo::delete_*` functions are
  `pub(crate)` to narrow the surface. Deletion funnels through
  `invalidate_texture_asset_caches`, which drops both the blob lookup
  entry and the byte LRU entry for the hash.
- **Changing a profile texture binding** (equip, unbind, rebind,
  upload-to-profile) — call `invalidate_profile_texture_caches`; it
  clears the properties cache and touches `profile.updated_at` so the
  version-stamped key changes.
- **Renaming a profile** — clear the name summary for **both** the old
  and the new name after the transaction commits.
- **Rotating or revoking a Yggdrasil token** — call the matching
  `invalidate_token*` variant with the access-token hash.
- **Changing session forward server configuration** — call
  `session_flow::invalidate_session_forward_server_cache` (the cache
  uses a fixed key, so the invalidation is unconditional).
- **Publishing/unpublishing library textures** — no cache action
  needed today: library listings read through the DB with cursor
  pagination.

## Structural patterns

- **Invalidate + version stamp** (profile properties): an explicit
  invalidation call plus a `touch` of `profile.updated_at` so the cache
  key version changes even if the explicit call is missed.
- **Versioned URL** (avatars): the URL embeds a version, so updates
  naturally miss the old entry.
- **Content-addressed LRU** (texture bytes): entries are immutable
  while the row exists, so invalidation is only required when the
  *resource* disappears (deletion) — keep those paths funneled through
  the deletion gateway.
