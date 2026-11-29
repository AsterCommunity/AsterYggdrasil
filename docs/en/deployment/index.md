---
description: AsterYggdrasil deployment overview covering launch checks, public URLs, reverse proxy, persistence, backups, and validation.
---

# Deployment Overview

::: tip What this covers
This page helps you decide what to check before going live. For concrete Docker setup, read [Docker Deployment](/en/deployment/docker).
:::

## Quick Routing

| What you want to do | Where to go |
| --- | --- |
| Run it locally first | [Getting Started](/en/guide/getting-started) |
| Deploy with Docker | [Docker Deployment](/en/deployment/docker) |
| Configure public URLs | [Config and Keys](/en/guide/configuration) |
| Diagnose launcher, skin, or join issues | [Troubleshooting](/en/guide/troubleshooting) |
| Understand texture and uploaded-avatar persistence | [Object Storage](/en/guide/storage) |

## Check Before Launch

Production deployment is not finished when the container starts. AsterYggdrasil must also be reachable by launchers, Minecraft clients, and servers, so public URLs must work from outside the host.

Before launch, verify:

- The site is reachable through an HTTPS domain.
- `/api/yggdrasil` returns metadata.
- The homepage `/` keeps the `X-Authlib-Injector-API-Location` response header.
- `public_site_url` or `yggdrasil_public_base_url` can produce client-reachable texture URLs.
- `skinDomains` covers the host used by texture URLs.
- The database, `config.toml`, and object storage backend are persisted or recoverable.

## Recommended Path

1. Complete [Getting Started](/en/guide/getting-started) locally for accounts, profiles, and textures.
2. Prepare a domain name and HTTPS.
3. Mount `/data` using [Docker Deployment](/en/deployment/docker).
4. Configure `public_site_url`; use `yggdrasil_public_base_url` only when you need an advanced path or host override.
5. Log in with a real launcher and join a test server once.
6. Back up the database, `config.toml`, and object storage backend.

## Public URLs Matter Most

Texture URLs are embedded in the Yggdrasil `textures` property. Clients must receive absolute URLs, for example:

```text
https://skin.example.com/api/yggdrasil/textures/{hash}
```

If that address works only from the server host, launchers and Minecraft clients cannot load skins. In that case, check public URL and reverse proxy configuration first.

## Reverse Proxies and Security Response Headers

The app's `DefaultHeaders` middleware adds `X-Frame-Options`, `X-Content-Type-Options`, and `Referrer-Policy` to every response.

If a reverse proxy sets these same headers again with `add_header`, clients receive duplicated response headers. Nearly all Yggdrasil clients are Java-based (HMCL and others), and Java's HTTP implementation throws on **any** duplicated header name, which breaks texture loading entirely (issue #92).

The contract: every response header has exactly one owning layer.

- For headers the app already sets, the proxy should hide the app copies with `proxy_hide_header` and optionally re-add its own version with `add_header ... always`; `always` keeps security headers on proxy-generated error pages that never reach the app.
- Deployments without a reverse proxy need no extra steps; the app headers take effect directly.
- Do not reject launcher texture-upload requests at the proxy before they reach the app either. HMCL builds its multipart with a `*****<millis>*****` boundary containing non-standard characters, and strict body validation turns every upload into a proxy-generated 400. Parsing tolerance belongs to the application layer and is pinned by tests.

Verify that no response header is duplicated before launch:

```bash
curl -sD - -o /dev/null https://your-domain/api/yggdrasil/textures/{hash} | cut -d: -f1 | sort | uniq -d
```

Any output means a duplicated header that will break Java clients.

## Multiple Instance Boundary

Periodic maintenance, mail outbox dispatch, audit cleanup, and texture consistency checks have global side effects. These docs currently cover single-instance deployments.

Use `[deployment].profile = "single"` (the default) for an instance-local deployment. Use `profile = "cluster"` only with shared PostgreSQL/MySQL, Redis cache, Redis config-sync, and S3/MinIO object storage. Cluster startup rejects Redis cache construction failures and readiness returns 503 for cache degradation. Forge runtime lease/claim coordinates globally scoped background tasks without a product-level primary/follower branch.

## What to Back Up

Back up at least:

- Database.
- `config.toml` or equivalent secret/config records.
- Object storage backend. The local backend usually uses a path similar to `data/storage`; S3/MinIO deployments must back up bucket objects and matching config.

Restore the database and object storage as a set. Restoring only the database can produce missing objects; restoring only objects can produce orphan objects.
