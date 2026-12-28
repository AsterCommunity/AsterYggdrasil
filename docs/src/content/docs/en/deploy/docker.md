---
title: "Docker Deployment"
description: "AsterYggdrasil single-instance Docker deployment scenario: choosing an image tag, the minimal compose deployment, /data persistence, digest pinning, reverse proxy and trusted proxies, acceptance checks, and the daily maintenance entry."
---

:::tip[Applies if]
You are deploying a skin site on one server with one HTTPS domain; the `docker-compose.yml` in the repository root is the direct reference for a minimal working deployment, and it is followable on a first self-hosting run.
**For production**, put a reverse proxy handling HTTPS in front: launcher discovery and texture URLs both go through that entry, and port `3000` must not face the public internet directly.
:::

:::note[Not a fit if]

- You have not run accounts, profiles, and textures locally yet → [Getting Started](/en/start/quick-start/)
- Multiple instances sharing state, high availability → read [Deployment Shape](/en/reference/config/deployment/) first, then the [Multiple Instances](#multiple-instances) section below
- You would rather not manage a server → the [Railway template](https://railway.com/deploy/asteryggdrasil) (PostgreSQL + persistent volume provisioned)

:::

## Prerequisites

- Docker or a compatible container runtime.
- A data directory that will be kept long-term (bind mount recommended; backups and migrations stay straightforward).
- For production: a resolved domain name and a reverse proxy.

### Choosing an image tag

The tags on `ghcr.io/astercommunity/asteryggdrasil` come in three kinds:

| Tag | Meaning | Updated |
| --- | --- | --- |
| `vX.Y.Z` (such as `v0.1.0-beta.3`) | Fixed release, immutable content | When that version is released |
| `edge` / `edge-metrics` | Rolling tag of the current beta release line | On every pre-release |
| `stable` / `latest` / `latest-metrics` | Stable release line | Only after the first non-prerelease ships |

The bundled `docker-compose.yml` references `edge` by default, which follows the current beta release line. Production deployments should pin a version tag or an image digest instead (see below), so upgrades and rollbacks are reproducible.

The default `edge` / `stable` / `latest` images ship **without** the `metrics` / `otlp-metrics` features: enabling Prometheus or OTLP in the config only produces a startup `warning`, and no metrics are exposed. The `-metrics` variant tags only add `metrics` (Prometheus); OTLP needs a self-built image with `otlp-metrics`. See [the observability guide's feature gating](/en/reference/config/observability/#feature-gating).

## 1. Minimal deployment with the repository compose

The `docker-compose.yml` in the repository root is the direct reference for a minimal working deployment:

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

Notes:

- Environment variables shaped `ASTER__<SECTION>__<KEY>` (here `ASTER__SERVER__HOST` and `ASTER__DATABASE__URL`) override the same-named static settings in `config.toml`; this exposes the listener on the container network and keeps the SQLite file on the persisted `/data` volume. Environment variables suit single-value overrides in containers; larger configurations still belong in `config.toml`.
- `stop_grace_period: 45s` leaves room for graceful shutdown; do not set it shorter than the drain the application needs when running `docker compose down` / `stop`.

The compose healthcheck hits `GET /health/ready`, which returns 503 while the database is unavailable or startup assembly has not finished. After startup, check the container with `docker ps`; it should turn `healthy` shortly.

Once it runs, do not expose it yet — confirm the `/data` persistence boundary first.

## 2. Persistence: mount runtime state at `/data`

Runtime state inside the container should be mounted at `/data`. Persist at least:

- `config.toml`
- SQLite database, or external database connection config.
- Local object storage directory.
- Runtime temp and log directories if enabled.

Example static config:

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

If `config.toml` lives at `/data/config.toml`, `local_root = "storage"` resolves to `/data/storage`. Textures and uploaded user avatars are written through this object storage directory.

If you use S3 or MinIO, objects are not written to `/data/storage`, but the database and `config.toml` still must be persisted. Example:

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

Textures and uploaded avatars use the same object storage backend. S3/MinIO uploads are performed by server-side streaming and do not require browser presigned uploads.

The full behaviour of the object storage backends is covered in [Object Storage](/en/admin/object-storage/).

## 3. Long-term deployment: pin a version tag or digest

Production deployments should point the compose `image` at a fixed version tag or a digest:

```bash
docker pull ghcr.io/astercommunity/asteryggdrasil:v0.1.0-beta.3
docker inspect --format '{{index .RepoDigests 0}}' ghcr.io/astercommunity/asteryggdrasil:v0.1.0-beta.3
```

The `docker inspect` output looks like `ghcr.io/astercommunity/asteryggdrasil@sha256:...`. With the `image` at that digest, `docker compose pull` will only ever fetch that one build; upgrading becomes a deliberate digest change. The release pipeline also signs images with cosign, which you can check with `cosign verify`.

## 4. Exposing to the outside: reverse proxy and launcher discovery

Production deployments usually expose HTTPS through Nginx, Caddy, or Traefik. Make sure the external path matches runtime config:

The full reverse-proxy setup — Caddy / Nginx / Traefik examples, the ALI response header, security response headers, and the launch acceptance list — lives in [Reverse Proxy](/en/deploy/reverse-proxy/); this section only covers the values a Docker deployment must keep aligned with it.

```text
https://skin.example.com/api/yggdrasil
```

matching runtime config:

```json
yggdrasil_public_base_url = ["https://skin.example.com/api/yggdrasil"]
yggdrasil_skin_domains = ["skin.example.com"]
```

authlib-injector verifies that texture URL hosts are covered by `skinDomains`. If public base URL and skinDomains do not match, launchers or servers may reject textures.

If the S3 bucket or a frontend CDN is publicly readable, you can additionally configure runtime `yggdrasil_texture_public_base_url` so uploaded texture URLs point directly at object storage/CDN. In that mode, the bucket/CDN must allow anonymous `GET`/`HEAD` reads from the site origin; default skins still use the Yggdrasil API. Direct links bypass the server: withdrawal/visibility/moderation decisions no longer apply to the bucket's content, so deployments needing origin-level revocation must not configure it.

### Launcher auto-discovery: the ALI header

The site homepage returns:

```text
X-Authlib-Injector-API-Location: /api/yggdrasil/
```

Do not strip this response header in the reverse proxy. It lets users enter the site root in launchers and have the launcher discover the Yggdrasil API automatically.

When the service sits behind a reverse proxy or CDN, it also needs to see the player's real address; that is what `trusted_proxies` decides, in the next section.

## trusted proxies

AsterYggdrasil rate-limits sign-ins, applies the login failure backoff, and records audit entries by client IP. The default `trusted_proxies` is `["private"]`, and omitting the whole `[network_trust]` section has the same effect: it trusts loopback, the RFC 1918 private ranges (`10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`), the RFC 6598 shared range (`100.64.0.0/10`, carrier NAT and the forwarding planes of platforms like Railway/Fly/Render), and the IPv6 unique-local range (`fc00::/7`). That covers loopback reverse proxies, Docker bridges, platform forwarding planes, and private-LAN proxies; when the service faces the internet directly, the public peer is not in the preset, so behaviour stays the same as the old "trust no proxy by default".

Behind a reverse proxy or CDN the peer is the proxy, so every proxy hop in the chain must be listed as trusted for the service to read the player's address from the forwarding headers. Proxies outside the preset (public Cloudflare nodes, for example) must be listed explicitly by address or range.

::: tip Shared networks: write `[]`
The `private` preset trusts every private peer, so other machines on the same network can also write `X-Forwarded-For`. On a shared network, in a VPC, or in a cluster, write `trusted_proxies = []` or list only your own proxies, so headers from other peers are not taken at face value (the consequences are correctness problems — shared rate-limit buckets, inaccurate audit IPs; if someone can actually reach your internal network, this service is no longer what you should worry about first).
:::

::: warning If it is not configured correctly
Every player is seen as the proxy's exit address (one or a few of them) and shares one rate-limit bucket. Launcher sign-ins (`authenticate`) get frequent `429 TooManyRequestsException` responses, and the audit log records the proxy's address for everyone.
:::

### How the client address is chosen

| Case | Result |
| --- | --- |
| The peer is not in `trusted_proxies` | The peer is the client; all forwarding headers are ignored |
| The peer is trusted | `X-Forwarded-For` is read from right to left, skipping trusted addresses; the first untrusted address is the client |
| The peer is trusted, but `X-Forwarded-For` is missing, empty or malformed, or every address in it is trusted | The peer address is used |

- Only `X-Forwarded-For` is read. `CF-Connecting-IP`, `X-Real-IP` and `Forwarded` are not.
- `X-Forwarded-Proto` and `X-Forwarded-Host` are likewise honored only from a trusted peer, using their last value; they decide which site a request comes from.
- An entry is a single address (`192.0.2.10`), a network (`10.0.0.0/8`, `2001:db8::/32`), or the keyword `private` (the preset above). Any entry that is not a valid address or the keyword refuses the startup.
- Writing `private` together with a range it already covers (for example `["private", "10.0.0.0/8"]`) refuses the startup — naming the same network twice means nothing; pick one spelling.
- An IPv4-mapped address that a dual-stack listener reports, such as `::ffff:172.17.0.1`, is compared as IPv4, so an IPv4 entry matches it.

Each proxy hop appends the peer address it saw to the end of `X-Forwarded-For`. Every hop in the chain therefore has to be trusted for the client address to make it through.

### What to list, by deployment

| Deployment | Peer the service sees | `trusted_proxies` |
| --- | --- | --- |
| Directly on the internet, no proxy | The player | The default `["private"]` is fine (a public peer is not in the preset); write `[]` if you prefer to be explicit |
| Reverse proxy and service both on the host, talking over loopback | `127.0.0.1` or `::1` | The default `["private"]` excludes loopback; write `["private", "127.0.0.1", "::1"]` or just `["127.0.0.1", "::1"]` |
| Service in a Docker container, reverse proxy on the host | The Docker network's gateway, such as `172.17.0.1` | The default `["private"]` already covers RFC 1918 gateways |
| Reverse proxy also in a container, on the same Docker network | The proxy container's address (changes when it is recreated) | The default `["private"]` already covers the network's private range |
| Platform-hosted (Railway/Fly/Render forwarding planes) | The platform forwarding plane, usually `100.64.0.0/10` or a private range | The default `["private"]` already covers it |
| Reverse proxy outside the preset (public proxy, CDN) | The reverse proxy / CDN nodes | List addresses and ranges explicitly (see the Cloudflare section below) |
| Shared network / VPC / cluster with other machines on it | Any internal peer | Prefer `trusted_proxies = []` or list only your own proxies |

The `private` preset does not cover loopback (`127.0.0.0/8`, `::1`). When a proxy on the host connects over loopback, add `127.0.0.1`/`::1` to the list.

### Docker gateway and subnet

With `docker compose` the network is usually named `<project>_default`. Find the network the service is on, then its gateway and subnet:

```bash
docker inspect <container> --format '{{range $name, $net := .NetworkSettings.Networks}}{{$name}} {{$net.Gateway}}{{"\n"}}{{end}}'
docker network inspect <network> --format '{{range .IPAM.Config}}{{.Gateway}} {{.Subnet}}{{"\n"}}{{end}}'
```

For a proxy on the host that connects to the published port, list the gateway address, for example:

```toml
[network_trust]
trusted_proxies = ["172.18.0.1"]
```

Trusting a whole subnet lets every other container on that network write `X-Forwarded-For`. Keep only your own services on it.

### Cloudflare in front of a reverse proxy

The chain is "player → Cloudflare → reverse proxy → AsterYggdrasil". Cloudflare writes the player's address into `X-Forwarded-For`, and the reverse proxy appends the Cloudflare node's address. Reading from the right, both the reverse proxy and the Cloudflare node must be trusted to reach the player's address.

Cloudflare's official lists are authoritative:

- <https://www.cloudflare.com/ips-v4>
- <https://www.cloudflare.com/ips-v6>
- Overview: <https://www.cloudflare.com/ips/>

This command prints the configuration with the reverse proxy's address first (here the service runs in Docker and the gateway is `172.18.0.1`):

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

Cloudflare changes its ranges occasionally; sync with the official lists regularly. Players arriving through a missing range share one bucket.

Nginx example:

```nginx
location / {
    proxy_pass http://127.0.0.1:3000;
    proxy_set_header Host $host;
    proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
    proxy_set_header X-Forwarded-Proto $scheme;
}
```

- Set `X-Forwarded-For` with `$proxy_add_x_forwarded_for`, which appends to the existing chain. Do not use `$remote_addr`: it overwrites the player address Cloudflare wrote, and every player becomes a Cloudflare node.
- `X-Forwarded-Proto` carries the protocol of the Cloudflare-to-Nginx leg. Use Cloudflare's Full (strict) SSL mode so that leg is HTTPS too and the service sees an `https` origin.

### Verify

After configuring, sign in to the site from two devices on different networks, then look up the IPs of both sign-ins in the admin audit log. If both show the proxy's or Cloudflare's address, a hop in the chain is still missing from the list; if each shows its own public address, the configuration is correct.

## 5. Acceptance

The items most worth confirming on a first deployment:

- The compose healthcheck passes and the container shows `healthy` in `docker ps`.
- The `X-Authlib-Injector-API-Location` header is still on the homepage `/` response.
- A real launcher pointed at the site root or `/api/yggdrasil` can complete a sign-in.
- A real account joins a test server once, and the skin loads.
- With the local backend, the database, `config.toml`, and `storage/` all live in the mounted `./data` directory — nothing was left on the container's writable layer.

The full checklist is in [Deployment Overview](/en/deploy/#check-before-launch).

## Multiple Instances

Periodic maintenance, mail outbox dispatch, audit cleanup, and texture consistency checks have global side effects. The current Docker guide covers single-instance deployments.

For multi-instance production deployments, set `[deployment].profile = "cluster"` and provide shared PostgreSQL/MySQL, Redis cache, Redis config-sync, and S3/MinIO object storage. Cache fallback is disabled in cluster mode, readiness returns 503 for cache degradation, and Forge runtime lease/claim coordinates the global background tasks. The shared-dependency list, config sync, and acceptance are in [Multi-Instance and Load Balancing](/en/deploy/multi-instance/).

## Signing Key

Startup ensures the Yggdrasil signing private key and public key exist. In production, rotate keys through the admin config action instead of editing private key values directly:

```text
POST /api/v1/admin/config/yggdrasil/action
```

After rotation, clients and servers may need to fetch metadata again.

## Backup

Back up at least:

- Database.
- `/data/storage`.
- `data/config.toml` or equivalent secret/config records.

Database and object storage must be backed up as a set. Restoring only one side can produce missing-object or orphan-object reports from the storage consistency check.

## Daily maintenance

To watch the running service:

```bash
docker logs -f asteryggdrasil
```

- Upgrades: for digest-pinned instances an upgrade is a deliberate digest change; when upgrading from beta.2 or earlier, read [Upgrade and Version Migration](/en/ops/upgrade/) first
- Backup: the section above, plus the full backup list in [Deployment Overview](/en/deploy/#check-before-launch)
- Multiple instances: the [Multiple Instances](#multiple-instances) section and [Multi-Instance and Load Balancing](/en/deploy/multi-instance/)
- Troubleshooting: service-side issues by symptom in [Troubleshooting](/en/ops/troubleshooting/); launcher, skin, and join issues in the integration-side [Troubleshooting](/en/integration/troubleshooting/)
