# Caching and Invalidation

Process-local caches exist for hot reads. This page is the change-path
checklist: when you add or modify a write path, walk the invalidation
table below so a stale entry cannot outlive the resource it describes.

## Cache inventory

| Cache | Key | TTL | Invalidation mechanism |
| --- | --- | --- | --- |
| Texture blob byte LRU (`cache::bytes`) | texture SHA-256 | 1h, 64 MiB budget | `invalidate_texture_hash_caches` (deletion/unbind/unreferenced cleanup). Process-local and consulted only after the blob lookup resolved the hash; because every lookup hit is validated against the database (next row), a request whose lookup starts after the deletion committed never serves the deleted texture's bytes, on any node |
| Texture preview LRU (`preview::cache`) | storage key (hash + render fingerprint) | 1h, 64 MiB budget | None needed: identity resolution queries the DB before the cache, so a preview 404s only when the hash resolves to no texture row *and* matches no built-in default skin |
| Blob lookup (`state.cache()`) | `minecraft-texture:blob:{hash}` | 600s | `invalidate_texture_hash_caches`, plus **self-validation on hit**: a hit is confirmed with one indexed query that the hash still resolves to the cached storage key; on mismatch the entry is dropped and refilled from the database. A lost or racing invalidation costs one extra read; a lookup that starts after the deletion committed never gets a stale answer (a request already validated before the commit may finish with the key it saw) A missing object additionally evicts the entry and re-resolves the hash once |
| Profile properties (textures property) | Forge group cache: group `com.astercosm.yggdrasil.profile-properties`, child per profile id; each leaf key embeds the `profile.updated_at` stamp, the signing choice, and the policy fingerprint (including the global upload switches) | 300s | `invalidate_profile_properties` (whole group) **plus** the `touch_by_id` version stamp (double safeguard) |
| Profile name summary | `yggdrasil:profile-name-summary:{name_key}` (32 hex digits from `FoldedName`) | 300s | Rename clears both names. Deletion clears the current name. |
| Session forward servers | `yggdrasil:session-forward:enabled:v1` (fixed key) | 60s | Admin config change calls `session_flow::invalidate_session_forward_server_cache` (which clears through `cache::invalidate_session_forward_servers`) |
| Join session | `yggdrasil:join:{server_id}` | 30s | Self-expiring; each record carries the launcher session's `sid`, and `hasJoined` re-checks that the session is still live |
| Captcha challenge | `auth:captcha:{id}` | policy TTL | Self-expiring; the wrong-answer budget is an atomic GCRA bucket (`com.astercosm.yggdrasil.captcha-attempts`) |

Avatar images are not cached server-side: their URLs embed an avatar
version that is bumped on update (URL cache busting). A Yggdrasil access
token has no process-local cache of its own: it is a bearer session
credential of Forge's account kernel, and `token.live` validates against
the store on every use.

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
- **Self-validating hint** (blob lookup, AsterDrive's share-token cache
  pattern): the cache is a hint and the database is the truth. Hits are
  re-checked against the row they describe, so explicit invalidation keeps
  the hit rate up but correctness for lookups that start after a commit
  never depends on it — including on other nodes sharing a Redis cache.
- **Content-addressed LRU** (texture bytes): entries are immutable
  while the row exists, so invalidation is only required when the
  *resource* disappears (deletion) — keep those paths funneled through
  the deletion gateway.

## Centralized invalidation (decision)

Write paths record cache effects in `CommitEffects`
(`services/commit_effects.rs`); `TransactionEffects::finish` is the single
place that maps recorded effects to cache keys, and it runs for confirmed
and unknown commit outcomes. AsterDrive's `StorageChangeEvent` bus
(local broadcast + Redis transport + `invalidate_storage_change_caches`)
is deliberately **not** adopted (#89):

- the invalidation topology is already centralized in `CommitEffects`,
  bound to the transaction outcome rather than fire-and-forget;
- every invalidated entry lives in the shared cache backend, so a single
  eviction is cluster-wide; both process-local texture caches are keyed
  by immutable content (the byte LRU is read only after the
  self-validating lookup; the preview LRU is keyed by hash plus render
  fingerprint and identity is resolved before it is consulted), so no
  cross-instance fan-out is needed for correctness;
- there are no realtime subscribers (no SSE/WebSocket clients), so there
  is no consumer for `SyncRequired`-style events.

Revisit when a cache that is process-local *and* mutable appears, or when
clients subscribe to change streams.
