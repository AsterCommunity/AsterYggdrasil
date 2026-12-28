---
title: "First-Start Checklist"
description: "AsterYggdrasil first-start checklist: what startup does automatically, and the probes, metadata, texture chain, and on-disk layout to verify right after starting."
---

:::tip[What this covers]
What to check right after deploying, which chores AsterYggdrasil's first start does automatically, and how to confirm the accounts, profiles, and textures chain genuinely works.
Run through the [check right after startup](#check-these-right-after-startup) and the service is genuinely ready.
:::

AsterYggdrasil's first successful start completes a batch of preparation automatically. If you just deployed, the most useful thing is to confirm readiness with the checklist below.

## What the first successful start does automatically

- When the instance has no `config.toml`, generates one from the default template and writes the generated keys back into it (`secrets.master_key`, `auth.jwt_secret`, and others)
- Connects to the database and runs the schema migrations automatically; refuses unsupported database versions (MySQL older than 8.0.19, MariaDB, TiDB)
- Ensures the Yggdrasil signing private key and public key exist
- Initializes built-in resources such as the default skins

The first registered account automatically becomes the admin: on first run, opening the app entry (`/app`) leads straight to the initialization page. The full first-run walkthrough is in [Getting Started](/en/start/quick-start/).

## Default state

- The default listen address is `127.0.0.1:3000` (`[server].host` defaults to loopback only, see [Server and Processes](/en/reference/config/server/))
- The default database is SQLite, the cache is memory, and object storage uses the local backend
- Back up the keys generated and written into `config.toml` together with the database; losing the master key invalidates the SMTP password, the signing key, and external-login client secrets, see [Auth Keys and Master Key](/en/reference/config/auth/)

## Check these right after startup

1. `GET /health` returns 200
2. `GET /health/ready` returns 200; on 503, match the stable code in the body (`database.error` / `runtime.unavailable`) against [Troubleshooting](/en/ops/troubleshooting/)
3. `config.toml` was generated in the expected directory with the generated keys written in
4. Open `/app`, finish initialization, and the first account becomes an admin able to sign into the admin console
5. `GET /api/yggdrasil` returns metadata containing `meta.serverName`, `skinDomains`, and `signaturePublickey`
6. The homepage `/` keeps the `X-Authlib-Injector-API-Location: /api/yggdrasil/` response header
7. Create a profile, upload a skin, bind it, and confirm the texture URL in the `textures` property fetches an image
8. Sign in once with a real launcher (HMCL or PCL2) pointed at the local address — this verifies authentication, profiles, and textures in one pass
9. With the local backend, the database, `config.toml`, and `storage/` all live inside the mounted data directory — nothing was written to the container layer or another disk

Items 5, 6, and 8 can be verified on a local deployment; public URLs, the reverse proxy, and `skinDomains` acceptance belong to the [Production Launch Checklist](/en/ops/launch-checklist/).

## If a check fails, look here first

- Is the working directory what you think it is? `config.toml` is located by `--config-file` / `--data-dir` or the working directory, rules in [Operations CLI](/en/ops/cli/)
- Does the data directory have write permission? The Docker image runs as UID/GID `10001:10001`, so the mounted directory needs `chown 10001:10001` (step one of [Getting Started](/en/start/quick-start/))
- The key named by the first refusal in the startup log, matched against the [configuration reference](/en/reference/config/)
- Still stuck: follow the order in [Troubleshooting](/en/ops/troubleshooting/)
