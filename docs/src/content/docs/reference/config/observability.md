---
title: "可观测性"
description: "AsterYggdrasil 的 Prometheus 抓取与 OTLP 上报配置，包括 feature 门控和 Basic 认证。"
---

AsterYggdrasil 支持两种 metrics 出口，相互独立、可以同时启用：

- **Prometheus**（pull）：服务在 `/health/metrics` 暴露抓取端点，由 Prometheus 服务器来拉。
- **OTLP metrics**（push）：服务按固定间隔把 metrics 通过 OTLP HTTP 推给 collector。

两者都由 `[observability]` 静态配置段控制，修改后需要重启。不接监控就整页不用读；要接的话先看下面的 feature 门控——配置写了、构建没编译对应 feature，该段会被整体忽略，只在启动日志里留一条 warn。

## feature 门控

两个 exporter 分别由构建 feature 决定是否存在：

| feature | 提供的能力 |
| --- | --- |
| （默认构建） | 都没有 |
| `--features metrics` | Prometheus exporter 及其 Basic 认证 |
| `--features otlp-metrics` | OTLP exporter |
| `--features full` | 全部能力（含 metrics 与 otlp-metrics） |

关键语义：**配置不会逼构建编译它没有的 exporter**。加载配置时，本构建未编译的 exporter 段会被整体归零忽略——一份为 `full` 构建写的配置文件，拿到默认构建上不会启动失败，只是对应的段不生效。但如果某个构建显式编译了对应 feature，配置里 `enabled = true` 的段会照常启用。归零发生时启动日志会留一条 `warn`（exporter 已配置但构建缺少对应 feature）——这是部署上发现“配置写了、指标没生效”的唯一线索。默认镜像不带这两个 feature：`-metrics` 镜像变体只补 Prometheus，OTLP 需要含 `otlp-metrics` 的自行构建。

## 基础段

```toml
[observability]
# Replaces ASTER_DEPLOYMENT_ENVIRONMENT; override with ASTER__OBSERVABILITY__ENVIRONMENT.
environment = "production"

[observability.prometheus]
# Requires --features metrics. Scrape /health/metrics on the service listener.
# Restrict access to the scrape path with a reverse proxy or a private network.
enabled = false

[observability.otlp_metrics]
# Requires --features otlp-metrics. Use the complete OTLP HTTP metrics URL.
enabled = false
endpoint = "http://127.0.0.1:4318/v1/metrics"
interval_seconds = 60
timeout_seconds = 5

[observability.otlp_metrics.headers]
# Optional HTTP headers, such as Authorization. Use HTTPS with credentials.
```

| 选项 | 默认值 | 作用 |
| --- | --- | --- |
| `environment` | `"production"` | 部署环境标识，随 metrics 资源一起上报（用于区分 staging/production 等） |
| `[observability.prometheus]` | `enabled = false` | Prometheus exporter 开关 |
| `[observability.otlp_metrics]` | `enabled = false` | OTLP exporter 开关及推送参数 |

`environment` 只在至少一个 exporter 实际启用时校验：非空、去首尾空白后非空、最多 128 字节、不含控制字符。所有 exporter 都关闭时，这里的值不校验、不阻止启动。

## Prometheus

```toml
[observability.prometheus]
enabled = true
```

启用后（`--features metrics` 构建），服务在自己的 HTTP 监听上暴露：

```text
GET /health/metrics
```

和 `/health`、`/health/ready` 一样走服务监听端口，不需要单独端口。该路径不做浏览器会话认证——把它当作基础设施端点对待。官方 Grafana dashboard、Prometheus 抓取配置和最小 Docker Compose 示例见[监控](/ops/monitoring/)。

### 保护抓取路径

scrape 端点默认只受网络边界保护。两类手段，建议同时用：

- **网络边界**：用反向代理限制 `/health/metrics` 只允许 Prometheus 服务器来源访问，或者只在私网内部署抓取。
- **Basic 认证**：见下节。

### Basic 认证

```toml
[observability.prometheus]
enabled = true

[observability.prometheus.basic_auth]
enabled = true
username = "prometheus"
password_hash = "$argon2id$v=19$m=19456,t=2,p=1$…"
```

| 选项 | 默认值 | 作用 |
| --- | --- | --- |
| `[observability.prometheus.basic_auth]` | 无（整段可省略） | 可选的 Basic 认证；依赖 `[observability.prometheus]`，exporter 关闭时启用它会拒绝启动 |
| `enabled` | `false` | 是否要求抓取请求携带 Basic 凭据 |
| `username` | `"prometheus"` | Basic 用户名。非空、不含 `:`、不含控制字符、最多 256 字节（`:` 会拆坏 Basic payload） |
| `password_hash` | 空 | Argon2id PHC verifier（不是明文密码）。必须是合法的 Argon2id PHC 字符串且不超过 1024 字节 |

生成 `password_hash` 用自带的 CLI 命令（终端输入会隐藏回显，或从 stdin 管道读入）：

```bash
printf '%s' 'YOUR_SCRAPER_PASSWORD' | aster_yggdrasil hash-password
# 输出一行 $argon2id$… PHC 字符串，填入 password_hash
```

校验失败的凭据请求得到统一的空 `401`（带 Basic challenge），不区分"用户名错"还是"密码错"。配置里的值在启动时离线校验（不跑 Argon2、不分配工作内存）；非法或超限的 verifier 拒绝启动，错误信息不回显 verifier 本身。`Debug` 输出对用户名和 verifier 都做了遮蔽。

关闭的 `[observability.prometheus.basic_auth]` 段里可以预存参数值，不会阻止启动；只有 `enabled = true` 时才校验。

## OTLP metrics

```toml
[observability.otlp_metrics]
enabled = true
endpoint = "https://otel.example.com/v1/metrics"
interval_seconds = 60
timeout_seconds = 5

[observability.otlp_metrics.headers]
Authorization = "Bearer YOUR_TOKEN"
```

| 选项 | 默认值 | 作用 |
| --- | --- | --- |
| `endpoint` | `http://127.0.0.1:4318/v1/metrics` | 完整的 OTLP HTTP metrics URL（到 `/v1/metrics`），`http`/`https`、带 host、不含 userinfo/query/fragment |
| `interval_seconds` | `60` | 导出间隔（1 秒到 1 小时） |
| `timeout_seconds` | `5` | 每次导出请求的超时；必须大于 0、不超过 60 秒、不超过导出间隔 |
| `[observability.otlp_metrics.headers]` | 空 | 附加在每个导出请求上的静态 HTTP 头（最多 16 个，值最长 4096 字节）；不能使用 `content-type`、`content-length`、`host`、`connection`、`transfer-encoding` |

需要凭据的头（如 `Authorization`）请搭配 `https` endpoint。`https` endpoint 要求构建带 TLS 后端（组织统一 `aws-lc-rs`），没有 TLS 后端的构建在启动时拒绝 `https` endpoint。

OTLP exporter 直连 collector，不走产品的出站 HTTP 策略。

## 环境变量覆盖

`[observability]` 的所有键都可以用 `ASTER__` 前缀的环境变量覆盖，嵌套段用双下划线：

```bash
export ASTER__OBSERVABILITY__ENVIRONMENT=staging
export ASTER__OBSERVABILITY__PROMETHEUS__ENABLED=true
export ASTER__OBSERVABILITY__PROMETHEUS__BASIC_AUTH__USERNAME=prometheus
export ASTER__OBSERVABILITY__OTLP_METRICS__ENDPOINT=https://otel.example.com/v1/metrics
```

环境变量优先于 `config.toml`。历史变量 `ASTER_DEPLOYMENT_ENVIRONMENT` 已被 `ASTER__OBSERVABILITY__ENVIRONMENT` 取代。

## 启动行为小结

- exporter 全关（默认）：metrics provider 是 Noop，不启动任何采集，`environment` 不校验。
- 配置启用了本构建没有的 exporter：该段被忽略，服务正常启动；建议核对构建 feature 与配置意图是否一致。
- 配置启用了本构建有的 exporter：校验通过后启动 exporter；校验失败（身份字段、endpoint、超时、Basic 认证依赖等）拒绝启动并指出字段。

`[observability]` 的修改需要重启进程生效。
