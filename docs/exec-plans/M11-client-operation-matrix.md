# 首发业务入口对照

本表按 Core 的生产方法逐行核对。入口名称指用户能在 GUI 发起的操作、可执行的 CLI 子命令或 MCP 公布的工具。GUI 的自动读取和协议握手标明了触发条件。使用 MCP 适配器角色直接调用原生 SDK 能验证 Core 的业务权限，不能据此认定 MCP 用户已有对应工具。[首发清单](../../specs/first-release-contracts.json) · [原生方法目录](../../specs/rpc/native-sdk-v1.methods.json) · [分域验收计划](M11-client-parity.md)

“已提供”表示已从用户入口追到实际调用。“部分可达”标出原生方法与入口在目标、参数、结果或独立调用方式上的具体差异。“已验证”只用于已运行且能对应该入口的用例，证据在单元格内。“缺少入口”是后续交付项。“仅本机交互”和“协议专用”分别记录具体的桌面交互和传输责任。同一方法通过专用适配器调用时保留其名字，以便核对实际请求。

| Core 业务操作 | GUI | CLI | MCP |
|---|---|---|---|
| `clients.connections.list` | 协议专用 · 原生 SDK 的实时连接诊断 | 协议专用 · 原生 SDK 的实时连接诊断 | 仅本机交互 · 原生连接列表由软件接入端查看 |
| `clients.catalog.list` | 已提供 · 设置 → 客户端按客户端展示连接和离线记录 | 已提供 · client list | 仅本机交互 · 客户端目录由本机软件读取 |
| `clients.catalog.declare` | 协议专用 · 安装器和卸载器声明自身存在 | 已提供 · client declare 供安装器调用 | 协议专用 · MCP 从实际客户端请求记录来源 |
| `desktop.focusProjectUnity` | 已提供 · 项目操作聚焦 Core 所在机器上的 Unity 窗口 | 已提供 · desktop focus-project-unity | 已提供 · alcomd_focus_project_unity |
| `desktop.openProjectDirectory` | 已提供 · 项目操作在 Core 的文件管理器中打开目录 | 已提供 · desktop open-project-directory | 已提供 · alcomd_open_project_directory |
| `desktop.openUnityHubDownload` | 已提供 · Unity 设置打开固定的 Hub 下载页 | 已提供 · desktop open-unity-hub-download | 已提供 · alcomd_open_unity_hub_download |
| `mcp.runtime.snapshot` | 协议专用 · 运行时诊断 | 已提供 · mcp runtime | 已提供 · alcomd_get_mcp_runtime_snapshot |
| `mcp.transport.snapshot` | 协议专用 · STDIO、HTTP 和 HTTPS 活动诊断 | 已提供 · mcp transport | 已提供 · alcomd_get_mcp_transport_snapshot |
| `backups.create` | 已提供 · 项目备份对话框选择目的地及覆盖项，确认创建 | 已提供 · backup create | 已提供 · alcomd_create_backup；项目修订、可选目的地和备份选项 |
| `backups.createDefaults` | 已提供 · 打开项目备份对话框时从 Core 读取建议文件名、父目录和默认选项 | 仅本机交互 · 原生 SDK 提供只读预填，backup create 可直接采用 Core 默认值 | 仅本机交互 · alcomd_create_backup 可直接采用 Core 默认值 |
| `backups.restore` | 已提供 · 项目列表「恢复备份」选择 ZIP、名称或目的地 | 已提供 · backup restore | 已提供 · alcomd_restore_backup；确认源 ZIP 及恢复目标 |
| `backups.restoreDefaults` | 已提供 · 选择 ZIP 后由 Core 返回建议名称和父目录 | 仅本机交互 · 原生 SDK 可读取，backup restore 可直接采用 Core 默认值 | 仅本机交互 · alcomd_restore_backup 可直接采用 Core 默认值 |
| `events.list` | 已提供 · 任务页查看历史事件，按上一页的末序号续读 | 已提供 · events list | 已提供 · alcomd_list_events |
| `events.subscribe` | 已提供 · 应用连接到 Core 后订阅任务和资源变化，按会话游标续接 | 已提供 · events subscribe 等待一个通知 | 已提供 · alcomd_subscribe_events 最多等待十秒，在 HTTP 请求期限内返回。CLI 和 MCP 使用返回的游标续接 |
| `extensions.install` | 已提供 · 直接安装 | 已提供 · `extension install` | 已提供 · `alcomd_install_extension` |
| `extensions.update` | 已提供 · 直接更新 | 已提供 · `extension update` | 已提供 · `alcomd_update_extension` |
| `extensions.applyInstall` | 已提供 · 提交预览 | 已提供 · `extension apply-install` | 已提供 · `alcomd_apply_extension_install` |
| `extensions.applyUninstall` | 已提供 · 确认卸载与资料选择 | 已提供 · `extension apply-uninstall` | 已提供 · `alcomd_apply_extension_uninstall` |
| `extensions.applyUpdate` | 已提供 · 提交预览 | 已提供 · `extension apply-update` | 已提供 · `alcomd_apply_extension_update` |
| `extensions.checkUpdate` | 已提供 · 检查在线来源的版本 | 已提供 · `extension check-update` | 已提供 · `alcomd_check_extension_update` |
| `extensions.cliCommands.invoke` | 协议专用 · GUI 使用独立页面 | 已提供 · `extension run` | 协议专用 · MCP 使用独立工具 |
| `extensions.cliCommands.list` | 协议专用 · GUI 使用独立页面 | 已提供 · `extension commands` | 协议专用 · MCP 使用独立工具 |
| `extensions.disable` | 已提供 · 停用并撤下入口 | 已提供 · `extension disable` | 已提供 · `alcomd_disable_extension` |
| `extensions.enable` | 已提供 · 启用或重试隔离的程序 | 已提供 · `extension enable` | 已提供 · `alcomd_enable_extension` |
| `extensions.get` | 已提供 · 查看已安装扩展详情 | 已提供 · `extension get` | 已提供 · `alcomd_get_extension` |
| `extensions.inspectSource` | 已提供 · 查看在线版本 | 已提供 · `extension inspect-source` | 已提供 · `alcomd_inspect_extension_source` |
| `extensions.list` | 已提供 · 打开扩展工作区 | 已提供 · `extension list` | 已提供 · `alcomd_list_extensions` |
| `extensions.pages.close` | 已提供 · 释放原连接的页面 | 协议专用 · 命令通过独立声明调用 | 协议专用 · 工具通过独立声明调用 |
| `extensions.pages.dispatch` | 已提供 · 提交操作和当前修订 | 协议专用 · 命令通过独立声明调用 | 协议专用 · 工具通过独立声明调用 |
| `extensions.pages.open` | 已提供 · 按扩展和页面标识打开会话 | 协议专用 · 命令通过独立声明调用 | 协议专用 · 工具通过独立声明调用 |
| `extensions.pages.refresh` | 已提供 · 刷新当前页面 | 协议专用 · 命令通过独立声明调用 | 协议专用 · 工具通过独立声明调用 |
| `extensions.planInstallFromSource` | 已提供 · 预览在线包 | 已提供 · `extension plan-install-from-source` | 已提供 · `alcomd_plan_extension_install_from_source` |
| `extensions.planInstall` | 已提供 · 预览本地包 | 已提供 · `extension plan-install` | 已提供 · `alcomd_plan_extension_install` |
| `extensions.planUninstall` | 已提供 · 选择保留或清除当前资料 | 已提供 · `extension plan-uninstall` | 已提供 · `alcomd_plan_extension_uninstall` |
| `extensions.planUpdate` | 已提供 · 预览新版本及摘要 | 已提供 · `extension plan-update` | 已提供 · `alcomd_plan_extension_update` |
| `import.apply` | 已提供 · 设置页选择性导入 | 已提供 · `import apply` | 已提供 · `alcomd_apply_import` |
| `productUpdate.cancel` | 已提供 · 关于页 | 已提供 · `product-update cancel` | 已提供 · `alcomd_cancel_product_update` |
| `productUpdate.check` | 已提供 · 关于页 | 已提供 · `product-update check` | 已提供 · `alcomd_check_product_update` |
| `productUpdate.download` | 已提供 · 关于页 | 已提供 · `product-update download` | 已提供 · `alcomd_download_product_update` |
| `productUpdate.install` | 已提供 · 关于页 | 已提供 · `product-update install` | 已提供 · `alcomd_install_product_update` |
| `productUpdate.status` | 已提供 · 关于页 | 已提供 · `product-update status` | 已提供 · `alcomd_get_product_update_status` |
| `import.preview` | 已提供 · 设置页选择性导入 | 已提供 · `import preview` | 已提供 · `alcomd_preview_import` |
| `logs.read` | 已提供 · 日志页筛选、续页和展开已保存的预演详情 | 已提供 · logs read，返回相同行的预演详情 | 已提供 · alcomd_read_logs，返回相同行的预演详情 |
| `operations.cancel` | 已提供 · 任务详情确认取消 | 已提供 · operation cancel | 已提供 · alcomd_cancel_operation |
| `operations.get` | 已提供 · 打开任务、查看进度和终态 | 已提供 · operation get 和 operation follow 按同一任务 ID 查询 | 已提供 · alcomd_get_operation |
| `operations.list` | 已提供 · 任务列表及活动任务指示器读取分页 | 已提供 · operation list | 已提供 · alcomd_list_operations |
| `packages.applyPlan` | 已提供 · 软件包审阅窗口提交当前预演所得计划 | 已提供 · package apply-plan；或各预演命令确认后提交 | 已提供 · alcomd_apply_package_changes；确认原计划并提交幂等键 |
| `packages.planBulk` | 已提供 · 自定义软件包计划可组合多个有序意图 | 已提供 · package bulk | 已提供 · alcomd_plan_package_changes；使用 bulk 意图，经 mcp.packages.plan |
| `packages.planDowngrade` | 已提供 · 软件包版本菜单选择较低版本，可确认精确 Unity 例外 | 已提供 · package downgrade | 已提供 · alcomd_plan_package_changes；降级意图，经 mcp.packages.plan |
| `packages.planInstall` | 已提供 · 软件包表采用 Core 推荐；自定义计划可指定范围、来源及预发布策略 | 已提供 · package install；省略版本走 Core，可显式传范围、来源或精确例外 | 已提供 · alcomd_plan_package_install 或 alcomd_plan_package_changes；缺省版本由 Core 选择 |
| `packages.planReinstall` | 已提供 · 软件包行菜单重装选中包；工作区菜单可全部重装 | 已提供 · package reinstall | 已提供 · alcomd_plan_package_reinstall 或 alcomd_plan_package_changes；按锁定包重装 |
| `packages.planRemove` | 已提供 · 软件包行的移除动作预演连带变更 | 已提供 · package remove | 已提供 · alcomd_plan_package_remove；通用 changes 工具也接受移除意图 |
| `packages.planResolve` | 已提供 · 软件包菜单或自定义计划，后者支持本次解析的显式策略 | 已提供 · package resolve | 已提供 · alcomd_plan_package_changes；解析意图，经 mcp.packages.plan |
| `packages.planUpgrade` | 已提供 · 软件包表采用 Core 推荐；自定义计划可指定范围、来源及预发布策略 | 已提供 · package upgrade；省略版本走 Core，可显式传范围、来源或精确例外 | 已提供 · alcomd_plan_package_changes；升级意图可省略版本 |
| `packages.getProjectInventory` | 已提供 · 项目详情打开软件包清单 | 已提供 · package inventory；支持项目修订及分页 | 已提供 · alcomd_get_project_package_inventory；直接读取项目清单 |
| `packages.queryProjectCandidates` | 已提供 · 项目包表、版本和来源选择器按当前项目快照查询 | 已提供 · package candidates；项目、修订与候选视图 | 已提供 · alcomd_query_project_candidates 接受原生候选视图及分页。alcomd_search_packages、alcomd_get_package 和 alcomd_list_package_sources 提供搜索、详情和来源视图 |
| `packages.userPackages.register` | 已提供 · 资源页的用户包列表选择本地目录登记 | 已提供 · package user-package register | 已提供 · alcomd_register_user_package |
| `packages.userPackages.get` | 已提供 · 用户包详情查询选定来源 | 已提供 · package user-package get | 已提供 · alcomd_get_user_package |
| `packages.userPackages.list` | 已提供 · 资源页读取本地用户包清单 | 已提供 · package user-package list | 已提供 · alcomd_list_user_packages |
| `packages.userPackages.refresh` | 已提供 · 用户包详情重新读取目录 | 已提供 · package user-package refresh | 已提供 · alcomd_refresh_user_package |
| `packages.userPackages.unregister` | 已提供 · 用户包详情移除登记 | 已提供 · package user-package unregister | 已提供 · alcomd_unregister_user_package |
| `projectTemplates.edit` | 已提供 · 模板详情编辑并确认保存 | 已提供 · template edit | 已提供 · alcomd_edit_project_template |
| `projectTemplates.export` | 已提供 · 模板详情选择输出位置后导出 | 已提供 · template export | 已提供 · alcomd_export_project_template |
| `projectTemplates.get` | 已提供 · 模板详情读取定义与附件 | 已提供 · template get | 已提供 · alcomd_get_project_template |
| `projectTemplates.list` | 已提供 · 模板工作区和创建项目对话框列出可用模板 | 已提供 · template list | 已提供 · alcomd_list_project_templates |
| `projectTemplates.remove` | 已提供 · 模板工作区确认移除所选模板 | 已提供 · template remove | 已提供 · alcomd_remove_project_template |
| `projectTemplates.save` | 已提供 · 模板工作区创建并保存用户模板 | 已提供 · template save | 已提供 · alcomd_save_project_template |
| `projects.applyCopy` | 已提供 · 复制对话框确认原计划 | 已提供 · project apply-copy；或 project copy 确认后提交 | 已提供 · alcomd_apply_project_copy；确认原计划 |
| `projects.applyDeleteDirectory` | 已提供 · 项目目录删除对话框确认原计划 | 已提供 · project apply-delete-directory；或 project delete-directory 确认后提交 | 已提供 · alcomd_apply_project_delete_directory |
| `projects.applyUnityMigration` | 已提供 · 确认迁移对话框中已审阅的计划 | 已提供 · project apply-unity-migration；或 project migrate-unity 确认后提交 | 已提供 · alcomd_apply_project_unity_migration |
| `projects.create` | 已提供 · 项目列表打开创建对话框，选择模板、Unity 版本和目录 | 已提供 · project create | 已提供 · alcomd_create_project；同一原生方法绑定用户选择的默认目录或绝对目录 |
| `projects.get` | 已提供 · 从项目列表进入项目详情 | 已提供 · project get | 已提供 · alcomd_get_project；读取完整项目快照 |
| `projects.initializeVpm` | 已提供 · 缺少 VPM 清单的项目使用「迁移」按钮 | 已提供 · project initialize-vpm | 已提供 · alcomd_initialize_project_vpm |
| `projects.list` | 已提供 · 项目列表或网格，支持筛选、排序和加载余页 | 已提供 · project list；筛选、排序、视图序号和游标 | 已提供 · alcomd_list_projects；筛选、排序、视图序号和原游标 |
| `projects.planCopy` | 已提供 · 项目操作菜单输入副本目录并预演 | 已提供 · project copy --dry-run | 已提供 · alcomd_plan_project_copy；同一原生方法绑定副本目标 |
| `projects.planDeleteDirectory` | 已提供 · 项目操作菜单选择删除目录并预演 | 已提供 · project delete-directory --dry-run | 已提供 · alcomd_plan_project_delete_directory |
| `projects.planUnityMigration` | 已提供 · 项目选择另一 Unity 安装，预演迁移 | 已提供 · project migrate-unity --dry-run | 已提供 · alcomd_plan_project_unity_migration |
| `projects.refreshAll` | 已提供 · 项目页工具栏 → 刷新全部项目 | 已提供 · project refresh-all | 已提供 · alcomd_refresh_all_projects |
| `projects.register` | 已提供 · 项目列表选择现有目录登记 | 已提供 · project register | 已提供 · alcomd_register_project；返回原登记快照 |
| `projects.setFavorite` | 已提供 · 项目行或卡片的收藏按钮 | 已提供 · project set-favorite | 已提供 · alcomd_set_project_favorite |
| `projects.unregister` | 已提供 · 项目操作菜单从列表移除登记 | 已提供 · project unregister | 已提供 · alcomd_unregister_project |
| `repositories.listImport.cancel` | 已提供 · 导入对话框按导入键停止后续登记 | 已提供 · repository cancel-list-import | 已提供 · alcomd_cancel_repository_import |
| `repositories.exportListFile` | 已提供 · 导出对话框确认预览、格式和目标文件 | 已提供 · repository export-list-file，交互确认或传入 --yes | 已提供 · alcomd_export_repository_file |
| `repositories.get` | 已提供 · 打开仓库详情 | 已提供 · repository get | 已提供 · alcomd_get_repository |
| `repositories.listImport.apply` | 已提供 · 确认已解析的仓库预览后提交预览 ID | 已提供 · repository apply-list-import | 已提供 · alcomd_apply_repository_import |
| `repositories.inspect` | 已提供 · 添加对话框检查本地或远程来源，可指定请求头 | 已提供 · repository inspect | 已提供 · alcomd_inspect_repository |
| `repositories.listImport.inspect` | 已提供 · 选择仓库文件，查看逐行结果 | 已提供 · repository inspect-list-import | 已提供 · alcomd_inspect_repository_import |
| `repositories.list` | 已提供 · 资源页按 Core 顺序列出仓库 | 已提供 · repository list | 已提供 · alcomd_list_repositories |
| `repositories.move` | 已提供 · 仓库列表按顺序指纹移动选中仓库 | 已提供 · repository move | 已提供 · alcomd_move_repository |
| `repositories.listPackages` | 已提供 · 仓库详情查看完整的包版本分页 | 已提供 · repository packages | 已提供 · alcomd_list_repository_packages |
| `repositories.previewListExport` | 已提供 · 导出对话框预览选定格式 | 已提供 · repository preview-list-export | 已提供 · alcomd_preview_repository_export |
| `repositories.listImport.preview` | 已提供 · 下载并冻结短期预览，原请求和键可恢复 | 已提供 · repository preview-list-import | 已提供 · alcomd_preview_repository_import |
| `repositories.listImport.listPackages` | 已提供 · 展开预览条目后只读翻页 | 已提供 · repository list-import-packages | 已提供 · alcomd_list_repository_import_packages |
| `repositories.refresh` | 已提供 · 仓库详情刷新原目标 | 已提供 · repository refresh | 已提供 · alcomd_refresh_repository |
| `repositories.refreshAll` | 已提供 · 资源页刷新全部仓库 | 已提供 · repository refresh-all | 已提供 · alcomd_refresh_all_repositories |
| `repositories.register` | 已提供 · 确认同一调用者检查过的预览 ID | 已提供 · repository register | 已提供 · alcomd_register_repository |
| `repositories.setCredentials` | 已提供 · 仓库详情修改或清除请求凭据 | 已提供 · repository set-credentials | 已提供 · alcomd_set_repository_credentials |
| `repositories.setDisplayName` | 已提供 · 仓库详情修改显示名称 | 已提供 · repository set-display-name | 已提供 · alcomd_set_repository_display_name |
| `repositories.unregister` | 已提供 · 仓库详情确认移除目标和修订 | 已提供 · repository unregister | 已提供 · alcomd_unregister_repository |
| `settings.get` | 已提供 · 设置页读取快照和修订 | 已提供 · settings get | 已提供 · alcomd_get_settings |
| `settings.update` | 已提供 · 设置页按修订保存用户更改的字段 | 已提供 · settings update | 已提供 · alcomd_update_settings |
| `state.check` | 已提供 · 任务页发起 Core 检查并转到已受理的任务 | 已提供 · state check | 已提供 · alcomd_check_state |
| `system.status` | 已提供 · 建立连接或重新连接时读取 Core 状态和已协商能力 | 已提供 · system status | 已提供 · alcomd_get_system_status |
| `unity.hub.open` | 已提供 · Unity 设置启动已确认路径的 Hub | 已提供 · unity hub-open | 已提供 · alcomd_open_unity_hub |
| `unity.installations.get` | 已提供 · Unity 设置查看选定安装详情 | 已提供 · unity get | 已提供 · alcomd_get_unity_installation |
| `unity.sessions.current` | 已提供 · Discord 扩展显示当前会话 | 协议专用 · 通过原生客户端查询 | 协议专用 · 通过扩展后端查询 |
| `unity.installations.list` | 已提供 · Unity 设置读取安装，创建项目时读取可选版本 | 已提供 · unity list | 已提供 · alcomd_list_unity_installations |
| `unity.installations.refresh` | 已提供 · Unity 设置发现编辑器 | 已提供 · unity refresh | 已提供 · alcomd_refresh_unity_installations |
| `unity.installations.register` | 已提供 · Unity 设置指定编辑器路径登记 | 已提供 · unity register | 已提供 · alcomd_register_unity_installation |
| `unity.installations.remove` | 已提供 · Unity 设置确认移除已选安装 | 已提供 · unity remove | 已提供 · alcomd_remove_unity_installation |
| `unity.launch` | 已提供 · 项目列表及详情选择编辑器启动项目 | 已提供 · unity launch | 已提供 · alcomd_launch_unity |
| `unity.getLaunchOptions` | 已提供 · 项目启动与迁移前读取匹配项、可选版本 | 已提供 · unity launch-options | 已提供 · alcomd_get_unity_launch_options |
| `unity.projectLaunchConfig.clear` | 已提供 · 项目启动参数对话框清除覆盖 | 已提供 · unity project-launch-config-clear | 已提供 · alcomd_clear_project_launch_config |
| `unity.projectLaunchConfig.get` | 已提供 · 项目详情与启动参数对话框读取生效值 | 已提供 · unity project-launch-config-get | 已提供 · alcomd_get_project_launch_config |
| `unity.projectLaunchConfig.set` | 已提供 · 项目启动参数对话框保存覆盖 | 已提供 · unity project-launch-config-set | 已提供 · alcomd_set_project_launch_config |
| `unity.getWriterState` | 已提供 · 项目详情读取 Unity 写入状态 | 已提供 · unity writer-state | 已提供 · alcomd_get_unity_writer_state |

## 本机交互

| 桌面操作 | GUI | CLI | MCP |
|---|---|---|---|
| 删除当前用户的本地应用数据 | 已提供 · 设置 → 常规 → 应用维护，确认后删除并重启 | 已提供 · `system clear-local-data --yes`，离线执行 | 仅本机交互 · 不暴露远程删除工具 |
| 原生文件和文件夹选择器 | 仅本机交互 · 系统对话框接收当前桌面用户选取的路径 | 协议专用 · 在有相应业务命令时用路径参数指定目标 | 协议专用 · 在有相应工具时用路径或目录目标字段指定 |
| 聚焦本机 Unity 窗口 | 已提供 · 从项目操作定位本机已观察到的 Editor 窗口 | 已提供 · desktop focus-project-unity | 已提供 · alcomd_focus_project_unity |

有可用桌面时，启动 Unity Hub、打开目录或聚焦窗口可以由客户端向桌面宿主请求。文件选择器本身依赖当前桌面会话。业务操作接收目标后仍由 Core 校验。扩展界面的打开、事件分派和刷新依赖会话快照，扩展的命令或工具另按扩展声明和授权交付。

## 连接和 MCP 适配方法

| 服务方法 | GUI | CLI | MCP |
|---|---|---|---|
| `extensions.mcpTools.call` | 协议专用 · GUI 的扩展页面走 UI 分派，MCP 工具调用属于工具传输 | 协议专用 · CLI 没有 MCP 工具传输会话 | 协议专用 · tools/call 分派已公布的扩展工具，Core 复核已提交声明和调用回执 |
| `mcp.packages.plan` | 协议专用 · 项目包表走原生 packages.plan*，无需 MCP 工具投影 | 协议专用 · package 命令走原生计划方法 | 协议专用 · 安装、重装及通用计划工具将工具意图转成 mcp.packages.plan |
| `mcp.packages.query` | 协议专用 · 项目包表走 queryProjectCandidates，不使用工具分页投影 | 协议专用 · 此适配器服务 MCP 工具；CLI 的项目候选入口见主表 | 协议专用 · alcomd_search_packages、alcomd_get_package 和 alcomd_list_package_sources 调用同一目录查询 |
| `mcp.tools.catalog` | 协议专用 · GUI 查看管理运行快照，工具发现属于 MCP 传输 | 协议专用 · CLI 没有工具目录协商流程 | 协议专用 · MCP tools/list、扩展工具发现和目录变更订阅读取 Core 目录 |
| `mcp.transport.report` | 协议专用 · GUI 观察快照，本身不持有 MCP 传输观测证据 | 协议专用 · CLI 不产生该传输观测 | 协议专用 · MCP 传输报告实际连接和请求状态 |
| `system.hello` | 协议专用 · Tauri 客户端连接 Core 时自动协商 | 协议专用 · 命令建立 Core 连接时自动协商 | 协议专用 · MCP 服务建立 Core 连接时自动协商；与 MCP 客户端的 initialize 不同 |

## 对照请求与复验入口

下列测试文件是复验入口。单测或浏览器夹具能观察字段是否省略、按钮能否发出请求，以及界面如何处理重试。核实持久化写入次数、任务终态和撤销还需运行真实 Core 场景。历史运行记录只覆盖记录中列出的候选和用例。

| 方法范围 | 调用约束与可复核证据 |
|---|---|
| 原生方法、CLI 与 MCP 目录 | 对照目标、请求和响应类型，核实命令的实际分派及工具的实际处理器。CLI 的 completion 只生成 shell 补全，MCP 没有任意原生方法透传。[原生合同](../../specs/rpc/native-sdk-v1.methods.json) · [CLI 命令目录](../../specs/cli/command-catalog-v1.json) · [CLI 分派](../../apps/alcomd/src/main.rs) · [MCP 工具目录与处理](../../apps/alcomd/src/tools.rs) |
| GUI 页面和桌面适配 | 从路由、控件或自动订阅定位业务请求，并沿 TypeScript 客户端追到 Tauri。仅有客户端方法定义、能力标识、通知名称或测试桩不能证明用户可发起请求。[主页面](../../apps/alcomd-gui/src/CorePages.tsx) · [操作对话框](../../apps/alcomd-gui/src/CoreActions.tsx) · [客户端](../../apps/alcomd-gui/src/rpc.ts) · [Tauri 分派](../../apps/alcomd-gui/src-tauri/src/lib.rs) |
| 项目、计划与任务 | 核对项目修订、路径、planId、确认、幂等键、任务归属和终态。CLI 的一体化操作可在展示预演后交互确认，按 ID 提交须通过 `--yes` 确认已审阅。GUI 与 MCP 的 Apply 都需回到已审阅计划。任务与普通项目清单的游标不可混用。[CLI 分派与确认](../../apps/alcomd/src/main.rs) · [GUI 项目流程](../../apps/alcomd-gui/src/CorePages.tsx) · [MCP 项目工作流](../../apps/alcomd/src/tools/workflows.rs) · [MCP 项目工具测试](../../apps/alcomd/tests/support/project_workflows_flow.rs) · [GUI 任务回归](../../apps/alcomd-gui/tests/browser/m7-operation-follow.spec.ts) |
| 软件包 | 单包及批量默认安装、升级时省略版本；显式范围、来源、精确版本及 Unity 例外逐项对照。Apply 复核计划原项目、修订、可见候选及调用者。[GUI 请求构造](../../apps/alcomd-gui/src/CoreActions.tsx) · [GUI 版本与来源选择](../../apps/alcomd-gui/tests/browser/m7-package-candidates.spec.ts) · [MCP 包投影](../../apps/alcomd/src/tools/packages.rs) · [MCP 包测试](../../apps/alcomd/tests/support/package_catalog_flow.rs) · [真实包 RPC](../../crates/alcomd-testing/tests/m4_package_rpc.rs) |
| 仓库、设置与同步 | 仓库清单保持自身分页、排序与完整收录范围。更新设置时对照部分字段、显式 false、预期修订和关闭预发布可见性后的偏好复位。仓库登记重试绑定调用者、原来源和原键。[GUI 仓库文件导入导出](../../apps/alcomd-gui/src/RepositoryListDialog.tsx) · [MCP 仓库适配](../../apps/alcomd/src/tools/operations.rs) · [跨客户端仓库 RPC](../../crates/alcomd-testing/tests/m7_repository_list_rpc.rs) · [GUI 设置回归](../../apps/alcomd-gui/tests/browser/m7-settings-autosave.spec.ts) · [CLI 真实 IPC](../../apps/alcomd/tests/m1_cli.rs) |
| 模板、备份与 Unity | 对照模板 ID、ZIP 目标、明确覆盖的选项、启动参数及原修订。GUI 文件选择和 CLI/MCP 路径输入最终指向同一个 Core 目标。[GUI 创建与恢复](../../apps/alcomd-gui/src/ProjectCreationDialogs.tsx) · [GUI 模板工作区](../../apps/alcomd-gui/src/ProjectTemplatesWorkspace.tsx) · [备份用例](../../apps/alcomd-gui/tests/browser/m7-project-backup-defaults.spec.ts) · [MCP 模板测试](../../apps/alcomd/tests/support/project_assets_flow.rs) · [真实 Unity RPC](../../crates/alcomd-testing/tests/m5_unity_rpc.rs) |
| 日志、事件与 GUI 扩展 | 日志、资源变化和调用者任务分别观察。计划详情来自预演提交时的日志，检查展开同一行并读取当时保存的细节。另核对订阅续接、会话 ID、页面修订、动作幂等键和跨连接重开。适配器未接入的按钮不能通过调用测试桩代替。[GUI 事件消费](../../apps/alcomd-gui/src/core-events.ts) · [日志页面](../../apps/alcomd-gui/src/OperationLogsRoute.tsx) · [GUI 页面分派](../../apps/alcomd-gui/src/App.tsx) · [会话交互测试](../../apps/alcomd-gui/tests/browser/m7-extension-pages.spec.ts) |
| 连接与观察服务 | Core 原生 IPC、MCP 三种传输、连接生命周期及扩展只读观察见[直连验收计划](direct-connections.md)。 |

MCP 接入由 `alcomd mcp stdio`、`alcomd mcp serve`、`alcomd mcp serve-https` 和 `alcomd mcp connect` 提供。
