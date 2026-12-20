---
title: "About AsterYggdrasil"
description: Why AsterYggdrasil exists, what it can do today, who it is for, and which limits the current version should not hide.
---

:::tip[This is not the integration guide]
If you only want to run the service first, start with [Getting Started](/en/guide/getting-started/).

If you want to know whether this project is the right fit for your Minecraft server or skin site, keep reading.
:::

## What It Solves

AsterYggdrasil is a self-hosted Minecraft skin site and Yggdrasil/authlib-injector authentication server.

In practical terms, it lets you host account login, Minecraft profiles, skin/cape textures, launcher authentication, and server join verification on your own service instead of relying on a third-party skin site or a pile of temporary scripts.

The current code already includes:

- Site account setup, registration, login, refresh, logout, and admin bootstrap.
- The `/api/yggdrasil` protocol root with metadata, authserver, sessionserver, profile lookup, and public texture reads.
- Separate Minecraft profile records, so one site account can own multiple profiles.
- Skin/cape upload, PNG re-encoding, legacy cape compatibility, hash-based public reads, and local/S3/MinIO object storage.
- Wardrobe and public texture library workflows for submission, review, tags, copying, reports, and unpublishing.
- Scoped operators and visual captcha policy.
- Runtime config, signing key rotation, audit logs, and periodic maintenance tasks.

These are implemented backend capabilities, not roadmap promises. The docs should stay within that boundary and avoid presenting unfinished work as available functionality.

## Who It Fits

AsterYggdrasil is worth trying if you run a Minecraft server in the authlib-injector or offline-login ecosystem and want players to manage their own accounts, profile names, skins, and capes.

It also fits deployments where you want to control the database, texture files, signing keys, and backups instead of handing that state to a hosted skin site.

If you are building a custom launcher, skin site, or server panel, it can also be a Rust backend base for Yggdrasil protocol work.

It is also a good fit if you want a single-binary deployment model instead of maintaining a PHP runtime, web server modules, and a stack of extensions.

## Who Should Wait

If you need a finished commercial-grade operations panel and do not plan to validate it yourself before launch, the current version is not the right final product yet. The product frontend now covers core account, profile, wardrobe, public texture library, and admin workflows, but it is still beta.

If you need multi-instance high availability, a mature ban system, or a finished commercial operations panel, wait or plan to build that work. Object storage supports local, S3, and MinIO; textures and uploaded avatars use the same backend. S3/MinIO uses server-side streaming uploads and does not support client presigned uploads.

If your target is Mojang official online mode, AsterYggdrasil is not designed for that scenario. It targets self-hosted Yggdrasil/authlib-injector integration.

## Current Boundaries

Minecraft profile names support controlled renames through the user or administrator APIs. A controlled rename keeps the UUID, texture bindings, and audit trail, then temporarily invalidates bound Yggdrasil tokens so launchers can refresh into the new name. Do not edit names directly in the database.

Texture uploads accept PNG only. The server re-encodes uploads into sanitized PNG files and hashes the processed bytes. Raw uploads are not kept.

Public texture URLs must be absolute URLs reachable by clients. In production, configure `public_site_url` or `yggdrasil_public_base_url`; for a publicly readable object store or CDN, also configure `yggdrasil_texture_public_base_url` (direct links bypass the server: withdrawal/visibility/moderation no longer apply to the bucket's content). Without a usable public URL, profile texture responses can fail because the service cannot build a public URL.

Do not hand-edit the signing private key in the database. Use the admin config action to rotate it so the service generates and stores a matching RSA private/public key pair.

## Where To Start

- Run it first: [Getting Started](/en/guide/getting-started/).
- Learn the user flow: [User Guide](/en/guide/user-guide/).
- Integrate launchers and servers: [Yggdrasil API](/en/guide/yggdrasil-api/) and [Launcher Login](/en/guide/launcher-login/).
- Deploy it: [Docker Deployment](/en/deployment/docker/).
