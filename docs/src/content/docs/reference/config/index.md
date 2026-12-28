---
title: "配置参考"
description: "AsterYggdrasil 的配置分成静态配置（config.toml）和运行时配置（system_config）。本页是两类配置的心智模型与字段页索引。"
---

改配置前先分清你要动哪一边，两边的心智模型完全不同：

- 静态配置在 `data/config.toml`，决定服务怎么启动：部署形态、监听地址、数据库、缓存、对象存储、日志、限流等。改完要重启进程。
- 运行时配置在 `system_config` 表，是服务启动后通过管理端调整的全站规则：Yggdrasil 策略、公开 URL、上传开关、token 策略和签名 key。保存即生效（热更），不用重启。

## 两类配置去哪改

| 你想做什么 | 去哪里 |
| --- | --- |
| 改监听地址、数据库、缓存、对象存储、日志、限流、部署形态 | 静态配置各节（本分区） |
| 接 Prometheus 抓取或 OTLP 上报 | [可观测性](/reference/config/observability/) |
| 配公开站点地址、Yggdrasil URL、skinDomains、签名密钥 | [Yggdrasil 协议](/reference/config/runtime/yggdrasil/) |
| 配注册、登录、验证码、邮箱策略 | [认证与会话](/reference/config/runtime/auth/) |
| 配 SMTP 和邮件模板 | [邮件](/reference/config/runtime/mail/)（也可在管理后台"邮件"页操作） |
| 配 S3/MinIO 桶和公开读 CORS | [对象存储](/admin/object-storage/) |
| 自定义前端或落地页 | [自定义前端配置](/reference/config/frontend/)与[自定义前端](/admin/custom-frontend/) |
| 多实例部署共享状态 | [部署形态](/reference/config/deployment/)与[Docker 部署](/deploy/docker/) |

判断规则很简单：服务启动前就必须知道的东西写 `config.toml`；服务已经能打开后才调整的规则走管理后台或 Admin Config API。拿不准时想一下"这个值在进程不存在时是否也要成立"。

## 配置文件

首次启动时，如果当前工作目录里没有 `data/config.toml`，会自动生成一份默认配置，并把两个自动生成的密钥写回文件：`auth.jwt_secret` 和 `secrets.master_key`。

配置优先级：

```text
ASTER__ 环境变量  >  config.toml  >  内置默认值
```

- 环境变量命名规则是 `ASTER__<段>__<键>`，嵌套段继续用双下划线连接，例如 `ASTER__OBSERVABILITY__PROMETHEUS__ENABLED`。值会按 TOML 标量解析（`true`/数字），其余按字符串读取。
- 没有其他配置渠道：`.env` 文件加载已移除，不要使用。`ASTER_CLI_*`（如 `ASTER_CLI_CONFIG_FILE`、`ASTER_CLI_DATA_DIR`、`ASTER_CLI_MASTER_KEY`）是运维 CLI 自己的输入参数，不属于服务配置。
- `--config-file` 直接指定配置文件，`--data-dir` 指定实例数据目录（取其中的 `config.toml`），两者互斥。

相对路径（`server.temp_dir`、`object_storage.local_root`、`frontend.app_dir`、`frontend.landing_dir`、SQLite URL 的文件部分）按配置文件所在目录解析；解析结果不能逃出实例根目录，否则拒绝启动。`data/config.toml` 的实例根是 `data/` 的上级目录。

## 静态配置

每一段都有默认值，`config.toml` 只写要覆盖的项即可，空文件也能启动。未知段或未知键会拒绝启动，拼写错误不会被静默忽略。

旧版本写出的配置键在启动时自动迁移并重写文件（原文件备份为 `config.toml.bak-*`），例如旧版 `[logging]` 顶层键和已移除的 `[config_sync].topic`；但通过环境变量（`ASTER__*`）设置的废弃键会拒绝启动，需要取消设置。迁移清单见 `src/config/loader/migrations.rs`。

最小示例：

```toml
[server]
host = "127.0.0.1"
port = 3000

[database]
url = "sqlite://asteryggdrasil.db?mode=rwc"

[cache]
backend = "memory"
```

静态段索引（每段一张字段表，改哪段进哪页）：

| 段 | 页面 |
| --- | --- |
| `[deployment]`、`[config_sync]` | [部署形态与配置同步](/reference/config/deployment/) |
| `[server]`、`[worker]` | [服务器与进程](/reference/config/server/) |
| `[database]` | [数据库](/reference/config/database/) |
| `[auth]`、`[secrets]` | [认证密钥与主密钥](/reference/config/auth/) |
| `[cache]` | [缓存](/reference/config/cache/) |
| `[object_storage]` | [对象存储](/reference/config/object-storage/) |
| `[logging]` | [日志](/reference/config/logging/) |
| `[observability]` | [可观测性](/reference/config/observability/) |
| `[network_trust]` | [网络信任](/reference/config/network-trust/) |
| `[rate_limit]` | [访问限流](/reference/config/rate-limit/) |
| `[frontend]` | [自定义前端配置](/reference/config/frontend/) |

## 运行时配置

运行时配置按组管理，通过 Admin Config API 修改，保存即生效（热更）。字段索引见[运行时配置总览](/reference/config/runtime/)。
