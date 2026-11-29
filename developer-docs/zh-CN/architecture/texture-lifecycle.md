# 材质生命周期状态机

材质的生命周期由**两张显式表中的数据行**表达——`wardrobe_items`(衣柜成员)与 `texture_library_entries`(公开库参与记录)——加上 `minecraft_profile_texture` 绑定行(装备关系)。`minecraft_textures` 资产行本身没有任何生命周期旗标列:成员是一行、审核状态是一行、装备是一行。

新增转移时,必须在同一次变更中更新本页。

## 三个维度

| 维度 | 存储 | 含义 |
| --- | --- | --- |
| 衣柜成员 | `wardrobe_items` 行(`texture_id` 唯一) | 资产在拥有者的衣柜里(可浏览、可再装备、豁免 unreferenced 清理) |
| 公开库参与 | `texture_library_entries` 行(`texture_id` 唯一) | 资产已加入公开材质库;`status` 记录当前所处阶段 |
| 装备 | `minecraft_profile_texture` 行 | 哪个角色穿哪个槽位(多个角色可共享一件资产) |

资产行(`minecraft_textures`)本身只承载身份与内容数据:拥有者、hash、存储键、尺寸、可见性。衣柜展示名存放在 `wardrobe_items` 条目上。

## 衣柜成员规则

- **进入路径**:上传(上传即进入衣柜)、moderation 转化(注册扫描把「绑定在 profile 上但不属于衣柜」的纹理转化进衣柜)、公开库复制(把已发布的材质收进自己的衣柜)、以及 `store_or_reuse_wardrobe_texture` 的复用回填。
- **目前没有「移出衣柜但保留资产」的操作。**唯一出路是删除资产本身(条目随之删除)。
- 条目行是**权限与清理守卫**,不是装饰:
  - 衣柜操作(浏览/删除)要求 owner 且该纹理存在条目行。
  - `cleanup_texture_asset_if_unreferenced` 跳过存在条目行的纹理——收藏资产不会被 unreferenced 清理回收,只能通过显式衣柜删除移除。
- 展示名存放在条目行(`wardrobe_items.display_name`),创建与更新时做规范化。

## 公开库参与状态转移

```
(无条目,visibility=public)
   │ 提交 ──▶ PendingReview ──审批──▶ Published
   │              │                       │
   │              └─拒绝──▶ Rejected      ├─下架──▶ Withdrawn
   │                                      ├─举报处置──▶ Withdrawn
   │ 用户撤回 ──▶ (条目删除)
   ▼
(无条目) ◀── Rejected 可重新提交:upsert 重启审核周期,提交无状态守卫
```

- 提交要求 `visibility = public`;runtime 配置关闭审核时,提交直接落在 `Published`。重复提交(包括 `PendingReview` 期间)会 upsert 条目并重启审核周期——提交没有状态守卫。
- 审批/拒绝/下架记录 `reviewed_at`、`reviewer_user_id` 与可选审核备注。
- 下架与举报处置将条目移到 `Withdrawn`(历史保留);对外协议映射为 `Private`。
- 用户撤回整行删除(回到从未提交的状态)。

## 组合状态判定规则

| 问题 | 规则 |
| --- | --- |
| 衣柜能删它吗? | owner + 该纹理存在 `wardrobe_items` 行 |
| unreferenced 清理会删行吗? | 仅当纹理**没有**衣柜条目 且 profile 绑定为零 |
| 存储对象能删吗? | 仅当 `count_by_storage_key(storage_key) == 0`(同内容的公开库副本会让对象继续存活) |
| 删除需要缓存失效吗? | 总是——走删除网关(`services::texture::deletion`),它会清 blob 反查与字节 LRU |

## 与删除和缓存的关系

每条移除路由(profile 解绑、衣柜删除、公开库管理删除、unreferenced 清理、管理端 hash 清理)都汇入 `services::texture::deletion`,它负责存储清理(按 storage-key 引用计数)与缓存失效(blob 反查 + 字节 LRU)。删除网关同时移除显式行(衣柜条目、库条目),使 `texture_id` 上的 restrictive FK 不会导致资产行删除失败。moderation 拒绝**不是**删除路由:它只把库条目状态改为 `Rejected`,资产不动。preview 端点仅在 hash 不再解析到任何纹理行**且**不匹配内置默认皮肤时返回 404——同 hash 的其它行(公开库副本)会让预览继续存活,默认皮肤回退同样如此。完整失效清单见 [caching.md](caching.md)。

## 为什么用行而不是列

旧模型在资产行上携带 `is_wardrobe_item`(一个没有置 false 路径的布尔)与五列 `library_*`,使「这件材质是什么」成为多个旗标的组合。行让成员关系与审核历史成为一等数据:唯一性由数据库约束保证、审核历史在管理员下架或举报处置后保留(`Withdrawn` 条目保留;用户撤回则整行删除)、未来衣柜功能(排序/分组/分享)是 `wardrobe_items` 上的新列——而不是新的旗标组合。
