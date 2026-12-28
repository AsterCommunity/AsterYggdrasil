---
title: "Textures and Wardrobe"
description: "The player view of textures: the two upload routes, the wardrobe and public library, upload requirements, and the public read address."
---

:::tip[What this page covers]
Skins and capes from the player's point of view: where to upload them, how to bind them to a profile, and how the public texture library works. Pick a route by the tool you use; there is no need to sort out protocol details first. For the admin side of review and takedowns, see [Public Texture Library Management](/en/admin/texture-library/).
:::

## Two upload routes

Textures have two entry points; pick by the tool you use:

- **Launchers and authlib-injector-compatible tools** go through the Yggdrasil upload interface, which writes the texture straight onto the target profile.
- **Web management** goes through the wardrobe and binding interfaces: upload to your wardrobe first, then bind it to a profile.

The Yggdrasil upload interface, used by launchers and authlib-injector-compatible tools:

```text
PUT    /api/yggdrasil/api/user/profile/{uuid}/{skin|cape}
DELETE /api/yggdrasil/api/user/profile/{uuid}/{skin|cape}
GET    /api/yggdrasil/textures/{hash}
```

The wardrobe and profile-binding interfaces, used on the web:

```text
GET    /api/v1/me/wardrobe/textures
POST   /api/v1/me/wardrobe/textures/{skin|cape}
PUT    /api/v1/me/minecraft-profiles/{uuid}/textures/{skin|cape}
DELETE /api/v1/me/minecraft-profiles/{uuid}/textures/{skin|cape}
```

The Yggdrasil protocol interfaces answer in protocol format and do not use the project API envelope. `/api/v1/...` site and admin interfaces keep the unified envelope.

## The wardrobe route

The wardrobe is the user's own texture library. Textures uploaded to the wardrobe belong to the current user only by default; the user can bind one of them to a Minecraft profile, or submit a texture to the public library — submitting is itself the intent to publish, with no separate "public" switch.

The usual player flow:

1. Upload the skin/cape to the wardrobe.
2. Submit it to the public library. Submission is the intent to publish; there is no "make it public first" step.
3. If review is required, wait for the admin to approve the review round; if not, the submission becomes `published` immediately.
4. Other signed-in users can copy the texture from the public library into their own wardrobe.

The public library is controlled by runtime settings:

- `texture_library_enabled`: whether the public texture library is enabled.
- `texture_library_review_required`: whether publishing to the library requires admin review.

Library-related site APIs:

```text
GET    /api/v1/pub/texture-library/tags
GET    /api/v1/pub/texture-library/textures
GET    /api/v1/pub/texture-library/textures/{texture_id}
POST   /api/v1/me/wardrobe/textures/{texture_id}/copy
POST   /api/v1/me/texture-reports
POST   /api/v1/me/wardrobe/textures/{texture_id}/library-submission
DELETE /api/v1/me/wardrobe/textures/{texture_id}/library-submission
```

Copying a library texture requires sign-in. The copy creates or reuses a texture record in the current user's wardrobe and stays private by default; it is not republished automatically.

The public library only shows published textures. Never-submitted, pending, rejected and unpublished textures do not appear in the public list or public detail views.

If your texture is rejected or unpublished, the wardrobe shows the library status and the review/handling note. The texture file itself stays in your wardrobe unless you delete it. An unpublished texture must be resubmitted and pass review before it can bind to a profile again. Review rounds, reports and takedowns are covered from the admin side in [Public Texture Library Management](/en/admin/texture-library/).

## Upload requirements

Uploads must be `image/png`. Allowed sizes:

- skin: multiples of `64x32`, or multiples of `64x64`.
- cape: multiples of `64x32`, or multiples of `22x17`.

Legacy `22x17` capes are padded with transparency onto the standard canvas before storage; the server keeps only the re-encoded PNG and does not retain the original upload — this is by design, not a failed upload. For the mechanics of validation, re-encoding and hashing, see [Texture Processing](/en/reference/textures/). If an upload is refused, check the format and sizes in this section first; if everything matches and it still fails, move on to [Troubleshooting](/en/integration/troubleshooting/).

## Public read address

The public texture read address is:

```text
GET /api/yggdrasil/textures/{hash}
```

The hash comes from the processed PNG's content. Re-uploading the exact same processed image stably resolves to the same hash.
