---
title: "Integration"
description: "AsterYggdrasil integration section: launcher setup, login protocol, the Yggdrasil API, session forwarding and troubleshooting."
---

This section is for readers wiring AsterYggdrasil into a real environment: players, server owners, launcher authors, and service integrators.

## Protocol root path

Launchers usually need the protocol root path:

```text
https://your-domain/api/yggdrasil
```

Launchers that support API Location Indication can also take just the site root; the home page answers with:

```text
X-Authlib-Injector-API-Location: /api/yggdrasil/
```

## Section guide

| What you want to do | Where to go |
| --- | --- |
| Fill in launcher addresses and verify sign-in | [Launcher Setup](/en/integration/launcher-setup/) |
| Understand the login flow, token lifetimes, server join checks | [Launcher Login](/en/integration/launcher-login/) |
| Look up protocol endpoint requests and responses | [Yggdrasil API](/en/integration/yggdrasil-api/) |
| Run or use session forwarding and texture forwarding | [Yggdrasil Forwarding](/en/integration/yggdrasil-forwarding/) |
| Login fails, cannot join, skins missing, signature errors | [Troubleshooting](/en/integration/troubleshooting/) |
