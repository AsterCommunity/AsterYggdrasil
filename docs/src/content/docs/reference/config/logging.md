---
title: "日志"
description: "[logging] 的全局级别、模块 targets 和 console/file 输出配置，含轮转与保留。"
---

默认只有一个 text 控制台输出。大多数部署在这里只做两件事：调全局级别，或者加一个 file 输出把日志落盘。

## [logging]

```toml
[logging]
level = "info"
targets = { aster_forge_db = "warn" }

[[logging.outputs]]
kind = "console"
format = "text"
```

| 选项 | 默认值 | 作用 |
| --- | --- | --- |
| `level` | `"info"` | 未在 `targets` 中列出的目标的日志级别：`trace` / `debug` / `info` / `warn` / `error` |
| `targets` | 空 | 按模块路径设置级别（如 `aster_forge_db`、`sqlx::query`）；目标匹配自身及其下所有模块，最长匹配优先 |
| `outputs` | 一个 text 控制台输出 | 事件去向，见下 |

`outputs` 每项用 `[[logging.outputs]]` 数组表声明，`kind` 可选 `console` 或 `file`（同一 `kind` 最多一个）：

```toml
[[logging.outputs]]
kind = "file"
path = "logs/aster.log"
format = "json"
rotation = "daily"
retention = 7
```

| file 输出选项 | 默认值 | 作用 |
| --- | --- | --- |
| `path` | 必填 | 日志文件路径；目录不存在时自动创建。轮转时日期插在文件名主体和扩展名之间（`logs/aster.2026-12-06.log`） |
| `format` | `"text"` | `text` 或 `json` |
| `rotation` | `"daily"` | `never` / `hourly` / `daily` |
| `retention` | `5` | 轮转时保留的历史文件数；仅 `rotation` 非 `never` 时允许设置 |

校验规则：`outputs` 不能为空；每个 `kind` 只能出现一次；`path` 必须以合法文件名结尾；`retention` 只能配在轮转输出上；`targets` 的键必须是模块路径。旧版顶层键（`format`、`file`、`enable_rotation`、`max_backups`）会在启动时自动改写成 `outputs` 形式（原文件备份后重写）；环境变量形式的旧键会拒绝启动。
