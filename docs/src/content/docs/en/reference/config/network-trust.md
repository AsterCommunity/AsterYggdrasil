---
title: "Network Trust"
description: "[network_trust] declares trusted upstream proxies, deciding which X-Forwarded-* headers are honored to recover the real client IP."
---

If the service faces the internet directly, leave this section empty. It only needs filling when the service sits behind a reverse proxy or CDN: list every hop's address, or every player will share the proxy's IP.

## [network_trust]

```toml
[network_trust]
trusted_proxies = []
```

| Option | Default | Meaning |
| --- | --- | --- |
| `trusted_proxies` | `[]` | Trusted upstream proxy IP ranges; each entry is a CIDR (`10.0.0.0/8`, `2001:db8::/32`) or a single IP (`192.0.2.1`, `::1`). Only `X-Forwarded-For`/`X-Forwarded-Proto`/`X-Forwarded-Host` headers arriving from these addresses are honored, used to recover the real client IP (rate limiting, audit, and every other client-IP-based module) |

Keep it empty when the service faces the internet directly. Behind a reverse proxy or CDN, list every hop's address (the peer address this service sees, plus the CDN's published ranges); otherwise every player shares the proxy's IP. Empty entries or malformed entries refuse the whole config at load. See [Docker Deployment](/en/deploy/docker/).
