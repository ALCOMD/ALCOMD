# ADR: 客户端身份与权限

- 状态：Accepted
- 日期：2026-08-14

## 背景

参见 `docs/architecture/ALCOMD-V4.md`。


## 决策

软件通过同系统用户的原生 IPC 直连 Core。能访问该账号原生端点的官方和第三方软件以
`builtin:local-owner` 调用。AI 客户端通过 STDIO 或回环 HTTP／HTTPS 直连 MCP，
三种传输共用受限的 `mcp:local` 业务身份。HTTP／HTTPS 监听显式启动，只开放本机回环，
每次请求验证经同账号本机通道领取的监听期凭据。扩展受管请求继承实际调用的业务主体。自主访问公开本机 IPC 时适用同账号规则。

M2 初次引入 `builtin:local-owner` 时将其用于官方客户端的 bootstrap，权限名固定为：

- `state.check`
- `operations.read`
- `operations.cancel`
- `events.read`

每个 application 用例必须重新执行 permission 与 owner/visibility 校验。Operation、Event 可见
范围和 idempotency scope 均绑定 Principal。系统依据 OS 端点访问边界建立本机所有者上下文。
自报的 client metadata、SID 字符串、pipe 名和 OperationId 均不能授予权限。

M2 synthetic Principal 只用于隔离测试。客户端自报名称只进入活动连接的只读视图。

## 结果

Core 对业务请求继续验证权限、revision、目标及显式确认。扩展安装和更新按冻结计划进行一次确认。连接入口的完整验收见[免登记直连](../exec-plans/direct-connections.md)。
