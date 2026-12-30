# 生产部署 Overlay 示例

这个 overlay 只创建 AsterYggdrasil 自身的 Namespace、ConfigMap、Deployment、Service、PDB、Ingress 和 NetworkPolicy。PostgreSQL/MySQL、Redis、对象存储、Ingress controller、证书签发器以及 Secret 生命周期由集群现有基础设施负责。

应用前必须完成以下替换：

1. 将 `kustomization.yaml` 中的镜像标签固定到实际发布版本（当前跟随 workspace 版本的 `v` 前缀 tag），或在 GitOps 层固定为镜像 digest。
2. 修改 `../../base/configmap.yaml`（或你自己的 patch）中的 S3 endpoint、region、bucket、base path 和 force path style，使其指向生产对象存储。
3. 修改 `ingress.yaml` 中的域名、TLS Secret、IngressClass 和 controller 注解。
4. 给 Ingress controller 所在 Namespace 添加 `asteryggdrasil.io/ingress-access=true` 标签，或按实际流量入口修改 `network-policy.yaml`。
5. 通过 External Secrets、Sealed Secrets、SOPS 或其他 Secret 管理方案创建 `asteryggdrasil-cluster`，字段见 `../../secret.example.yaml`。
6. 按压测结果调整 CPU、内存、副本数和 HPA（如启用）。

```bash
kubectl label namespace ingress-nginx asteryggdrasil.io/ingress-access=true
kubectl apply -f deploy/kubernetes/base/namespace.yaml
kubectl kustomize deploy/kubernetes/overlays/production-example
kubectl apply --dry-run=server -k deploy/kubernetes/overlays/production-example
kubectl apply -k deploy/kubernetes/overlays/production-example
```

NetworkPolicy 只限制入站流量，保留到外部数据库、Redis、对象存储、DNS、SMTP 和外部身份提供方的出站访问。若要启用默认拒绝出站策略，必须先按实际服务 CIDR、Namespace 和端口完整列出依赖。
