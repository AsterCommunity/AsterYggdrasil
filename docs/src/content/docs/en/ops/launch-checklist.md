---
title: "Production Launch Checklist"
description: "AsterYggdrasil production launch checklist: restorable data, public URLs and launcher discovery, reverse proxy, keys, mail, monitoring, backups, and multi-instance in one final acceptance table."
---

:::tip[When to read this]
Run this page as the final round of checks before opening the site to real players. It does not repeat the detail of every configuration page; it collects the items most often missed before launch into one list.
:::

## The short version

| Check | Passes when | Read more |
| --- | --- | --- |
| Data is restorable | The database, `config.toml`, and object storage are persisted, and the restore order is known | [Backup and Restore](/en/ops/backup/) |
| Public site URL | `public_site_url` is the real HTTPS origin | [Site and CORS](/en/reference/config/runtime/site/) |
| Launcher discovery | The ALI header, metadata, and texture URLs all answer from the public internet, and `skinDomains` covers the texture host | [Public URLs and launcher discovery](#2-public-urls-and-launcher-discovery) below |
| Reverse proxy | HTTPS, trusted proxies, and body limits aligned; the proxy strips no server response headers | [Reverse Proxy](/en/deploy/reverse-proxy/) |
| Keys | `secrets.master_key` generated, not a sample value, and backed up with the database | [Auth Keys and Master Key](/en/reference/config/auth/) |
| Mail | A SMTP test mail goes through; registration activation depends on it | [Mail](/en/reference/config/runtime/mail/) |
| Multi-instance | The four cluster dependencies are in place and cross-instance failover is verified | [Multi-Instance and Load Balancing](/en/deploy/multi-instance/) |
| Monitoring | The metrics build matches the config, and `/health/metrics` is not exposed publicly | [Monitoring](/en/ops/monitoring/) |
| Upgrades | Upgrading from beta.2 or earlier: the whole migration checklist has been read | [Upgrade and Version Migration](/en/ops/upgrade/) |

## 1. Data must survive

Container rebuilds, host reboots, and upgrades must not lose data. Persist at least:

- The database (the SQLite file or an external database instance)
- `config.toml` — it contains the generated `secrets.master_key`; restore with the same file
- The object storage backend (a local directory, or the S3/MinIO bucket)

The three are backed up and restored as a set: restoring only the database produces missing objects; restoring only the objects produces orphan objects. Strategy and restore order in [Backup and Restore](/en/ops/backup/).

## 2. Public URLs and launcher discovery

AsterYggdrasil is an authentication server reached by launchers, Minecraft clients, and servers, so the public URL is a real promise: texture URLs are written into the `textures` property, and clients load skins from whatever address they receive.

- Configure `public_site_url` as the real public origin (for example `https://skin.example.com`); texture URLs, mail links, and invitations derive from it. Set it under `Admin -> System settings`; the field is documented in [Site and CORS](/en/reference/config/runtime/site/). **It is mandatory**: without it, registration activation, password reset, invitations, and similar flows return `config.public_site_url_required`.
- `GET /api/yggdrasil` answers from the public internet with `meta.serverName` and `signaturePublickey` visible.
- The homepage `/` keeps the `X-Authlib-Injector-API-Location: /api/yggdrasil/` header intact — auto-discovering launchers enter only the site root and rely on it to find the API.
- `skinDomains` covers the texture URL host (the texture URL host lands in the list automatically today; configure `yggdrasil_skin_domains` only when adding a CDN or external texture domain).

## 3. Reverse proxy and real client IPs

- HTTPS, HTTP-to-HTTPS redirects, and HSTS belong to the proxy; do not override or duplicate the server-issued CSP and other security headers at the proxy layer
- List every proxy hop in `[network_trust].trusted_proxies`, or rate limiting and audit attribute every player to the proxy's IP
- Proxy body limits must cover the texture upload limit (4 MiB runtime default; Nginx's 1 MiB default blocks uploads at the proxy first)

Full Caddy / Nginx / Traefik examples and the minimum post-launch acceptance are in [Reverse Proxy](/en/deploy/reverse-proxy/).

## 4. Keys

- `auth.jwt_secret` and `secrets.master_key` were generated at first start; an instance still carrying the `config.example.toml` sample values refuses to start
- The master key encrypts the SMTP password, the signing key, and external-login client secrets stored in the database: losing it invalidates all of them, so it must be backed up with the database
- Multi-instance deployments use the same key values everywhere

Field rules in [Auth Keys and Master Key](/en/reference/config/auth/).

## 5. Mail and account flows

Invitations, registration activation, and password resets all depend on mail. Before launch, send at least one test mail (`Admin -> System settings`) and confirm the links point at the public domain; sending invitations is refused outright while mail and `public_site_url` are unconfigured.

## 6. Backup and restore rehearsal

Complete at least one three-piece backup before launch and know the restore order; the practical version is restoring that backup once into a test environment and starting from it. Steps in [Backup and Restore](/en/ops/backup/).

## 7. Monitoring and watchpoints

- If you want Prometheus scraping, confirm the image/build carries the `metrics` feature and `[observability.prometheus].enabled = true` — a config written against a build without the feature only produces one startup `warn`
- `/health/metrics` is not exposed to the public internet; only scrapers may reach it
- The consistency-check, cleanup, and signature-verification watchpoints for week one are collected in [Monitoring](/en/ops/monitoring/)

## 8. Multi-instance

A single instance keeps the default `profile = "single"`. When running several instances: the four cluster dependencies in place, the load balancer fronting only readiness-passing instances, and cross-instance config sync verified — the full contract and acceptance steps are in [Multi-Instance and Load Balancing](/en/deploy/multi-instance/).

## 9. Final acceptance

With the real domain, real accounts, and real clients, run through:

1. `/health` and `/health/ready` both return 200
2. A real launcher, given only the site root, auto-discovers and completes a sign-in
3. A real account joins a test server once and the skin loads
4. Upload a skin within the default limit; if you raised the limit, also confirm an over-limit file is not blocked at the proxy
5. Sign in once from two devices on different networks and check in `Admin -> Audit` that each entry records its own public IP
6. Check `Admin -> Tasks` for continuously failing tasks

## What to watch on day one

- Under `Admin -> Tasks`: whether `yggdrasil-storage-consistency-check` has failed runs
- Whether `yggdrasil-texture-cleanup` deletes an unusual number of objects
- Whether the error logs keep showing the same 4xx / 5xx classes, and whether 429s concentrate on launcher sign-ins
- Whether the mail outbox keeps failing deliveries
- Whether audit and task retention days still fit

These watchpoints are summarized in [Monitoring](/en/ops/monitoring/); the admins' routine checklist is in [Admin Console](/en/admin/#admin-routine-checklist).
