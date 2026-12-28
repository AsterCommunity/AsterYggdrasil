---
title: "材质与衣柜"
description: 玩家视角的材质使用：两条上传入口、衣柜与公共材质库、上传要求与公开读取地址。
---

:::tip[这一篇讲什么]
玩家视角的皮肤和披风：传到哪、怎么绑到 profile、公共材质库怎么用。按你用的工具选路线就行，不需要先分辨协议细节；管理员向的审核和下架见 [公共材质库管理](/admin/texture-library/)。
:::

## 两条上传入口

材质有两条入口，按你用的工具选：

- **启动器和 authlib-injector 兼容工具**走 Yggdrasil 上传接口，材质直接写到目标 profile。
- **网页端管理**走 wardrobe 和绑定接口，先上传到 wardrobe，再绑定到 profile。

启动器和 authlib-injector 兼容工具用的 Yggdrasil 上传接口：

```text
PUT    /api/yggdrasil/api/user/profile/{uuid}/{skin|cape}
DELETE /api/yggdrasil/api/user/profile/{uuid}/{skin|cape}
GET    /api/yggdrasil/textures/{hash}
```

网页端用的 wardrobe 和 profile 绑定接口：

```text
GET    /api/v1/me/wardrobe/textures
POST   /api/v1/me/wardrobe/textures/{skin|cape}
PUT    /api/v1/me/minecraft-profiles/{uuid}/textures/{skin|cape}
DELETE /api/v1/me/minecraft-profiles/{uuid}/textures/{skin|cape}
```

Yggdrasil 协议接口返回协议格式，不使用项目 API envelope。`/api/v1/...` 站点和管理接口继续返回统一 envelope。

## 衣柜路线

Wardrobe 是用户自己的材质库。上传到 wardrobe 的材质默认只属于当前用户，用户可以把其中一张绑定到自己的 Minecraft profile，也可以把材质提交到公共材质库——提交本身就是要公开发布的意图，没有单独的“公开”开关。

用户侧常用流程：

1. 上传 skin/cape 到 wardrobe。
2. 提交公共材质库。提交即发布意图，不存在“先把材质可见性改为公开”的步骤。
3. 如果需要审核，等待管理员通过审核轮次；如果不需要审核，提交后直接成为 `published`。
4. 其他登录用户可以从公共材质库复制该材质到自己的 wardrobe。

公共材质库由运行时配置控制：

- `texture_library_enabled`: 是否启用公共材质库。
- `texture_library_review_required`: 用户发布材质到公共材质库时是否必须经过管理员审核。

公共材质库相关站点 API：

```text
GET    /api/v1/pub/texture-library/tags
GET    /api/v1/pub/texture-library/textures
GET    /api/v1/pub/texture-library/textures/{texture_id}
POST   /api/v1/me/wardrobe/textures/{texture_id}/copy
POST   /api/v1/me/texture-reports
POST   /api/v1/me/wardrobe/textures/{texture_id}/library-submission
DELETE /api/v1/me/wardrobe/textures/{texture_id}/library-submission
```

复制公共材质需要登录。复制后会在当前用户 wardrobe 中创建或复用一条材质记录，默认保持私有，不会自动再次发布。

公共材质库只展示已经发布的材质。未提交过的材质、待审核材质、被打回材质和已下架材质不会出现在公共列表或公共详情里。

如果你的材质被打回或下架，wardrobe 中会显示公共库状态和审核/处理意见。材质文件本身仍留在你的 wardrobe，除非你自己删掉。被下架的材质需要重新提交审核，通过后才能再次绑定到 profile。审核轮次、举报和下架操作的管理员侧说明见 [公共材质库管理](/admin/texture-library/)。

## 上传要求

上传文件必须是 `image/png`。允许的尺寸：

- skin: `64x32` 的整数倍，或 `64x64` 的整数倍。
- cape: `64x32` 的整数倍，或 `22x17` 的整数倍。

旧式 `22x17` cape 会在存储前补透明到标准画布；服务端只保存重编码后的 PNG，不长期保存原始上传文件——这是有意设计，不是上传出了问题。上传校验、重编码和 hash 的机制细节见[材质处理机制](/reference/textures/)。上传被拒时先核对本节的格式和尺寸要求；确认没问题仍然失败，再去[故障排查](/integration/troubleshooting/)。

## 公开读取地址

公开材质读取地址是：

```text
GET /api/yggdrasil/textures/{hash}
```

这个 hash 来自处理后的 PNG 内容。你重新上传同一张处理后完全一致的图片，URL 会稳定命中同一个 hash。
