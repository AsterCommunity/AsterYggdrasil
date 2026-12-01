# 缓存与失效

进程内缓存服务于热点读。本页是变更路径清单:新增或修改写路径时,逐项核对下表的失效机制,避免陈旧条目存活超过其描述的资源。

## 缓存清单

| 缓存 | 键 | TTL | 失效机制 |
| --- | --- | --- | --- |
| 材质字节 LRU(`cache::bytes`) | 材质 SHA-256 | 1h,64 MiB 预算 | `invalidate_texture_hash_caches`(删除/解绑/unreferenced 清理)。进程内缓存,只在 blob 反查解析出该 hash 之后才读取;由于反查回填会复查数据库(见下一行),其他节点只会在「与删除竞争的回填仍在进行」这段时间内返回已删除材质的字节,不会持续整个反查 TTL |
| 材质预览 LRU(`preview::cache`) | storage key(hash + 渲染指纹) | 1h,64 MiB 预算 | 无需失效:身份解析先于缓存查询,仅当 hash 解析不到任何材质记录**且**不匹配内置默认皮肤时,预览才 404 |
| blob 反查(`state.cache()`) | `minecraft-texture:blob:{hash}` | 600s | `invalidate_texture_hash_caches`。回填写入后会再读一次数据库,行已删除或代次变化时撤掉自己写入的条目,因此不会比并发删除的失效活得更久;读取对象返回不存在时,也会清掉条目并重新解析一次 hash |
| profile properties(textures property) | `yggdrasil:profile-properties:{profile_id}` + `profile.updated_at` 版本戳 | 300s | `invalidate_profile_properties_cache` **加** `touch_by_id` 版本戳(双保险) |
| profile 名字摘要 | `yggdrasil:profile-name-summary:{name}` | 300s | 改名同清旧名与新名;删除档案时清除其名字 |
| Yggdrasil token | `yggdrasil:token:{access_token_hash}` | 60s | 轮换、注销、改名、管理员删用户 |
| session 转发服务器 | `yggdrasil:session-forward:enabled:v1`(固定键) | 60s | 管理端配置变更时调用 `session_flow::invalidate_session_forward_server_cache` |
| join session | `yggdrasil:join:{...}` | 30s | 短 TTL 自过期 |
| 验证码挑战 | `auth:captcha:{id}` | 策略 TTL | 自过期 |

头像不做服务端缓存:URL 内嵌头像版本号,更新时递增(URL cache busting)。

## 变更路径清单

- **删除材质行** —— 删除必须走 `services::texture::asset::deletion`。CI 护栏 `Guard texture deletion gateway` 是尽力防线:按裸函数名匹配(覆盖分组导入——模块路径不可见的形态),同时拦截对资产实体的 SeaORM 直接删除和原生 `DELETE FROM minecraft_textures` SQL;仅 `deletion.rs` 与 repo 模块本身允许出现这些写法(另有一个复现「删除进行到一半」的 lifecycle 测试 fixture);带别名的导入可绕过单行 grep,代码评审是最后防线;repo 层的 `minecraft_texture_repo::delete_*` 函数为 `pub(crate)` 以缩小暴露面。网关把 hash 与 profile 失效登记到 `CommitEffects`,在提交后执行,提交结果未知时同样执行。
- **修改 profile 材质绑定**(装备/解绑/重绑/上传到角色)—— 调用 `invalidate_profile_texture_caches`;它清 properties 缓存并 touch `profile.updated_at`,使版本戳键变化。
- **改名 profile** —— 把**旧名与新名**的名字摘要登记为提交副作用。
- **任何带缓存副作用的写入** —— 在 Forge 的 `aster_forge_db::transaction::with_effects` 中登记到 `CommitEffects`,而不是在 `?` 之后再失效:结果未知的提交错误不能跳过它们。
- **轮换或撤销 Yggdrasil token** —— 按 access-token 哈希调用对应的 `invalidate_token*` 变体。
- **修改 session 转发服务器配置** —— 调用 `session_flow::invalidate_session_forward_server_cache`(缓存使用固定键,失效为无条件执行)。
- **公开库发布/下架** —— 今日无需缓存操作:公开库列表经 DB 游标分页直读。

## 结构化模式

- **失效 + 版本戳**(profile properties):显式失效调用之外,touch `profile.updated_at` 使缓存键版本变化——即使漏调显式失效也有兜底。
- **版本化 URL**(头像):URL 内嵌版本,更新自然 miss 旧条目。
- **内容寻址 LRU**(材质字节):行存在期间条目不可变,只有**资源消失**(删除)时才需要失效——保持这些路径经过删除网关。
