---
title: "材质处理机制"
description: AsterYggdrasil 材质处理机制参考：上传校验、Cape 22x17 兼容、重编码与 hash、Public URL 和 skinDomains、存储与维护。
---

:::tip[这一页是材质机制的权威参考]
你要做的是传皮肤、管衣柜，去 [材质与衣柜](/players/textures/)；要判断的是服务端行为（为什么 404、hash 怎么算出来的、CDN 直链有什么代价），留在这页。
:::

## 上传校验

上传文件必须是 `image/png`。服务端会先读取 PNG header 获取尺寸，再解码图像，避免在尺寸校验前把潜在 PNG bomb 完整读入内存。

允许的尺寸：

- skin: `64x32` 的整数倍，或 `64x64` 的整数倍。
- cape: `64x32` 的整数倍，或 `22x17` 的整数倍。

不符合尺寸的文件会返回 Yggdrasil 协议错误，错误类型为 `IllegalArgumentException`。cape 的 `22x17` 是这组规则里的历史特例，单独一节说。

## Cape 22x17 兼容

authlib-injector 文档允许旧式 cape 使用 `22x17` 的整数倍，但它不是标准 cape 画布。AsterYggdrasil 在上传处理阶段会把这种 cape 补透明到对应的标准 `64x32` 画布：

- `22x17` 会保存为 `64x32`。
- `44x34` 会保存为 `128x64`。
- 原图像素从左上角开始保留。
- 新增区域填充完全透明像素。

这个归一化发生在存储前，所以后续 metadata、公开读取、hash、引用计数和孤儿清理都基于处理后的 PNG。客户端拿到的 URL 永远指向已经重编码后的安全 PNG。cape 补透明只是处理链的一个分支，所有上传接下来都要过同一步：重编码。

## 重编码和 Hash

服务端会把上传 PNG 解码为 RGBA，再重新编码为 PNG。这样可以去掉与位图无关的 PNG 元数据，避免客户端分发用户上传文件中的额外数据。

材质 hash 使用处理后 PNG 文件内容计算，并作为公开 URL 的最后一段：

```text
/api/yggdrasil/textures/{hash}
```

Minecraft/authlib-injector 客户端会把 URL 文件名当作材质标识缓存，所以同一张处理后图片会稳定命中同一个 hash。这个 URL 从哪来、客户端凭什么信任它，是下一节的事。

## Public URL 和 skinDomains

`textures` property 中的 URL 必须是客户端可访问的绝对 URL。普通部署只需要配置 `public_site_url`，服务端会派生出 `{public_site_url}/api/yggdrasil/textures/{hash}`。如果配置了高级覆盖项 `yggdrasil_public_base_url`，服务端会优先使用第一个可用的 http/https URL。公开读对象存储/CDN 可以额外配置 `yggdrasil_texture_public_base_url`，让已上传材质使用 `{base}/{storage_key}`；默认皮肤仍走 Yggdrasil API。直链绕过服务器：撤回、可见性和审核决定对桶上的内容不再生效，需要源站级撤回能力的部署不应配置（启动时会有警告说明）。

配置 `yggdrasil_texture_public_base_url` 后，管理前端和用户前端的材质预览也会直接加载该对象存储/CDN URL。桶或 CDN 必须允许对外服务站点来源的匿名 `GET`/`HEAD` CORS 读取。上传不需要浏览器 CORS，AsterYggdrasil 始终由服务端 streaming 上传。

authlib-injector 会校验材质 URL 的域名是否在 metadata 的 `skinDomains` 中。metadata 会自动包含 Mojang 官方域名 `.minecraft.net`、`.mojang.com`，以及当前有效 texture URL 的 host。`yggdrasil_skin_domains` 只用于额外允许 CDN 或外部材质域名。

以上解决的是客户端怎么读到材质；文件本身放在哪、失效后怎么清理，看最后一节。

## 存储和维护

当前支持 local、S3 和 MinIO object storage，并通过 `object_storage` 静态配置选择 backend。上传成功后只保存处理后的 PNG，不保存原始上传文件。

运行时维护任务包括：

- `yggdrasil-texture-cleanup`: 删除没有数据库引用的材质对象。
- `yggdrasil-storage-consistency-check`: 检查数据库记录指向的对象是否缺失，以及 object storage key 是否和数据库 hash 一致。
- `com.astercosm.forge.auth.upkeep`（AsterForge）：清理过期或已吊销的 Yggdrasil token。

删除材质会先删除数据库引用，再按引用计数清理对象。多个 profile 引用同一 hash 时，不会误删仍被引用的对象。

## 边界速查

| 场景 | 当前行为 |
| --- | --- |
| 非 PNG 上传或尺寸不符 | 拒绝；尺寸不符返回 `IllegalArgumentException` |
| 旧式 `22x17` cape | 上传时自动补透明到标准画布，不需要手动改图 |
| 配置 `yggdrasil_texture_public_base_url` 直链 | 撤回、可见性、审核对桶上的内容不再生效 |
| 直接删 object storage 文件 | 公开读取 404，一致性检查失败 |
