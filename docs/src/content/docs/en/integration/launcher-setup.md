---
title: "Launcher Setup"
description: Launcher setup guide for players and server owners covering API addresses, ALI, javaagent usage, login information, and validation checks.
---

:::tip[What this covers]
This page only covers what address to put into launchers and servers, and how to confirm sign-in works afterwards. Whatever the launcher UI calls this field, it all comes down to the same protocol root. For protocol field details, read [Launcher Login](/en/integration/launcher-login/) and [Yggdrasil API](/en/integration/yggdrasil-api/).
:::

## Get the Correct Address

Administrators first give players a public site URL, for example:

```text
https://skin.example.com
```

The matching Yggdrasil API root usually appends `/api/yggdrasil` to the site URL:

```text
https://skin.example.com/api/yggdrasil
```

There are only two ways to fill the field in, and one rule decides: if the launcher supports API Location Indication, enter the site root. AsterYggdrasil serves this header from the homepage:

```text
X-Authlib-Injector-API-Location: /api/yggdrasil/
```

If the launcher does not support ALI, enter the full `/api/yggdrasil` address. Both forms share the same precondition: the address must be publicly reachable from the player's device. When a launcher reports it cannot find the auth server, work through [Troubleshooting](/en/integration/troubleshooting/#launcher-cannot-find-the-auth-server).

## Before Players Log In

Players need at least:

- A site account.
- The site account password.
- A Minecraft profile under that account.

A site account and a Minecraft profile are two different things: the account signs you in, and the profile is your identity on servers. If the account has no Minecraft profile, launcher login may succeed but there is no usable `selectedProfile` for joining servers. Create a profile on the site first.

## Quick Launcher Reference

| Launcher capability | What to enter |
| --- | --- |
| Supports ALI | `https://skin.example.com` |
| Does not support ALI | `https://skin.example.com/api/yggdrasil` |
| Needs account identifier | Site account username or email |
| Allows profile-name login | Only after admin enables `yggdrasil_allow_profile_name_login` |

Launchers name the same field differently. Common labels include "auth server", "Yggdrasil API", "third-party login", and "authlib-injector server". Whatever the label says, the field points at the same protocol root; the only difference is whether the launcher can discover `/api/yggdrasil` on its own through ALI.

## javaagent Form

If you use authlib-injector directly as a `javaagent`:

```text
-javaagent:authlib-injector.jar=https://skin.example.com/api/yggdrasil
```

Servers should stay in online mode:

```properties
online-mode=true
enforce-secure-profile=true
```

If you temporarily disable secure profile checks, review the impact first. Troubleshooting-only settings should not remain in production configuration.

## Check After Login

After successful login, the launcher should receive:

- `accessToken`
- `clientToken`
- `availableProfiles`
- `selectedProfile`

If login succeeds but joining fails, read [Troubleshooting](/en/integration/troubleshooting/#login-succeeds-but-joining-fails).

If joining works but skins do not show, read [Troubleshooting](/en/integration/troubleshooting/#skins-or-capes-do-not-show).
