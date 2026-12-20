---
title: "对象存储"
description: "AsterYggdrasil 通过 object storage backend 保存处理后的 PNG 材质和上传头像。上传原文件只作为临时输入，处理完成后不会持久保存。头像不再有单独的本地目录配置，会跟随同一个 objectstorage backend。"
---

AsterYggdrasil 通过 object storage backend 保存处理后的 PNG 材质和上传头像。上传原文件只作为临时输入，处理完成后不会持久保存。头像不再有单独的本地目录配置，会跟随同一个 `object_storage` backend。

## 本地存储

使用本地后端时配置为：

```toml
[object_storage]
backend = "local"
local_root = "storage"
```

当配置文件位于 `data/config.toml` 时，相对路径会按 `data/` 解析，所以默认实际路径是：

```text
data/storage
```

材质对象按 hash 分片保存，上传头像使用 `avatar/` 前缀，例如：

```text
data/storage/ab/abcdef...png
data/storage/avatar/user/1/v1/512.webp
```

公开 URL 不直接暴露文件系统路径，而是通过：

```text
GET /api/yggdrasil/textures/{hash}
```

## S3/minio

`s3` 和 `minio` backend 使用服务端 streaming 上传处理后的 PNG，不提供客户端 presigned 上传入口：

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

`base_path` 是桶内前缀，例如 `env/production/textures`。数据库里的 object storage key 不包含这个前缀，服务端会在访问 S3 时自动拼接。

## Public URL 的关系

object storage 决定对象保存在哪里；`yggdrasil_public_base_url` 决定默认情况下客户端看到的材质 API URL。

例如：

```json
["https://skin.example.com/api/yggdrasil"]
```

会生成类似：

```text
https://skin.example.com/api/yggdrasil/textures/{hash}
```

未单独配置 `yggdrasil_public_base_url` 时，服务端会优先从 `public_site_url` 派生材质 URL。生产协议响应需要绝对 URL；如果公开 URL 配置都不可用，Yggdrasil profile textures 会返回配置错误。

材质 URL 始终通过服务器自身的 Yggdrasil API 路由提供（`/api/yggdrasil/textures/{hash}`）。不支持让对象存储/CDN 直接对外提供材质：直链会绕过服务器，破坏材质撤回语义。对应的旧配置项 `yggdrasil_texture_public_base_url` 已不受支持——配置任何非空值都会在启动时（以及写入时）被拒绝并说明原因，只有空值被接受；从 beta.3 升级的实例需要清空该设置（见配置指南的升级步骤）。

## 清理和一致性

运行时任务：

- `yggdrasil-texture-cleanup`: 删除 object storage 中没有数据库引用的材质对象。
- `yggdrasil-storage-consistency-check`: 检查数据库 texture 记录是否指向缺失对象，以及 object storage key 是否和数据库 hash 一致，不读取对象内容。

删除 profile、texture 或切换上传头像来源时，服务端会先更新数据库状态，再按引用计数或头像版本删除对象。不要绕过服务层直接删 object storage 文件，否则一致性检查或头像读取会报告 missing object。
