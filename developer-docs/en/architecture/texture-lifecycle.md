# Texture Lifecycle State Machine

A texture's lifecycle is expressed through **explicit rows in three
tables** — `wardrobe_items` (wardrobe membership),
`texture_library_rounds` (library review rounds) and the
`minecraft_profile_texture` binding rows (equipment). There are no
lifecycle flag columns on `minecraft_textures` itself: membership is a
row, moderation state is a row, equipment is a row.

If you add a new transition, update this page in the same change.

## The three dimensions

| Dimension | Storage | Meaning |
| --- | --- | --- |
| Wardrobe membership | `wardrobe_items` row (`texture_id` unique; `(user_id, fingerprint)` unique) | The asset is in the owner's wardrobe (browsable, re-equippable, exempt from unreferenced cleanup) |
| Library review rounds | `texture_library_rounds` rows (`texture_id` NOT unique — one row per round) | The asset's review history in the public library; at most one **active** round (`pending_review` or `published`) exists per texture, enforced by the submit path under the texture row lock |
| Equipment | `minecraft_profile_texture` rows | Which profile wears which slot (many profiles may share one asset) |

The asset row (`minecraft_textures`) itself carries only identity and
content data: owner, blob_id, dimensions and model — it carries no publicity flag at all; publicness is expressed by the library round (#264 removed the `visibility` column). Hash, storage key, MIME, size and reference accounting belong to minecraft_texture_blobs. Wardrobe
display names live on the `wardrobe_items` entry.

## Wardrobe membership rules

- **Entry paths**: upload (uploads enter the wardrobe immediately,
  display name normalized inside the store transaction),
  moderation conversion (the registration sweep that turns profile-bound
  non-wardrobe textures into wardrobe entries), library copy (picking a
  published texture into your own wardrobe — the source row's published
  round is re-checked under the row lock), and the reuse backfill in
  `store_or_reuse_wardrobe_texture`.
- **One entry per owner and fingerprint** (`{texture_type}:{texture_model}:{hash}`),
  enforced by `idx_wardrobe_items_user_fingerprint` (migration
  `m20261130_000001`). The repository writes `fingerprint` on every insert
  and model change. Uploads and library copies still look the fingerprint
  up under the owner lock and retry on a classified `UniqueConstraint`;
  the registration sweep converts or rebinds through
  `wardrobe_item_repo::collect_or_find_duplicate` (insert ignoring unique
  conflicts, then read the winner) under the owner and asset locks, so
  scan order and concurrent writers cannot mint a second entry. A model
  change onto a fingerprint the owner already collects fails with
  `wardrobe.texture_duplicate`. Duplicates that predate the constraint
  were grandfathered, not merged: the entry with the lowest texture id
  keeps the fingerprint, the others store NULL (distinct in every
  backend's unique index) and keep working unchanged.
- **Conversion does not invent names.** Display names exist only on
  entries; every upload creates its entry in the same transaction, and
  `m20261129_000001` copied labels only for wardrobe rows, so a bound
  asset outside the wardrobe has no name to inherit and its converted
  entry starts unnamed. An existing entry — the rebind target or one a
  concurrent writer created — is never overwritten, so its name survives.
- **There is no "leave the wardrobe but keep the asset" operation today.**
  The only way out is deleting the asset itself (which removes the entry
  with it).
- The entry row is a **permission and cleanup guard**, not cosmetic:
  - Wardrobe operations (browse/delete) require the owner and an entry
    row for the texture. The admin library delete endpoint additionally
    requires wardrobe membership (checked on the locked row), so a
    profile-only texture surfaces as `NotFound` instead of being
    cascade-deleted with its bindings.
  - the `Unreferenced` guard of `asset::deletion::delete_asset` skips textures with an entry
    row — a collected asset is never recycled by unreferenced-cleanup;
    it is only removed by explicit wardrobe deletion.
- Display names live on the entry row (`wardrobe_items.display_name`),
  normalized at creation and update time; a rename whose entry vanished
  mid-transaction fails loudly instead of committing a partial update.

## Library review rounds

Every submission opens an immutable **round** row. Decisions address the
round by id, so a decision can only land on the exact submission the
reviewer rendered.

```
                          ┌─approve──▶ Published ──unpublish / report takedown──▶ Withdrawn
 (no active      submit   │                                    (round kept as history)
  round) ────────────────▶ PendingReview
                          │
                          └─reject──▶ Rejected
                        │
                        └─ resubmit ──▶ the pending round is closed as
                                        Withdrawn and a NEW round opens
                                        (round_no + 1); the same applies
                                        when a withdrawn/rejected texture
                                        is submitted again
```

- **Rounds are immutable once superseded.** A round id always identifies
  one exact submission; a decision can never land on a newer round, and
  a resubmission never re-stamps an old row — it closes it
  (`Withdrawn`) and opens the next round under the next per-texture
  `round_no`.
- Submission is itself the intent to publish (the asset row has no
  visibility column): the submit validates the active round on the locked
  asset row inside the submit transaction; with review disabled in
  runtime config, submit lands directly on `Published` (with
  `reviewed_at` stamped in the same write). Submitting an
  already-published texture is refused: withdraw it first. Rebinding a
  library-withdrawn texture is refused with `wardrobe.texture_library_withdrawn`
  until it is resubmitted.
- Approve / reject / unpublish address the round by id and are
  conditional `UPDATE`s matching `id + status + submitted_at` (NULL-aware
  for historical backfilled rounds), executed under the texture row lock
  with the round re-read and status-verified in the same transaction.
  They record `reviewed_at`, `reviewer_user_id`, and an optional review
  note.
- Unpublish and report takedown move the round to `Withdrawn`; on the
  wire this maps to the `Private` status.
- User withdrawal also marks the active round `Withdrawn` (kept as
  history — the same semantics an admin unpublish uses), and is
  idempotent for a texture with no active round.
- Metadata and filters both use the latest round: missing/withdrawn maps
  to `Private`, while rejected remains `Rejected`.
- Reports and review rounds carry a content evidence snapshot
  (`texture_hash`, `texture_owner_user_id`, `texture_type`,
  `texture_model`, `texture_display_name`) captured when the round opened or
  the report was filed. Hard-deleting a texture keeps both rows as moderation
  evidence (#114). The blob is released once its last asset reference goes,
  except that a pending report for its content pins the blob and preview
  object until the last pending report is resolved; the admin image route
  falls back to the snapshot hash and retained blob after texture deletion.
- Pending reports follow the content: when a report's target asset is gone,
  re-uploading the same hash by the same owner re-targets it to the new
  texture row; resubmitting the same asset opens a new round that inherits
  its pending reports (including any orphaned reports for that owner/hash).
  A report still targeting another live asset with the same hash and owner
  (for example the other skin model) stays on that asset so accepting it can
  still take that published asset down. Resolved reports stay historical and
  never follow later content.

### Report lifecycle

Reports use an explicit state machine in
`services::texture::library::report_state` (`State`, `Event`, `Effect`,
`next`); the report services read the stored status, ask `next`, and apply
the returned effects, while repository conditional updates still arbitrate
concurrent resolutions.

| Event | From → to | Effects | Refused |
| --- | --- | --- | --- |
| `File` | `Absent` → `Pending` | `Insert` | `Exists` |
| `Accept` | `Pending` → `Accepted` | `RecordDecision` | `Exists`, `NotPending` |
| `Reject` | `Pending` → `Rejected` | `RecordDecision` | `Exists`, `NotPending` |
| `Inherit` | `Pending` → `Pending` (re-targets content) | `RebindContent` | `Exists`, `NotPending` |

## Combined-state decision rules

| Question | Rule |
| --- | --- |
| Can the wardrobe delete it? | Owner + a `wardrobe_items` row for the texture |
| Can unreferenced-cleanup remove the row? | Only when the texture has NO wardrobe entry AND zero profile bindings |
| Can the storage blob be deleted? | Only when `ref_count = 0` and a successful CAS cleanup claim (library copies of the same content keep the blob alive) |
| Does deletion require cache invalidation? | Always — routes through the deletion gateway (`services::texture::asset::deletion`), which records the blob lookup, byte LRU, and profile invalidations as commit effects; they run after a confirmed or unknown commit outcome |

## Relation to deletion and caching

Every removal route (profile unbind, wardrobe delete, library admin delete,
unreferenced cleanup, admin hash cleanup, profile deletion, account deletion)
funnels through `services::texture::asset::deletion`, which owns storage
cleanup (by blob reference count) and cache invalidation (blob lookup + byte
LRU). Each operation has an `*_on(txn, effects, ..)` form: profile and account
deletion compose it into their own transaction, so a failure anywhere leaves
every row in place, and blobs are released only after a confirmed commit
(see [Database Handles and Transactions](index.md#database-handles-and-transactions)).
Account deletion routes **every** asset the account owns through the gateway,
including retained historical rows outside the wardrobe: the users FK cascade
would otherwise remove them without releasing their blob references. Profile
unbind locks the asset before the binding, the same order as the gateway. The
deletion gateways drop the rows that cannot outlive the asset (wardrobe
entry, profile bindings, tag bindings) and release its blob reference;
review rounds and reports are **not** deleted — they remain as moderation
evidence with their content snapshot and loose historical `texture_id`.
Blob and preview sweeps skip a generation while any pending report names its
hash; resolving the last pending report schedules the unreferenced blob's
post-commit cleanup. The
hash-level cleanup locks every asset row before snapshotting bindings.
Moderation reject is **not** a deletion route: it only flips the round
status to `Rejected` and leaves the asset untouched.
The preview endpoint returns 404 only when the hash no longer resolves to
any texture row *and* does not match a built-in default skin — rows
sharing the same hash (library copies) keep previews alive, as does the
default-skin fallback. See [caching.md](caching.md) for the full
invalidation checklist.

## Why rows instead of columns

The previous model carried `is_wardrobe_item` (a boolean that had no path
to `false`) and five `library_*` columns on the asset row, making "what is
this texture" a combination of flags. Rows make membership and moderation
history first-class data: uniqueness is a DB constraint, every review
round is an immutable row addressed by id (a decision can only land on
the exact submission the reviewer rendered, and superseded rounds stay as
history), and future wardrobe features (ordering, grouping, sharing) are
new columns on `wardrobe_items` — not new flag combinations.

## Physical generations and upgrade boundaries

Uploads persist an `Uploading` reservation before writing their unique
`{shard}/{hash}/{generation}.png` key. Publication, reference acquisition,
asset insertion and wardrobe membership commit together. The unique active
hash arbitrates concurrent publications; classified conflicts retry the whole
transaction. Cleanup claims only zero-reference blobs and never reopens a
claimed generation. Failed deletes retain their row for retry, in-flight
uploads are protected, and stale reservations are reclaimable. The orphan
sweep continues past an individual failure, counts it in `failed`, and
leaves it for the next run.

The consolidated `m20261129_000001_texture_assets_and_blobs` preserves old
asset duplicates, equipment, labels, reviews and object keys. Absorbed columns
are removed from both models and schema. It is irreversible: back up before
upgrading and restore the backup to roll back.

Migration coordination follows AsterDrive: Forge owns backend locking;
SQLite requires a single writer connection, FK mode is changed before the
outer transaction, integrity is checked before commit and the original mode
is restored on both success and failure. No separate file lock is introduced.

The offline `database-migrate` command already owns an exclusive target
session and applies network-backend schema migrations on that session rather
than opening another startup-lock session. Its copy plan includes blobs,
assets, wardrobe membership and review rounds in foreign-key order. The
backfill marker is initialized by the target migration, not copied as product
data. Blob references use `NO ACTION` consistently across database backends.
