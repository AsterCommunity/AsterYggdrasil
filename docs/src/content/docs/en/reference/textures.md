---
title: "Texture Processing"
description: "AsterYggdrasil texture mechanics reference: upload validation, cape 22x17 compatibility, re-encoding and hashing, public URLs and skinDomains, storage and maintenance."
---

:::tip[This page is the authority on texture mechanics]
If what you want is uploading skins or managing your wardrobe, go to [Textures and Wardrobe](/en/players/textures/); if you are judging server behavior (why a 404, how the hash is derived, what a CDN direct link costs you), stay here.
:::

## Upload validation

Uploads must be `image/png`. The server reads the PNG header for dimensions before decoding the image, so a potential PNG bomb is never fully read into memory ahead of the size check.

Allowed sizes:

- skin: multiples of `64x32`, or multiples of `64x64`.
- cape: multiples of `64x32`, or multiples of `22x17`.

Files that violate the size rules return the Yggdrasil protocol error `IllegalArgumentException`. The cape `22x17` is a historical exception inside these rules, and gets its own section below.

## Cape 22x17 compatibility

The authlib-injector docs allow legacy capes at `22x17` multiples, but that is not the standard cape canvas. During upload processing AsterYggdrasil pads such capes with transparency onto the standard `64x32` canvas:

- `22x17` is stored as `64x32`.
- `44x34` is stored as `128x64`.
- Original pixels are kept from the top-left corner.
- The added area is filled with fully transparent pixels.

This normalization happens before storage, so metadata, public reads, hashes, reference counting and orphan cleanup all operate on the processed PNG. The URL a client receives always points at the re-encoded, safe PNG. Cape padding is one branch of the processing chain; every upload then passes through the same next step: re-encoding.

## Re-encoding and hashing

The server decodes the uploaded PNG to RGBA and re-encodes it as PNG. This strips PNG metadata unrelated to the bitmap, so no extra data smuggled inside the upload is ever distributed to clients.

The texture hash is computed over the processed PNG and forms the last segment of its public URL:

```text
/api/yggdrasil/textures/{hash}
```

Minecraft/authlib-injector clients treat the URL file name as the texture identity for caching, so the same processed image stably resolves to the same hash. Where that URL comes from, and why clients trust it, is the next section's subject.

## Public URLs and skinDomains

The URL inside the `textures` property must be an absolute URL reachable by clients. A normal deployment only needs `public_site_url`; the server derives `{public_site_url}/api/yggdrasil/textures/{hash}`. If the advanced override `yggdrasil_public_base_url` is set, the server prefers the first usable http/https URL. A public-read object store/CDN can additionally set `yggdrasil_texture_public_base_url` so uploaded textures use `{base}/{storage_key}`; default skins still go through the Yggdrasil API. Direct links bypass the server: withdrawal, visibility and moderation decisions no longer apply to the bucket's content, and deployments that need origin-level revocation must not configure it (startup logs a warning explaining this).

With `yggdrasil_texture_public_base_url` configured, texture previews in the admin and user frontends also load the object store/CDN URL directly. The bucket or CDN must allow anonymous `GET`/`HEAD` CORS reads from the serving site origin. Uploads need no browser CORS — AsterYggdrasil always uploads from the server via streaming.

authlib-injector validates that the texture URL's host is listed in the metadata's `skinDomains`. Metadata automatically includes the official Mojang domains `.minecraft.net` and `.mojang.com`, plus the hosts of currently valid texture URLs. `yggdrasil_skin_domains` only exists to allow extra CDN or external texture domains.

The sections above cover how clients read textures; where the files themselves live and how they are cleaned up is the final section.

## Storage and maintenance

Supported object storage backends are local, S3 and MinIO, selected through the `object_storage` static config. Only the processed PNG is kept after a successful upload; the original file is not persisted.

Runtime maintenance tasks:

- `yggdrasil-texture-cleanup`: deletes texture objects with no database references.
- `yggdrasil-storage-consistency-check`: checks that objects pointed to by database rows exist and that object storage keys match the database hashes.
- `com.astercosm.forge.auth.upkeep` (AsterForge): cleans up expired or revoked Yggdrasil tokens.

Deleting a texture removes the database reference first, then cleans up objects by reference count. When several profiles reference the same hash, objects still in use are not deleted.

## Boundary quick reference

| Scenario | Current behavior |
| --- | --- |
| Non-PNG upload or out-of-range dimensions | Rejected; dimension violations return `IllegalArgumentException` |
| Legacy `22x17` cape | Padded onto the standard canvas automatically at upload; no manual editing needed |
| Configuring the `yggdrasil_texture_public_base_url` direct link | Withdrawal, visibility, and moderation no longer apply to the bucket's content |
| Deleting object storage files directly | Public reads 404; consistency check fails |
