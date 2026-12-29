---
title: "自定义前端配置"
description: "[frontend] 替换内嵌应用、选择落地页模式（builtin/dir/disabled/redirect）和落地页 CSP。"
---

站点按第一段路径拆分：`/app/**` 是玩家/管理应用，其余非 API 路径属于落地页。两侧都可以不重新编译地替换。不打算替换任何一侧，这一节整节跳过。

```toml
[frontend]
app_dir = ""
landing_mode = "builtin"
landing_dir = ""
landing_redirect_url = ""
landing_csp = ""
```

| 选项 | 默认值 | 作用 |
| --- | --- | --- |
| `app_dir` | 空（用编译进二进制的应用） | 替换 `/app/**` 下的内嵌应用；构建必须以 `/app/` 为公开 base path。相对值按配置文件目录解析 |
| `landing_mode` | `"builtin"` | `builtin`：`/` 由应用壳渲染内置首页。`dir`：从 `landing_dir` 提供部署方静态站点。`disabled`：无落地页，`/` 等路径跳到应用。`redirect`：落地页在外部站点 |
| `landing_dir` | 空 | `landing_mode = "dir"` 时必填；静态站点目录 |
| `landing_redirect_url` | 空 | `landing_mode = "redirect"` 时必填；必须是带 host 的绝对 `http(s)` URL |
| `landing_csp` | 空（用内置策略） | 落地目录或 redirect 桥接页的 `Content-Security-Policy` 响应头。仅 `dir`/`redirect` 模式允许设置，其他模式拒绝；不能包含控制字符（头是单行的） |

:::caution[旧目录兼容]
`frontend.app_dir` 未设置时，旧的工作目录 `./frontend-override` 还会被读取一次（带弃用警告）。该兼容自 v0.1.0-beta.4 起移除，请改用 `frontend.app_dir`。
:::

更多自定义方式见[自定义前端](/admin/custom-frontend/)。运行时后端端点覆盖（`asteryggdrasil-api-base-url`、`asteryggdrasil-root-base-url`）写在 app 的 HTML 里而不是 `config.toml`，见[运行时后端端点](/admin/custom-frontend/#运行时后端端点)。
