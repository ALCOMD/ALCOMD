# ALCOMD MCP Toolset v1

状态见[直连合同](../../docs/exec-plans/direct-connections.md)。
MCP 接入版本为 `2026-07-28` 和 `2025-06-18`。两者共用同一业务工具合同。

正式输入输出、错误枚举和 annotations 见各工具的 Schema。STDIO 直接接受 MCP 请求，回环 HTTP／HTTPS 逐请求校验同账号凭据。工具参数及业务确认按现行合同校验。

## 架构

`alcomd mcp` 只做协议映射：

```text
MCP request
    -> input validation and client identity
    -> ALCOMD RPC
    -> alcomd application use case
    -> result / OperationId
```

## 当前规范约束

实现不得照搬旧版：

- 不依赖协议级 session。
- 不发送或要求 `Mcp-Session-Id`。
- 不使用旧 `initialize` / `notifications/initialized` 生命周期。
- 每个请求按规范携带协议版本与客户端能力。
- 支持 `server/discover`。
- HTTP 订阅与请求内通知按规范处理。

## 命名

工具前缀：

```text
alcomd_
```

不保留 `alcomd3_*` 运行时别名。

首个卸载切片的六个工具：

```text
alcomd_list_projects
alcomd_get_project
alcomd_plan_package_remove
alcomd_apply_package_changes
alcomd_get_operation
alcomd_cancel_operation
```

项目查询展示当前授权的登记快照，Plan 重读当前文件。卸载使用本 Principal 的原 remove Plan，Apply 要求显式 `confirm=true`。返回 Operation 表示 Core 已接受计划，业务结果由任务终态给出。包目录、安装及重装的后续接入见下方。

## 项目与用户包

项目刷新、收藏、移出列表、目录删除、Unity 迁移、项目候选查询和用户包登记管理均使用具名工具。登记现有项目时，Core 校验指定的 Unity 工程根目录。每项工具的 `x-alcomd-method` 指向同一原生 Core 用例。项目列表接受排序和搜索视图，续页透传原游标和 `view_sequence`。项目和任务列表只在尚有下一页时返回 `next_cursor`。目录删除与 Unity 迁移先生成计划，确认后以原 `plan_id` 应用。写操作的回执未知时，保留首次提交的参数和幂等键。[工具及字段定义](project-catalog-v1.schema.json)

项目候选工具返回 Core 生成的推荐、来源、批量操作与快照。用户包工具使用共享 MCP 业务身份管理同一本机目录。确认登记或移除时，区分注册记录和磁盘上的包目录。更改原生字段后运行 `python scripts/generate-project-tool-schemas.py`。`--check` 检查已发布的工具定义。

## 长任务

核心权威状态为 ALCOMD Operation。`alcomd_get_operation` 需要 `operations.read`，`alcomd_cancel_operation` 需要 `operations.cancel`。两项按真实调用者读取或取消自身任务，使用 Core 的生命周期和修订规则。任务视图包含 Core 实际提供的进度、结果和稳定错误字段。包变更、状态检查、项目复制、模板和备份等类型按各自合同返回结果。4.0.0 不采用或广告 MCP Tasks。协议请求取消及 STDIO EOF 只结束当前请求，只有显式 `alcomd_cancel_operation` 请求 Core 合作式业务取消。

`alcomd_list_operations` 和 `alcomd_get_operation` 默认给出任务摘要。用 `progress.overall_percent` 呈现整体进度，缺省时不估算百分比。总量未知时仍可读取 completed 与 unit。progress.waiting_for 可为 file_inventory、resource_lock、unity 或 extension_backend。清点文件时展示条目数，其他等待隐藏上一阶段的计数。读取单条任务时设置 `include_progress_items: true` 可取得逐包 `items` 或扩展子项 `children`。区分生命周期 revision 和独立的 progress.revision，取消只能使用生命周期 revision。批量处理保持原有业务结果，执行中可从同一主体的任务列表查询。普通同步命令的内部回执不出现在任务列表中。

`alcomd_list_operations` 使用同一读取权限和任务视图，接受 `limit`、`cursor` 和 `active_only`，返回当前调用者的任务分页及活动数。

`alcomd_read_logs` 使用既有 `operations.read` 与日志归属校验。对应计划行的 `details` 可包含当时保存的业务细节，仅提供经过筛选的内容。[日志 RPC](../rpc/alcomd-rpc-v1.md#m7-单页业务日志2026-11-06所有者已批准实施)

## 包目录、安装与重装

获批的增量工具见[工具 Schema](package-catalog-plan-v1.schema.json)与 [Core RPC Schema](../rpc/m8-mcp-packages-v1.schema.json)。目录按当前 `repositories.read`、`packages.read` 展示可访问的包和来源，可选项目上下文另需 `projects.read`。`alcomd_search_packages` 可浏览全局包或按仓库筛选，`alcomd_get_package` 可查版本详情，`alcomd_list_package_sources` 提供选源所需的稳定 ID 和可用状态。受保护来源当前无需向客户端透露设置或凭据。

`alcomd_plan_package_install` 和通用安装、升级意图均建议省略 `version_selector`，由 Core 推荐兼容版本。调用者也可指定精确版本或范围生成真实 Plan，`alcomd_plan_package_reinstall` 保持已安装的锁定版本。两项均需项目、仓库、包读取能力。`alcomd_apply_package_changes` 使用相同读取能力、`packages.manage`、原 Plan、显式确认和既有幂等规则。来源和版本均由 Core 冻结、重新核对，输出使用稳定来源 ID 和名称。

`alcomd_plan_package_changes` 复用相同项目与修订输入，支持安装、升级、降级、卸载、重新解析、选定包或全部重装，以及最多 256 项的批量意图。可在安装或升级中指定版本范围及预发布策略。精确安装、升级或降级可明确选择 Unity 兼容性例外，Core 在 Plan 中列出风险并沿用原确认规则。

包计划和带项目上下文的包目录查询使用项目详情的 `content_revision`。包计划与候选查询使用 `expected_content_revision`。Apply 提交计划 ID、幂等键和客户端确认，Core 重新校验原计划保存的内容修订。`alcomd_set_project_favorite` 使用项目详情的登记 `revision`。

MCP、GUI 与 CLI 复用 Core 的已登记来源、可见性、解析与归档校验。获得所需业务权限的 MCP 客户端可使用已登记的公开或认证仓库、带查询参数的来源、本地仓库和用户包。Core 在原有范围内处理仓库凭据与下载头，MCP 响应只给安全的来源标识和普通文档链接。MCP 目录在协商 `mcp.packages.catalog-plan.v1` 后按实时权限展示这些工具。

## 仓库管理

仓库工具使用与 GUI 和 CLI 相同的 `repositories.*` 方法及分页游标。检查来源后，Core 返回仓库快照和绑定到调用者与凭据的预览 ID。登记时确认该 ID，Core 重新核对来源和内容。来源变动须重新检查。登记、刷新和移除均使用原幂等键重试。固有条目遵守提供者的移除规则，允许与同源的用户附加条目共存。身份认证请求头仅在检查时提供。导出配置时先读取预览，再向 `alcomd_export_repository_file` 传入 `destination_file` 绝对路径、相同范围与指纹、幂等键及 `confirm: true`。文件可能包含明文凭据。传入 `confirm: false` 时，Core 返回 `confirmation_required`。[工具合同](operations-v1.schema.json)

导入仓库文件时，先用 `alcomd_inspect_repository_import` 查看 Core 所在机器上的文件清单，然后用 `alcomd_preview_repository_import` 下载并解析仓库。准备阶段接收文件路径、`expected_fingerprint` 和 `idempotency_key`，可传 `overwrite_existing: false` 保留已有配置。返回值包含 `preview_id`、逐行仓库、包摘要和错误信息。重试失败项时传入 `previous_preview_id` 和新键，准备回包丢失时重发原请求和键。用 `alcomd_list_repository_import_packages` 传入预览 ID、`line` 和从零开始的 `offset` 查看单行的后续包。用户确认已审阅的预览后，才可用 `alcomd_apply_repository_import` 提交 `preview_id`、`idempotency_key` 和 `confirm: true`。`alcomd_cancel_repository_import` 按准备或登记阶段的原键停止接纳新项。[工具合同](operations-v1.schema.json)

## 项目和备份

项目登记、创建和复制预演使用各自的原生 Core 方法。路径使用 Core 所在机器的文件系统。参数及结果见[项目工具 Schema](project-catalog-v1.schema.json)和[备份及复制确认工具 Schema](project-workflows-v1.schema.json)。

- `alcomd_register_project` 接收 Core 所在机器上现有项目目录的绝对路径。
- `alcomd_create_project` 接收单独的目录名，父目录可使用默认项目目录，也可通过 `parent_path` 指定绝对路径。`alcomd_list_project_templates` 提供可用于创建的模板 `record_id` 和修订。同一内容 `id` 可来自多个固有模板。含包的模板沿用现有包与仓库能力。
- `alcomd_plan_project_copy` 冻结源项目修订和目标父目录身份。目标提供单独的目录名，父目录可使用默认项目目录或指定绝对路径。确认后用 `alcomd_apply_project_copy` 提交原 Plan。
- `alcomd_create_backup` 生成 Unity 工程根目录结构的普通 ZIP。可指定完整的 `destination_file`，也可使用默认备份位置。
- `alcomd_restore_backup` 接收 `archive_path` 和显式确认，可恢复默认备份目录之外的文件。可以用 `destination_directory` 指定完整的新项目目录，也可以用 `project_name` 在默认项目目录中命名。两项均省略时使用 ZIP 文件名。

Core 在接受任务前核对当前授权、路径身份及目的地可用性。已接受任务通过现有 Operation 查询或取消。写响应丢失时按原参数同键恢复。

已认证的 MCP 客户端与 GUI、CLI 使用相同的项目和备份权限。工具目录反映当前协商的 Core 能力。共享资源归 Core 的本机所有者，Plan、Operation 和幂等记录归发起请求的实际客户端。对外结果只返回稳定 ID、必要的摘要和目标名称。

## 产品更新

先读取更新状态。`windowsInstaller` 表示 MSI 可用 `alcomd_check_product_update` 检查，随后按同一流程下载并交给 Windows Installer。保留安装范围和目录。`debianPackage` 同样支持检查、下载和确认安装。收到 `restarting` 后断开，由用户在桌面授权 APT 升级。收到 `microsoftStore` 或 `macosBundle` 时提示用户分别通过 Microsoft Store 或官方桌面应用的 Sparkle 更新。收到这些状态或 `unsupported` 后停止轮询。工具摘要提供操作指引，结构化结果与 RPC 一致。

五个工具共用 [Core 更新会话](../rpc/alcomd-rpc-v1.md#产品更新)。`alcomd_get_product_update_status` 仅需 `settings.read`。其余还需 `settings.manage`。`alcomd_check_product_update` 发起检查，`alcomd_download_product_update` 要求已展示的 `version`，`alcomd_cancel_product_update` 取消检查或下载。只有用户明确确认就绪版本后才可调用 `alcomd_install_product_update`，传入 `version` 和 `confirm: true`。轮询状态判断进展，交接成功不能报告为安装成功。

## 读取设置和 Unity 环境

| 工具 | 同一 Core 入口 | 权限 |
| --- | --- | --- |
| `alcomd_get_system_status` | `system.status`。返回运行中的产品、daemon 版本、RPC 版本、就绪状态和当前连接协商的能力。 | 已认证连接 |
| `alcomd_get_settings` | `settings.get`。返回当前设置和 Core 解析的默认项目、备份目录。 | `settings.read` |
| `alcomd_list_unity_installations` | `unity.installations.list`。使用同一安装登记与游标，包含安装路径。 | `unity.read` |
| `alcomd_get_project_launch_config` | `unity.projectLaunchConfig.get`。返回项目覆盖、默认值及实际有效的完整参数。 | `projects.read`、`unity.read` |

Core 按当前调用者检查业务权限。GUI 与 CLI 通过 Core 只读展示连接。

项目列表与详情在 `projects.read` 下返回同一 Core 登记路径 `root_path`。MCP 的项目操作继续使用稳定项目 ID。

## 客户端接入

- STDIO 使用 `alcomd mcp stdio`。
- 回环 HTTP 使用 `alcomd mcp serve --port 0`，将输出的 `/mcp` 地址配置到客户端。
- 回环 HTTPS 使用 `alcomd mcp serve-https --port <PORT> --tls-cert <CERT> --tls-key <KEY>`，客户端通过系统信任校验证书。
- STDIO 由当前账号直接启动。HTTP 和 HTTPS 的客户端需经同账号 IPC 取得本次监听的 Bearer，例如通过 `alcomd mcp connect --port 52345 -- my-client` 将令牌交给受信客户端。连接无需应用登记或逐项审批。成功的实际连接与活动可由 Core 只读观测。见[回环接入步骤](http-loopback-v1.md)及[直连合同](../../docs/exec-plans/direct-connections.md)。
- `2026-07-28` 使用 `server/discover` 和逐请求元数据。`2025-06-18` 使用 `initialize` 和 `notifications/initialized`，并提供 `ping`、工具列表及工具调用。STDIO 只在本进程的管道上保存选定的连接阶段。连接以 `2026-07-28` 接入时可按传输合同建立工具目录通知订阅。Codex 可按其支持的协议通过 STDIO 或回环 URL 直接接入。 [MCP 2025-06-18 生命周期](https://modelcontextprotocol.io/specification/2025-06-18/basic/lifecycle) · [回环传输合同](http-loopback-v1.md)

## 项目已安装的包和模板编辑

| MCP 工具 | 共享 Core 方法 | 所需 Core 权限 |
| --- | --- | --- |
| `alcomd_get_project_package_inventory` | `packages.getProjectInventory` | `projects.read`、`packages.read` |
| `alcomd_get_project_template` | `projectTemplates.get` | `projects.create` |
| `alcomd_edit_project_template` | `projectTemplates.edit` | `projects.manage` |
| `alcomd_save_project_template` | `projectTemplates.save` | `projects.manage`，项目来源还需要 `projects.read` |
| `alcomd_export_project_template` | `projectTemplates.export` | `projects.manage` |
| `alcomd_remove_project_template` | `projectTemplates.remove` | `projects.manage` |

项目包结果区分声明版本、锁定版本和本机观察到的版本。修订或观察结果变化时，
从第一页重新读取。模板详情提供依赖和分页附件名。编辑使用原修订、明确修改内容
和 `confirm: true`，通过既有任务工具查询结果。Core 在接受前冻结附件文件，
写入结果未知时可显式使用原请求和原幂等键恢复。内置模板保持只读。
创建可以使用手工定义、已登记项目或已有模板文件。创建和导出返回同一 Core
任务。移除返回模板 ID 与移除修订，重放原请求返回同一结果，保留后来重建的模板。
工具字段见[项目包 Schema](project-inventory-v1.schema.json)和[模板 Schema](template-edit-v1.schema.json)。

Unity 迁移使用 `alcomd_plan_project_unity_migration` 预检当前项目、目标安装和 SDK。默认先确认项目复制，成功后用副本项目 ID 再取得迁移计划。确认 `alcomd_apply_project_unity_migration` 写入所选项目，用户可明确选择原地升级。复制与迁移有独立的 Operation 和幂等回执。Unity 6 的 Plan 和 Apply 使用同一种 `target` 对象。副本目标使用 `{ "kind": "copy", "operation_id": "…" }` 证明原调用者已成功复制计划中的项目。原地目标使用 `{ "kind": "inPlace" }`。Apply 前可从已生成的迁移计划响应读取 `destination_path` 和 `plan.target_sdk_version`。

工具参数和结果中的 JSON 整数沿用公共 RPC 的安全整数范围。超出范围的参数返回 `InvalidParams`，各字段仍需符合工具 Schema。

GUI 与 CLI 使用原生只读连接列表。MCP 公开工具保留运行时与传输活动查询。

桌面工具使用 `desktop.actions.v1`。三项请求分别接收已登记的项目、项目修订或固定 Unity 下载页操作。调用者传入本次操作的幂等键。Core 在其本机桌面执行。聚焦工具的 `outcome: "requested"` 表示 Core 已向操作系统发出置前请求，是否切换前台由操作系统决定。回执未知时，原参数和原键可用于取回结果。[桌面工具字段](desktop-actions-v1.schema.json)
## 扩展管理

直接调用 `alcomd_install_extension` 或 `alcomd_update_extension` 即可取得任务回执。无需预演、计划 ID 或确认参数。传入 `package_path` 或 `url` 与 `version`，并提供 `idempotency_key`。更新还须传入 `extension_id`。可选 `expected_source_fingerprint`、`expected_revision`（仅更新）和 `data_choice`。安装可传 `enable`。重试使用原输入及原键。

可选的安装和更新预演返回 `plan_id`。原调用方使用 `plan_id` 和 `idempotency_key` 直接提交，取得任务回执。这两项提交无需 `confirm` 参数。启用、停用和隔离重试检查修订，卸载按原计划执行。见[管理工具目录](extensions-v1.schema.json)。

## 导入账户资料

`alcomd_preview_import` 接受 `source_root`、`source`、`category`。向用户展示预览后，`alcomd_apply_import` 使用相同选择，增加 `plan_digest` 与 `confirm: true`。权限由 Core 按类别检查，均对应[导入 RPC](../rpc/import-v1.schema.json)。启动本机 STDIO 使用 `alcomd mcp stdio`。
