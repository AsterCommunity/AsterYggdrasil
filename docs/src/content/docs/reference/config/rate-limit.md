---
title: "访问限流"
description: "[rate_limit] 的四个 tier（auth、yggdrasil_auth、public、api）与 Redis 驱逐策略。"
---

限流默认开启，四个 tier 都有默认值，大多数部署不用动这一节。唯一值得看一眼的是 `redis_eviction`：切到 Redis 后端后，它默认要求 Redis 不驱逐限流桶。

## [rate_limit]

```toml
[rate_limit]
enabled = true

[rate_limit.auth]
seconds_per_request = 2
burst_size = 5
```

| 选项 | 默认值 | 作用 |
| --- | --- | --- |
| `enabled` | `true` | 限流总开关，默认开启以保护认证端点 |
| `redis_eviction` | `"require_no_eviction"` | Redis 可能驱逐 key 时的策略，见下 |
| `[rate_limit.auth]` | 2 秒/请求，burst 5 | 站点凭据与认证流程端点（登录、注册、密码/邮箱流程、passkey 登录、外部认证流程），按客户端 IP；同时也是每个用户名的尝试桶——站点与启动器的每次密码尝试都从它扣 |
| `[rate_limit.yggdrasil_auth]` | 1 秒/请求，burst 20 | 启动器的密码端点（Yggdrasil `authenticate` 和 `signout`），按客户端 IP。比 `auth` 宽松：同一地址后的玩家会在启动器里一起加账号。Yggdrasil `refresh`/`validate`/`invalidate` 豁免 |
| `[rate_limit.public]` | 1 秒/请求，burst 30 | 匿名公开读取：材质库浏览、前端 bootstrap 配置、session check、验证码与外部认证 provider 发现。启动器与游戏服协议流量、材质预览豁免 |
| `[rate_limit.api]` | 1 秒/请求，burst 120 | 已登录站点 API（账号、档案、衣柜、档案与会话管理）与管理 API；Yggdrasil 材质上传/删除 API 单独一桶 |

每个 tier 只写一个字段时，另一个字段取该 tier 自己的默认值（例如 `[rate_limit.auth]` 只写 `seconds_per_request = 1` 时 burst 仍是 5）。阈值语义是 GCRA：桶满前允许 `burst_size` 个请求，之后每 `seconds_per_request` 秒放行一个。`seconds_per_request` 与 `burst_size` 都必须为正。

`redis_eviction` 控制共享限流器对 Redis 驱逐策略的要求：

- `require_no_eviction`（默认）：启动时检查 Redis 的 `maxmemory`/`maxmemory-policy`，发现可能驱逐限流桶（或读不到字段）就拒绝启动。
- `accept_eviction_risk`：无论驱逐设置如何都启动；Redis 在内存压力下可能丢桶，被驱逐的桶最多额外放行 `burst_size` 个请求，启动时记录一条警告。

缓存是 memory 后端时此项不生效（每实例独立计数）。
