---
title: "First Start and the First Admin"
description: "AsterYggdrasil first start: how the initialization page is reached, how the first account becomes an admin, admin boundaries and email confirmation (prove/unprove), and how registration, activation, and mail depend on each other."
---

:::tip[What this page covers]
What happens the first time you open the site after deploying, how the first admin comes into existence, what is and is not special about "the first admin", how email addresses get confirmed and unconfirmed, and how to choose between registration and invitations afterwards. If the service is not running yet, start with [Getting Started](/en/start/quick-start/); if your instance is already initialized and you only need the admin boundaries or the email confirmation semantics, jump straight to the matching section.
:::

## The initialization page is reached by state

The application entry is:

```text
http://<host>:3000/app
```

Substitute your own deployment address. While the instance has no accounts at all, every panel page leads to the initialization page: fill in username, email, password, and the public site URL. After submitting, the first account automatically becomes an administrator and is signed straight into the workspace. Once initialization is done, the same address is the login page; sign in with username or email.

The only field that needs a decision is the public site URL (pre-filled with the address you are visiting right now):

- For a local trial, keep the pre-filled value. When going live behind a reverse proxy, enter the `https://` root that players and launchers actually reach — scheme and host only (port allowed), no path
- Public HTTP deployments get an in-page warning: "Use HTTPS for public deployments. HTTP is intended for localhost or private-network testing."
- Initialization happens exactly once: after any account has ever existed, the setup endpoint refuses forever (`auth.setup_already_completed`). So initialize after the reverse-proxy domain is decided, and get the public site URL right in one step. If you initialized from `3000` first, change "Public site origins" (`public_site_url`) later under `Admin -> Settings`; the field is documented in [Site and Cross-Origin](/en/reference/config/runtime/site/)

## The first admin is not special

The first account automatically becomes an administrator, but from then on it is not a privileged "root account":

- **Admins manage each other.** Any administrator can view and modify other administrators
- **The only hard boundary is the last active admin**: it cannot be disabled, demoted, or deleted. This is deliberate — the instance must always keep at least one working administrator
- **Operators manage regular users only.** An operator with user-management permissions cannot touch admin or operator accounts and cannot change anyone's roles or permissions (those operations return `403`)

Our judgement: **do not treat the first admin as a root account to be guarded.** Create a second administrator, confirm it can sign in, and only then touch admin accounts through disable or rename. The "last active admin" boundary only bites when you are about to make some account the last one.

## Email confirmation: prove and unprove

In `Admin -> Users`, open a user's detail page. Next to the email status badge there are two actions:

- **Confirm email (prove)**: assert that the address is controlled by its owner. Allowed in any state — an account waiting for its activation mail can sign in immediately once confirmed, with no waiting; sessions and in-flight links are untouched
- **Withdraw confirmation (unprove)**: the address falls back to unchecked. Every session of the account, plus pending password-reset and email-change links, ends immediately. The login page stays open. To lock an account out, disable it — withdrawal of confirmation is not that tool

Two boundaries to know in advance:

- **The initial admin's email confirmation can only be proven, never withdrawn**: withdrawing it returns `403 auth.initial_admin_email_standing_blocked`
- **Accounts created through invitations have their email confirmed from the start**: the invitation link is only ever mailed to the invited address, and receiving it is itself the proof. Invitations live under `Admin -> Users -> Invite user`

## Registration, activation, and mail

After initialization, two switches decide where new accounts come from (both under `Admin -> Settings`; the fields are documented in [Authentication and Sessions](/en/reference/config/runtime/auth/)):

- **Registration switch** (`auth_allow_user_registration`, on by default): when off, the login page shrinks to signing in, and new accounts can only be created by admin invitation
- **Activation switch** (`auth_register_activation_enabled`, off by default): when on, self-registered accounts must follow the activation mail's link and enter their password before they can sign in

Both activation and invitations depend on mail. With mail unconfigured, the server refuses to turn these switches on and says which setting to fix first; clearing the mail settings while a switch is on is refused the same way. Mail readiness takes two things: `mail_smtp_host` and `mail_from_address` (see [Mail](/en/reference/config/runtime/mail/)), plus the public site URL, because activation and invitation links point at it. The activation link lifetime `auth_register_activation_ttl_secs` defaults to 1 day and can be set anywhere from 10 minutes to 30 days.

Choose by the nature of your site:

- **A small private server**: switch registration off and run everything through invitations. The population stays controlled, and the registration surface never faces the public internet
- **A public site**: keep registration on and turn activation on. A registrant who cannot receive the activation mail would not be able to recover a forgotten password either

One more thing that is better learned now than the hard way: **while mail is unconfigured, every mail-only entry point disappears together** — no "forgot password" on the login page, and no email change in account settings. This is not a malfunction; the server refuses to offer flows it cannot deliver. To use them, configure mail first.

## What next

- Going live with HTTPS → [Choose a Deployment](/en/start/choose-deployment/) / [Reverse Proxy](/en/deploy/reverse-proxy/)
- Changing the public site URL to the production domain → [Site and Cross-Origin](/en/reference/config/runtime/site/); how texture URLs derive from it, in [Yggdrasil Protocol](/en/reference/config/runtime/yggdrasil/#public-base-url)
- Tuning registration, activation, and captcha policy → [Authentication and Sessions](/en/reference/config/runtime/auth/) / [Mail](/en/reference/config/runtime/mail/)
- Adding GitHub, Microsoft, and similar sign-ins → [External Auth Providers](/en/admin/external-auth/)
- Explaining sign-up and skin upload to players → [Player Usage](/en/players/)
- When something breaks → [FAQ](/en/reference/faq/) / [Troubleshooting](/en/integration/troubleshooting/)
