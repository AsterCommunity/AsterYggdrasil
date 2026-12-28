---
title: "Mail"
description: "The runtime mail group: SMTP settings, the configured test, and the ten mail templates."
---

Not planning to send mail? This page owes you one fact: registration activation and email-code login depend on mail delivery, and the admin API refuses to enable them until delivery is configured. To send mail, set the `mail_smtp_host` and `mail_from_address` keys first — both together count as configured.

## SMTP settings

| Key | Default | Meaning |
| --- | --- | --- |
| `mail_smtp_host` | empty | SMTP server hostname |
| `mail_smtp_port` | `587` | SMTP port |
| `mail_smtp_username` | empty | SMTP auth username |
| `mail_smtp_password` | empty (sealed, write-only) | SMTP auth password, encrypted with `secrets.master_key` |
| `mail_from_address` | empty | From address |
| `mail_from_name` | `AsterYggdrasil` | From display name |
| `mail_security` | `true` | Whether transport is encrypted: port 465 uses implicit TLS; on other ports STARTTLS is used when enabled |

Mail delivery counts as configured only when both `mail_smtp_host` and `mail_from_address` are set (the public config exposes `mail_configured`; `mail_links_available` also needs `public_site_url`). Until then, the external providers' "create the account after email confirmation" behaves as "create on first sign-in", and sign-ins that need a confirmed address fail with `mail.not_configured`. Registration activation and email-code login also depend on mail: the admin API refuses to enable them before delivery is configured (see [Auth and Sessions](/en/reference/config/runtime/auth/)).

## Mail templates

The ten mail kinds (registration activation, email-change confirmation/notice, password reset/notice, external auth email verification, login email code, user invitation, taken-address notice, new sign-in method notice) each have a `mail_template_<code>_subject` / `mail_template_<code>_html` pair, with defaults packaged into the binary. The admin Mail page can edit templates and send test mails.
