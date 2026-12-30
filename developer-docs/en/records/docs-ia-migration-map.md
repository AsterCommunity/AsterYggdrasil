---
title: "Docs Site IA Restructure Migration Map"
description: "The issue #355 Phase 1 output and execution record for batches 1–7: a full inventory and disposition of user documentation pages, old-to-new URL redirect rules, the site engineering checklist, and the batch breakdown."
---

# Docs Site IA Restructure Migration Map

> Status: all migration batches (1–7) have landed; see §6 for follow-ups. New readers should start with the audit findings in issue #355, then use this page to look up where an old page went and its redirect.

This is the issue [#355](https://github.com/AsterCommunity/AsterYggdrasil/issues/355) Phase 1 output: the execution basis for aligning the docs site with the AsterDrive docs model (AsterDrive#435). Disposition markers: **keep** = content and ownership basically unchanged; **rework** = keep the subject but adjust ownership or responsibility; **shrink** = remove duplicated content and turn it into an entry/index; **split** = split into new pages by reader or responsibility; **merge** = absorb into another authoritative page; **delete** = content absorbed by the new structure, page removed with a redirect.

## 1. Baseline Status (Phase 0 Findings)

- `bun run docs:build` exited 0, starlight-links-validator passed (`errorOnRelativeLinks: true`), and 52 pages built successfully.
- The sitemap is generated built-in by Starlight 0.43 (`sitemap-index.xml`) with no explicit integration — the earlier "missing sitemap" audit finding is withdrawn.
- Link validation, Pagefind and bilingual routing all work.
- Known engineering debt: the user site had no editLink; no llms.txt; no redirect infrastructure; the logo had no light/dark variants.
- ~~"`markdown.processor: unified(...)` is the old API"~~ **Audit finding withdrawn (measured in batch 1)**: starting with Astro 7.4 the default Markdown processor is Sätteri, and `markdown.remarkPlugins`/`rehypePlugins` are the deprecated legacy path (they depend on `@astrojs/markdown-remark` being coerce-migrated and emit warnings); `processor: unified({...})` is the current recommended form. Ygg's existing form is correct; Drive's `rehypePlugins` form is the legacy shape (fixing the Drive side is outside this issue's scope).
- Every subsequent migration batch must keep this baseline green.

## 2. Target Information Architecture

| Section | Prefix | Target reader | Responsibility |
| --- | --- | --- | --- |
| Start | `/start/` | New deployers | Learn the product, get running quickly, choose a deployment method |
| Players | `/players/` | Regular users | Account mental model, player identities, textures and wardrobe |
| Integration | `/integration/` | Server owners, launcher authors, server integrators | Launcher setup and login protocol, Yggdrasil API, session forwarding, troubleshooting |
| Admin | `/admin/` | Instance admins | Admin task map, external login, bans, audit tasks, object storage, custom frontend |
| Deploy | `/deploy/` | Deployers | Docker, systemd, reverse proxy, multi-instance and load balancing, API / worker separation |
| Operations | `/ops/` | Operators | First-start check, production launch checklist, monitoring, backup and restore, upgrade and version migration, troubleshooting, operations CLI |
| Reference and Project | `/reference/` | All roles | Per-section configuration field pages, texture mechanics, FAQ, About, docs contributing |

Rules (same as Drive#435):

- Scenario guides only cover "what to accomplish, in what order, how to verify"; field details link to `/reference/`.
- Configuration reference only covers fields, defaults, environment variables and whether a restart is required; no full deployment flows.
- Each core concept has one authoritative page; other pages summarize and link to it.
- Developer content (architecture, module ownership) does not appear on the user site; the developer sub-site hosts it.
- Chinese and English pages correspond one-to-one, move together in each batch, and line counts are aligned as a drift signal.

## 3. Full Page Inventory and Disposition

The following dispositions apply to both zh and en pages; every batch changes zh + en together.

### 3.1 `guide/` (21 pages) and the home page

| Page | Lines | Current responsibility | Disposition | Target location |
| --- | --- | --- | --- | --- |
| `index.mdx` (home) | 82 | Site home and routing | Rework | Keep at `/`, rewrite hero and "start by purpose" as new section entries |
| `guide/index.md` | 53 | Usage guide overview | Delete | Content merged into the new home; `/guide` redirects to `/` |
| `guide/about.md` | 63 | Project introduction | Keep | `/reference/about/` |
| `guide/faq.md` | 66 | FAQ | Keep | `/reference/faq/` |
| `guide/docs-contributing.md` | 173 | Docs contributing guide | Phase 4 rewrite | `/reference/docs-contributing/` |
| `guide/getting-started.md` | 174 | First end-to-end run | Rework | `/start/quick-start/`; deployment details link to `/deploy/` |
| `guide/profiles.md` | 81 | Player profiles | Keep, rework | `/players/profiles/` |
| `guide/user-guide.md` | 164 | Full user manual (second doc set) | Shrink | Shrink to `/players/index.md` (mental model + entries); texture section moves to `/players/textures/`; authlib-injector connection section moves to `/integration/index`; FAQ section deleted with links to `/reference/faq` and `/integration/troubleshooting` |
| `guide/yggdrasil-textures.md` | 153 | Mixed texture mechanics + player usage | Split | Player side → `/players/textures/`; mechanics → `/reference/textures/`; moderation side → `/admin/texture-library/` |
| `guide/launcher-setup.md` | 81 | Launcher setup | Keep | `/integration/launcher-setup/` |
| `guide/launcher-login.md` | 84 | Login protocol behavior | Keep | `/integration/launcher-login/` |
| `guide/yggdrasil-api.md` | 116 | Protocol endpoint reference | Keep, rework | `/integration/yggdrasil-api/` |
| `guide/yggdrasil-forwarding.md` | 205 | Session forwarding | Keep main content | `/integration/yggdrasil-forwarding/` |
| `guide/troubleshooting.md` | 140 | Integration-side triage | Keep | `/integration/troubleshooting/` |
| `guide/admin-guide.md` | 200 | Full admin manual (second doc set) | Shrink | Shrink to `/admin/index.md` (task map); external login section → `/admin/external-auth/`; public texture library section → `/admin/texture-library/`; remaining sections become task-map entries linking authoritative pages |
| `guide/user-bans.md` | 144 | Capability bans | Keep | `/admin/user-bans/` |
| `guide/audit-tasks.md` | 73 | Audit and background tasks | Keep | `/admin/audit-tasks/` |
| `guide/storage.md` | 104 | Object storage | Keep, rework | `/admin/object-storage/` |
| `guide/custom-frontend.md` | 100 | Custom frontend | Keep main content | `/admin/custom-frontend/` |
| `guide/observability.md` | 152 | Static `[observability]` config reference | Rework | `/reference/config/observability/` (folded into the config split in batch 3) |
| `guide/configuration.md` | 626 | Full configuration reference (oversized page) | Split | Split into `/reference/config/` section pages in batch 3 (see §3.3) |

### 3.2 `deployment/` (4 pages)

| Page | Lines | Disposition | Target location |
| --- | --- | --- | --- |
| `deployment/index.md` | 131 | Rework | `/deploy/` section home; deployment shape routing content moves to `/start/choose-deployment/` |
| `deployment/docker.md` | 278 | Keep main content | `/deploy/docker/` |
| `deployment/cli.md` | 152 | Keep main content | `/deploy/cli/` |
| `deployment/upgrade-forge-beta1.md` | 99 | Rework (relocate) | `/deploy/upgrade/`: title "Upgrading to beta.3". This page is actually the beta.3 (first Forge account kernel release) upgrade guide; Forge is an underlying dependency and does not enter user-visible titles or URLs. Main content and checklist kept |

### 3.3 New pages

| Page | Source | Responsibility |
| --- | --- | --- |
| `/start/index` | New short page | Start section guide |
| `/start/choose-deployment` | New (absorbs deployment/index shape content + new routing table) | demo / local dev / single-instance Docker / cluster shape routing |
| `/start/quick-start` | Reworked from getting-started | First run; deployment details link to `/deploy/` |
| `/players/index` | Shrunk from user-guide.md | Player mental model (site account ≠ Minecraft profile, two texture routes) + entries |
| `/players/textures` | user-guide texture section + yggdrasil-textures player section | Player task page: wardrobe, public library usage, direct upload |
| `/integration/index` | New short page | Integration section guide |
| `/admin/index` | Shrunk from admin-guide.md | Admin task map |
| `/admin/external-auth` | Admin-guide "managing external login providers" section | External login provider admin task page |
| `/admin/texture-library` | Admin-guide "managing the public texture library" section + yggdrasil-textures "review, unpublish and reports" section | Public texture library admin task page |
| `/reference/index` | New short page | Reference section guide |
| `/reference/textures` | yggdrasil-textures mechanics sections | Texture processing mechanics reference (upload validation, cape compatibility, re-encoding and hash, public URL/skinDomains, storage maintenance) |
| `/reference/config/` | configuration.md split (batch 3) | Static sections: index, deployment(+config_sync), server(+worker), database, cache, config-sync, auth(+secrets), object-storage, logging, observability, network-trust, rate-limit, frontend |
| `/reference/config/runtime/` | configuration.md runtime part split (batch 3) | System settings: index, site(+branding+cors), yggdrasil(+public URL/skinDomains/signing key topics), auth(+captcha), audit, mail, texture-library(+preview), operations |

## 4. Redirect Table

Astro `redirects` configuration; zh + en are expanded automatically by flatMap with the `/en` prefix version.

| Old | New |
| --- | --- |
| `/guide` | `/` |
| `/guide/about` | `/reference/about` |
| `/guide/audit-tasks` | `/admin/audit-tasks` |
| `/guide/configuration` | `/reference/config` |
| `/guide/custom-frontend` | `/admin/custom-frontend` |
| `/guide/docs-contributing` | `/reference/docs-contributing` |
| `/guide/faq` | `/reference/faq` |
| `/guide/getting-started` | `/start/quick-start` |
| `/guide/launcher-login` | `/integration/launcher-login` |
| `/guide/launcher-setup` | `/integration/launcher-setup` |
| `/guide/profiles` | `/players/profiles` |
| `/guide/storage` | `/admin/object-storage` |
| `/guide/troubleshooting` | `/integration/troubleshooting` |
| `/guide/user-bans` | `/admin/user-bans` |
| `/guide/user-guide` | `/players` |
| `/guide/yggdrasil-api` | `/integration/yggdrasil-api` |
| `/guide/yggdrasil-forwarding` | `/integration/yggdrasil-forwarding` |
| `/guide/yggdrasil-textures` | `/players/textures` |
| `/deployment` | `/deploy` |
| `/deployment/docker` | `/deploy/docker` |
| `/deployment/cli` | `/ops/cli` (chained directly in batch 7) |
| `/deployment/upgrade-forge-beta1` | `/ops/upgrade` (chained directly in batch 7) |
| `/deploy/cli` | `/ops/cli` (batch 7) |
| `/deploy/upgrade` | `/ops/upgrade` (batch 7) |

## 5. Site Engineering Checklist

Revised checklist (component alignment removed: the diff was mostly code style and Drive-only unused announcement support, with no semantic fix to port. The markdown API migration was withdrawn: Ygg's existing `unified()` form is the Astro 7.4 recommended shape, see §1):

1. ~~markdown API migration~~ withdrawn, existing form kept ✅
2. ~~Remove `@astrojs/markdown-remark` from package.json~~ withdrawn, that dependency is the import source for `unified()` ✅
3. User site editLink added ✅ batch 1
4. `starlight-llms-txt` added ✅ batch 1 (llms.txt/llms-full.txt/llms-small.txt now ship in the build)
5. Redirect infrastructure: movedRoutes + flatMap auto-expands `/en` versions ✅ batch 2 (23 old routes ×2 languages)
6. Logo theme switching ✅ batch 1 (`logo.light`/`logo.dark` dual variants; the home hero also uses the dual-variant SVG wordmark with `hero-logo` + `dark:sl-hidden`/`light:sl-hidden`)
7. Developer sidebar pages added ✅ batch 4 (architecture fills in texture-lifecycle/texture-search/caching/logging; contributing/github-automation added under Implementation Guides; records group added for the migration map)
8. Top navigation rewritten ✅ batch 4 (`nav-menu.ts` has two navigation arrays rewritten around the six sections — this file is outside the links-validator coverage and is the second source to sync when changing pages)
9. Dependency upgrades ✅ batch 4 (astro 7.5.3, starlight 0.43.4, links-validator 0.27.2, playwright 1.66.1)
10. Railway deployment entry ✅ added in batch 3 (README bilingual deploy button + template link; rows added to the `/start/choose-deployment/` shape table and the `/deploy/` entry table)

## 6. Batch Breakdown

- **Batch 1 (engineering batch) ✅** c136bbb4: editLink, llms-txt, dual logo variants + migration map checked in. Build green, llms.txt generated, dual variants in the build output.
- **Batch 2 (IA move batch) ✅** f3f3118e: all §3 page moves, shrinks and new pages; sidebar rewritten; 23 redirects ×2 languages; all internal links updated; en moved in sync. Build green (64 content pages + 46 redirect pages), line-count ratio 0.85-1.15.
- **Batch 3 (page split batch) ✅** a32aeb57: configuration.md's 626 lines split into `/reference/config/` 19 pages ×2 languages (observability folded into the static group), `/reference/configuration` → `/reference/config` redirect, config subtree added to the sidebar, Railway entry added to README and deploy pages. Build green (100 content pages), every original section traceable.
- **Batch 4 (wrap-up batch) ✅** 185d063b: home rewritten after the Drive model (SVG wordmark + capability-list tagline + start by purpose + tip + trailing CardGrid), top navigation rewritten, docs-contributing sections rewritten, developer sidebar pages added, dependency upgrades (astro 7.5.3 / starlight 0.43.4 / links-validator 0.27.2 / playwright 1.66.1), cli typo fixed (存探活→存活探活).
- **Batch 5 (copy rewrite batch) ✅** de9c19d6: 50 pages ×2 languages rewritten in the narrative layer per docs-writing.md; quick-start separately rebuilt after Drive's quick-trial full template — welcome paragraph + three reader types + first run of the official Docker image (with the chown 10001 warning and the "why SQLite by default" decision paragraph) + account center UI paths + launcher login acceptance moment + "what next" wrap-up; the hero tagline's first-line special styling removed to match Drive.
- **Batch 5.5 (Drive structure comparison batch) ✅** c36fb7fd: four section agents compared page by page against the corresponding Drive pages — deploy (the "three things" frame, numbered scenario steps, self-check), admin (menu map, restrained stance paragraph, UI paths verified against frontend-panel i18n), start+players (three main routes, one mental model, find pages by task), integration+reference (section welcome and skip-reading hints, connection definitions, about stance close); frozen sections (offline migration 46 lines, upgrade checklist 11 items, ban error-code table) byte-for-byte unchanged; en/docker trusted proxies fact drift fixed along the way.
- **Batch 6 (API density batch) ✅** a7e31206: the `/api/v1` lists in players and admin task pages all rewritten as real UI operations (button names verified against frontend-panel i18n), with protocol endpoints kept in the integration section and the ban error-code table kept as a contract; the developer site gains the Admin API quick reference page (62 endpoints ×2 languages, moved from the old list and verified against route source semantics), and cross-site pointers use absolute URLs (same treatment as Drive). Build green; zh/en line-count ratio 0.85-1.15 all pass.
- **Batch 7 (deploy/operations split batch) ✅** 6dae6d07: split "Deployment" and "Operations" into two sections after the Drive model, aligning sidebar/top-nav labels item by item with Drive (Deployment Overview→Deployment Overview, Docker→Single-Instance Docker, API / worker separation, deployment shape chooser→Choose a Deployment, Reference→Reference and Project, en labels synced). Moved whole pages `deploy/upgrade` → `ops/upgrade` (rebuilt in Drive's style as "general upgrade flow + beta.3-specific section", with the original checklist preserved verbatim as a subsection) and `deploy/cli` → `ops/cli` (content unchanged, only cross-links followed; redirects chained directly to `/ops/`). Added ten pages ×2 languages: deploy section `deploy/multi-instance` (cluster four shared dependencies + config_sync reload hint + readiness 503 + lease/claim summary), `deploy/systemd` (single-instance systemd unit, `TimeoutStopSec` matching the two `[worker]` budgets), `deploy/roles` (serve all/api/worker role matrix and probe differences, sourced from role.rs and cli.md); operations section `ops/index`, `ops/first-check`, `ops/launch-checklist`, `ops/monitoring` (no Grafana tutorial), `ops/backup` (the backup trio and restore order), `ops/troubleshooting` (server operations side, cross-links to integration side kept in integration); start section `start/common-workflows` (scenario → one line → authoritative page table, steps not copied). No K8s page (no Helm chart/manifest deliverable). Sidebar: six deploy items + eight operations items (collapsed), five start items; `nav-menu.ts` synced; docs-contributing seven sections.
- Follow-up (outside this issue): adopt starlight-openapi on the developer site to generate a machine-aligned API reference from the OpenAPI export test, replacing the hand-maintained quick reference.

## 7. zh/en Sync Strategy

Every batch changes zh + en together; batch acceptance runs the line-count alignment check (pages touched by the batch must have a zh/en line-count ratio in 0.85-1.15; outliers are listed).

## 8. Per-Batch Acceptance Criteria

1. `bun run docs:build` exits 0 and links-validator is green.
2. Page count changes match the batch expectation (baseline 52 pages).
3. Every target in the redirect table is a real path.
4. llms.txt is generated (effective from batch 1).
5. The zh/en line-count comparison check passes (effective from batch 2).

Acceptance trusts only the actual command exit codes of the current checkout, not "it should pass".
