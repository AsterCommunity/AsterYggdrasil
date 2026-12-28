---
title: "故障排查"
description: "AsterYggdrasil 服务运维向故障排查：启动被拒、就绪探针 503、配置不生效、存储一致性检查失败、后台任务失败和材质 404。"
---

这一篇覆盖**服务运维侧**最常见的几类异常：服务起不来、`/health/ready` 503、改完配置不生效、存储一致性检查失败、后台任务失败、材质 404。
按你看到的现象往下找对应章节即可，不必通读。启动器、进服、皮肤这些**接入向**问题在[接入故障排查](/integration/troubleshooting/)，两边互相引用、不重复内容。

排查前先做两件事：

1. 看一眼 `/health` 和 `/health/ready` 的返回，能直接告诉你是数据库不通还是进程没装配完
2. 看一眼启动/运行日志；站点 API 返回体里的 `code` 是稳定错误码，比对[错误码处理](/reference/errors/)比读英文堆栈快

无论多着急，都不要直接修改数据库或手工删对象存储里的文件。

## 服务起不来

启动阶段被拒绝的错误都会在启动日志里写明原因和涉及的键名。常见拒绝原因按出现频率排：

### 配置加载失败

1. 当前工作目录不是实例目录：`config.toml` 按 `--config-file` / `--data-dir` 或工作目录定位，规则见[运维 CLI](/ops/cli/)
2. `ASTER__` 前缀环境变量里有打错的 key——拼错的键不会被忽略，会让加载失败
3. 数据库 URL 解析不了；SQLite 路径写错也算这一类
4. `network_trust.trusted_proxies` 里有非法条目，或 `private` 和它覆盖的网段同写（同一网络写两遍没有意义），见[网络信任](/reference/config/network-trust/)

### 密钥类拒绝

- `auth.jwt_secret` 或 `secrets.master_key` 还是 `config.example.toml` 附带的示例值：删掉该值，下次启动随机生成并写回 `config.toml`
- 主密钥首尾带空白、弱密钥或格式不合法：长度 32 到 1024 个可打印 ASCII、无首尾空白、至少 8 个不同字符
- 升级残留：`ASTER__CONFIG_SYNC__TOPIC` 环境变量、`ASTER__AUTH__MFA_SECRET_KEY` 环境变量、旧节名 `[texture_storage]` 都会被拒绝，处理方式见[升级与版本迁移](/ops/upgrade/)

### 数据库类拒绝

- MySQL 低于 8.0.19、MariaDB（即使 `mysql://` 连接）、TiDB、读不出版本的服务器：直接拒绝启动，不改动数据库，原因见[部署概览](/deploy/#支持的数据库)
- `deployment.profile = "cluster"` 但四个共享依赖缺一：拒绝启动并逐条列出缺哪项，见[多实例与负载均衡](/deploy/multi-instance/)

### 已存设置超范围

运行时设置里已保存的值超出取值范围会拒绝启动并给出键名（升级会先转换的除外）。新装实例清理系统设置表前先备份；字段范围以[配置参考](/reference/config/)为准。

### 升级期的大小写冲突

从 beta.2 升级时存在只有大小写不同的用户名或玩家名会拒绝启动，报错列出每组冲突；被拒绝的名单打印到 stderr 不进日志。处理步骤见[升级与版本迁移](/ops/upgrade/)。

## `/health` 200 但 `/health/ready` 503

`/health` 只看进程角色活着。`/health/ready` 检查数据库与缓存，503 响应带稳定错误码，按 `code` 区分：

- `database.error`：数据库连不上。先看连接串、网络、账号密码；外部数据库确认监听和防火墙
- `runtime.unavailable`（标 retryable）：依赖组件不健康。单实例部署允许缓存降级回退到 memory，所以这条多半是数据库或装配问题；cluster 下缓存是共享依赖，Redis degraded/unhealthy 就会 503

两种情况都该让编排器摘流量而不是重启进程：数据库恢复或 Redis 恢复后，readiness 会自动回到 200。

正在排空的进程也报 503——优雅关闭开始时就绪转 503、存活保持 200，这是[设计行为](/reference/runtime-architecture/#关闭时发生什么)，不是故障。

## 改完配置不生效

分两类：

- 静态 `config.toml` 和 `ASTER__` 环境变量：改完要**重启进程**才生效
- 运行时配置（`管理 -> 系统设置`）：保存即生效，不需要重启；标了"需要重启"的项按页面提示重启
- `[observability]` 是静态段：调整 exporter 开关后要重启

多实例部署改运行时配置不用逐实例改：保存一次，config_sync 的 reload hint 会通知其他实例重载，见[多实例与负载均衡](/deploy/multi-instance/#配置同步reload-hint)。

## 存储一致性检查失败

`yggdrasil-storage-consistency-check` 报 missing object 或 key 不一致时，**不要直接重跑 `yggdrasil-texture-cleanup`**——清理只删没有数据库引用的孤儿对象，对 missing object 无效，还可能把可恢复的局面变成数据丢失。

按这个顺序确认：

1. 最近有没有恢复过备份，且只恢复了一半（只恢复了数据库或只恢复了对象存储）——这是最常见的原因，用同一时间点的另一半补齐
2. 有没有人绕过服务层直接删了 object storage 文件，或 local 目录挂载丢失——从备份补回对象
3. 确认数据库和对象存储现在是同一时间点的状态

补齐后让任务重跑一遍确认干净。诊断细节见[审计与后台任务](/admin/audit-tasks/#怎么确认任务在跑)与[对象存储](/admin/object-storage/#清理和一致性)。

## 后台任务失败或重试

`管理 -> 任务`的判断顺序：

1. 看摘要行里的状态、最近活动时间和错误摘要
2. 展开任务看分步执行详情、耗时和重试信息
3. 失败任务用重试按钮重新入队；确认还在跑的任务用取消按钮停止
4. 清理历史只处理已结束的记录，排队中、处理中、重试中的不会被删

单个任务失败重试是正常机制（至少一次语义，超时的任务被中止后按状态重试）；要关注的是**同一任务反复失败**和**长期排队**。周期任务的节律与并发上限见[后台任务与维护](/reference/config/runtime/operations/)。

## 材质 404 与孤儿对象

玩家侧报"皮肤加载不出来"时，先走[接入故障排查](/integration/troubleshooting/)的材质 404 一节——那一侧多半是公开 URL 和 `skinDomains` 问题。服务侧要核对的是：

- 对象还在不在：一致性检查有没有报 missing object
- 有没有孤儿对象：`yggdrasil-texture-cleanup` 负责删没有数据库引用的对象，**删除数量异常增大时先查是不是批量删除被触发**，不要当作正常波动
- 数据库与对象存储是否同组恢复过（见上一节）

两个任务都不要手工替代：直接删 storage 文件会让一致性检查失败，见[对象存储](/admin/object-storage/#清理和一致性)。

## 升级后异常

升级后的启动错误、设置范围和大小写冲突都在[升级与版本迁移](/ops/upgrade/)的清单里有对应处理；先按报错里的键名对照，不要凭感觉改库。

## 还是没解决

按这个顺序收集信息，再开 issue 或发给站点管理员：

1. 启动或运行日志中现象前后的段落（各 50 行左右），保留原始错误码
2. `/health/ready` 的完整响应体——里面的 `code` 字段不要删
3. `管理 -> 任务`里相关任务的失败原因截图或导出
4. 到 [GitHub Issues](https://github.com/AsterCommunity/AsterYggdrasil/issues) 开 issue，说明部署形态（Docker / systemd、单实例 / cluster）和现象时间线
