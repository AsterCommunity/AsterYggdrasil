# 缓存与失效

进程内缓存服务于热点读。本页是变更路径清单:新增或修改写路径时,逐项核对下表的失效机制,避免陈旧条目存活超过其描述的资源。

## 缓存清单

| 缓存 | 键 | TTL | 失效机制 |
| --- | --- | --- | --- |
| 材质字节 LRU(`cache::bytes`) | 材质 SHA-256 | 1h,64 MiB 预算 | `invalidate_texture_hash_caches`(删除/解绑/unreferenced 清理)。进程内缓存,只在 blob 反查解析出该 hash 之后才读取;由于每次反查命中都会回 DB 自校验(见下一行),在删除提交之后才开始反查的请求,在任何节点上都不会返回已删除材质的字节 |
| 材质预览 LRU(`preview::cache`) | storage key(hash + 渲染指纹) | 1h,64 MiB 预算 | 无需失效:身份解析先于缓存查询,仅当 hash 解析不到任何材质记录**且**不匹配内置默认皮肤时,预览才 404 |
| blob 反查(`state.cache()`) | `minecraft-texture:blob:{hash}` | 600s | `invalidate_texture_hash_caches`,外加**命中自校验**:命中后用一条走索引的查询确认该 hash 仍解析到缓存中的 storage key;不一致时删除条目并从数据库重新回填。失效丢失或与写入竞争最多多一次读;删除提交之后才开始的反查不会返回错值(提交前已完成校验的在途请求可能以它看到的 key 结束);读取对象返回不存在时,也会清掉条目并重新解析一次 hash |
| profile properties(textures property) | Forge 组缓存:组 `com.astercosm.yggdrasil.profile-properties`、子键 profile_id;叶键含 `profile.updated_at` 版本戳、签名选择与策略指纹（包含全局上传开关） | 300s | `invalidate_profile_properties`(整组失效)**加** `touch_by_id` 版本戳(双保险) |
| profile 名字摘要 | `yggdrasil:profile-name-summary:{name_key}`（`FoldedName` 生成的 32 位十六进制键） | 300s | 改名时清除新旧名称，删除档案时清除当前名称 |
| session 转发服务器 | `yggdrasil:session-forward:enabled:v1`(固定键) | 60s | 管理端配置变更时调用 `session_flow::invalidate_session_forward_server_cache`(内部清 `cache::invalidate_session_forward_servers`) |
| join session | `yggdrasil:join:{server_id}` | 30s | 短 TTL 自过期;记录携带 launcher 会话 sid,`hasJoined` 回查会话仍存活 |
| 验证码挑战 | `auth:captcha:{id}` | 策略 TTL | 自过期;错误次数预算走 GCRA 桶(`com.astercosm.yggdrasil.captcha-attempts`)原子扣减 |

头像不做服务端缓存:URL 内嵌头像版本号,更新时递增(URL cache busting)。Yggdrasil access token 本身没有进程缓存:它是 Forge 账号内核的 bearer 会话凭据,`token.live` 每次走存储验证。

## 变更路径清单

- **删除材质行** —— 删除必须走 `services::texture::asset::deletion`。CI 护栏 `Guard texture deletion gateway` 是尽力防线:按裸函数名匹配(覆盖分组导入——模块路径不可见的形态),同时拦截对资产实体的 SeaORM 直接删除和原生 `DELETE FROM minecraft_textures` SQL;仅 `deletion.rs` 与 repo 模块本身允许出现这些写法(另有一个复现「删除进行到一半」的 lifecycle 测试 fixture);带别名的导入可绕过单行 grep,代码评审是最后防线;repo 层的 `minecraft_texture_repo::delete_*` 函数为 `pub(crate)` 以缩小暴露面。网关把 hash 与 profile 失效登记到 `CommitEffects`,在提交后执行,提交结果未知时同样执行。
- **修改 profile 材质绑定**(装备/解绑/重绑/上传到角色)—— 调用 `invalidate_profile_texture_caches`;它清 properties 缓存并 touch `profile.updated_at`,使版本戳键变化。
- **改名 profile** —— 把**旧名与新名**的名字摘要登记为提交副作用。
- **任何带缓存副作用的写入** —— 在 Forge 的 `aster_forge_db::transaction::with_effects` 中登记到 `CommitEffects`,而不是在 `?` 之后再失效:结果未知的提交错误不能跳过它们。
- **修改 session 转发服务器配置** —— 调用 `session_flow::invalidate_session_forward_server_cache`(缓存使用固定键,失效为无条件执行)。
- **公开库发布/下架** —— 今日无需缓存操作:公开库列表经 DB 游标分页直读。

## 结构化模式

- **失效 + 版本戳**(profile properties):显式失效调用之外,touch `profile.updated_at` 使缓存键版本变化——即使漏调显式失效也有兜底。
- **版本化 URL**(头像):URL 内嵌版本,更新自然 miss 旧条目。
- **自校验提示**(blob 反查,对齐 AsterDrive 的 share token 缓存):缓存是提示,数据库是真相。命中后回查对应行,显式失效只影响命中率,对提交之后才开始的反查不影响正确性——共享 Redis 的其他节点同样成立。
- **内容寻址 LRU**(材质字节):行存在期间条目不可变,只有**资源消失**(删除)时才需要失效——保持这些路径经过删除网关。

## 集中失效(决策)

写路径把缓存副作用登记到 `CommitEffects`(`services/commit_effects.rs`);`TransactionEffects::finish` 是把副作用映射到缓存键的唯一位置,提交确认或结果未知时都会执行。AsterDrive 的 `StorageChangeEvent` 事件总线(本地 broadcast + Redis 传输 + `invalidate_storage_change_caches`)**不采纳**(#89):

- 失效拓扑已集中在 `CommitEffects`,并绑定事务结果,而不是 fire-and-forget;
- 被失效的条目都在共享缓存后端,一次删除即全集群生效;进程内的两个材质缓存都按不可变内容寻址:字节 LRU 只在自校验反查之后读取,预览 LRU 的键是 hash 加渲染指纹且身份解析先于缓存查询,正确性都不依赖跨实例广播;
- 没有实时订阅方(无 SSE/WebSocket 客户端),`SyncRequired` 一类事件没有消费者。

出现「进程内且可变」的缓存,或客户端开始订阅变更流时再重新评估。
