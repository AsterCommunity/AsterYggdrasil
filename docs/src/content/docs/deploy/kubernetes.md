---
title: "Kubernetes 部署"
description: 使用 Helm 或 Kustomize 在 Kubernetes 上部署 AsterYggdrasil cluster profile，配置外部 PostgreSQL/MySQL、Redis、S3-compatible 存储、探针、HPA、API/worker 分离和升级边界。
---

仓库同时提供 Helm Chart（`deploy/helm/asteryggdrasil/`）和 Kustomize 清单（`deploy/kubernetes/`）。两种入口都以[多实例与负载均衡](/deploy/multi-instance/)的 cluster 契约为前提，只管理 AsterYggdrasil 自身，不接管生产 PostgreSQL/MySQL、Redis、对象存储、Ingress controller 或证书控制器的生命周期。外部数据库、Redis 和对象存储是权威状态，把它们绑进应用 Chart 会让应用升级、回滚和卸载同时影响数据服务，也很难覆盖托管数据库、云对象存储和现有 Redis 集群。

## 部署前必须准备

1. 所有副本共用的 PostgreSQL 或 MySQL（MariaDB/TiDB 不支持；MySQL 最低 8.0.19）。
2. Redis，供 cache 和 config-sync 使用；两个 endpoint 可以指向同一 Redis，也可以使用两个独立实例。
3. 一个所有副本可写的 S3-compatible bucket（AWS S3、MinIO、RustFS 等），以及对应 endpoint、region、bucket、base path 和凭据。
4. 一组在所有副本上完全一致的 Secret，至少包含下表字段；`auth.jwt_secret` 与 `secrets.master_key` 必须和数据库一起备份。
5. 使用 Ingress 时：一个已安装的 controller、域名和 TLS Secret。
6. 如需指标：使用带 `metrics` feature 的镜像变体，并把 `/health/metrics` 限制在私有网络或反向代理之后；默认镜像不带 metrics feature。

| Secret 键 | 用途 |
| --- | --- |
| `ASTER__DATABASE__URL` | 共享 PostgreSQL/MySQL 连接串 |
| `ASTER__CACHE__ENDPOINT` | Redis cache endpoint |
| `ASTER__CONFIG_SYNC__ENDPOINT` | Redis config-sync endpoint |
| `ASTER__AUTH__JWT_SECRET` | 面板会话与 Yggdrasil token 的 JWT 签名密钥 |
| `ASTER__SECRETS__MASTER_KEY` | 数据库内 sealed secret 的主密钥；丢失会失去已密封的外部登录 secret、SMTP 密码和签名私钥 |
| `ASTER__OBJECT_STORAGE__S3__ACCESS_KEY_ID` | S3 access key id |
| `ASTER__OBJECT_STORAGE__S3__SECRET_ACCESS_KEY` | S3 secret access key |

Secret 默认名为 `asteryggdrasil-cluster`（字段示例见 `deploy/kubernetes/secret.example.yaml`）；Helm 用 `existingSecret` 改名。Chart 和 Kustomize 都不会创建 Secret，也不接收明文数据库密码、Redis 密码或对象存储密钥作为普通 values。

## 为什么使用 Deployment

AsterYggdrasil 的 `serve` 角色不依赖 Pod 身份或本地持久状态：HTTP 请求无状态，后台任务和周期维护通过共享数据库上的 Forge runtime lease/claim 协调，所有权威数据在外部 PostgreSQL/MySQL 与 S3-compatible 对象存储中。因此这里使用普通 `Deployment`，默认两个副本，可直接配合 HPA 扩缩容；`/data` 与 `/tmp` 只是每 Pod 的 `emptyDir`，用来放进程生成的默认配置和上传/预览临时 staging，不需要 PVC。单机 SQLite + 本地材质目录仍然使用 [Docker 部署](/deploy/docker/)或 [systemd 部署](/deploy/systemd/)。

## 拓扑：单 Deployment 与 API / worker 分离

- **默认单 Deployment（`serve all`）**：一个进程同时服务产品 HTTP 和消费后台任务，适合不需要独立扩缩 worker 的集群。Helm 默认 `split.enabled=false`，Kustomize 默认 `base/`。
- **API / worker 分离**：Helm 设置 `split.enabled=true` 后生成 `<fullname>-api` 与 `<fullname>-worker` 两个 Deployment；Kustomize 使用 `deploy/kubernetes/overlays/split`。业务 Service 只选择 `app.kubernetes.io/component=api`；worker 的 HTTP 只暴露 `/health`、`/health/ready` 和（启用时的）`/health/metrics`，不要把用户流量或反代 upstream 指向 worker。
- **HPA**：Helm 单 Deployment 用 `autoscaling.enabled`，拆分后用 `split.api.autoscaling` / `split.worker.autoscaling`；启用后 HPA 接管副本数，Deployment 不再写固定 `replicas`。worker 可以手动缩到 0：先关闭 worker HPA（`split.worker.autoscaling.enabled=false`，Kustomize 则可直接缩 Deployment/使用副本配置），再把 `split.worker.replicaCount` 设为 0；任务留在持久队列，API 继续服务。HPA 模板只配置 CPU 指标且 schema 要求 `minReplicas >= 1`，不支持自动缩到 0；恢复时重新设置副本数或重新启用 HPA。缩容前必须留足 `preStopDelaySeconds + drain_timeout_secs + cancellation_timeout_secs`。
- **探针**：startup 与 liveness 使用 `/health`，readiness 使用 `/health/ready`。cluster profile 下 readiness 要求数据库与 Redis cache 健康；worker 还要求队列消费者和 leased 周期任务组正常。初始化完成前所有探针返回 503；优雅关闭开始后 readiness 转 503、liveness 保持 200。
- **优雅终止**：容器收到 SIGTERM 前先执行 `preStop` 等待（默认 10 秒）让 endpoint 摘流量，`terminationGracePeriodSeconds` 默认 45 秒，必须覆盖应用 `[worker]` 的 `drain_timeout_secs`（默认 20）+ `cancellation_timeout_secs`（默认 5）+ 收尾余量；schema 拒绝低于 35 秒的值。
- **安全上下文**：Pod 默认非 root UID/GID 10001、`seccompProfile: RuntimeDefault`；容器只读根文件系统、禁止提权、丢弃全部 capability；`automountServiceAccountToken: false`。

## Helm

Chart 位于 `deploy/helm/asteryggdrasil/`。前提是先创建 `asteryggdrasil-cluster` Secret，并确认外部依赖可达：

```bash
helm upgrade --install asteryggdrasil deploy/helm/asteryggdrasil \
  --namespace asteryggdrasil \
  --create-namespace \
  --set image.digest=sha256:REPLACE_WITH_IMAGE_DIGEST \
  --set objectStorage.s3.bucket=asteryggdrasil \
  --set objectStorage.s3.endpoint=https://s3.example.com \
  --set objectStorage.s3.region=us-east-1
```

常用 values：

| values | 默认 | 说明 |
| --- | --- | --- |
| `replicaCount` | `2` | 单 Deployment 模式副本数；`autoscaling.enabled=true` 时被 HPA 接管 |
| `image.repository` / `tag` / `digest` | `ghcr.io/astercommunity/asteryggdrasil` / `v0.1.0-beta.5` / 空 | 生产建议固定 digest；`tag` 使用带 `v` 的发布 tag；metrics 变体可用 `v0.1.0-beta.5-metrics` 或自行构建的 tag |
| `existingSecret` | `asteryggdrasil-cluster` | 外部 Secret 名 |
| `objectStorage.backend` | `s3` | `s3` 或 `minio`；`minio` 必须设置 endpoint |
| `objectStorage.s3.*` | `bucket: asteryggdrasil`、`region: us-east-1`、空 endpoint/basePath、`forcePathStyle: false` | 非敏感 S3 坐标，渲染进 ConfigMap；access key 与 secret 只在 Secret |
| `config.extra` | `{}` | 额外非权威静态配置，渲染为 ConfigMap 中的 `ASTER__*` 键 |
| `service` / `ingress` | ClusterIP 80 / 关闭 | Service 端口与可选 Ingress |
| `podDisruptionBudget` | 开启，`minAvailable: 1` | `minAvailable`/`maxUnavailable` 必须且只能设置一个；拆分模式每个角色单独设置 |
| `autoscaling` | 关闭 | 单 Deployment 的 HPA CPU 利用率 |
| `split.enabled` / `split.api` / `split.worker` | 关闭 | 独立 API/worker Deployment 的副本、资源、调度、PDB、HPA |
| `networkPolicy` | 关闭 | 启用后允许同 Release Pod 互访，可选额外入口来源；不限制出站 |
| `topologySpread` | 默认 `ScheduleAnyway` | 生产多节点建议 `DoNotSchedule` |
| `probes` / `resources` / `terminationGracePeriodSeconds` | 默认值见 `values.yaml` | 按负载和集群容量调整 |

Helm Chart 的模板校验会拒绝：同时缺少镜像 tag/digest、`minReplicas > maxReplicas`、PDB 两个字段同时设置、非法 `objectStorage.backend`、空 bucket、`minio` 缺 endpoint，以及通过 `config.extra` 或 `extraEnv` 覆盖 Chart 管理的 cluster/监听/缓存/config-sync/对象存储键或敏感密钥（包括大小写、`.`/`__` 和数组下标别名）。`extraEnvFrom` 引用的外部内容无法在模板阶段读取，应用启动和只读配置加载会拒绝归一化冲突，且错误中不输出值。`podLabels` 不能设置 `app.kubernetes.io/name`、`app.kubernetes.io/instance`、`app.kubernetes.io/component`。

## Kustomize

```bash
# 先创建真实 Secret；base/configmap.yaml 的 S3 endpoint/region/bucket 是占位值，按实际对象存储修改
kubectl apply -f deploy/kubernetes/base/namespace.yaml
kubectl kustomize deploy/kubernetes/overlays/production-example
kubectl apply --dry-run=server -k deploy/kubernetes/overlays/production-example
kubectl apply -k deploy/kubernetes/overlays/production-example
kubectl -n asteryggdrasil rollout status deployment/asteryggdrasil
```

- `deploy/kubernetes/base/`：cluster profile 的单 Deployment + Service + PDB + ConfigMap。
- `deploy/kubernetes/overlays/production-example/`：Pod Security Restricted Namespace 标签、固定版本镜像、`DoNotSchedule` 拓扑分散、CPU/内存 limits、NGINX Ingress 和只限制入站的 NetworkPolicy 起点；应用前替换域名、TLS Secret、IngressClass、网络入口 Namespace 标签和对象存储坐标。
- `deploy/kubernetes/overlays/split/`：API 与 worker 两个 Deployment 及各自 PDB；业务 Service 只路由 API。
- `deploy/kubernetes/overlays/orbstack/`：单节点本地 smoke fixture，带临时 PostgreSQL、Redis、RustFS 和固定测试凭据，不能用于生产；验证步骤见该目录 README。

首次部署要让 Namespace 真实存在后再 server-side dry-run 整个 overlay：同一份 Kustomize 输出中的 Namespace 在 rehydration/dry-run 时不会持久化，否则后续 namespaced 资源会因为 Namespace 不存在而报错。

## 公开 URL、Ingress 与网络

Ingress 只负责把流量送到 AsterYggdrasil 的 Service；客户端可达的公开地址仍要通过运行时配置确认：

- `public_site_url` 和/或 `yggdrasil_public_base_url` 生成客户端可访问的材质 URL 与 metadata 地址。
- `yggdrasil_skin_domains` 覆盖材质 URL 的 host。
- `/api/yggdrasil` 返回 metadata，首页保留 `X-Authlib-Injector-API-Location` 响应头。
- 反向代理/Ingress 要保留真实 `Host`、公网协议和可信代理链。`[network_trust].trusted_proxies` 默认是 `["private"]`，覆盖集群内私有地址的 Ingress controller；如果入口代理从公网或预设之外地址连接，需要按实际代理 hop 配置可信网段。共享网络或 VPC 中不要把任意 peer 的转发头当真，参见[多实例与负载均衡](/deploy/multi-instance/)。
- NetworkPolicy 默认只限制入站，保留到外部数据库、Redis、对象存储、DNS、SMTP 和外部登录提供方的出站；启用默认拒绝出站前必须逐项列出真实依赖和端口。

## 升级、配置与运维边界

- **升级前**：所有角色使用同一个版本的二进制一起滚动；应用启动时数据库迁移在跨进程锁内串行执行，不需要手工指定某个角色先迁移。新迁移锁定期间可能拉长 startup（默认 startupProbe 每 2 秒、60 次失败，约 120 秒），大库升级要给足这个窗口或临时调大 `probes.startup.failureThreshold`。
- **滚动更新**：API/worker 都是无状态进程，应用不要求 sticky session；更新期间 `Service` 只把 readiness 成功的 Pod 放进 endpoints。Deployment 滚动由 `strategy` 的滚动更新策略控制，不受 PDB 限制；PDB 约束的是通过 Eviction API 发起的自愿驱逐（例如节点 drain）。不论滚动还是驱逐，都要给 `terminationGracePeriodSeconds` 留足排空时间，不要用 `kubectl delete pod --force` 跳过排空。
- **配置变更**：`config.extra` 与 Chart 管理的 ConfigMap 值变化会通过 `checksum/config` 触发 Pod 滚动；Secret 变化不会自动滚动既有 Pod，更新 Secret 后执行 `kubectl rollout restart deployment/...` 让所有副本重新读取。
- **Secret 轮换**：更换 `secrets.master_key` 会让数据库内已密封 secret 无法打开；不要直接轮换。更换 `auth.jwt_secret` 会使所有现有会话/token 失效；确认所有副本同步更换并重启。
- **对象存储**：所有材质/头像都在 S3-compatible bucket 中，数据库与 bucket 必须成组备份恢复，见[备份与恢复](/ops/backup/)和[对象存储](/admin/object-storage/)。
- **指标与日志**：默认镜像不启用 metrics exporter；`[observability]` 配置经环境变量 `ASTER__OBSERVABILITY__*` 或 `config.extra` 提供，Prometheus 抓取路径 `/health/metrics` 应只允许采集端访问。监控面板见[监控](/ops/monitoring/)。
- **本地验收**：`kubectl apply --dry-run=server` 之后，真实集群上至少确认所有副本 `/health/ready` 为 200、启动器可登录、材质上传/公开读取可跨副本、管理端修改运行时配置后其他副本无需重启生效、停掉 Redis 后 readiness 转 503 并恢复、以及同一轮周期任务只有一个实例产出记录。完整验收见[多实例与负载均衡](/deploy/multi-instance/#上线验收)。

## 本地校验

不连接业务集群也可以渲染并做 schema 校验（需要 Helm、kubectl、Python 3 和 PyYAML 6.0.3）：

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

CI 的 Kubernetes Manifests workflow 会渲染默认、拆分、HPA、Ingress/NetworkPolicy、digest 等 Helm 组合和全部 Kustomize overlay，用固定版本 kubeconform 做严格 schema 校验，并运行 `scripts/test-role-manifests.py` 的负面组合测试。完整 Chart values 见 `deploy/helm/asteryggdrasil/README.md` 与 `values.yaml`，清单边界见 `deploy/kubernetes/README.md`。
