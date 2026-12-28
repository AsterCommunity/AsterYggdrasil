---
title: "公共材质库管理"
description: "AsterYggdrasil 管理员的公共材质库管理：后台入口、审核轮次、library_status 取值、举报队列、标签管理和常见问题。"
---

:::tip[这一篇讲什么]
你在管理公共材质库（审核、举报、标签、下架）时读这页；玩家侧的提交与复制流程见[材质与衣柜](/players/textures/)。
:::

公共材质库是 wardrobe 之上的发布层：用户先把材质上传到自己的 wardrobe，再把材质提交到公共库。提交即发布意图——没有单独的"公开"开关，是否公开由审核结果决定。

## 入口在哪里

```text
管理后台 -> 材质库
```

后台页面目前有这几类：

- 全部材质：查看用户上传到系统的材质，按公开库状态、是否发布、类型和标签等条件筛选。
- 审核队列：处理用户提交的待审核材质。
- 举报队列：处理登录用户对已发布公共材质的举报。
- 标签管理：维护公共材质库标签。

## 审核轮次

材质的公共库状态由 `library_status` 表示。当前取值包括：

- `private`: 不在公共材质库中（从未提交过，或提交后被用户撤回、管理员下架）。
- `pending_review`: 已提交，等待管理员审核。
- `published`: 已发布到公共材质库。
- `rejected`: 管理员打回。

每次提交公共材质库都会创建一条审核轮次（round）记录。审核决定落在轮次上，而不是材质本身：同一材质多次提交时，每一次提交都有自己独立的审核结果。

按审核轮次处理提交：

```text
GET  /api/v1/admin/texture-library/textures
GET  /api/v1/admin/texture-library/textures/{texture_id}
POST /api/v1/admin/texture-library/rounds/{round_id}/approve
POST /api/v1/admin/texture-library/rounds/{round_id}/reject
POST /api/v1/admin/texture-library/rounds/{round_id}/unpublish
```

审核通过会把材质设为 `published`。审核打回会把材质设为 `rejected`，并把审核意见展示给材质所有者。下架会把已发布材质移出公共库，释放该材质的所有 profile 绑定（违规内容不应继续被穿戴）；用户 wardrobe 中仍保留该材质，并能看到下架说明。被下架的材质需要重新提交审核，通过后才能再次绑定。

## 举报队列

用户可以举报已经发布的公共材质。举报必须登录，不能举报自己的材质，不能举报私有、待审核、打回或已下架材质。同一用户对同一材质只能保留一条 pending 举报。

举报有独立状态，不和材质的 `library_status` 混用：

- `pending`: 等待管理员处理。
- `accepted`: 举报成立。
- `rejected`: 举报被驳回。

在举报队列中成立或驳回举报：

```text
GET  /api/v1/admin/texture-library/reports
GET  /api/v1/admin/texture-library/reports/{report_id}
POST /api/v1/admin/texture-library/reports/{report_id}/accept
POST /api/v1/admin/texture-library/reports/{report_id}/reject
```

举报成立会把对应材质从公共材质库下架，释放该材质的所有 profile 绑定（违规内容不应继续被穿戴），并把处理备注写入材质的审核意见。材质所有者在 wardrobe 里可以看到下架状态和处理说明。

如果管理员没有从举报队列处理，而是直接从材质管理页下架一个已发布材质，系统也会把该材质现有 pending 举报标记为 `accepted`，并复用下架备注作为举报处理备注。这样举报队列不会残留已经被直接处理的 pending 记录。

## 标签管理

公共材质库标签的管理 API：

```text
GET    /api/v1/admin/texture-library/tags
POST   /api/v1/admin/texture-library/tags
PATCH  /api/v1/admin/texture-library/tags/{tag_id}
DELETE /api/v1/admin/texture-library/tags/{tag_id}
```

## 常见问题

### 下架后用户还能穿这个材质吗

不能。下架会释放该材质的所有 profile 绑定，违规内容不应继续被穿戴。材质本身仍保留在所有者的 wardrobe 里，并能看到下架说明；重新提交审核通过后才能再次绑定。

### 打回和下架有什么区别

打回（`rejected`）针对一次还没发布的提交，审核意见会展示给所有者。下架针对已经 `published` 的材质：移出公共库、释放 profile 绑定，并留下下架说明。两者的后续路径一样——重新提交审核，通过后才能发布或绑定。

### 举报成立和直接下架有什么区别

对材质的效果一样：都下架并释放绑定。区别在举报队列：直接下架会把该材质现有 pending 举报自动标为 `accepted` 并复用下架备注；从举报队列成立举报则直接写处理备注。两条路都不会让举报队列残留已被处理的 pending 记录。

## 用户侧流程

玩家视角的提交流程和复制行为见[材质与衣柜](/players/textures/)。
