---
title: "Docker 部署"
description: "AsterYggdrasil 单实例 Docker 部署场景页，覆盖镜像 tag 选择、Compose 最小可用部署、/data 持久化、固定 digest、反向代理与 trusted proxies、上线验收和日常维护入口。"
---

:::tip[适用场景]
一台服务器、一个 HTTPS 域名的皮肤站部署；第一次自托管也能跟下来——仓库自带的 `docker-compose.yml` 就是最小可用部署的直接参照。
**正式上线时**前面要接反向代理处理 HTTPS：启动器发现和材质 URL 都走这个入口，不要把 `3000` 端口直接对公网开。
:::

:::note[不适用场景]

- 还没在本地跑通账号、profile 和材质 → [快速开始](/start/quick-start/)
- 多实例共享状态、高可用 → 先看[部署形态](/reference/config/deployment/)，再看本页[多实例](#多实例)一节
- 不想管服务器 → [Railway 模板](https://railway.com/deploy/asteryggdrasil)（PostgreSQL + 持久卷预配好）

:::

## 前置条件

- Docker 或兼容容器运行时。
- 一块可以长期保留的数据目录（bind mount 推荐，备份和迁移更直观）。
- 正式上线时：一个已解析的域名和反向代理。

### 选择镜像 tag

`ghcr.io/astercommunity/asteryggdrasil` 上的 tag 分三类：

| tag | 含义 | 更新时机 |
| --- | --- | --- |
| `vX.Y.Z`（如 `v0.1.0-beta.3`） | 固定版本，内容不可变 | 发布该版本时 |
| `edge` / `edge-metrics` | 当前 beta 发行线的滚动 tag | 每次发布预发布版本时 |
| `stable` / `latest` / `latest-metrics` | 稳定发行线 | 发布首个非预发布版本后才有内容 |

仓库自带的 `docker-compose.yml` 默认引用 `edge`，跟随当前 beta 发行线。生产部署建议改用固定版本 tag 或固定 digest（见下文），让升级和回滚可复现。

默认的 `edge` / `stable` / `latest` 镜像**不带** `metrics` / `otlp-metrics` feature：在配置里启用 Prometheus 或 OTLP 只会得到一条启动 `warn`，指标不会暴露。`-metrics` 变体 tag 只补 `metrics`（Prometheus）；OTLP 需要含 `otlp-metrics` 的自行构建。详见 [Observability 的 feature 门控](/reference/config/observability/#feature-门控)。

## 1. 用仓库的 compose 起最小可用部署

仓库根目录的 `docker-compose.yml` 是最小可用部署的直接参照：

```yaml
services:
  asteryggdrasil:
    image: ghcr.io/astercommunity/asteryggdrasil:edge
    ports:
      - "3000:3000"
    volumes:
      - ./data:/data
      - /etc/localtime:/etc/localtime:ro
    environment:
      - ASTER__SERVER__HOST=0.0.0.0
      - ASTER__DATABASE__URL=sqlite:///data/asteryggdrasil.db?mode=rwc
    healthcheck:
      test: ["CMD", "wget", "-q", "-O", "/dev/null", "http://127.0.0.1:3000/health/ready"]
      interval: 30s
      timeout: 5s
      retries: 3
      start_period: 20s
    stop_grace_period: 45s
    restart: unless-stopped
```

要点：

- `ASTER__SERVER__HOST`、`ASTER__DATABASE__URL` 这类 `ASTER__<节>__<键>` 环境变量覆盖 `config.toml` 里的同名静态配置，这里把监听地址开放到容器网络、把 SQLite 文件放进 `/data` 持久化卷。环境变量适合容器场景的单点覆盖，成规模配置仍以 `config.toml` 为准。
- `stop_grace_period: 45s` 给优雅关闭留出排空时间；`docker compose down` / `stop` 时不要把它调得比应用排空所需时间更短。

compose 里的健康检查打 `GET /health/ready`：数据库不可用或进程未完成启动装配时返回 503。启动后用 `docker ps` 看容器状态，正常情况下会在短时间内变成 `healthy`。

跑通之后先别急着对外；下一步把 `/data` 的持久化边界确认好。

## 2. 持久化：把运行状态挂到 `/data`

容器内运行状态应挂载到 `/data`。至少需要持久化：

- `config.toml`
- SQLite 数据库或外部数据库连接配置。
- local object storage 目录。
- 运行时临时目录和日志目录，如果配置启用。

示例静态配置：

```toml
[server]
host = "0.0.0.0"
port = 3000
temp_dir = ".tmp"

[database]
url = "sqlite://asteryggdrasil.db?mode=rwc"

[object_storage]
backend = "local"
local_root = "storage"

[cache]
backend = "memory"
```

如果 `config.toml` 位于 `/data/config.toml`，`local_root = "storage"` 会解析为 `/data/storage`。材质和用户上传头像都会写入这个对象存储目录。

如果使用 S3 或 MinIO，对象不会写入 `/data/storage`，但数据库和 `config.toml` 仍然必须持久化。示例：

```toml
[object_storage]
backend = "s3"

[object_storage.s3]
endpoint = "https://s3.example.com"
region = "auto"
bucket = "asteryggdrasil"
base_path = "production"
access_key_id = "..."
secret_access_key = "..."
force_path_style = false
```

材质和上传头像都会走同一个 object storage backend。S3/MinIO 上传由服务端 streaming 完成，不需要给浏览器开放 presigned 上传。

对象存储后端的完整行为见 [对象存储](/admin/object-storage/)。

## 3. 长期部署：固定版本 tag 或 digest

生产环境把 compose 的 `image` 换成固定版本 tag 或 digest：

```bash
docker pull ghcr.io/astercommunity/asteryggdrasil:v0.1.0-beta.3
docker inspect --format '{{index .RepoDigests 0}}' ghcr.io/astercommunity/asteryggdrasil:v0.1.0-beta.3
```

`docker inspect` 输出形如 `ghcr.io/astercommunity/asteryggdrasil@sha256:...`。`image` 用 digest 形式后，`docker compose pull` 只会拉取这一个构建，升级就是有意识地修改 digest。发布流水线还会用 cosign 给镜像签名，可用 `cosign verify` 校验。

## 4. 对外暴露：反向代理与启动器发现

生产环境通常通过 Nginx、Caddy 或 Traefik 暴露 HTTPS。必须保证外部访问路径和运行时配置一致：

完整的反向代理配置——Caddy / Nginx / Traefik 三套示例、ALI 响应头、安全响应头与上线验收清单——见[反向代理](/deploy/reverse-proxy/)；本节只讲 Docker 部署要和它对齐的取值。

```text
https://skin.example.com/api/yggdrasil
```

对应运行时配置：

```json
yggdrasil_public_base_url = ["https://skin.example.com/api/yggdrasil"]
yggdrasil_skin_domains = ["skin.example.com"]
```

authlib-injector 会检查材质 URL host 是否在 `skinDomains` 中。public base URL 和 skinDomains 不一致时，启动器或服务端可能拒绝材质。

如果 S3 bucket 或前置 CDN 允许公开读，可以额外配置运行时 `yggdrasil_texture_public_base_url`，让已上传材质的 URL 直接指向对象存储/CDN。此时 bucket/CDN 需要允许站点来源匿名 `GET`/`HEAD` 读取；默认皮肤仍走 Yggdrasil API。直链绕过服务器：撤回/可见性/审核决定对桶上的内容不再生效，需要源站级撤回能力的部署不应配置此项。

### 启动器自动发现：ALI 响应头

站点首页会返回：

```text
X-Authlib-Injector-API-Location: /api/yggdrasil/
```

反向代理不要删除这个响应头。这样用户可以在启动器里填站点根地址，由启动器自动发现 Yggdrasil API。

服务放在反向代理或 CDN 后面时，还要让服务看到真实的玩家地址，这由 `trusted_proxies` 决定，见下一节。

## trusted proxies

AsterYggdrasil 按客户端 IP 做登录限流、失败退避和审计记录。`trusted_proxies` 的默认值是 `["private"]`，省略整个 `[network_trust]` 节时同样生效：它信任 loopback、RFC 1918 私网段（`10.0.0.0/8`、`172.16.0.0/12`、`192.168.0.0/16`）、RFC 6598 共享段（`100.64.0.0/10`，运营商 NAT 和 Railway/Fly/Render 这类平台转发面）和 IPv6 唯一本地段（`fc00::/7`）。这覆盖了 loopback 反向代理、Docker bridge、平台转发面和私有局域网代理；服务直连公网时，公网对端不在预设里，行为和过去"默认不信任任何代理"一致。

服务放在反向代理或 CDN 后面时，对端变成了代理，链上的每一跳代理都必须可信，服务才会从转发头里取出真实的玩家地址。预设之外的代理（例如 Cloudflare 的公网节点）要按地址或网段显式列出。

::: tip 共享网络部署写 `[]`
`private` 预设信任所有私网对端，同一网络里的其他机器也能写 `X-Forwarded-For`。部署在共享网络、VPC 或集群里时，写 `trusted_proxies = []` 或只列自己的代理地址，免得其他 peer 的头被当成真的（后果是限流桶共享、审计 IP 不准这类正确性问题——真有人能连进你内网时，这个服务早已不是你最先担心的事）。
:::

::: warning 没配对的后果
所有玩家会被当成代理出口的那一个（或几个）地址，共用同一个限流桶。启动器登录（`authenticate`）会频繁收到 `429 TooManyRequestsException`，审计日志里记录的也都是代理地址。
:::

### 客户端地址怎么确定

| 情况 | 结果 |
| --- | --- |
| 对端不在 `trusted_proxies` 里 | 对端就是客户端，忽略所有转发头 |
| 对端可信 | 读 `X-Forwarded-For`，从右往左跳过可信地址，第一个不可信的地址就是客户端 |
| 对端可信，但 `X-Forwarded-For` 缺失、为空或格式不对，或者整条链都是可信地址 | 退回对端地址 |

- 只认 `X-Forwarded-For`。`CF-Connecting-IP`、`X-Real-IP` 和 `Forwarded` 都不读。
- `X-Forwarded-Proto` 和 `X-Forwarded-Host` 同样只在对端可信时采信，取最后一个值，用来判断请求的来源站点。
- 条目可以是单个地址（`192.0.2.10`）、网段（`10.0.0.0/8`、`2001:db8::/32`）或关键字 `private`（上面的预设）。任何一条不是合法地址或关键字都会拒绝启动。
- `private` 与它覆盖的网段同写（例如 `["private", "10.0.0.0/8"]`）会拒绝启动——同一网络写两遍没有意义，改成其中一种写法。
- 双栈监听收到的 `::ffff:172.17.0.1` 这类 IPv4 映射地址按 IPv4 比较，填 IPv4 网段就能匹配。

每一跳代理都会把自己看到的对端地址追加到 `X-Forwarded-For` 末尾。因此代理链上每一跳都要可信，客户端地址才会穿过整条链。

### 按部署方式填写

| 部署方式 | 服务看到的对端 | `trusted_proxies` |
| --- | --- | --- |
| 直连公网，没有代理 | 玩家 | 默认 `["private"]` 即可（公网对端不在预设里）；想显式表达可以写 `[]` |
| 反向代理和服务都在宿主机上，经 loopback 通信 | `127.0.0.1` 或 `::1` | 默认 `["private"]` 不含 loopback；写 `["private", "127.0.0.1", "::1"]` 或只写 `["127.0.0.1", "::1"]` |
| 服务在 Docker 容器里，反向代理在宿主机上 | Docker 网络的网关，例如 `172.17.0.1` | 默认 `["private"]` 已覆盖 RFC 1918 网关 |
| 反向代理也在容器里，与服务在同一 Docker 网络 | 代理容器的地址（重建后会变） | 默认 `["private"]` 已覆盖该网络的私网段 |
| 平台托管（Railway/Fly/Render 等转发面） | 平台转发面，通常是 `100.64.0.0/10` 或私网段 | 默认 `["private"]` 已覆盖 |
| 反向代理的地址在预设之外（公网代理、CDN） | 反向代理 / CDN 节点 | 显式列出地址和网段（见下方 Cloudflare 一节） |
| 共享网络 / VPC / 集群，同一网络有其他机器 | 任意内网 peer | 建议 `trusted_proxies = []` 或只列自己的代理地址 |

`private` 预设不覆盖 loopback（`127.0.0.0/8`、`::1`）。宿主机上的代理经 loopback 连进来时，把 `127.0.0.1`/`::1` 补进列表。

### Docker 网络的网关和网段

用 `docker compose` 启动时，网络名通常是 `<项目名>_default`。先确认服务所在的网络，再查它的网关和网段：

```bash
docker inspect <容器名> --format '{{range $name, $net := .NetworkSettings.Networks}}{{$name}} {{$net.Gateway}}{{"\n"}}{{end}}'
docker network inspect <网络名> --format '{{range .IPAM.Config}}{{.Gateway}} {{.Subnet}}{{"\n"}}{{end}}'
```

宿主机上的代理连到发布端口时，填网关地址即可，例如：

```toml
[network_trust]
trusted_proxies = ["172.18.0.1"]
```

信任整个网段时，同一网络里的其他容器也能写入 `X-Forwarded-For`。这个网络里只应该有你自己的服务。

### Cloudflare + 反向代理

链路是“玩家 → Cloudflare → 反向代理 → AsterYggdrasil”。Cloudflare 会把玩家地址写进 `X-Forwarded-For`，反向代理再把 Cloudflare 节点地址追加到末尾。从右往左看，反向代理和 Cloudflare 节点都要可信，才能取到玩家地址。

Cloudflare 的网段以官方列表为准：

- <https://www.cloudflare.com/ips-v4>
- <https://www.cloudflare.com/ips-v6>
- 汇总页：<https://www.cloudflare.com/ips/>

可以用下面的命令生成配置，把反向代理的地址放在最前面（下例中服务跑在 Docker 里，网关是 `172.18.0.1`）：

```bash
{
  echo '[network_trust]'
  echo 'trusted_proxies = ['
  echo '  "172.18.0.1",'
  for list in ips-v4 ips-v6; do
    curl -fsS "https://www.cloudflare.com/$list"
    echo
  done | sed '/^$/d; s/.*/  "&",/'
  echo ']'
}
```

Cloudflare 的网段偶尔会调整，要定期和官方列表同步。漏掉的网段会让从那里回源的玩家共用一个桶。

Nginx 示例：

```nginx
location / {
    proxy_pass http://127.0.0.1:3000;
    proxy_set_header Host $host;
    proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
    proxy_set_header X-Forwarded-Proto $scheme;
}
```

- `X-Forwarded-For` 要用 `$proxy_add_x_forwarded_for`，在原有链后面追加。不要写成 `$remote_addr`，那样会覆盖 Cloudflare 写入的玩家地址，所有玩家都变成 Cloudflare 节点。
- `X-Forwarded-Proto` 取的是 Cloudflare 到 Nginx 这一段的协议。Cloudflare SSL 模式用 Full (strict)，让这一段也走 HTTPS，服务才能识别出 `https` 来源。

### 验证

配好以后，用不同网络的两台设备分别登录站点，再到管理端审计日志里看这两次登录记录的 IP。两条都是代理或 Cloudflare 的地址，说明链上还有一跳没有列进去；两条是各自的公网地址，说明配置正确。

## 5. 上线验收

第一次部署最值得先确认的项：

- compose 的健康检查通过，`docker ps` 里容器显示 `healthy`。
- 首页 `/` 的响应头里保留 `X-Authlib-Injector-API-Location`。
- 用真实启动器填站点根地址或 `/api/yggdrasil`，能完成一次登录。
- 用真实账号进一次测试服务器，皮肤能加载。
- local backend 下，数据库、`config.toml` 和 `storage/` 都落在挂载的 `./data` 目录里，没有遗漏写到容器内层。

完整清单见 [部署概览](/deploy/#上线前先确认)。

## 多实例

周期维护任务、邮件 outbox、审计清理和材质一致性检查都带有全局副作用。当前 Docker 文档只覆盖单实例部署。

多实例部署应使用 `[deployment].profile = "cluster"`，并配置共享 PostgreSQL/MySQL、Redis cache、Redis config-sync 和 S3/MinIO。cluster 下 cache 不会回退到 memory，Redis degraded/unhealthy 会让 readiness 返回 503；Forge runtime lease/claim 负责协调全局后台任务。共享依赖清单、配置同步与上线验收见[多实例与负载均衡](/deploy/multi-instance/)。

## 签名 key

首次启动会确保 Yggdrasil 签名私钥和公钥存在。生产环境应通过管理端 config action 轮换 key，而不是直接编辑私钥：

```text
POST /api/v1/admin/config/yggdrasil/action
```

轮换后，客户端和服务端可能需要重新获取 metadata。

## 备份

至少备份：

- 数据库。
- `/data/storage`。
- `data/config.toml` 或对应 secret/config 管理记录。

数据库和 object storage 必须作为一组备份。只恢复其中一个会导致 storage consistency check 报 missing object 或 orphan object。

## 日常维护入口

查看运行状态：

```bash
docker logs -f asteryggdrasil
```

- 升级：固定 digest 的实例，升级就是有意识地修改 digest；从 beta.2 及更早升级，先读[升级与版本迁移](/ops/upgrade/)
- 备份：见上面"备份"一节，完整备份对象清单见[部署概览](/deploy/#上线前先确认)
- 多实例：见[多实例](#多实例)一节与[多实例与负载均衡](/deploy/multi-instance/)
- 排障：服务侧问题按[故障排查](/ops/troubleshooting/)定位，启动器、皮肤、进服问题按[接入故障排查](/integration/troubleshooting/)定位
