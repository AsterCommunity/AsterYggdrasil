---
title: "材质库与预览"
description: "运行时配置的 texture_library 与 texture_preview 组：公共材质库开关与审核，以及服务端预览渲染参数。"
---

大多数部署只需要决定两个开关：公共库开不开（`texture_library_enabled`）、发布要不要审核（`texture_library_review_required`）。预览渲染参数全部有默认值，不调也能用。

## 公共材质库（texture_library 组）

```text
texture_library_enabled
texture_library_review_required
```

`texture_library_enabled` 控制公共材质库总开关。关闭后，公共材质库入口、列表、详情、复制和举报流程都应被前端隐藏或禁用；后端公共材质库接口也会拒绝相关业务请求。

`texture_library_review_required` 控制发布是否需要审核：

- `true`: 用户提交公开材质后进入 `pending_review`，需要管理员审核通过才会出现在公共库。
- `false`: 用户提交公开材质后直接进入 `published`。

这两个配置会通过 public frontend config 返回给前端，用于控制公共入口、Footer 链接和用户侧材质库操作。不要只在前端写死开关，后端配置仍然是最终判断依据。

审核与举报的管理流程见[公共材质库管理](/admin/texture-library/)，玩家侧使用见[材质与衣柜](/players/textures/)。

## 材质预览渲染（texture_preview 组）

服务端渲染材质预览的参数。常用键：

| 键 | 默认值 | 作用 |
| --- | --- | --- |
| `texture_preview_engine` | `skin-3d` | 渲染引擎：`skin-3d`（等距 3D 前后视图）或 `skin-2d`（平面脸型排布） |
| `texture_preview_profile` | `default` | 3D 质量档：`fast` / `default` / `quality`（超采样 1/2/3） |
| `texture_preview_width` | `430` | 预览图宽度（像素） |
| `texture_preview_height` | `430` | 预览图高度（像素） |
| `texture_preview_background` | `transparent` | 背景：`transparent`/`none`、`white`、`black`、`#RRGGBB`、`#RRGGBBAA` |
| `texture_preview_show_outer_layer` | `true` | 是否渲染皮肤第二层（帽层） |
| `texture_preview_3d_scale` | `11.5` | 3D 模型缩放 |
| `texture_preview_3d_pitch` | `30` | 3D 相机俯仰角（度） |
| `texture_preview_3d_front_yaw` | `-45` | 3D 正面偏航角（度） |
| `texture_preview_3d_back_yaw` | `135` | 3D 背面偏航角（度） |
| `texture_preview_3d_spacing` | `35` | 3D 前后视图间距 |
| `texture_preview_3d_x_offset` / `texture_preview_3d_y_offset` | `0` / `-24` | 3D 视图组偏移（像素） |
| `texture_preview_3d_center_y` | `0.56` | 3D 垂直居中锚点比例 |
| `texture_preview_3d_supersampling` | `2` | 3D 超采样倍数（1–4）；存了非默认值时覆盖质量档的值 |
| `texture_preview_2d_padding` | `24` | 2D 布局内边距（像素） |
| `texture_preview_2d_spacing` | `35` | 2D 前后脸间距（像素） |
