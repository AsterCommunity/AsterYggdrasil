# AsterYggdrasil 前端 UI/UX 规范

本文定义 AsterYggdrasil 前端的产品体验、视觉层级、交互规则和工程验收标准。它是设计系统的事实源；实现和 review 冲突时以本文为准，brief 只能加不能减。

机器守卫：

- `scripts/check-frontend-design-tokens.py`（带 `--self-test`，进 CI `frontend.yml`）：禁止在组件里写任意字面量颜色、Tailwind 原始色阶（`slate-*`、`emerald-*`、`sky-*` 等）和固定 `white` / `black` 工具类，只能走 `index.css` 的语义 token；存量用只收缩的 BASELINE 表管理。
- `scripts/check-frontend-protocol-routes.py`：面板不得直接引用 Yggdrasil 协议路由。
- `bunx react-doctor . --no-supply-chain`：本地 advisory 组件检查（配置在 `doctor.config.ts`，豁免必须带理由）；既有 error 清零前不进 CI 硬门禁。

## 0. 产品方向：Personal Space 与二分范式

AsterYggdrasil 不应该像一个管理后台，而应该像一个属于 Minecraft 玩家的小空间。玩家来到这里，先看到的是自己的游戏角色、喜欢的皮肤和能轻松完成的事情，而不是 UUID、Token、对象存储和 API 术语。

站点仍然有**两种并存且都合法的界面范式**，不要用一套通用模板覆盖全站：

|      | 用户面（玩家空间 Personal Space）                                                                               | 管理区（应用模式）                                       |
| ---- | --------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------- |
| 范围 | 账户工作区 `/app/account/**`（总览、玩家身份、材质衣柜、账户与安全、活动记录、帮助与指南）及同源的公开/认证入口 | `/admin/**` 全部                                         |
| 气质 | 玩家的个人小空间：轻盈、温暖、有站点感；天空蓝品牌色；角色与材质是视觉主角                                      | 运营个人空间：可扫描、可重复操作、信息密度中高、视觉克制 |
| 背景 | 允许氛围背景（柔和渐变、天空/星空层次、角色预览），但遵守第 5、6 节的 token 规则                                | 默认 `AdminSurface` 平铺，不做氛围背景                   |
| 密度 | 低到中，优先叙事、角色展示和引导                                                                                | 中到高，优先扫描和批量操作                               |
| 卡片 | 允许玩家空间面板和重复项卡片，但不卡片套卡片                                                                    | 只用于真正分组和重复项                                   |

两条铁律：

1. **不把管理区的 app 模板反向强加给用户面。** 总览、玩家身份、衣柜、材质库不要退化成“工具面板 + 数据表”堆叠；角色、皮肤预览和引导是产品要求，不是违规。
2. **不把用户面的品牌氛围带进管理区。** `/admin/**` 不放 hero 背景、装饰渐变和大图；管理区的品牌识别只通过 token 体现。

## 1. 产品气质

### 1.1 用户面（玩家空间）

关键词：

- 属于 Minecraft 玩家的小空间，不是营销官网，不是管理后台
- 轻盈：大面积留白、柔和底色、避免层层边框和卡片堆叠
- 温暖：不冰冷的文字、亲切的空状态、细腻的状态反馈；失败消息说明原因和下一步
- Minecraft 角色、皮肤/Cape 预览是页面视觉主角；UUID、Hash、Token 等技术信息折叠或放次级位置
- 文案面向玩家工作流（“创建身份”“上传皮肤”“绑定到角色”），不写成内部模块清单

避免：

- UUID、Token、对象存储、API、会话等技术名词主导首屏
- 营销页堆砌：多屏 hero、大卡片墙、CTA 轰炸；欢迎区只做一屏问候 + 当前身份 + 下一步
- CRUD 表格风（“玩家身份列表 + 操作列”）当作玩家身份页主形态
- 大面积蓝色铺底；明亮色和暗色都只把品牌蓝用于按钮、链接、选中态和少数强调
- emoji 当图标（欢迎语/空状态的装饰符号除外，且不作为唯一信息载体）
- 纯色 `#000000` 的暗色底，或暗色里大量蓝色发光效果（避免电竞控制台感）

### 1.2 管理区（应用模式）

关键词：

- 操作型、清楚、稳定
- 可扫描：字段分层明确，常看信息直接展示，低频操作收进详情
- 可重复操作：表格、筛选、批量动作语义一致
- 信息密度中高，但不拥挤

避免：

- 装饰性卡片、氛围背景、大图
- 把所有数据堆进一张表；字段变多时拆 detail dialog / detail panel
- 在列表里塞一排输入框、下拉框、开关；能展示态 + 详情编辑解决的不做行内编辑
- 交互元素数量失控；可点击区域做小逼用户点窄条

页面壳统一用 `AppPageShell`（管理区和用户区共用）：`max-w-[96rem]`、`px-4 sm:px-6 lg:px-8`、`py-5 sm:py-6`、`gap-5`，所有页面左右边距一致；管理区是固定 app shell（对齐 AsterDrive）：顶部栏保持静止，`<main>` 是唯一页面滚动容器，页面不要自己变成滚动容器。

`/admin/about` 沿用 AsterDrive 关于页形态：品牌标识、定位文案和版本/通道徽章直接落在页面背景上，不加卡片或渐变装饰；构建信息用 quiet tiles（`bg-secondary/60`），项目资源用外链行；文档链接指向 `https://yggdrasil.docs.astercosm.com/`。

### 1.3 账户工作区 `/account` 的地位

`/account` 是玩家空间核心，介于站点与工具之间：

- 用户侧页面复用 `AppLayout` / `.app-shell` 的背景体系，不要每个页面再铺一套独立大背景；只有建立页面主视觉时，才在局部 hero 内做背景
- hero 承担欢迎和方向感，不堆统计（“玩家身份数量”这类指标对玩家下一步行动没帮助，不进 hero）
- hero 可以使用 Minecraft 场景图或当前角色预览作右侧主视觉，与左侧文字柔和过渡，不出现硬切边界；桌面和手机端都保持“文字侧到角色侧”的横向或上下自然过渡，文字区域必须保持足够对比度
- 总览不是统计仪表盘：由问候、当前身份、快捷开始、最近的外观、帮助入口组成；能力限制只在存在生效限制时以提示条出现，近期活动收进活动记录页
- 快捷操作是入口卡：可以带柔和的品牌色图标底块（`bg-primary-soft text-primary`），文案写结果（“创建身份”“上传皮肤”“探索材质库”）
- 启动器接入（API Root、拖拽接入、服务端 JVM 参数）属于帮助与指南，不再塞在总览页；帮助页另提供“玩家文档”外链到 `https://yggdrasil.docs.astercosm.com/players/`
- 上传皮肤时先根据手臂像素自动识别经典/细胳膊模型并回填模型选择（可手动覆盖），拖拽框里显示所选皮肤图片预览；检测是启发式，拿不准时保持当前选择
- 玩家身份详情面板不展示完整 UUID 和槽位明细：只给“复制 UUID”按钮和皮肤/披风入口；材质操作弹窗从材质衣柜选择已有材质绑定，页内上传只进材质衣柜、不自动绑定
- 工具区块（如 `LauncherSetupCard`）内部自足，不塞重复导航按钮
- 顶部栏参考 AsterDrive：只保留收起/展开侧栏图标按钮（`SidebarSimple`）和用户头像菜单，不铺一排独立按钮；主题（Light / Dark / System）、语言（EN / 中文）以及“账户与安全”入口收进用户菜单，当前账户页等同桌面端用户面

## 2. 操作入口分类法

所有按钮和入口必须能归入下面五类之一，位置跟着类别走。

### 2.1 全局操作

作用范围：整个站点或当前登录会话。

位置：ShellTopbar、侧栏底部用户卡、用户菜单、主题/语言切换。

例子：主题切换（Light / Dark / System）、语言切换、退出登录、返回管理区。

### 2.2 导航入口

作用范围：切换当前位置。

位置：ShellSidebar（`shellNavigation.ts` 驱动）、面包屑、页面间 Link。

用户面导航固定分组和顺序（桌面侧栏显示分组小标题，移动抽屉同样分组）：

| 分组                | 入口       | 路由                            |
| ------------------- | ---------- | ------------------------------- |
| WORKSPACE（工作区） | 总览       | `/app/account`                  |
|                     | 玩家身份   | `/app/account/profiles`         |
|                     | 材质衣柜   | `/app/account/wardrobe`         |
|                     | 材质库     | `/textures`（站点侧，整页跳转） |
| PERSONAL（个人）    | 账户与安全 | `/app/account/settings`         |
|                     | 活动记录   | `/app/account/audit`            |
|                     | 帮助与指南 | `/app/account/help`             |

规则：

- 用户面导航表达玩家流程顺序（身份 → 外观 → 发现 → 设置/帮助），不是后端模块清单
- 兼容 redirect（`/dashboard/*`、`/app/*`）不作为导航目标出现
- 侧栏在品牌下方提供“我的 / 管理”两区切换（`shell.views.mine` / `shell.views.admin`，分段控件），只对有管理权限的账号显示（管理员或持有任意 operator scope）；普通玩家不显示切换器
- 切换器**只改变侧栏展示的导航分区，不改变当前页面**；当前页面只在用户点击导航链接时变化。路由进入 `/app/admin/**` 时分区默认同步到“管理”，进入其他 `/app/**` 时同步到“我的”
- “我的”显示 WORKSPACE 与 PERSONAL 两组；“管理”只显示 `admin` 导航项；分区切换不重置侧栏收起状态和移动抽屉外其他状态

### 2.3 当前页面操作

作用范围：当前页面或当前资源集合。

位置：页面工具条（搜索、筛选、刷新、上传入口）、PageHeader 右侧。

例子：衣柜搜索、材质标签筛选、刷新、上传材质、创建身份。

规则：

- 页面主操作最多一个 primary 按钮；其余用 outline / ghost
- 筛选控件（如标签筛选 Popover）归这里，不用 Dialog 承载轻量筛选

### 2.4 对象操作

作用范围：具体对象（材质、身份、会话、用户、任务）。

位置：卡片/行内按钮、对象详情面板、对象菜单。

例子：预览、复制 UUID、下载、设为默认、改名、管理外观、撤销会话、封禁、复核举报。

规则：

- 危险操作（删除身份、封禁、撤销他人会话）走 destructive 视觉 + 确认，和日常外观修改不在同一视觉层级；删除身份放对象详情的独立危险区
- 对象菜单动作顺序稳定：查看 → 编辑/管理 → 危险操作在底部
- 参考 AsterDrive 的操作习惯：卡片/行主区域单击选中（或在详情面板展示），动作收进“更多（⋯）”下拉菜单或详情面板按钮，不把多个 icon 按钮横铺在卡片行内；当前选中对象的常用操作在详情面板露出来（如“管理外观”“重命名”）
- 移动端不依赖 hover 或右键：更多按钮常显且 ≥ 36px 可点；“更多”菜单条目带文字标签和图标

### 2.5 危险操作

规则：

- destructive 视觉状态 + 明确确认（ConfirmDialog）
- 复杂 Dialog 内使用 inline confirmation，不嵌套第二层弹窗
- 文案必须说明影响对象和数量（“删除材质并释放存储”优于“删除”；删除身份要说明 UUID 消失、材质绑定解除、启动器 token 失效）
- 管理区危险操作必须留审计痕迹（后端职责，但文案要如实）

## 3. Dialog 规范

### 3.1 Dialog 类型

#### ConfirmDialog

简单确认。内容短，只有取消和确认，不承载搜索、编辑、分页。危险确认必须写明影响对象。

#### FormDialog

创建或编辑单个对象（身份改名、封禁设置、外部认证 provider 配置）。

- 字段分组清楚，错误靠近字段显示
- footer 固定，保存按钮提交中 loading
- 提交有 ref 门闩（见 3.3）

#### PickerDialog

选择目标（选择材质应用方向、选择标签集合超轻量时例外走 Popover）。

- 可搜索、当前选择明确、确认按钮在 footer

#### ManagerDialog

管理一组资源（标签库、封禁记录、会话列表升级版）。

- 搜索/过滤区固定在列表上方，列表独立滚动
- 支持分页或加载更多
- 行内编辑/删除用 inline confirmation，不嵌套确认弹窗

### 3.2 Footer 与滚动

- footer 不随内容滚动；header 不被滚走；搜索框不被列表滚走
- 主按钮右侧，移动端可整宽
- 滚动只发生在内容列表区域，body 和内部列表不同时滚
- 移动端 Dialog 尽量近全屏，header 固定、footer 固定、内容独立滚动
- 有未保存变更时保存按钮才可用；取消必须能明确放弃草稿

### 3.3 异步提交 ref 门闩（usePendingAction 契约）

创建、保存、确认、登录、上传等异步提交动作必须有**同步防重复提交门闩**。

规则：

- 不只依赖按钮 `disabled` 或 React `useState` 的 `submitting` 防重复提交；state 更新存在异步空窗，连续点击或回车仍可能重复进入
- 表单提交、按钮点击、键盘回车共享同一个 pending guard
- 单例提交用 ref-backed hook（`usePendingAction`）；按资源 ID 操作用 `usePendingId` 形态
- guard 在进入异步动作前**同步置位**，在 `finally` 中释放
- UI 仍要展示 pending：禁用相关按钮、按钮内 spinner、替换文案
- 批量 key、跨列表刷新等额外语义可以保留局部 ref-backed 状态，但不退回只靠 `useState`

## 4. 加载状态规则（Skeleton vs Spinner）

**列表和区域 loading 用 Skeleton；按钮和动作 loading 用 spinner。** 这是硬规则，不是偏好。

用 Skeleton（`@/components/ui/skeleton.tsx`，或 `SkeletonTable` 等组合件）：

- 列表、卡片网格、表格区域的首次加载
- 详情面板/区块的内容加载
- 图片占位（captcha 预览、材质大图、裁剪源图、角色预览）
- 整页/整区过渡（路由 Suspense fallback 之外的页面内首次加载）

用 spinner（`Icon name="Spinner"` + `animate-spin`）：

- 按钮内的提交/刷新/保存进行态
- 行内动作（撤销、重试、测试连接）的进行态
- 搜索输入框内的即时查询进行态
- 有具体语义的短动作（“正在验证登录方式”），spinner 旁边可以带文案

不允许：

- 用一个居中 spinner + “加载中”文案占满列表/区域（这是被替换掉的旧模式）
- 给 Skeleton 加循环动画之外的解释文字；Skeleton 不说话，`aria-hidden` 由组件自己保证
- 区域已经渲染出结构后（刷新、翻页）整区闪 Skeleton；翻页保留旧内容 + 顶部 spinner 指示

## 5. 视觉规范

### 5.1 双主题色彩 token

全站颜色从 `src/index.css` 的主题 token 走，亮暗两套值，跟随 `.dark` 类切换。**禁止在组件里写 `bg-[#hex]`、`text-[#hex]`、`bg-[#hex]/xx`、`shadow-[...rgba(...)]` 等字面量颜色，禁止用 `emerald-*`、`sky-*` 等原始色阶表达品牌/状态色，也禁止 `bg-white`、`border-white/10`、`shadow-black/25` 这类固定 `white` / `black` 工具类**——由 `scripts/check-frontend-design-tokens.py` 机械拦截。

亮色主题 Light（默认）：天空、云层、清爽、柔和、温暖。

| Token             | 色值                  | CSS 变量                  | 用途                 |
| ----------------- | --------------------- | ------------------------- | -------------------- |
| Background        | `#F5F7FC`             | `--background`            | 页面背景             |
| Surface           | `#FFFFFF`             | `--card`                  | 内容表面             |
| Surface Secondary | `#EEF2FA`             | `--secondary` / `--muted` | 次级区域             |
| Primary           | `#557CE8`             | `--primary`               | 主按钮、链接、选中态 |
| Primary Soft      | `#E9EFFD`             | `--primary-soft`          | 选中底色、图标底块   |
| Text Primary      | `#263653`             | `--foreground`            | 主文字               |
| Text Secondary    | `#78869E`             | `--muted-foreground`      | 次级文字             |
| Border            | `#E5EAF2`             | `--border`                | 必要分隔             |
| Warm Accent       | `#EBCDB5`             | `--warm-accent`           | 温暖装饰（小面积）   |
| Overlay           | `rgb(15 23 42 / 35%)` | `--overlay`               | 移动抽屉遮罩         |

暗色主题 Dark（深夜星空）：深邃、宁静、星空、蓝紫、低刺激。

| Token             | 色值                | CSS 变量                  | 用途                 |
| ----------------- | ------------------- | ------------------------- | -------------------- |
| Background        | `#111827`           | `--background`            | 页面背景             |
| Surface           | `#1A2435`           | `--card`                  | 内容表面             |
| Surface Secondary | `#202D42`           | `--secondary` / `--muted` | 次级区域             |
| Primary           | `#7094F5`           | `--primary`               | 主按钮、链接、选中态 |
| Primary Soft      | `#24334D`           | `--primary-soft`          | 选中底色、图标底块   |
| Text Primary      | `#EDF2FF`           | `--foreground`            | 主文字               |
| Text Secondary    | `#A5B1C6`           | `--muted-foreground`      | 次级文字             |
| Border            | `#303D52`           | `--border`                | 必要分隔             |
| Warm Accent       | `#CDAE96`           | `--warm-accent`           | 温暖装饰（小面积）   |
| Overlay           | `rgb(2 6 23 / 55%)` | `--overlay`               | 移动抽屉遮罩         |

规则：

- 视觉体系沿用 AsterDrive 的 **D9 borderless**：表面靠三级色阶分区（`--background` → `--card` → `--secondary`），页面大区块、卡片、侧栏、顶部栏默认不画边框也不加阴影；输入框、浮层（Dialog/Menu/Popover）和必要的 hairline 分隔（`border-border/60`）保留边界；状态提示用语义色浅底（如 `bg-warning/10`、`bg-destructive/10`）而不是描边
- 亮暗主题保持同一品牌蓝色相，只调明度和饱和度；不要变成两套品牌
- 角色/材质预览区域使用中性背景（`--secondary` 或独立中性底），不让主题色或渐变影响 Minecraft Skin 的真实颜色
- 暗色主题不要大面积蓝色发光、霓虹描边或高饱和渐变
- 成功、警告、错误使用独立语义色（`--success` / `--warning` / `--destructive`），不要全部依赖品牌蓝
- 公开区专属 token 继续保留（`--public-surface`、`--public-foreground`、`--public-card`、`--public-card-strong`、`--public-footer`），公开侧换肤在后续阶段按同一套品牌色收敛；公开入口组件里继续写 `bg-public-surface` 等
- 用户面有一层公开区 token；常规表面/文字用主题 token：`background`、`card`、`muted`、`secondary`、`border`、`popover`、`foreground`、`muted-foreground`、`primary`、`primary-soft`、`accent`……

### 5.2 品牌固定色

当前**没有**允许不随主题变化的固定色。旧版深绿侧栏 `--shell-sidebar` 已废弃：侧栏与其他表面一样跟随主题 token（亮色表面/暗色表面 + 主题前景文字）。任何新的固定色需求先问：它真的不跟随主题吗？表面/文字类颜色一律跟随主题。

### 5.3 品牌蓝与语义色纪律

- Aster Blue `#557CE8` / Night Blue `#7094F5` 是唯一品牌强调色：主按钮、链接、当前导航项、选中态、关键图标
- 大面积背景和卡片用表面 token，不用品牌蓝铺底
- 绿色是独立语义色（成功、健康、已完成状态），不再承担品牌识别；不得用 `emerald-*` 做按钮、标题、hero 强调
- 警告、错误、成功分别用各自语义 token，不靠品牌色区分
- 温暖色（`--warm-accent`）只做小面积装饰和帮助/欢迎区域的氛围，不做文字主色

### 5.4 间距、密度、字体

- 管理区和用户区共用 `AppPageShell`：内容宽度 `max-w-[96rem]`，横向 padding `px-4 sm:px-6 lg:px-8`，纵向 `py-5 sm:py-6`，区块间距 20–40px（`gap-5`～`gap-10`）
- 圆角 10–18px：面板/卡片用 `rounded-xl`，小控件 `rounded-lg`，头像和徽章可用全圆
- D9 borderless：卡片、面板、侧栏默认不画边框、不加阴影，靠三级表面色阶和留白分区；只有输入框、浮层和必要 hairline 分隔保留边界（`border-border/60`），阴影基本不用，仅浮层和 sticky 控件
- 横向安全边距统一；shell 层边距收口在 shell 组件，页面不各写一套 magic spacing
- 管理区表格“分割线满宽，文本内容留边距”；容器 padding 优先用 `AdminSurface` 的 `padded` 开关而不是手写 `p-0`
- 字体：Inter Variable + 系统中文字体（`--font-sans`），不随 viewport 缩放；小面板内不用 hero 级标题；长名称 truncate；letter spacing 默认 0
- 卡片不套卡片；卡片只用于真正分组、工具面板和重复项

### 5.5 图标

- 统一走 `Icon` 组件（react-icons/pi），不手写 SVG，不用 emoji 当图标；不引入第二套图标库
- icon-only 按钮必须有 `aria-label`
- 普通行入口 icon `size-5`；按钮内图标随按钮尺寸；大型空状态可用 `size-8`+
- 快捷操作卡的图标可以放在柔和圆角底块（`bg-primary-soft text-primary`）；入口列表、流程项、说明步骤的图标裸露展示；只有需要明确点击目标、徽章、头像占位或视觉分组时才加背景

### 5.6 主题模式（Light / Dark / System）

- 默认：Light。用户可手动切到 Dark 或 System（跟随系统）
- 用户选择持久化（localStorage），刷新后保持；System 模式监听系统配色变化实时切换
- 在 `<html>` 上切换 `.dark` 类并同步 `color-scheme` 与 `<meta name="theme-color">`（亮 `#F5F7FC`，暗 `#111827`）
- 用户手动选择优先于系统偏好；未保存过偏好时按 Light 处理
- 主题与语言偏好入口放在用户菜单里（分段控件），不在顶部栏单独占位
- 主题切换过渡保持 160ms（`theme-switching` + `data-theme-surface`），并尊重 `prefers-reduced-motion`

## 6. 公开区背景与暗色切换规则

公开区的氛围背景（渐变、图片叠加）是产品识别的一部分，但它的主题切换必须是平滑的。

### 6.1 唯一允许的机制：亮/暗双层 opacity 交叉淡入

**禁止在同一元素上用 `dark:bg-[linear-gradient(...)]`、`dark:bg-[url(...)]`、`dark:bg-[radial-gradient(...)]` 切换 `background-image`。** 渐变和图片无法平滑插值，主题切换时表现为硬切。

需要亮暗不同背景图/渐变时，用**两层元素、各持一套背景、用 opacity 交叉淡入**：

```tsx
{
	/* 亮色层 */
}
<div
	data-theme-surface="public-backdrop"
	className="absolute inset-0 bg-[linear-gradient(...亮色版...)] opacity-100 dark:opacity-0"
/>;
{
	/* 暗色层 */
}
<div
	data-theme-surface="public-backdrop"
	className="absolute inset-0 bg-[linear-gradient(...暗色版...)] opacity-0 dark:opacity-100"
/>;
```

要点：

- 两层都要挂 `data-theme-surface="public-backdrop"`，主题切换时 opacity 走 `index.css` 里 180ms 的过渡
- 两层内容完全一致时（如同底渐变）不需要双层；只有亮暗**内容不同**才拆两层
- 纯颜色（`background-color`）可以插值，永远用 token 切换，不需要双层

这条规则已被 react-doctor 和测试锚定（`PublicEntryShell.test.tsx` 断言 backdrop 层无 `dark:bg-[`）；review 时见到新的 `dark:bg-[linear-gradient|radial-gradient|url]` 一律打回。

### 6.2 公开区表面

公开区的可读面板（hero 上的卡、法务正文、错误页侧栏）用第 5.1 节的 public token，让主题系统真正覆盖公开区。面板上的文字对比度按 WCAG AA 检查亮暗两态。

## 7. 动效档位

动效用于说明状态变化和层级关系，不用于装饰，不用于掩盖信息架构问题。

| 场景                                             | 时长                       | 机制                                                                     |
| ------------------------------------------------ | -------------------------- | ------------------------------------------------------------------------ |
| 主题切换（颜色/边框/阴影 token 过渡）            | 160ms                      | `index.css` `theme-switching` + `data-theme-surface`                     |
| 公开区背景层亮暗交叉淡入                         | 180ms                      | `data-theme-surface="public-backdrop"` opacity 过渡                      |
| 浮层（Dialog/Popover/Menu/Select/Tooltip）入退场 | 100-150ms                  | `data-open`/`data-closed` + `animate-in/out` + `fade`/`zoom`             |
| Dialog/Sheet/侧栏                                | 100-220ms                  | 同上，复杂面板可到 240-300ms                                             |
| 常规 hover/focus/selected/disabled               | 120-180ms                  | 只过渡颜色、边框、阴影、透明度                                           |
| 高度/折叠类                                      | 展开 180-220ms，收起 160ms | `grid-template-rows` 模式（参考 `ErrorPage` 详情折叠），不用自然高度过渡 |
| 路由级进场                                       | 220-260ms                  | `app-route-transition` / `auth-card-transition` keyframes                |

规则：

- 浮层必须保留入退场动效；扁平化 Dialog 结构时不删 `data-open`、`data-closed`、`animate-in`、`animate-out`、`fade`、`zoom` 类
- 进入 `cubic-bezier(0.22, 1, 0.36, 1)` 或 `ease-out`，退出 `ease-in`；同类组件不要各自发明 easing
- hover/动效不允许改变布局尺寸；可以用背景、边框、阴影、透明度，谨慎用 transform
- 所有非必要动效支持 `prefers-reduced-motion`：Tailwind 类用 `motion-reduce:animate-none` / `motion-reduce:transition-none`，JS 动画读 `matchMedia("(prefers-reduced-motion: reduce)")` 后 duration 置 0
- 循环动画只用于 loading / 播放中 / 任务进行中；普通页面不用循环装饰动画
- 动画不能是唯一信息来源；动画消失后状态仍要由文本、图标、颜色或布局表达

## 8. 状态规范

每个重要组件考虑这些状态：

- loading（按第 4 节归位：区域 Skeleton / 动作 spinner）
- loading more（列表底部加载更多，保留已有内容）
- empty（说明当前状态，并给下一步动作，例如“创建第一个身份”）
- filtered empty（筛选/搜索无结果，与 empty 区分文案）
- error（说明原因和可执行的下一步，不静默失败）
- saving / submitting
- disabled
- selected / hover / focus
- destructive confirming

异步按钮规则：

- 提交中显示 loading 并禁用重复点击（配合 3.3 的 ref 门闩）
- 成功反馈用 toast 或局部状态；错误反馈不只写 console
- 空状态文案说明当前状态，不泛化（“没有匹配标签” ≠ “标签库为空” ≠ “还没输入条件”）

## 9. 可访问性规范

最低要求：

- 文本对比度 WCAG AA（亮暗两态都查）
- 所有交互元素有可见 focus（`focus-visible:ring-*`）
- icon-only 按钮有 `aria-label`，且文案走 i18n
- 键盘 tab 顺序符合视觉顺序
- Dialog/Popover 打开后焦点进入，Escape 关闭规则一致（Base UI 组件自带，不要手写 portal + 全局 keydown 重造）
- 表单字段有 label
- 不用 hover 作为唯一信息来源
- 浮层 trigger 带 `aria-haspopup` / `aria-expanded` / `aria-controls`（Base UI 的 Popover/Menu/Select 会自动接线；手写组件必须补齐）

## 10. 文案和 i18n

- 所有用户可见文本走 i18n；zh-CN 与 en-US 同步补，英文不机器直译，保持同等信息密度和语气
- 中文文案结尾不加句号（`。`）；英文按常规标点。标题/按钮文案不加营销口号和大而空的三连描述，直接写用户能做什么（“新建一个玩家名”优于“拥有更多角色”）
- 标题已经表达的意思不再在上面加 eyebrow 重复一遍
- 按钮文案表达动作结果（“创建身份”“绑定到角色”“上传皮肤”），不写含糊动词
- 用户面文案面向玩家工作流，少用技术术语；技术信息（UUID、hash、协议路径）可展示但放次级位置
- 首页/个人空间短描述要短；完整步骤说明放帮助与指南
- 危险操作确认文案必须包含影响对象或数量
- 不同上下文不复用含义不清的 key；新 key 放对应 locale 文件（`shell.json` 站点框架/通用、`account.json` 个人空间、`admin*.json` 管理区、`public.json` 公开区）

## 11. 前端工程规范

代码约束：

- React 19 + Vite + TypeScript 当前栈；禁止 TS enum，用 `as const` 对象或 union type；类型导入 `import type`
- API 类型从 `@/types/api` 导入，不手写 `api.generated.ts` 的替代品
- 优先复用 `components/ui`、`components/common`、`lib` 下已有模块；新浮层用 Base UI 封装（`ui/dialog.tsx`、`ui/dropdown-menu.tsx`、`ui/select.tsx`），不手写 portal/定位/Escape
- 服务层策略（credentials、缓存、重试、资源身份）不进组件；遵守 `AGENTS.md` 的“前端服务层治理”
- 页面按领域拆目录：页面文件只组装，状态与数据编排放同域 hook/controller，子区块独立成文件；单文件保持在 400 行左右，超 1000 行 CI 拒绝
- 角色预览（`MinecraftPreview`）保持懒加载（`MinecraftPreviewPanel`），不能进入口 chunk；3D 预览由 `components/yggdrasil/preview/` 下的自研 WebGL 渲染器实现（保留所有面、不做背面剔除，UV 内缩避免图集串色），无 WebGL 或失败时回退到中性底上的 2D 静态贴图，不得重新引入 `three`/`skinview3d`
- 主题、颜色、圆角、字体只能用 `index.css` token 和 Tailwind utility；新增语义 token 先在 `index.css` 声明亮暗两值，再写进本文 5.1 表

测试和验证：

- `cd frontend-panel && bun run check`；组件行为变更补/同步对应测试
- `python3 scripts/check-frontend-design-tokens.py --self-test && python3 scripts/check-frontend-design-tokens.py`；清理硬编码颜色时同步收缩 BASELINE
- react-doctor 本地 advisory 检查：`bunx react-doctor . --no-supply-chain`；新增豁免必须带理由
- 关键 UI 变更至少检查 375px、768px、1024px、1440px，亮色和暗色两态
- 主题 store、导航结构、总览页和玩家身份页的改动必须补单测；涉及真实流程时同步更新/补 `e2e/`
- 预览组件（`MinecraftPreview`）必须做非空渲染与失败回退检查；预览用几何/姿态/UV 逻辑放 `components/yggdrasil/preview/` 并补单测，普通 UI 不引入无关 3D/canvas 运行时

## 12. 新功能设计自查清单

提交或评审新前端功能前，先回答：

- 这个页面属于玩家空间还是管理区？规则用对了吗？
- 这个入口属于全局、导航、页面、对象还是危险操作？导航入口是否落在第 2.2 节的分组里？
- Dialog 是哪种类型？header/footer 固定了吗？滚动区域唯一吗？
- 异步提交有 ref 门闩吗？
- loading 归位了吗（区域 Skeleton / 动作 spinner）？empty 和 filtered empty 区分了吗？
- 新颜色是 token 吗？有没有字面量 hex/rgba 或 `emerald-*`？亮暗两态都检查了吗？
- 角色/材质预览背景是中性色吗？暗色下有没有过度蓝色发光？
- 有没有 `dark:bg-[...]` 切背景图？有就拆双层 opacity
- 浮层用的是 Base UI 封装吗？trigger 的 aria 属性在吗？
- 动效在档位表内吗？支持 `prefers-reduced-motion` 吗？
- icon-only 按钮有 `aria-label` 吗？文案走 i18n 了吗？zh/en 同步了吗？
- 角色预览是否懒加载，入口 chunk 预算没有被撑大？
- 卡片/侧栏/顶部栏有没有多加不必要的边框或阴影？对象操作是否收进更多菜单或详情面板？
- 这个组件复用了已有模式，还是新造了一次性布局？

答不上来就先不要写 UI。先把交互层级想清楚，代码自然会少很多。
