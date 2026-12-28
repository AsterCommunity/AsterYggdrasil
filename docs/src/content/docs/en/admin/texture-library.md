---
title: "Texture Library Administration"
description: "Administering the public texture library in AsterYggdrasil: review rounds, the report queue, tag management, and unpublishing behavior."
---

:::tip[What this page covers]
Read this when you are administering the public texture library (review, reports, tags, unpublishing); the player-side submission and copying flow is in [Textures and Wardrobe](/en/players/textures/).
:::

The public texture library is the publishing layer on top of the wardrobe: users upload textures to their own wardrobe first, then submit them to the library. Submission itself is the intent to publish — there is no separate "public" switch, and publication is decided by the review outcome.

## Admin pages

The admin backend currently has these library pages:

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

Process submissions by review round in the library backend:

```text
GET  /api/v1/admin/texture-library/textures
GET  /api/v1/admin/texture-library/textures/{texture_id}
POST /api/v1/admin/texture-library/rounds/{round_id}/approve
POST /api/v1/admin/texture-library/rounds/{round_id}/reject
POST /api/v1/admin/texture-library/rounds/{round_id}/unpublish
```

Approval sets the texture to `published`. Rejection sets it to `rejected` and surfaces the review note to the owner. Unpublishing removes a published texture from the library and releases all of its profile bindings (content that breaks the rules should not stay wearable); the user's wardrobe keeps the texture and shows the removal note. Unpublished or rejected textures must be resubmitted and pass review before they can bind to a profile again.

## Report queue

Users can report published library textures. Reporting requires sign-in, cannot target the user's own textures, and cannot target private, pending, rejected or unpublished textures. One user keeps at most one pending report per texture.

Reports have their own status, separate from the texture's `library_status`:

- `pending`: waiting for admin action.
- `accepted`: the report was upheld.
- `rejected`: the report was dismissed.

Uphold or dismiss reports in the report queue:

```text
GET  /api/v1/admin/texture-library/reports
GET  /api/v1/admin/texture-library/reports/{report_id}
POST /api/v1/admin/texture-library/reports/{report_id}/accept
POST /api/v1/admin/texture-library/reports/{report_id}/reject
```

Upholding a report unpublishes the texture from the library, releases all of its profile bindings (content that breaks the rules should not stay wearable), and writes the handling note into the texture's review note. The owner sees the removal state and note in the wardrobe.

If an admin unpublishes a published texture directly from the texture management page instead of through the report queue, the system also marks that texture's pending reports as `accepted`, reusing the unpublish note as the report handling note. This keeps the report queue free of pending records that were already handled directly.

## Tag management

Management API for library tags:

```text
GET    /api/v1/admin/texture-library/tags
POST   /api/v1/admin/texture-library/tags
PATCH  /api/v1/admin/texture-library/tags/{tag_id}
DELETE /api/v1/admin/texture-library/tags/{tag_id}
```

## The player-side flow

For the submission flow and copying behavior from the player's perspective, see [Textures and Wardrobe](/en/players/textures/).
