# 材质生命周期状态机

材质的生命周期由**三张显式表中的数据行**表达——`wardrobe_items`(衣柜成员)、`texture_library_rounds`(公开库审核轮次)与 `minecraft_profile_texture` 绑定行(装备关系)。`minecraft_textures` 资产行本身没有任何生命周期旗标列:成员是一行、审核状态是一行、装备是一行。

新增转移时,必须在同一次变更中更新本页。

## 三个维度

| 维度 | 存储 | 含义 |
| --- | --- | --- |
| 衣柜成员 | `wardrobe_items` 行(`texture_id` 唯一) | 资产在拥有者的衣柜里(可浏览、可再装备、豁免 unreferenced 清理) |
| 公开库审核轮次 | `texture_library_rounds` 行(`texture_id` **不唯一**——一轮一行) | 资产在公开库的审核历史;每纹理至多一个**活跃**轮次(`pending_review` 或 `published`),由提交路径在纹理行锁下保证 |
| 装备 | `minecraft_profile_texture` 行 | 哪个角色穿哪个槽位(多个角色可共享一件资产) |

资产行(`minecraft_textures`)本身只承载身份与内容数据:拥有者、hash、存储键、尺寸、可见性。衣柜展示名存放在 `wardrobe_items` 条目上。

## 衣柜成员规则

- **进入路径**:上传(上传即进入衣柜,展示名在存储事务内完成规范化)、moderation 转化(注册扫描把「绑定在 profile 上但不属于衣柜」的纹理转化进衣柜)、公开库复制(把已发布的材质收进自己的衣柜——来源行在行锁下重新校验公开可见性)、以及 `store_or_reuse_wardrobe_texture` 的复用回填。
- **目前没有「移出衣柜但保留资产」的操作。**唯一出路是删除资产本身(条目随之删除)。
- 条目行是**权限与清理守卫**,不是装饰:
  - 衣柜操作(浏览/删除)要求 owner 且该纹理存在条目行。管理端库删除端点额外要求衣橱成员资格(在锁定行上检查),仅绑定于档案的纹理会以 `NotFound` 呈现,而不是连同绑定一起被级联删除。
  - `cleanup_texture_asset_if_unreferenced` 跳过存在条目行的纹理——收藏资产不会被 unreferenced 清理回收,只能通过显式衣柜删除移除。
- 展示名存放在条目行(`wardrobe_items.display_name`),创建与更新时做规范化;条目在事务中途消失的改名会显式失败,而不是提交一个没有标签的半成品。

## 公开库审核轮次

每次提交都会打开一个**不可变**的轮次行。审核决定通过 `round_id` 寻址,因此决定只会落在审核者实际渲染的那一次提交上。

```
                    ┌─审批──▶ Published ──下架 / 举报处置──▶ Withdrawn
(无活跃轮次) ───────┤                        (轮次保留为历史)
                    │ 提交
                    │                ┌─拒绝──▶ Rejected
                    └─▶ PendingReview
                           │
                           └─重新提交 ──▶ pending 轮关闭为
                                          Withdrawn,并打开新轮次
                                          (round_no + 1);对
                                          withdrawn / rejected 的
                                          纹理再次提交同样如此
```

- **轮次一旦被取代即不可变。**round id 永远精确指向一次提交;审核决定不可能落在更新的轮次上,重新提交也从不刷新旧行——它把旧行关闭为 `Withdrawn`,并以递增的纹理内 `round_no` 打开新轮次。
- 提交要求 `visibility = public`,并在提交事务内的锁定资产行上重新校验;runtime 配置关闭审核时,提交直接落在 `Published`(`reviewed_at` 同一写入内落章)。对已 `Published` 的纹理再次提交会被拒绝:先撤回。
- 审批 / 拒绝 / 下架通过 `round_id` 寻址,并以条件 `UPDATE` 落地(匹配 `id + status + submitted_at`,对历史回填的 NULL 提交时间戳显式感知),在纹理行锁下执行,轮次在同一事务内锁定重读并校验状态。它们记录 `reviewed_at`、`reviewer_user_id` 与可选审核备注。
- 下架与举报处置将轮次移到 `Withdrawn`;对外协议映射为 `Private`。
- 用户撤回同样把活跃轮次标记为 `Withdrawn`(保留为历史——与管理员下架同一语义);对没有活跃轮次的纹理是幂等 no-op。
- 纹理在**没有活跃轮次**时对外即为 `Private`:从未提交,或所有轮次都到达终态(`rejected` / `withdrawn`)。管理端列表过滤使用同一规则——只剩终态轮次的纹理即使存在轮次行,也列在 `Private` 下。

## 组合状态判定规则

| 问题 | 规则 |
| --- | --- |
| 衣柜能删它吗? | owner + 该纹理存在 `wardrobe_items` 行 |
| unreferenced 清理会删行吗? | 仅当纹理**没有**衣柜条目 且 profile 绑定为零 |
| 存储对象能删吗? | 仅当 `count_by_storage_key(storage_key) == 0`(同内容的公开库副本会让对象继续存活) |
| 删除需要缓存失效吗? | 总是——走删除网关(`services::texture::deletion`),它会清 blob 反查与字节 LRU;失效在传播未知提交结果的事务错误**之前**执行 |

## 与删除和缓存的关系

每条移除路由(profile 解绑、衣柜删除、公开库管理删除、unreferenced 清理、管理端 hash 清理)都汇入 `services::texture::deletion`,它负责存储清理(按 storage-key 引用计数)与缓存失效(blob 反查 + 字节 LRU)。删除网关同时移除显式行(衣柜条目、该纹理的全部轮次),使 `texture_id` 上的 restrictive FK 不会导致资产行删除失败;hash 级清理在快照绑定前锁定每一行资产行。moderation 拒绝**不是**删除路由:它只把轮次状态改为 `Rejected`,资产不动。preview 端点仅在 hash 不再解析到任何纹理行**且**不匹配内置默认皮肤时返回 404——同 hash 的其它行(公开库副本)会让预览继续存活,默认皮肤回退同样如此。完整失效清单见 [caching.md](caching.md)。

## 为什么用行而不是列

旧模型在资产行上携带 `is_wardrobe_item`(一个没有置 false 路径的布尔)与五列 `library_*`,使「这件材质是什么」成为多个旗标的组合。行让成员关系与审核历史成为一等数据:唯一性由数据库约束保证、每一轮审核都是按 id 寻址的不可变行(决定只会落在审核者渲染的那次提交上,被取代的轮次保留为历史),未来衣柜功能(排序/分组/分享)是 `wardrobe_items` 上的新列——而不是新的旗标组合。
