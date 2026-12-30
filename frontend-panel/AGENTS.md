# AsterYggdrasil Frontend Panel

React 前端面板，嵌入 Rust 二进制分发。这里服务的是 Minecraft 皮肤站、玩家身份、材质管理和 Yggdrasil/authlib-injector 接入，不是云盘项目。别把文件管理、分享、团队、回收站、WebDAV 之类旧模板概念带回来。

## 技术栈

- React 19 + TypeScript (`tsgo` native-preview)
- Vite 8 + Tailwind CSS 4
- shadcn/ui 风格组件，Base UI 底层
- zustand 5
- axios
- biome
- Vitest + Playwright

## 开发命令

```bash
bun install
bun run dev
bun run build
bun run check
bun run test
bun run test:e2e
```

## 当前路由边界

站点按第一个路径段拆分：`/app/**` 是本 React app（Vite `base: "/app/"`），其余非 API 路径归首页。内置首页模式下，服务端在 `/` 返回本 app 的 `index.html`，由路由渲染公开入口页 `PublicConnectPage`；部署方也可以用 `[frontend]` 配置换成自己的首页。路由全部放在 `src/router/`，`routePaths.ts` 是路径唯一来源，路径都是带 `/app` 前缀的完整路径（首页 `/` 除外）。

```text
/                         公开入口（内置首页）
/app                      → /app/account
/app/login | register | reset-password | invite/:token | init | force-password-change
/app/textures[/:id]       公开材质库
/tos | privacy            法务页（landing 侧）
/app/account/**           用户工作区（总览 / 玩家身份 / 材质衣柜 / 活动记录 / 账户与安全 / 帮助与指南）
/app/settings/security    账户与安全分区（后端联系方式验证跳转用）
/app/admin/**             管理后台
```

- 没有 404 页：未知的 `/app/**` 在客户端回到 `/app`，其他未知路径回到 `/`；服务端对 `/app/**` 一律返回 app 外壳（缺失的 `/app/assets/**` 除外）。
- 指向首页 `/` 的链接必须是整页跳转（`Link reloadDocument` / `goToLanding()`），因为首页可能是部署方自己的站点。
- 后端生成的前端链接统一用 Rust 侧 `config::frontend::app_path`。
- 未登录访问受保护路由会跳到 `/app/login?next=...`，登录后回到原地址（`safeReturnTo` 只接受 `/app` 下的路径）。

## Shell 约定

- `components/shell/AppShell.tsx`: 唯一 shell，按 `scope`（`account` / `admin`）参数化，由 `ShellSidebar.tsx`、`ShellTopbar.tsx` 和 `shellNavigation.ts` 提供分区导航。
- 用户面导航分两组：`workspace`（总览、玩家身份、材质衣柜、材质库）和 `personal`（账户与安全、活动记录、帮助与指南）；管理区 `admin` 分组只在有权限时出现。活动记录放在 PERSONAL 分区。
- 侧栏品牌下方是“我的 / 管理”两区分段切换（仅管理员或持 operator scope 时显示）；**切换只改侧栏显示的分区，不改变当前页面**，当前页面只在点击导航链接时变化。
- 侧栏与其他表面一样使用主题 token（`--sidebar` 系列），不再使用固定深绿底色；遵循 AsterDrive 的 D9 borderless：默认不画边框不加阴影，靠 `background → card → secondary` 色阶分区。
- `ShellTopbar` 只保留侧栏切换图标（`SidebarSimple`）和用户头像菜单；主题（Light/Dark/System）、语言偏好和“账户与安全”入口收在 `AuthUserMenu` 里，不单独铺顶部栏按钮。
- `router/`: 路由守卫都在这里：`AuthenticatedGate`（登录）、`GuestOnlyGate`（未登录限定）、`AdminOnlyGate`（管理权限）、`InitGate`（初始化状态）、`RouteAccessState`（拒绝态提示）。不要新建别名或转发文件。
- `components/layout/AppPageShell.tsx`: 管理区和用户区共用的页面级容器（统一 `max-w-[96rem]`、`px-4 sm:px-6 lg:px-8`、`py-5 sm:py-6`、`gap-5`），配合 `AdminPageHeader.tsx`、`AdminSurface.tsx`。管理区是固定 app shell：顶部栏静止、`<main>` 是唯一滚动容器，页面不要再自己套滚动容器。
- `components/layout/PublicEntryShell.tsx`: 公开入口和认证入口的共享壳。
- `components/layout/AppLayout.tsx`: 现阶段仍是认证区 frame，后续应继续拆小，不要再加新业务逻辑。

## TypeScript 规则

- `erasableSyntaxOnly: true`: 禁止 TS enum，用 `as const` 对象。
- `verbatimModuleSyntax: true`: 类型导入用 `import type`。
- biome 用 tab 缩进、double quote。
- 类型优先从 `@/types/api` 导入，不要直接改 `src/services/api.generated.ts`（由 `bun run generate-api` 从 `generated/openapi.json` 生成，与 AsterDrive 同位置）。

## 前端产品方向

方向是 **Personal Space**：AsterYggdrasil 用户面像一个属于 Minecraft 玩家的小空间，不是管理后台。玩家先看到自己的游戏角色、皮肤和能轻松完成的事情，UUID、Token、对象存储和 API 放次级或折叠位置。

- 信息架构固定为六入口：总览 `/app/account`、玩家身份 `/app/account/profiles`、材质衣柜 `/app/account/wardrobe`、材质库 `/textures`、账户与安全 `/app/account/settings`、帮助与指南 `/app/account/help`。
- 总览是个人主页：问候、当前身份（角色预览 + UUID 复制 + 管理入口）、快捷开始（创建身份 / 上传皮肤 / 探索材质库）、最近的外观、帮助卡；不是统计仪表盘，不放启动器接入卡。
- 上传皮肤（衣柜与玩家身份共用 `TextureUploadForm`）会自动识别经典/细胳膊模型并回填选择，同时在拖拽框内预览所选图片
- 玩家身份详情的材质操作弹窗从材质衣柜选择已有材质绑定；页内上传只进材质衣柜，不自动绑定（复用现有 wardrobe 上传与 bind API）
- 玩家身份页是角色收藏册：每个身份展示角色预览、游戏名称、UUID 一键复制、绑定 Skin/Cape 和改名/修改外观入口；删除放独立危险区并说明后果。
- 材质衣柜是个人收藏空间：支持全部 / Skin / Cape 过滤和绑定到玩家身份；自有渲染器实现前预览为 2D 贴图；UI 必须区分“材质衣柜里的材质”和“身份当前绑定材质”。
- 材质库是社区发现页：大预览、标签/关键词、作者和详情页（正/背/侧预览）、复制到衣柜、举报。
- 帮助与指南承载启动器接入（API Root、拖拽接入、服务端 JVM 参数）和常见问题。
- 双主题：默认 Light，支持 Dark 和 System（跟随系统，可被用户手动覆盖并记住）；token 和主题策略见 `frontend-uiux-guidelines.md` §5。
- 配额提示与拦截：`/auth/me` 返回 `quotas`（`max_*` 为 0 表示不限，`remaining_*` 为 null 表示不限）；创建身份与上传/复制材质前检查剩余额度，为 0 时直接拦截并显示上限；剩余额度展示在身份创建表单和上传材质弹窗里，不放在材质衣柜页头；创建/删除/上传/复制成功后刷新 `quotas`。
- 视觉沿用 AsterDrive 的 D9 borderless：卡片、侧栏、顶部栏默认无边框无阴影，用表面色阶分区；状态提示用语义色浅底而不是描边。
- 帮助与指南页提供“玩家文档”外链（`https://yggdrasil.docs.astercosm.com/players/`）；`/admin/about` 按 AsterDrive 关于页形态改造，文档链接指向 `https://yggdrasil.docs.astercosm.com/`。
- 管理区围绕用户、玩家身份、材质、认证源、系统设置、任务和审计；保持应用模式，不引入玩家空间的氛围背景。
- 公开入口说明这个站点如何接入 Yggdrasil/authlib-injector，但首屏不要做营销页堆砌；其换肤在后续阶段按同一套品牌色收敛。
- 管理界面要可扫描、可重复操作、信息密度适中，不要装饰性卡片堆满屏。
- 图标走统一 `Icon` 组件，不手写 SVG，不用 emoji 当图标。

## 前端服务层治理

前端 service / resource / store 层按“调用远程服务的后端”标准设计。组件和页面 controller 不得自行推断远程资源的认证、缓存、重试、刷新、一致性策略。

- 组件只负责展示和交互，不判断 `/api`、贴图 URL、外链、signed URL、credentials、`If-None-Match`、fallback、轮询刷新竞态等底层策略。
- `src/services/*` 是远程 API adapter，只负责封装接口调用和生成类型适配；不混入 UI 状态、toast、组件级 fallback 或跨 store 协调逻辑。
- 跨 API、跨 store、跨事件源的业务行为收口到可测试的 hook / controller / coordinator / store，例如 `profileTextureStore`（profile 贴图与头像缓存）、`textureTagStore`、`crossTabRefresh`（跨标签会话刷新协调）、`usePollingTexturePreview`（贴图预览 202 轮询），而不是散落在页面 `useEffect` 里。
- 贴图资源必须区分稳定资源身份和临时请求 URL：材质 hash / texture id / profile id 是缓存身份，`/textures/...` 或签名 URL 不是；缓存、去重和失效用稳定 key。
- 资源访问策略（credentials `include` 还是 `omit`、条件请求头、是否跨域 redirect、以 blob / 直链 / img 哪种方式交付）集中表达，组件不自行决定。
- 上传、跨标签会话刷新、轮询预览的协调逻辑必须集中处理，包括重复上传去重、竞态和 stale promise 防护（generation/abort），并补单测覆盖认证策略、缓存 key、fallback、切换资源时的 stale 响应。
- 服务层改动必须补单测；页面增删请求逻辑时优先复用已有 resource controller/hook，不新造一次性请求循环。

## UI/UX 规范

完整 UI/UX 规范见 [`frontend-uiux-guidelines.md`](./frontend-uiux-guidelines.md)。它定义两块内容，改前端 UI 前先读：

- **二分范式**：用户面（公开入口/账户区/衣柜/公开材质库）是玩家偏好型皮肤站（BlessingSkin 传统），`/admin/**` 是唯一 app 模式区；两个区域各有各的规则，不做一套通用 app 模板。
- 操作入口分类法、Dialog 分类、异步提交 ref 门闩、加载状态规则（区域 Skeleton / 动作 spinner）、动效档位表、色彩 token 与品牌固定色登记表、组件状态清单、合并前自查清单。

组件级静态检查工具是 react-doctor，配置在 [`doctor.config.ts`](./doctor.config.ts)；全局规则不轻易关，per-file 豁免必须带理由。本地运行 `bunx react-doctor . --no-supply-chain`（advisory；既有 error 清零前不进 CI 硬门禁）。硬门禁是 `scripts/check-frontend-design-tokens.py`（设计 token 守卫，带 self-test，进 `frontend.yml`）和 `scripts/check-frontend-protocol-routes.py`。

以下是最容易踩的硬规则摘要，细节以 guidelines 为准：

- 用户侧页面优先复用 `AppLayout` / `.app-shell` 的背景体系，不要每个页面再铺一套独立大背景。
- 品牌强调色是 Aster Blue `#557CE8` / Night Blue `#7094F5`；绿色只做成功语义色，不再用 `emerald-*` 做品牌强调、按钮或标题。
- 页面要有明确主次：一个主 hero 或主任务区，少量入口区，安静的辅助信息区。不要为了“丰富”把所有内容都包成 card，同一区块内不卡片套卡片。
- D9 borderless：不要给卡片/侧栏/面板加边框或阴影；对象操作收进“更多（⋯）”菜单或详情面板，不要横铺一排 icon 按钮。
- 禁止在组件里写 `bg-[#hex]` / `text-[#hex]` / `shadow-[...rgba(...)]` 等字面量颜色或 `emerald-*` 原始色阶：跟随主题的表面/文字用 `index.css` 的语义 token（含 `primary-soft`、`warm-accent`），公开区用 `public-*` token；守卫脚本会拦截新增违规，清理时同步收缩 BASELINE。
- 不要在同一元素上用 `dark:bg-[linear-gradient(...)]` / `dark:bg-[url(...)]` 切 `background-image`；需要亮暗不同的背景图/渐变时，用亮/暗两层元素做 opacity 交叉淡入，并挂 `data-theme-surface="public-backdrop"`。
- 加载状态：列表/区域用 Skeleton，按钮/动作用 spinner；不用居中 spinner 占满区域。
- 浮层用 `src/components/ui/` 的 Base UI 封装（Dialog/Popover/Menu/Select），不手写 portal/定位/Escape。
- 图标走统一 `Icon` 组件，不手写 SVG，不用 emoji 当图标；icon-only 按钮必须有 `aria-label`。
- 动效用于减少突兀感，不用于装饰。普通主题和状态过渡约 160-220ms，必须尊重 `prefers-reduced-motion`。
- 新增或修改中文文案时同步更新英文 i18n；英文不要机器直译，要保持同样的信息密度和语气。用户侧文案面向玩家工作流，不写成内部模块清单。
- 主题模式为 Light（默认）/ Dark / System，策略见 guidelines §5.6；不要再新增一套 theme hook 或重复的 localStorage key。
- 角色预览（`MinecraftPreview`）必须通过 `MinecraftPreviewPanel` 懒加载，不能进入口 chunk；3D 预览由 `components/yggdrasil/preview/` 下的自研 WebGL 渲染器（`SkinRenderer` + `skinGeometry`/`math`/`pose`）实现，无 WebGL、上下文丢失或纹理加载失败时回退到中性底 2D 贴图；不要重新引入 `three`/`skinview3d`。

## API 和服务层

- 项目后台 API 使用统一 envelope，由 `services/http.ts` 解包。
- Yggdrasil 协议接口保持协议响应格式，不要套项目 envelope。
- 服务层按领域命名：`authService`、`externalAuthService`、`yggdrasilService`、`admin*Service`。
- 安全敏感字段不要进日志、toast 或可见错误文本。

## i18n

当前 i18n 仍是单 namespace 合并模式，文件在 `src/i18n/locales/{zh-CN,en-US}/`。用户工作区文案放在 `account.json`，不要再新增 `dashboard.json` 或 `dashboard.*` key。
