---
title: "Rate Limiting"
description: "[rate_limit] four tiers (auth, yggdrasil_auth, public, api) and the Redis eviction policy."
---

Rate limiting is on by default and all four tiers ship with defaults; most deployments leave this section alone. The one entry worth a look is `redis_eviction`: on the Redis backend it demands, by default, that Redis must not evict rate-limit buckets.

## [rate_limit]

```toml
[rate_limit]
enabled = true

[rate_limit.auth]
seconds_per_request = 2
burst_size = 5
```

| Option | Default | Meaning |
| --- | --- | --- |
| `enabled` | `true` | Rate-limit master switch, on by default to protect the auth endpoints |
| `redis_eviction` | `"require_no_eviction"` | Policy when Redis might evict keys, see below |
| `[rate_limit.auth]` | 2 s/request, burst 5 | Site credential and auth-flow endpoints (login, registration, password/email flows, passkey sign-in, external auth flows), per client IP; also the per-username attempt bucket — every password attempt from the site or a launcher draws from it |
| `[rate_limit.yggdrasil_auth]` | 1 s/request, burst 20 | Launcher password endpoints (Yggdrasil `authenticate` and `signout`), per client IP. Looser than `auth`: players behind one address add accounts in launchers together. Yggdrasil `refresh`/`validate`/`invalidate` are exempt |
| `[rate_limit.public]` | 1 s/request, burst 30 | Anonymous public reads: library browsing, frontend bootstrap config, session check, captcha and external auth provider discovery. Launcher and game-server protocol traffic and texture previews are exempt |
| `[rate_limit.api]` | 1 s/request, burst 120 | Signed-in site APIs (account, profiles, wardrobe, profile and session management) and admin APIs; Yggdrasil texture upload/delete APIs get their own bucket |

When a tier sets only one field, the other keeps that tier's own default (e.g. `[rate_limit.auth]` with only `seconds_per_request = 1` still has burst 5). The thresholds are GCRA: `burst_size` requests are allowed before the bucket fills, then one request per `seconds_per_request`. Both `seconds_per_request` and `burst_size` must be positive.

`redis_eviction` controls what the shared limiter requires of Redis eviction:

- `require_no_eviction` (default): startup checks Redis `maxmemory`/`maxmemory-policy` and refuses to start when buckets could be evicted (or the fields cannot be read).
- `accept_eviction_risk`: start regardless of eviction settings; under memory pressure Redis may drop buckets, an evicted bucket can admit up to `burst_size` extra requests, and startup logs a warning.

With the memory cache backend this option has no effect (each instance counts independently).
