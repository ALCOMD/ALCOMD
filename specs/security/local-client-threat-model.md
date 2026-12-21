# 本地客户端威胁模型

状态：Draft

## 资产

- Unity 项目和备份。
- 包、仓库与模板状态。
- 用户隐私设置。
- 私有仓库凭据。
- 更新信任链。
- 当前监听的回环连接凭据和已确认的扩展安装内容。

## 威胁

- 同机恶意进程伪装官方客户端。
- 浏览器页面攻击 localhost API。
- DNS Rebinding。
- 仓库凭据泄露。
- 路径注入。
- 客户端篡改 revision。
- 日志泄露敏感信息。
- 未授权取消或审批任务。

## 最低缓解

- 用户限定 IPC ACL。
- MCP 适配器仅公开正式工具。受管扩展调用关联当前实例、入口和包摘要。
- MCP 监听需显式启动，限于本机回环端点。
- HTTP／HTTPS 保留 Host、Origin、代理来源和流量上限检查，并逐请求校验监听期凭据。
- 幂等键和 revision。
- 核心重新验证所有路径。
- 敏感日志脱敏。
- 审计写操作与安装确认。

## M10 原生桌面客户端

| 边界 | 受保护能力 | 控制 |
| --- | --- | --- |
| Windows 系统账号 | 监听与连接 Core 的本机命名管道 | 当前用户 SID 限定的 DACL，拒绝远程连接。客户端以识别级别打开，核验已连接的服务端 SID 与 DACL |
| Linux 与 macOS 系统账号 | 连接当前账号的 Core socket | 核验私有运行目录、无链接的 socket、类型、所有权、权限及已连接对端 UID |
| 安装登记 | 定位用户的已初始化 Core | 从安全的本机安装登记按产品身份解析可执行文件。端点安全检查失败、登记无效或存在链接时拒绝启动 |
| SDK helper | 把 Node 请求送入同一原生 RPC | 私有 stdio 限长分帧、方法清单、响应关联及结构化错误。安装包提供对应平台的 helper |
| Core | 项目、仓库、状态及安装配置的业务写入 | 同一应用用例、显式确认、Plan/Apply、revision、幂等与目标校验 |

`builtin:local-owner` 是能访问该账号原生 IPC 的进程的共同权限。官方和第三方 GUI
均可使用，客户端名称和实例 ID 只用于诊断。任意代码若已在同一系统账号中运行，
可访问该账号的原生业务权限。单应用撤销、同账号恶意代码隔离和通过自报应用名阻挡
本地请求均超出该入口的保护范围。

MCP 适配器以同账号 IPC 连接 Core。公开工具使用共享且受限的 `mcp:local` 调用身份。
原生扩展是同账号程序，用户确认安装的内容能访问该账号的文件及本机连接。Node SDK 的本机连接不能暴露给不受信任的 WebView、
插件、页面脚本或网络调用者。跨账号和伪造端点属于拒绝场景，SDK 传输失败不会把
已发送写请求自动重放。公开错误仅暴露批准的结构化字段。

## MCP transport and observation boundaries

STDIO is scoped to the client-launched adapter process. HTTP and HTTPS require
a fresh 256-bit bearer for each listener, obtained over a same-account pipe or
Unix socket. Every MCP POST is checked before body parsing. Duplicate credentials
are rejected. HTTPS also uses server certificate validation. The credential is
never persisted by the adapter, placed in process arguments or sent to Core.
The optional client launcher supplies it in the trusted child's environment.
That child must guard its logs, redirects, proxy settings and process descendants.
Any process with the same account can delegate access by sharing this credential.
It does not establish human presence or approve an installation. Stopping the
listener invalidates it. All three transports use the shared MCP
principal for tools, Plan/Apply and idempotent recovery. This principal limits calls
to the public tool contract. The reporting role can report observations only. Core
generates public row IDs and timestamps. Failed reports leave work running.

64 reporters / 4096 rows, per-channel cardinality/64-KiB/rate limits and bounded
adapter binding work bound memory and overhead. Expired/disconnected reports are
unavailable/incomplete, not an assertion of zero activity. A local user able to
report can fabricate activity, so all rows retain adapterReported source. Reports
never grant any permission or establish Plan/Operation ownership.

Tool subscriptions use the current Core catalogue, including enabled entries and
provider lifecycle. The adapter compares the catalogue before and after acknowledgement
to close establishment races. Four streams per adapter, a 600-second lifetime, one
pending invalidation and bounded blocked writes limit notification backlog. Accepted
Core operations continue when a transport stream closes. Callers recover an unknown
write outcome by explicitly reusing the original idempotency key.

## M11 文件操作与迁移暂存

备份、恢复以及 MCP 项目工作流的绝对路径均在 Core 主机上解析。请求权限来自连接身份与现行业务权限，路径文本不赋予权限。Core 冻结源和目标父目录的文件身份，执行配额、取消、独占同卷发布和持久恢复。解压仅接受根部构成 Unity 工程的 ZIP。恢复目标在任务提交前保留给该任务，后台项目发现遵守同一保留。

新运行时在打开 WAL 和恢复持久任务前预检State1 和 Config1。无法通过现行结构校验的文件和不受信任的目录在写入前拒绝。已验证的安装登记可支撑原生 SDK 的首次连接。

手动导入时 Core 只读访问用户选择的来源目录。v3.5 交接程序验证发行载荷、绑定候选和安装范围的健康报告及本地暂存身份。配对初始化器按当前格式核对数据包后写入暂存状态。迁移凭据由当前账号的系统库持有，临时凭据引用绑定迁移事务。提交前失败仅操作确认归属该事务的暂存，已确认的 v3 恢复源保持可用。正式删除另有实例清单和授权。

已安装的 Core 直接核验发行载荷与平台归属，持有对应运行租约，并在当前账号完成登记后开放 IPC。Updater 限于安装、更新及恢复流程。调用方继续使用受验证的本机安装定位和 IPC 端点。
