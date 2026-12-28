---
title: "Integration"
description: "AsterYggdrasil integration section: launcher setup, login protocol, the Yggdrasil API, session forwarding and troubleshooting."
---

:::tip[What this section covers]
This section is for readers wiring AsterYggdrasil into a real environment: players and server owners who need the right address in the launcher, launcher authors aligning with the login protocol, and server integrators unifying join verification. To get sign-in working as fast as possible, go straight to [Launcher Setup](/en/integration/launcher-setup/); if something is already broken, find your symptom in [Troubleshooting](/en/integration/troubleshooting/).
:::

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

## Section guide

Route by task: match what you want to do and jump straight to that page; there is no need to read this section in order.

| What you want to do | Where to go |
| --- | --- |
| Fill in launcher addresses and verify sign-in | [Launcher Setup](/en/integration/launcher-setup/) |
| Understand the login flow, token lifetimes, server join checks | [Launcher Login](/en/integration/launcher-login/) |
| Look up protocol endpoint requests and responses | [Yggdrasil API](/en/integration/yggdrasil-api/) |
| Run or use session forwarding and texture forwarding | [Yggdrasil Forwarding](/en/integration/yggdrasil-forwarding/) |
| Login fails, cannot join, skins missing, signature errors | [Troubleshooting](/en/integration/troubleshooting/) |
