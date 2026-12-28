---
title: "反向代理（生产环境必需）"
description: "AsterYggdrasil 反向代理部署：上线前要对齐的取值、Caddy / Nginx / Traefik 三套完整示例、启动器自动发现响应头、trusted_proxies 配合、安全响应头与上线验收。"
---

AsterYggdrasil 不内置 TLS 终端，HTTP/2 也不在服务进程里（构建未启用），这两件事都交给反代。只要站点要对公网提供服务，前面就必须有一层反向代理，负责：

- HTTPS 证书与 HTTP/2
- HSTS（服务端有意不下发这条头，它属于 TLS 终止层）
- HTTP 到 HTTPS 的重定向
- 请求体大小限制（材质上传默认上限 4 MiB，代理层放行上限要跟上）
- 转发真实客户端 IP（`X-Forwarded-*`）

和很多面板类应用不同，这里没有要特别照顾的长连接：服务端没有 SSE，也没有 WebSocket 端点，启动器登录、材质下载都是普通请求响应。反代配置可以很简单，下面三套示例都刻意保持最小。

不要把 `3000` 端口直接对公网开。它只适合本机或内网临时引导；正式上线把服务绑在 `127.0.0.1:3000`（或 Docker 内网），由 Caddy / Nginx / Traefik 对外暴露 `443`。当前文档只覆盖单实例部署，多实例的边界见[部署概览](/deploy/#多实例边界)。

## 上线前先对齐这几个值

- **公开站点地址** `public_site_url` 填成对外真实来源，例如 `https://skin.example.com`。材质 URL、邮件和邀请链接都从它派生；初始化页里填的就是它，事后在 `管理 -> 系统设置` 改（详见[站点与跨域](/reference/config/runtime/site/)）
- **站点根路径的 `X-Authlib-Injector-API-Location: /api/yggdrasil/` 响应头必须原样到达客户端。** 支持 authlib-injector 自动发现的启动器（HMCL、PCL-CE）只填站点根地址，靠这个头找到 Yggdrasil API；代理把它删掉或改写，自动发现就断了
- **`[network_trust].trusted_proxies` 把反向代理的地址列进来。** 服务只信来自可信代理的 `X-Forwarded-For` / `X-Forwarded-Proto` / `X-Forwarded-Host`；不配的后果是限流和审计把所有玩家算成代理那一个 IP。取值怎么填见[网络信任](/reference/config/network-trust/)和 [Docker 部署](/deploy/docker/#trusted-proxies)
- **代理的请求体上限要 ≥ 材质上传上限。** 运行时 `yggdrasil_max_texture_upload_bytes` 默认 4 MiB；Nginx 默认 1 MiB 会先把上传挡在代理层，报 413。调大运行时上限时，把代理上限一起调
- **安全响应头不要在代理层覆盖或重复添加。** CSP、`X-Frame-Options`、`Referrer-Policy`、`X-Content-Type-Options` 由服务端自己下发；代理要加的只有 HSTS，见下文[压缩与安全响应头](#压缩与安全响应头)

本文默认：服务监听 `127.0.0.1:3000`，域名 `skin.example.com`，材质上传上限保持默认 4 MiB。改了监听地址或域名，把示例里的对应值一起改掉。

## 关键路径速查

| 用途 | 路径 |
| --- | --- |
| 站点首页（携带启动器自动发现头） | `/` |
| 管理面板 / 账号中心 | `/app/` |
| Yggdrasil API（authlib-injector） | `/api/yggdrasil/` |
| 站点 API | `/api/v1/` |
| 公开材质库 | `/textures` |
| 存活探针 | `/health` |
| 就绪探针 | `/health/ready` |

## 健康检查

两个探针各有分工，给负载均衡和监控配不同的：

- `GET /health`（也接受 HEAD）：存活。进程活着就回 200
- `GET /health/ready`：就绪。进程装配完成、数据库可达、运行时检查通过才 200，否则 503。负载均衡摘流量、编排系统探活用这个

就绪探针有一处随部署形态变化：`single` profile（默认）允许缓存降级回退到内存，缓存组件出问题不影响就绪；`cluster` profile 下缓存是共享依赖，Redis 降级或不健康直接 503。详见[部署形态](/reference/config/deployment/)。

## Caddy

Caddy 最省事：HTTPS、HTTP 到 HTTPS 跳转、证书续期全部自动。

```txt
skin.example.com {
	# 材质上传默认上限 4 MiB（yggdrasil_max_texture_upload_bytes），给 multipart 开销留出余量；
	# 调大运行时上限时同步调这里。删掉这一段则不限
	request_body {
		max_size 8MiB
	}

	# HSTS 属于 TLS 终止层；按你的域规划决定要不要加 includeSubDomains
	header Strict-Transport-Security "max-age=31536000"

	reverse_proxy 127.0.0.1:3000
}
```

这份配置已经满足：

- 自动 HTTPS 与 HTTP 到 HTTPS 跳转
- `Host` 原样透传，`X-Forwarded-For` / `X-Forwarded-Proto` 由 Caddy 自动附加
- 上游响应头（包括 `X-Authlib-Injector-API-Location` 和服务端下发的 CSP）原样到达客户端
- 材质上传、面板、Yggdrasil API 全站透传

两处刻意"没写"的指令：

- **没有 `encode`**：服务端已按客户端 `Accept-Encoding` 自带 gzip / brotli / zstd 压缩，代理再压一层是白费 CPU
- **没有关缓冲、加 flush**：站点没有 SSE 或 WebSocket 长连接，不需要

## Nginx

Nginx 需要自己处理 HTTPS、重定向、请求体上限和 HSTS。

```nginx
server {
    listen 80;
    server_name skin.example.com;
    return 301 https://$host$request_uri;
}

server {
    listen 443 ssl http2;
    server_name skin.example.com;

    ssl_certificate     /etc/letsencrypt/live/skin.example.com/fullchain.pem;
    ssl_certificate_key /etc/letsencrypt/live/skin.example.com/privkey.pem;

    # HSTS 属于 TLS 终止层；按你的域规划决定要不要加 includeSubDomains
    add_header Strict-Transport-Security "max-age=31536000" always;

    # 材质上传默认上限 4 MiB（yggdrasil_max_texture_upload_bytes）；Nginx 默认 1m 会先把
    # 上传挡在代理层。调大运行时上限时同步调这里；设为 0 则完全不限
    client_max_body_size 8m;

    proxy_http_version 1.1;
    proxy_set_header Host $host;
    proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
    proxy_set_header X-Forwarded-Proto $scheme;

    location / {
        proxy_pass http://127.0.0.1:3000;
    }
}
```

这份配置里每个选择都有原因：

- `client_max_body_size 8m`：最常见的翻车点。Nginx 默认 1 MiB，而材质上传默认允许 4 MiB，上传会在代理层收到 413，还容易误判成服务端问题
- `proxy_set_header Host $host`：公开 URL 和来源判断都依赖真实 Host
- `X-Forwarded-For` 用 `$proxy_add_x_forwarded_for` 追加，不写 `$remote_addr` 覆盖；前面还有 CDN 时同理，只追加不覆盖
- **没有** `X-Real-IP`：服务端只读 `X-Forwarded-For`，不读 `X-Real-IP`、`CF-Connecting-IP` 和 `Forwarded`，加了也不生效
- **没有** `proxy_hide_header`：上游响应头默认透传，`X-Authlib-Injector-API-Location` 和 CSP 都会原样到达客户端；之后加自定义 header 处理时，别把这两个头处理掉
- **没有** upgrade / 长超时 / 关缓冲这一套：站点没有 WebSocket 和 SSE，普通 60s 默认超时就够，不要照抄面板类应用的模板
- **没有** `gzip on`：服务端已按 `Accept-Encoding` 自带 gzip / brotli / zstd 压缩

## Traefik

Traefik 适合 Docker / Compose 场景，分静态配置和容器 labels 两部分。

### `traefik.yml`

```yaml
entryPoints:
  web:
    address: ":80"
    http:
      redirections:
        entryPoint:
          to: websecure
          scheme: https
  websecure:
    address: ":443"

providers:
  docker:
    exposedByDefault: false

certificatesResolvers:
  letsencrypt:
    acme:
      email: ops@example.com
      storage: /letsencrypt/acme.json
      httpChallenge:
        entryPoint: web
```

### `docker-compose.yml` labels

```yaml
services:
  asteryggdrasil:
    image: ghcr.io/astercommunity/asteryggdrasil:edge
    volumes:
      - ./data:/data
    environment:
      - ASTER__SERVER__HOST=0.0.0.0
      - ASTER__DATABASE__URL=sqlite:///data/asteryggdrasil.db?mode=rwc
    networks:
      - proxy
    labels:
      - traefik.enable=true

      - traefik.http.routers.asteryggdrasil.rule=Host(`skin.example.com`)
      - traefik.http.routers.asteryggdrasil.entrypoints=websecure
      - traefik.http.routers.asteryggdrasil.tls=true
      - traefik.http.routers.asteryggdrasil.tls.certresolver=letsencrypt
      - traefik.http.routers.asteryggdrasil.service=asteryggdrasil
      - traefik.http.routers.asteryggdrasil.middlewares=asteryggdrasil-hsts,asteryggdrasil-body

      # HSTS 属于 TLS 终止层；includeSubDomains 默认 false，按你的域规划决定
      - traefik.http.middlewares.asteryggdrasil-hsts.headers.stsseconds=31536000

      # 材质上传默认上限 4 MiB；这里是字节数（8 MiB）。buffering 会把请求缓进内存，
      # 这个量级没问题；调大上限时注意内存，并同步运行时 yggdrasil_max_texture_upload_bytes
      - traefik.http.middlewares.asteryggdrasil-body.buffering.maxrequestbodybytes=8388608

      - traefik.http.services.asteryggdrasil.loadbalancer.server.port=3000

networks:
  proxy:
    external: true
```

要注意的：

- 这个形态下**不要**再写 `ports: ["3000:3000"]`：服务只在容器网络里可达，由 Traefik 对外暴露 443，端口不落到宿主机
- Traefik 自动附加 `X-Forwarded-*` 并保留 `Host`（`passHostHeader` 默认开启），上游响应头原样透传，`X-Authlib-Injector-API-Location` 不需要额外处理
- 别再叠一层会覆盖响应头的 headers middleware：服务端下发的 CSP 要原样到达客户端

## 压缩与安全响应头

压缩和安全头都在服务端手里，代理层各自只有一个位置：

**压缩**：服务端按请求的 `Accept-Encoding` 自带 gzip / brotli / zstd 压缩，代理不需要再开一层。上游已带 `Content-Encoding` 的响应，代理会原样放行，所以再开压缩通常也不会双重压缩，只是白费的 CPU 和一层多余配置。

**安全头，服务端下发、代理保留**：

- 前端 HTML 带完整 `Content-Security-Policy`；其余响应带基线安全头：`X-Frame-Options`、`X-Content-Type-Options: nosniff`、`Referrer-Policy`
- 代理层不要覆盖或重复添加这些头。两份 CSP 浏览器会同时执行、按更严的生效，代理自己加一条更窄的策略很容易把面板弄坏
- 安全扫描报"无 CSP"时，先确认代理没有删掉上游响应头，或者只扫到了静态资源路径

**HSTS 是唯一的例外**：服务端有意不下发它，按设计它属于 TLS 终止层。所以三套示例里都只在代理上加 `Strict-Transport-Security`。

## 公开 URL 联动

反代域名定下来后，`public_site_url` 要配成对外 `https://` 来源，反代配置和它是一对一的。它是运行时配置，在 `管理 -> 系统设置` 的"站点公开来源"里填，值形如：

```text
["https://skin.example.com"]
```

材质 URL 从它派生成 `https://skin.example.com/api/yggdrasil/textures/{hash}`，启动器和 Minecraft 客户端拿到什么地址就用什么地址；邮件激活、密码重置和邀请链接也都指向它。字段说明见[站点与跨域](/reference/config/runtime/site/)，派生规则见 [Yggdrasil 协议](/reference/config/runtime/yggdrasil/#public-base-url)。

两个高级覆盖项，普通部署不用碰：

- Yggdrasil API 要暴露在单独路径或域名下：`yggdrasil_public_base_url`
- 材质要配 CDN 或对象存储直链：`yggdrasil_texture_public_base_url`。bucket / CDN 要允许站点来源匿名 `GET` / `HEAD` 读取；直链绕过服务端，撤回决定对桶上的内容不再生效

材质 URL 的 host 要落在 metadata `skinDomains` 覆盖内。当前 texture URL 的 host 会自动进列表，只有额外引入 CDN 或外部材质域名时才需要配 `yggdrasil_skin_domains`。

## 上线后最少验收一次

1. 首页响应头带着启动器自动发现头：

   ```bash
   curl -sI https://skin.example.com/ | grep -i x-authlib-injector
   # X-Authlib-Injector-API-Location: /api/yggdrasil/
   ```

2. metadata 从公网可达：

   ```bash
   curl -s https://skin.example.com/api/yggdrasil
   ```

   响应里能看到 `meta.serverName` 和 `signaturePublickey`。
3. 材质 URL 是绝对地址且可达：在面板里上传一张皮肤，从 profile 的 `textures` property 拿到 `https://skin.example.com/api/yggdrasil/textures/{hash}`，用浏览器或 `curl` 拉到 200。
4. 就绪探针从公网回 200：`curl -s https://skin.example.com/health/ready`。
5. 上传一张默认上限内的皮肤走通；如果你调大了 `yggdrasil_max_texture_upload_bytes`，再用一个超过 4 MiB 的文件确认代理层没有拦。
6. 用两个不同网络的设备各登录一次，到 `管理 -> 审计` 看两次记录的 IP 是各自的公网地址而不是代理地址；不对就回[网络信任](/reference/config/network-trust/)把代理链补全。
7. 用真实启动器（HMCL、PCL2 都可以）只填站点根地址 `https://skin.example.com`，自动发现并完成一次登录。这一步同时验证了自动发现头和整条认证链路。
