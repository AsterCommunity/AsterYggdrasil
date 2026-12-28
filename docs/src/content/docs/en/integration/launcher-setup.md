---
title: "Launcher Setup"
description: Launcher setup guide for players and server owners covering API addresses, ALI, javaagent usage, login information, and validation checks.
---

:::tip[The short version]
Whatever the launcher UI calls this field, it always takes the same protocol root: launchers with API Location Indication (ALI) support take the bare site URL, everyone else enters the full `/api/yggdrasil` address. For protocol field details, read [Launcher Login](/en/integration/launcher-login/) and [Yggdrasil API](/en/integration/yggdrasil-api/).
:::

## Prepare an Account Before Connecting

Players need at least:

- A site account.
- The site account password.
- A Minecraft profile under that account.

A site account and a Minecraft profile are two different things: the account signs you in, and the profile is your identity on servers. If the account has no Minecraft profile, launcher login may succeed but there is no usable `selectedProfile` for joining servers. Create a profile on the site first.

## Get the Public Site URL

Administrators first give players a public site URL, for example:

```text
https://skin.example.com
```

The matching Yggdrasil API root usually appends `/api/yggdrasil` to the site URL:

```text
https://skin.example.com/api/yggdrasil
```

There are only two ways to fill the field in, and one rule decides: if the launcher supports API Location Indication (ALI), enter the site root. AsterYggdrasil serves this header from the homepage:

```text
X-Authlib-Injector-API-Location: /api/yggdrasil/
```

If the launcher does not support ALI, enter the full `/api/yggdrasil` address. Both forms share the same precondition: the address must be publicly reachable from the player's device. When a launcher reports it cannot find the auth server, work through [Troubleshooting](/en/integration/troubleshooting/#launcher-cannot-find-the-auth-server).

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

## Verify With a Real Login Before Launch

Before going live, verify with the launcher you actually ship:

1. After entering the address, the launcher completes adding the auth server.
2. Signing in with the site account succeeds, and the launcher receives `accessToken`, `clientToken`, `availableProfiles`, and `selectedProfile`.
3. Picking a profile and starting the game, joining a server works.
4. Skins and capes render correctly in game.

If step 2 fails, read [Launcher Login Fails](/en/integration/troubleshooting/#launcher-login-fails); if step 3 fails, read [Login Succeeds but Joining Fails](/en/integration/troubleshooting/#login-succeeds-but-joining-fails); if step 4 fails, read [Skins or Capes Do Not Show](/en/integration/troubleshooting/#skins-or-capes-do-not-show).
