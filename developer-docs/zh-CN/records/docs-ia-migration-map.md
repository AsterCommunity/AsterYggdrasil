---
title: "文档站 IA 重构迁移地图"
description: "本文是 issue #355 Phase 1 的产出：用户文档全量页面盘点与处置决策、新旧 URL 重定向规则、站点工程补件清单和批次划分，是 Phase 2 起各批次迁移的执行依据，随批次落地持续更新。"
---

# 文档站 IA 重构迁移地图

> 状态：执行中工作文档。每一批次 PR 开出后回来勾选对应行。新读者先读 issue #355 的审计发现，再用本文执行迁移。

本文是 issue [#355](https://github.com/AsterCommunity/AsterYggdrasil/issues/355) Phase 1 的产出：对齐 AsterDrive 文档站模型（AsterDrive#435）的重构执行依据。处置标记：**保留**＝内容和职责基本不变；**改造**＝保留主体但调整职责或归属；**收缩**＝删重复内容改为入口/索引；**拆分**＝按读者或职责拆到多个新页；**合并**＝并入另一权威页；**删除**＝内容被新结构吸收后删页重定向。

## 1. 基线状态（Phase 0 结论）

- `bun run docs:build` 退出码 0，starlight-links-validator 通过（`errorOnRelativeLinks: true`），52 页构建成功。
- sitemap 由 Starlight 0.43 内置生成（`sitemap-index.xml`），无需显式集成——此前"缺 sitemap"的审计结论撤销。
- 链接验证、Pagefind、双语路由均正常。
- 已知工程债：用户站无 editLink；无 llms.txt；无 redirect 基建；logo 未做明暗双变体。
- ~~"`markdown.processor: unified(...)` 旧 API"~~ **审计结论撤销（批 1 实测）**：Astro 7.4 起默认 Markdown 处理器换为 Sätteri，`markdown.remarkPlugins`/`rehypePlugins` 是 deprecated 的 legacy 路径（依赖 `@astrojs/markdown-remark` 被 coerce 迁移并打 warning）；`processor: unified({...})` 才是当前推荐写法。Ygg 现行写法正确，Drive 的 `rehypePlugins` 写法才是遗留形态（Drive 侧修正不在本 issue 范围）。
- 后续每个迁移批次都必须保持这个基线为绿。

## 2. 目标信息架构

| 分区 | 前缀 | 目标读者 | 职责 |
| --- | --- | --- | --- |
| 开始 | `/start/` | 新部署者 | 认识产品、快速跑通、部署方式选择 |
| 玩家 | `/players/` | 普通用户 | 账号心智模型、玩家档案、材质与衣柜 |
| 接入 | `/integration/` | 服主、启动器作者、服务端集成 | 启动器填写与登录协议、Yggdrasil API、session 转发、故障排查 |
| 管理 | `/admin/` | 实例管理员 | 管理员任务地图、外部登录、封禁、审计任务、对象存储、自定义前端 |
| 部署 | `/deploy/` | 部署者 | Docker、systemd、反向代理、多实例与负载均衡、API / worker 分离 |
| 运维 | `/ops/` | 运维者 | 首次启动检查、生产上线检查、监控、备份与恢复、升级与版本迁移、故障排查、运维 CLI |
| 参考与项目 | `/reference/` | 全部角色 | 配置字段分节页、材质机制、FAQ、关于、文档贡献 |

规则（与 Drive#435 一致）：

- 场景指南只写"要完成什么、按什么顺序、如何验收"，字段细节链接到 `/reference/`。
- 配置参考只写字段、默认值、环境变量、是否需重启，不写完整部署流程。
- 每个核心概念只有一个权威页面，其余页面用场景摘要加链接。
- 开发者内容（架构、模块所有权）不在用户站出现，由 developer 子站承接。
- 中英文页面一一对应，每批同步迁移，行数对齐作为漂移检测信号。

## 3. 全量页面盘点与处置决策

以下处置同时适用于 zh 与 en 页面，每批 zh+en 同步动。

### 3.1 `guide/`（21 页）与首页

| 页面 | 行数 | 当前职责 | 处置 | 目标位置 |
| --- | --- | --- | --- | --- |
| `index.mdx`（首页） | 82 | 站点首页与分流 | 改造 | 保留在 `/`，hero 与"按目的走"重写为新分区入口 |
| `guide/index.md` | 53 | 使用指南总览 | 删除 | 内容并入新首页，`/guide` 重定向到 `/` |
| `guide/about.md` | 63 | 项目介绍 | 保留 | `/reference/about/` |
| `guide/faq.md` | 66 | FAQ | 保留 | `/reference/faq/` |
| `guide/docs-contributing.md` | 173 | 文档贡献说明 | Phase 4 重写 | `/reference/docs-contributing/` |
| `guide/getting-started.md` | 174 | 首次跑通全流程 | 改造 | `/start/quick-start/`；部署细节链接 `/deploy/` |
| `guide/profiles.md` | 81 | 玩家档案 | 保留改造 | `/players/profiles/` |
| `guide/user-guide.md` | 164 | 全功能用户手册（第二套文档） | 收缩 | 收缩为 `/players/index.md`（心智模型+入口）；材质节流向 `/players/textures/`；authlib-injector 配址节流向 `/integration/index`；常见问题节删除并链接 `/reference/faq` 与 `/integration/troubleshooting` |
| `guide/yggdrasil-textures.md` | 153 | 材质机制+玩家用法混合 | 拆分 | 玩家向 → `/players/textures/`；机制向 → `/reference/textures/`；审核管理向 → `/admin/texture-library/` |
| `guide/launcher-setup.md` | 81 | 启动器填写 | 保留 | `/integration/launcher-setup/` |
| `guide/launcher-login.md` | 84 | 登录协议行为 | 保留 | `/integration/launcher-login/` |
| `guide/yggdrasil-api.md` | 116 | 协议端点参考 | 保留改造 | `/integration/yggdrasil-api/` |
| `guide/yggdrasil-forwarding.md` | 205 | session 转发 | 保留主体 | `/integration/yggdrasil-forwarding/` |
| `guide/troubleshooting.md` | 140 | 接入侧问题分流 | 保留 | `/integration/troubleshooting/` |
| `guide/admin-guide.md` | 200 | 管理员全域手册（第二套文档） | 收缩 | 收缩为 `/admin/index.md`（任务地图）；外部登录节 → `/admin/external-auth/`；公共材质库节 → `/admin/texture-library/`；其余节改为任务地图条目链接权威页 |
| `guide/user-bans.md` | 144 | 能力封禁 | 保留 | `/admin/user-bans/` |
| `guide/audit-tasks.md` | 73 | 审计与后台任务 | 保留 | `/admin/audit-tasks/` |
| `guide/storage.md` | 104 | 对象存储 | 保留改造 | `/admin/object-storage/` |
| `guide/custom-frontend.md` | 100 | 自定义前端 | 保留主体 | `/admin/custom-frontend/` |
| `guide/observability.md` | 152 | 静态 `[observability]` 配置参考 | 改造 | `/reference/config/observability/`（批 3 归入配置拆分） |
| `guide/configuration.md` | 626 | 配置全域参考（超长页） | 拆分 | 批 3 拆为 `/reference/config/` 分节页（见 §3.3） |

### 3.2 `deployment/`（4 页）

| 页面 | 行数 | 处置 | 目标位置 |
| --- | --- | --- | --- |
| `deployment/index.md` | 131 | 改造 | `/deploy/` 分区首页；形态分流内容流向 `/start/choose-deployment/` |
| `deployment/docker.md` | 278 | 保留主体 | `/deploy/docker/` |
| `deployment/cli.md` | 152 | 保留主体 | `/deploy/cli/` |
| `deployment/upgrade-forge-beta1.md` | 99 | 改造（重定位） | `/deploy/upgrade/`：标题"升级到 beta.3"。该页实为 beta.3（首个 Forge 账号内核版本）的升级指南；Forge 是底层依赖，不进用户可见的标题与 URL。内容主体与检查清单保留 |

### 3.3 新增页

| 页面 | 来源 | 职责 |
| --- | --- | --- |
| `/start/index` | 新写短页 | 开始分区导览 |
| `/start/choose-deployment` | 新写（吸收 deployment/index 形态内容 + 新写分流表） | demo / 本机开发 / 单实例 Docker / cluster 形态分流 |
| `/start/quick-start` | getting-started 改造 | 首次跑通；部署细节链接 `/deploy/` |
| `/players/index` | user-guide.md 收缩改造 | 玩家心智模型（站点账号 ≠ Minecraft profile、两条材质路径）+ 入口 |
| `/players/textures` | user-guide 材质节 + yggdrasil-textures 玩家向节合并 | 玩家任务页：wardrobe、公共材质库使用、直接上传 |
| `/integration/index` | 新写短页 | 接入分区导览 |
| `/admin/index` | admin-guide.md 收缩改造 | 管理员任务地图 |
| `/admin/external-auth` | admin-guide"管外部登录提供方"节收编 | 外部登录提供方管理任务页 |
| `/admin/texture-library` | admin-guide"管公共材质库"节 + yggdrasil-textures"审核、下架和举报"节收编 | 公共材质库管理任务页 |
| `/reference/index` | 新写短页 | 参考分区导览 |
| `/reference/textures` | yggdrasil-textures.md 机制节收编 | 材质处理机制参考（上传校验、Cape 兼容、重编码与 hash、public URL/skinDomains、存储维护） |
| `/reference/config/` | configuration.md 拆分（批 3） | 静态段：index、deployment(+config_sync)、server(+worker)、database、cache、config-sync、auth(+secrets)、object-storage、logging、observability、network-trust、rate-limit、frontend |
| `/reference/config/runtime/` | configuration.md 运行时部分拆分（批 3） | 系统设置：index、site(+branding+cors)、yggdrasil(+public URL/skinDomains/签名 key 专题)、auth(+captcha)、audit、mail、texture-library(+preview)、operations |

## 4. redirect 表

Astro `redirects` 配置；zh+en 由 flatMap 自动展开 `/en` 前缀版本。

| 旧 | 新 |
| --- | --- |
| `/guide` | `/` |
| `/guide/about` | `/reference/about` |
| `/guide/audit-tasks` | `/admin/audit-tasks` |
| `/guide/configuration` | `/reference/config` |
| `/guide/custom-frontend` | `/admin/custom-frontend` |
| `/guide/docs-contributing` | `/reference/docs-contributing` |
| `/guide/faq` | `/reference/faq` |
| `/guide/getting-started` | `/start/quick-start` |
| `/guide/launcher-login` | `/integration/launcher-login` |
| `/guide/launcher-setup` | `/integration/launcher-setup` |
| `/guide/profiles` | `/players/profiles` |
| `/guide/storage` | `/admin/object-storage` |
| `/guide/troubleshooting` | `/integration/troubleshooting` |
| `/guide/user-bans` | `/admin/user-bans` |
| `/guide/user-guide` | `/players` |
| `/guide/yggdrasil-api` | `/integration/yggdrasil-api` |
| `/guide/yggdrasil-forwarding` | `/integration/yggdrasil-forwarding` |
| `/guide/yggdrasil-textures` | `/players/textures` |
| `/deployment` | `/deploy` |
| `/deployment/docker` | `/deploy/docker` |
| `/deployment/cli` | `/ops/cli`（批 7 顺链直达） |
| `/deployment/upgrade-forge-beta1` | `/ops/upgrade`（批 7 顺链直达） |
| `/deploy/cli` | `/ops/cli`（批 7） |
| `/deploy/upgrade` | `/ops/upgrade`（批 7） |

## 5. 站点工程件清单

修正后清单（组件对齐已移除：diff 大头是代码风格与 Drive 特有但未使用的 announcement 支持；无语义修复可同步。markdown API 迁移已撤销：Ygg 现行 `unified()` 写法是 Astro 7.4 推荐形态，见 §1）：

1. ~~markdown API 迁移~~ 撤销，现行写法保留 ✅
2. ~~package.json 删除 `@astrojs/markdown-remark`~~ 撤销，该依赖是 `unified()` 的 import 来源 ✅
3. 用户站加 editLink ✅ 批 1
4. 加 `starlight-llms-txt` ✅ 批 1（llms.txt/llms-full.txt/llms-small.txt 已进构建）
5. redirect 基建：movedRoutes + flatMap 自动展开 `/en` 版本 ✅ 批 2（23 旧路由 ×2 语言）
6. logo 主题切换 ✅ 批 1（`logo.light`/`logo.dark` 双变体；首页 hero 同样用双变体 SVG wordmark，`hero-logo` + `dark:sl-hidden`/`light:sl-hidden`）
7. developer 站 sidebar 补页 ✅ 批 4（架构 4 页补齐 texture-lifecycle/texture-search/caching/logging，contributing/github-automation 挂入实现说明，records 分组挂迁移地图）
8. 顶栏导航重写 ✅ 批 4（`nav-menu.ts` 两组导航数据按六分区重写——这文件不在 links-validator 覆盖范围，改页面时是第二个要同步的事实源）
9. 依赖升级 ✅ 批 4（astro 7.5.3、starlight 0.43.4、links-validator 0.27.2、playwright 1.66.1）
10. Railway 部署入口 ✅ 批 3 补充（README 双语 deploy button + template 链接；`/start/choose-deployment/` 形态表与 `/deploy/` 入口表加行）

## 6. 批次划分

- **批 1（工程件批）✅** c136bbb4：editLink、llms-txt、logo 双变体 + 迁移地图入库。build 绿，llms.txt 生成，双变体进构建产物。
- **批 2（IA 移动批）✅** f3f3118e：§3 全部页面移动、收缩改造与新增页，sidebar 重写，23 条 redirect ×2 语言，站内链接全量更新，en 同步。build 绿（64 内容页 + 46 redirect 页），行数比 0.85-1.15。
- **批 3（拆页批）✅** a32aeb57：configuration.md 626 行拆为 `/reference/config/` 19 页 ×2 语言（observability 并入静态组），`/reference/configuration` → `/reference/config` redirect，sidebar 挂配置子树，Railway 入口进 README 与部署页。build 绿（100 内容页），原页逐节可追溯。
- **批 4（收尾批）✅** 185d063b：首页按 Drive 模型重写（SVG wordmark + 能力列举 tagline + 按目的走 + tip + 尾部 CardGrid），顶栏重写，docs-contributing 分区节重写，developer sidebar 补页，依赖升级（astro 7.5.3 / starlight 0.43.4 / links-validator 0.27.2 / playwright 1.66.1），cli 笔误修正（存探活→存活探活）。
- **批 5（文风重写批）✅** de9c19d6：50 页 ×2 语言按 docs-writing.md 规范重写叙述层；quick-start 单独照 Drive quick-trial 完整模板重做——欢迎段 + 三类人 + 官方 Docker 镜像首跑（含 chown 10001 警示与"为什么默认 SQLite"判断段）+ 账号中心 UI 路径 + 启动器登录验收时刻 + "然后呢"收尾；hero tagline 的 first-line 特殊样式移除以对齐 Drive。
- **批 5.5（Drive 结构对照批）✅** c36fb7fd：四个分区 agent 拿 Drive 对应页逐页套结构——deploy（"三件事"框架、编号场景步、给自己的安心检查）、admin（菜单地图、克制立场段、按 frontend-panel i18n 核实的 UI 路径）、start+players（三条主路径、一个心智模型、按任务找页面）、integration+reference（分区欢迎与免读、接得上定义、about 立场收尾）；冻结节（离线迁移 46 行、升级清单 11 条、封禁错误码表）逐字节未动；en/docker 的 trusted proxies 事实漂移顺手修复。
- **批 6（API 密度批）✅** a7e31206：players 与 admin 任务页的 `/api/v1` 清单块全部改为真实界面操作（按钮名对照 frontend-panel i18n），协议端点保留在 integration 区，封禁错误码表保留为契约；developer 站新增管理 API 速查页（62 端点 ×2 语言，从原清单搬运并对照 route 源码核实语义），跨站指针用绝对 URL（Drive 同款处理）。构建绿，中英行数比 0.85-1.15 全过。
- **批 7（部署/运维拆分批）**：照 Drive 模型把"部署"和"运维"拆成两个分区，sidebar/顶栏标签逐项对齐 Drive（部署总览→部署概览、Docker→单实例 Docker、API / worker 分离、部署形态选择→部署方式选择、参考→参考与项目，en 标签同步）。整页移动 `deploy/upgrade` → `ops/upgrade`（按 Drive 写法重构为"通用升级流程 + beta.3 版本专属节"，原清单逐字保留为子节）、`deploy/cli` → `ops/cli`（内容零改动，仅互链跟随；redirect 顺链直达 `/ops/`）。新增十页 ×2 语言：部署区 `deploy/multi-instance`（cluster 四共享依赖 + config_sync reload hint + readiness 503 + lease/claim 汇总）、`deploy/systemd`（单实例 systemd unit，`TimeoutStopSec` 对应 `[worker]` 两段预算）、`deploy/roles`（serve all/api/worker 角色矩阵与探针差异，出处 role.rs 与 cli.md）；运维区 `ops/index`、`ops/first-check`、`ops/launch-checklist`、`ops/monitoring`（无 Grafana 教程）、`ops/backup`（三件套与恢复顺序）、`ops/troubleshooting`（服务运维向，接入向互链留在 integration）；start 区 `start/common-workflows`（场景 → 一句话 → 权威页表格，不复制步骤）。K8s 不建页（无 Helm chart/manifest 交付物）。sidebar 部署组六条 + 运维组八条（collapsed）、start 组五条，`nav-menu.ts` 同步，docs-contributing 七分区。
- 后续跟进（不在本 issue 范围）：starlight-openapi 接入 developer 站，用 OpenAPI 导出测试生成机器对齐的 API 参考，替代手工速查页。

## 7. 中英同步策略

每批 zh+en 同步动，批次验收跑行数对齐检查（本批触达页面的 zh/en 行数比在 0.85-1.15 区间，超出列表说明）。

## 8. 每批验收标准

1. `bun run docs:build` 退出码 0，links-validator 绿。
2. 页面数变化符合本批预期（基线 52 页）。
3. redirect 表所有 target 为真实路径。
4. llms.txt 生成（批 1 起生效）。
5. 中英行数比对检查过（批 2 起生效）。

验收只认当前 checkout 的实际命令退出码，不认"应该过"。
