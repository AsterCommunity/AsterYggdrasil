---
title: "Docs Contributing"
description: AsterYggdrasil docs contributing guide covering placement, reader tasks, terminology, links, and validation.
---

This page is for people editing the AsterYggdrasil docs. We want every page to help the reader complete a clear task — run the service, create a profile, connect a launcher, configure public URLs, diagnose textures, back up data, or understand project boundaries — so before adding anything, confirm which reading path it belongs to.

## Decide Where It Belongs

The docs site is split into seven sections by reader role; the URL prefix matches the sidebar group:

| Section | Prefix | Readers | What goes here |
| --- | --- | --- | --- |
| Start | `/start/` | New deployers | Quick Start, the deployment chooser, common workflows |
| Players | `/players/` | Regular users | Player identities, textures and wardrobe |
| Integration | `/integration/` | Server owners, launcher authors | Launcher setup and login, Yggdrasil API, session forwarding, troubleshooting |
| Admin | `/admin/` | Instance admins | Task map, external login, texture library, bans, audit, object storage |
| Deploy | `/deploy/` | Deployers | Docker, systemd, reverse proxy, multi-instance and load balancing, API / worker separation |
| Operations | `/ops/` | Operators | First-start checks, launch checklist, monitoring, backup and restore, upgrades and version migration, troubleshooting, operations CLI |
| Reference and Project | `/reference/` | All roles | Configuration field pages, texture mechanics, FAQ, About, this guide |

When unsure, ask: **what task is the reader trying to complete?**

- "I need to run it first" → `/start/`
- "I want to use this feature" → `/players/`
- "I need launcher or server integration" → `/integration/`
- "I need production configuration" → `/deploy/` or `/reference/config/`
- "I have deployed it and need to run it" → `/ops/`
- "I do not understand the project boundary" → `/reference/about/`

Rules: scenario guides carry task steps and link to reference pages; configuration reference pages carry fields, defaults and value ranges, not deployment flows; every concept has one authoritative page, and other pages summarize and link to it.

## The Sidebar Order

The sidebar is fixed for the whole docs site and is not sorted by filename. Default order:

1. Start
2. Players
3. Integration
4. Admin
5. Deploy
6. Operations
7. Reference and Project (with the configuration tree inside)

Insert new pages where readers first need them.

## New Pages Touch Two Navigation Sources

Site navigation has two sources of truth, and adding or moving a page must update both:

1. The `sidebar` in `docs/astro.config.mjs`: the Chinese `label` plus `translations["en-US"]`; this decides sidebar grouping and order.
2. `docs/src/lib/nav-menu.ts`: one entry each in `chineseNavigation` and the English array; this decides the top navigation dropdowns.

Missing either one leaves the two locales, or the sidebar and the top navigation, inconsistent. After editing both, run the build from the validation section below and click through the entries on the Chinese and English sites.

## Keep Terminology Domain-Specific

Prefer product and UI terms. Add English or internal names on first use only when helpful.

Recommended terms:

- `site account`
- `Minecraft profile`
- `player identity`
- `profile name`
- `wardrobe`
- `skin`
- `cape`
- `texture`
- `Yggdrasil API`
- `authlib-injector`
- `public site URL`
- `skinDomains`
- `signing key`
- `audit log`

Do not mix several names for one concept on the same page — for example "Minecraft profile", then "player character", then "game profile". Explain it once, and keep the same name for the rest of the page.

Do not bring in old template or unrelated file-drive concepts such as file sharing, teams, trash, or cloud drive. When documenting stored skin/cape files, explain them as Minecraft textures, not as generic file-manager objects.

## Orient the Reader First

Long pages should start with:

- what the page covers
- when to read it
- where the reader should operate next

Suggested structure:

```md
---
title: Page Title
description: One sentence describing the page's purpose and boundaries.
---

:::tip[What this covers]
One sentence describing the boundary. Avoid repeating neighboring pages.
:::

## Quick Routing

| What you want to do | Where to go |
| --- | --- |
| ... | ... |
```

## Link Rules

Prefer absolute internal links:

```md
[Config and Keys](/en/reference/config/)
[Yggdrasil API](/en/integration/yggdrasil-api/)
[Docker Deployment](/en/deploy/docker/)
```

Same-directory links are acceptable, but avoid complex `../...` paths across directories. Absolute links are easier to read and safer when files move.

The documentation build checks internal links, anchors, and URL slash format. Keep new links consistent with the site URL convention.

## Writing Rules

- Give the conclusion before details. Put the skip permission at the top of long pages so readers who don't match can close early.
- Enumerate concretely, never summarize vaguely. List everything when the list is complete; mark open-ended lists with "e.g. / etc." and never write summary words readers cannot match their scenario against ("multiple", "rich", "powerful", "flexible", "feature-complete").
- State boundaries outright. For supported-but-incomplete capabilities, write "X is supported, but it is not yet Y". Mark behaviour easily mistaken for a bug in place: "this is by design, not a bug".
- Use tables for quick lookup and lists for steps.
- Put config keys, paths, commands, and API paths in backticks.
- Use a `caution` aside for risky operations.
- Use a `note` aside for optional background.
- Do not promise features that are not merged; end pages with actions or reasons, never slogans.
- Link to related pages instead of duplicating large blocks.
- Keep Yggdrasil protocol APIs separate from `/api/v1` site APIs; they use different response formats.

## Granularity for Configuration Docs

When documenting static configuration (the sections and keys of `config.toml`), give each section one "Option / Default / Effect" table instead of prose paragraphs. Every default in the table must match the comments in `config.example.toml` and the serde defaults in `src/config/schema.rs`; when the two sources of truth disagree, stop and check the code first instead of filling the table from memory. Runtime configuration (the settings in the admin panel) follows the declarations of the per-domain modules under `src/config/`.

## Validate Changes

After editing docs, run at least:

```bash
cd docs
bun run docs:build
```

If you changed navigation, sidebar, or the homepage, also run:

```bash
cd docs
bun run docs:dev
```

The docs site and `developer-docs/` are two Astro sites; `docs:build` builds the user docs site only. When a change affects both sites (navigation conventions, shared components, build configuration), verify with the full build chain:

```bash
cd docs
bun run docs:build:all
```

Then click through:

- homepage entries
- top navigation
- fixed sidebar
- new pages
- matching Chinese/English pages
- code blocks and tables in light/dark mode

Building is only the baseline. The real check is whether users can find the right page from the entry points.
