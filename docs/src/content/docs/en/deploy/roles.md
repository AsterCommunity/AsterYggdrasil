---
title: "API / Worker Roles"
description: "Responsibility boundaries of the serve all/api/worker process roles, probe behaviour per role, shared configuration, and when splitting is worth it."
---

`aster_yggdrasil`, `aster_yggdrasil serve`, and `aster_yggdrasil serve all` all mean the same thing: one process runs the full service. A single instance on SQLite + in-memory cache + local storage does not need role separation.

| Command | Responsibility |
| --- | --- |
| `serve all` (default) | One process serves product HTTP traffic and consumes background tasks |
| `serve api` | Serves product HTTP traffic only: site API, Yggdrasil protocol endpoints, panel, texture reads, health probes. Background tasks stay queued and are not claimed |
| `serve worker` | Consumes background tasks only; HTTP serves health probes |

How many processes of each role run is a deployment-topology decision; no configuration field chooses for you. With `cargo run`, pass subcommands after `--`, for example `cargo run -- serve api`.

## When splitting is worth it

- Keep the default `all` on a single instance. Splitting does **not** raise task concurrency: `background_task_max_concurrency` (default 4) is the same ceiling for one process and the whole cluster, see [Tasks and Maintenance](/en/reference/config/runtime/operations/).
- HTTP traffic grows and you want to scale the API horizontally: the `api` role claims no tasks, so adding api processes is safe; point the reverse-proxy upstream at all of them.
- Task backlog or batch maintenance should not share resources with live traffic: deploy a separate `worker` so task execution stays off the API process's budgets.

Before pointing several processes at one database, confirm you actually need multi-instance: cross-host or shared-dependency deployments must satisfy the cluster prerequisites, see [Multi-Instance and Load Balancing](/en/deploy/multi-instance/).

## Probe behaviour differs by role

| Probe | `api` role | `worker` / `all` role |
| --- | --- | --- |
| `/health` (liveness) | 200 once initialization completes; stays 200 while draining | 200 only once initialization completed and task consumers run normally; stays 200 while draining |
| `/health/ready` (readiness) | 200 once initialization completes and draining has not started | Additionally requires queue consumers and the leased scheduled task group to run normally |

- Before initialization completes, every role answers 503 — orchestrators never send traffic to a process that has not finished assembly.
- A `worker` whose consumers have not started or whose claims fail is misconfigured: both probes fail, and it never pretends to be healthy.
- When graceful shutdown begins, readiness flips to 503 (leaving rotation) while liveness stays 200 (draining is not force-killed). The two `[worker]` shutdown budgets apply to all three roles alike, see [Runtime Architecture](/en/reference/runtime-architecture/#what-happens-on-shutdown).

## What every role shares

- **One static configuration**: `config.toml` (or the same set of `ASTER__*` overrides). Database, cache, and object storage must point at the same targets; `secrets.master_key` and `auth.jwt_secret` are identical on every process sharing one database, see [Auth Keys and Master Key](/en/reference/config/auth/).
- **One binary version**: all processes run the same build and are upgraded together, see [Upgrade and Version Migration](/en/ops/upgrade/).
- **Startup migrations coordinate themselves**: schema migrations at startup take a cross-process lock, so processes started simultaneously serialize; no manual ordering needed.
- **Reverse proxy fronts api only**: a `worker`'s HTTP surface is health probes; never point user traffic or a proxy upstream at a worker.

## Splitting under systemd

Under systemd, write one unit per role with `ExecStart` using `serve api` and `serve worker` respectively; `User`, `WorkingDirectory`, `TimeoutStopSec`, and the other fields stay the same. The unit walkthrough is in [Single-Instance systemd Deployment](/en/deploy/systemd/). Kubernetes deployments use Helm `split.enabled=true` or Kustomize `overlays/split` to create two independent Deployments with independent HPA scaling; see [Kubernetes Deployment](/en/deploy/kubernetes/).

## Acceptance

1. `api` process: `/health/ready` returns 200, and a real launcher completes a sign-in.
2. `worker` process: `/health/ready` returns 200; periodic and user-visible tasks show as executed under `Admin Console -> Tasks`.
3. Stop the `worker`: tasks queue up while synchronous API operations are unaffected; restarting the `worker` resumes processing.
4. Remove an `api` instance: the `worker` keeps consuming tasks while users are served by the remaining `api` instances.
