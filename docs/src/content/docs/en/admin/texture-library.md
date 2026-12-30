---
title: "Texture Library Administration"
description: "Administering the public texture library in AsterYggdrasil: where the admin pages live, review rounds, library_status values, the report queue, tag management, and common questions."
---

:::tip[What this page covers]
Read this when you are administering the public texture library (review, reports, tags, unpublishing); the player-side submission and copying flow is in [Textures and Wardrobe](/en/players/textures/).
:::

The public texture library is the publishing layer on top of the wardrobe: users upload textures to their own wardrobe first, then submit them to the library. Submission itself is the intent to publish — there is no separate "public" switch, and publication is decided by the review outcome.

## Where to look

```text
Admin Console -> Texture Library
```

The admin backend currently has these pages:

- All textures: inspect textures users uploaded to the system, filtered by library status, publication, type and tags.
- Review queue: process submitted textures awaiting review.
- Report queue: handle reports filed by signed-in users against published library textures.
- Tag management: maintain library tags.

## Review rounds

A texture's library state is the `library_status` field. Current values:

- `private`: not in the public library (never submitted, withdrawn by the user, or unpublished by an admin).
- `pending_review`: submitted, waiting for admin review.
- `published`: published to the public library.
- `rejected`: rejected by an admin.

Every library submission creates a review round record. Review decisions attach to rounds, not to the texture: when a texture is submitted multiple times, each submission carries its own independent review outcome.

Review actions happen under `Admin Console -> Texture Library`: approve or reject pending submissions in the review queue (rejection requires a review note), and unpublish published textures from the all-textures page. The complete admin API endpoint list lives in the developer docs' [Admin API quick reference](https://yggdrasil.docs.astercosm.com/developer/en/api/) (Chinese version: /developer/api/).

Approval sets the texture to `published`. Rejection sets it to `rejected` and surfaces the review note to the owner. Unpublishing removes a published texture from the library and releases all of its profile bindings (content that breaks the rules should not stay wearable); the user's wardrobe keeps the texture and shows the removal note. Unpublished or rejected textures must be resubmitted and pass review before they can bind to a profile again.

## Report queue

Users can report published library textures. Reporting requires sign-in, cannot target the user's own textures, and cannot target private, pending, rejected or unpublished textures. One user keeps at most one pending report per texture.

Reports have their own status, separate from the texture's `library_status`:

- `pending`: waiting for admin action.
- `accepted`: the report was upheld.
- `rejected`: the report was dismissed.

Reports are upheld or dismissed in `Admin Console -> Texture Library -> Report queue`: "uphold and unpublish" also removes the texture from the library, while dismissing keeps the texture's publication state.

Upholding a report unpublishes the texture from the library, releases all of its profile bindings (content that breaks the rules should not stay wearable), and writes the handling note into the texture's review note. The owner sees the removal state and note in the wardrobe.

If an admin unpublishes a published texture directly from the texture management page instead of through the report queue, the system also marks that texture's pending reports as `accepted`, reusing the unpublish note as the report handling note. This keeps the report queue free of pending records that were already handled directly.

Report rows and review rounds keep a content snapshot (hash, owner, name, type and model) captured when they were created. Deleting the texture does not erase the moderation evidence: the report queue still shows the snapshot, and while a report is still pending the stored image is retained so the report view can still show what was reported. Once the last pending report for that content is resolved, the unreferenced image is cleaned up. Unresolved (`pending`) reports also follow the content: when the reported asset is deleted and the same owner re-uploads the same hash — or the same asset is resubmitted for review — the pending reports move to the new texture/round instead of the content starting clean. A report still targeting another live asset with the same hash (for example the other skin model) stays on that asset. Resolved reports stay as historical records.

## Tag management

Creating, editing (name, color and ordering) and deleting tags happens under `Admin Console -> Texture Library -> Tag management`.

## Common questions

### Can players still wear a texture after it is unpublished

No. Unpublishing releases all of the texture's profile bindings; content that breaks the rules should not stay wearable. The texture itself stays in the owner's wardrobe with the removal note visible; it must be resubmitted and pass review before it can bind again.

### How is rejection different from unpublishing

Rejection (`rejected`) targets a submission that was never published; the review note goes to the owner. Unpublishing targets a `published` texture: it leaves the library, releases its profile bindings, and leaves a removal note. The path forward is the same for both — resubmit and pass review before publishing or binding again.

### How is upholding a report different from unpublishing directly

The effect on the texture is identical: it is unpublished and its bindings are released. The difference is the report queue: unpublishing directly marks that texture's pending reports as `accepted` and reuses the unpublish note; upholding from the report queue writes the handling note directly. Neither path leaves already-handled pending records behind in the queue.

## The player-side flow

For the submission flow and copying behavior from the player's perspective, see [Textures and Wardrobe](/en/players/textures/).
