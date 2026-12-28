---
title: "Database"
description: "[database] connection URL, pool size and startup retries; supports SQLite, PostgreSQL and MySQL 8.0.19+."
---

Most deployments can skip this page: omitting `url` means the instance's own SQLite file. When connecting PostgreSQL/MySQL, confirming the `url` scheme and `pool_size` is enough.

## [database]

```toml
[database]
url = "sqlite://asteryggdrasil.db?mode=rwc"
pool_size = 10
retry_count = 3
```

| Option | Default | Meaning |
| --- | --- | --- |
| `url` | omitted = the instance's own SQLite file | Database connection URL: `sqlite://`, `postgres://` (or `postgresql://`), `mysql://`; unsupported schemes or backends that were not compiled in refuse to start |
| `pool_size` | `10` | Connection pool size (non-SQLite connections and the SQLite reader pool) |
| `retry_count` | `3` | Connection attempts at startup |

Credentials can also use the structured form, keeping raw credentials out of debug output:

```toml
[database]
url = { base_url = "postgres://db:5432/asteryggdrasil", username = "RAW_USERNAME", password = "RAW_PASSWORD" }
```

Version requirements (MySQL minimum 8.0.19, no MariaDB/TiDB) and selection advice are in [Choose a Deployment](/en/start/choose-deployment/#database-support).
