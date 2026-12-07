# 免登记直连与只读连接列表

## 冻结合同

- 软件经同账号原生 IPC 直连 Core。安装定位、启动锁和 5 秒预算继续适用。删除持久程序登记及主动断开，只保留成功握手后的只读连接快照。
- AI 经 STDIO 或回环 Streamable HTTP／HTTPS 连接 MCP。HTTP 与 HTTPS 不需要请求凭据。监听仅由显式命令启动，限制在 `127.0.0.1`，保留 Host、Origin、代理来源和资源上限检查。HTTPS 只使用正常服务端 TLS。Core 为 MCP 工具使用稳定、共享、受限的 `mcp:local` 调用者。传输报告和客户端名称不参与授权。
- 保留连接列表与只读 MCP 传输观察。删除原生客户端安装记录与程序登记查询、连接断开，删除 `mcp.clients.*` 身份和申请方法及 `mcp.oauth.*`、配套 CLI、MCP 工具、SDK、WIT 客户端管理和独占权限 `mcp.clients.read`、`mcp.clients.manage`。原生连接及观察合同均在 v1 原位修订。
- 新操作日志按连接类别和客户端报告的名称区分发起来源。缺少符合日志约束的名称时，记录连接类别。MCP 沿用共享业务身份。无会话的 HTTP／HTTPS 请求使用该请求提供的客户端名称。已写入的日志照原值读取。
- 从首发 State1 删除 `native_client_registrations`、`mcp_clients`、`mcp_client_requests`、`mcp_client_credentials`、`mcp_oauth_registrations` 和 `mcp_oauth_tokens` 及其专用索引。首发前旧开发库按既有结构校验处理，原件保留。连接只存在于运行时状态中。
- 保留扩展沙箱、仓库凭据、业务确认、计划归属、幂等恢复和安装签名。回环监听服务启动期间，机器上的其他账号也能访问公开 MCP 工具。服务器证书只验证 HTTPS 端点。

## 验收边界

按用户批准的实施计划验证真实原生 IPC、三种 MCP 传输、只读连接生命周期、业务及删除回归。候选、三平台托管检查与发布操作按各自授权执行。

所有者批准为现有 Codex 补齐标准 MCP `2025-06-18` 接入，继续支持 `2026-07-28`。两版协议共用同一业务派发、调用归属、传输边界和只读观测。兼容范围限于公开 MCP 协议，ALCOMD 自有 RPC、State1 与 Extension API 保持现行 v1。为本机测试构建 Windows x86_64 Inno EXE。候选源码按目的签名提交并快进至主仓，Hosted CI 与 CodeQL 核对同一 SHA，发行密钥用于签发已核对的准确载荷。此轮交付供用户本机安装测试。

## 本地验收记录

- GUI 定向 Chromium 45 项通过。前端工作区检查、GUI 生产构建、首发合同和项目元数据检查通过。
- 全量 Chromium 首跑 802 项通过、3 项失败。更新已删除的扩展权限断言后通过复验，仓库导出预览首跑失败未复现。包筛选的测试改为让模拟故障持续到错误提示可见，再验证关闭后重开确实重新读取两页，保留写入和脱敏断言。此前三项各复验三次共 9 项通过，Windows 全量重跑 805 项通过，零重试或跳过。JSON 报告 SHA-256 为 `f391f64ef4d0f14c4067fe63be2592e53472c05feb13fe207063bb8258c4c7a9`。
- 协议合同 57 项及 Store 定向集成 53 项通过。Windows 原生命名管道上的 CLI、原生连接生命周期和扩展观察权限测试通过。
- Windows 隔离 Core 已通过三种 MCP 传输的免凭据调用。MCP 单元与传输边界共 33 项通过，17 项真实 IPC 用例分别通过，另有 3 项标记忽略。覆盖 HTTPS 受信服务端证书、连接名称、包 Plan/Apply 同键重放、传输中断、仓库及扩展流程。
- Windows Rust 与独立安装的 Node 24 SDK 在实际 IPC 上通过组合业务验收。Node 包的声明检查及 7 项传输单测通过。严格 Clippy 与全目标编译检查通过。
- Windows 整仓 `cargo test --workspace` 通过，1,127 项通过、25 项按原有标记忽略。`cargo fmt`、首发合同、原生 SDK 合同与项目元数据检查通过。CLI 和 MCP 的实际二进制帮助仅列出当前入口。
- Linux x86_64 和 macOS arm64 的 `alcomd-platform`、`alcomd-client` 交叉检查通过。现有 WSL 缺少原生构建工具链。
- Windows Codex 0.153.4 在独立配置下通过 STDIO 和回环 HTTP 连接实际 Core，列出公开工具并读取项目。独立消费者在 STDIO、回环 HTTP 和回环 HTTPS 验证标准 MCP `2025-06-18` 工具调用与跨传输同键写回执。
- 第二个 Windows 账号的原生隔离和回环访问、Linux 和 macOS 原生接入、同 SHA 三平台 Hosted CI 与 CodeQL 尚待验收。
