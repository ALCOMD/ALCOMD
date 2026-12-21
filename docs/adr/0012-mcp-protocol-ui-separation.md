# ADR: MCP 协议与 GUI 分离

- 状态：Accepted
- 日期：2026-08-14

## 背景

参见 `docs/architecture/ALCOMD-V4.md`。


## 决策

`alcomd mcp` 独立实现 MCP 协议。GUI 的「客户端」页与 CLI 通过 Core 的只读接口展示连接。工具目录聚合内置工具与已启用的扩展工具。

## 结果

关闭 GUI 或停用某个扩展不影响 MCP 协议服务。
