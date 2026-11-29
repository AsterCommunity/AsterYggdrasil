# Texture Lifecycle State Machine

A `minecraft_texture` row's lifecycle is expressed as a **combination of
three fields** — `is_wardrobe_item`, `library_status`, and the existence of
`minecraft_profile_texture` bindings — not a single state column. This page
is the authoritative description of how each transition affects the fields,
what guards read them, and what the deletion/cleanup rules are.

If you add a new transition, update this page in the same change.

## Fields

| Field | Meaning | Who writes it |
| --- | --- | --- |
| `is_wardrobe_item: bool` | The asset is in the owner's wardrobe (browsable, re-equippable, exempt from unreferenced cleanup) | Upload input, `mark_as_wardrobe_item` (moderation rebind), `create_wardrobe_copy` (library copy) |
| `library_status: Private → PendingReview → Published / Rejected` (→ `Private` on unpublish/report takedown) | Moderation state of the public texture library | Library submit/approve/reject/unpublish and admin report handling |
| profile bindings (`minecraft_profile_texture` rows) | Which profile wears which slot | Equip/unbind/delete flows |

## `is_wardrobe_item` rules

- **Entry paths**: set `true` on upload (owner's choice), on moderation
  rebind (`mark_as_wardrobe_item`), and on library copy
  (`create_wardrobe_copy`).
- **There is no path that sets it `false`.** The only way out of the
  wardrobe is deleting the asset itself.
- It is a **permission and cleanup guard**, not cosmetic:
  - Wardrobe operations (browse/delete) require the owner and
    `is_wardrobe_item = true`.
  - `cleanup_texture_asset_if_unreferenced` skips wardrobe items — a
    collected asset is never recycled by unreferenced-cleanup; it is only
    removed by explicit wardrobe deletion.

## `library_status` transitions

```
Private ──submit (visibility=public)──▶ PendingReview ──approve──▶ Published
   ▲                                        │                        │
   │                                        └─reject──▶ Rejected    └─unpublish /
   └──────────── report takedown ◀───────────────────────────────────  report takedown ──▶ Private
   ▲
   └── Rejected can be resubmitted (submit requires status ≠ PendingReview)
```

- Submitting requires `visibility = public`; with review disabled in
  runtime config, submit lands directly on `Published`.
- Approve/reject/unpublish record `library_reviewed_at`,
  `library_reviewer_user_id`, and an optional review note.
- Report takedown reverts a published texture to `Private`.

## Combined-state decision rules

| Question | Rule |
| --- | --- |
| Can the wardrobe delete it? | Owner + `is_wardrobe_item` |
| Can unreferenced-cleanup remove the row? | Only when NOT a wardrobe item AND zero profile bindings |
| Can the storage blob be deleted? | Only when `count_by_storage_key(storage_key) == 0` (library copies of the same content keep the blob alive) |
| Does deletion require cache invalidation? | Always — routes through the deletion gateway (`services::texture::deletion`), which drops the blob lookup and byte LRU entries |

## Relation to deletion and caching

Every removal route (profile unbind, wardrobe delete, library admin delete,
moderation reject, unreferenced cleanup, admin hash cleanup) funnels through
`services::texture::deletion`, which owns storage cleanup (by storage-key
reference count) and cache invalidation (blob lookup + byte LRU). The
preview endpoint is safe by construction: its DB-side identity resolution
runs before the preview LRU lookup, so a deleted texture 404s regardless of
cached entries. See [caching.md](caching.md) for the full invalidation
checklist.

## Explicit state machine (future)

Today the boolean is sufficient. If the wardrobe grows ordering, grouping,
or sharing, promote `is_wardrobe_item` into an explicit lifecycle enum or a
dedicated collection table — that change requires a migration, state
transition tests, and re-pointing the cleanup/guard logic at the new column
(tracked by the lifecycle issue; do not introduce ad-hoc boolean fields in
the meantime).
