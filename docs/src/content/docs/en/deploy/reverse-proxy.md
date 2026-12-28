---
title: "Reverse Proxy (Required in Production)"
description: "AsterYggdrasil behind a reverse proxy: values to align before going live, complete Caddy / Nginx / Traefik examples, the launcher discovery response header, trusted_proxies, security headers, and acceptance checks."
---

AsterYggdrasil does not terminate TLS, and HTTP/2 is not handled inside the service process (the build does not enable it); both belong to the reverse proxy. As soon as the site serves the public internet, a reverse proxy must sit in front and take care of:

- HTTPS certificates and HTTP/2
- HSTS (the server deliberately does not send this header; it belongs to the TLS termination layer)
- HTTP to HTTPS redirection
- Request body size limits (texture uploads default to a 4 MiB cap; the proxy limit must keep up)
- Forwarding the real client IP (`X-Forwarded-*`)

Unlike many panel applications, there are no long-lived connections to accommodate here: the server has no SSE and no WebSocket endpoints; launcher sign-ins and texture downloads are ordinary request/response traffic. The proxy configuration can stay simple, and the three examples below are deliberately minimal.

Do not expose port `3000` to the public internet. It suits local or private-network bootstrap only; for production, bind the service to `127.0.0.1:3000` (or a Docker-internal address) and let Caddy / Nginx / Traefik expose `443`. The current documentation covers single-instance deployments only; the multi-instance boundary is in the [deployment overview](/en/deploy/#multiple-instance-boundary).

## Align these values before going live

- **Public site origins** `public_site_url` must be the real external origin, for example `https://skin.example.com`. Texture URLs, mail links, and invitation links all derive from it; the initialization page fills exactly this value, changed later under `Admin -> Settings` (see [Site and Cross-Origin](/en/reference/config/runtime/site/))
- **The site root's `X-Authlib-Injector-API-Location: /api/yggdrasil/` response header must reach clients untouched.** Launchers that support authlib-injector discovery (HMCL, PCL-CE) take the bare site root URL and rely on this header to locate the Yggdrasil API; a proxy that strips or rewrites it breaks discovery
- **List the reverse proxy's address in `[network_trust].trusted_proxies`.** The server trusts `X-Forwarded-For` / `X-Forwarded-Proto` / `X-Forwarded-Host` only from trusted proxies; without this, rate limiting and audit attribute every player to the proxy's single IP. How to fill it in: [Network Trust](/en/reference/config/network-trust/) and the full walkthrough in [Docker Deployment](/en/deploy/docker/#trusted-proxies)
- **The proxy's request body limit must be ≥ the texture upload limit.** The runtime setting `yggdrasil_max_texture_upload_bytes` defaults to 4 MiB; Nginx's default of 1 MiB stops uploads at the proxy with 413. When you raise the runtime limit, raise the proxy limit with it
- **Do not override or duplicate security response headers at the proxy.** CSP, `X-Frame-Options`, `Referrer-Policy`, and `X-Content-Type-Options` are sent by the server itself; the only header the proxy adds is HSTS, see [Compression and Security Headers](#compression-and-security-headers) below

Defaults used in this page: the service listens on `127.0.0.1:3000`, the domain is `skin.example.com`, and the texture upload limit stays at 4 MiB. If you changed the listen address or the domain, change the matching values in the examples.

## Key path reference

| Purpose | Path |
| --- | --- |
| Site home (carries the launcher discovery header) | `/` |
| Admin panel / account center | `/app/` |
| Yggdrasil API (authlib-injector) | `/api/yggdrasil/` |
| Site API | `/api/v1/` |
| Public texture library | `/textures` |
| Liveness probe | `/health` |
| Readiness probe | `/health/ready` |

## Health checks

The two probes serve different purposes; give load balancers and monitoring different ones:

- `GET /health` (HEAD also accepted): liveness. Any live process answers 200
- `GET /health/ready`: readiness. 200 only when process assembly is complete, the database is reachable, and runtime checks pass; otherwise 503. Load balancer traffic draining and orchestrator probes should use this

Readiness differs by deployment profile: the `single` profile (default) tolerates a degraded cache falling back to memory, so cache trouble does not affect readiness; under the `cluster` profile the cache is a shared dependency, and a degraded or unhealthy Redis answers 503. See [Deployment Shape](/en/reference/config/deployment/).

## Caddy

Caddy is the least work: HTTPS, HTTP-to-HTTPS redirection, and certificate renewal are all automatic.

```txt
skin.example.com {
	# Texture uploads default to a 4 MiB cap (yggdrasil_max_texture_upload_bytes);
	# this leaves room for multipart overhead. Raise it together with the runtime limit,
	# or delete the block to remove the limit entirely
	request_body {
		max_size 8MiB
	}

	# HSTS belongs to the TLS termination layer; add includeSubDomains per your domain plan
	header Strict-Transport-Security "max-age=31536000"

	reverse_proxy 127.0.0.1:3000
}
```

This configuration already provides:

- Automatic HTTPS and HTTP-to-HTTPS redirection
- The `Host` header passed through untouched, with `X-Forwarded-For` / `X-Forwarded-Proto` appended automatically
- Upstream response headers (including `X-Authlib-Injector-API-Location` and the server-sent CSP) reaching clients as-is
- A single transparent pass-through for texture uploads, the panel, and the Yggdrasil API

Two directives are deliberately absent:

- **No `encode`**: the server already compresses with gzip / brotli / zstd negotiated by the client's `Accept-Encoding`; compressing again at the proxy burns CPU for nothing
- **No flushing or buffering tweaks**: the site has no SSE or WebSocket connections, so none are needed

## Nginx

Nginx needs you to handle HTTPS, redirection, the request body limit, and HSTS yourself.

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

    # HSTS belongs to the TLS termination layer; add includeSubDomains per your domain plan
    add_header Strict-Transport-Security "max-age=31536000" always;

    # Texture uploads default to a 4 MiB cap (yggdrasil_max_texture_upload_bytes); Nginx's
    # default of 1m stops uploads at the proxy. Raise it together with the runtime limit;
    # set to 0 for no limit at all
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

Every choice in this configuration has a reason:

- `client_max_body_size 8m`: the most common trip-up. Nginx defaults to 1 MiB while texture uploads allow 4 MiB by default, so uploads fail with 413 at the proxy and get misread as a server problem
- `proxy_set_header Host $host`: public URL and origin handling both depend on the real Host
- `X-Forwarded-For` appends with `$proxy_add_x_forwarded_for`, never overwrites with `$remote_addr`; the same holds when a CDN sits in front: append, do not overwrite
- **No** `X-Real-IP`: the server reads `X-Forwarded-For` only; `X-Real-IP`, `CF-Connecting-IP`, and `Forwarded` are ignored, so adding them has no effect
- **No** `proxy_hide_header`: upstream response headers pass through by default, and `X-Authlib-Injector-API-Location` and CSP reach clients as-is; when you later add custom header handling, keep these two headers out of it
- **No** upgrade / long-timeout / buffering-off set: the site has no WebSocket and no SSE; the ordinary 60s default timeouts are enough, so do not copy panel-application templates
- **No** `gzip on`: the server already compresses with gzip / brotli / zstd negotiated by `Accept-Encoding`

## Traefik

Traefik fits Docker / Compose setups, split into static configuration and container labels.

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

      # HSTS belongs to the TLS termination layer; includeSubDomains defaults to false,
      # decide per your domain plan
      - traefik.http.middlewares.asteryggdrasil-hsts.headers.stsseconds=31536000

      # Texture uploads default to a 4 MiB cap; this value is bytes (8 MiB). Buffering
      # holds requests in memory, which is fine at this size; mind memory when raising
      # the limit, and keep it in sync with runtime yggdrasil_max_texture_upload_bytes
      - traefik.http.middlewares.asteryggdrasil-body.buffering.maxrequestbodybytes=8388608

      - traefik.http.services.asteryggdrasil.loadbalancer.server.port=3000

networks:
  proxy:
    external: true
```

Points to watch:

- In this shape, **do not** also declare `ports: ["3000:3000"]`: the service stays reachable only inside the container network, Traefik exposes 443, and the port never lands on the host
- Traefik appends `X-Forwarded-*` and preserves `Host` automatically (`passHostHeader` defaults to on); upstream response headers pass through untouched, and `X-Authlib-Injector-API-Location` needs no extra handling
- Do not stack another headers middleware that overwrites response headers: the server-sent CSP must reach clients as-is

## Compression and security headers

Compression and security headers are both owned by the server; the proxy has exactly one place in each story:

**Compression**: the server ships with gzip / brotli / zstd compression negotiated by the request's `Accept-Encoding`; the proxy does not need another layer. Responses that already carry `Content-Encoding` pass through the proxy as-is, so a second compression layer is usually not double compression, just wasted CPU and one more piece of configuration.

**Security headers, sent by the server, kept by the proxy**:

- Frontend HTML carries a full `Content-Security-Policy`; other responses carry the baseline headers: `X-Frame-Options`, `X-Content-Type-Options: nosniff`, `Referrer-Policy`
- Do not override or duplicate these at the proxy. Browsers enforce two CSPs simultaneously with the stricter winning; a narrower policy added at the proxy easily breaks the panel
- When a security scanner reports "no CSP", first check whether the proxy strips upstream response headers, or whether it only scanned static asset paths

**HSTS is the one exception**: the server deliberately does not send it; by design it belongs to the TLS termination layer. That is why all three examples add `Strict-Transport-Security` only at the proxy.

## Public URL wiring

Once the proxy domain is decided, `public_site_url` must be the external `https://` origin, in a one-to-one pairing with the proxy configuration. It is a runtime setting, filled under `Admin -> Settings` as "Public site origins", shaped like:

```text
["https://skin.example.com"]
```

Texture URLs derive from it as `https://skin.example.com/api/yggdrasil/textures/{hash}`, and launchers and Minecraft clients load exactly the address they receive; mail activation, password reset, and invitation links all point at it. The field is documented in [Site and Cross-Origin](/en/reference/config/runtime/site/), the derivation rules in [Yggdrasil Protocol](/en/reference/config/runtime/yggdrasil/#public-base-url).

Two advanced overrides that ordinary deployments never touch:

- Exposing the Yggdrasil API on a separate path or domain: `yggdrasil_public_base_url`
- Serving textures through a CDN or object-storage direct link: `yggdrasil_texture_public_base_url`. The bucket / CDN must allow anonymous `GET` / `HEAD` reads from the site origin; the direct link bypasses the server, and withdrawal decisions no longer apply to bucket contents

The texture URL host must fall inside the metadata `skinDomains` coverage. The current texture URL host is added to the list automatically; configure `yggdrasil_skin_domains` only when introducing an extra CDN or external texture domains.

## Acceptance: at least once after going live

1. The site home carries the launcher discovery header:

   ```bash
   curl -sI https://skin.example.com/ | grep -i x-authlib-injector
   # X-Authlib-Injector-API-Location: /api/yggdrasil/
   ```

2. Metadata is reachable from the public internet:

   ```bash
   curl -s https://skin.example.com/api/yggdrasil
   ```

   The response shows `meta.serverName` and `signaturePublickey`.
3. Texture URLs are absolute and reachable: upload a skin in the panel, take `https://skin.example.com/api/yggdrasil/textures/{hash}` from a profile's `textures` property, and fetch it to a 200 with a browser or `curl`.
4. The readiness probe answers 200 from outside: `curl -s https://skin.example.com/health/ready`.
5. Upload a skin within the default limit and watch it succeed; if you raised `yggdrasil_max_texture_upload_bytes`, also try a file over 4 MiB to confirm the proxy does not stop it.
6. Sign in once from two different networks, then check in `Admin -> Audit` that the two recorded IPs are the real public addresses, not the proxy's; if not, go back to [Network Trust](/en/reference/config/network-trust/) and complete the proxy chain.
7. With a real launcher (HMCL or PCL2), enter only the site root `https://skin.example.com`, let discovery do its work, and complete one sign-in. This validates the discovery header and the whole authentication chain in one go.
