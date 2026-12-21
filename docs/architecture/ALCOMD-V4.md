# ALCOMD3E v4.0.0 完整架构、扩展与无残留迁移方案

本文定义 v4 架构。当前实现阶段、源码基线和验收状态见 [项目状态](../status.md)。

## 1. 定位

ALCOMD is a Rust-based local application platform with a Tauri-powered official GUI.

ALCOMD 是一个基于 Rust 的本地应用平台，其官方 GUI 使用 Tauri 构建。它不是以 GUI 为中心的
单体程序，也不是一个由 Tauri 定义产品边界的应用。

ALCOMD3E v4 在品牌和功能定位上继承 ALCOMD3 v3，但拥有独立 Git 历史与全新代码库。
它不是 v3 的增量修改或派生代码库。v3 只作为迁移与功能审计的只读输入；vrc-get
不是代码上游。v4 不复制、移植、Fork、包装或改写两者源码，VPM 能力依据公开格式、
生态兼容需求和 ALCOMD 自有规范独立实现。

ALCOMD v4 自有代码、SDK、规范、文档、脚本与第一方扩展统一采用
`AGPL-3.0-only`；第三方依赖和资产继续使用各自许可证。

`alcomd-core` 是唯一核心进程。`alcomd-gui`、`alcomd`、`alcomd mcp`、Local API、第三方 GUI、第三方应用和扩展都通过统一协议调用同一套应用用例。

```text
用户与外部入口
├─ alcomd-gui
├─ alcomd
├─ alcomd mcp
├─ alcomd-api
├─ 第三方 GUI
└─ 其他应用
        │
        ▼
ALCOMD RPC v1
        │
        ▼
alcomd-core
├─ Commands / Queries / Events
├─ Operations / Approvals / Resource Locks
├─ Projects / Packages / Repositories / Templates
├─ Unity / Backups / Extensions / Updates
├─ Settings / Activity / Access
└─ Storage / Platform / VPM ports
        │
        ├─ state.db
        ├─ settings.toml
        ├─ object store
        ├─ recovery journal
        └─ OS credential store
```

## 2. 永久身份

| 层级 | 值 | 是否允许随品牌变化 |
|---|---|---:|
| 当前用户品牌 | `ALCOMD3E` | 是 |
| 发布者 | `VRCLearn` | 由组织身份决策确定 |
| 当前网站 | `https://alcomd.vrclearn.com/` | 是 |
| 产品家族 | `ALCOMD` | 否 |
| 技术名称根 | `alcomd` | 否 |
| Bundle / Tauri identifier | `com.vrclearn.alcomd` | 否 |
| Windows AUMID | `vrclearn.ALCOMD` | 否 |
| URI Scheme | `alcomd://` | 否 |
| 数据目录 | `ALCOMD` | 否 |

用户品牌未来变化时，只修改展示名称、图标与文案。程序名、Bundle ID、安装身份、数据路径、RPC、扩展 API、SDK 与第三方接入方式不得改变。

## 3. 程序组成

ALCOMD 是一个 Rust Workspace 和多组件本地应用平台。`alcomd-gui` 是唯一使用 Tauri 构建的
官方 GUI 子应用；Tauri 不定义完整产品的组件、安装、更新或迁移生命周期。

| 程序 | 职责 |
|---|---|
| `alcomd-core` | 每用户唯一核心、唯一状态持有者和唯一写入者，负责产品更新检查、下载和暂存 |
| `alcomd-gui` | 官方 GUI、窗口内扩展页面渲染、确认与操作中心 |
| `alcomd` | 命令行客户端和 MCP 协议适配器，离线资料维护直接使用 `alcomd-platform` 的独占目录清理逻辑 |
| `alcomd-api` | 可选 Loopback HTTP 网关 |
| `alcomd-updater` | 离线复验整产品并交给平台安装，协调安装预检、卸载和事务恢复 |

导入是 Core 普通业务。用户手动选择来源目录后只读解析，由 Core 执行业务写入，继续支持 v3、ALCOM 与 VCC 的选择性导入、重复与冲突处理。普通 v4 安装、启动和手动导入均不探测或清理 v3 安装。用户从 3.5.0 应用内发起更新时，3.5.0 的一次性交接程序下载、验签并部署对应格式的普通 4.0.0 安装包，再调用随 3.5.0 交付的现行格式初始化器。仅 Windows 当前用户安装执行可恢复的完整迁移及获批的旧实例清理。自动交接入口留在 3.5.0 的发行包。

安装器部署完整 ALCOMD 产品，而不是孤立的 `alcomd-gui`。正式发行由未来的
`cargo xtask dist --target <target>` 收集、验证并打包全部 release-blocker 组件，并按发布策略
执行可选平台代码签名和强制的 ALCOMD 应用层签名/摘要生成。

## 4. 进程模型

- `alcomd-core` 每个操作系统用户只运行一个实例。
- 用户安装和全局安装都使用用户级核心。
- 第一个客户端可以按需启动核心。
- 所有客户端连接关闭、全局持久任务（包括扩展任务）均已完成、内部工作结束且未开启后台运行时，核心在1秒连接交接缓冲后自动退出；启动后为首次连接保留5秒。普通 RPC 和事件订阅连接均计入，未来 MCP/API 适配器须在服务客户端期间保持实际 IPC 连接，上游客户端全部关闭后释放相应连接。
- 扩展后端可以按需启动或跟随 Core。扩展进程本身不阻止 Core 退出。维护时等待受管程序退出，支持重试或取消。非终态任务及任务状态读取失败均阻止自动退出。
- 不默认注册为 Windows 系统服务。
- 普通项目操作不以管理员身份运行。
- 更新或机器级安装操作由 `alcomd-updater` 按安装范围单独提权。

各平台本机端点、目录与所有权校验见 [ADR 0002](../adr/0002-single-writer-daemon.md)。

## 5. 唯一写入者

ALCOMD 受管业务由 `alcomd-core` 独占提交。其职责包括

- 写入 SQLite。
- 修改 Unity 项目和 `vpm-manifest.json`。
- 安装、移除、升级或降级包。
- 修改仓库、模板和备份状态。
- 提交扩展安装、更新、启停和卸载。
- 持久化客户端展示声明并维护实时连接观测。
- 写入权威设置。
- 执行应用更新。

GUI、CLI、MCP、API 和扩展通过统一用例提交受管业务。原生程序自主修改外部文件时，Core 无法保证原子性、冲突检测或回滚。

## 6. 分层与依赖方向

```text
Adapters / Apps
        │
        ▼
alcomd-application
        │
        ▼
alcomd-domain

alcomd-store / alcomd-platform / alcomd-vpm / alcomd-extensions
        └─ 实现 application 定义的 ports
```

禁止：

```text
GUI -> SQLite / VPM implementation / project files
CLI -> SQLite / VPM implementation / project files
MCP -> SQLite / VPM implementation / project files
Extension -> ALCOMD SQLite / private Tauri commands
Domain -> Tauri / SQLite / HTTP / MCP / OS APIs
```

## 7. Command、Query、Event 与 Operation

- `Command`：可能修改状态。
- `Query`：只读。
- `Event`：资源与操作状态变化。
- `Operation` 在公共任务接口表示 Core 跟踪的任务。Core 也为同步桌面命令、更新设置、打开 Hub 和导出仓库清单保存内部操作回执，以便幂等重放和异常恢复。普通操作可写日志，不进入任务查询、计数或通知。查询不登记任务。

操作状态：

```text
queued
planning
waiting_for_input
running
cancelling
succeeded
failed
cancelled
interrupted
recovering
```

长操作立即返回 `OperationId`。客户端关闭不会默认取消操作。

Core 按实际计量与事务检查点维护每个 Operation 的整体进度。同一任务内各包独立下载、校验和暂存解压，
全部准备就绪后统一提交项目。客户端默认显示一条整体进度，可按需读取逐包明细。高频计量使用独立进度
修订，取消时仍使用业务修订。客户端接收事件或重新连接后按 ID 读取快照。进度不能作为事务恢复证据。
具体字段与终态语义见 [任务整体进度](../../specs/rpc/alcomd-rpc-v1.md#任务整体进度)。

## 8. Plan / Apply

高影响操作必须先计划后应用：

```text
Plan
├─ 读取最新状态
├─ 解析依赖与冲突
├─ 检查权限与兼容性
└─ 生成可审查 ChangeSet

Apply
├─ 重新验证计划
├─ 获取资源锁
├─ 执行事务
├─ 校验结果
└─ 发布事件
```

适用范围包括包变更、项目迁移、备份恢复、扩展安装与更新、外部配置修改和应用更新。

## 9. 资源锁

建议资源：

```text
GlobalUpdate
Environment
RepositoryCatalog
PackageCache
Project(project_id)
ProjectBackup(project_id)
ProjectRestore(target_path)
ProjectCreate(parent_identity, target_leaf)
Extension(extension_id)
ExternalConfig(provider_id)
```

同一项目写操作串行，不同项目可并行。扩展经 Core 操作项目时使用同一把锁。

## 10. 包事务

```text
1. 读取项目当前状态
2. 解析依赖并生成 ChangeSet
3. 检查 Unity 与包兼容性
4. 获取项目写锁
5. 下载到 staging
6. 验证声明哈希与实际哈希
7. 拒绝路径穿越、绝对路径和符号链接逃逸
8. 解压到 staging
9. 写入恢复日志
10. 原子应用文件变更
11. 更新 vpm-manifest.json
12. 校验最终状态
13. 提交事务
14. 广播事件
```

中断后必须恢复或回滚，不允许半安装状态。

## 11. ALCOMD RPC v1

官方组件使用 Named Pipe 或 Unix Domain Socket。消息采用 JSON-RPC 风格语义、长度前缀帧、双向事件、请求 ID、Trace ID、幂等键、Schema 与能力协商。

连接首先调用 `system.hello`：

```json
{
    "rpcVersion": 1,
    "client": {
        "name": "alcomd-gui",
        "version": "4.0.0",
        "instanceId": "..."
    },
    "capabilities": [
        "events.replay.v1",
        "operations.v1"
    ]
}
```

核心返回：

```json
{
    "rpcVersion": 1,
    "daemonVersion": "4.0.0-alpha.0",
    "dataSchema": 1,
    "configSchema": 1,
    "extensionApi": {"major": 1, "protocol": 1},
    "capabilities": ["events.replay.v1", "operations.v1"]
}
```

核心在 state store 成功初始化并完成恢复后，返回必填的 `dataSchema: 1` 和 `configSchema: 1`。
`dataSchema` 由 daemon 报告已打开的存储结构版本，`configSchema` 报告支持的配置格式版本。
握手必填的 `extensionApi` 报告扩展 API 主版本及原生进程协议版本。当前源码基线见 [项目状态](../status.md)。
每个握手字段的必填性和含义以首发 RPC Schema 为准，capability 由 Core 单独公布。

公共 DTO 与内部领域对象必须分离。已发布公共合同的破坏性变化提升对应协议大版本，
而不是仅提升应用版本。未发布合同的直接修订仍须项目所有者明确批准；数据库的开发兼容
策略不自动授权 RPC、Extension API 或权限变更。

## 12. 第三方应用通信

4.0.0 优先提供本地 RPC 与 TypeScript/Rust SDK。可选 Loopback API、Python SDK 和 .NET SDK
后置到 4.0.0 之后；初始公共合同必须保留以后兼容增加这些入口的空间，但不得为未实现入口
扩大当前发行或安全范围。

原生桌面客户端在同一系统账号下使用同一个受保护的本地端点和本机所有者
Principal。官方 GUI、独立 GUI 和 CLI 走同一 RPC 与业务用例。IPC 验证系统账号和
端点安全属性。该账号中能访问端点的进程共享本机所有者业务权限。Core 按类别和客户端
声明名称保存展示目录，安装与卸载通知更新目录，实时状态来自当前连接。MCP 使用共享的
受限业务身份。受管扩展调用由 Core 绑定原调用者、实例、执行及子步骤。

项目权限按能力一次授予，覆盖当前及未来登记项目。运行时AccessContext不保存项目ID授权集合，
也不提供逐项目授权构造或检查入口；读取与包修改分别检查projects.read与packages.manage。
ProjectId仍用于操作目标、资源归属、Plan/修订及文件身份校验，不作为权限范围。
页面会话、实际 Principal、Operation 和幂等键归属继续独立检查。MCP 使用下文的连接级规则。


后续可选 `alcomd-api`：

- 默认关闭。
- 只监听 `127.0.0.1` 与 `::1`。
- 动态端口。
- 校验 Host 与 Origin。
- 防止 DNS Rebinding。
- 独立客户端授权。
- 所有调用审计。
- token 进入操作系统凭据库。

## 13. 官方 GUI

`alcomd-gui` 是 ALCOMD 中唯一使用 Tauri 构建的官方 GUI 子应用。Tauri 负责窗口、WebView 和
GUI 可执行文件；`tauri build` 或 `npm run gui:build` 只验证/生成 GUI，不是完整产品发行命令。

技术栈：

```text
Tauri 2
React
Vite
TypeScript
Material Web
Material Design 3
```

GUI 内置核心页面：

```text
项目
包
仓库
模板
Unity
备份
操作中心
扩展管理
客户端
通用设置
操作日志
```

GUI 迁移要求用户入口、用例、数据结果、错误、进度和可访问性等价，不要求像素级复刻。
导航或视觉重构必须有冻结流程对照与人工截图签收，不能用外观变化掩盖功能或状态缺失。

Tauri command 限于窗口、文件选择器、系统通知等系统/UI 适配以及 typed RPC 桥接。
扩展页面经同一 ALCOMD RPC/application 边界，禁止扩展专用私有命令。

Operation 是任务执行权威，业务 Event 和共享变化通知负责数据同步。操作日志由 Core 在真实业务步骤追加，
记录历史和发起入口。GUI 通过已认证本机所有者的 `logs.read` 和共享提交后通知读取。
错误、确认、重试和完成状态留在所属页面。独立活动投影、技术日志页、浮动提醒和旧日志转换已撤销，
删除边界和后续操作日志合同见 [M7 当前有效合同](../exec-plans/M7-official-gui-extension-ui.md#当前有效合同)。

Tauri Bundler 可在某个平台作为 `cargo xtask dist` 的受控底层工具，但不得决定产品组成、
安装布局、更新事务、迁移流程或最终发行资产集合。这不是禁用 Tauri Bundler；它可以参与
适合的平台打包步骤，只是不能成为整个 ALCOMD 产品的安装框架或生命周期权威。

权威设置通过 RPC 存储；localStorage 仅保存可丢失的临时视图状态。

## 14. CLI

`alcomd` 必须覆盖全部核心用例，并支持：

```text
--json
--ndjson
--quiet
--yes
--dry-run
--wait
--detach
--no-progress
--no-start-daemon
```

stdout 只输出结果，stderr 输出日志和进度。非 TTY 环境不得突然进入交互模式。

## 15. 原生扩展

[原生扩展合同](../exec-plans/native-extension-contract-review.md)统一规定第一方和第三方扩展的打包、运行与注册。用户选择安装含程序的扩展，即信任它以当前系统账号运行。ALCOMD 不设置扩展权限或逐项授权。同账号程序能够访问外部文件、调用系统工具和使用网络，用户应只安装可信来源的程序。停止、隔离或卸载不能撤销已经产生的外部效果。

- [扩展包](../../specs/extensions/manifest-v1.md)以 ZIP 分发。根清单 `package.json` 引用资源、页面、命令和工具声明。纯资源包没有可执行入口。含后端的包按系统和架构提供独立程序及依赖，按需运行或跟随 Core。预览和目录发现都不执行程序。
- GUI、CLI、MCP 和 SDK 均能一次调用安装或更新。Core 在受理事务记录恢复所需的包信息。只有主动预览并采用该结果时才需传入计划号。安装默认停用。
- [生命周期](../../specs/extensions/lifecycle-v1.md)由 Core 管理。每账号每扩展至多一个后端，标准输入输出使用小端长度前缀和 UTF-8 JSON。Core 校验实例、代次、包摘要和调用身份。读写 ALCOMD 数据使用公开的业务用例。外部程序可独立处理用户选择的文件，只有 Core 受理的事务和回执具有相应的恢复保证。
- 各 GUI 在自己的主窗口渲染[页面](../../specs/extensions/pages-v1.schema.json)。会话绑定扩展、页面和状态修订，业务动作带幂等键。没有浏览器引擎的 GUI 也使用原生组件。无法呈现的页面局部报错，不影响其他页面、命令和工具。
- CLI 通过 `extension commands` 发现命令，通过 `extension run` 调用。MCP 通过 `tools/list`、`tools/call` 和目录变化通知访问工具。Core 只发布已提交、启用且未隔离的条目。客户端带回目录指纹后，目录变化要求重新发现。
- 入口执行号关联多个子任务及各自回执。日志区分 Core 执行、Core 观察和扩展报告。上报不能改变任务状态。只有具备可验证关联的 MCP 活动向本机所有者额外展示摘要。中断后恢复已受理的任务，尚无证据的外部效果标记为未知。

## 16. MCP

`alcomd mcp` 独立于 GUI。STDIO 由客户端启动，回环 HTTP 和 HTTPS 由用户显式启动。两版公开协议 `2025-06-18` 与 `2026-07-28` 共用公开工具目录和 `mcp:local` 业务身份。请求和连接报告的名称仅用于展示，长任务通过 Core 的 `OperationId` 查询和取消。不公布 MCP Tasks。

[回环传输](../../specs/mcp/http-loopback-v1.md)在每次请求上验证当前监听期的 Bearer 凭据。客户端通过受保护的同账号本机通道领取。停止监听即失效，不将凭据写入命令行、日志或配置。保留 Host、Origin、代理来源、TLS 与帧大小检查。原生 IPC 和 STDIO 沿用直接连接。

Core 在内存中记录原生连接与 MCP 观测。官方原生客户端按程序登记为 `alcomd-gui` 和 `alcomd`。CLI 与 MCP 观测连接在 `alcomd` 下合计。AI 客户端单独展示。连接关闭或观察过期后移除实时连接，目录保留已登记的离线客户端。详见[直连合同](../exec-plans/direct-connections.md)。

## 17. Discord

**ALCOMD Discord Presence** 由 `ALCOMD/alcomd-discord-presence` 独立发行，包 ID 为 `com.vrclearn.alcomd-discord-presence`。用户通过标准[单扩展源](../../specs/extensions/source-v1.md)或本地包安装。主产品不预装。

开启状态显示后，扩展通过原生进程读取通用 `unity.sessions.current` 和项目资料，自行处理 Discord IPC、隐私过滤、连接与重连、状态更新与清除。默认关闭显示，按需启动。开启显示后跟随 Core，关闭显示后清除状态并恢复按需运行。停用或卸载前应清除状态并停止通信。不得读取 Discord 令牌或用户数据库、模拟用户操作或控制其他程序的展示。详见 [ADR 0013](../adr/0013-discord-first-party-extension.md)。

## 18. 数据规范

Windows 用户数据：

```text
%LOCALAPPDATA%\ALCOMD\
├─ config\settings.toml
├─ data\state.db
├─ data\objects\
├─ data\extensions\
├─ data\recovery\
├─ cache\
├─ logs\
└─ runtime\
```

安装目录：

```text
当前用户  %LOCALAPPDATA%\Programs\ALCOMD\
所有用户  %ProgramFiles%\ALCOMD\

ALCOMD\
├─ alcomd.exe
├─ alcomd-core.exe
├─ alcomd-gui.exe
├─ alcomd-updater.exe
└─ 运行库、许可证与签名清单
```

Windows Inno 与 MSI 将安装根目录加入对应范围的 PATH。四个程序共用同一份签名清单，每个程序仅安装一次。CLI 与 MCP 共用 `alcomd.exe`。程序间调用按安装登记定位，不通过 PATH 查找。更新不得重复添加 PATH。
scope 转换和卸载只移除安装器创建的精确条目。

默认项目与备份目录（Windows 使用用户 Profile，macOS/Linux 使用用户主目录）：

```text
<用户主目录>\ALCOMD\Projects
<用户主目录>\ALCOMD\Backups
```

内部状态与配置目录在 macOS 与 Linux 分别遵循 Application Support 和 XDG 规范，但稳定目录名仍为 `ALCOMD` /
`alcomd`。macOS DMG 中的 `ALCOMD.app` 包含完整产品，CLI 集成只能由用户在 GUI 中主动安装，
不得在拖入 Applications 时修改 shell 配置。Linux DEB 把公开 CLI 安装到
`/usr/bin/alcomd`，其他程序进入包管理器目录；AppImage 的可选 CLI 集成可创建
`~/.local/bin/alcomd`，但不能假设 AppImage 本体路径固定。

`settings.toml` 保存可理解的公开设置。`state.db` 是内部权威状态，不是第三方 API。凭据进入 OS Credential Store / Keychain / Secret Service。

数据库结构版本按 A-034/A-035 管理。daemon 在 store 成功初始化后，将实际存储版本传给 hello DTO。
protocol 不依赖 store，也不独立维护当前数据版本。
`dataSchema` 只说明存储结构，不替代应用版本、RPC major 或 capability 协商。

未公开发布的开发库不承诺长期兼容。仅对明确需要保留的开发数据维护迁移，可重建的测试库
通过重建 fixture 适配；布局有变化时仍须如实识别版本，不能把不兼容布局冒充同一版本。
不得因“不保证开发兼容”自动删除现有数据库、Plan、Operation 或恢复证据。首次正式发布前
单独审计并收敛当时有效的初始 Schema，清除无保留需要的开发迁移和旧格式支持；此后严格维护
正式用户的数据升级和恢复。具体迁移的授权和范围见对应决策与存储规范。

版本独立：

```text
应用版本
RPC API
数据 Schema
配置 Schema
扩展 Manifest
扩展 API
导出格式
MCP 工具集
```

## 19. VCC 与 VPM

v4 正常运行时不读写 VCC `settings.json`，不与 VCC 双向同步，不使用 VCC LiteDB 作为内部数据库。

继续支持：

- VPM repository JSON。
- VPM package manifest。
- `Packages/vpm-manifest.json`。
- VPM 依赖解析。
- 用户 VPM 包。
- Unity 项目结构。
- 可选 `vcc://` 生态导入输入。

`vcc://` 进入后立即转换为内部请求，不能污染内部模型。

## 20. v3 到 v4 迁移

迁移原则：

```text
失败：v3 完整可恢复，v4 staging 删除。
成功：v4 完整可用，已确认属于 v3 的资源全部删除。
```

2026-12-03 所有者批准 ALCOMD3 3.5.0 直接部署普通 4.0.0 安装包。以下为现行交接职责：

- 自动迁移只接受 3.5.0；3.4.0 及更早的公开 v3.x 先通过原更新链升级到 3.5.0，不保留 3.4.0 直接自动迁移分支。已发布 3.4.0 的源码、资产和验收记录保留为历史基线。
- 3.5.0 保留 v3 产品身份和持久数据格式。Windows 当前用户的一次性交接程序负责资料转换、持久事务和中断恢复，实际安装及 Core 业务读回均核对成功后，才按已批准清单清理确切旧实例。普通 v4 不识别旧事务。
- Windows 全用户、Linux AppImage／DEB 及 macOS 安装普通 v4 后，仅为发起账号尝试一次自动导入。已有 v4 资料或导入失败时静默跳过，旧程序和资料由用户保管，v3 由用户自行卸载。AppImage 和 macOS 使用独立的新产品文件，DEB 经普通系统授权安装 v4 包。
- 原 v3 更新入口交付 3.5.0。stable 与 beta 在 3.5.0 stable 发布验证后提供同一签名版本。3.5.0 根据实际安装格式选择固定的普通 4.0.0 发行资产及分离签名，并在执行资产前验签。
- 3.5.0 随包交付从配对 v4 源码构建的现行格式初始化器。初始化器只接收现行资料，通过 Core 用例写入暂存并重开对账。普通 v4 安装后仍提供 v3、ALCOM 与 VCC 手动导入。

v4 首次发布直接初始化 State1 和 Config1。项目备份是普通 ZIP，恢复使用 Core 主机的绝对文件路径。具体合同和验收见 [M11 实施计划](../exec-plans/M11-v3-migration-and-zip.md)。

冻结 3.4.0 使用 `https://alcomd.cqmhv.com/api/v1/updates/stable.json` 与
`https://alcomd.cqmhv.com/api/v1/updates/beta.json`；当前组织站点/服务基址为
`https://alcomd.vrclearn.com/`。旧请求源与新部署入口的 M11 验证保留为历史证据。
3.5.0 的普通安装资产验签、现行资料交接和回执合同见 M12。v3 原仓库开发已获授权，实际发布须分别授权。

Windows Inno Setup 脚本负责产品部署、系统集成和调用 Updater。3.5.0 的交接程序部署同一完整普通 v4 安装包，负责旧资料转换与 Windows 当前用户的旧实例清理。
安装器脚本不解析 v3 数据库、不修改 Unity 项目，也不实现旧版业务迁移。

阶段：

```text
Inventory
Freeze
Export
Build Native State
Move Owned User Folders
Install v4 Identity
Install First-party Extensions
Health Check
Commit
Cleanup
Residue Audit
```

只有 Health Check 全部通过后才能进入不可回滚 Commit。

需要迁移：

- 项目、仓库、模板、设置和活动记录。
- 默认项目与备份目录。
- MCP 客户端配置的精确匹配条目。
- Discord 偏好和启用状态保存在 v3 原资料中，v4 用户自行安装并配置 Discord 扩展。
- v3 扩展记录保留在原资料中，原生扩展需另行安装。

需要重建或作废：

- 仓库缓存与缩略图。
- 无法验证哈希的包缓存。
- MCP/API token。
- 更新 staging。
- 技术日志与临时文件。

不得删除：

- 用户仍在使用的 VCC。
- 无法证明属于 ALCOMD3 的独立应用。
- 用户自定义项目和备份。
- 其他应用的配置。

零残留标准：

```text
迁移后的系统状态
-
（全新安装相同 v4 版本的系统状态 + 相同用户数据）
=
空集
```

成功后不保留永久迁移标记、旧配置副本、旧数据库、旧 token、旧路径回退或旧 identifier。

## 21. 功能完整性

`feature-parity.toml` 是发布合同。每个功能必须记录：

- 来源。
- release class。
- GUI/CLI/RPC/MCP/API/Extension 覆盖。
- 测试。
- 当前状态。
- 证据。

功能与验收来源：

1. ALCOMD3 v3 最终冻结提交。
2. v3 README、维护文档、MCP 文档与 Changelog。
3. 冻结版本 vrc-get 的功能、安全行为、CLI 与错误处理。
4. 公开 VPM 格式与生态兼容性要求。
5. 真实 UI 行为和安装快照。
6. 用户明确要求保留的能力和 ALCOMD v4 产品计划。

这些来源仅定义预期行为，不授权复制或改写其实现源码。

## 22. 更新与发行

完整 ALCOMD 产品是原子发行单元：

```text
alcomd-core
alcomd-gui
alcomd
alcomd-updater
```

组件以完整产品包更新。GUI、CLI、MCP 与 SDK 统一通过 [`productUpdate.*`](../../specs/rpc/alcomd-rpc-v1.md#产品更新) 请求 Core。Core 维护账号内唯一的更新会话，识别安装渠道，校验权限、版本与确认，读取下载源偏好，检查发行清单并下载、验签和暂存匹配格式的安装包。确认安装 Inno EXE、MSI、DEB 或 AppImage 后才启动独立的 `alcomd-updater`。私有管道只传递安装格式、已确认版本、清单 SHA-256 和安装器状态控制消息。更新器独立识别当前安装，从受保护目录定位清单，离线核对格式、摘要、适用版本及安装包签名，再交给平台执行替换与恢复。

Windows Installer 管理 MSI 事务。更新器通过系统目录的 `msiexec.exe` 打开已验证的 MSI，沿用原安装范围，原目录由安装登记恢复。安装向导确认后，预检程序通过已安装清单上独立的字节锁请求同一安装的进程协作退出。Inno 使用其安装器持有的临时请求文件，两者共用客户端退出逻辑。MSIX 和 macOS 应用包分别由 Microsoft Store 和 Sparkle 更新。DEB 交接进程等待 Core 退出并取得实例锁，通过 Polkit 请求授权。系统安装的更新器从管道接收清单和包内容，在 root 管理的目录中复验签名、包名、架构及版本，再调用 APT 原位升级并核对 dpkg 状态。由原账号重启 GUI。GUI 负责呈现、确认、窗口退出与原生界面交接。客户端通过产品安装记录或平台包入口直接启动 Core。Core 验证安装载荷、取得所属安装的运行租约并初始化当前账号后提供 IPC。

4.0.0 的三个发布平台和六种主要发行格式均为放行门禁。

1. Windows x86_64：`ALCOMD_4.0.0_windows_x86_64_setup.exe`，单文件 Inno Setup。
2. Windows 11 x86_64：`ALCOMD_4.0.0_windows_x86_64.msi`，官网。
3. Windows 11 x86_64：MSIX，微软商店。
4. macOS arm64：`ALCOMD_4.0.0_macos_aarch64.dmg`。
5. Linux x86_64：`ALCOMD_4.0.0_linux_x86_64.AppImage`。
6. Linux amd64：`ALCOMD_4.0.0_linux_amd64.deb`。

官网 EXE 与 MSI 各用一个文件提供当前用户和全用户两种安装范围。签名文件、更新压缩包与更新声明为辅助资产。RPM、Flatpak、Snap 和 macOS PKG 仍在普通用户首发范围之外。

正式流水线目标入口：

```text
cargo xtask dist --target <target>
```

它必须构建 Rust 组件与 GUI 前端，用 Tauri 编译 `alcomd-gui`，将四个程序收集到统一 staging，验证版本、权限和许可证，再调用
Inno Setup、MSI、MSIX、DMG、AppImage 或 DEB 工具链，生成应用层签名/摘要与 update manifest，并在启用
平台代码签名时执行对应步骤。单一 Tauri bundle 不得被当作完整产品发行物。

平台技术基线由 A-025 冻结：

- Windows Inno 的基线为 x86_64 Windows 10 22H2 与 Windows 11。MSI 和商店 MSIX 首发面向 Windows 11 x86_64。Windows 桌面使用系统的 WebView2 Evergreen Runtime。Inno 与 MSI 在缺失时提示单独从 Microsoft 安装，Inno 不捆绑运行时或其安装器。
- Linux x86_64 在 Ubuntu 22.04 构建，所有发行二进制的最高所需 glibc 符号版本不得超过
  `GLIBC_2.35`。这是 ABI 上限，不是“只允许 glibc 2.35 或更旧”的运行条件。
- macOS arm64 使用 `MACOSX_DEPLOYMENT_TARGET=11.0`，不再增加应用级系统版本门槛。
- 当前 Windows Authenticode 与 Apple Developer ID/notarization 不阻塞 4.0.0；未签名、未公证
  发行必须在真实系统验证下载、安装/挂载、首次启动、警告说明和更新。应用层更新签名、
  3.5.0 交接使用的普通安装包签名及包完整性校验仍为强制要求。

扩展独立发行，按声明的 API、目标平台、协议和内容摘要校验。

Windows Inno Setup 从产品清单读取 v4 永久 AppId `{D8D9EB1C-93FA-48FD-8D83-3AD9F28028B4}`。
当前用户和所有用户安装、后续版本及品牌变化都沿用该值。[M12 阶段 0 发行合同](../exec-plans/M12-stage-0-release-contract.md)

## 23. 安全与测试门槛

必须覆盖：

- 功能对照。
- 迁移 Fixture。
- 崩溃与断电注入。
- 零残留快照比较。
- 多客户端并发。
- ZIP 路径穿越和符号链接逃逸。
- 包哈希与更新签名。
- Loopback API 的 Origin / Host / DNS Rebinding。
- 扩展包完整性、调用归属、崩溃隔离和并发上限。
- MCP 无 GUI 运行。
- 关闭 GUI 不影响 MCP 协议。
- 禁用 Discord 后清除 Presence。
- RPC、MCP、CLI 和 Extension Schema 契约快照。

未通过功能对齐、迁移、零残留、并发、安全和扩展生命周期测试时，不得向 v3 用户发布 4.0.0。

## 24. 实施顺序

```text
M-1 只读审计与基线冻结
M0  Workspace、身份、CI 与空骨架
M1  alcomd-core + RPC 握手 + CLI system status
M2  SQLite、Operations、Events、Locks、Recovery
M3  项目与仓库只读垂直切片
M4  VPM Plan / Apply 与包事务
M5  完整 CLI 与核心项目能力
M6  扩展运行时与公开 API
M7  官方 GUI 与 Portable Extension UI
M8  MCP 协议与连接管理
M9  Discord 第一方扩展
M10 TypeScript/Rust SDK 与公共合同硬化
M11 v3 迁移和版本交接
M12 `cargo xtask dist`、全产品安装器、功能对齐、安全、零残留和发行硬化
Post-v4 可选 Loopback API、Python SDK 与 .NET SDK
```

每个里程碑必须独立验收并在完成后停止。

## 25. 最终规则

1. `ALCOMD3E` 是当前用户品牌，`ALCOMD` 是永久产品家族，`alcomd` 是永久技术根。
2. 系统身份永久使用 `com.vrclearn.alcomd`。
3. 持久目录使用 `ALCOMD`，不使用 `ALCOMD3E`。
4. 只有 `alcomd-core` 可以写权威数据库和提交受管项目事务。
5. 所有入口使用同一应用用例层。
6. MCP 协议独立于 GUI。
7. GUI 设置页「客户端」通过 Core 只读展示原生客户端和 AI 客户端的当前连接。
8. Discord 全部功能是第一方扩展。
9. 第一方扩展不得拥有隐藏捷径。
10. v3/VCC 兼容代码不得进入正常运行时。
11. 迁移必须先验证 v4，再删除 v3。
12. 功能完整性必须由清单和自动化测试证明。
13. 未来品牌更名不得要求数据迁移或第三方重新接入。
14. v4 自有内容统一采用 `AGPL-3.0-only`。
15. v3 与 vrc-get 不是 v4 的代码上游，VPM 必须独立实现。
16. ALCOMD 是多组件 Rust 本地应用平台，只有 `alcomd-gui` 是 Tauri 应用。
17. 正式发行必须打包完整产品；Tauri/Tauri Bundler 只能是受控子工具。
18. 扩展进程与页面呈现相互独立。每个 GUI 在主窗口使用自身组件渲染。
