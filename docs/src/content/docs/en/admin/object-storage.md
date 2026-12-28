---
title: "Object Storage"
description: "Choosing between the local and S3/minio object storage backends for AsterYggdrasil textures and avatars, configuring [object_storage], public URLs and CORS, and the verification order before switching backends."
---

:::tip[What this page covers]
This page is organized by backend: how to choose between local and S3/minio, how to configure `[object_storage]`, how public URLs and CORS fit in, and how to verify before launch. The maintenance tasks for tracking down missing objects live here too.
:::

AsterYggdrasil stores processed PNG textures and uploaded avatars through an object storage backend. Raw uploads are temporary inputs and are not retained after processing. Avatars no longer have a separate local-directory setting; they follow the same `object_storage` backend.

## Choosing a backend

| Backend | Configuration | Suited for |
| --- | --- | --- |
| Local | `backend = "local"` | Single machine, NAS, fewest dependencies |
| S3 / MinIO | `backend = "s3"` / `backend = "minio"` | S3-compatible object storage; multi-instance (cluster) deployments must use S3/MinIO |

A cluster profile also requires shared PostgreSQL/MySQL and Redis; see [Audit and Tasks](/en/admin/audit-tasks/) for the multi-instance boundary.

## Common setup flow

```mermaid
flowchart TD
  Choose["Pick the backend"] --> Config["Configure object_storage"]
  Config --> Restart["Restart the service"]
  Restart --> PublicUrl["Check the public URL settings"]
  PublicUrl --> Verify["Upload a real texture and open the 3D preview"]
```

## Local Storage

To use the local backend:

```toml
[object_storage]
backend = "local"
local_root = "storage"
```

When the config file lives at `data/config.toml`, relative paths resolve under `data/`, so the default effective path is:

```text
data/storage
```

Texture objects are sharded by hash, and uploaded avatars use the `avatar/` prefix, for example:

```text
data/storage/ab/abcdef...png
data/storage/avatar/user/1/v1/512.webp
```

The public URL does not expose filesystem paths directly. It is served through:

```text
GET /api/yggdrasil/textures/{hash}
```

## S3/minio

The `s3` and `minio` backends upload processed PNG files through server-side streaming. Client presigned uploads are not exposed:

```toml
[object_storage]
backend = "s3"

[object_storage.s3]
endpoint = ""
region = ""
bucket = ""
base_path = ""
access_key_id = ""
secret_access_key = ""
force_path_style = false
```

`base_path` is an optional object prefix such as `env/production/textures`. Object storage keys stored in the database do not include this prefix; the server prepends it when talking to S3.

## Relation to Public URL

Object storage decides where objects are stored. `yggdrasil_public_base_url` decides the default texture API URL clients see.

For example:

```json
["https://skin.example.com/api/yggdrasil"]
```

generates URLs like:

```text
https://skin.example.com/api/yggdrasil/textures/{hash}
```

When `yggdrasil_public_base_url` is not configured, the server derives texture URLs from `public_site_url`. Production protocol responses require absolute URLs; if public URL settings are unusable, Yggdrasil profile texture responses return a configuration error.

For a publicly readable, privately writable S3 bucket or CDN, set the runtime config `yggdrasil_texture_public_base_url` to return object-storage/CDN URLs for uploaded textures (this is a bandwidth-offload tradeoff: direct links bypass the server — withdrawal, visibility and moderation apply only to server-served URLs, not to the bucket's content; do not configure it if you need origin-level revocation. See [Config and Keys](/en/reference/config/)):

```text
https://cdn.example.com/env/production/textures
```

The generated URL appends the object storage key, for example:

```text
https://cdn.example.com/env/production/textures/ab/abcdef...png
```

Default skins are embedded resources and are not stored in S3, so default skin URLs still use `/api/yggdrasil/textures/{hash}`.

Browser texture previews load these CDN/bucket URLs in anonymous CORS mode. After enabling `yggdrasil_texture_public_base_url`, configure the object-storage bucket or CDN to allow site origins to read PNGs, otherwise the 3D preview can fail. A minimal rule is:

- Allowed origins: public site origins from `public_site_url`.
- Allowed methods: `GET`, `HEAD`.
- Allowed headers: `*`, or at least the headers needed for normal reads.
- Exposed headers: `Content-Type`, `Content-Length`, `ETag`.
- Do not enable browser upload CORS for this feature. AsterYggdrasil only performs server-side streaming uploads and does not expose presigned uploads.

## Don't switch production traffic over right away

When changing the backend or the bucket, verify in a low-risk order instead of editing the production configuration in place:

1. Prepare a separate bucket or `base_path` on the new backend, away from the old landing spot still in use
2. Change `[object_storage]` and restart
3. Upload one real texture and confirm public reads and the 3D preview work
4. Confirm `yggdrasil-storage-consistency-check` reports no missing objects
5. Keep the new configuration only once everything checks out

:::caution[Never delete objects outside the service layer]
When deleting a profile or texture, or when switching away from an uploaded avatar, the service updates database state first and then deletes objects according to reference counts or avatar version keys. Do not delete object storage files directly; consistency checks or avatar reads will report missing objects.
:::

## Cleanup and Consistency

Runtime tasks:

- `yggdrasil-texture-cleanup`: deletes texture objects that have no database reference.
- `yggdrasil-storage-consistency-check`: checks for missing texture objects and mismatches between database hashes and object storage keys without reading object bytes.

How these tasks run, and how to operate them, is in [Audit and Tasks](/en/admin/audit-tasks/).
