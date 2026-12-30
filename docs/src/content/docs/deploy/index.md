---
title: "部署概览"
description: AsterYggdrasil 部署概览，按场景主路径选路、上线前确认、支持的数据库、多实例边界和离线数据库迁移组织。
---

:::tip[这一页干什么]
先按你的处境选一条主路径，再跟着对应场景页走：

| 处境 | 适合谁 | 主路径 |
| --- | --- | --- |
| 第一次接触，先跑通链路 | 想先在本机看到皮肤挂上去 | [快速开始](/start/quick-start/) |
| 单实例 Docker | 一台服务器、小规模皮肤站 | [Docker 部署](/deploy/docker/) |
| 长期跑在 Linux 服务器上 | 不想在宿主机养容器运行时 | [单实例 systemd](/deploy/systemd/) |
| 不想管服务器 | 交给托管平台 | [Railway 模板](https://railway.com/deploy/asteryggdrasil)（PostgreSQL + 持久卷预配好） |
| 多实例共享状态、高可用 | 横向扩容或多实例容灾 | [多实例与负载均衡](/deploy/multi-instance/) |
| 已经有 Kubernetes 集群 | Helm/Kustomize 多副本部署与 HPA | [Kubernetes 部署](/deploy/kubernetes/) |
| 前端部署到 CDN 或静态托管 | 把静态资源和后端进程拆开 | [前端部署到 CDN](/deploy/frontend-cdn/) |
| 已经部署完，准备上线 | 逐项过上线检查 | 本页的[上线前先确认](#上线前先确认) |
| 要在 shell 里做运维操作 | 换数据库后端、把操作纳入脚本 | [运维 CLI](/ops/cli/) |
| 从 beta.2 及更早升级 | 老实例 | [升级到 beta.3](/ops/upgrade/) |

想先看实际运行效果，直接访问 [在线 Demo](https://demo.yggdrasil.astercosm.com/)（Railway 托管的演示实例，PostgreSQL + 持久卷）。
还没决定选哪条？先看 [部署方式选择](/start/choose-deployment/)。
:::

AsterYggdrasil 是单服务交付：管理面板、公共材质库和 Yggdrasil API 都由同一个进程提供。
部署时最重要的事只有三件：

- 让服务稳定运行
- 让材质 URL 和启动器发现入口在客户端真的可达
- 把数据库和材质对象一起保存好

## 上线前先确认

容器启动成功不等于上线完成。AsterYggdrasil 是启动器、Minecraft 客户端和服务端都要访问的认证服务器，下面每一项确认的都是真实承诺：站点公网可达、材质 URL 正确、数据可恢复。清单没过就上线，问题会在玩家登录或加载皮肤时才暴露。

### 公开 URL 与启动器发现

- 站点可以通过 HTTPS 域名访问。
- `/api/yggdrasil` 返回 metadata。
- 首页 `/` 保留 `X-Authlib-Injector-API-Location` 响应头。
- `public_site_url` 或 `yggdrasil_public_base_url` 能生成客户端可访问的材质 URL。
- `skinDomains` 覆盖材质 URL 的 host。

材质 URL 会写进 Yggdrasil `textures` property，客户端拿到什么地址就用什么地址加载皮肤，所以它必须是客户端可达的绝对 URL，例如：

```text
https://skin.example.com/api/yggdrasil/textures/{hash}
```

这个地址如果只能在服务器本机访问，启动器和 Minecraft 客户端就无法加载皮肤。皮肤加载失败时，优先检查公开 URL 和反向代理配置。

### 数据可恢复

- 数据库、`config.toml` 和 object storage backend 已经持久化或可恢复。

至少备份三类数据：

- 数据库。
- `config.toml` 或等价的 secret/config 管理记录。
- object storage backend。local backend 默认类似 `data/storage`；S3/MinIO backend 需要备份桶内对象和对应配置。

数据库和 object storage 要作为一组恢复。只恢复数据库会出现 missing object；只恢复对象存储会出现 orphan object。

## 支持的数据库

| 数据库 | 支持情况 |
|---|---|
| SQLite | 支持(默认，适合单实例) |
| PostgreSQL | 支持 |
| MySQL | 支持，最低 **8.0.19** |
| MariaDB | 不支持 |
| TiDB | 不支持 |

服务连上数据库后、执行任何迁移之前，会先检查服务器版本：低于 8.0.19 的 MySQL、MariaDB(即使用 `mysql://` 连接)、TiDB,以及读不出版本的服务器，都会被直接拒绝启动，并在错误里写明原因，不会改动数据库。

原因：AsterForge 依赖 MySQL 8.0.16 起才真正执行的 `CHECK` 约束，以及 8.0.19 起支持的派生表行构造器;MariaDB 和 TiDB 的版本号体系与 MySQL 不同，表达式索引和这些 SQL 特性的行为也不兼容。

## 推荐部署路径

1. 先按 [快速开始](/start/quick-start/) 本地跑通账号、profile 和材质。
2. 准备域名和 HTTPS。
3. 按 [Docker 部署](/deploy/docker/) 挂载 `/data`。
4. 配置 `public_site_url`，需要高级路径时再配 `yggdrasil_public_base_url`。
5. 用真实启动器登录一次，并进一次测试服务器。
6. 备份数据库、`config.toml` 和 object storage backend。

## 多实例边界

周期维护任务、邮件 outbox、审计清理和材质一致性检查都带有全局副作用。单实例部署保持默认 `profile = "single"`，允许 cache 失败后回退到 memory；要横向扩容或多实例容灾时用 `profile = "cluster"`，它要求 PostgreSQL/MySQL、Redis cache、Redis config-sync 和 S3/MinIO 四个共享依赖同时就位，缺任何一个拒绝启动，Redis degraded/unhealthy 时 readiness 返回 503。Forge runtime lease/claim 会协调周期任务、邮件 outbox、审计清理和材质一致性任务，不需要产品级 primary/follower 分支。

四项共享依赖的完整清单、配置同步、流量摘除和上线验收见[多实例与负载均衡](/deploy/multi-instance/)。

## 离线数据库迁移

这一节是 `aster_yggdrasil database-migrate` 的高密度操作规范，动手前把整节读完：默认构建提供这个命令，在 SQLite、PostgreSQL 和 MySQL 之间复制全部数据库数据。命令参数、输出格式、确认语义和退出码的完整参考见[运维 CLI](/ops/cli/)。迁移前停止所有 API 和 worker 实例，备份源数据库，并准备一个空目标库。迁移及验证期间停止 API、worker 和其他写入方，源库和目标库服务保持可连接。

发生中断后也必须保持源库不变，直到续跑和验证结束。checkpoint 校验表结构和行数，不是数据快照或逐字段指纹；若中断期间恢复过源库写入，应使用新的空目标库重新迁移，而不是续跑旧 checkpoint。

源库必须已经完成当前构建的全部 schema migration。升级旧实例时，先停止其他实例和写入方，用当前版本和原实例配置启动，例如 `aster_yggdrasil --config-file /path/to/existing/config.toml serve api`。使用 `ASTER_CLI_DATA_DIR` 或 `--data-dir` 定位实例的部署应沿用原设置，不要额外添加与之冲突的 `--config-file`。该启动流程会先完成 schema migration；确认服务成功监听且没有 migration 错误后停止此进程，重新备份源库，再执行数据库迁移。Docker 部署使用同样的当前版本二进制、原 `/data` 挂载与原配置。

通过现有密钥管理工具注入 `ASTER_CLI_SOURCE_DATABASE_URL` 和 `ASTER_CLI_TARGET_DATABASE_URL`，或在 Bash 中使用静默读取：

```bash
read -r -s -p "Source database URL: " ASTER_CLI_SOURCE_DATABASE_URL; printf '\n'
read -r -s -p "Target database URL: " ASTER_CLI_TARGET_DATABASE_URL; printf '\n'
export ASTER_CLI_SOURCE_DATABASE_URL ASTER_CLI_TARGET_DATABASE_URL
```

命令还需要实例的 `secrets.master_key`（升级到 beta.3 后生成、和数据库一起备份的那个密钥）：目标库的 schema 迁移用它密封暂存密钥，通过 `--master-key` 或 `ASTER_CLI_MASTER_KEY` 传入。之后服务目标库的实例必须使用同一个密钥；示例值、带首尾空白或格式不合法的密钥会在连接数据库之前被拒绝。

直接输入带完整 URL 的 `export` 命令仍可能把密码写进 shell 历史。先预览，再执行：

```bash
aster_yggdrasil database-migrate --dry-run --output-format pretty-json
```

确认预览成功并核对报告后，再单独执行写入：

```bash
aster_yggdrasil database-migrate --yes --output-format pretty-json
```

写入成功后，执行只读验证：

```bash
aster_yggdrasil database-migrate --verify-only --output-format pretty-json
```

也可显式传入 `--source-database-url` / `--target-database-url`。SQLite 预览要求目标文件已存在；空文件即可，预览不会创建表。执行时允许创建目标 SQLite 文件。SQLite 两端必须使用持久化文件，内存模式及嵌套 URL 前缀会被拒绝。失败后以相同连接地址重跑，命令会从目标库 checkpoint 恢复；若 SQLite URL 使用相对路径，续跑必须回到首次迁移时的工作目录，建议从首次迁移开始使用绝对路径。仅在报告 `ready_to_cutover = true` 且核对结果后，更新部署数据库配置并启动服务。验证覆盖行数、唯一约束和外键定义（含删除/更新动作）及其完整性，不比较全部字段内容。

此命令面向产品 migration 创建的 schema，不保证手工定制排序规则或 SQLite 延迟外键的语义等价。MySQL 源库和目标库均要求 MySQL 8.0.19 或更新版本(和服务本身的要求一致，见[支持的数据库](#支持的数据库)),连接后即拒绝 MariaDB、TiDB 和旧版 MySQL,不会先写入目标库。自定义部分/表达式唯一索引、MySQL 前缀唯一索引、跨库/跨 schema 外键、PostgreSQL 非 MATCH SIMPLE 或可延迟外键、PostgreSQL NULLS NOT DISTINCT 唯一索引和精确 decimal 源列会被明确拒绝。MySQL JSON 转换会核对数据库实际解析结果，数值发生改变或对象含重复键时拒绝该批次。

PostgreSQL 目标必须直连数据库或使用 session pooling；不支持 PgBouncer transaction/statement pooling。迁移互斥锁依赖同一数据库会话，命令不会猜测代理部署方式。SQLite 只读连接不执行产品表、检查点或 schema 写入，但 SQLite 在 WAL 模式下可能创建 `-wal` / `-shm` 辅助文件；不要把只读预览视为目录级零写入保证。跨后端排序规则等价认证、代理检测和 WAL 快照策略统一由 [Forge #104](https://github.com/AsterCommunity/AsterForge/issues/104) 后续处理；当前沿用 Drive 的产品 schema 迁移边界。同后端 MySQL 校验会比较唯一键列的实际排序规则。

此命令只迁移数据库；材质对象不移动，`storage_key` 原样保留。

结构初始化失败且尚未创建 checkpoint 时，先确认目标库专用于本次迁移，再重建空目标库。只要本次迁移有有效且未完成的 checkpoint，就使用相同连接地址和首次迁移的工作目录重跑 apply；相对 SQLite URL 会随工作目录解析，也可从首次迁移开始始终使用绝对路径。这也包括数据已复制完成、序列重置或最终 checkpoint 写入前中断的情况。如果 apply 报错后重跑提示 checkpoint 已完成，说明最终提交可能已成功但确认响应丢失；不要重建目标库，改用 `--verify-only` 检查。

同一目标库同时只允许一个 apply。SQLite 在数据库文件旁保留 `.migration.lock` 锁文件，由操作系统在进程退出时释放锁；不要在迁移期间删除它。Unix 下拒绝具有多个硬链接的 SQLite 目标，避免不同路径绕过该锁。复制表必须具有主键，保证分批及续跑顺序稳定。

## 部署之后：运维生命周期

上线只是开始。启动后验什么、平时看什么、怎么备份、出问题去哪查，都在[运维](/ops/)分区，按生命周期组织：

- [运维概览](/ops/)：首次启动检查、生产上线检查、监控、备份与恢复、升级、故障排查的入口
- [升级与版本迁移](/ops/upgrade/)：Forge 账号内核迁移，不可回滚，升级前清单要整个读完再动手
- [运维 CLI](/ops/cli/)：serve 角色、密码哈希、跨数据库迁移的参数和用法
- [故障排查](/ops/troubleshooting/)：服务起不来、就绪探针 503、一致性检查失败按症状定位；启动器、皮肤、进服问题在[接入故障排查](/integration/troubleshooting/)
- [对象存储](/admin/object-storage/)：材质和上传头像保存在哪里
- [配置和密钥](/reference/config/)：公开 URL 等配置项的完整参考
