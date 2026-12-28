---
title: "FAQ"
description: AsterYggdrasil FAQ covering accounts, profiles, launchers, textures, deployment, and current feature boundaries.
---

This page is not a full troubleshooting manual; it only answers the common questions in one place. If you are chasing a live failure, find your symptom in [Troubleshooting](/en/integration/troubleshooting/) first — faster than reading this page end to end.

## Is AsterYggdrasil a replacement for Mojang online mode?

No. It only does self-hosted Yggdrasil/authlib-injector integration: hosting your own site accounts, Minecraft profiles, and textures. Mojang official online-mode servers are not the goal of this project.

## How are site accounts and Minecraft profiles related?

In one line: accounts handle login, profiles handle joining.

Site accounts handle website login and launcher authentication; Minecraft profiles are the in-game identities, carrying a profile name, UUID, and texture properties. One site account can own multiple Minecraft profiles.

## Can profile names be changed?

Yes, but only through the user or administrator API. Controlled renames keep the UUID, texture bindings, and audit trail, then temporarily invalidate Yggdrasil tokens bound to that profile.

Do not edit names directly in the database.

## What happens when a profile is deleted?

A whole chain is handled, not just one row:

- The profile row.
- Texture rows bound to the profile.
- Texture objects that are no longer referenced.
- Yggdrasil tokens pointing to the profile.
- Audit logs.

## Why must skin URLs be public absolute URLs?

Because the reader of that URL is not your application — it is the Minecraft client and server. They run outside your process and can only load the URL embedded in the `textures` property, so that URL must be reachable from the client machine.

Local testing can skip this briefly. Production deployments must configure `public_site_url` or `yggdrasil_public_base_url`. If uploaded textures are served directly from a publicly readable object store or CDN, also configure `yggdrasil_texture_public_base_url` — note direct links bypass the server, so withdrawal/visibility/moderation no longer apply to the bucket's content; do not configure it if you need origin-level revocation.

## What is `skinDomains` for?

It is authlib-injector's texture domain allowlist. authlib-injector checks whether the texture URL host is covered by metadata `skinDomains`; AsterYggdrasil automatically includes the effective texture URL host, so you configure `yggdrasil_skin_domains` only for additional CDN or external texture domains.

## Can I use S3 or MinIO?

Yes. `local`, `s3`, and `minio` are all available object storage backends. Note that S3/MinIO uses server-side streaming uploads only and does not expose client presigned uploads.

## Can I delete texture files directly?

Not recommended. Texture objects and database rows are linked by hash and reference counts; directly deleting storage files can cause public 404s and consistency check failures.

Delete profiles, unbind textures, or delete hashes through the API.

## Do users need to log in again after signing key rotation?

Usually no. Signatures are computed when profile properties are generated and are not stored in tokens. Clients or servers may need to fetch `/api/yggdrasil` metadata again to get the new `signaturePublickey`.

## Launcher login works but no character appears. What now?

Create a profile on the site, then sign in from the launcher again. Login working means the account itself is fine — no character just means the account has no Minecraft profile yet.

## Which page should I read first?

Go by the task in front of you:

- First run: [Getting Started](/en/start/quick-start/)
- Day-to-day player usage: [User Guide](/en/players/)
- Filling in the launcher's server form: [Launcher Setup](/en/integration/launcher-setup/)
- Going to production: [Deployment Overview](/en/deploy/)
- Something broke: [Troubleshooting](/en/integration/troubleshooting/)
