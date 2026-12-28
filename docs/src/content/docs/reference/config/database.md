---
title: "数据库"
description: "[database] 连接 URL、连接池和启动重试；支持 SQLite、PostgreSQL 和 MySQL 8.0.19+。"
---

大多数部署不用打开这页：省略 `url` 就是实例自己的 SQLite 文件。要接 PostgreSQL/MySQL 时，确认 `url` 的 scheme 和 `pool_size` 就够了。

## [database]

```toml
[database]
url = "sqlite://asteryggdrasil.db?mode=rwc"
pool_size = 10
retry_count = 3
```

| 选项 | 默认值 | 作用 |
| --- | --- | --- |
| `url` | 省略 = 实例自己的 SQLite 文件 | 数据库连接 URL：`sqlite://`、`postgres://`（或 `postgresql://`）、`mysql://`；不支持的 scheme 或未编译的后端拒绝启动 |
| `pool_size` | `10` | 连接池大小（非 SQLite 连接与 SQLite reader 池） |
| `retry_count` | `3` | 启动时建立连接的重试次数 |

凭据也可以用结构化形式，让原始凭据不进 debug 输出：

```toml
[database]
url = { base_url = "postgres://db:5432/asteryggdrasil", username = "RAW_USERNAME", password = "RAW_PASSWORD" }
```

数据库版本要求（MySQL 最低 8.0.19、MariaDB/TiDB 不支持）与选型建议见[部署方式选择](/start/choose-deployment/#数据库选择)。
