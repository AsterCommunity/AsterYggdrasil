---
title: "邮件"
description: "运行时配置的 mail 组：SMTP 设置、已配置判定和十类邮件模板。"
---

不打算发邮件，这页只需要知道一件事：注册激活和邮箱验证码登录依赖邮件，没配好之前管理端会拒绝开启这两个开关。要发邮件，先配 `mail_smtp_host` 和 `mail_from_address` 两个键，配齐才算已配置。

## SMTP 设置

| 键 | 默认值 | 作用 |
| --- | --- | --- |
| `mail_smtp_host` | 空 | SMTP 服务器主机名 |
| `mail_smtp_port` | `587` | SMTP 端口 |
| `mail_smtp_username` | 空 | SMTP 认证用户名 |
| `mail_smtp_password` | 空（密封存储，只写） | SMTP 认证密码，用 `secrets.master_key` 加密存储 |
| `mail_from_address` | 空 | 发件地址 |
| `mail_from_name` | `AsterYggdrasil` | 发件显示名 |
| `mail_security` | `true` | 是否加密传输：465 端口使用隐式 TLS，其他端口启用时用 STARTTLS |

`mail_smtp_host` 与 `mail_from_address` 都配置后才视为已配置邮件发送（公开配置里的 `mail_configured` 标志；`mail_links_available` 还需要 `public_site_url`）；未配置时，外部登录提供方的「通过邮件确认后创建账号」按「首次登录时创建账号」生效，需要邮件确认地址的登录以 `mail.not_configured` 失败。注册激活和邮箱验证码登录也依赖邮件：没配好之前管理端会拒绝开启这两个开关（见[认证与会话](/reference/config/runtime/auth/)）。

## 邮件模板

十类邮件（注册激活、邮箱变更确认/通知、密码重置/通知、外部认证邮箱验证、登录邮箱验证码、用户邀请、地址占用通知、登录方式新增通知）各有一对 `mail_template_<code>_subject` / `mail_template_<code>_html` 键，默认值是随二进制打包的模板。管理后台的邮件页可以编辑模板并发送测试邮件。
