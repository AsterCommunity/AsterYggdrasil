# OrbStack 本地验收 Overlay

这个 overlay 只用于单节点 OrbStack Kubernetes smoke test，不是生产部署模板。它会：

- 创建使用 `emptyDir` 的临时 PostgreSQL 18、Redis 7.4 和 RustFS（S3-compatible）存储
- 生成固定本地测试 Secret（数据库、Redis、RustFS 与 AsterYggdrasil cluster 密钥）
- 使用本地镜像 `asteryggdrasil:local`，并设置 `imagePullPolicy: Never`
- 把 S3 endpoint 指向 `http://rustfs:9000`，开启 path style

先在仓库根目录构建当前分支镜像，再应用 overlay：

```bash
docker build -t asteryggdrasil:local .
kubectl apply -k deploy/kubernetes/overlays/orbstack
kubectl -n asteryggdrasil rollout status deployment/postgres-local
kubectl -n asteryggdrasil rollout status deployment/redis-local
kubectl -n asteryggdrasil rollout status deployment/rustfs-local
kubectl -n asteryggdrasil rollout status deployment/asteryggdrasil
```

所有副本就绪后，`/health` 和 `/health/ready` 应返回 `200`。在 RustFS 中创建 bucket `asteryggdrasil`（例如通过 `kubectl -n asteryggdrasil port-forward svc/rustfs 9000:9000` 用 S3 客户端创建）后即可在管理后台完成首次管理员和材质上传验收。执行 `kubectl delete namespace asteryggdrasil` 清理全部测试资源。

注意：RustFS 的 bucket 创建和数据库/Redis 初始化可能需要几秒；部署的 `startupProbe` 和数据库重试会等待依赖就绪，但首次 smoke 建议先等待依赖 rollout 完成。
