---
title: "Common Workflows"
description: "AsterYggdrasil common workflows quick reference: authoritative-page entry points for first deployment, the first admin, profiles and skins, launcher integration, the texture library, external login, upgrades, and routine checks, in usage order."
---

:::tip[How to use this page]
Find your scenario in a row, read the summary, then jump to the authoritative page and follow it. This page never duplicates steps — steps are maintained in exactly one place, the authoritative page.
:::

## Deploy and go live

| Scenario | In one line | Authoritative page |
| --- | --- | --- |
| First deployment | After running locally, pick a shape by scale: one server takes Docker, a long-lived Linux host takes systemd, managed hosting takes the Railway template | [Choose a Deployment](/en/start/choose-deployment/) / [Docker Deployment](/en/deploy/docker/) / [Single-Instance systemd](/en/deploy/systemd/) |
| Create the first admin | The first `/app` open leads straight to initialization, and the first account becomes the admin | [First Start and the First Admin](/en/start/first-admin/) |
| First acceptance after deploying | Probes, metadata, the ALI header, and a real launcher sign-in, item by item | [First-Start Checklist](/en/ops/first-check/) |
| Final round before launch | Public URLs, reverse proxy, keys, mail, and backups, item by item | [Production Launch Checklist](/en/ops/launch-checklist/) |

## Players and content

| Scenario | In one line | Authoritative page |
| --- | --- | --- |
| Create profiles, upload skins | Players create a profile in the account center and bind an upload from the wardrobe; renames keep the UUID — rename and deletion boundaries live on the Player identities page | [Player Identities](/en/players/profiles/) / [Textures and Wardrobe](/en/players/textures/) |
| Connect launchers and join servers | The launcher takes the site root (auto-discovery) or `/api/yggdrasil`, then joins a test server once | [Launcher Setup](/en/integration/launcher-setup/) |
| Open the public texture library | Turn the library on, decide whether uploads need review; reports and tags are handled in the console | [Texture Library Administration](/en/admin/texture-library/) / [Library and Preview](/en/reference/config/runtime/texture-library/) |
| Configure external login | Wire up OIDC / OAuth2 / GitHub / Google / Microsoft / QQ providers and register the callback URL | [External Auth Providers](/en/admin/external-auth/) |

## Versions and routine checks

| Scenario | In one line | Authoritative page |
| --- | --- | --- |
| Upgrade a version | Back up the trio → swap the image or binary → verify after; upgrading from beta.2 or earlier starts with the full migration checklist | [Upgrade and Version Migration](/en/ops/upgrade/) |
| Routine checks | Re-run the launch checklist periodically; keep an eye on the admin routine checklist and audit-task watchpoints | [Production Launch Checklist](/en/ops/launch-checklist/) / [Audit and Tasks](/en/admin/audit-tasks/) |
| Something broke | Service-side issues are indexed by symptom; launcher, join, and skin issues live in the integration section | [Troubleshooting](/en/ops/troubleshooting/) / integration-side [Troubleshooting](/en/integration/troubleshooting/) |
