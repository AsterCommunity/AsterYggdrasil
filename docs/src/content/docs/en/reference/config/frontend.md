---
title: "Frontend Config"
description: "[frontend] replaces the embedded app, picks a landing mode (builtin/dir/disabled/redirect), and sets the landing CSP."
---

The site splits by first path segment: `/app/**` is the player/admin app, and every other non-API path belongs to the landing side. Both can be replaced without recompiling. If you are not replacing either side, skip this section entirely.

```toml
[frontend]
app_dir = ""
landing_mode = "builtin"
landing_dir = ""
landing_redirect_url = ""
landing_csp = ""
```

| Option | Default | Meaning |
| --- | --- | --- |
| `app_dir` | empty (uses the app embedded in the binary) | Replaces the embedded app under `/app/**`; the build must use `/app/` as its public base path. Relative values resolve against the config file's directory |
| `landing_mode` | `"builtin"` | `builtin`: `/` renders the built-in home through the app shell. `dir`: serves the deployer's static site from `landing_dir`. `disabled`: no landing page, `/` and friends jump to the app. `redirect`: the landing page lives on an external site |
| `landing_dir` | empty | Required when `landing_mode = "dir"`; the static site directory |
| `landing_redirect_url` | empty | Required when `landing_mode = "redirect"`; must be an absolute `http(s)` URL with a host |
| `landing_csp` | empty (built-in policy) | The `Content-Security-Policy` response header for the landing directory or redirect bridge page. Only allowed in `dir`/`redirect` modes, refused otherwise; control characters are rejected (the header is a single line) |

:::caution[Legacy directory]
When `frontend.app_dir` is unset, the old working-directory path `./frontend-override` is still read once (with a deprecation warning). That compatibility is removed in v0.1.0-beta.4; use `frontend.app_dir`.
:::

For the full customization walkthrough, see [Custom Frontend](/en/admin/custom-frontend/). Runtime backend endpoint overrides (`asteryggdrasil-api-base-url`, `asteryggdrasil-root-base-url`) live in the app HTML rather than `config.toml`; see [Runtime backend endpoints](/en/admin/custom-frontend/#runtime-backend-endpoints).
