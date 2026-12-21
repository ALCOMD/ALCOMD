# 已接受决策

2026-12-12 起，涉及原生扩展的条款以 A-044 为准。相关条目已原位对齐，历史验收以对应候选记录为准。

| ID | 决策 |
|---|---|
| A-044 | 2026-12-12 经项目所有者委托决策，[原生扩展 v1](../exec-plans/native-extension-contract-review.md)替代 A-004 的外部文件边界、A-022 的宿主、A-041 和 A-042 的扩展授权及 ADR 0007、0023、0024 的旧实现。独立决议 D03 替代 A-019、A-023 的回环免凭据和跨账号访问。扩展包按 M6 使用摘要和来源验证，取代 A-025 的第一方扩展签名条款。主产品签名不变。 |
| A-001 | 当前用户品牌为 ALCOMD3E，产品家族为 ALCOMD，技术名称为 `alcomd`，发布者为 `VRCLearn`，系统标识为 `com.vrclearn.alcomd`，Windows AUMID 为 `vrclearn.ALCOMD`；组织身份修订见 A-040 |
| A-002 | 技术名称根固定为 `alcomd` |
| A-003 | Bundle / Tauri identifier 固定为 `com.vrclearn.alcomd` |
| A-004 | `alcomd-core` 是每用户唯一核心，独占权威数据库写入和受管项目事务。同账号原生扩展可以自主操作外部文件，相关效果不受 Core 的恢复保证覆盖。 |
| A-005 | GUI、CLI、MCP、API 和扩展共用同一应用用例层 |
| A-006 | CLI 和 MCP 共用 `alcomd`，各次调用为独立客户端进程。`alcomd-core` 统一受理手动导入，GUI 不参与业务编排。 |
| A-007 | 软件通过同账号原生 IPC 直接使用 Core。Core 记住客户端声明，设置页「客户端」和 CLI 按原生或 AI 客户端归并，显示在线状态和连接数。原生应用的安装器可声明安装或卸载。名称和声明仅用于展示，权限沿用同账号 IPC 合同。 |
| A-008 | Discord Rich Presence、协议和连接生命周期由独立仓库中的第一方扩展实现。扩展作为第三方示例，使用与第三方相同的应用无关的公开接口。见 [ADR 0013](../adr/0013-discord-first-party-extension.md) |
| A-009 | 第一方扩展只能使用公开 Extension API |
| A-010 | 旧配置仅用于迁移或隔离导入。仓库清单支持显式导入 VCC TXT，统一导出为 `.alcomdrepositories` |
| A-011 | v3 成功迁移后执行可验证的零残留清理 |
| A-012 | 新仓库使用无关 Git 历史，最终以破坏性方式替换远端 main |
| A-013 | 2026-12-03 所有者修订。ALCOMD3 3.5.0 是进入 v4 的唯一自动迁移入口，3.4.0 及更早版本先升级到 3.5.0。3.5.0 保留 v3 产品身份、数据格式和原有更新界面，验签并部署对应格式的普通 4.0.0 安装包，调用随 3.5.0 交付的配对 v4 初始化器。旧格式转换、恢复及获批的旧实例清理由 3.5.0 负责。Windows 当前用户执行完整迁移，其他安装方式只尝试一次导入并保留旧程序和资料。普通 v4 继续提供 v3、ALCOM、VCC 手动导入。独立桥接包与专用路由退役。v3 原仓库开发例外已获批准，提交、推送、发布及真实端点和签名材料操作须分别授权。已经发布的 3.4.0 记录与冻结证据保留为历史基线。 |
| A-014 | ALCOMD v4 自有代码、SDK、规范、文档、脚本及第一方扩展统一采用 `AGPL-3.0-only`，不自动授权后续版本，也不双重许可 |
| A-015 | ALCOMD v4 是独立新项目；v3 仅作迁移与行为参考，vrc-get 不是上游，禁止复制、移植、Fork、包装或改写二者源码；VPM 独立实现 |
| A-016 | 冻结版本 vrc-get 是 M-1 和 v4 功能对齐所必需的只读功能、安全行为、CLI 与错误处理基线；该基线不产生代码继承、依赖或源码复用关系 |
| A-017 | 4.0.0 的三平台六格式均为公开发行门禁。官网提供 Windows x86_64 Inno Setup EXE、MSI、macOS Apple Silicon DMG、Linux x86_64 AppImage 和 Linux amd64 DEB。微软商店提供 Windows x86_64 MSIX。EXE 与 MSI 各用单一安装文件支持当前用户和全用户。新增 MSI、MSIX 首发面向 Windows 11。六格式统一独立更新、拒绝降级与默认资料保全的体验，按现有平台机制落地；macOS 原生验收照既定范围跳过。官网 Inno EXE 须通过应用关闭时双范围独立安装包离线原位升级验收。[实施与验收](../exec-plans/M12-full-product-distribution.md#六格式安装更新与卸载一致性) |
| A-018 | 4.0.0 优先交付 native RPC 与 TypeScript/Rust SDK；Loopback API、Python SDK 和 .NET SDK 后置，但初始公共合同不得阻碍以后兼容扩展 |
| A-019 | STDIO 直接连接独立 MCP 适配器。回环 HTTP 和 HTTPS 按 A-023 校验监听期凭据。Discord 由独立仓库发行，用户通过标准扩展入口安装，主产品不预装。 |
| A-020 | GUI 必须保持用户入口、用例、数据结果、错误、进度与可访问性等价，但不要求像素级复刻；导航或视觉重构必须有冻结流程对照与人工截图签收 |
| A-021 | 不公布 MCP Tasks。长任务通过 ALCOMD `OperationId` 查询和取消。扩展安装和更新可通过 MCP 请求、查询、取消或提交。批准和拒绝只在 GUI 或交互终端提供。 |
| A-022 | [原生扩展 v1](../adr/0023-native-extension-lifecycle.md)使用独立进程和长度前缀 JSON。每账号每扩展最多一个后端，按需或常驻。纯资源包没有进程。第一方与第三方采用相同的包、公开入口和生命周期。 |
| A-023 | STDIO、HTTP、HTTPS 共用 `mcp:local`。回环监听须显式启动，客户端经同账号本机通道领取本次监听的凭据，每次请求验证。停止监听时凭据失效。详见[回环规范](../../specs/mcp/http-loopback-v1.md)。 |
| A-024 | ALCOMD 是基于 Rust 的多组件本地应用平台，只有 `alcomd-gui` 使用 Tauri。正式发行由全产品流水线收集、验签并打包全部必备组件。官网 Windows 使用 Inno EXE 和 MSI，商店使用 MSIX。macOS 使用 DMG，Linux 使用 AppImage 和 DEB。Tauri Bundler 可作为 `cargo xtask dist` 控制的底层工具。产品组成、安装、更新和迁移生命周期由全产品流水线负责。 |
| A-025 | 4.0.0 平台技术基线：Windows x86_64 的正式测试范围为 Windows 10 22H2 与 Windows 11，不增加主动拒绝更旧 Windows 的应用级版本门槛；Windows 桌面使用系统的 WebView2 Evergreen Runtime。Inno 与 MSI 检查所选安装范围，缺失时提示单独从 Microsoft 安装。Inno 安装包不携带 WebView2 或其安装器。Linux x86_64 以 Ubuntu 22.04 构建，发行二进制不得要求高于 `GLIBC_2.35` 的符号版本。macOS arm64 设置 `MACOSX_DEPLOYMENT_TARGET=11.0`，不增加额外应用级系统版本门槛。当前 Windows Authenticode 与 Apple Developer ID/notarization 均不是 4.0.0 blocker，允许未做平台代码签名、未公证的发行。3.5.0 交接安装包、自动更新资产和产品清单继续验证应用层签名和摘要。第一方扩展按 A-044 核验来源与摘要。 |
| A-026 | MCP v4工具命名草案保留正式Schema基线；v3的33个用例按有效产品范围审计，高影响操作优先Plan/Apply，长任务使用OperationId。公开错误保留稳定code，internal_error仍使用有界diagnostic_id。2026-11-05所有者后续明确撤销日志/活动/提示系统，原diagnostics.read、activity.read及其日志重建授权已撤销，无兼容入口；任务、Event及其权限不因删除日志改变。 |
| A-027 | M3 将外部 Unity 项目与本地/匿名 HTTP(S) VPM Repository 作为只读源；低影响 `register`/显式 `refresh`/`unregister` 只原子修改 `state.db` registry 与 last-known-good normalized cache，不创建 Operation。M3 冻结绝对路径与 opaque 文件身份、bounded parser、同步命令永久幂等、四项兼容 RPC capability、`projects.read/manage` 与 `repositories.read/manage`；远程 refresh 为 M3 blocker，但 credential、proxy、package payload、SemVer、Plan/Apply 和项目写入继续排除 |
| A-028 | M4 采用 durable immutable Plan 与显式 Apply；Apply 固定 source/revision/fingerprint/URL/SHA-256 且不得重新求解。State1 保存 repository priority、resolver-ready snapshot、package plan 与 filesystem journal；文件事务通过同卷 staging、write-ahead evidence、固定 commit/rollback phase 和 `PackageCache`/Project 锁保持可恢复。M7 修订允许 HTTP(S) 包缺省或提供格式无效的发布方摘要，Core 验证并固定首次取得的 SHA-256，发布方提供的有效摘要继续严格比对。Core 保存绑定，作者邮箱可缺省；生产依赖仍需独立人工批准 |
| A-029 | M4 版本实现采用 `semver 1.0.28` 作为唯一 Version/precedence/build metadata model，不使用其 Cargo `VersionReq`/`Comparator`；`alcomd-vpm` 私有最小 range AST/parser 只实现冻结的 VPM vectors。批准 `zip 9.1.3`（defaults off，仅 `deflate-flate2-zlib-rs`）、`sha2 0.11.0`（defaults off）和 `unicode-normalization 0.1.25`（defaults off，仅 `std`）用于 bounded archive、SHA-256 和 path collision；不引入第二套版本模型、完整 VPM framework 或通用 parser/workflow abstraction |
| A-030 | M5 CLI contract v1 使用 human 默认与互斥的 JSON/NDJSON machine mode，冻结 stdout/stderr、`0/1/2/3/130` 退出码、`--quiet/--yes/--dry-run/--no-wait`、非 TTY/EOF、Ctrl-C detach 与静态 completion；CLI 永远只经 `alcomd-client`/RPC，命令只有在 backend capability 真实实现时才发布 |
| A-031 | M5 采用顺序化 CLI、Unity、Template、Backup create、Backup restore slices。Unity writer state 固定为 confirmed/suspected/not-observed/unknown，mutation 仅 confirmed hard reject，launch 原M5对 suspected/unknown fail closed；2026-11-05所有者批准的M7整改将启动、删除及Unity版本迁移限制为目标项目confirmed/suspected拦截，unknown不作全局禁令，已启动迁移的未知结果仍需恢复核实。新增窄权限 `unity.manage` 与 `projects.create`；in-place/overwrite/merge backup restore 不属于 M5 |
| A-032 | 普通 ZIP 恢复从 Core 主机上的归档读取，目标目录须满足当前恢复合同。Core 校验归档与目标、安全发布、恢复与任务归属。[项目 ZIP](../../specs/backups/project-zip.md) |
| A-033 | ALCOMD3E v4 official GUI 默认继承 ALCOMD3 v3 的用户模型与可识别结构：sidebar/main shell、导航深度和用户语义分组、信息密度、主要 workflow 空间关系，以及 Projects、packages/resources、Extensions、Settings、Log 等既有用户概念。v4 的默认目标是该用户结构加 Material Design 3 现代化和更可靠、安全、可观察的实现，而不是为 daemon、RPC、Operation、原生进程、页面声明、State Schema 等内部边界建立新产品领域。只有 v3 无对应用户用例、用户确需独立工作区、无法自然容纳于既有概念且独立入口明确提升可用性时，才考虑新增 user-level surface。Extensions 是 v3 已有用户概念；进程、隔离和页面管理默认进入其既有用户归属。Material Design 3 现代化组件、交互和视觉语言，但不替代产品 IA；本决策进一步约束 A-020，不使 A-020 失效 |
| A-034 | 首发数据库由完整 DDL 在空目录直接创建。已存在数据库先校验文件、版本、全部表、索引与约束，配置按 Config1 完整结构校验。失败时保全源数据。system.hello 报告实际初始化的 State1 和 Config1。 |
| A-035 | Unity 全局默认启动参数为可空参数数组。项目启动参数可独立覆盖，空数组表示明确覆盖为空。设置通过 revision CAS 保存。[Config1](../../specs/config/settings-v1.md) |
| A-036 | 窗口设置 rememberState 默认关闭。窗口宽高和最大化属于可丢弃的 GUI 本地视图状态。Core 通过设置 CAS 保存用户偏好。 |
| A-037 | 自动发现默认开启。Core 在启动、设置变更和周期扫描时检查默认项目根的直属安全子目录，每轮最多 4096 项且只运行一轮。关闭或切换后停止原轮登记。自动发现和项目目录变更由 Core 验证相应权限。备份选项以当前配置为默认，在任务接受时固定。 |
| A-038 | 普通 ZIP 备份使用 0、1、3、5、7、9 六档压缩，首次使用默认等级 5。单次显式选项优先于保存偏好。 |
| A-039 | window.fullscreen 默认关闭。设置更新允许独立设置 rememberState 和 fullscreen，Core 校验字段类型及 revision。GUI 应用保存成功的偏好，恢复默认将两项置为 false 并退出全屏。 |
| A-040 | 2026-11-05 所有者明确批准首次公开发布前将个人身份统一为组织：发布者/自有作者及版权声明为VRCLearn，Bundle/Tauri/Linux desktop ID为com.vrclearn.alcomd，声明Windows AUMID为vrclearn.ALCOMD，当前网站/服务基址为https://alcomd.vrclearn.com/。同步第一方派生扩展ID、Windows IPC命名空间及v4 Schema引用；原A-001/A-003及ADR0001原位修订，不增加旧v4别名。v3冻结请求源/迁移输入、历史证据及真实机器身份保留；更新时必须成套停旧换新，禁止新旧Core对同一数据目录并行。Inno AppId及原生AUMID显式接入不由声明变更冒充完成，不新增RPC形状、权限、Schema版本或依赖。 |
| A-041 | GUI、CLI 和 MCP 客户端通过相同 Core 用例执行同一业务操作。受管调用由 Core 绑定原业务主体、扩展实例和每项受理回执，校验业务权限、资源与任务归属。扩展报告独立于 Core 执行记录。 |
| A-042 | 同账号原生 RPC 共享本机所有者身份，无配对、应用凭据或逐应用撤销。MCP 以共享业务身份调用公开工具。原生扩展按[信任边界](../adr/0007-native-extension-trust.md)运行，不设扩展权限管理。 |
| A-043 | 2026-11-25 所有者批准 M12 阶段 0。永久 Windows Inno AppId 为 `{D8D9EB1C-93FA-48FD-8D83-3AD9F28028B4}`，由产品清单派生并用于两种安装范围。安装布局、Core 登记事务、v4 更新声明、频道及卸载归属按冻结合同实施。macOS 原生验收延期，公开发版采用 A-017。[M12 阶段 0 发行合同](../exec-plans/M12-stage-0-release-contract.md) |
