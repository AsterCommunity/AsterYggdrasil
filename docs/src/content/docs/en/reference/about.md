---
title: "About AsterYggdrasil"
description: What problem AsterYggdrasil solves, who it fits, who it does not, the licence and beta reality, and the boundaries to know before deploying.
---

:::tip[This page teaches no operations]
This one reads more like the author's own account.

If you only want to run the service first, go straight to [Getting Started](/en/start/quick-start/) — this page won't help with that. If you want to judge whether this project can be handed your server today, and where it is still rough, keep reading.
:::

## What It Solves

To give players accounts, skins, and capes, a server owner usually faces two options: hand player identity to a third-party skin site, or assemble a PHP skin site plus a pile of temporary scripts. The first puts player data and texture files in someone else's hands; the second burns you out on maintenance sooner or later.

I wrote AsterYggdrasil to offer a third option: a self-hosted Minecraft skin site and Yggdrasil/authlib-injector authentication server. Account login, Minecraft identities, skin/cape textures, launcher authentication, and server join verification all live inside your own service — the database, the texture files, and the signing keys are yours.

It is not an empty shell. The current code actually ships:

- Site account setup, registration, login, refresh, logout, and admin bootstrap.
- The `/api/yggdrasil` protocol root with metadata, authserver, sessionserver, profile lookup, and public texture reads.
- Separate Minecraft profile records, so one site account can own multiple profiles.
- Skin/cape upload, PNG re-encoding, legacy cape compatibility, hash-based public reads, and local/S3/MinIO object storage.
- Wardrobe and public texture library workflows for submission, review, tags, copying, reports, and unpublishing.
- Scoped operators and visual captcha policy.
- Runtime config, signing key rotation, audit logs, and periodic maintenance tasks.

These are implemented backend capabilities, not roadmap promises. The docs hold to that boundary too: unfinished work is never presented as available functionality.

## Who It Fits

If you run a Minecraft server in the authlib-injector or offline-login ecosystem and want players to manage their own accounts, profile names, skins, and capes, AsterYggdrasil may fit you.

If you refuse to host player identity and textures on a platform you do not control, and want the database, texture files, signing keys, and backups in your own hands, AsterYggdrasil may fit you.

If you are building a custom launcher, skin site, or server panel and want a Rust backend base for Yggdrasil protocol work, AsterYggdrasil may fit you.

If you want a single-binary deployment instead of maintaining a PHP runtime, web server modules, and a stack of extensions, AsterYggdrasil may fit you.

Those "may"s are deliberate. Skin sites sit close to each server's own operating habits; deploying it once and trying it is more honest than reading ten pages of introduction.

## Who Should Wait

If you need a polished commercial-grade operations panel and do not plan to validate it yourself before launch, the current version is not a finished product yet. The product frontend covers core account, profile, wardrobe, public texture library, and admin workflows — but it is beta. That is the current state, not modesty.

If you need multi-instance high availability, a mature ban system, or a full commercial operations panel, the current version cannot carry those scenarios. Object storage supports local, S3, and MinIO; textures and uploaded avatars use the same backend. S3/MinIO uses server-side streaming uploads and does not support client presigned uploads.

If your target is Mojang official online mode, this project is not built for that scenario: it only does self-hosted Yggdrasil/authlib-injector integration.

Owning these boundaries matters. A skin site that promises too much ends up hurting players' data.

## Dual Licence, No Paid Tier

The licence, stated up front: dual-licensed under MIT / Apache-2.0. There is no paid tier and no feature wall — every capability ships with the open-source repository. To evaluate it, fork it and run it; to change it, change it.

I do not want a skin-site project that only lives while it lives in my hands. It was born because assembling skin sites by hand wears people down; if another server owner hits the same wall someday, I want them to start from something, not from zero.

## Current Boundaries

Minecraft identity names support controlled renames through the user or administrator APIs. A controlled rename keeps the UUID, texture bindings, and audit trail, then temporarily invalidates bound Yggdrasil tokens. Do not edit names directly in the database — launcher caches, tokens, server whitelists, and texture signatures will drift out of sync.

Texture uploads accept PNG only. The server re-encodes uploads into sanitized PNG files and hashes the processed bytes. Raw uploads are not kept.

Public texture URLs must be absolute URLs reachable by clients. In production, configure `public_site_url` or `yggdrasil_public_base_url`; for a publicly readable object store or CDN, also configure `yggdrasil_texture_public_base_url` (direct links bypass the server: withdrawal/visibility/moderation no longer apply to the bucket's content). Without a usable public URL, profile texture responses can fail because the service cannot build a public URL.

Do not hand-edit the signing private key in the database. Use the admin config action to rotate it so the service generates and stores a matching RSA private/public key pair.

## Where To Start

- Run it first: [Getting Started](/en/start/quick-start/).
- Learn the user flow: [User Guide](/en/players/).
- Integrate launchers and servers: [Yggdrasil API](/en/integration/yggdrasil-api/) and [Launcher Login](/en/integration/launcher-login/).
- Deploy it: [Docker Deployment](/en/deploy/docker/).
