---
title: "认证密钥与主密钥"
description: "[auth] 的 JWT 密钥与密码哈希并发；[secrets] 的主密钥；以及敏感配置的密封存储规则。"
---

两个密钥都由首次启动自动生成并写回 `config.toml`，大多数部署不需要动这一节。唯一必须记住的规则：共用同一个数据库的所有实例，必须用同一套密钥值。

## [auth]

```toml
[auth]
password_hash_max_concurrency = 2
```

| 选项 | 默认值 | 作用 |
| --- | --- | --- |
| `jwt_secret` | 首次启动自动生成（32 字节十六进制）并写回 `config.toml` | 签发与校验 JWT 的 HMAC 密钥。同一数据库的所有实例必须使用同一个值；轮换它会使所有已发出的 token 失效 |
| `password_hash_max_concurrency` | `2` | 每个进程同时执行的 Argon2 哈希/验证任务数上限 |

`password_hash_max_concurrency` 的每个任务约占用 64 MiB 工作内存，默认峰值约 128 MiB；小内存实例可以设为 `1`。设为 `0` 在读取配置时即被拒绝。提高前请结合实例内存和登录并发评估；该值修改后需要重启。

## [secrets]

```toml
[secrets]
master_key = "…64 hex characters…"
```

`master_key` 用来加密存放在数据库里的密钥（SMTP 密码、Yggdrasil 签名密钥、外部登录提供方的 client secret），详见下文[主密钥](#主密钥)。

## 主密钥

`[secrets] master_key` 用来加密存放在数据库里的密钥：SMTP 密码、Yggdrasil 签名密钥和外部登录提供方的 client secret。首次启动时生成并写入 `config.toml`。

- 使用同一数据库的所有实例必须使用同一把密钥，请和备份一起保存。丢失后这些密钥随之失效：需在管理面板重新填写 SMTP 密码和 client secret，并轮换签名密钥。主密钥打不开已存的密钥时会拒绝启动，并指出 `secrets.master_key`。
- 长度 32 到 1024 个可打印 ASCII 字符，首尾不能有空白，至少 8 个不同字符；弱密钥或格式错误会拒绝启动，并指出 `secrets.master_key`。
- `database-migrate` 需要同一把密钥（`--master-key` 或 `ASTER_CLI_MASTER_KEY`），目标库上的服务也必须使用它。

## 敏感配置

`mail_smtp_password` 和 `yggdrasil_signature_private_key` 加密存储（sealed 配置）：

- 管理 API 从不返回它们的值，只报告是否已设置（`sealed`：`set` / `not_set`）。
- SMTP 密码只能写入：输入新值即替换，"清除"即删除。
- 签名密钥不允许前端直接改。
- 不应出现在普通 API 响应、audit details 或错误信息中。
- 需要变更时只能走 rotate action。

`yggdrasil_signature_public_key` 是 metadata 发布的公钥，启动和轮换 action 会让它始终与私钥匹配。签名密钥的轮换流程见[Yggdrasil 协议配置](/reference/config/runtime/yggdrasil/#签名密钥)。
