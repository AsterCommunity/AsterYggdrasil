---
title: "Kubernetes Deployment"
description: Deploy AsterYggdrasil cluster profile on Kubernetes with Helm or Kustomize, external PostgreSQL/MySQL, Redis and S3-compatible storage, probes, HPA, API/worker split and upgrade boundaries.
---

The repository ships both a Helm chart (`deploy/helm/asteryggdrasil/`) and Kustomize manifests (`deploy/kubernetes/`). Both entry points assume the cluster contract from [Multi-Instance and Load Balancing](/en/deploy/multi-instance/) and manage only AsterYggdrasil itself — not production PostgreSQL/MySQL, Redis, object storage, the Ingress controller or the certificate controller. External databases, Redis and object storage hold authoritative state; bundling them into the application chart would let application upgrades, rollbacks and uninstalls affect data services, and would not cover managed databases, cloud object storage or existing Redis clusters.

## Prerequisites

1. One PostgreSQL or MySQL shared by all replicas (MariaDB/TiDB are unsupported; MySQL 8.0.19 or newer).
2. Redis for cache and config-sync; the two endpoints may point at the same Redis or two separate instances.
3. One writable S3-compatible bucket (AWS S3, MinIO, RustFS, etc.) with its endpoint, region, bucket, base path and credentials.
4. One set of Secrets shared by every replica with the keys below; back up `auth.jwt_secret` and `secrets.master_key` together with the database.
5. For Ingress: a controller, a domain and a TLS Secret.
6. For metrics: use an image variant with the `metrics` feature and restrict `/health/metrics` to a private network or reverse proxy; the default image has no metrics feature.

| Secret key | Purpose |
| --- | --- |
| `ASTER__DATABASE__URL` | Shared PostgreSQL/MySQL connection URL |
| `ASTER__CACHE__ENDPOINT` | Redis cache endpoint |
| `ASTER__CONFIG_SYNC__ENDPOINT` | Redis config-sync endpoint |
| `ASTER__AUTH__JWT_SECRET` | JWT signing secret for panel sessions and Yggdrasil tokens |
| `ASTER__SECRETS__MASTER_KEY` | Master key for secrets sealed in the database; losing it loses sealed external-auth secrets, SMTP passwords and the signing private key |
| `ASTER__OBJECT_STORAGE__S3__ACCESS_KEY_ID` | S3 access key id |
| `ASTER__OBJECT_STORAGE__S3__SECRET_ACCESS_KEY` | S3 secret access key |

The default Secret name is `asteryggdrasil-cluster` (example fields in `deploy/kubernetes/secret.example.yaml`); Helm renames it via `existingSecret`. Neither the chart nor Kustomize creates Secrets or accepts plaintext database/Redis/object-storage credentials as ordinary values.

## Why Deployment

AsterYggdrasil `serve` roles need neither stable Pod identity nor local persistent state: HTTP requests are stateless, background tasks and periodic maintenance coordinate through Forge runtime lease/claim in the shared database, and all authoritative data sits in external PostgreSQL/MySQL and S3-compatible object storage. The manifests therefore use ordinary `Deployment` resources (two replicas by default) that scale cleanly with HPA; `/data` and `/tmp` are per-Pod `emptyDir` volumes for the process-generated default config and upload/preview staging, with no PVC required. Single-host SQLite + local textures remain on [Docker Deployment](/en/deploy/docker/) or [systemd deployment](/en/deploy/systemd/).

## Topology: single Deployment and API / worker split

- **Default single Deployment (`serve all`)**: one process serves product HTTP and consumes background tasks; suits clusters that do not need separate worker scaling. Helm defaults to `split.enabled=false`; Kustomize uses `base/`.
- **API / worker split**: Helm `split.enabled=true` creates `<fullname>-api` and `<fullname>-worker` Deployments; Kustomize uses `deploy/kubernetes/overlays/split`. The business Service selects only `app.kubernetes.io/component=api`; worker HTTP exposes only `/health`, `/health/ready` and, when enabled, `/health/metrics` — never route user traffic or reverse-proxy upstreams to workers.
- **HPA**: in Helm use `autoscaling.enabled` for the single Deployment and `split.api.autoscaling` / `split.worker.autoscaling` for the split roles. When enabled, the HPA owns the replica count and the Deployment omits fixed `replicas`. Workers may be scaled to zero manually: disable the worker HPA (`split.worker.autoscaling.enabled=false`; for Kustomize scale the Deployment or edit its replicas), then set `split.worker.replicaCount` to 0. Tasks wait in the durable queue and API stays available. The HPA template only configures CPU metrics and the schema requires `minReplicas >= 1`, so automatic scale-to-zero is not supported; restore replicas or re-enable the HPA to scale back up. Allow `preStopDelaySeconds + drain_timeout_secs + cancellation_timeout_secs` before scaling down.
- **Probes**: startup and liveness use `/health`; readiness uses `/health/ready`. Under cluster profile, readiness requires healthy database and Redis cache; worker additionally requires live queue consumers and the leased periodic-task group. Before initialization every probe returns 503; during graceful shutdown readiness turns 503 while liveness stays 200.
- **Graceful termination**: before SIGTERM the container runs a `preStop` wait (10 seconds by default) so endpoints drain; `terminationGracePeriodSeconds` defaults to 45 seconds and must cover the app's `[worker]` `drain_timeout_secs` (default 20) + `cancellation_timeout_secs` (default 5) plus margin. The schema rejects values below 35.
- **Security context**: Pods run as non-root UID/GID 10001 with `seccompProfile: RuntimeDefault`; containers use a read-only root filesystem, disallow privilege escalation and drop all capabilities; `automountServiceAccountToken: false`.

## Helm

The chart lives in `deploy/helm/asteryggdrasil/`. Create the `asteryggdrasil-cluster` Secret first and make sure external dependencies are reachable:

```bash
helm upgrade --install asteryggdrasil deploy/helm/asteryggdrasil \
  --namespace asteryggdrasil \
  --create-namespace \
  --set image.digest=sha256:REPLACE_WITH_IMAGE_DIGEST \
  --set objectStorage.s3.bucket=asteryggdrasil \
  --set objectStorage.s3.endpoint=https://s3.example.com \
  --set objectStorage.s3.region=us-east-1
```

Common values:

| Value | Default | Meaning |
| --- | --- | --- |
| `replicaCount` | `2` | Single-Deployment replicas; HPA owns it when `autoscaling.enabled=true` |
| `image.repository` / `tag` / `digest` | `ghcr.io/astercommunity/asteryggdrasil` / `v0.1.0-beta.6` / empty | Pin a digest in production; `tag` uses the `v`-prefixed release tag; for metrics use `v0.1.0-beta.6-metrics` or a self-built tag |
| `existingSecret` | `asteryggdrasil-cluster` | External Secret name |
| `objectStorage.backend` | `s3` | `s3` or `minio`; `minio` requires an endpoint |
| `objectStorage.s3.*` | `bucket: asteryggdrasil`, `region: us-east-1`, empty endpoint/basePath, `forcePathStyle: false` | Non-sensitive S3 coordinates rendered into the ConfigMap; keys stay in the Secret |
| `config.extra` | `{}` | Extra non-authoritative static config rendered as `ASTER__*` ConfigMap keys |
| `service` / `ingress` | ClusterIP 80 / disabled | Service port and optional Ingress |
| `podDisruptionBudget` | enabled, `minAvailable: 1` | Exactly one of `minAvailable`/`maxUnavailable`; each split role configures its own |
| `autoscaling` | disabled | HPA CPU target for the single Deployment |
| `split.enabled` / `split.api` / `split.worker` | disabled | Independent API/worker Deployment replicas, resources, scheduling, PDB and HPA |
| `networkPolicy` | disabled | When enabled allows same-release Pods and optional extra ingress sources; egress stays unrestricted |
| `topologySpread` | `ScheduleAnyway` | Prefer `DoNotSchedule` on multi-node production clusters |
| `probes` / `resources` / `terminationGracePeriodSeconds` | see `values.yaml` | Tune for load and cluster capacity |

Chart-time validation rejects: neither image tag nor digest, `minReplicas > maxReplicas`, both PDB fields set, invalid `objectStorage.backend`, empty bucket, `minio` without an endpoint, and overriding chart-managed cluster/listener/cache/config-sync/object-storage keys or sensitive secrets through `config.extra` or `extraEnv` (including case, `.`/`__` and array-index aliases). Contents brought in through `extraEnvFrom` cannot be read at template time; startup and read-only config loading reject normalized collisions without printing values. `podLabels` cannot set `app.kubernetes.io/name`, `app.kubernetes.io/instance` or `app.kubernetes.io/component`.

## Kustomize

```bash
# Create the real Secret first; S3 endpoint/region/bucket in base/configmap.yaml are placeholders.
kubectl apply -f deploy/kubernetes/base/namespace.yaml
kubectl kustomize deploy/kubernetes/overlays/production-example
kubectl apply --dry-run=server -k deploy/kubernetes/overlays/production-example
kubectl apply -k deploy/kubernetes/overlays/production-example
kubectl -n asteryggdrasil rollout status deployment/asteryggdrasil
```

- `deploy/kubernetes/base/`: cluster-profile single Deployment + Service + PDB + ConfigMap.
- `deploy/kubernetes/overlays/production-example/`: Pod Security Restricted Namespace labels, pinned image, `DoNotSchedule` topology spread, CPU/memory limits, NGINX Ingress and ingress-only NetworkPolicy starting point. Replace hostname, TLS Secret, IngressClass, ingress Namespace label and object-storage coordinates before applying.
- `deploy/kubernetes/overlays/split/`: two Deployments and per-role PDBs; the business Service routes only to API.
- `deploy/kubernetes/overlays/orbstack/`: single-node local smoke fixture with temporary PostgreSQL, Redis, RustFS and fixed local test credentials; never use in production. Follow its README.

Create the Namespace before server-side dry-running the whole overlay: a Namespace in the same Kustomize output is not persisted during rehydration/dry-run, so namespaced resources fail with Namespace-not-found if it does not exist yet.

## Public URLs, Ingress and networking

Ingress only forwards traffic to the AsterYggdrasil Service; client-reachable public addresses still come from runtime settings:

- `public_site_url` and/or `yggdrasil_public_base_url` produce texture and metadata URLs clients can reach.
- `yggdrasil_skin_domains` covers the host used by texture URLs.
- `/api/yggdrasil` returns metadata and `/` keeps the `X-Authlib-Injector-API-Location` response header.
- Ingress/reverse proxy must preserve the real `Host`, public scheme and trusted proxy chain. `[network_trust].trusted_proxies` defaults to `["private"]`, covering in-cluster private Ingress controller addresses; proxies connecting from public or out-of-preset addresses must be listed by their real hop addresses. On shared networks or VPCs do not trust arbitrary peer forwarding headers; see [Multi-Instance and Load Balancing](/en/deploy/multi-instance/).
- NetworkPolicy by default restricts only ingress, leaving egress to external database, Redis, object storage, DNS, SMTP and external identity providers open; before default-deny egress, enumerate every real dependency and port.

## Upgrades, configuration and operations boundaries

- **Before upgrading**: roll every role to the same binary version together; startup database migrations serialize under a cross-process lock, so no specific role has to migrate first. Lock contention can extend startup (default startupProbe is every 2 seconds with 60 failures, about 120 seconds); give large-database upgrades that window or temporarily raise `probes.startup.failureThreshold`.
- **Rolling updates**: API and worker processes are stateless and require no sticky sessions; the Service only adds readiness-passing Pods to endpoints. Deployment rollouts are controlled by the Deployment rolling-update strategy, not by the PDB; the PDB constrains voluntary evictions through the Eviction API (for example node drains). Both rollouts and evictions still need enough `terminationGracePeriodSeconds` for draining; do not use `kubectl delete pod --force` to skip draining.
- **Config changes**: `config.extra` and chart-managed ConfigMap changes roll Pods via `checksum/config`; Secret changes do not roll existing Pods automatically — run `kubectl rollout restart deployment/...` after updating the Secret so every replica reloads it.
- **Secret rotation**: rotating `secrets.master_key` makes sealed secrets in the database unreadable; do not rotate it casually. Rotating `auth.jwt_secret` invalidates every current session/token; change and restart all replicas together.
- **Object storage**: all textures/avatars live in the S3-compatible bucket; back up and restore database and bucket as a set. See [Backup and Restore](/en/ops/backup/) and [Object Storage](/en/admin/object-storage/).
- **Metrics and logs**: the default image does not enable metrics exporters; provide `[observability]` through `ASTER__OBSERVABILITY__*` environment variables or `config.extra`, and restrict `/health/metrics` to scrapers. See [Monitoring](/en/ops/monitoring/) for the dashboard.
- **Local acceptance**: after `kubectl apply --dry-run=server`, verify in a real cluster that every replica's `/health/ready` is 200, a launcher can sign in, texture upload/public reads work across replicas, runtime config edits in the admin console take effect on other replicas without restart, stopping Redis turns readiness 503 and recovers, and each periodic task round produces records on only one instance. Full acceptance is in [Multi-Instance and Load Balancing](/en/deploy/multi-instance/#acceptance).

## Local validation

Render and schema-check without touching a business cluster (requires Helm, kubectl, Python 3 and PyYAML 6.0.3):

```bash
helm lint --strict deploy/helm/asteryggdrasil
helm template asteryggdrasil deploy/helm/asteryggdrasil --namespace asteryggdrasil > /tmp/asteryggdrasil-helm.yaml
helm template asteryggdrasil deploy/helm/asteryggdrasil \
  --namespace asteryggdrasil \
  --set split.enabled=true > /tmp/asteryggdrasil-helm-split.yaml
kubectl kustomize deploy/kubernetes > /tmp/asteryggdrasil-base.yaml
kubectl kustomize deploy/kubernetes/overlays/production-example > /tmp/asteryggdrasil-production.yaml
python3 scripts/test-role-manifests.py
```

The Kubernetes Manifests CI workflow renders default, split, HPA, Ingress/NetworkPolicy and digest Helm combinations plus every Kustomize overlay, runs strict schema validation with a pinned kubeconform, and executes the negative combination tests in `scripts/test-role-manifests.py`. Full chart values are in `deploy/helm/asteryggdrasil/README.md` and `values.yaml`, manifest boundaries in `deploy/kubernetes/README.md`.
