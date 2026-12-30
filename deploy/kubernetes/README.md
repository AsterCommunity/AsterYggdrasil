# AsterYggdrasil Kubernetes 部署

这组 Kustomize 清单以 `deployment.profile = "cluster"` 部署 AsterYggdrasil，默认一个 Deployment（`serve all`），提供 `overlays/split` 拆成 API 与 worker 两个 Deployment，并提供生产示例和本地 OrbStack fixture。生产清单只管理 AsterYggdrasil 自身；外部 PostgreSQL/MySQL、Redis、S3-compatible 对象存储、Ingress controller 和 Secret 生命周期由部署者负责，Chart/Kustomize 都不会内嵌这些依赖。

目录用途：

- `base/`：Namespace、ConfigMap、Deployment、Service、PodDisruptionBudget 的公共资源。
- `overlays/production-example/`：固定镜像版本的 Pod Security Restricted Namespace、严格拓扑分散、CPU/内存 limits、Ingress 和入站 NetworkPolicy 的生产起点。
- `overlays/split/`：API / worker 两个 Deployment、各自 PDB，业务 Service 只路由 API。
- `overlays/orbstack/`：带临时 PostgreSQL、Redis、RustFS（S3-compatible）和固定本地测试 Secret 的单节点 smoke fixture，不能用于生产。
- `secret.example.yaml`：必需 Secret 键的示例，不包含在 kustomization 中。
- `ingress.example.yaml`：自定义 overlay 用的 NGINX Ingress 起点，不包含在 base 中。
- `../helm/asteryggdrasil/`：与 production overlay 表达同一运行契约的 Helm Chart。

## 部署前准备

- 准备所有副本共用的 PostgreSQL 或 MySQL（MariaDB/TiDB 不支持；MySQL 最低 8.0.19）。
- 准备 Redis，供 cache 和 config sync 使用；两个 endpoint 可以指向同一 Redis，也可以分别使用不同实例/数据库。
- 准备可写的 S3-compatible bucket（MinIO/RustFS/AWS S3 等），并准备对应 endpoint、region、bucket、base path 与凭据。使用 MinIO/S3-compatible path style 时把 `ASTER__OBJECT_STORAGE__S3__FORCE_PATH_STYLE` 设为 `"true"`。
- 通过 Secret 管理器或 GitOps 密钥方案创建名为 `asteryggdrasil-cluster` 的 Secret。必需键见下表；`secret.example.yaml` 只列出字段，不在 kustomization 中，也不应原样部署。
- 把镜像标签固定到准备上线的版本（production overlay 的 `newTag`）或 digest，不要在生产环境长期跟随浮动 tag。
- 如需指标抓取，使用带 `metrics` feature 的镜像变体，并在私有网络或反向代理后暴露 `/health/metrics`；普通镜像只含默认 features。

## 必需 Secret 键

| 键 | 用途 |
| --- | --- |
| `ASTER__DATABASE__URL` | 共享 PostgreSQL/MySQL 连接串 |
| `ASTER__CACHE__ENDPOINT` | Redis cache endpoint |
| `ASTER__CONFIG_SYNC__ENDPOINT` | Redis config sync endpoint |
| `ASTER__AUTH__JWT_SECRET` | JWT 签名密钥 |
| `ASTER__SECRETS__MASTER_KEY` | 数据库内 sealed secret 的主密钥；丢失会失去已密封 secret，必须和数据库一起备份 |
| `ASTER__OBJECT_STORAGE__S3__ACCESS_KEY_ID` | S3 access key id |
| `ASTER__OBJECT_STORAGE__S3__SECRET_ACCESS_KEY` | S3 secret access key |

这些密钥在所有副本上必须一致。`master_key` 与 `jwt_secret` 不要为每个 Pod 生成不同值。

## 应用与验证

`base/configmap.yaml` 的 S3 endpoint/region/bucket 是占位默认值，生产 overlay 或自己的 overlay 必须按实际对象存储修改（或改用 Helm values 的 `objectStorage.s3`）。先创建真实 Secret；首次部署要实际创建 Namespace，再执行 server-side dry-run 和应用——同一份 Kustomize 输出里的 Namespace 在 server-side dry-run 时不会持久化：

```bash
kubectl apply -f deploy/kubernetes/base/namespace.yaml
kubectl kustomize deploy/kubernetes/overlays/production-example
kubectl apply --dry-run=server -k deploy/kubernetes/overlays/production-example
kubectl apply -k deploy/kubernetes/overlays/production-example
kubectl -n asteryggdrasil rollout status deployment/asteryggdrasil
kubectl -n asteryggdrasil get pods,svc,pdb
```

Helm 安装：

```bash
helm upgrade --install asteryggdrasil deploy/helm/asteryggdrasil \
  --namespace asteryggdrasil \
  --create-namespace \
  --set image.digest=sha256:REPLACE_WITH_IMAGE_DIGEST \
  --set objectStorage.s3.bucket=asteryggdrasil \
  --set objectStorage.s3.endpoint=https://s3.example.com
```

## 清单边界

- 默认单 Deployment 运行 `serve all`；`overlays/split` 和 Helm `split.enabled=true` 拆成 API、worker 两个 Deployment。业务 Service 只选 API；worker 的 HTTP 只提供探针和 metrics。
- `/health` 用于 startup/liveness，`/health/ready` 用于 readiness；cluster profile 下 readiness 要求数据库和 Redis cache 健康，worker 还要求任务消费者与 leased 周期任务组健康。
- 容器以 UID/GID 10001、只读根文件系统、丢弃全部 capability、`automountServiceAccountToken: false` 运行；`/data` 和 `/tmp` 是每 Pod `emptyDir`，不放权威业务数据，因此没有 PVC。配置由环境变量注入，进程在 `/data` 里生成默认 `config.toml` 后再由环境变量覆盖。
- Pod 终止前先等待 10 秒让 endpoint 摘流量，总 `terminationGracePeriodSeconds` 为 45 秒，必须覆盖默认 20 秒排空 + 5 秒取消 + 收尾余量；不要调低于 35 秒。
- 生产示例 Deployment 使用 `DoNotSchedule` 拓扑分散，在多个可用节点间限制副本偏斜；单节点不保证副本隔离（`minDomains` 未设置时默认为 1，两个副本仍可调度到同一节点）。本地 fixture 使用 `ScheduleAnyway`。
- NetworkPolicy 默认关闭；启用后只限制入站，保留到外部数据库、Redis、S3、DNS、SMTP 和外部登录提供方的出站流量。生产 overlay 的示例允许带 `asteryggdrasil.io/ingress-access=true` 标签的 Namespace 访问 3000 端口；请给真实 Ingress controller Namespace 加标签或修改策略。
- 应用内限流按实例/共享 GCRA 计数；严格全局配额可在 Ingress、gateway 或 LB 上执行。
- 本地 fixture 的固定凭据和内存卷只用于 smoke，不用于生产。

运行 `python3 scripts/test-role-manifests.py` 验证 Helm/Kustomize 渲染、路由、worker 0 副本、HPA、敏感配置拒绝和 overlay 边界（需要 PyYAML、Helm、kubectl，不访问集群）。

安装到隔离测试 namespace 的本 checkout 镜像可用 `scripts/smoke-role-runtime.py --context CONTEXT --namespace NAMESPACE` 验证角色路由、探针、worker 0 副本、独立扩缩容和滚动更新；脚本结束保留各 2 个副本，不替代 PostgreSQL/Redis/S3 的业务恢复测试。

## API / worker 分离

默认单 Deployment 运行 `serve all`。Helm 设置 `split.enabled=true` 或 Kustomize `kubectl apply -k deploy/kubernetes/overlays/split` 后使用两个 Deployment：API 提供业务 Service 与所有 HTTP API，worker 消费后台任务并只暴露健康探针/metrics。关闭 worker HPA 后可把 `split.worker.replicaCount` 设为 0（或直接 `kubectl scale`）；HPA 当前只支持 minReplicas ≥ 1 的 CPU 扩缩。缩容前给足 `preStop + drain + cancel`。完整部署、values、升级和验证步骤见 `docs/src/content/docs/deploy/kubernetes.md`。
