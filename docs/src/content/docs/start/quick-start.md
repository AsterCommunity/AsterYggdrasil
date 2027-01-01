---
title: "快速开始"
description: "在本机跑通 AsterYggdrasil：启动后端、创建第一个管理员、验证 Yggdrasil metadata，然后在启动器里亲眼看到皮肤挂上你的角色。"
---

欢迎来到 AsterYggdrasil 🌟

这是一个自托管的 Minecraft 皮肤站和认证服务器——你把它部署在自己的服务器上，玩家的账号、角色和皮肤就都由你自己的服务承载，不在任何第三方皮肤站手里，也不用把进服验证寄托给 Mojang 在线模式。

适合三类人：

- 开 Minecraft 服务器的服主，想用自己的皮肤站管理玩家身份，不再依赖第三方皮肤站或正版在线模式
- 想给玩家一套完整的启动器登录、皮肤展示和公共材质库体验的站长
- 想完全掌控账号数据、签名密钥和审计记录的部署者

这一页把服务在本机跑起来，一路走到**在启动器里亲眼看到皮肤挂上你的角色**。你需要的就是一台能跑 Docker 的机器和一条 `docker run`——我们试过让这件事不需要你先配好数据库、Redis 或任何别的服务。

只想先看看产品的话，什么都不用装，直接去[在线 Demo](https://demo.yggdrasil.astercosm.com/)。已经熟悉 Docker 和反向代理的，可以直接跳到[部署概览](/deploy/)。

准备正式上线的话，也先把这一页跑完，再去看 [Docker 部署](/deploy/docker/)。先在本地把链路走通，省的是后面公开 URL、反向代理和启动器接入的问题搅在一起排查的返工。

来吧，开始。

## 1. 启动后端

最简单的方式是直接运行官方 Docker 镜像。镜像内以非 root 用户 `aster`（UID/GID `10001:10001`）运行，所以先在宿主机准备好目录、对齐属主，再交给容器挂载：

```bash
mkdir -p ./data
sudo chown -R 10001:10001 ./data
docker run -d \
  --name asteryggdrasil \
  -p 3000:3000 \
  -e ASTER__SERVER__HOST=0.0.0.0 \
  -e ASTER__DATABASE__URL="sqlite:///data/asteryggdrasil.db?mode=rwc" \
  -v "$(pwd)/data:/data" \
  ghcr.io/astercommunity/asteryggdrasil:edge
```

:::note[为什么必须 chown 给 10001]
镜像内部由 UID `10001` 的 `aster` 用户负责写入 `/data`。如果直接把一个属主是当前 shell 用户的目录挂进去，容器启动时写不了 `config.toml`、SQLite 文件和临时目录，会因权限错误直接退出。
:::

首次启动会在 `/data`（对应宿主机的 `./data/`）里生成 `config.toml`、SQLite 数据库和运行时目录。默认监听地址：

```text
http://127.0.0.1:3000
```

健康检查地址：

```text
GET /health
GET /health/ready
```

服务起来后先请求一次 `GET /health`，确认正常再往下走；后面每一步都默认这个服务在跑。更完整的写法和 Compose 示例见 [Docker 部署](/deploy/docker/)。

**为什么默认是 SQLite，不是 PostgreSQL？** 因为试用门槛低到几乎为零：不需要额外部署任何数据库服务，整个站点就是一个容器加一个 `data/` 目录。我们的判断是，**让你先看到皮肤挂在自己服务器上**，比**强迫你先装一个数据库**更重要。正式上线后数据规模涨了，随时可以切 PostgreSQL——AsterYggdrasil 自带[跨数据库迁移工具](/ops/cli/)，初始选择不锁死你。

## 2. 创建第一个管理员

服务起来了，但还没有账号。打开应用入口：

```text
http://127.0.0.1:3000/app
```

第一次运行会直接进入初始化流程：在页面上创建第一个账号，它会自动成为管理员。之后打开同一个地址就是登录页，用用户名或邮箱登录。

管理员用来配置公开 URL、Yggdrasil 策略、签名密钥、审计和后台任务——这些都在应用里的管理后台完成。

## 3. 验证 Yggdrasil metadata

这一步看的是启动器将要读到的"身份名片"。启动后访问：

```text
GET /api/yggdrasil
```

响应是 authlib-injector metadata，不使用项目 API envelope。它应该包含：

- `meta.serverName`
- `meta.implementationName`（可由 `yggdrasil_implementation_name` 配置，默认 `AsterYggdrasil`）
- `meta.implementationVersion`（固定的实现标识 `1.0.0`，不随部署版本变化）
- `meta.feature.non_email_login`
- `skinDomains`
- `signaturePublickey`

站点首页 `/` 会返回：

```text
X-Authlib-Injector-API-Location: /api/yggdrasil/
```

支持 ALI 的启动器可以只填站点地址，自动发现真正的 Yggdrasil API 根路径。反向代理上线时应保留这个响应头。

## 4. 创建你的第一个角色

用刚才的管理员账号登录，打开账号中心的 `玩家身份` 页，创建一个 profile。profile 才是启动器和服务端看到的玩家身份：玩家名、UUID 和材质属性都挂在它上面。

输入玩家名即可创建角色。默认允许 3–16 个英文字母、数字或下划线。站点管理员可[调整命名规则](/reference/config/runtime/yggdrasil/#玩家名规则)。

名字以后可以改：改名保留 UUID、材质绑定和审计链路，已绑定的启动器 token 会暂时失效，启动器重新登录后就拿到新名字。有一条不要越过：**不要直接改数据库**——启动器缓存、白名单和审计都挂着这个名字，绕过 API 改，这些地方不会跟着更新。

## 5. 给角色穿上皮肤

还在账号中心，打开衣柜页：

1. 上传一张皮肤 PNG（`64x32` 或 `64x64`）
2. 把它绑定到刚才的 profile

就这两步。服务端会把上传的图重编码成安全 PNG 再存，所以同一个文件重复上传也会稳定落到同一个地址。

## 6. 用启动器登录，看皮肤挂上

这是整条链路的验收时刻。打开任意支持 authlib-injector 的启动器（HMCL、PCL2 都可以），添加认证地址：

```text
http://127.0.0.1:3000/api/yggdrasil
```

用你的管理员账号登录，选择刚才创建的角色，进一个本地世界（或按 F5 看第二人称视角）。皮肤挂上了，说明浏览器、数据库、材质存储和 Yggdrasil 协议这条完整链路已经可用——真实部署时暴露的只会是公开 URL 和反向代理这一层，而那一层有[部署概览](/deploy/)的清单兜着。

登不上的情况大多出在填写的地址或 profile 还没创建，按现象查[故障排查](/integration/troubleshooting/)。

## 7. 配公开 URL

只在本机玩可以跳过这步。给真实启动器、真实服务端或外网用户使用时，`textures` property 里的必须是客户端可访问的绝对 URL，所以要配置：

```text
public_site_url
```

Yggdrasil API 暴露在单独路径或域名下时，再配置高级覆盖项 `yggdrasil_public_base_url`。字段定义见[配置参考](/reference/config/runtime/site/)。

## 8. 本地文档站

这一步只和文档站本身有关：想在本机浏览或修改这套文档才需要。只跑皮肤站的话，上一步做完就可以收工。

```bash
cd docs
bun install
bun run docs:dev
```

构建文档：

```bash
cd docs
bun run docs:build
```

## 然后呢

跑通之后，下面这些可能是你接下来想做的：

- 想真上线、挂 HTTPS → [部署方式选择](/start/choose-deployment/) / [Docker 部署](/deploy/docker/)
- 想给玩家开注册和公共材质库 → [认证与会话配置](/reference/config/runtime/auth/) / [公共材质库管理](/admin/texture-library/)
- 想接外部登录（GitHub、Microsoft 这些） → [外部登录提供方](/admin/external-auth/)
- 玩家来问"皮肤怎么传" → [玩家使用](/players/)
- 要管一摊子用户和档案 → [管理后台](/admin/)
- 碰到问题了 → [故障排查](/integration/troubleshooting/) / [常见问题速查](/reference/faq/)

或者，想先了解这个项目本身：[关于 AsterYggdrasil](/reference/about/)。

**把皮肤站和认证放回你自己的服务器**——这是我们做 AsterYggdrasil 的初衷。祝你玩得开心。
