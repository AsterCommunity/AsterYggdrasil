---
title: "站点与跨域"
description: "运行时配置的 site、branding 和 cors 组：公开站点地址、站点标题与品牌、Gravatar 镜像、运行时 CORS。"
---

这一组里生产部署真正必须配的只有 `public_site_url`；branding 是装饰，CORS 默认关闭。改完全部即时生效，不用重启。

## 站点公开地址（site 组）

| 键 | 默认值 | 作用 |
| --- | --- | --- |
| `public_site_url` | 空 | 站点公开 origins（JSON 字符串数组，http(s)、无 path、无通配符、按序）。外部可见的应用 URL 都由它构建，详见[Yggdrasil 协议](/reference/config/runtime/yggdrasil/#public-base-url) |
| `gravatar_base_url` | `https://www.gravatar.com/avatar` | Gravatar 头像 URL 基址，可换成镜像（如 `https://cravatar.cn/avatar`）。保存时去掉首尾空白和尾部斜杠；非空值必须是带 host 的 `http`/`https` base URL，不能含 query/fragment；空值回退默认 |

## 品牌（branding 组）

| 键 | 默认值 | 作用 |
| --- | --- | --- |
| `branding_title` | `AsterYggdrasil` | 前端展示的站点标题（≤120 字节，无控制字符；空值回退默认） |
| `branding_description` | 内置描述 | 站点描述（≤300 字节；空值回退默认） |
| `branding_favicon_url` | `/favicon.svg` | favicon URL（根相对路径或绝对 http(s) URL，≤2048 字节） |
| `branding_wordmark_dark_url` | 空 | 深色主题 wordmark URL（可选） |
| `branding_wordmark_light_url` | 空 | 浅色主题 wordmark URL（可选） |

## 跨域（cors 组）

| 键 | 默认值 | 作用 |
| --- | --- | --- |
| `cors_enabled` | `false` | 启用运行时 CORS 处理 |
| `cors_allowed_origins` | `[]` | 允许的 origin JSON 数组：http(s) origin，或 `chrome-extension`、`moz-extension`、`safari-web-extension` origin；单独一个 `"*"` 表示全部来源；存储时小写、排序、去重 |
| `cors_allow_credentials` | `false` | 响应是否带 `Access-Control-Allow-Credentials` |
| `cors_max_age_secs` | `3600` | preflight 缓存时长（秒） |

`*` 与 `cors_allow_credentials = true` 的组合在写入时即被拒绝。`public_site_url` 配置的站点自身 origins 始终被视为本站页面。
