# 原生扩展 v1 实施清单

[实施计划 R2](native-extension-system.md)的合同附件。2026-12-12，项目所有者在当前目标中委托代理直接决策，实施后审查。以下决定按该委托在本地生效。首发 v1 破坏性原位修订，无保留旧合同的要求。R1 所列 D01、D02、D04 至 D09 通过。D03 单独决定通过。C1 至 C6 按下列范围实施。没有对线上重发、真实数据库操作或 Git 写入的决定。

## C1　包、目录和进程

- `.alcomdextension` 使用 ZIP，唯一入口是无 BOM 且键唯一的 UTF-8 `package.json`。保留 schema、api、id、version、displayName、description、localizations、author、license、keywords 和可选条款。清单引用资源 `resources/catalog.json`、页面 `ui/pages.json`、CLI `cli/commands.json` 和 MCP `mcp/tools.json`。资源模板在 `resources/templates/`。无后端只接受非空资源目录、实际声明的资源、清单与许可证，无代码和可调用入口。含程序时 `backend` 指定按需或跟随运行条件及各平台架构在 `bin/<target>/` 下的相对可执行入口及随包依赖。支持 Windows x86_64、Linux x86_64、macOS arm64。拒绝无目标、重复键、名称冲突和路径逃逸。沿用 ZIP 路径规范化及解压预算。只给当前已验证的 Unix 入口增加执行位。
- ZIP 字节摘要、规范化内容树摘要、原始清单摘要分别计算。HTTPS 索引指纹与 ZIP SHA-256、文件身份、来源、版本、实际声明和计划绑定，不将作者文案当作来源证明。预览和目录发现不得启动后端。程序目录不可原位修改，按扩展 ID 与包内容摘要隔开，资料目录按独立标识保存。
- 每账号每扩展一个进程，标准输入输出以 u32 小端长度加 UTF-8 JSON 通信，单帧最多 1 MiB。握手 5 秒，普通应答 30 秒，退出等待 5 秒，按需空闲 30 秒。最多 8 个并发工作请求和 64 个排队请求，控制消息独立处理。耗时工作返回任务标识，结果分页。stderr 只作诊断。握手绑定协议、实例、包摘要和资料路径。页面、调用、进度、取消、报告、退出按请求标识分派。不同实例或修订的旧消息不得入账。等待过程中释放业务锁。
- 程序按需或跟随 Core、GUI、CLI、MCP。扩展进程不保活 Core，已登记的任务与原生任务同等处理。五分钟内第 1、2 次故障延迟 1、5 秒重启，第 3 次隔离并撤下入口与资源，保留启用意图。普通停用可超时终止，维护须协作退出、报告未退出项、支持取消和恢复。严禁未确认退出即复用进程身份或移除文件。

## C2　公开 RPC、客户端与权限名称

| 操作 | 原位修订或新增的方法与字段 |
| --- | --- |
| 查询 | `extensions.list` 和 `extensions.get` 返回已提交身份、展示、来源、版本与摘要、模式、入口、启用意图、故障隔离和运行状态。分页目录带修订。 |
| 安装 | `extensions.inspectSource`、`extensions.planInstall`、`extensions.planInstallFromSource` 冻结来源、目标、摘要、条款、启用意图、资料选择。返回 planId 和 planFingerprint。默认停用。仅已核实的官方 VRChat 无条款纯资源在用途步骤经专属上下文自动安装及启用。 |
| 更新 | `updateReview` 以已冻结版本比对来源、作者、模式、变更页面、CLI、MCP、仓库和模板归档。`extensions.checkUpdate`、`extensions.planUpdate`、`extensions.applyUpdate` 明确指定当前修订和候选来源，保留启用意图。新旧摘要均冻结。排空后原子切换资源和当前版本，提交前旧版可恢复。 |
| 直接安装与更新 | GUI、CLI、MCP 与 SDK 共用 `extensions.install` 和 `extensions.update`。直接提交包路径或在线来源和版本。预览可选。 |
| 提交与启停 | `extensions.applyInstall` 和更新先校验原主体、操作、幂等键和请求指纹，已受理原样取回。新请求复验来源和内容并在受理事务记录操作与回执。`extensions.enable`、`extensions.disable`、隔离重试检查修订，`extensions.planUninstall`、`extensions.applyUninstall` 默认保留资料。换源或不可核实时，选择接续、创建新资料并保留副本或取消。 |
| 页面 | 将单页 `extensions.ui.*` 替换为 `extensions.pages.open/refresh/dispatch/close`，绑定 extensionId、pageId、sessionId 和状态修订，业务动作携带幂等键。路由 `/extensions/:extensionId/ui/:pageId`，覆盖分区、文本、表单、按钮、文件、分页表格、详情、进度和错误。无脚本、网页或新窗口。 |
| 命令及工具 | `extensions.cliCommands.list/invoke`、`mcp.tools.catalog`、`extensions.mcpTools.call` 共享已提交目录，含名称、说明、输入输出结构。主键为完整 ID、种类和局部名称。命令 `alcomd-cli extension commands` 与 `extension run <id> <command>`，MCP 使用 `alcomd_ext_<ID 的 SHA-256 前 20 位>_<局部名>` ，支持列表变化通知。冲突在安装和更新前拒绝。 |
| Unity | 新增通用 `unity.sessions.current`，复用 `unity.read` 和已有会话观察，返回 editorCount 与可空 currentSession，其内为 projectId、startedAtMs。扩展自行连接 Discord。 |
| 日志 | `logs.read` 加关联执行、扩展和来源筛选，新增父执行、实际业务主体、来源、扩展名称及版本和摘要快照，结果含 `unknown`。先决定可见字段再检索、分页、统计和定位。 |

删除 `extensions.permissions.list`、`extensions.setGrant`、`extensions.revokeGrant`，能力 `extensions.permissions.read.v1`、`extensions.permissions.v1`、`extensions.ui.portable.v1`，CLI 的 permissions、grant、revoke，MCP 的 `alcomd_list_extension_permissions`、`alcomd_grant_extension_permission`、`alcomd_revoke_extension_permission`。删除名称 `extensions.read`、`extensions.manage`、`extensions.permissions.manage`、`extensions.ui.use`、`background.run`、`unity.sessions.read`、`local-ipc.connect`。不创建替代权限。删除权限弹窗、授权和激活字段、required/optional 接口、目标授权、工具 uses 及 Host 白名单。保留非扩展业务检查、原始计划和任务主体。

## C3　State1 与恢复

- `extensions` 保留稳定主键、版本引用、启用、隔离、代次和修订，`extension_versions` 保存不可变声明、来源、摘要及历史冲突证据，`extension_data_directories` 单列资料来源、目录和保留状态。保持 `repositories.provider_id`、`visible_repositories` 与 `project_templates.extension_id` 约束。更新按声明键与实际身份差分，稳定项不重建，换源先预览。
- `extension_plans`、`extension_filesystem_journal` 和不可变触发器纳入更新。操作类型增加 `extensions.update` 与 `extensions.invoke`。删除 `extension_grants`、`extension_data_items`、`extension_data_namespaces` 及相关索引、约束。删除 component_digest、ui_protocol、grant_revision、bound_grant_revision、lease_expires_at_ms、lease_cancelled、requested_permissions_json、requested_interfaces_json、授权和租约阶段。`extension_instances` 关联 daemon_epoch、实例、代次及当前摘要，`extension_crashes` 记录故障窗口。
- `extension_entry_calls` 扩展到页面业务动作，删除 permissions_json、effect_kind、core_effect_json。入口按主体、扩展、入口和幂等键去重，绑定请求指纹和包摘要。独立子步骤与纯扩展任务共用每次调用 256 步的上限。单实例允许 64 个独立任务，复用 operations 查询、进度、取消和恢复。独立子步骤按调用、步骤、主体、键、请求摘要记录，受理任务和回执同一事务写入。查询中断结果不重新执行。保留已知成功、未执行与无法证实的外部效果。
- `operation_log_entries` 持久化父子执行及扩展快照，主体沿用 owner。核心执行、核心观察和扩展报告分开。报告按账号、扩展 ID、包摘要与事件号去重，异参拒绝。保留任务和日志历史，不对安装行级联。SDK 提供 activity.start、step、complete、fail、cancel 和 report，不能伪造核心执行。限制正文和速率，拒绝凭据、完整参数与文件内容。仅本机所有者额外可读已核验关联的 MCP 摘要。

## C4　D03 独立决定

通过。原生 IPC 与 STDIO 仍直接连接，MCP 保留共享 `mcp:local` 与 2025-06-18、2026-07-28 两版协议。显式回环 HTTP、HTTPS 所有业务都要通过本机同账号通道取得本次监听的凭据。监听停止失效，拒绝缺失、重复或失效凭据。保留 Host、Origin、代理来源、TLS 和帧限制。凭据不入参数、公共文件和日志。原免凭据回环客户端须调整，不提供降级。

## C5　整体移除与资料边界

移除 `apps/alcomd-extension-host`、WIT、扩展 Wasm 组件、Wasmtime 与对应构建、宿主协议、旧 SDK 样板和失效夹具。保留平台归档、安装完整性、资源登记、签名与维护退出门禁。同步产品六组件、更新器、安装器、xtask、元数据和首发合同检查、SDK、Schema、帮助、三语和 [操作矩阵](M11-client-operation-matrix.md)。旧测试由覆盖对应用户效果与新边界的用例接替。

本次只改空库 DDL 和隔离合成样本。禁止操作真实旧库。既有安装登记、卸载留痕、任务回执、日志、偏好和旧键值资料应原样保全。结构不合规的库按通用校验停止，禁止在运行时代为重建。T18 在隔离环境按准确证据重演。实际处置前必须重新核实对象和摘要并单独授权，无自动迁移。

## C6　独立项目

仅在实施计划列出的三份干净本地检出中修改模板、两款扩展和本地打包测试。仅限两款 0.1.0 的隔离重发演练允许核对指定旧、新摘要，默认仍拒绝同版冲突。演练须验证索引停用、旧快照留存、三件附件一致后才恢复可用，失败不发布。线上标签、发布页、附件和独立仓库提交均无写入授权。
