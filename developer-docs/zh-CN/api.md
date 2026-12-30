# 管理 API 速查

这份速查把站点与管理的 `/api/v1` 端点按域整理成表，给需要脚本化或集成管理 API 的运维和集成者；日常管理在[管理后台](https://yggdrasil.docs.astercosm.com/admin/)完成，各场景页讲的是界面操作。Yggdrasil/authlib-injector 协议端点不在这里，见 [Yggdrasil API 实现说明](./yggdrasil-api.md)。

`/api/v1` 端点使用统一响应 envelope（`{ "code": "success", "msg": "", "data": {} }`），失败返回稳定错误码。管理端点需要 admin 角色，或带有对应 scope 的 operator 角色；运行时配置和外部登录只有 admin 能管理。

## 账号与认证

| 方法 | 路径 | 用途 |
| --- | --- | --- |
| `POST` | `/api/v1/auth/setup` | 创建第一个管理员账号（仅站点初始化时可用） |

## 用户管理

| 方法 | 路径 | 用途 |
| --- | --- | --- |
| `GET` | `/api/v1/admin/users` | 用户列表（搜索、筛选） |
| `GET` | `/api/v1/admin/users/{id}` | 用户详情 |
| `PATCH` | `/api/v1/admin/users/{id}` | 更新用户的角色、状态和 operator scopes |
| `POST` | `/api/v1/admin/users/{id}/sessions/revoke` | 吊销该用户的全部会话 |

## Minecraft 档案

| 方法 | 路径 | 用途 |
| --- | --- | --- |
| `GET` | `/api/v1/admin/minecraft-profiles` | 全站档案列表（按 name、uuid、user 等条件筛选） |
| `GET` | `/api/v1/admin/minecraft-profiles/{uuid}` | 档案详情 |
| `PUT` | `/api/v1/admin/minecraft-profiles/{uuid}/name` | 管理员受控改名档案 |
| `DELETE` | `/api/v1/admin/minecraft-profiles/{uuid}` | 管理员删除档案 |
| `GET` | `/api/v1/admin/users/{user_id}/minecraft-profiles` | 查某用户名下的档案 |
| `GET` | `/api/v1/me/minecraft-profiles` | 当前用户的档案列表 |
| `POST` | `/api/v1/me/minecraft-profiles` | 创建档案 |
| `PUT` | `/api/v1/me/minecraft-profiles/{uuid}/name` | 受控改名自己的档案 |
| `GET` | `/api/v1/me/minecraft-profiles/{uuid}/textures` | 查档案绑定的材质 |
| `DELETE` | `/api/v1/me/minecraft-profiles/{uuid}` | 删除自己的档案 |

## 材质与衣柜

| 方法 | 路径 | 用途 |
| --- | --- | --- |
| `GET` | `/api/v1/me/wardrobe/textures` | 当前用户的衣柜列表 |
| `POST` | `/api/v1/me/wardrobe/textures/{skin\|cape}` | 上传 skin/cape 到衣柜 |
| `DELETE` | `/api/v1/me/wardrobe/textures/{texture_id}` | 删除衣柜材质 |
| `PUT` | `/api/v1/me/minecraft-profiles/{uuid}/textures/{skin\|cape}` | 把材质绑定到档案的 skin/cape 槽位 |
| `DELETE` | `/api/v1/me/minecraft-profiles/{uuid}/textures/{skin\|cape}` | 删除档案的 skin/cape 绑定 |
| `GET` | `/api/v1/admin/minecraft-profiles/{uuid}/textures` | 查看档案绑定的材质 |
| `DELETE` | `/api/v1/admin/minecraft-profiles/{uuid}/textures/{skin\|cape}` | 管理端删除档案的 skin/cape 绑定 |
| `DELETE` | `/api/v1/admin/minecraft-textures/{hash}` | 按 hash 删除材质引用（走服务层引用计数） |

## 公共材质库

| 方法 | 路径 | 用途 |
| --- | --- | --- |
| `GET` | `/api/v1/pub/texture-library/tags` | 公开标签列表 |
| `GET` | `/api/v1/pub/texture-library/textures` | 已发布材质列表 |
| `GET` | `/api/v1/pub/texture-library/textures/{texture_id}` | 单个已发布材质 |
| `POST` | `/api/v1/me/wardrobe/textures/{texture_id}/library-submission` | 把衣柜材质提交到公共库审核 |
| `DELETE` | `/api/v1/me/wardrobe/textures/{texture_id}/library-submission` | 撤回待审核的提交 |
| `POST` | `/api/v1/me/wardrobe/textures/{texture_id}/copy` | 复制公共材质到自己的衣柜 |
| `POST` | `/api/v1/me/texture-reports` | 举报已发布材质 |
| `GET` | `/api/v1/admin/texture-library/textures` | 管理端材质列表（按库状态、发布、类型、标签筛选） |
| `GET` | `/api/v1/admin/texture-library/textures/{texture_id}` | 管理端材质详情 |
| `POST` | `/api/v1/admin/texture-library/rounds/{round_id}/approve` | 审核轮次通过 |
| `POST` | `/api/v1/admin/texture-library/rounds/{round_id}/reject` | 审核轮次打回 |
| `POST` | `/api/v1/admin/texture-library/rounds/{round_id}/unpublish` | 下架已发布材质 |
| `GET` | `/api/v1/admin/texture-library/reports` | 举报列表 |
| `GET` | `/api/v1/admin/texture-library/reports/{report_id}` | 举报详情 |
| `POST` | `/api/v1/admin/texture-library/reports/{report_id}/accept` | 举报成立，同时下架对应材质 |
| `POST` | `/api/v1/admin/texture-library/reports/{report_id}/reject` | 驳回举报 |
| `GET` | `/api/v1/admin/texture-library/tags` | 标签列表 |
| `POST` | `/api/v1/admin/texture-library/tags` | 新增标签 |
| `PATCH` | `/api/v1/admin/texture-library/tags/{tag_id}` | 编辑标签（名称、颜色、排序） |
| `DELETE` | `/api/v1/admin/texture-library/tags/{tag_id}` | 删除标签 |

## 能力封禁

| 方法 | 路径 | 用途 |
| --- | --- | --- |
| `GET` | `/api/v1/admin/user-bans` | 封禁列表（可用单个 `scope` 查询包含该 scope 的记录） |
| `GET` | `/api/v1/admin/user-bans/{ban_id}` | 封禁详情 |
| `POST` | `/api/v1/admin/users/{user_id}/bans` | 为用户创建封禁 |
| `PATCH` | `/api/v1/admin/user-bans/{ban_id}` | 更新封禁（scope 列表、原因、时间范围） |
| `POST` | `/api/v1/admin/user-bans/{ban_id}/revoke` | 撤销当前生效的封禁 |
| `GET` | `/api/v1/admin/user-bans/{ban_id}/events` | 封禁回溯（创建、修改、撤销记录） |
| `GET` | `/api/v1/me/bans?effective_only=true` | 用户自查当前生效封禁 |

请求体和查询参数中的 scope 使用完整 capability ID（`com.astercosm.yggdrasil.capability.<area>.<name>`）；scope 语义和扩展规则见[用户能力封禁实现说明](./user-bans.md)。

## 审计

| 方法 | 路径 | 用途 |
| --- | --- | --- |
| `GET` | `/api/v1/admin/audit-logs` | 审计记录查询（筛选、分页） |
| `GET` | `/api/v1/admin/audit-logs/export` | 按与列表相同的过滤条件流式导出 CSV（不分页） |

## 后台任务

| 方法 | 路径 | 用途 |
| --- | --- | --- |
| `GET` | `/api/v1/admin/tasks` | 后台任务列表（按状态筛选） |
| `POST` | `/api/v1/admin/tasks/cleanup` | 清理已结束的历史任务记录 |
| `POST` | `/api/v1/admin/tasks/{id}/retry` | 重试失败任务 |
| `POST` | `/api/v1/admin/tasks/{id}/cancel` | 取消任务 |

## 运行时配置

| 方法 | 路径 | 用途 |
| --- | --- | --- |
| `GET` | `/api/v1/admin/config` | 读取全部运行时配置 |
| `GET` | `/api/v1/admin/config/schema` | 读取配置 schema（键定义、默认值、可见性） |
| `PUT` | `/api/v1/admin/config/{key}` | 写入单个配置键 |
| `DELETE` | `/api/v1/admin/config/{key}` | 删除配置项，恢复默认值 |
| `POST` | `/api/v1/admin/config/{key}/action` | 执行配置 action（如 `rotate_yggdrasil_signature_key`） |

## 外部登录

| 方法 | 路径 | 用途 |
| --- | --- | --- |
| `GET` | `/api/v1/auth/external-auth/callback` | 所有提供方共用的登录回调，需在身份提供方侧登记为重定向 URI |
