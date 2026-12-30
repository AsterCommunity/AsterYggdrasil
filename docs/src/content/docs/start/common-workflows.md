---
title: "常用流程"
description: "AsterYggdrasil 常用流程速查：按使用顺序组织首次部署、第一个管理员、角色与皮肤、启动器接入、公共材质库、外部登录、升级和日常巡检的权威页入口。"
---

:::tip[这一页怎么用]
按实际场景翻到对应一行，看摘要，然后跳到权威页照着做。这一页不复制步骤——步骤只在权威页维护一份。
:::

## 部署与上线

| 场景 | 一句话 | 权威页 |
| --- | --- | --- |
| 首次部署上线 | 本机跑通后按规模选形态：一台服务器用 Docker，长期 Linux 主机用 systemd，不想管服务器走 Railway 模板 | [部署方式选择](/start/choose-deployment/) / [Docker 部署](/deploy/docker/) / [单实例 systemd](/deploy/systemd/) |
| 创建第一个管理员 | 第一次打开 `/app` 直接进初始化页，第一个账号自动成为管理员 | [首次启动与第一个管理员](/start/first-admin/) |
| 部署完第一次验收 | 探针、metadata、ALI 响应头、真实启动器登录，按清单过一遍 | [首次启动检查](/ops/first-check/) |
| 正式上线前最后一轮 | 公开 URL、反向代理、密钥、邮件、备份逐项确认 | [生产上线检查](/ops/launch-checklist/) |

## 玩家与内容运营

| 场景 | 一句话 | 权威页 |
| --- | --- | --- |
| 建角色、传皮肤 | 玩家在账号中心创建 profile，衣柜上传并绑定；改名保留 UUID，改名和删除的边界在玩家身份页 | [玩家身份](/players/profiles/) / [材质与衣柜](/players/textures/) |
| 接入启动器进服 | 启动器填站点根地址（自动发现）或 `/api/yggdrasil`，再进一次测试服验证 | [启动器填写](/integration/launcher-setup/) |
| 给玩家开公共材质库 | 打开材质库开关、决定是否要求审核，举报和标签在后台处理 | [公共材质库管理](/admin/texture-library/) / [材质库与预览](/reference/config/runtime/texture-library/) |
| 配置外部登录 | 接入 OIDC / OAuth2 / GitHub / Google / Microsoft / QQ 提供方，并登记回调 URL | [外部登录提供方](/admin/external-auth/) |

## 版本与巡检

| 场景 | 一句话 | 权威页 |
| --- | --- | --- |
| 升级版本 | 备份三件套 → 换镜像或二进制 → 升级后验证；从 beta.2 及更早升级先读完整迁移清单 | [升级与版本迁移](/ops/upgrade/) |
| 日常巡检 | 上线检查表定期复跑，管理员日常检查与审计任务观察点定期确认 | [生产上线检查](/ops/launch-checklist/) / [审计与后台任务](/admin/audit-tasks/) |
| 出问题了 | 服务侧按症状定位；启动器、进服、皮肤问题在接入分区 | [故障排查](/ops/troubleshooting/) / [接入故障排查](/integration/troubleshooting/) |
