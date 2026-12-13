# State1 首次发布基线

桌面动作使用现有任务及幂等回执表。任务类型为 `desktop.focusProjectUnity`、`desktop.openProjectDirectory` 和 `desktop.openUnityHubDownload`。Core 在同一事务中复核调用者、登记运行中的任务及 pending 回执，然后请求本机桌面。成功及失败均持久化。Unity 置前任务在发出系统请求后以 `outcome: "requested"` 完成。Core 重启时把仍在等待桌面结果的任务终结为 `desktop_result_unknown`，相同幂等键只读取结果。系统动作受理后无法取消。

`settings.update`、`unity.hub.open` 和 `repositories.exportListFile` 使用现有任务、幂等回执和事件。Core 在发布 Config1、启动 Hub 或写出新文件之前，按调用者、方法、业务参数和幂等键登记运行中的任务。收到结果后，任务终态与返回值在同一事务保存。较大的设置响应在任务日志内按 UTF-8 边界分块保存。重开后，未确认的外部结果标为 `external_write_outcome_unknown`，重复请求不再次执行外部动作。

Core 在新建环境中以单个 SQLite 事务执行 [初始 DDL](../../crates/alcomd-store/src/schema.sql) 并写入 `user_version=1`。结构包含当前项目、Unity 安装、仓库、包、模板、扩展与 MCP 状态，以及任务、幂等、事件和文件系统事务证据。普通 ZIP 任务使用任务与恢复日志，归档文件由 Core 按请求位置读写。

连接存在性由 Core 运行时维护。首发 State1 无客户端登记、凭据、OAuth 或管理申请结构。软件安装定位仍使用产品的安装登记。

## 扩展安装与运行

`extension_plans` 记录安装、更新和卸载计划。每份计划按业务主体归属，固定扩展标识、版本、包内容与归档各自的 SHA-256 摘要、来源、预计修订、原包摘要、新旧资料目录标识、资料选择、启用意图、首次引导标记及计划指纹。更新继承原启用意图。更新和卸载还通过 `previous_version_id` 绑定原安装记录。即使卸载后重装完全相同的包并接续原资料，也须重新预演。计划和已提交版本各自的 `evidence_json` 保存同一份已验证的包证据，最多 16 MiB。展示名称、本地化文案、安装条款、资源、后端、页面、CLI 命令和 MCP 工具均可从该快照读取。

直接安装和更新按主体、方法和幂等键查询原输入摘要，匹配时无需再次读取包。恢复快照与任务在同一事务写入。可选预览和卸载由计划所属主体提交。受理时复核计划和当前登记，在同一事务写入任务与幂等回执并绑定 `apply_operation_id`。已受理的重试可凭原键取回原结果。

`extension_filesystem_journal` 按任务与步骤保存发布、排空、备份、资料删除、状态提交和清理的意图及完成证据。提交安装或更新时向 `extension_versions` 追加版本，`extensions` 通过复合外键关联匹配的标识、版本记录和包摘要。卸载后保留版本证据。同一标识和版本已提交或已受理且尚未完成时，任一摘要不同均拒绝。

`extension_data_directories` 按目录标识独立登记资料。每个扩展至多有一个当前目录。首次安装默认新建，仅同一已核验的远程索引来源可自动接续。其他来源须明确选择复用或新建。新建时保留前一份资料。卸载默认保留，明确清除只删除本次计划绑定的当前资料。

`extensions` 分开记录启用意图、隔离状态、生命周期代次及修订。`extension_instances` 每个扩展至多一行，关联实例标识、Core 运行代次、扩展生命周期代次和包摘要。`extension_crashes` 为每个扩展保留至多 16 条故障记录。纯资源包无需实例。固有仓库和模板按提供者与声明键做差分，未变登记保留标识和顺序。仓库通过 `visible_repositories` 只公开已启用且未隔离的扩展来源，模板使用 `project_templates.registration_sequence` 保持顺序。

## 扩展调用与关联日志

`extension_entry_calls` 按业务主体、扩展标识、入口类型、入口名称和幂等键去重，保留参数指纹、调用与执行标识、版本、包摘要、实例、调用状态和结果。每个受管子步骤以 `extension_entry_steps(call_id, step_id)` 关联方法、参数指纹和独立幂等键。`extension_step_accepted` 和 `extension_step_completed` 随业务回执记录任务与返回值。父调用中断后可分别查询已经受理的任务。

纯扩展任务复用 `operations` 的 `extensions.invoke` 类型。唯一索引 `extension_tasks_instance_task` 绑定 `request_json` 中的实例和任务编号。请求还冻结扩展、包摘要、生命周期代次、Core 启动标识和原执行号。受管入口的子任务与原调用回执在同一事务登记。每次受管调用最多登记 256 个子步骤，包含后端任务和 Core 业务步骤。每个实例最多保留 64 项在途任务。原发起方重试未完成任务可重取编号，已终结的编号不能再次启动。任务归属、查询、取消和事件使用普通操作合同。

扩展提供的百分比进度与终态在 `result_json` 标记 `extension_report`。取消请求进入 `cancelling`，直到后端确认取消或报告实际完成。进程退出或 Core 重启后，未完成任务先记录中断，再以 `failed` 和 `write_outcome_unknown` 收束。结果标注 `core_observation` 和 `unknown`，不得重启或重放任务。维护等待仍须包含扩展安装、更新和卸载。

`operation_log_entries` 记录执行、父执行、根执行、业务主体、已验证调用和扩展快照。来源区分核心执行、核心观察和扩展报告。扩展报告保存事件标识及内容指纹，卸载后仍可核对原调用的版本和摘要。

## 仓库与项目

`repositories.presentation_json` 保存 VPM 索引的可选原始简介和按语言标签登记的名称与简介。
没有展示数据时为 NULL。`repository_package_versions.presentation_json` 继续保存每个软件包版本的展示元数据，
其中可包含按标签登记的名称与简介。标识、来源优先级和安装资格仍使用各自的字段。

`projects.revision` 记录最新的登记修订，`projects.content_revision` 记录最近一次项目内容变更所对应的登记修订。两者从 1 开始。刷新发现项目观察有变化、包事务提交或 Unity 迁移提交时，两者在同一事务推进到新的登记修订。收藏写入只推进登记修订。`package_plans.project_revision` 保存计划绑定的内容修订，成功应用从当前登记修订分配新修订，并保留已提交的收藏。

`package_plans.project_snapshot_fingerprint` 绑定计划依赖的文件快照。Core 在归档准备完成后、替换包之前复核内容修订和依赖快照，覆盖项目身份、Unity 版本、VPM 与 UPM 清单、锁定包目录身份和包清单等。锁定包即使版本未变，修改其 `package.json` 也会令计划失效。普通包安装不扫描与本次计划无关的素材。

Unity 迁移计划在 `project_unity_migration_plans.target_sdk_version` 可空 TEXT 列保存已选定的 SDK；不需要更换 SDK 的计划存 NULL。Core 重启后，读取计划与 Apply 复验都使用该列保存的版本。

## 重开与验证

重开时先检查主文件标识、版本和结构。Core 对照初始 DDL 核实表、索引和触发器，比较时忽略 SQL 空白、注释和未加引号的名称及关键字大小写，保留约束、运算符和字符串值。SQLite 在上述检查通过后进入正常读写和 WAL 恢复。存在未知数据库、无主文件的伴随文件或不受信任目录时拒绝。当前数据库与 Config1 同时预检。空环境初始化时只接受已知且经过验证的安装登记或当前设置。

当前合同验证结构、初始化事务、重开以及不符合现行结构的输入在写入前被拒绝。[结构合同测试](../../crates/alcomd-store/tests/schema_contract.rs) · [M11 实施计划](../../docs/exec-plans/M11-v3-migration-and-zip.md)
