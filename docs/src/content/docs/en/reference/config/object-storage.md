---
title: "Object Storage"
description: "[object_storage] picks the local/S3/MinIO backend; textures and uploaded avatars both go through this config."
---

A single-machine deployment keeps the default `local` backend, with files inside the instance directory. To switch to S3/MinIO, change `backend`; the connection fields live on the [object storage admin page](/en/admin/object-storage/).

## [object_storage]

```toml
[object_storage]
backend = "local"
local_root = "storage"
```

| Option | Default | Meaning |
| --- | --- | --- |
| `backend` | `"local"` | `local` (local filesystem), `s3` or `minio` (object storage; the `cluster` profile requires an object backend) |
| `local_root` | `"storage"` | File root for the `local` backend; relative values resolve against the instance root, landing in `<data>/storage` by default |

Textures and user-uploaded avatars both go through this object storage config. The `[object_storage.s3]` connection fields (endpoint, region, bucket, base_path, access_key_id, secret_access_key, force_path_style) are covered in [Object Storage](/en/admin/object-storage/).
