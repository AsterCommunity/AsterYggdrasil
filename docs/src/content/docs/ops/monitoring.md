---
title: "监控"
description: "AsterYggdrasil 的观测入口：健康探针、Prometheus/OTLP metrics 配置指针、管理后台观察点和审计健康检查。"
---

:::tip[这一篇覆盖什么]
这一页讲 AsterYggdrasil 自带的观测入口有哪些、metrics 怎么打开、上线后平时看什么。字段和取值的完整定义在[可观测性](/reference/config/observability/)，本页只做指针和观察清单。
:::

AsterYggdrasil 的观测入口分两层：进程探针和 metrics 端点回答"服务现在能不能用"，管理后台的概况、任务和审计回答"业务跑得正不正常"。

## 观测入口一览

| 观察点 | 看什么 | 语义 |
| --- | --- | --- |
| `GET /health` | 存活 | 进程角色存活即 200；初始化、排空中或本地任务 worker 停止时 503 |
| `GET /health/ready` | 就绪 | 数据库与缓存检查通过才 200；503 带稳定错误码（`database.error` / `runtime.unavailable`，标 retryable），编排器可直接按它摘流量 |
| `GET /health/metrics` | Prometheus 抓取 | 需要 `--features metrics` 构建；可加 Basic 认证 |
| `管理后台 -> 概况` | 服务健康摘要 | 数据库、Yggdrasil 认证、会话、对象存储、材质存储的服务状态 |
| `管理后台 -> 任务` | 后台任务 | 周期任务有没有在跑、失败原因、重试记录 |
| `管理后台 -> 审计` | 管理与协议行为 | 谁对什么做了什么；可筛选、导出 CSV |

这张表来自[运行架构](/reference/runtime-architecture/#观察点)。核对运行身份用`管理后台 -> 关于`或运维 CLI 的 `version`。

## 打开 metrics：先对齐构建和配置

AsterYggdrasil 支持两种 metrics 出口，相互独立：**Prometheus**（pull，服务在 `/health/metrics` 暴露抓取端点）和 **OTLP metrics**（push，按固定间隔推给 collector）。两者都由 `[observability]` 静态配置段控制，修改后需要重启。

关键语义是**配置不会逼构建编译它没有的 exporter**：

| 构建 | 能力 |
| --- | --- |
| 默认构建 / 默认镜像 | 都没有——配置写了 `enabled = true` 也只会得到一条启动 `warn` |
| `-metrics` 镜像变体 | 只补 Prometheus；OTLP 需要含 `otlp-metrics` 的自行构建 |

"配置写了、指标没生效"的唯一线索就是那条启动 warn；发现抓不到指标先核对构建 feature。镜像 tag 与 feature 的对应关系见 [Docker 部署](/deploy/docker/#选择镜像-tag)，配置字段、Basic 认证和 OTLP 的完整定义见[可观测性](/reference/config/observability/)。

抓取端点默认只受网络边界保护，两类手段建议同时用：反向代理限制 `/health/metrics` 只允许采集端来源访问（或只在私网抓取），再加 Basic 认证。`password_hash` 用自带命令离线生成：

```bash
printf '%s' 'YOUR_SCRAPER_PASSWORD' | aster_yggdrasil hash-password
```

生成规则与端点行为见[可观测性](/reference/config/observability/)与[运维 CLI](/ops/cli/#离线生成密码哈希hash-password)。

## Prometheus scrape 配置

Prometheus 与 AsterYggdrasil 在同一台主机或同一网络内时，可以这样采集：

```yaml
global:
  scrape_interval: 15s

scrape_configs:
  - job_name: asteryggdrasil
    metrics_path: /health/metrics
    static_configs:
      - targets:
          - 127.0.0.1:3000
```

如果 Prometheus 跑在 Docker 里、服务跑在宿主机上，把 target 改成 `host.docker.internal:3000`，并给 Prometheus 容器加 `extra_hosts: ["host.docker.internal:host-gateway"]`（Docker Desktop 自带解析）。抓取需要 Basic 认证时，在 scrape job 里配置 `basic_auth.username` 和 `basic_auth.password_file`，不要把明文密码写进 `prometheus.yml`。

## Docker Compose 示例

下面是最小 Prometheus + Grafana compose 示例，适用于 Prometheus / Grafana 以 Docker 运行、AsterYggdrasil 在宿主机监听 `3000` 端口的场景。生产部署时请按实际网络、端口、持久化目录和访问控制调整。

```yaml
services:
  prometheus:
    image: prom/prometheus:v3.7.3 # 示例固定到已验证版本；升级前请按你的部署窗口验证配置兼容性。
    command:
      - --config.file=/etc/prometheus/prometheus.yml
      - --storage.tsdb.path=/prometheus
      - --web.enable-lifecycle
    ports:
      - "9090:9090"
    volumes:
      - ./prometheus.yml:/etc/prometheus/prometheus.yml:ro
      - prometheus-data:/prometheus
    extra_hosts:
      - host.docker.internal:host-gateway

  grafana:
    image: grafana/grafana:12.3.0 # 示例固定到已验证版本；升级前请按你的部署窗口验证配置兼容性。
    ports:
      - "3300:3000"
    environment:
      - GF_SECURITY_ADMIN_USER=admin
      - GF_SECURITY_ADMIN_PASSWORD=admin
    volumes:
      - grafana-data:/var/lib/grafana
    depends_on:
      - prometheus

volumes:
  prometheus-data:
  grafana-data:
```

`prometheus.yml`：

```yaml
global:
  scrape_interval: 15s
  evaluation_interval: 15s

scrape_configs:
  - job_name: asteryggdrasil
    metrics_path: /health/metrics
    static_configs:
      - targets:
          - host.docker.internal:3000
```

示例启动后访问：

- Prometheus：`http://localhost:9090`
- Grafana：`http://localhost:3300`

Grafana 示例账号是 `admin` / `admin`。生产环境应改成独立强密码，并限制 Grafana 管理入口的访问来源。

## Grafana dashboard

本版使用 **Aster Metrics v1**，profile namespace 为 `com.astercosm.yggdrasil`，schema token 为 `astercosm-metrics/v1`。旧指标不再导出；应用、Grafana JSON、collector 过滤器和自定义告警/recording rules 一起升级，不能把新旧 schema 相加，也不改写旧 TSDB 历史。产品指标与 Forge 基础设施指标注册在同一个实例级 provider 上，使用同一组资源标签；CPU 是秒累计 Counter，HTTP 请求量来自 duration count，状态标签为 `http_response_status_code`，DB 错误用 `error_type` 非空。

文档站提供可直接导入的 Grafana dashboard JSON，和自托管文档站一样在站点根路径下分发：

```text
/grafana/asteryggdrasil-overview.json
```

在线文档站完整地址：

```text
https://yggdrasil.docs.astercosm.com/grafana/asteryggdrasil-overview.json
```

导入方式（Grafana 的 URL 导入框只接受 Grafana.com dashboard URL 或 ID，不接受任意站点的 JSON URL，因此这里先下载文件或复制 JSON 内容）：

1. 打开 Grafana
2. 如果还没有 Prometheus datasource，先在 `Connections -> Data sources` 添加 Prometheus，服务地址填 `http://prometheus:9090`（即前面 Compose 示例里的 Prometheus 容器），保存并测试连接
3. 进入 `Dashboards -> New -> Import`，下载上面的 JSON 文件后通过 `Upload dashboard JSON file` 上传，或把文件内容粘贴到 `Import dashboard JSON`
4. 选择刚创建的 Prometheus datasource
5. 导入 `AsterYggdrasil Overview`

dashboard 会提供：

- 总览：目标存活、进程 uptime、RSS、CPU、HTTP RPS、HTTP 5xx 比例
- 协议面：authenticate / refresh / validate / invalidate / signout 与 join / hasJoined 的请求量、错误比例、Yggdrasil HTTP 延迟、会话服务器错误率、会话转发服务器列表缓存命中率
- 安全面：登录与 refresh 事件、登录失败比例、CAPTCHA 挑战/校验结果、限流决策（含 GCRA 拒绝与本地回退来源）、能力 ban 拦截、登录失败原因
- 材质面：材质 HTTP 请求、存储后端（local/S3）操作量与延迟、一致性检查结果、清理任务结果、预览/材质 blob 缓存事件
- 运行时：任务队列积压与最老任务年龄、任务状态转换/重试/处理器耗时、邮件 outbox 积压、外部调用延迟、审计写入器积压/落库/拒绝、数据库连接池与查询、产品缓存命中率、计划任务运行与失败状态、采样器失败计数
- 集群与配置：角色就绪状态与降级实例、runtime health 状态、配置 reload 频率/延迟与变更、config_sync 连接事件、租约接管、进程资源

dashboard 查询基于下列指标标签：

- `job`、`instance`（来自 Prometheus scrape target）
- `service_name`（固定 `asteryggdrasil`）、`service_namespace`、`service_version`
- `deployment_environment_name`、`aster_role`（`all` / `api` / `worker`）
- `service_instance_id`、`aster_metrics_schema_version`
- `http_request_method`、`http_route`、`http_response_status_code`、`error_type`
- `db_system_name`、`db_operation_name`、`db_client_connection_pool_name`、`db_client_connection_state`
- `action`、`outcome`、`reason`、`event`、`status`、`tier`、`source`
- `driver`、`operation`、`cache`、`result`、`task`、`scope`、`kind`、`component`、`system`、`category`

其中 `job`、`instance` 来自 Prometheus scrape target，不是服务自己写入的业务标签。部分产品指标是周期采样值（如数据库连接池、邮件 outbox 积压、审计写入器状态、计划任务上次运行时间/失败状态、采样器失败计数，30 秒一次），采样周期与 `scrape_interval` 对齐即可；无数据表示未知或不适用，dashboard 不用 0 填充。原始进程/积压类 gauge 按实例展示，不要按实例直接求和；`Scheduled Tasks Failing` 汇总面板是有意按所选实例和任务累加的失败状态计数，`Operational Sampler Failures` 面板按固定采样阶段展示失败速率。OTLP 用户可以通过 collector 把同一套指标和标签转发到 Prometheus 数据源，dashboard 本身要求 Prometheus datasource。

## 审计健康检查

审计写入是异步缓冲、批量落库的；排空失败会告警进日志，**审计写入器健康纳入健康检查**——`/health/ready` 不只看数据库，审计链路异常同样会反映在探针和管理后台概况的服务状态里。

## 上线后看什么

定期确认（完整运维建议见[审计与后台任务](/admin/audit-tasks/#观察重点)）：

- `yggdrasil-storage-consistency-check` 有没有失败记录
- `yggdrasil-texture-cleanup` 的删除数量是不是异常增大——先检查 profile/texture 删除流程是否被批量触发，不要当作正常波动
- 有没有长期排队、反复重试或一直取消不掉的任务
- key rotate 之后启动器验签是否正常——验签失败优先让客户端或服务端刷新 metadata
- 审计和任务的保留天数（`audit_log_retention_days`、`task_retention_days`）是否符合当前需要
- 邮件 outbox 有没有持续失败的投递

出现异常时按[故障排查](/ops/troubleshooting/)对照处理；上线前最后一轮监控相关检查见[生产上线检查](/ops/launch-checklist/)。
