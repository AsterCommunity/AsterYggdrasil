# Texture Lifecycle State Machine

A texture's lifecycle is expressed through **explicit rows in two
tables** — `wardrobe_items` (wardrobe membership) and
`texture_library_entries` (library participation) — plus the
`minecraft_profile_texture` binding rows (equipment). There are no
lifecycle flag columns on `minecraft_textures` itself: membership is a
row, moderation state is a row, equipment is a row.

If you add a new transition, update this page in the same change.

## The three dimensions

| Dimension | Storage | Meaning |
| --- | --- | --- |
| Wardrobe membership | `wardrobe_items` row (`texture_id` unique) | The asset is in the owner's wardrobe (browsable, re-equippable, exempt from unreferenced cleanup) |
| Library participation | `texture_library_entries` row (`texture_id` unique) | The asset has joined the public library; `status` records where it stands |
| Equipment | `minecraft_profile_texture` rows | Which profile wears which slot (many profiles may share one asset) |

The asset row (`minecraft_textures`) itself carries only identity and
content data: owner, hash, storage key, dimensions, visibility. Wardrobe
display names live on the `wardrobe_items` entry.

## Wardrobe membership rules

- **Entry paths**: upload (uploads enter the wardrobe immediately),
  moderation conversion (the registration sweep that turns profile-bound
  non-wardrobe textures into wardrobe entries), library copy (picking a
  published texture into your own wardrobe), and the reuse backfill in
  `store_or_reuse_wardrobe_texture`.
- **There is no "leave the wardrobe but keep the asset" operation today.**
  The only way out is deleting the asset itself (which removes the entry
  with it).
- The entry row is a **permission and cleanup guard**, not cosmetic:
  - Wardrobe operations (browse/delete) require the owner and an entry
    row for the texture.
  - `cleanup_texture_asset_if_unreferenced` skips textures with an entry
    row — a collected asset is never recycled by unreferenced-cleanup;
    it is only removed by explicit wardrobe deletion.
- Display names live on the entry row (`wardrobe_items.display_name`),
  normalized at creation and update time.

## Library participation transitions

```
(no entry, visibility=public)
   │ submit ──▶ PendingReview ──approve──▶ Published
   │                │                        │
   │                └─reject──▶ Rejected    ├─unpublish──▶ Withdrawn
   │                                        ├─report takedown──▶ Withdrawn
   │ withdraw (user) or submit-withdraw ──▶ (entry deleted)
   ▼
(no entry) ◀── Rejected can be resubmitted: upsert restarts the moderation cycle
```

- Submitting requires `visibility = public`; with review disabled in
  runtime config, submit lands directly on `Published`. Resubmission
  (including while `PendingReview`) upserts the entry and restarts the
  moderation cycle — there is no status guard on submit.
- Approve/reject/unpublish record `reviewed_at`,
  `reviewer_user_id`, and an optional review note.
- Unpublish and report takedown move the entry to `Withdrawn` (history
  is preserved); on the wire this maps to the `Private` status.
- User withdrawal deletes the entry entirely (back to never-submitted).

## Combined-state decision rules

| Question | Rule |
| --- | --- |
| Can the wardrobe delete it? | Owner + a `wardrobe_items` row for the texture |
| Can unreferenced-cleanup remove the row? | Only when the texture has NO wardrobe entry AND zero profile bindings |
| Can the storage blob be deleted? | Only when `count_by_storage_key(storage_key) == 0` (library copies of the same content keep the blob alive) |
| Does deletion require cache invalidation? | Always — routes through the deletion gateway (`services::texture::deletion`), which drops the blob lookup and byte LRU entries |

## Relation to deletion and caching

Every removal route (profile unbind, wardrobe delete, library admin delete,
unreferenced cleanup, admin hash cleanup) funnels through
`services::texture::deletion`, which owns storage cleanup (by storage-key
reference count) and cache invalidation (blob lookup + byte LRU). The
deletion gateways also drop the explicit rows (wardrobe entry, library
entry) so the restrictive FKs on `texture_id` cannot fail the asset row
deletion. Moderation reject is **not** a deletion route: it only flips the
library entry status to `Rejected` and leaves the asset untouched. The
preview endpoint returns 404 only when the hash no longer resolves to any
texture row *and* does not match a built-in default skin — rows sharing the
same hash (library copies) keep previews alive, as does the default-skin
fallback. See [caching.md](caching.md) for the full invalidation checklist.

## Why rows instead of columns

The previous model carried `is_wardrobe_item` (a boolean that had no path
to `false`) and five `library_*` columns on the asset row, making "what is
this texture" a combination of flags. Rows make membership and moderation
history first-class data: uniqueness is a DB constraint, moderation history
survives an admin takedown or report disposition (the `Withdrawn` entry is
kept; a user withdrawal deletes the entry entirely), and future wardrobe
features (ordering, grouping, sharing) are new columns on `wardrobe_items`
— not new flag combinations.
