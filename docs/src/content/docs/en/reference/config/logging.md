---
title: "Logging"
description: "[logging] global level, per-module targets, and console/file outputs with rotation and retention."
---

The default is a single text console output. Most deployments do one of two things here: adjust the global level, or add a file output to persist logs.

## [logging]

```toml
[logging]
level = "info"
targets = { aster_forge_db = "warn" }

[[logging.outputs]]
kind = "console"
format = "text"
```

| Option | Default | Meaning |
| --- | --- | --- |
| `level` | `"info"` | Log level for targets not listed in `targets`: `trace` / `debug` / `info` / `warn` / `error` |
| `targets` | empty | Per-module-path levels (e.g. `aster_forge_db`, `sqlx::query`); a target matches itself and everything below it, longest match wins |
| `outputs` | one text console output | Where events go, see below |

Each entry of `outputs` is declared with a `[[logging.outputs]]` array-of-tables; `kind` is `console` or `file` (at most one of each):

```toml
[[logging.outputs]]
kind = "file"
path = "logs/aster.log"
format = "json"
rotation = "daily"
retention = 7
```

| file output option | Default | Meaning |
| --- | --- | --- |
| `path` | required | Log file path; the directory is created if missing. On rotation the date goes between the file body and the extension (`logs/aster.2026-12-06.log`) |
| `format` | `"text"` | `text` or `json` |
| `rotation` | `"daily"` | `never` / `hourly` / `daily` |
| `retention` | `5` | Historical files kept on rotation; only allowed when `rotation` is not `never` |

Validation rules: `outputs` must not be empty; each `kind` may appear once; `path` must end in a valid file name; `retention` may only be set on rotating outputs; `targets` keys must be module paths. Legacy top-level keys (`format`, `file`, `enable_rotation`, `max_backups`) are rewritten into the `outputs` form automatically at startup (the original file is backed up and rewritten); legacy keys set through environment variables refuse to start.
