---
title: "Integration"
description: "AsterYggdrasil integration section: launcher setup, login protocol, the Yggdrasil API, session forwarding and troubleshooting."
---

Welcome to the integration section.

This section is for **people wiring AsterYggdrasil into a real environment** — players and server owners who need the right address in the launcher, launcher authors aligning with the login protocol, and server integrators unifying join verification. There is no need to read it in order; jump straight to the page that matches your task.

To get sign-in working as fast as possible, go to [Launcher Setup](/en/integration/launcher-setup/); if something is already broken, find your symptom in [Troubleshooting](/en/integration/troubleshooting/).

## What "it connects" means here

AsterYggdrasil does not chase compatibility with every historical form of the address field. The integration layer keeps to one set of protocol facts:

- **One meaning per address field** — whatever the launcher UI calls it, the field always takes the same protocol root; launchers with ALI support can take the bare site URL, everyone else enters the full `/api/yggdrasil` address
- **The protocol follows the authlib-injector spec** — protocol endpoints never return the project admin API envelope; fields, status codes, and error bodies all follow the spec
- **Failures carry a clear signal** — protocol error bodies include `error` and `errorMessage`, and [Troubleshooting](/en/integration/troubleshooting/) maps each symptom to the step that failed

## One mental model: accounts and profiles

Before wiring anything up, remember one thing: **accounts handle login, profiles handle joining**.

- Site account: the identity that signs in to the website and the launcher; one account can own multiple Minecraft profiles
- Minecraft profile: the in-game identity a server sees, carrying a profile name, UUID, and texture properties

When debugging "the account logs in but nobody can join", the first step is always: check whether the account has a Minecraft profile. See [Launcher Login](/en/integration/launcher-login/).

## Find pages by task

| What you want to do | Where to go |
| --- | --- |
| Fill in launcher addresses and verify sign-in | [Launcher Setup](/en/integration/launcher-setup/) |
| Understand the login flow, token lifetimes, server join checks | [Launcher Login](/en/integration/launcher-login/) |
| Look up protocol endpoint requests and responses | [Yggdrasil API](/en/integration/yggdrasil-api/) |
| Run or use session forwarding and texture forwarding | [Yggdrasil Forwarding](/en/integration/yggdrasil-forwarding/) |
| Login fails, cannot join, skins missing, signature errors | [Troubleshooting](/en/integration/troubleshooting/) |

## Protocol root path

Launchers usually need the protocol root path:

```text
https://your-domain/api/yggdrasil
```

Launchers that support API Location Indication can also take just the site root; the home page answers with:

```text
X-Authlib-Injector-API-Location: /api/yggdrasil/
```

If you are not sure which form your launcher takes, check the quick table in [Launcher Setup](/en/integration/launcher-setup/).
