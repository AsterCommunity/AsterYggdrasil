---
title: "Runtime Overview"
description: "Runtime settings (system_config) are managed in groups through the Admin Config API and take effect on save. This page indexes the group field pages."
---

Runtime settings live in the `system_config` table: site-wide rules adjusted through the admin surface after startup, taking effect on save (hot reload), no restart. In other words, every key in this section can be changed while the service is running — no maintenance window needed.

## How to change them

Through the Admin Config API:

```text
GET    /api/v1/admin/config
GET    /api/v1/admin/config/schema
PUT    /api/v1/admin/config/{key}
DELETE /api/v1/admin/config/{key}
POST   /api/v1/admin/config/yggdrasil/action
```

Writes pass through typed normalizers/validators. Do not bypass the service layer to write `system_config` directly.

In multi-instance deployments, saved changes reach the other instances through a `[config_sync]` reload hint (see [Deployment and Config Sync](/en/reference/config/deployment/)).

## Group index

| Group | Page | Covers |
| --- | --- | --- |
| site, branding, cors | [Site and CORS](/en/reference/config/runtime/site/) | Public origins, site title and branding, Gravatar, runtime CORS |
| yggdrasil | [Yggdrasil Protocol](/en/reference/config/runtime/yggdrasil/) | Protocol policy, upload switches, token policy, public URLs, skinDomains, signing keys |
| auth, auth_captcha_* | [Auth and Sessions](/en/reference/config/runtime/auth/) | Registration, activation, token lifetimes, captcha, passkey, email allowlists |
| audit | [Audit](/en/reference/config/runtime/audit/) | Audit switch, retention, recorded-action allowlist |
| mail | [Mail](/en/reference/config/runtime/mail/) | SMTP, sender, mail templates |
| texture_library, texture_preview | [Library and Preview](/en/reference/config/runtime/texture-library/) | Library switch and review, preview rendering parameters |
| operations | [Tasks and Maintenance](/en/reference/config/runtime/operations/) | Outbox and task dispatch, concurrency and retention, maintenance interval |

Division of labour with static config: what the service must know before it starts goes into static `config.toml` (see the [Configuration Reference](/en/reference/config/)); rules adjusted while running live in this section.
