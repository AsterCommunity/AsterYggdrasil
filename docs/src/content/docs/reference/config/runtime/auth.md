---
title: "认证与会话"
description: "运行时配置的 auth 组与 auth_captcha_* 键：注册、激活、token 有效期、passkey、邮箱名单和图形验证码。"
---

这组键全部有默认值，开箱即用。想收紧注册，只动 `auth_allow_user_registration` 和 `auth_register_activation_enabled` 两个键就够了；图形验证码默认只在总开关打开后生效，而总开关默认是关的。

## 公共认证与会话（auth 组）

| 键 | 默认值 | 作用 |
| --- | --- | --- |
| `auth_access_token_ttl_secs` | `900` | 站点 access token 有效期（秒）；改动作用于之后签发的 token |
| `auth_refresh_token_ttl_secs` | `604800`（7 天） | 站点 refresh token 有效期（秒） |
| `auth_allow_user_registration` | `true` | 初始 setup 之后是否开放自助注册 |
| `auth_register_activation_enabled` | `false` | 新注册用户须先邮件激活才能登录（需要已配置邮件） |
| `auth_register_activation_ttl_secs` | `86400`（1 天） | 注册等待激活的时长（600–2592000 秒） |
| `auth_user_invitation_ttl_secs` | `604800` | 用户邀请 token 有效期（秒） |
| `auth_contact_change_ttl_secs` | `86400` | 邮箱变更确认 token 有效期（秒） |
| `auth_password_reset_ttl_secs` | `3600` | 密码重置 token 有效期（秒） |
| `auth_contact_verification_resend_cooldown_secs` | `60` | 联系方式验证邮件重发最小间隔（秒） |
| `auth_password_reset_request_cooldown_secs` | `60` | 密码重置请求最小间隔（秒） |
| `auth_email_code_login_enabled` | `false` | 启用邮箱验证码登录（需要已配置邮件） |
| `auth_passkey_login_enabled` | `true` | 启用 passkey（WebAuthn）登录 |
| `auth_external_first_password_required` | `true` | 外部登录 provider 创建的账号在首次登录时必须设置本地密码 |
| `auth_email_code_login_allow_totp_fallback` | `false` | TOTP 挑战时允许邮箱验证码回退 |
| `auth_email_code_login_ttl_secs` | `600` | 登录邮箱验证码有效期（秒） |
| `auth_email_code_login_resend_cooldown_secs` | `60` | 登录验证码重发最小间隔（秒） |
| `auth_local_email_allowlist` | 空 | 允许注册/登录本地账号的邮箱与精确 ASCII 域名列表；空 = 不限制 |
| `auth_local_email_blocklist` | 空 | 封禁的邮箱与精确 ASCII 域名列表；blocklist 优先于 allowlist |

## 图形验证码（auth_captcha_* 键）

```text
auth_captcha_enabled
auth_captcha_login_required
auth_captcha_register_required
auth_captcha_invitation_accept_required
auth_captcha_register_activation_resend_required
auth_captcha_preset
auth_captcha_ttl_secs
auth_captcha_length
auth_captcha_max_attempts
```

| 键 | 默认值 | 作用 |
| --- | --- | --- |
| `auth_captcha_enabled` | `false` | 验证码总开关 |
| `auth_captcha_login_required` | `true` | 本地密码登录要求验证码 |
| `auth_captcha_register_required` | `true` | 自助注册要求验证码 |
| `auth_captcha_invitation_accept_required` | `true` | 接受邀请创建账号要求验证码 |
| `auth_captcha_register_activation_resend_required` | `true` | 重发注册激活邮件要求验证码 |
| `auth_captcha_preset` | `balanced` | 渲染强度：`readable` / `balanced` / `hardened` |
| `auth_captcha_ttl_secs` | `120` | 验证码挑战有效期（1–3600 秒） |
| `auth_captcha_length` | `5` | 验证码字符数（4–8） |
| `auth_captcha_max_attempts` | `3` | 每个挑战允许的作答次数（1–10） |

启用后，各流程要求验证码的前提都是总开关打开。验证码挑战由服务端生成，前端通过公开 captcha policy 判断当前流程是否需要显示验证码。管理端可以通过 config action 预览当前验证码渲染效果：

```text
POST /api/v1/admin/config/auth_captcha/action
```
