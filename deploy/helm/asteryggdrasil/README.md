# AsterYggdrasil Helm Chart

这个 Chart 只部署 AsterYggdrasil（`deployment.profile = "cluster"`），不安装 PostgreSQL/MySQL、Redis、对象存储、Ingress controller 或证书控制器。外部数据库、两份 Redis endpoint（cache 与 config sync，可指向同一实例）和 S3-compatible 对象存储是所有副本共享的权威状态，Chart 只在 values 里声明非敏感端点、在 `existingSecret` 中引用连接串与密钥。

## 前置条件

- Kubernetes 1.27 或更高版本。
- 所有副本共用的 PostgreSQL 或 MySQL（MariaDB/TiDB 不支持；MySQL 最低 8.0.19）。
- Redis（cache 与 config sync 使用同一实例或两个独立 endpoint 均可）。
- 一个可写的 S3-compatible bucket 和对应 access key；MinIO/S3 使用 path-style 时在 values 里开启 `objectStorage.s3.forcePathStyle`。
- 已创建的 Secret，默认名为 `asteryggdrasil-cluster`，字段见 `../../kubernetes/secret.example.yaml`：数据库 URL、cache/config-sync Redis URL、`auth.jwt_secret`、`secrets.master_key`、S3 access key 与 secret key。所有副本必须使用完全相同的 `jwt_secret` 与 `master_key`。
- 使用 Ingress 时，需要已安装并正确配置 controller；Chart 只提供标准 Ingress 资源。
- 如果要启用 `metrics` 指标，使用带对应 feature 的镜像变体（例如 `*-metrics` 或自行构建），并把 scrape 路径放在网络边界之后。

## 安装

生产环境应先固定镜像版本或 digest：

```bash
helm upgrade --install asteryggdrasil deploy/helm/asteryggdrasil \
  --namespace asteryggdrasil \
  --create-namespace \
  --set image.digest=sha256:REPLACE_WITH_IMAGE_DIGEST \
  --set objectStorage.s3.bucket=asteryggdrasil \
  --set objectStorage.s3.endpoint=https://s3.example.com \
  --set objectStorage.s3.region=us-east-1
```

如果 Secret 使用其他名称，设置 `existingSecret`。Chart 不接收数据库密码、Redis 密码、JWT secret、master key 或 S3 密钥作为普通 values；请用 External Secrets、Sealed Secrets、SOPS 或集群现有密钥方案创建 Secret。

## 关键边界

- 默认单 Deployment 以 `serve all` 运行；设置 `split.enabled=true` 后创建独立 `Deployment`：`<fullname>-api` 运行 `serve api`，`<fullname>-worker` 运行 `serve worker`。业务 Service 只选择 API；worker 的 HTTP 只用于 `/health`、`/health/ready` 和 metrics。关闭 worker HPA 后可把 `split.worker.replicaCount` 设为 0（HPA 当前只支持 minReplicas ≥ 1 的 CPU 扩缩），API 保持同步服务。
- `autoscaling.enabled=true`（单 Deployment）或 `split.{api,worker}.autoscaling.enabled=true`（拆分模式）创建 HPA 并省略 Deployment 的固定 `replicas`；`minReplicas` 不得大于 `maxReplicas`。
- `/health` 作为 startup/liveness probe，`/health/ready` 作为 readiness probe。cluster profile 下 readiness 同时要求数据库、Redis cache 与进程角色就绪；worker 还要求队列消费者和 leased 周期任务组正常。
- `/data` 与 `/tmp` 是 Pod 本地 `emptyDir`，只放配置生成文件和临时上传/预览 staging；业务数据在外部 PostgreSQL/MySQL 与 S3-compatible 对象存储里，不需要 PVC。容器以非 root UID/GID 10001 和只读根文件系统运行。
- Pod 收到终止信号前先执行 `preStopDelaySeconds`（默认 10 秒）让 endpoint 摘流量；总 `terminationGracePeriodSeconds` 默认 45 秒，必须覆盖应用 `[worker]` 的 `drain_timeout_secs`（默认 20）+ `cancellation_timeout_secs`（默认 5）+ 摘流量等待。schema 拒绝低于 35 秒的值。
- `objectStorage.backend` 只允许 `s3` 或 `minio`；`objectStorage.s3.bucket` 必填；`minio` 必须提供 endpoint。S3 密钥只从 `existingSecret` 注入。
- `networkPolicy.enabled=false` 默认关闭，因为 Chart 不知道实际 Ingress Namespace；启用后始终允许同一 Release 的 Pod 互访；`allowSameNamespace` 控制是否额外放行整个 Namespace，入口来源通过 `networkPolicy.ingressFrom` 增加。NetworkPolicy 不限制出站，启用默认拒绝出站前必须完整列出 DNS、数据库、Redis、对象存储、外部登录提供方和 SMTP 依赖。
- `config.extra`、`extraEnv` 和 `extraEnvFrom` 可补充非权威配置（如 `ASTER__LOGGING__LEVEL`），但 cluster profile、监听地址、缓存/config-sync 后端、对象存储坐标及敏感密钥等 Chart 管理项始终由 ConfigMap、Secret 和显式 env 注入，不能在模板阶段被覆盖。环境变量名大小写和 `__`/`.` 路径拼写按应用解析规则视为同一配置项；Chart 会拒绝管理字段别名。`extraEnvFrom` 引用的外部内容无法在模板阶段读取，应用启动和只读配置加载会拒绝归一化冲突，且错误不包含值。
- `podLabels` 只能增加非 selector 标签，不能设置 `app.kubernetes.io/name`、`app.kubernetes.io/instance` 或 `app.kubernetes.io/component`。
- `networkPolicy.ingressFrom`、`podAnnotations`、资源、调度、PDB、Ingress、HPA、对象存储坐标和镜像 tag/digest 均可通过 values 调整；Chart 不提供 PostgreSQL、Redis 或对象存储 subchart。

## 渲染验证

```bash
helm lint --strict deploy/helm/asteryggdrasil
helm template asteryggdrasil deploy/helm/asteryggdrasil --namespace asteryggdrasil
helm template asteryggdrasil deploy/helm/asteryggdrasil \
  --namespace asteryggdrasil \
  -f deploy/helm/asteryggdrasil/ci/ingress-network-policy-values.yaml
helm template asteryggdrasil deploy/helm/asteryggdrasil \
  --namespace asteryggdrasil \
  -f deploy/helm/asteryggdrasil/ci/split.values.yaml
```

运行 `python3 scripts/test-role-manifests.py` 验证渲染、路由、worker 0 副本、HPA、PDB、敏感环境变量拒绝和 Kustomize overlay（需要 PyYAML、Helm、kubectl，不访问集群）。

## API / worker 分离

Helm 设置 `split.enabled=true`；Kustomize 使用 `kubectl apply -k deploy/kubernetes/overlays/split`。两个角色共享同一份 ConfigMap/Secret 与外部数据库/Redis/S3，迁移由应用在跨进程锁内协调，不需要先启动某一个角色。独立调节 `split.api` / `split.worker` 的 replicas、resources、nodeSelector、affinity、tolerations、terminationGracePeriodSeconds、PDB 和 autoscaling。关闭 worker HPA 并把 `split.worker.replicaCount` 设为 0 时任务留在持久队列，API 继续服务；恢复时重新设置副本数或重新启用 HPA。完整部署与升级说明见 `docs/src/content/docs/deploy/kubernetes.md`。
