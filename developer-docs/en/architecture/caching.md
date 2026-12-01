# Caching and Invalidation

Process-local caches exist for hot reads. This page is the change-path
checklist: when you add or modify a write path, walk the invalidation
table below so a stale entry cannot outlive the resource it describes.

## Cache inventory

| Cache | Key | TTL | Invalidation mechanism |
| --- | --- | --- | --- |
| Texture blob byte LRU (`cache::bytes`) | texture SHA-256 | 1h, 64 MiB budget | `invalidate_texture_hash_caches` (deletion/unbind/unreferenced cleanup). Process-local and consulted only after the blob lookup resolved the hash; because lookup fills re-check the database (next row), another node can serve a deleted texture's bytes only while a fill racing the deletion is in flight, not for the lookup TTL |
| Texture preview LRU (`preview::cache`) | storage key (hash + render fingerprint) | 1h, 64 MiB budget | None needed: identity resolution queries the DB before the cache, so a preview 404s only when the hash resolves to no texture row *and* matches no built-in default skin |
| Blob lookup (`state.cache()`) | `minecraft-texture:blob:{hash}` | 600s | `invalidate_texture_hash_caches`. A fill re-reads the database after writing and evicts itself when the row is gone or the generation changed, so it cannot outlive a concurrent deletion's invalidation; a missing object additionally evicts the entry and re-resolves the hash once |
| Profile properties (textures property) | `yggdrasil:profile-properties:{profile_id}` + `profile.updated_at` stamp | 300s | `invalidate_profile_properties_cache` **plus** `touch_by_id` version stamp (double safeguard) |
| Profile name summary | `yggdrasil:profile-name-summary:{name}` | 300s | Rename clears old and new names; profile deletion clears the name |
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
  module path would be invisible), direct SeaORM deletes of the asset
  entity, and raw `DELETE FROM minecraft_textures` SQL; only
  `deletion.rs` and the repo module itself may contain them (plus a
  lifecycle test fixture that reproduces a half-finished deletion). Aliased imports can evade a
  line-based grep, so code review remains the final line of defense;
  repo-level `minecraft_texture_repo::delete_*` functions are
  `pub(crate)` to narrow the surface. The gateway records the hash and
  profile invalidations in `CommitEffects`; they run after the commit,
  including an unknown commit outcome.
- **Changing a profile texture binding** (equip, unbind, rebind,
  upload-to-profile) — call `invalidate_profile_texture_caches`; it
  clears the properties cache and touches `profile.updated_at` so the
  version-stamped key changes.
- **Renaming a profile** — record the name summary of **both** the old
  and the new name as commit effects.
- **Any write with cache side effects** — record them in `CommitEffects`
  inside Forge's `aster_forge_db::transaction::with_effects` instead of
  invalidating after `?`: an error with an unknown commit outcome must not
  skip them.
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
