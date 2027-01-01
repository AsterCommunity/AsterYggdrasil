---
title: "Getting Started"
description: "Run AsterYggdrasil on your machine: start the backend, create the first admin, verify the Yggdrasil metadata, then watch your skin land on your own character in a launcher."
---

Welcome to AsterYggdrasil 🌟

This is a self-hosted Minecraft skin site and authentication server — deploy it on your own server and player accounts, profiles and skins are carried by your own service, not by a third-party skin site, with join verification that no longer rests on Mojang online mode.

It fits three kinds of people:

- Server owners who want to manage player identities through their own skin site instead of third-party skin stations or premium online mode
- Operators who want to give players a complete launcher login, skin showcase and public texture library experience
- Deployers who want full control over account data, signing keys and audit records

This page gets the service running locally and walks all the way to **watching your skin land on your own character in a launcher**. All you need is a machine that runs Docker and one `docker run` — we have tried to make sure you don't have to set up a database, Redis or anything else first.

If you only want to look around, the [online demo](https://demo.yggdrasil.astercosm.com/) needs nothing installed. Already comfortable with Docker and reverse proxies? Jump straight to the [Deployment Overview](/en/deploy/).

Heading into production? Still run through this page first, then continue to [Docker Deployment](/en/deploy/docker/). A validated local flow saves you from debugging public URLs, the reverse proxy, and launcher integration all at once.

Let's go.

## 1. Start the Backend

The simplest path is running the official Docker image directly. Inside the image the process runs as a non-root `aster` user (UID/GID `10001:10001`), so prepare the host directory, align the ownership, and then hand it to the container:

```bash
mkdir -p ./data
sudo chown -R 10001:10001 ./data
docker run -d \
  --name asteryggdrasil \
  -p 3000:3000 \
  -e ASTER__SERVER__HOST=0.0.0.0 \
  -e ASTER__DATABASE__URL="sqlite:///data/asteryggdrasil.db?mode=rwc" \
  -v "$(pwd)/data:/data" \
  ghcr.io/astercommunity/asteryggdrasil:edge
```

:::note[Why the chown to 10001 is required]
UID `10001` (`aster`) is the user writing to `/data` inside the image. If you mount a directory owned by your current shell user directly, the container cannot write `config.toml`, the SQLite file or the temp directories at startup, and exits with a permission error.
:::

The first start generates `config.toml`, the SQLite database and the runtime directories inside `/data` (backed by `./data/` on the host). The default listen address:

```text
http://127.0.0.1:3000
```

Health check endpoints:

```text
GET /health
GET /health/ready
```

Once the server is up, hit `GET /health` once before moving on; every later step assumes the service is running. The fuller write-up and the Compose example live in [Docker Deployment](/en/deploy/docker/).

**Why SQLite instead of PostgreSQL by default?** Because it drops the trial threshold to nearly zero: no extra database service to deploy, the whole site is one container plus a `data/` directory. Our call: **seeing your skin on your own server first** matters more than **forcing you to install a database first**. Once production data grows, switching to PostgreSQL is always available — AsterYggdrasil ships a [cross-database migration tool](/en/ops/cli/), so the initial choice does not lock you in.

## 2. Create the First Admin

The server is up, but it has no accounts yet. Open the app entry:

```text
http://127.0.0.1:3000/app
```

On first run this goes straight into the initialization flow: create the first account on the page and it automatically becomes the administrator. From then on the same address is the sign-in page; sign in with username or email.

The admin uses the admin console inside the app to configure public URLs, Yggdrasil policy, signing keys, audit logs and background tasks.

## 3. Verify the Yggdrasil Metadata

This is the "identity card" every launcher will read. After startup, open:

```text
GET /api/yggdrasil
```

The response is authlib-injector metadata, not the project API envelope. It should contain:

- `meta.serverName`
- `meta.implementationName` (configurable through `yggdrasil_implementation_name`, default `AsterYggdrasil`)
- `meta.implementationVersion` (the fixed implementation identifier `1.0.0`, not the deployment version)
- `meta.feature.non_email_login`
- `skinDomains`
- `signaturePublickey`

The site root `/` answers with:

```text
X-Authlib-Injector-API-Location: /api/yggdrasil/
```

ALI-capable launchers can take just the site address and discover the real Yggdrasil API root on their own. Keep this response header intact when the reverse proxy goes live.

## 4. Create Your First Character

Sign in with the admin account and open the `Player identities` page in the account center to create a profile. The profile is the identity launchers and servers actually see: player name, UUID and texture properties all live on it.

Enter a name to create the profile. The default allows 3–16 ASCII letters, digits or underscores. Administrators can [change the naming rule](/en/reference/config/runtime/yggdrasil/#player-name-rule).

The name can change later: a rename keeps the UUID, the texture bindings and the audit trail, and bound launcher tokens are temporarily invalidated so launchers pick up the new name after re-login. One line you should not cross: **never edit the database directly** — launcher caches, allowlists and the audit trail all reference that name, and bypassing the API leaves them out of sync.

## 5. Dress the Character

Still in the account center, open the wardrobe page:

1. Upload a skin PNG (`64x32` or `64x64`)
2. Bind it to the profile you just created

That's the whole flow. The server re-encodes every upload into a safe PNG before storing, so re-uploading the same file stably lands on the same address.

## 6. Sign In From a Launcher and See the Skin

This is the acceptance moment for the whole chain. Open any authlib-injector-capable launcher (HMCL and PCL2 both work) and add the auth server:

```text
http://127.0.0.1:3000/api/yggdrasil
```

Sign in with your admin account, pick the character you created, and enter a local world (or press F5 for the second-person view). If the skin shows up, the full chain — browser, database, texture storage and the Yggdrasil protocol — works end to end; a real deployment then only adds the public URL and reverse proxy layer, and that layer has the [Deployment Overview](/en/deploy/) checklist behind it.

When sign-in fails, it is usually the address or a missing profile; find your symptom in [Troubleshooting](/en/integration/troubleshooting/).

## 7. Configure the Public URL

Skip this while playing on one machine. Real launchers, real servers or anyone from the outside need absolute, client-reachable URLs inside the `textures` property, which takes:

```text
public_site_url
```

When the Yggdrasil API lives on a separate path or domain, also set the advanced override `yggdrasil_public_base_url`. Field definitions are in the [configuration reference](/en/reference/config/runtime/site/).

## 8. The Local Docs Site

This step only concerns the docs site itself: you need it to browse or edit these pages locally. Running just the skin site means you can stop after the previous step.

```bash
cd docs
bun install
bun run docs:dev
```

Building the docs:

```bash
cd docs
bun run docs:build
```

## What Next

With it running, here is what you probably want next:

- Going live with HTTPS → [Choose a Deployment](/en/start/choose-deployment/) / [Docker Deployment](/en/deploy/docker/)
- Opening registration and the public texture library for players → [Auth and Sessions settings](/en/reference/config/runtime/auth/) / [Texture Library Administration](/en/admin/texture-library/)
- Connecting external login (GitHub, Microsoft, and friends) → [External Auth Providers](/en/admin/external-auth/)
- Players asking how to upload skins → [Player Usage](/en/players/)
- Managing a crowd of users and profiles → [Admin Console](/en/admin/)
- Something broke → [Troubleshooting](/en/integration/troubleshooting/) / [FAQ](/en/reference/faq/)

Or, if you want to understand the project first: [About AsterYggdrasil](/en/reference/about/).

**Put the skin site and authentication back on your own server** — that is why we built AsterYggdrasil. Enjoy.
