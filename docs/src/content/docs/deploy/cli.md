---
title: "运维 CLI"
description: "AsterYggdrasil 运维 CLI 参考：serve 启动角色、hash-password 离线生成密码哈希、version 构建信息和 database-migrate 跨数据库迁移。"
---

:::tip[这一篇覆盖什么]
这是 `aster_yggdrasil` 运维子命令的参考页：`serve`（启动角色）、`hash-password`（离线生成密码哈希）、`version`（构建信息）、`database-migrate`（跨数据库迁移）。按命令查，不必从头读。
**日常改配置优先走管理后台**；把操作纳入脚本、要换数据库后端、要确认部署的二进制身份，才需要这一篇。
:::

所有运维子命令都在同一个 `aster_yggdrasil` 可执行文件里：不带子命令直接运行是启动服务（所有角色）；带子命令时执行运维操作。用 `cargo run` 时传子命令要加 `--`，例如 `cargo run -- serve api`。

运行目录不是实例目录时，统一指定 `--config-file /srv/asteryggdrasil/data/config.toml` 或 `--data-dir /srv/asteryggdrasil/data`。

## 启动角色：`serve`

`aster_yggdrasil [serve [all|api|worker]]`。无参数或 `serve` 不带值时默认 `all`。

| 角色 | 职责 |
| --- | --- |
| `all`（默认） | 单进程同时服务产品 HTTP 流量并消费后台任务 |
| `api` | 只服务产品 HTTP 流量；后台任务留在队列里，由 worker 领取 |
| `worker` | 只消费后台任务；HTTP 仅暴露健康探针 |

- 运行多少个各角色进程由部署拓扑决定，没有配置字段替你选；单实例保持默认 `all` 即可。
- `api` 进程不领取任务，`worker` 进程只回答健康探针（`GET /health` 存活、`GET /health/ready` 就绪）。
- 就绪探针在进程完成启动装配前返回 503；优雅关闭开始后，存活探活仍返回 200，就绪探针转为 503，让编排器把 draining 进程摘出轮转。
- 多实例与 cluster profile 的边界见[部署总览](/deploy/)的"多实例边界"一节。

## 脚本中的输出与退出码

- 命令结果写 stdout；错误、交互提示和迁移进度写 stderr。重定向 stdout 不会关闭 stderr 上的提示，自动化写入仍须显式确认。
- `database-migrate` 支持 `--output-format auto|json|pretty-json|human`：`auto`（默认）在交互终端上是 `human`，重定向时是 `json`。
- JSON 成功输出是 `{"ok":true,"data":{…}}`，失败是 `{"ok":false,"error":{"code":"…","message":"…"}}`。
- 退出码：`0` 成功；`1` 失败（包括非交互终端缺少 `--yes` 被拒绝）；`130` 用户取消（确认提示上 Ctrl+C / Esc）。
- 终端配色遵循 `NO_COLOR`、`CLICOLOR_FORCE` 和 `TERM=dumb`。

## 命令速查

| 你要做什么 | 用哪个命令 | 什么时候用 |
| --- | --- | --- |
| 启动服务（全部/仅 API/仅 worker） | `serve [all\|api\|worker]` | 部署、分离 API 与后台任务 |
| 离线生成 Argon2id 密码哈希 | `hash-password` | 配置 metrics Basic 认证的 `password_hash` |
| 查看构建身份 | `version [--json]` | 确认部署的二进制版本、revision 和 feature |
| SQLite / PostgreSQL / MySQL 之间迁移数据 | `database-migrate` | 换数据库后端或迁移演练 |

:::caution[写操作先备份]
`database-migrate` 会写目标数据库。正式环境先备份源库，确认目标库是空的专用库，再执行写入。
:::

## 配置文件定位

两个全局参数互斥，可以放在子命令之前或之后：

| 参数 | 环境变量 | 作用 |
| --- | --- | --- |
| `--config-file <PATH>` | `ASTER_CLI_CONFIG_FILE` | 直接指定配置文件路径 |
| `--data-dir <PATH>` | `ASTER_CLI_DATA_DIR` | 指定实例目录，配置取 `<dir>/data/config.toml` |

- 都不给时，使用当前工作目录下的 `data/config.toml`；相对路径按当前工作目录解析。
- `serve`（含无子命令启动）在文件不存在时按默认模板生成 `data/config.toml` 并写入生成的密钥；运维子命令只读取现有实例，配置文件不存在会直接报错，不会创建。
- 相对路径值（`temp_dir`、`local_root`、SQLite URL）按配置文件所在目录解析；配置文件位于名为 `data` 的目录时，实例根目录是其父目录。

## Feature 门控

Cargo 默认 feature 是 `server` + `operations-cli`：

- `serve`、`version`、无子命令启动：任何构建都可用。
- `hash-password`：管道输入任何构建都可用；交互终端的掩码输入需要 `operations-cli`。
- `database-migrate`：需要 `operations-cli`（默认构建包含）。

仅服务构建用 `cargo build --no-default-features --features server`；该形态下 `database-migrate` 不可用，`hash-password` 只能通过管道输入。

## 用环境变量代替常用参数

运维脚本可用 `ASTER_CLI_*` 为对应参数提供默认值；显式命令行参数优先于环境变量。

| 环境变量 | 对应参数 | 适用命令 |
| --- | --- | --- |
| `ASTER_CLI_CONFIG_FILE` | `--config-file` | 服务启动、所有命令 |
| `ASTER_CLI_DATA_DIR` | `--data-dir` | 服务启动、所有命令 |
| `ASTER_CLI_SOURCE_DATABASE_URL` | `database-migrate --source-database-url` | `database-migrate` |
| `ASTER_CLI_TARGET_DATABASE_URL` | `database-migrate --target-database-url` | `database-migrate` |
| `ASTER_CLI_MASTER_KEY` | `database-migrate --master-key` | `database-migrate` |
| `ASTER_CLI_DRY_RUN` | `database-migrate --dry-run` | `database-migrate` |
| `ASTER_CLI_VERIFY_ONLY` | `database-migrate --verify-only` | `database-migrate` |
| `ASTER_CLI_YES` | `database-migrate --yes` | `database-migrate` |

数据库迁移还有两个调参变量：

- `ASTER_CLI_PROGRESS=1`：stderr 不是终端时也输出迁移进度。
- `ASTER_CLI_COPY_BATCH_SIZE`：复制批次大小（默认 200）。

:::tip[服务配置和 CLI 参数是两套 ENV]
`ASTER__*`（如 `ASTER__DATABASE__URL`、`ASTER__SERVER__HOST`、`ASTER__SECRETS__MASTER_KEY`）是服务静态配置覆盖，作用于 `config.toml` 的读取。`ASTER_CLI_*` 只提供 CLI 参数默认值，不改变服务配置。同一个 shell 里既启动服务又跑命令时，把两类变量分开管理，排查会轻松很多。
:::

## 查看构建信息：`version`

```bash
aster_yggdrasil version
aster_yggdrasil version --json
```

文本输出包含产品名与版本、git revision（附 `dirty` 标记）、target 三元组、构建 profile、编译进来的 feature 和构建时间。`--json` 输出同一信息的 JSON 对象（字段：`product`、`version`、`revision`、`dirty`、`target`、`profile`、`features`、`build_time`）。升级或回滚后，先用它确认实际运行的二进制。

## 离线生成密码哈希：`hash-password`

```bash
printf '%s' "$PW" | aster_yggdrasil hash-password
```

- 输出是单行 Argon2id PHC verifier，写到 stdout；提示与错误写 stderr。
- 交互终端（需要 `operations-cli`）中输入被掩码，输错可重试。
- 管道输入读到 EOF，去掉末尾一个换行符；要求 1–4096 字节的合法 UTF-8，不含控制字符，超长或含控制字符的输入会被拒绝而不是截断。
- 命令不读取实例配置、不初始化日志和数据库，可以在跑不动服务的机器上执行。
- 交互输入中取消：stderr 输出 `Canceled.`，退出码 `130`。

输出格式与 `[observability.prometheus.basic_auth]` 的 `password_hash` 兼容（同为 Argon2id PHC verifier），生成后可直接粘贴进配置。**粘贴的是哈希，不是密码本身**；`username` 字段仍填明文用户名。

## 跨数据库迁移：`database-migrate`

这个命令是给"换数据库后端"用的。
它不是日常启动时的自动 schema 迁移，而是把现有实例的数据库数据整体复制到另一个 SQLite / PostgreSQL / MySQL 实例，并自动把目标 schema 补到当前版本。升级旧实例时，先用当前版本启动一次完成 schema 迁移，再执行复制，完整操作规范见[部署总览](/deploy/#离线数据库迁移)。

最常见的场景：

- SQLite 迁到 PostgreSQL 或 MySQL
- PostgreSQL 和 MySQL 之间做后端切换
- 迁移演练

推荐顺序：

1. 先跑一次 `--dry-run` 预览
2. 用 `--yes` 正式执行写入
3. 用 `--verify-only` 做只读复核
4. 报告里 `ready_to_cutover = true` 且核对结果后，再切换部署配置

参数一览：

| 参数 | 环境变量 | 说明 |
| --- | --- | --- |
| `--source-database-url <URL>` | `ASTER_CLI_SOURCE_DATABASE_URL` | 必填。源库连接地址 |
| `--target-database-url <URL>` | `ASTER_CLI_TARGET_DATABASE_URL` | 必填。目标库连接地址，apply 会初始化并写入 |
| `--master-key <KEY>` | `ASTER_CLI_MASTER_KEY` | 必填。实例的 `secrets.master_key`：目标 schema 迁移用它密封暂存密钥，之后服务目标库的实例必须用同一个密钥 |
| `--dry-run` | `ASTER_CLI_DRY_RUN` | 只读预览：复制计划与校验结果，不写任何数据 |
| `--verify-only` | `ASTER_CLI_VERIFY_ONLY` | 只读校验已复制目标库，与 `--dry-run` 互斥 |
| `--yes` | `ASTER_CLI_YES` | 跳过交互确认，自动化必须显式传入 |
| `--output-format <FMT>` | — | `auto`（默认）/ `json` / `pretty-json` / `human` |

模式与确认语义：

- 默认是写入模式（apply）。`--dry-run` 与 `--verify-only` 是只读模式，两者不能同时使用；源和目标也不能是同一个端点。
- apply 在交互终端上会先要求确认（默认否）；非交互终端没有 `--yes` 时，命令在写入前直接失败。`--yes` 只跳过确认，不跳过参数校验和其他安全检查。
- 源库必须已完成当前构建的全部 schema migration，有待执行迁移会直接拒绝；目标库必须为空。
- `--master-key` 是示例值、带首尾空白或格式不合法时，在连接任何数据库之前就被拒绝，错误不回显密钥。

报告与结果：

- JSON 报告的核心字段：`mode`、`ready_to_cutover`、`source` / `target`（含 backend 与待执行迁移）、`stages`、`tables`、`verification`、`totals`、`resume`。只有 `ready_to_cutover = true` 才达到可切换状态。
- 中断后用相同连接地址重跑会从目标库 checkpoint 恢复；`--verify-only` 用于复核一个"可能已提交但确认响应丢失"的 apply。
- 该命令只迁移数据库；材质对象不移动，`storage_key` 原样保留。MySQL 版本要求、PgBouncer 限制、SQLite 锁文件等边界条件见[部署总览](/deploy/#离线数据库迁移)。

验证码字体以外的常见坑都在部署总览里；从旧版升级前还要按[升级到 beta.3](/deploy/upgrade/) 检查密钥与设置范围。

## 什么时候优先看这页

- 要把启动、密码哈希或迁移动作纳入脚本
- 准备从 SQLite 切到 PostgreSQL / MySQL，或先做迁移演练
- 升级或回滚后，确认实际运行的二进制身份
- 配置 metrics Basic 认证，需要离线生成 Argon2id 哈希
