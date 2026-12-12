# 客户端身份与原生扩展基线

2026-12-12 按 [A-044](../decisions/accepted.md) 核定。当前验收范围见[项目状态](../status.md)。

## 信任边界

| 入口 | 调用身份 | 核验方式 |
|---|---|---|
| 官方及外部原生 GUI、CLI | `builtin:local-owner` | 本机 IPC 验证操作系统账号和端点。 |
| MCP | `mcp:local` | STDIO 直接启动。回环 HTTP 和 HTTPS 每次请求都校验同账号通道取得的监听凭据。 |
| 受管扩展调用 | 原业务主体 | Core 关联实例、摘要、执行号和子步骤，不接受扩展自报身份。 |
| 程序自主调用 | 本机端点对应的账号身份 | 程序可以像同账号软件一样使用公开端点和访问外部文件。 |

Core 负责 ALCOMD 数据和受管事务。业务校验、目标修订、确认、任务和幂等归属继续生效。GUI 和 CLI 展示的客户端名称、连接号及请求观测不能授予额外能力。详见[原生连接](../../specs/security/local-client-threat-model.md)与[回环传输](../../specs/mcp/http-loopback-v1.md)。

## 扩展包和安装

第一方和第三方通过相同的 [`.alcomdextension` 清单](../../specs/extensions/manifest-v1.md)声明资源、页面、CLI 命令和 MCP 工具。纯资源包不启动程序。预览只核验来源、版本、目标和内容。用户通过 GUI 或交互终端审阅冻结计划，原主体提交已确认的安装或更新。MCP 不能批准。安装默认停用。

用户安装含程序的扩展即信任同账号程序，不另设扩展权限。后台可解析文件、访问网络、自行处理外部应用集成。Core 不能回滚程序自主产生的外部效果。Discord 的设置、隐私、连接及清理行为见 [ADR 0013](../adr/0013-discord-first-party-extension.md)。

## 入口与验收

- [各 GUI](../adr/0024-extension-pages.md)以自身组件在主窗口呈现页面。首发使用现有 GUI 检验交互和中立页面夹具。
- CLI 和 MCP 从启用且未隔离的已提交目录发现入口。目录更新后，带旧指纹的请求须重新发现。禁用或卸载时同步撤下入口与资源。
- [进程与恢复](../adr/0023-native-extension-lifecycle.md)覆盖并发冷启动、取消、崩溃、隔离和维护退出。每个受理的子任务具有独立回执。扩展上报不能覆盖真实业务结果。
- 验收按[实施计划 T01–T18](../exec-plans/native-extension-system.md)逐项记录。历史候选不作为新实现证据。
