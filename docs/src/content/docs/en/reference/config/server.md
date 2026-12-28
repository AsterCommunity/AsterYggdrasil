---
title: "Server and Processes"
description: "[server] listen address, port, workers and temp dir; [worker] graceful-drain and task-cancellation budgets."
---

## [server]

```toml
[server]
host = "127.0.0.1"
port = 3000
workers = 0
temp_dir = ".tmp"
```

| Option | Default | Meaning |
| --- | --- | --- |
| `host` | `"127.0.0.1"` | Listen address. The default binds loopback only, so a fresh instance is not exposed on every interface |
| `port` | `3000` | Listen port |
| `workers` | `0` | Number of HTTP workers; `0` means one per CPU |
| `temp_dir` | `".tmp"` | Staging directory for uploads and other temp files; relative values resolve against the instance root, landing in `<data>/.tmp` by default |

## [worker]

```toml
[worker]
drain_timeout_secs = 20
cancellation_timeout_secs = 5
```

| Option | Default | Meaning |
| --- | --- | --- |
| `drain_timeout_secs` | `20` | During graceful shutdown, the budget for in-flight HTTP requests to finish |
| `cancellation_timeout_secs` | `5` | The follow-up budget for background tasks to wrap up; tasks that exceed it are aborted |

Their sum must not exceed 24 hours (86400 seconds), or startup refuses.
