# 材质生命周期状态机

`minecraft_texture` 行的生命周期由**三个字段的组合**表达——`is_wardrobe_item`、`library_status`、以及 `minecraft_profile_texture` 绑定是否存在——而不是单一状态列。本页权威描述每次转移如何影响字段、哪些守卫读取它们、以及删除/清理规则。

新增转移时,必须在同一次变更中更新本页。

## 字段

| 字段 | 含义 | 写入者 |
| --- | --- | --- |
| `is_wardrobe_item: bool` | 资产在拥有者的衣柜里(可浏览、可再装备、豁免 unreferenced 清理) | 上传输入、`mark_as_wardrobe_item`(衣柜注册转化)、`create_wardrobe_copy`(公开库复制) |
| `library_status: Private → PendingReview → Published / Rejected`(下架/举报处置回到 `Private`) | 公开材质库的审核状态 | 公开库提交/审批/拒绝/下架与管理端举报处置 |
| profile 绑定(`minecraft_profile_texture` 行) | 哪个角色穿哪个槽位 | 装备/解绑/删除流程 |

## `is_wardrobe_item` 规则

- **进入路径**:上传时由拥有者选择置 true;衣柜注册转化时由 `mark_as_wardrobe_item` 置 true(该扫描把「绑定在 profile 上但不属于衣柜」的纹理转化进衣柜);公开库复制入库时置 true。
- **没有任何置 false 的路径。**离开衣柜的唯一方式是删除资产本身。
- 它是**权限与清理守卫**,不是装饰:
  - 衣柜操作(浏览/删除)要求 owner 且 `is_wardrobe_item = true`。
  - `cleanup_texture_asset_if_unreferenced` 跳过衣柜条目——收藏资产不会被 unreferenced 清理回收,只能通过显式衣柜删除移除。

## `library_status` 状态转移

```
Private ──提交(visibility=public)──▶ PendingReview ──审批──▶ Published
   ▲                                      │                       │
   │                                      └─拒绝──▶ Rejected      └─下架 /
   └──────────── 举报处置 ◀──────────────────────────────────────  举报处置 ──▶ Private
   ▲
   └── Rejected 可重新提交(提交要求状态 ≠ PendingReview)
```

- 提交要求 `visibility = public`;runtime 配置关闭审核时,提交直接落在 `Published`。
- 审批/拒绝/下架记录 `library_reviewed_at`、`library_reviewer_user_id` 与可选审核备注。
- 举报处置将 published 纹理回退到 `Private`。

## 组合状态判定规则

| 问题 | 规则 |
| --- | --- |
| 衣柜能删它吗? | owner + `is_wardrobe_item` |
| unreferenced 清理会删行吗? | 仅当非衣柜条目 且 profile 绑定为零 |
| 存储对象能删吗? | 仅当 `count_by_storage_key(storage_key) == 0`(同内容的公开库副本会让对象继续存活) |
| 删除需要缓存失效吗? | 总是——走删除网关(`services::texture::deletion`),它会清 blob 反查与字节 LRU |

## 与删除和缓存的关系

每条移除路由(profile 解绑、衣柜删除、公开库管理删除、审核拒绝、unreferenced 清理、管理端 hash 清理)都汇入 `services::texture::deletion`,它负责存储清理(按 storage-key 引用计数)与缓存失效(blob 反查 + 字节 LRU)。preview 端点天然安全:其 DB 侧身份解析先于预览 LRU 查询,已删材质无论缓存如何都 404。完整失效清单见 [caching.md](caching.md)。

## 显式状态机(未来)

布尔字段在当前规模下足够。若衣柜增长排序、分组或分享功能,将 `is_wardrobe_item` 提升为显式生命周期 enum 或独立收藏表——该变更需要 migration、状态转移测试,并把清理/守卫逻辑改指新列(由生命周期 issue 跟踪;在此之前不要引入临时布尔字段)。
