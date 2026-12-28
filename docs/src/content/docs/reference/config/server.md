---
title: "服务器与进程"
description: "[server] 监听地址、端口、工作进程和临时目录；[worker] 优雅关闭与后台任务的收尾预算。"
---

大多数部署只需要确认两件事：`host` 是不是要对外监听（默认 `127.0.0.1` 只听本机回环，放反向代理后面就够用）、`temp_dir` 所在盘的容量够不够。`workers` 和 `[worker]` 的关闭预算都有合理默认，一般不用动。

## [server]

```toml
[server]
host = "127.0.0.1"
port = 3000
workers = 0
temp_dir = ".tmp"
```

| 选项 | 默认值 | 作用 |
| --- | --- | --- |
| `host` | `"127.0.0.1"` | 监听地址。默认只听本机回环，新装实例不会暴露到所有网卡 |
| `port` | `3000` | 监听端口 |
| `workers` | `0` | HTTP 工作进程数；`0` 表示按 CPU 数量 |
| `temp_dir` | `".tmp"` | 上传等临时文件的暂存目录；相对值按实例根解析，默认落到 `<data>/.tmp` |

## [worker]

```toml
[worker]
drain_timeout_secs = 20
cancellation_timeout_secs = 5
```

| 选项 | 默认值 | 作用 |
| --- | --- | --- |
| `drain_timeout_secs` | `20` | 优雅关闭时，在途 HTTP 请求继续完成的预算 |
| `cancellation_timeout_secs` | `5` | 随后给后台任务的收尾预算；超时的任务被中止 |

两者之和不得超过 24 小时（86400 秒），否则拒绝启动。
