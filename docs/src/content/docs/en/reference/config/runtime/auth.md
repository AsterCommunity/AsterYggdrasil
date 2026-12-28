---
title: "Auth and Sessions"
description: "The runtime auth group and auth_captcha_* keys: registration, activation, token lifetimes, passkey, email lists and image captcha."
---

Every key here has a default and works out of the box. To tighten registration, the two keys `auth_allow_user_registration` and `auth_register_activation_enabled` are usually all you need. The image captcha only applies once its master switch is on — and that switch defaults to off.

## Site auth and sessions (auth group)

| Key | Default | Meaning |
| --- | --- | --- |
| `auth_access_token_ttl_secs` | `900` | Site access token lifetime (seconds); changes affect tokens issued afterwards |
| `auth_refresh_token_ttl_secs` | `604800` (7 days) | Site refresh token lifetime (seconds) |
| `auth_allow_user_registration` | `true` | Whether self-service registration opens after the initial setup |
| `auth_register_activation_enabled` | `false` | New registrants must activate by mail before signing in (requires mail delivery) |
| `auth_register_activation_ttl_secs` | `86400` (1 day) | How long registration stays pending activation (600–2592000 seconds) |
| `auth_user_invitation_ttl_secs` | `604800` | User invitation token lifetime (seconds) |
| `auth_contact_change_ttl_secs` | `86400` | Email-change confirmation token lifetime (seconds) |
| `auth_password_reset_ttl_secs` | `3600` | Password reset token lifetime (seconds) |
| `auth_contact_verification_resend_cooldown_secs` | `60` | Minimum interval between contact-verification mails (seconds) |
| `auth_password_reset_request_cooldown_secs` | `60` | Minimum interval between password reset requests (seconds) |
| `auth_email_code_login_enabled` | `false` | Enable email verification-code login (requires mail delivery) |
| `auth_passkey_login_enabled` | `true` | Enable passkey (WebAuthn) sign-in |
| `auth_external_first_password_required` | `true` | Accounts created by external providers must set a local password at first sign-in |
| `auth_email_code_login_allow_totp_fallback` | `false` | Allow the email code as a fallback during TOTP challenges |
| `auth_email_code_login_ttl_secs` | `600` | Login email code lifetime (seconds) |
| `auth_email_code_login_resend_cooldown_secs` | `60` | Minimum interval between login code resends (seconds) |
| `auth_local_email_allowlist` | empty | Emails and exact ASCII domains allowed to register/sign in to local accounts; empty = unrestricted |
| `auth_local_email_blocklist` | empty | Blocked emails and exact ASCII domains; the blocklist wins over the allowlist |

## Image captcha (auth_captcha_* keys)

```text
auth_captcha_enabled
auth_captcha_login_required
auth_captcha_register_required
auth_captcha_invitation_accept_required
auth_captcha_register_activation_resend_required
auth_captcha_preset
auth_captcha_ttl_secs
auth_captcha_length
auth_captcha_max_attempts
```

| Key | Default | Meaning |
| --- | --- | --- |
| `auth_captcha_enabled` | `false` | Captcha master switch |
| `auth_captcha_login_required` | `true` | Local password sign-in requires a captcha |
| `auth_captcha_register_required` | `true` | Self-service registration requires a captcha |
| `auth_captcha_invitation_accept_required` | `true` | Accepting an invitation to create an account requires a captcha |
| `auth_captcha_register_activation_resend_required` | `true` | Resending a registration activation mail requires a captcha |
| `auth_captcha_preset` | `balanced` | Rendering strength: `readable` / `balanced` / `hardened` |
| `auth_captcha_ttl_secs` | `120` | Challenge lifetime (1–3600 seconds) |
| `auth_captcha_length` | `5` | Captcha character count (4–8) |
| `auth_captcha_max_attempts` | `3` | Answers allowed per challenge (1–10) |

When enabled, every flow requires a captcha only if the master switch is on. Challenges are generated server-side; the frontend reads the public captcha policy to decide whether a flow shows one. Admins can preview the current captcha rendering through a config action:

```text
POST /api/v1/admin/config/auth_captcha/action
```
