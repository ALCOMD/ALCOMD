# State1 首次发布基线

桌面动作使用现有任务及幂等回执表。任务类型为 `desktop.focusProjectUnity`、`desktop.openProjectDirectory` 和 `desktop.openUnityHubDownload`。Core 在同一事务中复核调用者、登记运行中的任务及 pending 回执，然后请求本机桌面。成功及失败均持久化。Unity 置前任务在发出系统请求后以 `outcome: "requested"` 完成。Core 重启时把仍在等待桌面结果的任务终结为 `desktop_result_unknown`，相同幂等键只读取结果。系统动作受理后无法取消。

`settings.update`、`unity.hub.open` 和 `repositories.exportListFile` 使用现有任务、幂等回执和事件。Core 在发布 Config1、启动 Hub 或写出新文件之前，按调用者、方法、业务参数和幂等键登记运行中的任务。收到结果后，任务终态与返回值在同一事务保存。较大的设置响应在任务日志内按 UTF-8 边界分块保存。重开后，未确认的外部结果标为 `external_write_outcome_unknown`，重复请求不再次执行外部动作。

Core 在新建环境中以单个 SQLite 事务执行 [初始 DDL](../../crates/alcomd-store/src/schema.sql) 并写入 `user_version=1`。结构包含当前项目、Unity 安装、仓库、包、模板、扩展与 MCP 状态，以及任务、幂等、事件和文件系统事务证据。扩展安装身份与留存数据按 ExtensionId 归属，安装计划保存包摘要及来源。普通 ZIP 任务使用任务与恢复日志，归档文件由 Core 按请求位置读写。

`native_client_registrations` 保存原生客户端的自动登记。`registration_id` 是 Core 首次插入时生成的 UUID，`executable_identity` 是 Core 从操作系统验证的可执行文件身份，按 1 至 128 字节的唯一 BLOB 保存。`display_name` 保存首次成功握手声明的名称，须为 1 至 64 个 UTF-8 字节。按同一文件身份并发或重复登记时，Core 在一个事务中取得同一行并保留首次名称。Core 启动时读回登记。文件路径、运行实例和连接状态不保存在此表中。此首发修订保留 `user_version=1`，缺少该表或约束的数据库无法通过下述当前结构核对。

`extension_plans.presentation_json` 固定已验证扩展清单的展示名称、可选简介和按语言登记的文案。
安装事务将同一快照写入 `extensions.presentation_json`，使列表和详情在 Core 重启后仍可直接读取。
两列均为必填的 JSON 对象，最多 32 KiB。恢复安装时复核已提交的快照。

`repositories.presentation_json` 保存 VPM 索引的可选原始简介和按语言标签登记的名称与简介。
没有展示数据时为 NULL。`repository_package_versions.presentation_json` 继续保存每个软件包版本的展示元数据，
其中可包含按标签登记的名称与简介。标识、来源优先级和安装资格仍使用各自的字段。

`projects.revision` 记录最新的登记修订，`projects.content_revision` 记录最近一次项目内容变更所对应的登记修订。两者从 1 开始。刷新发现项目观察有变化、包事务提交或 Unity 迁移提交时，两者在同一事务推进到新的登记修订。收藏写入只推进登记修订。`package_plans.project_revision` 保存计划绑定的内容修订，成功应用从当前登记修订分配新修订，并保留已提交的收藏。

Unity 迁移计划在 `project_unity_migration_plans.target_sdk_version` 可空 TEXT 列保存已选定的 SDK；不需要更换 SDK 的计划存 NULL。Core 重启后，读取计划与 Apply 复验都使用该列保存的版本。

重开时先检查主文件标识、版本和结构。Core 对照初始 DDL 核实表、索引和触发器，比较时忽略 SQL 空白、注释和未加引号的名称及关键字大小写，保留约束、运算符和字符串值。SQLite 在上述检查通过后进入正常读写和 WAL 恢复。存在未知数据库、无主文件的伴随文件或不受信任目录时拒绝。当前数据库与 Config1 同时预检。空环境初始化时只接受已知且经过验证的安装登记或当前设置。

当前合同验证结构、初始化事务、重开以及不符合现行结构的输入在写入前被拒绝。[结构合同测试](../../crates/alcomd-store/tests/schema_contract.rs) · [M11 实施计划](../../docs/exec-plans/M11-v3-migration-and-zip.md)
