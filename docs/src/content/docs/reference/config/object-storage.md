---
title: "对象存储"
description: "[object_storage] 选择 local/S3/MinIO 后端；材质和上传头像都走这个配置。"
---

单机部署用默认 `local` 后端就行，文件落在实例目录里。要切 S3/MinIO 时改 `backend`，连接字段在[对象存储管理页](/admin/object-storage/)。

## [object_storage]

```toml
[object_storage]
backend = "local"
local_root = "storage"
```

| 选项 | 默认值 | 作用 |
| --- | --- | --- |
| `backend` | `"local"` | `local`（本地文件系统）、`s3` 或 `minio`（对象存储；`cluster` profile 强制对象后端） |
| `local_root` | `"storage"` | `local` 后端的文件根目录；相对值按实例根解析，默认落到 `<data>/storage` |

材质和用户上传头像都走这个对象存储配置。`[object_storage.s3]` 的连接字段（endpoint、region、bucket、base_path、access_key_id、secret_access_key、force_path_style）见[对象存储](/admin/object-storage/)。
