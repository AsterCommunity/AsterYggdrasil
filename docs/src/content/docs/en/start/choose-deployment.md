---
title: "Choose a Deployment"
description: "Pick how AsterYggdrasil should run based on scale and purpose: online demo, local development, single-instance Docker, or cluster, plus where to go once deployed."
---

:::tip[This page only routes]
Full deployment steps live in the [Deployment Overview](/en/deploy/). This page helps you pick one main path by scale and environment, then sends you straight there. Rule out the simplest cases first: if this is a development or evaluation run on your own machine, there is nothing to choose, so go straight to [Quick Start](/en/start/quick-start/). If you only want to see the UI and flows, the [online demo](https://demo.yggdrasil.astercosm.com/) needs nothing installed.
:::

## Which shape fits

| Your situation | Recommended shape | Scenario page |
| --- | --- | --- |
| You only want to see the UI and flows | Online demo | Visit the [demo instance](https://demo.yggdrasil.astercosm.com/) (Railway-hosted, PostgreSQL + persistent volume) |
| You want hosted one-click deployment | Railway template | [Deploy on Railway](https://railway.com/deploy/asteryggdrasil) (PostgreSQL + persistent volume provisioned; you still own the pre-launch checks) |
| Development or evaluation on your machine | Local single instance | [Quick Start](/en/start/quick-start/) (`cargo run`, SQLite + in-memory cache) |
| Production on one server | Single-instance Docker | [Docker Deployment](/en/deploy/docker/) |
| Multiple instances sharing state, high availability | Cluster | Read [cluster prerequisites](#cluster-prerequisites) first, then [Multi-Instance and Load Balancing](/en/deploy/multi-instance/) |
| Already running a Kubernetes cluster | Cluster + Helm/Kustomize | [Kubernetes Deployment](/en/deploy/kubernetes/) |

For a first production deployment, prefer single-instance Docker. For development or evaluation, just run locally; the default SQLite + in-memory cache needs nothing extra installed. If SQLite plus local files is acceptable, stay single-instance; go cluster only when you need horizontal scaling or multi-instance resilience — cluster requires all four shared dependencies at once and refuses to start if any is missing, so there is no reason to take on those four dependencies without a real multi-instance need. If you would rather not manage a server, take the Railway template and still work through the pre-launch checks in the [Deployment Overview](/en/deploy/).

## Single instance vs cluster

Pick the run strategy in the `[deployment]` static config:

- `profile = "single"` (default): one process, local per-instance dependencies allowed (SQLite, in-memory cache, local files), with cache falling back to memory on failure.
- `profile = "cluster"`: multiple instances sharing state; readiness returns 503 when Redis is degraded or unhealthy. Forge runtime lease/claim coordinates periodic tasks, the mail outbox, audit cleanup and texture consistency jobs, so there is no product-level primary/follower split.

## Cluster prerequisites

`cluster` requires all four shared dependencies at once; if any is missing, startup refuses and lists each one:

- PostgreSQL/MySQL database (version requirements in the [Deployment Overview](/en/deploy/#supported-databases))
- `cache.backend = "redis"` (with `endpoint`)
- `config_sync.backend = "redis"` (with `endpoint`)
- `object_storage.backend = "s3"` or `"minio"`

Field definitions live in the [configuration reference](/en/reference/config/).

## Database support

| Database | Support |
|---|---|
| SQLite | Supported (default, fits single instances) |
| PostgreSQL | Supported |
| MySQL | Supported, minimum **8.0.19** |
| MariaDB | Not supported |
| TiDB | Not supported |

After connecting and before running any migration, the service checks the server version: MySQL below 8.0.19, MariaDB (even over a `mysql://` URL), TiDB, and servers whose version cannot be read are all refused at startup with the reason stated, and the database is left untouched.

Why: AsterForge relies on `CHECK` constraints that MySQL only enforces from 8.0.16, and on derived-table row constructors from 8.0.19; MariaDB and TiDB use different version schemes, and expression indexes plus those SQL features behave incompatibly.

## After deployment

- What to confirm item by item before launch → "Confirm before launch" in the [Deployment Overview](/en/deploy/)
- Command-line entry points for migrations and password hashing → [Operations CLI](/en/ops/cli/)
- Day-to-day operations after going live → [Operations Overview](/en/ops/)
- Version upgrades → [Upgrading to beta.3](/en/ops/upgrade/)
