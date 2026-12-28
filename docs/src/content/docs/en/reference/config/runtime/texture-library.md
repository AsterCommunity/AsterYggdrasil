---
title: "Library and Preview"
description: "The runtime texture_library and texture_preview groups: the public library switch and review policy, and server-side preview rendering parameters."
---

Most deployments only decide two switches: whether the public library is on (`texture_library_enabled`) and whether publishing needs review (`texture_library_review_required`). The preview rendering parameters all have defaults and work untuned.

## Public texture library (texture_library group)

```text
texture_library_enabled
texture_library_review_required
```

`texture_library_enabled` is the library's master switch. When off, the library entry points, list, detail, copy and report flows should be hidden or disabled in the frontend, and the backend library APIs refuse the related requests.

`texture_library_review_required` decides whether publishing needs review:

- `true`: after a user submits a texture it enters `pending_review`; an admin must approve it before it appears in the library.
- `false`: a submitted texture becomes `published` right away.

Both settings reach the frontend through the public frontend config, driving the public entry points, footer links and user-side library actions. Never hard-code the switch in the frontend alone — the backend setting is the final authority.

For the admin review and report flows, see [Texture Library Administration](/en/admin/texture-library/); for the player-side flow, see [Textures and Wardrobe](/en/players/textures/).

## Texture preview rendering (texture_preview group)

Parameters for the server-side texture preview renderer. Common keys:

| Key | Default | Meaning |
| --- | --- | --- |
| `texture_preview_engine` | `skin-3d` | Render engine: `skin-3d` (isometric 3D front/back views) or `skin-2d` (flat face layout) |
| `texture_preview_profile` | `default` | 3D quality tier: `fast` / `default` / `quality` (supersampling 1/2/3) |
| `texture_preview_width` | `430` | Preview width (pixels) |
| `texture_preview_height` | `430` | Preview height (pixels) |
| `texture_preview_background` | `transparent` | Background: `transparent`/`none`, `white`, `black`, `#RRGGBB`, `#RRGGBBAA` |
| `texture_preview_show_outer_layer` | `true` | Whether the skin's second layer (hat layer) is rendered |
| `texture_preview_3d_scale` | `11.5` | 3D model scale |
| `texture_preview_3d_pitch` | `30` | 3D camera pitch (degrees) |
| `texture_preview_3d_front_yaw` | `-45` | 3D front-view yaw (degrees) |
| `texture_preview_3d_back_yaw` | `135` | 3D back-view yaw (degrees) |
| `texture_preview_3d_spacing` | `35` | Gap between the 3D front and back views |
| `texture_preview_3d_x_offset` / `texture_preview_3d_y_offset` | `0` / `-24` | 3D view group offset (pixels) |
| `texture_preview_3d_center_y` | `0.56` | 3D vertical-center anchor ratio |
| `texture_preview_3d_supersampling` | `2` | 3D supersampling factor (1–4); a stored non-default value overrides the quality tier's |
| `texture_preview_2d_padding` | `24` | 2D layout padding (pixels) |
| `texture_preview_2d_spacing` | `35` | Gap between the 2D front and back faces (pixels) |
