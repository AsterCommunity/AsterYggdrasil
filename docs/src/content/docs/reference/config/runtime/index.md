---
title: "运行时配置总览"
description: "运行时配置（system_config）按组管理，通过 Admin Config API 修改，保存即生效。本页是各组字段页的索引。"
---

运行时配置存放在 `system_config` 表，是服务启动后通过管理端调整的全站规则，保存即生效（热更），不需要重启。也就是说，这一分区里的所有键你都可以在服务跑着的时候改，不用安排停机。

## 修改入口

通过 Admin Config API 修改：

```text
GET    /api/v1/admin/config
GET    /api/v1/admin/config/schema
PUT    /api/v1/admin/config/{key}
DELETE /api/v1/admin/config/{key}
POST   /api/v1/admin/config/yggdrasil/action
```

配置写入会经过类型化 normalizer/validator。不要绕过服务层直接写 `system_config`。

多实例部署时，保存后的配置变更会通过 `[config_sync]` 的 reload hint 通知其他实例（见[部署形态与配置同步](/reference/config/deployment/)）。

## 组索引

| 组 | 页面 | 管什么 |
| --- | --- | --- |
| site、branding、cors | [站点与跨域](/reference/config/runtime/site/) | 公开地址、站点标题品牌、Gravatar、运行时 CORS |
| yggdrasil | [Yggdrasil 协议](/reference/config/runtime/yggdrasil/) | 协议策略、上传开关、token 策略、公开 URL、skinDomains、签名密钥 |
| auth、auth_captcha_* | [认证与会话](/reference/config/runtime/auth/) | 注册、激活、token 有效期、验证码、passkey、邮箱名单 |
| audit | [审计](/reference/config/runtime/audit/) | 审计开关、保留期、记录动作白名单 |
| mail | [邮件](/reference/config/runtime/mail/) | SMTP、发件人、邮件模板 |
| texture_library、texture_preview | [材质库与预览](/reference/config/runtime/texture-library/) | 公共材质库开关与审核、预览渲染参数 |
| operations | [后台任务与维护](/reference/config/runtime/operations/) | outbox 与任务派发、并发与保留、维护间隔 |

和静态配置的分工：服务启动前就必须知道的走静态 `config.toml`（见[配置参考](/reference/config/)）；运行中调整的规则走本分区。
