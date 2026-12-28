---
title: "缓存"
description: "[cache] 选择 memory 或 Redis 后端；限流的 GCRA 桶也放在这里。"
---

默认 `memory` 后端单机直接用。只有多实例要共享缓存或限流配额时才切 `redis` 并填 `endpoint`。

## [cache]

```toml
[cache]
backend = "memory"
endpoint = ""
default_ttl = 3600
```

| 选项 | 默认值 | 作用 |
| --- | --- | --- |
| `backend` | `"memory"` | `memory` 或 `redis`（大小写不敏感） |
| `endpoint` | 空 | Redis 连接 URL；`backend = "redis"` 时必填，URL 中的 database 编号用于隔离 |
| `default_ttl` | `3600` | 未显式指定 TTL 的缓存条目的默认存活秒数 |

限流的 GCRA 桶也放这里：Redis 后端时所有实例共享同一个限流配额，memory 后端时每个实例独立计数。
