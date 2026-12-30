# 材质生命周期状态机

材质的生命周期由**三张显式表中的数据行**表达——`wardrobe_items`(衣柜成员)、`texture_library_rounds`(公开库审核轮次)与 `minecraft_profile_texture` 绑定行(装备关系)。`minecraft_textures` 资产行本身没有任何生命周期旗标列:成员是一行、审核状态是一行、装备是一行。

新增转移时,必须在同一次变更中更新本页。

## 三个维度

| 维度 | 存储 | 含义 |
| --- | --- | --- |
| 衣柜成员 | `wardrobe_items` 行(`texture_id` 唯一;`(user_id, fingerprint)` 唯一) | 资产在拥有者的衣柜里(可浏览、可再装备、豁免 unreferenced 清理) |
| 公开库审核轮次 | `texture_library_rounds` 行(`texture_id` **不唯一**——一轮一行) | 资产在公开库的审核历史;每纹理至多一个**活跃**轮次(`pending_review` 或 `published`),由提交路径在纹理行锁下保证 |
| 装备 | `minecraft_profile_texture` 行 | 哪个角色穿哪个槽位(多个角色可共享一件资产) |

资产行(`minecraft_textures`)承载拥有者、`blob_id`、尺寸与模型——它没有任何公开性旗标:公开与否由公开库轮次表达(#264 移除了 `visibility` 列)。hash、对象键、MIME、大小和引用计数归 `minecraft_texture_blobs`。衣柜展示名存放在 `wardrobe_items` 条目上。

## 衣柜成员规则

- **进入路径**:上传(上传即进入衣柜,展示名在存储事务内完成规范化)、moderation 转化(注册扫描把「绑定在 profile 上但不属于衣柜」的纹理转化进衣柜)、公开库复制(把已发布的材质收进自己的衣柜——来源行在行锁下重新校验公开可见性)、以及 `store_or_reuse_wardrobe_texture` 的复用回填。
- **每个拥有者每个指纹只有一个条目**(指纹为 `{texture_type}:{texture_model}:{hash}`),由 `idx_wardrobe_items_user_fingerprint`(迁移 `m20261130_000001`)保证。repository 在每次插入和模型变更时写入 `fingerprint`。上传与公开库复制仍在拥有者行锁下先查指纹,遇到已分类的 `UniqueConstraint` 重试;注册扫描在拥有者与资产行锁下通过 `wardrobe_item_repo::collect_or_find_duplicate`(忽略唯一冲突的插入,再读出胜者)完成转化或改绑,扫描顺序与并发写入都不会再产生第二个条目。把模型改成拥有者已收藏的指纹时返回 `wardrobe.texture_duplicate`。约束之前已存在的重复条目被保留(grandfathered)而不是合并:texture id 最小的条目保留指纹,其余条目指纹为 NULL(三种后端的唯一索引都视 NULL 互不相同),行为不变。
- **转化不会凭空生成展示名。**展示名只存在于条目上;每次上传都在同一事务里创建条目,`m20261129_000001` 也只为衣柜行复制了标签,因此衣柜之外的绑定资产没有可继承的名字,转化出的条目不带名字。已存在的条目(改绑目标,或并发写入者创建的条目)从不被覆盖,名字得以保留。
- **目前没有「移出衣柜但保留资产」的操作。**唯一出路是删除资产本身(条目随之删除)。
- 条目行是**权限与清理守卫**,不是装饰:
  - 衣柜操作(浏览/删除)要求 owner 且该纹理存在条目行。管理端库删除端点额外要求衣橱成员资格(在锁定行上检查),仅绑定于档案的纹理会以 `NotFound` 呈现,而不是连同绑定一起被级联删除。
  - `asset::deletion::delete_asset` 的 `Unreferenced` 策略 跳过存在条目行的纹理——收藏资产不会被 unreferenced 清理回收,只能通过显式衣柜删除移除。
- 展示名存放在条目行(`wardrobe_items.display_name`),创建与更新时做规范化;条目在事务中途消失的改名会显式失败,而不是提交一个没有标签的半成品。

## 公开库审核轮次

每次提交都会打开一个**不可变**的轮次行。审核决定通过 `round_id` 寻址,因此决定只会落在审核者实际渲染的那一次提交上。

```text
                          ┌─审批──▶ Published ──下架 / 举报处置──▶ Withdrawn
(无活跃轮次) ── 提交 ────▶ PendingReview      (轮次保留为历史)
                          │
                          └─拒绝──▶ Rejected
                           │
                           └─重新提交 ──▶ pending 轮关闭为
                                          Withdrawn,并打开新轮次
                                          (round_no + 1);对
                                          withdrawn / rejected 的
                                          纹理再次提交同样如此
```

- **轮次一旦被取代即不可变。**round id 永远精确指向一次提交;审核决定不可能落在更新的轮次上,重新提交也从不刷新旧行——它把旧行关闭为 `Withdrawn`,并以递增的纹理内 `round_no` 打开新轮次。
- 提交本身即发布意图(资产行没有可见性列):提交在事务内的锁定资产行上校验活跃轮次——已 `Published` 的纹理再次提交会被拒绝:先撤回;runtime 配置关闭审核时,提交直接落在 `Published`(`reviewed_at` 同一写入内落章)。重绑已撤回的公开库材质会被 `wardrobe.texture_library_withdrawn` 拒绝,直到重新提交。
- 审批 / 拒绝 / 下架通过 `round_id` 寻址,并以条件 `UPDATE` 落地(匹配 `id + status + submitted_at`,对历史回填的 NULL 提交时间戳显式感知),在纹理行锁下执行,轮次在同一事务内锁定重读并校验状态。它们记录 `reviewed_at`、`reviewer_user_id` 与可选审核备注。
- 下架与举报处置将轮次移到 `Withdrawn`;对外协议映射为 `Private`。
- 用户撤回同样把活跃轮次标记为 `Withdrawn`(保留为历史——与管理员下架同一语义);对没有活跃轮次的纹理是幂等 no-op。
- 列表与响应均以最新轮次投影：无轮次或最新轮次 `Withdrawn` 映射为 `Private`；`Rejected` 保留为拒绝状态，不能一边显示拒绝一边落进私有筛选。
- 轮次与举报都携带内容证据快照(`texture_hash`、`texture_owner_user_id`、`texture_type`、`texture_model`、`texture_display_name`)，在轮次打开或举报提交时抓取。硬删除材质时两类行都保留为审核证据(#114)。最后一个资产引用消失后才释放 blob，但只要该内容仍有 pending 举报，blob 与预览对象会一直保留到最后一条 pending 举报处理完成；材质删除后管理端图片路由会按快照 hash 与保留的 blob 回退提供图片。
- 未决举报跟随内容：当举报目标资产已被删除、同一拥有者重新上传同一 hash 时，pending 举报改指向新的纹理行；同一资产重新提交打开的轮次会继承其 pending 举报（以及该拥有者/hash 下已失去目标资产的孤儿举报）。仍指向同一拥有者、同 hash 的另一存活资产（例如另一种皮肤模型）的举报会留在原资产上，确保接受它时仍能下架那个已发布资产。已处理举报保持历史记录，不跟随之后的内容。

### 举报生命周期

举报使用显式状态机(`services::texture::library::report_state` 中的 `State`、`Event`、`Effect`、`next`)：举报服务读取存储状态、询问 `next` 并执行返回的 effect；repository 的条件更新仍负责并发决议仲裁。

| 事件 | 从 → 到 | 效果 | 拒绝 |
| --- | --- | --- | --- |
| `File` | `Absent` → `Pending` | `Insert` | `Exists` |
| `Accept` | `Pending` → `Accepted` | `RecordDecision` | `Exists`, `NotPending` |
| `Reject` | `Pending` → `Rejected` | `RecordDecision` | `Exists`, `NotPending` |
| `Inherit` | `Pending` → `Pending`（改绑到新内容） | `RebindContent` | `Exists`, `NotPending` |

## 组合状态判定规则

| 问题 | 规则 |
| --- | --- |
| 衣柜能删它吗? | owner + 该纹理存在 `wardrobe_items` 行 |
| unreferenced 清理会删行吗? | 仅当纹理**没有**衣柜条目 且 profile 绑定为零 |
| 存储对象能删吗? | 仅当 blob 的 `ref_count = 0` 且 CAS 成功认领该物理代次（同一内容的公开库副本会让 blob 保持存活）；已认领的对象永不重新采用 |
| 删除需要缓存失效吗? | 总是——走删除网关(`services::texture::asset::deletion`),它把 blob 反查、字节 LRU 与 profile 失效登记为提交副作用,在提交确认成功或结果未知后执行 |

## 与删除和缓存的关系

每条移除路由(profile 解绑、衣柜删除、公开库管理删除、unreferenced 清理、管理端 hash 清理、档案删除、账号删除)都汇入 `services::texture::asset::deletion`,它负责存储清理(按 blob 引用计数与物理代次认领)与缓存失效(blob 反查 + 字节 LRU)。每个操作都有 `*_on(txn, effects, ..)` 形式:档案删除与账号删除把它组合进自己的事务,任何一步失败都不会留下部分删除;blob 只在确认提交后释放(见 [数据库句柄与事务](index.md#数据库句柄与事务))。账号删除会让该账号拥有的**全部**资产经过网关,包括衣柜之外保留的历史行:否则 users 外键级联会直接删掉它们而不释放 blob 引用。profile 解绑先锁资产再删绑定,与网关的加锁顺序一致。删除网关只移除不能随资产存活的行(衣柜条目、profile 绑定、标签绑定)并释放 blob 引用；审核轮次与举报**不会**随纹理删除——它们携带内容快照与宽松的历史 `texture_id` 保留为审核证据。blob 与预览清扫在任一 pending 举报指向该 hash 时跳过该代次；最后一条 pending 举报处理完成后会登记无引用 blob 的提交后清理。hash 级清理在快照绑定前锁定每一行资产行。moderation 拒绝**不是**删除路由:它只把轮次状态改为 `Rejected`,资产不动。preview 端点仅在 hash 不再解析到任何纹理行**且**不匹配内置默认皮肤时返回 404——同 hash 的其它行(公开库副本)会让预览继续存活,默认皮肤回退同样如此。完整失效清单见 [caching.md](caching.md)。

## 为什么用行而不是列

旧模型在资产行上携带 `is_wardrobe_item`(一个没有置 false 路径的布尔)与五列 `library_*`,使「这件材质是什么」成为多个旗标的组合。行让成员关系与审核历史成为一等数据:唯一性由数据库约束保证、每一轮审核都是按 id 寻址的不可变行(决定只会落在审核者渲染的那次提交上,被取代的轮次保留为历史),未来衣柜功能(排序/分组/分享)是 `wardrobe_items` 上的新列——而不是新的旗标组合。

## 物理对象与迁移边界

- 上传先持久化 `Uploading` 预留行，再写入独占的 `{shard}/{hash}/{generation}.png`。发布、引用计数增加、资产与衣柜条目在同一事务中提交；相同 hash 的并发发布由唯一 `active_hash` 仲裁，按数据库错误分类重试完整事务。
- 最后一个资产删除后，blob 从 `Active` CAS 到 `CleanupClaimed` 并释放 active hash。删除失败保留认领行供重试，新上传使用新代次，所以旧 worker 的延迟删除碰不到新文件。清扫保护正在上传的对象，并回收超时预留。单个对象清理失败不会中断整轮清扫:失败计入 `failed`,留给下一轮重试。
- 合并后的 `m20261129_000001_texture_assets_and_blobs` 不删除旧的重复资产，保留角色绑定、衣柜名、审核历史与既有对象键；旧对象 metadata/旗标列从 model 和数据库一起删除。迁移不可回滚，必须先备份。
- migration lock 对齐 AsterDrive：复用 Forge 协调；SQLite writer 必须单连接，在外层迁移事务之前关闭 FK、提交前检查完整性，成功和失败均恢复原 FK 模式。不另建文件锁。
- 离线 `database-migrate` 已持有独占 target session，网络数据库的 schema 迁移直接复用该会话，不再次开启启动锁会话。复制清单按外键顺序包含 blob、资产、衣柜与审核轮次；backfill marker 由目标迁移初始化，不作为产品数据复制。blob 引用外键在各数据库统一采用 `NO ACTION`。
