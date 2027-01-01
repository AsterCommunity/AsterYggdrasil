---
title: "Yggdrasil 协议"
description: "运行时配置的 yggdrasil 组：协议策略、上传开关、token 策略、公开 URL、skinDomains 和签名密钥轮换。"
---

这一组里生产部署唯一必须解决的是公开 URL：配好 `public_site_url`（site 组）或 `yggdrasil_public_base_url`，否则 profile textures 响应会失败。其余键的默认值都能直接用；签名密钥不走普通配置接口，只走轮换 action。

## 字段表

常用 key：

```text
yggdrasil_server_name
yggdrasil_implementation_name
yggdrasil_allow_profile_name_login
yggdrasil_profile_name_policy
yggdrasil_allow_skin_upload
yggdrasil_allow_cape_upload
yggdrasil_enable_profile_key
yggdrasil_enable_mojang_anti_features
yggdrasil_token_ttl_days
yggdrasil_max_active_tokens
yggdrasil_max_texture_upload_bytes
yggdrasil_max_texture_pixels
yggdrasil_skin_domains
yggdrasil_public_base_url
yggdrasil_texture_public_base_url
yggdrasil_signature_public_key
yggdrasil_signature_private_key
```

| 键 | 默认值 | 作用 |
| --- | --- | --- |
| `yggdrasil_server_name` | `AsterYggdrasil` | authlib-injector metadata 中的服务器名 |
| `yggdrasil_implementation_name` | `AsterYggdrasil` | authlib-injector metadata 中的 implementationName（`implementationVersion` 固定 `1.0.0`，不代表部署版本） |
| `yggdrasil_allow_profile_name_login` | `true` | 允许用 Minecraft 档案名登录启动器 |
| `yggdrasil_profile_name_policy` | `[A-Za-z0-9_]{3,16}` | 玩家名匹配规则（Rust 正则，自动全名匹配），同时决定 metadata 的 `meta.feature.username_check`，见下文[玩家名规则](#玩家名规则) |
| `yggdrasil_allow_skin_upload` | `true` | 允许档案上传皮肤 |
| `yggdrasil_allow_cape_upload` | `true` | 允许档案上传披风 |
| `yggdrasil_enable_profile_key` | `true` | 暴露 authlib-injector profile key 支持并提供玩家证书端点 |
| `yggdrasil_enable_mojang_anti_features` | `true` | 暴露 authlib-injector Minecraft services 反特性策略端点 |
| `yggdrasil_token_ttl_days` | `15` | 启动器 access token 有效期（天，1–365） |
| `yggdrasil_max_active_tokens` | `10` | 每用户保留的活跃启动器 token 上限，超出撤销最旧 |
| `yggdrasil_max_texture_upload_bytes` | `4194304`（4 MiB） | 上传材质文件大小上限（字节），流式接收 multipart 时强制 |
| `yggdrasil_max_texture_pixels` | `16777216`（4096×4096） | 上传材质像素上限（宽×高），PNG 解码前从尺寸检查 |
| `yggdrasil_skin_domains` | `[".minecraft.net", ".mojang.com"]` | 额外材质域名白名单，见下文[skinDomains](#skindomains) |
| `yggdrasil_public_base_url` | 空 | Yggdrasil API 根覆盖项，见下文[public base URL](#public-base-url) |
| `yggdrasil_texture_public_base_url` | 空 | 对象存储/CDN 直链覆盖项，见下文[public base URL](#public-base-url) |
| `yggdrasil_signature_public_key` | 空 | metadata 发布的 RSA 公钥（PEM）；启动与轮换 action 保持其与私钥匹配 |
| `yggdrasil_signature_private_key` | 空（密封存储） | 签名材质用的 RSA 私钥（PEM），只走轮换 action，见下文[签名密钥](#签名密钥) |

签名密钥对（`yggdrasil_signature_private_key`、`yggdrasil_signature_public_key`）不能通过普通配置更新接口直接写入。管理员应使用 Yggdrasil 配置 action 轮换签名 key；轮换会同时更新 public/private key 的 runtime snapshot，并通过 Forge config sync 发布 reload hint。

## 玩家名规则

在管理后台的 Yggdrasil 设置中，填写匹配完整玩家名的 [Rust 正则表达式](https://docs.rs/regex/latest/regex/#syntax)。默认值为 `[A-Za-z0-9_]{3,16}`。要同时允许汉字，可改为 `[A-Za-z0-9_\p{Han}]{2,16}`。

表达式须非空，最多 1024 字节，编译后的 NFA 上限为 1 MiB。保存时，服务器会检查所有现有玩家名。如果有名字不符合新规则，先给这些档案改名，再保存规则。

创建或改名时，服务器会清除控制字符、格式字符、行分隔符和段落分隔符，再做 NFC 归一化、校验和查重。玩家名须占 1–16 个 UTF-16 码元，且不能包含空白或 `§`。

正则的字符范围完全落在 `[A-Za-z0-9_]` 内时，`meta.feature.username_check` 为 `true`。允许汉字、连字符等其他字符时，该值为 `false`。更改规则后，请让启动器重新获取元数据。

## public base URL

普通部署优先配置 `public_site_url`：

```json
["https://skin.example.com"]
```

未单独配置 `yggdrasil_public_base_url` 时，服务端会从第一个有效 `public_site_url` 派生 Yggdrasil API 和 texture URL：

```text
https://skin.example.com/api/yggdrasil/textures/{hash}
```

`yggdrasil_public_base_url` 是高级覆盖项，也是 JSON 字符串数组，例如：

```json
["https://skin.example.com/api/yggdrasil"]
```

配置后服务端优先使用第一个有效 http/https URL 生成 texture URL。base URL 可以带 path，最终会拼成：

```text
https://skin.example.com/api/yggdrasil/textures/{hash}
```

如果 `yggdrasil_public_base_url` 和 `public_site_url` 都没有可用值，Yggdrasil profile textures 响应会返回配置错误；协议响应不会输出相对 texture URL。

`yggdrasil_texture_public_base_url` 是对象存储/CDN 直链覆盖项，适用于 S3 bucket 或 CDN 公开读、服务端私有写的部署。它是普通字符串，不是数组：

```text
https://cdn.example.com/env/production/textures
```

配置后，已上传材质会用 `{yggdrasil_texture_public_base_url}/{storage_key}`，例如 `https://cdn.example.com/env/production/textures/ab/abcdef...png`。默认皮肤不在对象存储里，仍通过 Yggdrasil API URL 返回。

如果这个 URL 指向 S3 bucket 或 CDN，前端材质预览会从该域名直接加载图片。bucket/CDN 必须允许 `public_site_url` 中对外服务的站点来源执行匿名 `GET`/`HEAD` CORS 读取。这里不需要开放浏览器上传 CORS，因为上传始终由服务端 streaming 到对象存储。

> **直链的取舍。** 配置直链后，已上传材质直接从桶/CDN 提供，绕过服务器：撤回、可见性和审核决定只作用于服务器路由的 URL（`/api/yggdrasil/textures/{hash}`），对桶上的内容不再生效——内容在对象寻址下不可变，被"撤回"的材质只要对象还在就仍然可达。配置生效时启动会输出 `tracing` 警告说明这一点。需要源站级撤回能力的部署不应配置此项。

材质 URL 与 skinDomains 的校验机制详见[材质处理机制](/reference/textures/)。

## skinDomains

`yggdrasil_skin_domains` 也是 JSON 字符串数组，表示额外材质域名白名单。authlib-injector 会校验材质 URL 的 host 是否在 metadata `skinDomains` 中。

规则可以是：

- 精确域名，例如 `skin.example.com`。
- 点前缀域名，例如 `.example.com`。

metadata 响应会自动包含 Mojang 官方域名 `.minecraft.net`、`.mojang.com`，以及当前有效 texture URL 的 host。用户只需要在允许额外 CDN 或外部材质域名时配置 `yggdrasil_skin_domains`。

## 签名密钥

authlib-injector 要求服务端对部分 profile properties 签名：

- `hasJoined` 响应。
- `profile/{uuid}?unsigned=false` 响应。

AsterYggdrasil 使用 RSA 私钥生成签名，metadata 中公开公钥。

私钥不能通过普通 config set API 直接修改。轮换 key 使用 config action：

```text
POST /api/v1/admin/config/yggdrasil/action
```

action type：

```text
rotate_yggdrasil_signature_key
```

轮换后：

- 新生成的 textures property 会使用新私钥签名。
- metadata 返回与私钥一同保存的新公钥。
- 旧 token 不需要重发；签名是每次生成 profile property 时计算的，不是持久存储在 token 里。
- 如果启动器或服务端缓存了旧 metadata，可能短时间验签失败，应重新获取 metadata。
