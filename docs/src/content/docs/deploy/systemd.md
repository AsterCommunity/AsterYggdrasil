---
title: "单实例 systemd 部署"
description: "AsterYggdrasil 单实例 systemd 部署场景页：运行目录、可执行文件、config.toml、service 文件、首次验收、常用环境变量和 HTTPS 反向代理衔接。"
---

:::tip[适用场景]
云主机、物理机等长期运行的 Linux 服务器，不在宿主机上养一套容器运行时。systemd 只负责拉起进程，HTTPS、域名、启动器发现全部交给前面的反向代理——不要把 `3000` 端口直接对公网开。
:::

:::note[不适用场景]

- 已经有容器环境、想要更快的交付方式 → [Docker 部署](/deploy/docker/)
- 多实例共享状态、高可用 → [多实例与负载均衡](/deploy/multi-instance/)
- 还没在本地跑通账号、profile 和材质 → [快速开始](/start/quick-start/)

:::

## 前置条件

- 一台长期运行的 Linux 主机和 sudo 权限。
- `aster_yggdrasil` 可执行文件：从源码 `cargo build --release` 构建，产物在 `target/release/aster_yggdrasil`。默认构建含运维子命令，feature 门控见[运维 CLI](/ops/cli/#feature-门控)。
- 正式上线时：一个已解析的域名和反向代理（见[反向代理](/deploy/reverse-proxy/)）。

这类部署最重要的是先定好实例目录，再决定配置文件、数据库和对象存储放在哪里。

## 1. 准备运行目录

```bash
sudo useradd -r -s /usr/sbin/nologin asteryggdrasil
sudo mkdir -p /var/lib/asteryggdrasil/data
sudo chown -R asteryggdrasil:asteryggdrasil /var/lib/asteryggdrasil
```

## 2. 放置可执行文件

```bash
sudo install -m 0755 ./aster_yggdrasil /usr/local/bin/aster_yggdrasil
```

## 3. 准备配置文件

从仓库的 `config.example.toml` 出发，把配置放进实例目录：

```bash
sudo cp config.example.toml /var/lib/asteryggdrasil/data/config.toml
sudo chown asteryggdrasil:asteryggdrasil /var/lib/asteryggdrasil/data/config.toml
```

`serve` 在配置文件不存在时也会按默认模板生成一份并写入生成的密钥；建议上线前先放好自己的 `config.toml`，再启动服务。相对路径值（`temp_dir`、`local_root`、SQLite URL）按配置文件所在目录解析，所以 `local_root = "storage"` 会落到 `/var/lib/asteryggdrasil/data/storage`。

长期部署时，数据库、对象存储目录和临时目录都建议落在实例目录内或使用绝对路径，并纳入同一套备份策略——数据库、`config.toml` 和对象存储要作为一组备份，见[备份与恢复](/ops/backup/)。

## 4. 写入 Service 文件

创建 `/etc/systemd/system/asteryggdrasil.service`：

```ini
[Unit]
Description=AsterYggdrasil
After=network.target

[Service]
Type=simple
User=asteryggdrasil
Group=asteryggdrasil
WorkingDirectory=/var/lib/asteryggdrasil
ExecStart=/usr/local/bin/aster_yggdrasil serve all
Restart=on-failure
RestartSec=5
Environment=ASTER__SERVER__HOST=127.0.0.1
Environment=ASTER__DATABASE__URL=sqlite:///var/lib/asteryggdrasil/data/asteryggdrasil.db?mode=rwc
# 优雅关闭两段预算：[worker] 排空默认 20s + 任务收尾默认 5s，TimeoutStopSec 要覆盖两段之和
TimeoutStopSec=45

[Install]
WantedBy=multi-user.target
```

这份 unit 里每个选择的原因：

- `ExecStart … serve all`：单进程同时服务 HTTP 流量并消费后台任务，单实例用默认角色即可；要拆分角色见[API 与 worker 分离](/deploy/roles/)。
- `ASTER__SERVER__HOST=127.0.0.1`：只听本机回环，对外流量走反向代理；`[server]` 的默认值本来就是 `127.0.0.1`，这里写出来是为了把意图放在 unit 里，见[服务器与进程](/reference/config/server/)。
- `TimeoutStopSec=45`：对应 Docker 部署里 `stop_grace_period: 45s` 的同一取值思路，不要比 `[worker]` 两段预算之和（默认 25 秒）更短，否则收尾会被强制切断。
- `ASTER__DATABASE__URL`：SQLite 数据库文件落进实例目录；换 PostgreSQL/MySQL 时改成对应连接串，迁移工具见[运维 CLI](/ops/cli/)。

`Environment=` 行和 `config.toml` 是同一套静态配置的两种写法：`ASTER__<节>__<键>` 覆盖 `config.toml` 里的同名键，适合单点覆盖；成规模配置仍以 `config.toml` 为准。

## 5. 启动服务

```bash
sudo systemctl daemon-reload
sudo systemctl enable --now asteryggdrasil
sudo systemctl status asteryggdrasil
```

首次启动会完成 schema 迁移、生成 `config.toml`（含自动生成的密钥）并确保 Yggdrasil 签名密钥存在。

## 6. 查看日志

```bash
journalctl -u asteryggdrasil -f
```

启动被拒绝的原因（密钥、数据库版本、超范围的已存设置等）会写在这里，按[故障排查](/ops/troubleshooting/)对照。

## 7. 上线验收

- `systemctl status asteryggdrasil` 显示 `active (running)`。
- `curl http://127.0.0.1:3000/health` 返回 200。
- `curl http://127.0.0.1:3000/health/ready` 返回 200。
- `data/config.toml` 出现在预期位置，且 `secrets.master_key` 已生成。
- 用真实启动器登录一次，进一次测试服务器，皮肤能加载。

刚启动完的完整检查项见[首次启动检查](/ops/first-check/)；正式上线前的完整清单见[生产上线检查](/ops/launch-checklist/)。

## 常见环境变量写法

### 把数据库放到其他位置

```ini
Environment=ASTER__DATABASE__URL=postgres://user:password@127.0.0.1:5432/asteryggdrasil
```

### 监听所有网卡

```ini
Environment=ASTER__SERVER__HOST=0.0.0.0
```

只在内网或容器网络里这么写；对公网仍然走反向代理，见下一节。

## HTTPS 与域名

systemd 只负责把服务拉起来。HTTPS 证书、HTTP 到 HTTPS 跳转、启动器自动发现响应头、`trusted_proxies` 和请求体上限都在反向代理一层，见[反向代理](/deploy/reverse-proxy/)。

## 日常维护入口

- 备份：数据库、`config.toml` 和对象存储三件套，见[备份与恢复](/ops/backup/)
- 升级：替换二进制后 `sudo systemctl restart asteryggdrasil`；从 beta.2 及更早升级的迁移说明见[升级与版本迁移](/ops/upgrade/)
- 监控：探针、metrics 和日常观察点，见[监控](/ops/monitoring/)
- 排障：服务起不来、就绪探针 503 等问题按[故障排查](/ops/troubleshooting/)定位
