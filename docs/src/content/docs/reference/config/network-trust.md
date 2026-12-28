---
title: "网络信任"
description: "[network_trust] 声明信任的上游代理，决定哪些 X-Forwarded-* 头会被采信以还原真实客户端 IP。"
---

服务直接面向公网，这一节留空即可。只有挂在反向代理或 CDN 后面才需要填：把每一跳代理的地址列全，否则所有玩家会共享代理的 IP。

## [network_trust]

```toml
[network_trust]
trusted_proxies = []
```

| 选项 | 默认值 | 作用 |
| --- | --- | --- |
| `trusted_proxies` | `[]` | 信任的上游代理 IP 范围，每项是 CIDR（`10.0.0.0/8`、`2001:db8::/32`）或单个 IP（`192.0.2.1`、`::1`）。只有来自这些地址的 `X-Forwarded-For`/`X-Forwarded-Proto`/`X-Forwarded-Host` 会被采信，用于还原真实客户端 IP（限流、审计等按客户端 IP 的模块） |

服务直接面向公网时保持为空。在反向代理或 CDN 之后部署时，把每一跳代理的地址（本服务看到的对端地址，加上 CDN 公布的网段）都列进来，否则所有玩家会共享代理的 IP。空条目或格式错误的条目会在加载时拒绝整个配置。详见 [Docker 部署](/deploy/docker/)。
