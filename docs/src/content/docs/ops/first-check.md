---
title: "首次启动检查"
description: "AsterYggdrasil 首次启动检查清单：启动会自动完成什么、启动后马上验证的健康探针、metadata、材质链路和落盘位置。"
---

:::tip[这一篇覆盖什么]
刚部署完要做什么检查、AsterYggdrasil 第一次启动会自动干哪些事，以及怎样确认"账号、档案、材质"这条链路真的通了。
按[启动后马上检查这些项](#启动后马上检查这些项)的清单跑一遍，就能确认服务真的准备好了。
:::

AsterYggdrasil 第一次成功启动后，会自动完成一批基础准备工作。如果你刚部署完，最实用的做法就是按下面这份清单确认服务真的已经准备好了。

## 首次成功启动后会自动完成什么

- 当前实例没有 `config.toml` 时，按默认模板生成一份，并把自动生成的密钥写回文件（`secrets.master_key`、`auth.jwt_secret` 等）
- 连接数据库并自动跑 schema 迁移；拒绝收下不支持的数据库版本（低于 8.0.19 的 MySQL、MariaDB、TiDB）
- 确保 Yggdrasil 签名私钥和公钥存在
- 初始化内置默认皮肤等内置资源

第一个注册的账号会自动成为管理员：第一次运行时打开应用入口（`/app`）会直接进入初始化页面。完整首次跑通流程见[快速开始](/start/quick-start/)。

## 默认状态

- 默认监听 `127.0.0.1:3000`（`[server].host` 默认只听本机回环，见[服务器与进程](/reference/config/server/)）
- 默认数据库是 SQLite，缓存是 memory，对象存储是 local backend
- 首次生成并写回 `config.toml` 的密钥请和数据库一起备份；丢失主密钥后 SMTP 密码、签名密钥和外部登录客户端密钥都会失效，见[认证密钥与主密钥](/reference/config/auth/)

## 启动后马上检查这些项

1. `GET /health` 返回 200
2. `GET /health/ready` 返回 200；返回 503 时按返回体里的稳定错误码（`database.error` / `runtime.unavailable`）对照[故障排查](/ops/troubleshooting/)
3. `config.toml` 在预期目录生成，自动生成的密钥已写入
4. 打开 `/app` 完成初始化，第一个账号成为管理员并能登录管理后台
5. `GET /api/yggdrasil` 返回 metadata，能看到 `meta.serverName`、`skinDomains` 和 `signaturePublickey`
6. 站点首页 `/` 的响应头保留 `X-Authlib-Injector-API-Location: /api/yggdrasil/`
7. 创建一个 profile，上传一张皮肤并绑定，然后确认 `textures` property 里的材质 URL 能拉到图片
8. 用真实启动器（HMCL、PCL2 都可以）填本机地址完成一次登录——这一步同时验证认证、档案和材质整条链路
9. local backend 下，数据库、`config.toml` 和 `storage/` 都落在挂载的数据目录里，没有写到容器内层或别的盘上

第 5、6、8 项在本机部署就可以验；公网 URL、反向代理和 `skinDomains` 的验收在[生产上线检查](/ops/launch-checklist/)里做。

## 如果检查结果不对，优先回头看这几处

- 当前工作目录是不是你以为的那个目录；`config.toml` 按 `--config-file` / `--data-dir` 或工作目录定位，规则见[运维 CLI](/ops/cli/)
- 数据目录有没有写权限：Docker 镜像内以 UID/GID `10001:10001` 运行，挂载目录要 `chown 10001:10001`（见[快速开始](/start/quick-start/)第一步）
- 启动日志里第一条拒绝信息指出的键名，对照[配置参考](/reference/config/)
- 还不行就按[故障排查](/ops/troubleshooting/)的顺序定位
