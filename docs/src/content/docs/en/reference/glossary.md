---
title: "Glossary"
description: "AsterYggdrasil glossary: definitions and authoritative pages for site account, Minecraft profile, wardrobe, texture hash, library_status, operator scope, master key and other core terms."
---

This page explains the terms that recur across the AsterYggdrasil docs. When you hit an unfamiliar concept, confirm its meaning here first, then jump to the matching configuration or workflow page; there is no need to read the page end to end. You do not need to memorize these terms — every entry links to its authoritative page.

## Identity and protocol

| Term | Meaning | Related docs |
| --- | --- | --- |
| Site account | The identity you use to sign in to the website and to launcher authentication. The account handles login but is not itself the in-game identity; one site account can own multiple Minecraft profiles. | [Player guide](/en/players/) |
| Minecraft profile | The in-game identity: the player name, UUID, and texture properties all hang off it. Profiles are modeled separately from accounts, so accounts and characters stay distinguishable. | [Player Identities](/en/players/profiles/) |
| Profile name | The character name shown in game. Renames are controlled: the UUID, texture bindings, and audit trail stay intact, previously issued Yggdrasil tokens are temporarily invalidated, and launchers pick up the new name via refresh. | [Player Identities](/en/players/profiles/) |
| UUID | The fixed identifier generated when a profile is created. Renames and texture changes never change it; launchers and servers use it to identify the character. | [Player Identities](/en/players/profiles/) |
| Yggdrasil protocol | The authentication protocol used by Minecraft launchers, authlib-injector, and servers. This site's protocol root is `/api/yggdrasil`; fields, status codes, and error bodies follow the authlib-injector spec and do not use the site API's unified envelope. | [Yggdrasil API](/en/integration/yggdrasil-api/) |
| authlib-injector | The injector that lets Minecraft clients use a third-party authentication server. AsterYggdrasil's protocol endpoints implement its spec. | [Integration overview](/en/integration/) |
| API Location Indication (ALI) | The response header returned by the site root: `X-Authlib-Injector-API-Location: /api/yggdrasil/`. ALI-capable launchers only need the site root address to discover the real protocol root. | [Yggdrasil API](/en/integration/yggdrasil-api/) |
| Metadata | The capability discovery document returned by `GET /api/yggdrasil`: server name, feature flags, `skinDomains`, and `signaturePublickey`. After a signing key rotation, clients must re-fetch metadata or signature checks fail. | [Yggdrasil API](/en/integration/yggdrasil-api/) |
| skinDomains | The texture URL domain whitelist inside metadata. authlib-injector checks that texture URL hosts are on the list; the server automatically includes the official Mojang domains and the host of every currently served texture URL, so only extra CDN domains need `yggdrasil_skin_domains`. | [Yggdrasil protocol config](/en/reference/config/runtime/yggdrasil/) |

## Textures

| Term | Meaning | Related docs |
| --- | --- | --- |
| Skin / cape | The two texture types. Skin canvases are multiples of `64x32` or `64x64`; cape canvases are multiples of `64x32`, with legacy `22x17` uploads padded to the standard canvas automatically. | [Textures and wardrobe](/en/players/textures/) |
| Texture hash | The SHA-256 computed over the processed PNG content, used as the last segment of the public read URL: `/api/yggdrasil/textures/{hash}`. Re-uploading a pixel-identical image lands on the same hash. | [Texture pipeline](/en/reference/textures/) |
| Wardrobe | Your personal texture library. Upload into the wardrobe first, then bind an entry to a profile's skin/cape slot; you can also copy textures in from the public texture library. Direct launcher uploads bypass the wardrobe and write to the target profile. | [Textures and wardrobe](/en/players/textures/) |
| Public texture library | The publishing layer above the wardrobe. Submitting is the intent to publish — there is no separate "make public" switch — and review decides visibility; other signed-in users can copy and report entries. | [Public texture library administration](/en/admin/texture-library/) |
| Review round | The record created by each submission to the public library. Review decisions attach to the round, not the texture: repeated submissions each carry their own independent result. | [Public texture library administration](/en/admin/texture-library/#review-rounds) |
| library_status | The texture's public-library status: `private` / `pending_review` / `published` / `rejected`. Unpublishing moves a published texture back to `private` and releases all of its profile bindings. | [Public texture library administration](/en/admin/texture-library/#review-rounds) |

## Configuration and security

| Term | Meaning | Related docs |
| --- | --- | --- |
| Static config | `config.toml` and `ASTER__` environment variables. Decides how the service starts: listen address, database, cache, object storage, rate limiting, deployment profile; changes require a restart. | [Config reference](/en/reference/config/) |
| Runtime config | Site-wide rules stored in the `system_config` table, edited from the admin panel or the Admin Config API, effective on save without a restart. | [Runtime config overview](/en/reference/config/runtime/) |
| Signing key (rotation) | The RSA keypair that signs profile properties (`hasJoined`, `profile/{uuid}?unsigned=false`); the public key is published through metadata. It cannot be hand-edited — rotate it with the `rotate_yggdrasil_signature_key` action only. | [Yggdrasil protocol config](/en/reference/config/runtime/yggdrasil/#signing-keys) |
| Sealed storage | How sensitive settings are persisted: SMTP password, signing private key, and similar values are encrypted with the master key, and the admin API only reports whether they are set, never their value. | [Auth keys and master key](/en/reference/config/auth/#sensitive-settings) |
| Master key | `[secrets] master_key`, which encrypts the secrets kept in the database (SMTP password, signing private key, external-login client secrets). Generated on first start; every instance sharing the database must use the same key, and losing it invalidates those secrets. | [Auth keys and master key](/en/reference/config/auth/#the-master-key) |
| GCRA rate limiting | The semantics behind the rate-limit tiers: while the bucket has credit, `burst_size` requests pass, then one more every `seconds_per_request` seconds, counted per client IP. Rate limiting is on by default. | [Rate limiting](/en/reference/config/rate-limit/) |
| Operator scope | The admin areas granted to the scoped `operator` role: `overview`, `users`, `profiles`, `texture_library`, `audit`, `tasks`. Without a scope, the operator sees no matching admin entry and the API rejects the request. | [Admin panel](/en/admin/) |
| Capability ban | A per-user, per-scope restriction on a specific player capability (joining servers, uploading textures, managing profiles, library interaction). Accounts, sessions, and website login are unaffected; it is not an account disable. | [Capability bans](/en/admin/user-bans/) |

## Operations

| Term | Meaning | Related docs |
| --- | --- | --- |
| Mail outbox | The persistent queue where outgoing mail is stored first and delivered by a background loop. With SMTP configured, dispatch polls every `mail_outbox_dispatch_interval_secs`; records are kept for `mail_outbox_retention_days`. | [Background tasks and maintenance](/en/reference/config/runtime/operations/) |
| Audit log | Records admin actions and key Yggdrasil protocol behavior (sign-in, join, textures, signing key rotation); filterable and CSV-exportable in the admin panel. Tokens and private keys are never written in plaintext. | [Audit and background tasks](/en/admin/audit-tasks/) |
| Background tasks | Periodic maintenance and async work run on the Forge task queue; `Admin -> Tasks` shows status and offers retry and cancel. Tasks carry lease/claim coordination, so multiple instances never run the same one twice. | [Audit and background tasks](/en/admin/audit-tasks/) |
| Maintenance tasks | The two Yggdrasil-specific periodic tasks: `yggdrasil-texture-cleanup` removes orphaned objects with no database reference, and `yggdrasil-storage-consistency-check` verifies records against stored objects. | [Audit and background tasks](/en/admin/audit-tasks/) |
| Object storage | Where processed PNG textures and uploaded avatars live: `local`, `s3`, or `minio` backends. S3/MinIO accept server-side streaming uploads only; there is no client presigned upload. | [Object storage](/en/admin/object-storage/) |
| Operations CLI | The subcommands of the same binary: `serve` (startup roles), `hash-password` (offline password hashing), `version` (build identity), and `database-migrate` (cross-database migration). | [Operations CLI](/en/ops/cli/) |
| Health probes | `/health` for liveness, `/health/ready` for readiness. Orchestrators use readiness to pull instances out of rotation; the return semantics of both probes are covered in [Runtime architecture](/en/reference/runtime-architecture/). | [Runtime architecture](/en/reference/runtime-architecture/) |
