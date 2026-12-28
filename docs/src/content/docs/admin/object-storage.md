---
title: "对象存储"
description: "AsterYggdrasil 的材质与头像对象存储选择指南：local 与 S3/minio 后端怎么选、怎么配置、公开 URL 与 CORS 怎么配，以及切换后端前的验证顺序。"
---

:::tip[这一篇讲什么]
这一篇按"后端"写：怎么在 local 和 S3/minio 之间选、怎么配置 `[object_storage]`、公开 URL 和 CORS 怎么配、上线前怎么验收。排查 missing object 的运维任务也在这一篇。
:::

AsterYggdrasil 通过 object storage backend 保存处理后的 PNG 材质和上传头像。上传原文件只作为临时输入，处理完成后不会持久保存。头像不再有单独的本地目录配置，跟随同一个 `object_storage` backend。

## 后端怎么选

| 后端 | 配置 | 适合场景 |
| --- | --- | --- |
| 本地 | `backend = "local"` | 单机、NAS、最少依赖 |
| S3 / MinIO | `backend = "s3"` / `backend = "minio"` | S3 兼容对象存储；多实例（cluster）部署必须用 S3/MinIO |

cluster profile 还要求共享 PostgreSQL/MySQL 和 Redis，多实例边界见[审计与后台任务](/admin/audit-tasks/)。

## 通用配置流程

```mermaid
flowchart TD
  Choose["选定后端"] --> Config["配置 object_storage"]
  Config --> Restart["重启服务"]
  Restart --> PublicUrl["确认公开 URL 配置"]
  PublicUrl --> Verify["用真实材质上传并打开 3D 预览"]
```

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

如果 S3 bucket 或前置 CDN 是公开读、私有写，可以额外设置运行时配置 `yggdrasil_texture_public_base_url`，让已上传材质的 Yggdrasil `textures` property 直接返回对象存储/CDN URL（这是带宽卸载的取舍：直链绕过服务器，撤回/可见性/审核只作用于服务器路由的 URL，桶上的内容不受其约束；需要源站级撤回的部署不要配置。详见[配置和密钥](/reference/config/)）：

```text
https://cdn.example.com/env/production/textures
```

生成的 URL 会拼接 object storage key，例如：

```text
https://cdn.example.com/env/production/textures/ab/abcdef...png
```

默认皮肤是内置资源，不在对象存储里；默认皮肤 URL 仍走 `/api/yggdrasil/textures/{hash}`。

浏览器里的材质预览会以匿名 CORS 模式加载这些 CDN/桶 URL。启用 `yggdrasil_texture_public_base_url` 后，需要在对象存储 bucket 或 CDN 上允许站点来源读取 PNG，否则 3D 预览可能加载失败。最小规则是：

- Allowed origins: `public_site_url` 中对外服务的站点来源。
- Allowed methods: `GET`, `HEAD`。
- Allowed headers: `*` 或至少允许普通读取所需头。
- Exposed headers: `Content-Type`, `Content-Length`, `ETag`。
- 不需要为上传开放浏览器 CORS；AsterYggdrasil 只做服务端 streaming 上传，不提供 presigned 上传。

## 先别急着切生产流量

换后端或换桶时，建议先按低风险顺序验证，不要直接在生产配置上改：

1. 在新后端准备一个独立的 bucket 或 `base_path`，避开正在使用的旧落点
2. 改 `[object_storage]` 并重启
3. 上传一个真实材质，确认公开读取和 3D 预览正常
4. 确认 `yggdrasil-storage-consistency-check` 没有报 missing object
5. 没有问题后再保留新配置

:::caution[不要绕过服务层删对象]
删除 profile、texture 或切换上传头像来源时，服务端会先更新数据库状态，再按引用计数或头像版本删除对象。不要直接删 object storage 文件，否则一致性检查或头像读取会报告 missing object。
:::

## 清理和一致性

运行时任务：

- `yggdrasil-texture-cleanup`: 删除 object storage 中没有数据库引用的材质对象。
- `yggdrasil-storage-consistency-check`: 检查数据库 texture 记录是否指向缺失对象，以及 object storage key 是否和数据库 hash 一致，不读取对象内容。

这两个任务的运行情况和运维建议见[审计与后台任务](/admin/audit-tasks/)。
