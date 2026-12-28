---
title: "Cache"
description: "[cache] picks the memory or Redis backend; the rate limiter's GCRA buckets also live here."
---

## [cache]

```toml
[cache]
backend = "memory"
endpoint = ""
default_ttl = 3600
```

| Option | Default | Meaning |
| --- | --- | --- |
| `backend` | `"memory"` | `memory` or `redis` (case-insensitive) |
| `endpoint` | empty | Redis connection URL; required when `backend = "redis"`. The database number in the URL isolates keyspace |
| `default_ttl` | `3600` | Default lifetime in seconds for cache entries without an explicit TTL |

The rate limiter's GCRA buckets also live here: on the Redis backend every instance shares one rate-limit budget; on memory each instance counts independently.
