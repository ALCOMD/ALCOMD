# 项目状态

最后更新：2026-12-26

## 当前阶段

**2026-12-26，M12 桌面关联与存储库导出合并验证。** 合并 `363ea07a` 和 `21791dbb` 的改动，保留扩展运行模式、客户端登记和按选择导出。Windows 勾选仅登记候选，Inno 和 MSI 不主动切换默认应用。发行逻辑 15 项、Windows 协议处理器 2 项、GUI Rust 3 项和 Chromium 16 项通过，定向格式、严格 Clippy、GUI 生产构建和两份 PowerShell 脚本语法检查通过。额外启用的隔离注册表测试在创建临时 HKCU 子键时收到 Windows 错误 5，未进入关联逻辑。该模块与 `21791dbb` 完全一致。未复验原生安装与跨平台桌面流程。

**2026-12-21，M12 协议和文件默认应用。** [三项协议与五种文件](exec-plans/M12-full-product-distribution.md#协议和文件默认应用2026-12-21)在 Windows 设置页勾选时只登记候选，只有主动点击统一入口才打开系统设置。设置页、Inno 和 MSI 补齐共享协议声明，保留其他程序的打开命令。Windows 隔离注册表、Inno 编译、MSI 隔离组装与双范围条件、MSIX 和 DMG 声明、DEB 和 AppImage 文件、GUI 检查和关联浏览器回归通过。WSL 隔离 GIO 切换和 macOS 请求代码独立交叉编译通过，尚未验证原生安装、系统确认和跨平台完整桌面流程。

**2026-12-21，M12 [扩展后端运行模式](exec-plans/M12-full-product-distribution.md#扩展后端运行模式)。** v1 只接受按需运行和跟随 Core。Discord 默认按需，开启活动显示后跟随 Core。Windows 临时资料目录下四项真实进程联调通过，详见[验收记录](testing/native-extension-system.md#2026-12-21-两种后端运行模式)。未发布或修改本机安装。

**2026-12-21，M12 [官方原生客户端按程序登记](exec-plans/M12-full-product-distribution.md#官方原生客户端按程序登记)。** `alcomd` 合计 CLI 与 MCP 观测连接，AI 客户端单独统计。Windows 单元测试、Core 联调、浏览器回归及定向静态检查通过。未修改本机安装。

**2026-12-21，M12 [按选择导出存储库](exec-plans/M12-full-product-distribution.md#按选择导出存储库2026-12-21)。** GUI 默认勾选用户存储库，支持逐项勾选、系统另存为与打开所在文件夹。Core、CLI、MCP 和 SDK 同步选择范围。Windows 隔离 IPC 2 项、VPM 39 项、合同 6 项、保存文件名 1 项、Chromium 17 项、定向格式与严格 Clippy、SDK 和 MCP 检查及 GUI 生产构建通过。IPC 曾在重启后读到空列表，单例和整组复测通过。未实机操作系统保存窗口和文件管理器，未执行跨平台验收。

**2026-12-21，M12 其他发行格式的启动入口。** [MSI 快捷方式与 AppImage 菜单入口](exec-plans/M12-full-product-distribution.md#msi-快捷方式与-appimage-菜单入口) 已通过 Windows 隔离打包、快捷方式读回、菜单文件逻辑和浏览器定向验证。尚未验证 MSI 实际安装、升级、修复与回滚，以及 Linux 原生构建和桌面启动。

**2026-12-21，M12 Windows 快捷方式。** [Inno 快捷方式](exec-plans/M12-full-product-distribution.md#inno-快捷方式原位替换2026-12-21) 直接替换选中位置的同名普通快捷方式，实际创建失败返回非零退出码。隔离验证通过，未执行真实覆盖安装。

**2026-12-21，M12 六格式更新入口。** MSI 已接入 Core 的检查、下载、验签和安装器交接。macOS 可发起 Sparkle 检查，[DEB 应用内更新](exec-plans/M12-full-product-distribution.md#deb-应用内更新) 已接入 Core，确认后通过 Polkit 授权 APT 升级。测试包验签和 APT 模拟升级通过，真实桌面授权、原位升级及重启待验。补齐商店重试及 AppImage 离页交接。WiX 测试包已通过组装、读回、隔离条件检查与测试签名演练。实际安装升级、提权和回滚仍待所有者验证。[六格式更新入口与 MSI 升级](exec-plans/M12-full-product-distribution.md#六格式更新入口与-msi-升级2026-12-21)

**2026-12-21，M12 首发体验与重试。** 继续按 A-017 三平台六格式同时首发。已修复普通路径本地包登记回执和列表分页错误，首次引导和「关于」的导入流程补齐预览、确认、跳过、错误恢复及设置刷新。新增定向证据和未覆盖范围见[首发体验与重试](exec-plans/M12-full-product-distribution.md#首发体验与重试2026-12-21)。正式发行仍未放行。

**2026-12-21，Core 启动与发行体积。** 保留 Clap 和四程序布局，Core 启动入口与服务逻辑在同一 Rust 库内编译。Windows x64 的 Core 从 22.57 降至 21.12 MiB，四程序合计 45.27 MiB，Inno 压缩样本 11.54 MiB。两版各测 52 次启动，未观察到稳定的性能变化。CLI 分开执行三个较大的命令组，修复 Windows 调试版查询扩展时的栈溢出。见[实施与验证范围](exec-plans/M12-full-product-distribution.md#core-启动入口与发行体积2026-12-21)和[构建对照](testing/windows-size-20261220.md#core-启动入口2026-12-21)。

**2026-12-20，四程序布局与统一导入。** `alcomd-core` 执行业务，`alcomd` 提供 CLI 与 MCP，GUI 和更新器各自独立。手动导入统一走 Core 的预览和确认用例。Release 采用 Full LTO，关闭符号剥离。客户端复用传输逻辑，协议表在构建时生成，Core 直接映射候选结果和软件包计划参数。三平台 CI 已接入[体积跟踪](testing/windows-size-20261220.md#ci-体积跟踪)，不设体积门禁。Core 统一检查、下载、验签和暂存产品更新，通过 v1 五个 productUpdate 方法提供给 GUI、CLI、MCP 和 SDK。确认安装后才启动[离线更新器](testing/windows-size-20261220.md#离线更新器2026-12-20)独立复验。Inno 和 MSI 平铺至安装根，只保留一份客户端。DEB 入口复用系统目录内的客户端。见[与 v3 的体积对比](testing/windows-size-20261220.md)和[更新验证与限制](exec-plans/M12-full-product-distribution.md#更新器离线安装2026-12-20)。

**2026-12-19，Windows 编辑器置前和本地包处理。** #23 处理置前权限与失败反馈，#24 保留重复包并允许无关安装，#25 允许用户确认后将单个本地包替换为指定仓库的同 ID 包。见[置前反馈](exec-plans/M7-official-gui-extension-ui.md#windows-编辑器置前反馈)和[包计划与事务](exec-plans/M4-package-transactions.md#同-id-本地包的计划与事务)。

**2026-12-17，Core 启动诊断。** 同版本数据库的结构不符时，客户端显示本地数据库结构不兼容，并说明数据未修改。隔离验证和复测见[启动诊断记录](exec-plans/operation-progress.md#2026-12-17-启动诊断)。

**2026-12-16，忙碌条与已完成量。** Core 和客户端支持总量未知时显示累计量，后续补齐总量可切换到百分比。插件可省略进度报告。清点文件和等待资源锁时提供具体原因。145 项浏览器用例和 16 项 SDK 测试通过（含复测）。整仓及定向复测合计 1,130 项通过，8 项受 Windows 环境限制失败，26 项忽略。详见[实施与验证](exec-plans/operation-progress.md#2026-12-16-忙碌条与已完成量)。

**2026-12-16，任务边界、批量进度与扩展子任务。** Core 统一管理 20 种任务，普通操作的内部回执退出任务列表和事件。批量刷新、导入和发现可跟踪并请求停止。扩展可报告比例、计数或加权子任务。GUI、CLI、MCP 和 SDK 默认读取一份整体进度。RPC、原生扩展协议和 State1 在 v1 原位修订，不迁移旧开发库。180 项浏览器用例、16 项 SDK 测试、格式、Clippy、构建和合同检查通过。Windows 整仓测试 1,128 项通过、8 项因符号链接权限和临时目录安全描述符失败、26 项忽略。详见[计量规则与验收结果](exec-plans/operation-progress.md#各类任务的读数)。

**2026-12-16，软件包任务按工作量加权。** Core 按下载、校验和解压的字节数汇总逐包进度，大小晚到时重新分配剩余进度。各客户端继续读取同一摘要。大小包并行安装和重连回归通过。本轮 Rust 定向测试 399 项通过，3 项因 Windows 符号链接权限失败，4 项忽略。详见[计量与验证](exec-plans/operation-progress.md)。

**2026-12-14，Core 统一任务进度与逐包并行准备。** GUI、CLI、MCP 和 SDK 读取同一任务摘要，按需获取逐包明细。各包独立下载、校验、暂存解压，所有包就绪后统一提交。RPC v1 与 State1 首发前原位修订，旧开发库不能直接打开。102 项浏览器回归、9 项 SDK 测试、格式、Clippy、构建和合同检查通过。Rust 整仓 1115 项通过、8 项因 Windows 符号链接权限和测试目录安全描述符失败、26 项忽略。详见[计量规则与验收记录](exec-plans/operation-progress.md)。

**2026-12-13，跨平台本地应用数据维护。** 六种格式共用设置入口，所有入口复用按独占目录删除的逻辑，包括改名缓存、全部内部模板和 Unity 迁移恢复目录，删除成功后自动重启并进入首次引导。Core 保存项目和备份路径时拒绝与内部数据目录重叠，删除前再次检查已有设置。CLI 可离线维护，MSI 新增可选卸载清理。尚未完成三平台实包验收。[行为约定](exec-plans/M12-full-product-distribution.md#六格式安装更新与卸载一致性)

**2026-12-13，Windows EXE 卸载清理。** 「同时删除本地设置和应用数据」默认不勾选。勾选后同时清除已安装的扩展包、扩展私有数据、引导进度、Core 注册记录、包清单缓存、扩展下载缓存和 WebView2 常见缓存。详见[清理边界和回归](exec-plans/M12-full-product-distribution.md#2026-12-13-windows-exe-卸载清理)。

**2026-12-13，Core 重装启动和诊断。** 缺少数据库时，Core 允许卸载后保留的已知资源目录，继续拒绝未知条目、异常链接和孤立的数据库日志。客户端区分启动阶段并提供恢复提示。[本地回归](testing/native-extension-system.md#重装后的-core-启动)

**2026-12-13，移除 UnityPackage 解析扩展示例。** 解析功能留待本体后续实现。扩展跨入口与桌面测试使用临时生成的文本文件和测试扩展。[验证步骤](testing/native-extension-system.md)

**2026-12-13，扩展生命周期与 Core 自动退出。** 客户端、统一任务和全局后台运行设置决定 Core 空闲退出。扩展进程和重试不保活 Core。Discord 默认按需，现行运行条件见本页最新记录。此处更新取代下文有关常驻的早期结论。首次发布前原位修改 State1、Config1、扩展协议和 RPC v1，仅用新资料验证，不迁移旧数据库或设置。[实施计划](exec-plans/native-extension-system.md) · [Windows 验证](testing/native-extension-system.md)

**2026-12-12，扩展直接安装与更新。** GUI、CLI、MCP 与 SDK 共用单次调用的 `extensions.install` 和 `extensions.update`，无需先生成计划。可选预览保留锁定包内容的用途。已移除审批接口与存储表，属于首次发布前的破坏性变更，开发验证使用全新资料目录。见[生命周期](../specs/extensions/lifecycle-v1.md)和[实施记录](exec-plans/native-extension-system.md)。

**2026-12-12，Core 意外退出恢复已在 Windows 本地验证。** GUI 订阅、CLI、MCP 和共享客户端使用统一的启动策略。完整发出且结果未知的写操作不自动重放。见[连接与验证记录](exec-plans/direct-connections.md)。

**2026-12-12，原生扩展 v1 已完成本地实施，待所有者审查。** 本次按委托核定 D01 至 D09，D03 单独记录。主仓只装配原生运行路径，无扩展权限管理。纯资源包不启动进程，程序按当前系统账号运行。现有 GUI 在主窗口渲染扩展多页，CLI 和 MCP 发布同一已提交目录的命令与工具。手动更新、独立任务、跨端回执和关联日志已切换。回环 HTTP 和 HTTPS 改用本次监听的同账号凭据。**现存旧库和旧包不会自动转换，请勿把开发候选指向旧资料。** 真实资料、线上同版重发和托管发行门禁仍未处理。[实施计划](exec-plans/native-extension-system.md) · [T01–T18 验收](testing/native-extension-system.md)

**2026-12-12：扩展管理页已重做。** 已安装列表集中呈现扩展状态和常用操作，详情分区呈现管理动作、安装来源和运行信息，小窗口按可用宽度重排。扩展页保留原有列表、详情和小窗口布局，后续行为以原生扩展合同为准。[M7 扩展管理页](exec-plans/M7-official-gui-extension-ui.md#扩展管理页重做)

**2026-12-12：VRChat 用途在原步骤内自动配置资源扩展。** 点击「下一步」后从第一方索引安装并启用无需额外同意的兼容正式版，然后进入导入页。需要审阅或连接失败时可在原步骤继续引导，重试复用原安装记录。已核对官方 0.1.0 扩展包摘要与清单。前端检查及 42 项 Chromium 引导、扩展管理和滚动回归通过。[首启合同](exec-plans/M12-full-product-distribution.md#桌面首次打开引导2026-12-11)

**2026-12-12：引导新增跳过入口与结束页。** 左栏底部的结束页入口平时显示「跳过引导」，在结束页显示「开始使用」并高亮。结束页在右侧显示，左侧保留可点击的设置步骤。点击「完成」保存结果并进入项目页。5 项原生进度测试及 40 项 Chromium 引导、设置和滚动回归通过。[首启合同](exec-plans/M12-full-product-distribution.md#桌面首次打开引导2026-12-11)

**2026-12-12：常规设置新增重新查看引导。** 确认后重置当前账号的步骤和用途，从欢迎页继续正常引导。待确认的扩展安装保留恢复记录。4 项原生进度测试和 39 项 Chromium 引导、设置及滚动回归通过，桌面 dev 已重启。[首启合同](exec-plans/M12-full-product-distribution.md#桌面首次打开引导2026-12-11)

**2026-12-11：旧版 v3 直升与 v4 更新路径已完成本地准备。** 归档构建用同一份清单生成四个静态文件，本机回环 HTTP 均直接返回 200 且字节一致。v4 和官网源代码共用 `/api/v1/updates/manifest.json`，官网 13 项单测及静态生产构建通过。正式安装包和旧版本直升实包验收待定稿。归档仓库的 GitHub `main` 已经通过 Cloudflare Pages 为两个旧域名提供 3.4.0。官网已部署旧接口清理，保留四种语言的 3.4.0 下载链接。[定稿与上线清单](exec-plans/M12-v35-handoff-contract.md#定稿与上线清单)

**2026-12-11：独立 v3 更新站的两跳 Windows 验收通过。** 冻结 3.4.0 经本地 HTTPS 更新到新构建的 3.5.0，再从同一份 JSON 读取 4.0.0 的地址和包签名。3.5.0 拒绝清单中的 4.0.1，成功路径无单独签名请求。4.0.0 读回迁入的项目与收藏并完成 v3 清理。[交接合同与回执](exec-plans/M12-v35-handoff-contract.md#2026-12-11-同一份-json-的-windows-原生复验)

**2026-12-11：v4 发行清单与下载选源通过 Windows 与官网回归。** 此次验收时，应用和官网使用 `/api/v1/releases/manifest.json`。禁网 Windows Sandbox 通过更新器 6 项及真实 Core 设置持久化回归，格式检查、严格 Clippy、派生 MCP Schema 检查与 `cargo xtask check` 通过。EXE 和 AppImage 通过合成签名与篡改拒绝演练，官网单元测试、构建及下载页用例通过。Linux x86_64 Updater 与 macOS Apple Silicon 平台适配器交叉编译通过。真实 Gitee 投递、大陆网络、正式签名实包和本轮 v3 原生交接复验尚待验收。[实施与验收记录](exec-plans/M12-full-product-distribution.md#v4-发行清单与下载源2026-12-11)

**2026-12-11：首发接口一致性的交叉评审修复已接通。** Windows 真实签名扩展验证了通过 Host 读取项目、预演和应用包计划，并用原键恢复丢失的回执。STDIO 和回环 HTTP 丢回包回归通过，仓库包页收到 11 秒的正常响应，长路径包计划、备份恢复及中断恢复通过。82 项 Chromium 回归验证 GUI 重连、仓库导出恢复、Portable UI 重新打开和手动恢复位置。整仓严格 Clippy、SDK 与 MCP 合同检查及 GUI 生产构建通过。[首发接口合同](exec-plans/M11-first-release-contracts.md#2026-12-11-首发接口一致性)

**2026-12-11：平台原生调用边界已收拢，聚合门禁通过。** Windows 安装进程查询和安装界面、macOS Sparkle 初始化均限制在专用平台文件。Windows 安装相关的 5 项定向测试和 macOS arm64 交叉 Clippy 通过。Windows 平台全量测试中，4 项因当前账号无法创建符号链接而失败，3 项按测试标记忽略。实包验收留待后续。[平台边界复验](exec-plans/M12-full-product-distribution.md#平台原生调用边界2026-12-11)

**2026-12-11：首发接口一致性改造已接通。** Core、GUI、CLI、MCP 和 Rust／Node SDK 统一备份默认值、文件和目录参数、仓库预览、软件包修订语义、Unity 迁移确认、分页和丢回包处理。公开目录覆盖 112 个 RPC、95 个 MCP 工具和 106 个原生 SDK 方法。Windows 整仓编译、严格 Clippy、前端检查和生产构建、288 项 Chromium 及 17 项补充回归通过。真实 IPC 覆盖独立安装的本地 Node SDK 与 Rust SDK，验证项目、包计划、任务、事件和 ZIP。Hosted 验收与发行按原候选流程执行。[首发接口合同](exec-plans/M11-first-release-contracts.md#2026-12-11-首发接口一致性)

**2026-12-11：桌面首次打开引导已接通。** 引导按账号保存进度，提供通用项目与 VRChat 项目两条流程。VRChat Resources 的安装回包丢失后，Core 暂不可用或启动超时仍保留已审阅请求，重连后以原幂等键取回同一任务。原生进度测试和 11 项首启 Chromium 回归通过，Windows 官网 EXE 的隔离首装与重装仍待验收。[首启合同](exec-plans/M12-full-product-distribution.md#桌面首次打开引导2026-12-11)

**2026-12-10：GUI 弹窗改为按需挂载。** 仓库与项目列表各自只创建当前选中操作的弹窗。共享弹窗在关闭动画完成后卸载，备份恢复、包评审和 Unity 迁移在流程内切换步骤。用隔离的 Windows WebView2 资料检查 1 行与 66 行列表、焦点恢复和系统备份选择器。

**2026-12-10：M12 原生安装生命周期重构进入 Windows 候选验证。** 官网 EXE 已接通统一部署、协作退出和双范围卸载的当前用户资料清理，MSI 和 MSIX 已通过合成包组装与读回。Linux 和 macOS 已改造代码并完成部分平台检查。本轮 Windows 签名候选和新包原生验收待完成。[现行合同与验收职责](exec-plans/M12-full-product-distribution.md#现行普通安装生命周期合同2026-12-10)替代以下历史记录中的普通安装和更新规则。

**2026-12-09：扩展固有资源停用即撤下，重新启用按声明顺序追加。** Core 清除扩展仓库和模板的登记及位置，并清理已撤下仓库的隐藏仓库和软件包偏好。模板按固有与用户附加分类，仓库 GUI 使用一张表，GUI、CLI、MCP 共用 Core 的统一分页顺序。VRChat Resources 本地候选包恢复六份拆分前的模板身份和内容。[资源合同](exec-plans/extension-resource-registry.md#2026-12-09-扩展资源重新登记与仓库表格)

**2026-12-09：官网 EXE 可以安装到现有非空目录。** 交互首装或卸载后的重装只确认一次，随后由 Inno 按安装清单正常写入，包括覆盖同名程序文件。其他文件原样保留。空目录无需确认，静默模式直接写入。[安装合同](exec-plans/M12-full-product-distribution.md#inno-交互冲突处理)

**2026-12-09：官网 EXE 在覆盖写入前请求相关组件退出。** 原址重装、同包修复和原位升级在写入前检查目标安装的 Core、GUI、CLI 和 MCP。交互确认合并为一次，无法关闭时可在当前向导重试。Windows 定向测试、MCP STDIO 关闭回归及 Inno 脚本编译通过。签名实包覆盖安装待验收。[安装合同](exec-plans/M12-full-product-distribution.md#windows-官网-exe-交互安装和卸载2026-12-07)

**2026-12-08：官网 MSI 支持自定义安装目录。** 当前用户及全用户首装都可沿用预填位置，或输入和浏览到安全的新目录或空目录。Windows Installer 保存首装位置供修复、升级和卸载，Core 与包外客户端按实际登记定位。WiX 合成包构建与读回、Windows 目录和安装归属测试通过。[六格式安装合同](exec-plans/M12-full-product-distribution.md#六格式安装更新与卸载一致性)

**2026-12-08：六种发行格式的独立安装包更新与卸载保全已统一合同。** MSI 增加同包修复和两范围同版本异包拦截，AppImage 支持直接打开新版离线替换已登记镜像，DEB 增加解包前版本校验，DMG 替换后支持包外客户端直接找到新版 Core。MSIX 沿用系统和商店更新。实包跨版本验收按既有矩阵追踪，macOS 原生验收继续跳过。[六格式安装合同](exec-plans/M12-full-product-distribution.md#六格式安装更新与卸载一致性)

**2026-12-08：官网 Inno EXE 的离线原位升级已接通代码。** 独立 EXE 通过已安装的 Updater 发起离线验签、暂存、切换及恢复。应用内更新继续由签名更新声明授权。两种安装范围的跨版本实包升级、资料保全及中断恢复继续列为首发验收门禁。[实施合同](exec-plans/M12-full-product-distribution.md#官网-inno-exe-离线原位升级)

**2026-12-08：Core 改为直接启动，装卸与更新维护统一由 Updater 执行。** Workspace 和七组件发行载荷已移除独立 Bootstrap。Windows 断网 Sandbox 用开发签名 Inno 验证当前用户安装、安装态 CLI 冷启动单一 Core、读取设置及卸载保全状态库。三平台定位代码已通过编译检查，AMD64 Linux 与 ARM64 macOS 完整运行时及更新事务待同源实包复验。[实施合同与验收](exec-plans/M12-full-product-distribution.md#core-直启与安装维护归属)

**2026-12-08：客户端目录已按客户端归并并保留离线记录。** 原生应用可由安装器和卸载器声明存在与退出。GUI、CLI 和 SDK 共用 Core 目录，实时连接只用于计算状态。State1 沿用现行结构。断网 Windows Sandbox 验证了原生安装／卸载声明，以及 STDIO、HTTP 和 HTTPS 客户端初始化后跨 Core 重启保留离线记录。正式安装包验收待后续候选。[客户端目录合同](exec-plans/direct-connections.md)

**2026-12-08：Windows 官网 EXE 同版本修复可补回快捷方式。** 离线 Win11 实包验证此前跳过快捷方式时，交互修复仍可选择桌面入口、恢复开始菜单和桌面快捷方式，并从完成页启动实际 GUI 和 Core。卸载清除由安装器拥有的入口并保留已有 v3 快捷方式和数据库。[安装合同与实包验收](exec-plans/M12-full-product-distribution.md#windows-官网-exe-交互安装和卸载2026-12-07)

**2026-12-07：Windows 官网 EXE 已补齐首装向导和卸载选项。** 固定 Inno 6.5.4 构建的 31.8 MiB 测试包已在离线 Win11 Sandbox 验证英语、日语和简中、桌面快捷方式、完成页启动、静默保全、取消卸载及明确清理。未知内容会阻止资料清理，模板文件关联按所有者决定延期。该包复用原签名载荷，新的渠道冲突译文随下一签名候选复验。[安装合同与实包验收](exec-plans/M12-full-product-distribution.md#windows-官网-exe-交互安装和卸载2026-12-07)

**2026-12-07：免登记直连、只读连接列表和 Codex 接入已进入候选验收。** Windows 原生 SDK 和三种 MCP 传输通过真实 Core 验证。真实 Codex 0.153.4 通过 STDIO 与回环 HTTP 列工具和读取项目。修正包筛选测试的故障注入时序后，Windows 全量 Chromium 805 项通过。正式载荷签发、实包装卸与同 SHA 托管检查按候选回执记录。[实施合同与验收记录](exec-plans/direct-connections.md)

**2026-12-07：已安装扩展支持本地化名称与简介。** Core 从已验证清单固定展示文案，并在安装事务保存。扩展列表、详情及启停响应向 GUI、CLI 和 MCP 提供当前安装版本的文案。GUI 在列表和详情复用 VPM 的逐字段回退，管理对话框和 Portable UI 宿主页也能显示本地化名称。通过 Store、本地及 HTTPS 安装、重启与中断恢复、原生 CLI、RPC/MCP 合同和 40 项 Chromium 定向回归。[合同与验收](exec-plans/M6-extension-runtime.md#2026-12-07-已安装扩展的展示文案)

**2026-12-07：ALCOMD 桌面端支持 VPM 仓库与软件包的本地化展示。** Core 从 VPM 索引和已安装软件包清单读取名称与简介。界面按字段依次采用完整标签、同语言的其他地区和原文，用户设定的仓库别名优先。仓库和包展示合同同步更新，原生 IPC、State1 和 Chromium 定向回归均通过。[合同与验收](exec-plans/M3-project-repository-readonly.md#2026-12-07-vpm-仓库与软件包展示文案)

**2026-12-06：两套模板的网页数据生成、默认版本与包详情对齐。** 两个模板在构建时生成 `app.js`，并发布根 `index.json` 和单项安装索引。两个网页以最新正式版为默认展示版本，仅在无正式版时展示最新预发布版。扩展清单按 VPM 的作者对象、许可证链接和关键词字段修订。扩展包根含普通文件 `LICENSE.md` 时可省略 `license`。扩展包的 ZIP、单文件、解压总量和条目解压倍率采用与 ALCOMD VPM 安装相同的兜底限额。Core 及合同 53 项、VPM 模板 24 项和 ALCOMD 发布模板 36 项测试通过。独立 VRChat 资源扩展通过隔离环境启停回归。Chromium 测得两套模板的作者、关键词和许可证区块在桌面和窄屏等宽、等高且间距一致。本次验证使用本地构建。 [合同与验收](exec-plans/M6-extension-runtime.md#2026-12-06-扩展包作者许可证和关键词)

**2026-12-06：扩展逐版本显示文案及模板与 VPM 对齐。** 扩展包和单扩展源按现行 v1 使用 `displayName`、`description`、`localizations`，桌面在线安装按所选版本显示。扩展发布模板同步目录、菜单与语言规则，保留单扩展安装。扩展库和清单合同共 37 项、桌面 Chromium 13 项、发布模板 25 项通过。VRChat Resources 和 Discord Presence 两个 `0.2.0` 本地候选通过原生安装与各自功能定向测试。本次改动及候选保留在本地。 [合同与验收](exec-plans/M6-extension-runtime.md#2026-12-06-扩展展示文案与-vpm-列表对齐)

**2026-12-05：扩展包根清单已切换为 JSON `package.json`。** Core、构建工具、VRChat Resources、Discord Presence 和发布模板采用同一合同。Windows 上新版 Core 在隔离资料中安装通过两个独立扩展与两个 `1.0.0` 示例的实际归档，并拒绝旧布局。两个示例已发布，公开索引、安装链接、Release 附件校验和在线安装均通过。 [合同修订与验收](exec-plans/M6-extension-runtime.md#2026-12-05-根目录-json-清单合同修订)

**2026-12-05：扩展包和在线索引按无签名 v1 合同实施。** 扩展 ID 是唯一身份，卸载保留的数据由同 ID 重装接入，权限重新确认。同 ID、同版本的包内容冲突仍被拒绝。在线安装强制 ZIP SHA-256，Core 冻结并复核规范化包内容。VRChat Resources 与 Discord Presence 已重新构建并通过本地 Windows 原生安装验证，发布模板的无签名演示在本地通过浏览器验证。[实施与验收](exec-plans/M6-extension-runtime.md#2026-12-05-扩展身份与无签名包合同修订)

**2026-12-04：扩展发布模板及在线演示已发布。** 公开模板仓库 `ALCOMD/Template-Extension-Listing` 的 `main` 指向已验签的 `c731da04`。干净克隆使用 Discord Presence 和 VRChat Resources 的开发签名包生成了各自的 `index.json` 和安装页。5 组回归、工作流静态检查、Chromium 安装链接、复制地址和窄屏排版均通过。Core 经隔离 HTTPS 成功读取两份索引、下载验包并准备安装，同时核对 VRChat Resources 的两个仓库和六个模板。GitHub Pages 从独立 `demo` 分支部署演示，About 链接已设置。线上网页、索引和两个示例归档均与本地验收文件一致。[模板仓库](https://github.com/ALCOMD/Template-Extension-Listing) · [在线演示](https://alcomd.github.io/Template-Extension-Listing/) · [在线安装合同](../specs/extensions/source-v1.md)

**2026-12-04：去除随包 Discord 的配对通过 Windows 当前用户实包验收。** 本地签名配对 `1d9b601c`／`9e841305` 在 Windows Sandbox 通过手动更新、自动更新、已有 v4 资料保护和丢回执后的同事务离线恢复。三条实际迁移路径均保留启用过 Discord 的 v3 配置原文件，首启 v4 无已安装扩展，其余样本资料对账成功。[签名实包验收](exec-plans/M12-v35-handoff-contract.md#15-2026-12-04-discord-独立分发后的签名实包复验)

**2026-12-04：产品打包已移除 Discord，3.5.0 交接跳过 Discord 资料。** 用户需要时自行安装和配置独立扩展。Windows 的 3.5.0 交接程序 45 项、v4 初始化与原生迁移 18 项、打包和更新 20 项、扩展包校验 11 项通过。v3 桌面端检查、v4 定向严格 Clippy 和三个目标的无扩展发行载荷夹具通过。仓库检查在排除本地旧验收副本的源码快照中通过。[发行实现](exec-plans/M12-full-product-distribution.md#discord-独立分发2026-12-04) · [交接合同](exec-plans/M12-v35-handoff-contract.md)

**2026-12-03：普通 4.0.0 安装包交接通过 Windows 当前用户隔离实包验收。** 签名配对 `7b7d5f34`／`ca428623` 通过手动和自动更新、精确清理、已有 v4 资料保护，以及断网丢回执后恢复同一事务。独立桥接包和专用路由已取消。Windows 当前用户完整迁移，其余格式部署后尽力导入一次。正式发行仍需固定获批的 4.0.0 配对，并随普通安装包签发分离签名。[现行合同与验收](exec-plans/M12-v35-handoff-contract.md#14-2026-12-03-普通-400-安装包交接复验)

**2026-12-03：同一普通安装包的 Windows 全用户共存实包通过。** 两版 GUI 可启动，发起账号的示例项目成功导入，原 v3 程序和资料保留。Linux 通过 42 项定向测试及严格 Clippy。Linux AppImage／DEB 和 macOS 未重建配对整包做原生端到端验收。[现行配对的其他平台取证](exec-plans/M12-v35-handoff-contract.md#其他安装方式复验)

**2026-12-03：PR #22 已处理扩展权限、State1 审查意见及 CI 阻塞。** GUI 支持普通资源权限，State1 接受 64 字符模板声明键。Windows、Ubuntu 和 macOS 的托管 `Check` 与四项 CodeQL 已通过。Ubuntu 和 macOS 全量浏览器发现的 12 项失败均在隔离基线复现，经批准修正原有用例的路由、刷新动作及对话框入场时序断言。相关 Chromium 96 项与前端工作区检查通过。[实施与验收记录](exec-plans/extension-resource-registry.md)

**2026-12-03：固有资源注册和独立 VRChat 扩展已在隔离工作树实现。** Core 首启提供通用空白模板，VRChat 资源随扩展启停登记和撤下。仓库按固有区和用户区排序，原生导出按选定范围与顺序去重，TXT 仅供导入。Windows 隔离原生 IPC 已验证独立扩展的安装、启用和禁用。Windows 整仓测试 1,151 项通过、27 项忽略，Chromium 定向复验 94 项通过。格式、`cargo xtask check`、前端类型检查和生产构建通过。严格 Clippy 受基线五处测试 `unwrap` 阻挡，三平台 Hosted CI、CodeQL 和正式签名尚未执行。[实施与验收记录](exec-plans/extension-resource-registry.md)

**2026-12-03：资源和设置页签已接入子路由。** 父路径会在当前历史条目中替换为默认子页地址 `/resources/repositories` 和 `/settings/general`。直达、前进后退、侧栏归属、仓库详情返回、设置表单保留及原有加载边界已通过浏览器复验，GUI 检查和生产构建通过。扩展回归仅剩一项页头刷新图标断言，隔离 HEAD 夹具复现同一失败。[M7 实施记录](exec-plans/M7-official-gui-extension-ui.md#v3-包管理行为对齐)

**2026-12-03：设置关联和客户端接入全局导航等待。** 目标页签按交互意图预读，首读就绪直接显示，满 100ms 继续在目标页分区加载。离页释放列表和读取状态，设置表单和自动保存保存在设置外壳。浏览器复验覆盖 99/100ms、快速首帧、列表分别完成、取消与重入、原地刷新保留行。GUI 检查和生产构建通过。[M7 实施记录](exec-plans/M7-official-gui-extension-ui.md#v3-包管理行为对齐)

**2026-12-03：GUI 首读时序四项优化通过本地验证。** 导航到期即时反馈，包管理从点击开始计算展示预算并复用预读，日志首帧直接显示已就绪预读，AI 登记和连接数分阶段显示。GUI 检查和生产构建通过，85 项定向 Chromium 回归通过。[M7 实施记录](exec-plans/M7-official-gui-extension-ui.md#v3-包管理行为对齐)

**2026-12-03 历史验证：专用投递路由提案完成回环验证，后由普通安装包方案取代。** [投递提案](exec-plans/M12-v35-handoff-contract.md#13-2026-12-03-签名资产投递提案)

**2026-12-03：Windows 全用户的安装与共存实包冒烟通过。** 从 v3 版本号入口安装 v4 后，两个系统级程序分别启动，发起账号的示例项目也成功导入。Linux 现行桥接的 9 项定向测试通过，覆盖 AppImage 并排发布和同名目标保护。Linux AppImage／DEB 与 macOS 的原生更新冒烟按已批准的验收范围跳过，原因和回执见记录。公开签名资产按平台和格式的路由待定案。[安装与共存冒烟](exec-plans/M12-v35-handoff-contract.md#12-2026-12-03-安装与共存冒烟)

**2026-12-03：Windows 当前用户的 3.5.0 → v4 隔离实包验收通过。** 本地签名配对 v3 `3a188c68`／v4 `8dc2910d` 重建了安装包和桥接包。点击版本号更新、后台自动更新后正常重启、精确清理、断网丢回执后恢复同一事务全部通过。已有独立 v4 的保护和 stable 拒绝签名预发布也通过。[交接验收记录](exec-plans/M12-v35-handoff-contract.md#11-2026-12-03-windows-当前用户实包验收)

**2026-12-03：Windows 当前用户的独立 v4 保护和 stable 拒绝预发布实包用例通过，完整迁移待复验。** 测试配对 `056b375e`／`7a9999d0` 从真实版本号入口完成安装、导入和首次 Core 健康核对，第二次初始化器核验失败，旧程序退休和资料清理未开始。交接 helper 已修复 NTFS 删除挂起误判，50 项测试通过。v4 初始化器在记录摘要前准备 Core 首启必需的空扩展目录，9 项 Windows 初始化器定向测试通过。修正后的签名配对仍需复验手动和自动完整交接、精确清理及丢回执恢复。[交接合同与验收记录](exec-plans/M12-v35-handoff-contract.md)

**2026-12-02：3.5.0 的 v4 交接已接入原有更新流程，待新实包复验。** 沿用自动更新和点击版本号手动更新，移除独立交接界面。所有者允许 3.5.0 DEB 启用已有更新控件，系统包部署照常执行。没有明确转移许可的凭据和 Discord 资料跳过导入并保全来源。早一轮隔离配对 `0e900371`／`7a9999d0` 完成 v4 安装、资料导入和 Core 核对，随后旧程序退休阶段未完成，资料清理未开始。该轮使用独立交接界面，之后的用例未启动。[交接合同与验收条件](exec-plans/M12-v35-handoff-contract.md)

**2026-12-02：3.5.0 → v4 的范围修订已落实到两个工作区，新实包矩阵待验收。** Windows 当前用户仍执行完整迁移及获批清理。Windows 全用户、Linux AppImage／DEB 和 macOS 部署普通 v4 后只为发起账号尝试一次自动导入，已有 v4 资料或导入失败时静默跳过，旧程序由用户自行卸载。独立 DEB 的旧包恢复来源已移出验收范围；分平台签名资产投递仍是公开上线前置项。下列 12 月 1 日结果属于之前的合同及候选。见[现行交接合同及定向检查](exec-plans/M12-v35-handoff-contract.md#10-2026-12-02-范围修订实施)。

**2026-12-01：3.5.0 → v4 本轮交接阻塞修复完成，Windows 当前用户和 Linux AppImage 的必要原生复验通过。** 最终签名配对为 v4 `29f93714`、原 v3 `8953fb5d`，临时信任源码为 `c90968e5`；已修复路径、宿主、Core 登记、仓库核对和 Inno 异步卸载收尾。Windows 正常交接、保护独立 v4、丢回执离线恢复和 stable 拒绝 alpha 四项通过；Linux 正常交接、同事务保留后续业务变化和新请求拒绝覆盖三项通过。源 helper 的 Windows 65+2 项、Linux 58+2 项测试及受影响严格检查通过，v4 沿用 15 项 Windows、8 项 Linux 定向证据。旧失败、恢复程序和来源资料、外部工程及未知项均保留；本轮清理只处理获确认对象。Windows 全用户、DEB、macOS、完整故障矩阵、正式信任实包及 M12 仍未完成；未重跑整仓、Hosted CI 或 CodeQL，没有推送、发布或修改正式信任和真实端点。[修复、失败保全与复验记录](testing/v35-handoff-fixes-20261201.md)

**2026-12-01：3.5.0 → v4 原生交接测试未通过。** 固定 v4 `cd7cc11e` 与原 v3 `05f0260c`，在所有者另行授权的隔离检出和临时测试信任下完成工程包构建。Windows 优化版源 helper 在 ACK 前约 0.42 秒被普通路径与 `\\?\` 路径的错误比较阻断；Linux AppImage 已通过真实 GUI 握手并运行桥接、初始化器，但因扩展宿主被定位到错误目录而返回 `PackageInvalid / ENOENT`。stable 拒绝合法签名 alpha 目标的产品断言通过，控制器收尾错误单独保留。两平台失败后的源程序、业务资料、外部项目、备份及未知项保全对账通过，未创建正式 v4 状态。依赖正常升级的故障恢复、拒绝覆盖和跨账号清理矩阵尚未执行，DEB 完整交接和 macOS 原生链也未验收。本轮只修正测试准备与夹具，未修复产品；测试结果不包含其他任务随后产生的工作区变更。测试准备的签名提交已按独立授权完成，未推送、发布或修改正式信任与真实端点；M12 未完成。[原生测试与两处阻塞](testing/v35-handoff-native-20261201.md)

**2026-12-01 实施阶段记录（后续测试准备前）：3.5.0 交接合同与原 v3 仓库开发已获批准，主要交接代码已实现。** 自动迁移唯一来源改为 3.5.0，旧资料转换、恢复和旧实例清理归其交接程序；v4 保留手动导入及独立桥接包中的现行格式初始化器。旧自动命令、旧打包入口和普通 v4 的旧事务首启门禁已移除，由 Core 启动锁及目标外暂存、无覆盖原子发布替代。源交接程序最终 57 项库测试、2 项 CLI 测试、严格 Clippy、helper/GUI 编译检查及此前 5 项前端回归通过，最终 Windows helper 静态 CRT 与系统 DLL 门禁通过；跨账号收尾、无来源账号显式确认和已核对阶段恢复已接线，Core 健康判定严格核对完整性与外键结果。v4 受影响包严格 Clippy、架构、元数据与格式检查通过，新 Inno 模板实际编译通过。完整工作区回归在磁盘不足恢复后为 1,126 passed / 7 failed / 24 ignored；端点争用项单独串行复验通过，仍有既有 CLI `plan get` 与 `expectedRevision` Schema 必填断言两处确定失败，本轮未改这些合同或断言。Mac 受控清理代码在所有者追加授权后完成，受保护持久缓存、清单删除、源 helper 删除后的恢复和空根收尾已接线；隔离夹具、平台权限矩阵与实际 Mac 专属模块交叉类型检查通过，原生清理尚未验收，未知及漂移对象保留并记录。下述旧候选不作为新合同证据。Linux/macOS 完整原生链、同源签名实包和真实冻结版升级仍未验收。未提交、推送、发布或修改真实端点与签名材料，M12 未完成。[获批合同与实施记录](exec-plans/M12-v35-handoff-contract.md)

**M12 正在补齐 Windows MSI 与微软商店 MSIX。** 4.0.0 首发要求三平台六格式。新增格式面向 Windows 11 x86_64，MSI 支持当前用户与全用户，商店 MSIX 使用同一账号资料目录。WinGet 社区源计划复用官网 MSI，商店版由 `msstore` 源获取。公开发行待同源实包、商店认证和审批。[实施计划与审批矩阵](exec-plans/M12-full-product-distribution.md#windows-msi-与微软商店-msix)

本轮继续在 M12 内处理 v3 与 v4 独立共存、v4 内置手动选择性导入和冻结 v3 应用内更新交接。Core 导入功能、GUI 入口、三种来源及默认目录规则已接线；定向验证见 [阶段检查](exec-plans/M12-full-product-distribution.md#2026-11-30-独立共存与主动导入阶段检查)。旧实例[清理范围](exec-plans/M12-full-product-distribution.md#2026-11-30-已批准的冻结版应用内更新清理范围)已获批，当前用户范围接入旧卸载器、逐项资料清理及指定 WebView 缓存目录清理；全用户旧程序等待其他账号迁移后卸载。新签名实包、跨账号完成证明与原生端到端矩阵尚未执行，因此当前里程碑未完成。

所有者进一步明确：独立安装的 v3 和 v4 相互无关；v4 通用手动导入当前支持 v3、ALCOM 和 VCC，自动迁入及 v3 清理仅属于从 v3 应用内发起的独立桥接安装器。当前工作树已将普通导入功能、Core、Bootstrap 与桥接专用程序分开，并调整签名桥接清单；Windows 定向测试与检查通过。Linux 原生构建、同源签名实包及三平台交接仍未验收。[职责边界与阶段验证](exec-plans/M12-full-product-distribution.md#2026-11-30-桥接安装器与普通-v4-职责分离)

单应用 MSIX 候选 `f3c9f243` 已验签并快进。三种 Windows 工程包同源组装，三平台 Hosted CI、各 768 项 Chromium、四项 CodeQL 和 WinGet 清单结构均通过。Win11 验收了两种范围的静默 MSI 首装、CLI 冷启动、修复和卸载保全。同源 WACK XML 整体通过，留有一项可选进程启动 API 检查。开发 MSIX 已侧载，包内和包外 CLI 冷启动仍超时。Partner Center 已保留 `ALCOMD` MSIX 草稿及 Store ID `9N7ZJ7RDNP44`。MSI 版本升级、Win11 跨渠道切换和私有商店认证仍待完成。[Windows 工程包证据](exec-plans/M12-full-product-distribution.md#2026-11-29-单应用-msix-工程候选) · [Hosted CI](https://github.com/ALCOMD/ALCOMD/actions/runs/46228503564) · [CodeQL](https://github.com/ALCOMD/ALCOMD/actions/runs/46228503187)

签名候选 `36f6ac36` 完成了 Windows 三种工程包组装及四项 CodeQL。开发 MSIX 通过侧载和 `Desktop` 激活。冷启动仍在包内登记路径校验失败，已核对已知目录、文件句柄和包内 SID 查询差异。Windows Hosted 的外部 Node 和 Rust SDK 并行冷启动超过五秒，待同源复验。[包内诊断](exec-plans/M12-full-product-distribution.md#2026-11-29-msix-包内登记权限复验) · [Hosted CI](https://github.com/ALCOMD/ALCOMD/actions/runs/46239829292) · [CodeQL](https://github.com/ALCOMD/ALCOMD/actions/runs/46239829382)

后续签名候选 `daa3aa62` 通过隔离 Win11 的开发 MSIX 包外 CLI、安装别名和桌面冷启动，以及同载荷外层版本更新和资料保全。三渠道六个方向均通过静默拦截、卸载后切换及资料读回。三平台 Hosted CI 各通过 768 项 Chromium，Windows 外部 Node 和 Rust SDK 验收及四项 CodeQL 通过，同源 WACK XML 总体通过。断网 WinGet 双范围 MSI 安装、按精确身份卸载和资料保全通过。来宾中 WinGet 将当前用户 MSI 列为全用户范围，普通桌面下的 WinGet 范围识别仍待复验。交互式切换和商店认证仍待完成。[同源工程包与冷启动复验](exec-plans/M12-full-product-distribution.md#2026-11-29-windows-cng-同源冷启动复验) · [Hosted CI](https://github.com/ALCOMD/ALCOMD/actions/runs/46243521979) · [CodeQL](https://github.com/ALCOMD/ALCOMD/actions/runs/46243521831)

此前的四格式工程候选 `f5416dc6` 通过三平台 Hosted、各 768 项 Chromium、DMG 只读载荷复验和四项 CodeQL。Win10 和 macOS 原生测试按决定跳过，既有 Win11 桌面用例仍按原范围记录。[Hosted CI](https://github.com/ALCOMD/ALCOMD/actions/runs/46182666372) · [CodeQL](https://github.com/ALCOMD/ALCOMD/actions/runs/46182666536)

主仓候选 `807b55b6` 通过本地整仓检查、三平台 Hosted CI 和四项 CodeQL，本机和各 Hosted 平台均通过 765 项 Chromium。15 笔提交逐笔验签后普通快进。同源 AppImage 和 DEB 完成冻结 v3.4.0 的提交与回滚交接，AppImage 打包入口也通过文件权限拒绝用例。[同源验收记录](exec-plans/M12-full-product-distribution.md#2026-11-28-807b55b6-同源工程包与验收) · [Hosted CI](https://github.com/ALCOMD/ALCOMD/actions/runs/46085415285) · [CodeQL](https://github.com/ALCOMD/ALCOMD/actions/runs/46085414983)

同源 Windows Inno 工程包通过载荷验签、Win11 双范围安装、WebView2 和卸载保全。全用户更新在保留签名包、解包暂存、桌面重启和提交意图落盘后均通过磁盘满恢复复验。Win11 标准账号交互式 UAC、双向安装范围转换、讲述人实际朗读和 125% 缩放按所有者决定延期，结果记为未执行。

`807b55b6` 另通过 Win11 四组同范围 Unicode PATH 升级和九项 Updater 离线检查。同源 AppImage 与 DEB 各通过九项 Ubuntu 22.04 回环 HTTPS 发行演练，覆盖验签、撤回与同摘要恢复。[同源验收记录](exec-plans/M12-full-product-distribution.md#2026-11-28-807b55b6-同源工程包与验收)

同源 AppImage 在 Ubuntu 22.04 的原生 WebKit「关于」页通过检查、下载、取消和确认整包替换重启。换位前后两处磁盘满均通过恢复复验，新版 FUSE 和 Core 读回测试工程。

`807b55b6` 已通过冻结 v3.4.0 的隔离迁移清理对账，覆盖 Windows 当前用户和全用户安装，以及 Ubuntu DEB 和 AppImage。Windows 两种范围均验证旧程序与对应登记的精确卸载，冷启后读回工程和备份目录。Linux 另验证仓库、模板与 Unity 登记。工程、备份和无关第三方入口均按各夹具保存范围核对保全。[Windows 对账](exec-plans/M12-full-product-distribution.md#2026-11-28-windows-807b55b6-同候选迁移清理对账) · [Linux 对账](exec-plans/M12-full-product-distribution.md#2026-11-28-linux-隔离实例迁移与清理对账)

主仓候选 `9eba5b98` 的本地整仓、Chromium、三平台 Hosted CI 和四项 CodeQL 均通过。已从同一签名源码重建 Inno、AppImage 和 DEB。Inno 通过 Win11 两种安装范围、WebView2、卸载保全，以及当前用户磁盘满诊断和同包重试。[Windows 同源实包](exec-plans/M12-full-product-distribution.md#2026-11-27-9eba5b98-windows-同源实包复验) · [Hosted CI](https://github.com/ALCOMD/ALCOMD/actions/runs/45974897471) · [CodeQL](https://github.com/ALCOMD/ALCOMD/actions/runs/45974897091)

同一 `9eba5b98` Inno 另通过 Win11 全用户更新的两处磁盘满验收。保留签名包前和暂存新版时均保全旧版及资料，释放空间后用同包升级，原账号下次启动时登记新版 Core 并重开原工程。`49a3d526` 的 Bootstrap 经同样的隔离 Inno 复验，两处均能报告磁盘空间不足。已有目标目录时仍拒绝更新并保全原件。[全用户磁盘满复验](exec-plans/M12-full-product-distribution.md#2026-11-27-windows-全用户整包更新磁盘满复验)

全用户磁盘满诊断修复 `49a3d526` 已逐笔验签并快进至主仓 `main`。本机整仓、三平台 Hosted CI 和四项 CodeQL 均通过。本机及各 Hosted 平台各通过 765 项 Chromium。Win11 在桌面启动和提交意图落盘后的故障复验均通过，原下载删除后仍可用保留的签名包恢复并在新版重开同一工程。[原生复验](exec-plans/M12-full-product-distribution.md#2026-11-27-windows-全用户整包更新磁盘满复验) · [Hosted CI](https://github.com/ALCOMD/ALCOMD/actions/runs/46016326613) · [CodeQL](https://github.com/ALCOMD/ALCOMD/actions/runs/46016326331)

Windows Inno 的签名修复 `7b7522b5` 已通过 Win11 四组同范围实包复验，覆盖 Unicode PATH、升级保留注册表原值与类型，以及卸载按归属处理。用该候选的生产打包入口组装工程包后，两种安装范围的既有等效条目用例再次通过。六笔提交逐笔验签后快进至主仓 `main`。本地整仓、三平台 Hosted CI 和四项 CodeQL 均通过，本机和三个 Hosted 平台各通过 765 项 Chromium。双向安装范围转换的原生交接仍待验收。[Windows 同范围 PATH 复验](exec-plans/M12-full-product-distribution.md#2026-11-28-windows-同范围-path-升级与卸载) · [Hosted CI](https://github.com/ALCOMD/ALCOMD/actions/runs/46040897008) · [CodeQL](https://github.com/ALCOMD/ALCOMD/actions/runs/46040896312)

已从同一 `9eba5b98` 签名源码组装 Ubuntu 22.04 的 AppImage 与 DEB，解包后均重新验签。原生 FUSE、DEB 安装与卸载、两档 WebKit 缩放及键盘焦点均通过。[9eba5b98 Linux 同源实包](exec-plans/M12-full-product-distribution.md#2026-11-27-9eba5b98-linux-同源实包复验)

已从主仓签名候选 `7b7522b5` 重建 Windows Inno、Ubuntu 22.04 AppImage 和 DEB 三种同源工程包。Inno 通过 Win11 两种安装范围、真实 WebView2、卸载保全与同范围 Unicode PATH 升级。Linux 两种包通过解包验签、实际 Core 与 WebKit、GTK 两档缩放及清理，并各通过九项隔离发行演练。[7b7522b5 同源工程实包](exec-plans/M12-full-product-distribution.md#2026-11-28-7b7522b5-同源工程实包)

`7b7522b5` 的 AppImage 与 DEB 均完成逐 ELF 的 `GLIBC_2.34` 核对。AppImage 通过直接移除后的冷启动拒绝、显式重绑、账号资料保全和换位后磁盘满恢复。DEB 通过双账号升级、重装、同数据版本回退、remove 与 purge，以及解包磁盘满、只读卷、下载截断和配置触发器中断恢复。两种格式在同机时均保留对方已登记的 Core，且 DEB purge 后便携 CLI 仍可冷启动并读回工程。同摘要 AppImage 另在 Ubuntu 24.04 通过 FUSE、WebKit 和 CLI 冷启动冒烟。正式候选继续按 A-017 放行。[Linux 生命周期补验](exec-plans/M12-full-product-distribution.md#2026-11-28-7b7522b5-同源工程实包)

`7b7522b5` 的 DEB 与 AppImage 通过合成签名健康证明和实际 v3.4.0 冻结版交接。Ubuntu 24.04 分别复验了回滚重开旧版、提交启动新版、资料保全和测试清理。AppImage 通过分离签名归档交接，DEB 通过离线 APT 交接。[Linux 冻结版交接复验](exec-plans/M12-full-product-distribution.md#2026-11-28-7b7522b5-同源工程实包)

`7b7522b5` 同源 Inno 的全用户更新通过保留签名包前、暂存新版时、桌面重启和提交意图写入后的有界 NTFS 磁盘满复验。复验了旧版重开、签名原件保全、释放空间后恢复同一事务，以及新版 WebView2 和 Core 读回原工程。同源 Updater 用实际工程包通过九项离线验签、反重放和重试检查。两个范围各通过 15 项同版本修复检查，覆盖缺件恢复、保全原卸载记录、故障解除后重试及精确卸载。标准账号交互 UAC 仍待验收。[Windows 故障与修复复验](exec-plans/M12-full-product-distribution.md#2026-11-28-7b7522b5-同源工程实包)

签名工程候选 `a70c181e` 已通过同源 Inno、AppImage 和 DEB 组装及安装态桌面复验。Windows 11 的两种安装范围均验证 Unicode 目录安装、CLI 冷启动、WebView2 和卸载保全。Ubuntu 22.04 验证 AppImage FUSE、DEB 安装、两档缩放与 AppImage 的 Orca 朗读。含同一打包代码的主仓候选 `696953b1` 通过本地整仓、Chromium、三平台 Hosted CI 与四项 CodeQL。[同源原生资产组装](exec-plans/M12-full-product-distribution.md#2026-11-27-同源原生资产组装)

Windows 11 Sandbox 的当前用户和全用户夹具已验证 Core 安装登记、外部 CLI 冷启动、账号隔离和卸载保留状态。Ubuntu 22.04 x86_64 隔离环境已原生编译七个发行组件，产物最高要求 `GLIBC_2.34`。[Windows 登记及 Ubuntu 构建记录](exec-plans/M12-full-product-distribution.md#2026-11-25-windows-core-安装登记)

Windows 已在两套隔离环境用 `25afa078` 的同一个全 Release Inno 夹具通过当前用户和全用户安装。验收覆盖 CLI 和 GUI 首启、签名篡改拒绝、同账号四个 CLI 接入同一 Core、注销登记以及卸载保留资料。[Windows 双范围验收](exec-plans/M12-full-product-distribution.md#2026-11-25-windows-全用户安装首次启动)

Windows 11 的产品 Inno 已使用同一个 `e79db74f` 离线签名载荷验收永久 AppId 和两种安装范围。当前用户卸载会拒绝正在使用的 Core 和篡改清单，正常卸载注销该账号并保留状态库。全用户安装按账号初始化，卸载后保留各账号资料。[Windows 产品 Inno 双范围](exec-plans/M12-full-product-distribution.md#2026-11-25-windows-产品-inno-双范围)

Windows 双范围 PATH 与开始菜单快捷方式已用主仓候选 `62b6f562` 的完整 Inno 实包通过 11 项原生验收。覆盖 AUMID、第三方入口保全、精确卸载、`/NOICONS`、稳定 CLI 冷启动、Core 登记和 Updater 入口。跨范围转换、同范围更新和其他系统入口继续按实施计划验收。[Windows 产品 Inno 双范围](exec-plans/M12-full-product-distribution.md#2026-11-25-windows-产品-inno-双范围)

Windows 签名候选 `72a85893` 的同一个 Inno 实包通过两种安装范围的 12 项原生检查。全用户卸载会拒绝任一仍使用 Core 的账号，已经持有维护锁时也拒绝旧 Core 首启。正常卸载保留两个普通账号的资料与登记。当前用户卸载只注销该账号登记，保留资料和未知文件。[Windows 跨账号卸载](exec-plans/M12-full-product-distribution.md#2026-11-25-windows-跨账号卸载)

Ubuntu 22.04 用签名候选 `25afa078` 复验了原生 AppImage 挂载、DEB 安装和卸载、Tauri 窗口及 Core IPC。[Ubuntu 同候选原生夹具](exec-plans/M12-full-product-distribution.md#2026-11-25-ubuntu-2204-同候选原生夹具)

Ubuntu 22.04 的产品 DEB 已通过原生首装、解包中断恢复、逐账号升级和同数据版本下的 APT 回退。两套签名测试包验证了 CLI、真实 GUI、外部 SDK、坏签名与不安全登记拒绝、双账号设置保全及 purge 后数据库摘要一致。[Ubuntu 产品 DEB 升级与回退](exec-plans/M12-full-product-distribution.md#ubuntu-2204-deb-跨版本登记与回退)

Ubuntu 22.04 的 DEB 另通过实际配置阶段的中断恢复。中断正在运行的系统图标触发器后，原生命令重新生成缓存，Core 冷启动并重开原工程，用户资料保全。[DEB 配置触发器中断复验](exec-plans/M12-full-product-distribution.md#2026-11-27-deb-配置触发器中断复验)

Ubuntu 22.04 的隔离签名 DEB 补验了解包时真实磁盘满和安装卷只读。两次均保留旧版程序、登记和资料，旧 Core 可重开原工程。排除故障后，APT 用同一包升级，新 Core 读回原工程和设置，purge 保全资料。[DEB 解包存储故障复验](exec-plans/M12-full-product-distribution.md#2026-11-27-deb-解包存储故障复验)

同一对 DEB 另通过 Ubuntu 22.04 的 APT 下载中断验收。回环测试源发送 1 MiB 后断开，旧版安装和资料保全。恢复完整响应后，APT 沿用原签名索引升级，新 Core 读回原工程和设置。[DEB 下载中断复验](exec-plans/M12-full-product-distribution.md#2026-11-27-deb-下载中断复验)

Ubuntu 22.04 的 `49b25485` 工程 DEB 通过缺失必需依赖的首装验收。WebKitGTK 实际缺失时，APT 在修改包状态前拒绝安装。提供 Ubuntu 官方依赖后，同摘要 DEB 安装、动态库解析和 Core 冷启动均通过。[DEB 缺失依赖复验](exec-plans/M12-full-product-distribution.md#2026-11-27-deb-缺失依赖复验)

Ubuntu 22.04 的产品 AppImage 使用签名源码 `b324627e` 与隔离测试密钥，验证原生 FUSE、真实桌面首启、独立 SDK 冷启动、移位拒绝与主动重新绑定。可选 CLI 集成继续按发行矩阵验收。[Ubuntu 产品 AppImage 首启](exec-plans/M12-full-product-distribution.md#2026-11-25-ubuntu-产品-appimage-首启)

Ubuntu 22.04 的 AppImage 整包更新与中断恢复已通过 10 项原生工程检查。验收覆盖同路径原子替换、实际进程终止、篡改拒绝、删除原下载后的恢复，以及新版 AppImage 经原生 FUSE 打开并读回原工程。后续干净 Release 的外部 Rust SDK 冷启动单次通过，用时 817 毫秒。[AppImage 整包更新](exec-plans/M12-full-product-distribution.md#2026-11-26-ubuntu-产品-appimage-整包更新) · [完整 Linux 发行候选](exec-plans/M12-full-product-distribution.md#2026-11-26-ubuntu-完整-appimage-与-deb-原生验收)

AppImage 可选 CLI 集成已用完整 Release 候选在真实 WebKit「关于」页验收启用、修复、取消更新、确认替换重启及移除。DEB 同源候选通过离线 APT 首装、双账号升级、dpkg 中断恢复、同数据版本回退、移除和 purge，两账号资料保全。外部 Rust SDK 的两次首次冷启动为 870 和 1076 毫秒。[完整 Linux 发行候选](exec-plans/M12-full-product-distribution.md#2026-11-26-ubuntu-完整-appimage-与-deb-原生验收)

新建的 Ubuntu 22.04 x86_64 WSL 2 实例已复验 AppImage 首启。用此前的签名 DEB 另通过三项双格式归属检查，覆盖双向接管拒绝与 `dpkg purge` 后资料保全。[Ubuntu 双格式归属](exec-plans/M12-full-product-distribution.md#2026-11-25-ubuntu-产品-appimage-首启)

v4 更新声明、HTTPS 下载、有界暂存和持久防重放已接入。Windows 11 Sandbox 通过 9 项 HTTPS 验收，覆盖下载中断、四进程竞争与回执保全。另通过 6 项签名响应接力检查，覆盖原始声明与资产的离线复验。平台安装提交和回滚继续按阶段 3 实施。[更新声明、下载与暂存核验](exec-plans/M12-full-product-distribution.md#v4-更新声明离线核验)

Windows 当前用户的更新暂存与只读数据预检通过 9 项原生检查。完整签名源码 `f75808a9` 的 Inno 源版本包验证了安装维护锁、内外摘要、数据预检、中断后重试以及原程序、登记和数据库保全。全用户范围还复验了同一实包的六项卸载互斥。[Windows 当前用户更新预检](exec-plans/M12-full-product-distribution.md#2026-11-25-windows-当前用户更新预检)

Windows 当前用户的版本切换和提交恢复已通过原生验收。完整 Release 源版 `b95e132f` 和版本派生 `6a79c90e` 通过 8 项正常升级和 11 项中断恢复检查，覆盖实际终止、签名篡改、登记占用、新版 WebView2 窗口、原工程重开和卸载资料保全。[Windows 当前用户版本切换与恢复](exec-plans/M12-full-product-distribution.md#2026-11-25-windows-当前用户版本切换与恢复)

Windows 全用户切换使用签名源码 `d1555aa3` 的断网夹具通过 6 项正常升级和 8 项中断恢复检查。修复源码 `20a9d8f7` 另通过 6 项不同 SID 的传输及升级检查和 8 项实际终止与恢复复验。两个账号在一次连接内分别接入新版 Core 并保留资料。干净 Release 的首次冷启动和交互凭据提升另验。[Windows 全用户版本切换与中断恢复](exec-plans/M12-full-product-distribution.md#2026-11-26-windows-全用户版本切换与中断恢复)

Windows 同范围缺失文件修复已通过两种 Win11 安装范围验收。同一 `310065bf` 完整 Inno 实包在两种范围各通过 8 项自定义目录检查，覆盖 Unicode 与空格目录、缺失卸载登记后的修复、Core 冷启动和卸载归属。Win10 与双向范围转换继续验收。[Windows 修复与转换维护锁](exec-plans/M12-full-product-distribution.md#2026-11-26-windows-同范围修复与转换维护锁)

Win11 当前用户的签名整包升级发现 Inno 与 Bootstrap 的自定义根暂存路径不一致。修正后，同源完整实包通过 7 项正常升级和 10 项实际中断恢复，原安装根、项目和无关文件均保全，新版 WebView2 与 CLI 正常接回 Core。[Windows 自定义目录整包升级](exec-plans/M12-full-product-distribution.md#2026-11-27-windows-当前用户自定义目录整包升级)

Win11 全用户签名完整包在已有管理员会话通过 9 项自定义目录正常升级，文件占用和进程终止恢复各通过 12 项。在同一安装根恢复并由原账号重开，机器入口与资料保全。真实标准账号的交互 UAC 另验。[Windows 全用户自定义目录升级](exec-plans/M12-full-product-distribution.md#2026-11-27-windows-全用户自定义目录整包升级)

`bffef439` 的同一完整包通过双向范围转换的拒绝与源范围保全复验。缺少确认或发起身份已提升时保留原范围、系统入口和账号资料。独立 Win11 Sandbox 的默认 UAC 状态实测为 `EnableLUA=0`。正向转换和标准账号的交互 UAC 仍待在启用 UAC 的完整客户端验收。[范围转换与 UAC 环境核对](exec-plans/M12-full-product-distribution.md#2026-11-27-windows-安装范围转换拒绝复验)

Win11 隔离夹具已通过协议登记和移除的中断恢复，以及七种第三方抢先改写的时序。完整 Inno 候选 `2a1f93b9` 用 Sandbox 登录账号在当前用户和全用户两种范围验证了真实 Shell 冷启动、单窗口转发和卸载清理。标准账号及双向范围转换继续验收。[Windows 协议事务复验](exec-plans/M12-full-product-distribution.md#2026-11-27-windows-协议事务并发复验)

Windows Inno 已接入 WebView2 作用域检测、在线 Bootstrapper 和可选离线 Standalone。隔离 Win11 验证了已有运行时、坏摘要和提升范围保护。两种工程包已编译，离线包超过冻结 v3 更新器的 256 MiB 上限。Win10 22H2 的标准账号已通过系统 UAC 取消探针，完整部署与正向提权交接另验。[WebView2 前置部署](exec-plans/M12-full-product-distribution.md#2026-11-26-windows-webview2-前置部署)

新的断网 Win10 22H2 来宾已到首次设置的区域页面，关停后虚拟盘结构检查通过。`bffef439` 的在线与离线包已备齐。按所有者许可暂缓人工账号设置及该来宾的完整实包验收，发版条件继续有效。[Win10 环境与候选](exec-plans/M12-full-product-distribution.md#2026-11-27-windows-10-22h2-隔离环境)

Windows 和 AppImage 的「关于」页已接入产品更新。三项 Chromium 用例覆盖用户确认前保留当前进程、取消下载和恢复确认。Windows 签名夹具另通过 8 项真实 WebView2 检查，覆盖仅检查声明、下载保留原版、取消确认、自动安装重启及新版 Core 读回原工程。Windows 正式包签名前须核对两只 Microsoft x64 CRT 的固定摘要。[应用内产品更新](exec-plans/M12-full-product-distribution.md#2026-11-26-应用内产品更新)

Windows 签名源码 `12057897` 的完整 Inno 与临时迁移载荷通过合成签名和摘要配对。Win11 Sandbox 的两种安装范围共通过 8 项原生检查，覆盖惰性暂存、重试、未知目录保全及缺少有效迁移日志时拒绝启用。完整冻结版更新交接继续验收。[Windows 桥接程序双范围暂存](exec-plans/M12-full-product-distribution.md#2026-11-26-windows-桥接程序双范围暂存)

Windows 桥接启用现在可以复用原迁移日志恢复。Win11 隔离 Inno 夹具在两种范围各实际终止两次进程，复验原生卸载登记、活动版本、Shell 入口和无关文件保全，共 8 项通过。同源完整实包再通过双范围暂存的 8 项检查。原账号的数据提交和启用仍待冻结版交接验收。[安装程序中断恢复](exec-plans/M12-full-product-distribution.md#安装程序中断恢复)

冻结 Windows 更新器的外层 EXE 和出包入口已实现。全用户桥接由每个账号迁移自己的资料，确认无旧资料的账号也可独立初始化。Win11 安装脚本覆盖机器首启门禁的发布时序及卸载，真实双账号交互和冻结更新器外层验签仍待验收。[冻结 Windows 更新器入口](exec-plans/M12-full-product-distribution.md#冻结-windows-更新器入口与逐账号首启)

Windows 签名源码 `b605e19b` 的完整 Inno 与配套迁移载荷已在断网 Win11 标准账号通过冻结 v3.4.0 实际首启、惰性暂存、迁移副本上的项目读写、提交前回滚及 v3 桌面重开。全用户实包验证尚未迁移的标准账号无法登记 Core 或创建数据。同包两种安装范围均通过 Core RPC、CLI、WebView2、MCP 和第一方扩展的原生健康检查。[冻结 Windows 更新器入口](exec-plans/M12-full-product-distribution.md#冻结-windows-更新器入口与逐账号首启)

同一 Windows 外层桥接包在 Win11 标准账号通过取消保全和从预检到 v4 激活的提交，并独立通过原 v3 公钥的离线分离签名验证。冻结 v3.4.0 更新器已通过当前用户及全用户 beta 的实际下载、启动与取消，并拒绝同名旧资产的签名。全用户原账号的交互 UAC 和迁移提交继续验收。[外层桥接验收](exec-plans/M12-full-product-distribution.md#冻结-windows-更新器入口与逐账号首启)

Linux 同源候选 `310065bf` 的 AppImage 和 DEB 在 Ubuntu 22.04 均通过原生桌面、Core、CLI、MCP 和第一方扩展健康检查。两种完整工程包已在 Ubuntu 24.04 验证从真实冻结 v3.4.0 回滚、提交与旧资料保全。DEB 经 APT 交接，AppImage 通过验签的独立桥接归档和实际 FUSE 交接。[Linux 冻结版桥接](exec-plans/M12-full-product-distribution.md#2026-11-26-linux-冻结版桥接入口)

同一 `310065bf` 的 AppImage 和 DEB 各 8 个发行 ELF 已逐文件验证，最高要求 `GLIBC_2.34`。Ubuntu 24.04 的 `GLIBC_2.38` 样本按 `GLIBC_2.35` 上限被拒绝。[Linux 发行 ELF 扫描](exec-plans/M12-full-product-distribution.md#2026-11-27-linux-发行-elf-扫描)

Ubuntu 22.04 已用 `310065bf` 的签名 AppImage 通过原生 Orca 读屏冒烟。项目搜索、列表视图和创建项目支持键盘聚焦，系统读屏器正确朗读并生成合成音频。[Linux 读屏验收](exec-plans/M12-full-product-distribution.md#2026-11-27-linux-orca-读屏冒烟)

与完整 Windows Inno 同源的 Linux 工程包 `2a1f93b9` 已通过 Ubuntu 22.04 的双格式原生健康、逐个 ELF 扫描和 AppImage Orca 复验。Ubuntu 24.04 也通过同摘要 AppImage、DEB 从真实冻结 v3.4.0 回滚与提交的实包验证。[Linux 同源工程包复验](exec-plans/M12-full-product-distribution.md#2026-11-27-linux-同源工程包复验)

同源 AppImage 与 DEB 在 Ubuntu 22.04 通过 GTK 100% 和 200% 启动缩放。真实 WebKit 窗口像素尺寸翻倍，三个项目控件的 Tab 顺序一致。[Ubuntu 原生 GTK 缩放复验](exec-plans/M12-full-product-distribution.md#2026-11-27-ubuntu-原生-gtk-缩放复验)

`2a1f93b9` 的 Windows Inno 在隔离 Win11 已通过系统高对比切换和三个项目控件的 Tab 焦点复验。`9eba5b98` 复验确认来宾能录到对照音及 Windows 合成语音。讲述人显式选中远程音频后，读取项目控件和标准按钮仍未取得朗读回执。独立缩放探针确认该远程会话的 WebView2 是 96 DPI，系统设置未提供缩放入口。讲述人实际朗读和 125% 缩放仍待完整桌面验收。[Windows 播放回环与系统缩放复验](exec-plans/M12-full-product-distribution.md#2026-11-28-windows-讲述人播放回环复验)

同一 Windows Inno 工程包也已通过 Win11 的系统浅色、深色和恢复浅色复验，同一个 WebView2 窗口持续运行，深色下三个项目控件仍可聚焦。[Windows 原生明暗主题复验](exec-plans/M12-full-product-distribution.md#2026-11-27-windows-原生明暗主题复验)

M12 首批工程候选 `5d58b43b` 已快进到远端 `main`。本机、Windows Hosted 和 Ubuntu Hosted 的整仓检查均通过，三处 Chromium 各通过 762 项，四项 CodeQL 也通过。macOS Hosted 重跑取得运行器，整仓检查中 5 个打包夹具失败，后续 Chromium 与构建步骤未执行。macOS 原生验收继续延期，正式发行继续按 A-017 放行。[首批工程候选门禁](exec-plans/M12-full-product-distribution.md#2026-11-25-首批工程候选门禁)

主仓工程候选 `595fc2ab` 已通过本机整仓、762 项 Chromium、三平台 Hosted CI 和 CodeQL。Windows 原生 Inno 入口的 11 项验收对应上文单独记录的 `62b6f562` 实包。[Hosted CI](https://github.com/ALCOMD/ALCOMD/actions/runs/45552186695) · [CodeQL](https://github.com/ALCOMD/ALCOMD/actions/runs/45552185931)

跨账号卸载和离线更新声明候选 `81e7a498` 已通过本机整仓、762 项 Chromium、Windows 与 Ubuntu Hosted 以及 CodeQL。五笔提交逐笔验签后快进至主仓 `main`。该次 macOS Hosted 的 AI 客户端撤销用例在重开确认窗口时超时，等待关闭完成的修正已通过 Windows 定向复验。[Hosted CI](https://github.com/ALCOMD/ALCOMD/actions/runs/45601387153) · [CodeQL](https://github.com/ALCOMD/ALCOMD/actions/runs/45601387132)

更新预检候选 `f75808a9` 已通过本机整仓、762 项 Chromium、三平台 Hosted CI 和四项 CodeQL。三笔提交逐笔验签后快进至主仓 `main`。Windows、Ubuntu 和 macOS Hosted 作业分别核对了 SDK 消费者、构建与 Chromium。[Hosted CI](https://github.com/ALCOMD/ALCOMD/actions/runs/45606585593) · [CodeQL](https://github.com/ALCOMD/ALCOMD/actions/runs/45606585513)

当前用户版本切换候选 `b95e132f` 已通过本机整仓、762 项 Chromium、Windows／Ubuntu／macOS Hosted CI 和四项 CodeQL。五笔提交逐笔验签后普通快进至主仓 `main`。三平台 Hosted 均通过外部 SDK 消费者、Release 构建和 Chromium。[Hosted CI](https://github.com/ALCOMD/ALCOMD/actions/runs/45641567398) · [CodeQL](https://github.com/ALCOMD/ALCOMD/actions/runs/45641566264)

全用户更新、应用内更新和 AppImage 整包更新的签名候选 `73b1a108` 已快进至主仓 `main`。本机整仓、三平台 Hosted 和四项 CodeQL 均通过。本机及每个平台的 Chromium 各通过 765 项。Ubuntu Hosted 首轮发现的迁移日志锁问题已修复，并在隔离 Jammy 连续通过 20 轮并行复验。[实施计划](exec-plans/M12-full-product-distribution.md#2026-11-26-桌面更新候选门禁) · [Hosted CI](https://github.com/ALCOMD/ALCOMD/actions/runs/45696134018) · [CodeQL](https://github.com/ALCOMD/ALCOMD/actions/runs/45696132490)

安装器与迁移工程候选 `2a1f93b9` 已逐笔验签并快进至主仓 `main`。本机整仓测试通过 1,106 项，三平台 Hosted 各通过 765 项 Chromium，四项 CodeQL 均通过。Windows Inno、Linux AppImage 与 DEB 的完整工程包均已用同一源码构建并进行原生复验。[实施计划](exec-plans/M12-full-product-distribution.md#2026-11-27-同源工程候选门禁) · [Hosted CI](https://github.com/ALCOMD/ALCOMD/actions/runs/45872055470) · [CodeQL](https://github.com/ALCOMD/ALCOMD/actions/runs/45872054421)

自定义目录暂存修复 `bffef439` 已逐笔验签并快进至主仓 `main`。本机聚合门禁、三平台 Hosted、各 765 项 Chromium 和四项 CodeQL 均通过。该 SHA 的完整 Inno 工程包另通过隔离 Win11 当前用户自定义目录安装、开始菜单打开 WebView2 和卸载保全。[实包与门禁记录](exec-plans/M12-full-product-distribution.md#2026-11-27-windows-当前用户自定义目录整包升级) · [Hosted CI](https://github.com/ALCOMD/ALCOMD/actions/runs/45898023638) · [CodeQL](https://github.com/ALCOMD/ALCOMD/actions/runs/45898023276)

同一 `bffef439` 的 AppImage 和 DEB 已在 Ubuntu 22.04 验证原生健康及全部发行 ELF。两包最高要求均为 `GLIBC_2.34`。Ubuntu 24.04 用同摘要实包通过真实冻结 v3.4.0 的两个格式交接、回滚重开和原生提交。[Linux 同源实包复验](exec-plans/M12-full-product-distribution.md#2026-11-27-主仓候选-bffef439-的-linux-原生复验)

同摘要 Linux 实包已复验 Orca 实际朗读与两种格式的 100%／200% GTK 窗口缩放。DEB 的系统仓库、扩展链接均通过 GIO 冷启动、单窗口转发及取消保全。[原生桌面复验](exec-plans/M12-full-product-distribution.md#2026-11-27-主仓候选-bffef439-的-linux-原生复验)

`bffef439` 与仅递增版本的签名子提交 `41b7a82b` 在 Ubuntu 22.04 通过 AppImage 实际应用内升级、交换后强制终止与恢复、DEB 双账号升级、APT 回退及卸载保全。三次单独记录的 SDK 冷启动均在一秒内。[Linux 同源整包升级](exec-plans/M12-full-product-distribution.md#2026-11-27-主仓候选-bffef439-的-linux-整包升级)

同一对 AppImage 实包通过替换前暂存和替换后恢复两处真实磁盘满检查。分别确认旧版可重开并同包重试，以及释放空间后从保留镜像继续原事务。带修订 Bootstrap 的合成签名夹具已复验替换后的空间不足诊断与恢复。[AppImage 磁盘满复验](exec-plans/M12-full-product-distribution.md#2026-11-27-appimage-整包更新磁盘满复验)

同一 `bffef439` 的完整 Inno 和 AppImage 各通过九项回环 HTTPS 发行演练，覆盖验签下载、频道隔离、停推、恢复和等长篡改拒绝。正式资产继续按同一脚本复验。[同源隔离发行演练](exec-plans/M12-full-product-distribution.md#2026-11-27-主仓候选-bffef439-的隔离发行演练)

`49b25485` 的完整 DEB 通过独立下载发行演练的九项检查。隔离回环 HTTPS 复验清单签名、包摘要、撤回、原件恢复和原生 APT 安装，撤回前已验签的包仍可离线安装并冷启动 Core。[DEB 独立下载发行演练](exec-plans/M12-full-product-distribution.md#2026-11-27-deb-独立下载发行演练)

M11 完成三端 Core 用例覆盖和扩展入口核对。扩展可分别声明 GUI、CLI 和 MCP 入口，启用后由对应客户端发现，执行时由 Core 核对业务权限。客户端连接遵循[现行直连合同](exec-plans/direct-connections.md)，三端业务入口见[操作矩阵](exec-plans/M11-client-operation-matrix.md)。

Unity `6000.0.67f1` 的两个内置模板和八组迁移已完成 Windows 开发验收。三平台门禁见 [PR #13](https://github.com/ALCOMD/ALCOMD/pull/13)。[Unity 6 ExecPlan](exec-plans/unity-6-first-release.md)

项目登记、创建和复制预演以及仓库检查、登记和移除已共用原生方法。仓库、设置、事件和 Unity 分域候选的[首发清单](../specs/first-release-contracts.json)涵盖 127 个 RPC、44 项能力和 103 个内建 MCP 工具，原生 SDK 的 116 个方法见[方法目录](../specs/rpc/native-sdk-v1.methods.json)。手动创建的模板从选定的内置或用户模板继承内容，成品独立使用。v3 派生模板迁移只生成 `2022.3.22f1` 的版本。[首发合同及验收范围](exec-plans/M11-first-release-contracts.md)

**M11 的 Windows 和 Linux 已验收。** 普通 ZIP、Core 主机绝对路径、State1 和 Config1 已通过 Windows 隔离验证。冻结 v3.4.0 的当前用户安装和全用户安装均已实测，全用户安装下两个账号分别导入并重开对账。Windows 当前用户的冻结更新器已在隔离环境验证 stable、beta 同频道跳转、旧钥签名 beta 下载与交接、篡改拒绝和回滚后旧版重启。独立 NTFS 卷验证了原生导入时实际空间耗尽后的回滚和重试。Ubuntu 24.04 隔离环境中的冻结 DEB 和 AppImage 均已通过默认资料、项目、仓库、模板及合成 Unity 登记与默认参数的 Linux 原生导入和重开。Windows 和 Linux 均已验证 v3 生成的 ZIP 恢复与同键重放，普通测试用户也分别通过了真实系统凭据库的合成凭据往返。[M11 实施计划](exec-plans/M11-v3-migration-and-zip.md)

Windows 当前用户和全用户安装均已通过冻结更新器的 Stable 同频道下载、原 v3 密钥验签、范围传递、Bootstrap 暂存回滚和旧版重启。Linux 冻结 DEB 已由 dpkg 实际配置，冻结 AppImage 已从 FUSE 挂载运行。两种 Linux 范围均通过运行中拒绝迁移、临时签名载荷的原生暂存对账、回滚和旧版重启。[Windows 和 Linux 补充验收](exec-plans/M11-v3-migration-and-zip.md#2026-11-24-windows-stable-双范围签名交接)

Windows v3.3.0 已实测升级到冻结 v3.4.0，再以同一隔离账号完成签名 Stable 桥接的暂存与回滚。选择性模板导入、外部 MCP 配置补丁及回滚通过本地夹具验收。[补充证据](exec-plans/M11-v3-migration-and-zip.md#2026-11-24-windows-v330-经冻结-v340-进入桥接)

Windows 当前用户和全用户安装、Linux AppImage 和 DEB 均已通过隔离原生数据提交、篡改证明拒绝和同事务恢复。Windows 两种安装范围也通过配对旧版实例清理、第三方关联及未知文件保全、提交后 Core 重开。真实 v3 ZIP 已在 Windows 通过实际 GUI、CLI 和认证 MCP 从配置目录外恢复。官方 VCC 2.4.5 与旧 ALCOM 1.1.8 生成的默认资料均已通过选择性导入。[隔离提交记录](exec-plans/M11-v3-migration-and-zip.md#2026-11-24-windows-双范围原生数据提交)

专用 `ALCOM` 目录和 ALCOMD3 2.1.0 Beta 已按冻结源码构造自制样本，经真实 Core 补验选择性导入。Windows 双范围与 Linux AppImage、DEB 均补验了三处提交相关检查点的系统权限拒绝和签名失败，并在健康检查点复现实际磁盘满后用原事务重试。Windows 和 Linux 的日志自动化覆盖全部七个正向检查点。[样本来源和故障回滚记录](exec-plans/M11-v3-migration-and-zip.md#2026-11-24-专用-alcom-与-alcomd3-210-beta-自制样本)

Windows 当前用户、全用户与 Linux DEB、AppImage 已用真实 v3 工程的只读副本，核对两代桌面的工程行、迁移状态及冻结版 ZIP 恢复。各范围核对 6,232 个恢复文件，原工程通过前后摘要复核。Windows 全用户和 Linux 两种范围还通过两代桌面核对了包管理读回和编辑器启动参数。Linux DEB 另外通过真实桌面的合成包卸载预览、确认与写入。[真实工程对照](exec-plans/M11-v3-migration-and-zip.md#2026-11-24-windows-真实-v3-工程对照)

Windows 双范围和 Linux 两种范围已实测前四个迁移检查点的系统权限拒绝和前三个检查点的进程终止，验证回滚、原事务恢复、原件保全和新事务成功提交。[早期故障验收](exec-plans/M11-v3-migration-and-zip.md#2026-11-24-早期迁移检查点系统故障)

四种安装范围也已通过后四个检查点的进程终止恢复。Windows 从独立 Core 启动真实 Unity `2022.3.22f1` 打开工程副本并正常退出。Linux AppImage 和 DEB 的冻结 v3 和 v4 桌面均已核对包安装和升级。Windows 在同一隔离工程用冻结 v3 的认证 MCP 和 v4 原生 CLI 验证安装、升级和移除。[后四个检查点和真实工程操作](exec-plans/M11-v3-migration-and-zip.md#2026-11-24-后四个检查点和真实工程操作)

Windows 双范围及 Linux AppImage 和 DEB 的七个检查点共通过 28 项实际磁盘耗尽测试，验证提交前回滚和提交意图后的同事务恢复。[实际磁盘耗尽验收](exec-plans/M11-v3-migration-and-zip.md#2026-11-24-windows-和-linux-七个检查点实际磁盘耗尽)

签名候选 `fb6b0455` 已通过本机整仓、762 项 Chromium、Windows 与 Ubuntu Hosted CI 及四项 CodeQL，两个 Hosted 平台的 Chromium 各通过 762 项。该 SHA 的 macOS Hosted 仍待验收，两轮均因运行器容量不足在开跑前取消。所有者因当前没有 Apple Silicon 环境延期 macOS 原生验收。正式部署归 M12。[候选门禁与原生验收缺口](exec-plans/M11-v3-migration-and-zip.md#2026-11-24-签名候选门禁)

软件包默认显示预发布版，安装和升级优先兼容稳定版。CLI 和 MCP 安装、升级均可省略版本。Windows 已通过真实 Core 的候选与设置重启测试、MCP 安装升级、27 项 VPM 回归和 74 项软件包浏览器测试。[配置规范](../specs/config/settings-v1.md)

M11 仓库调序让列表顺序决定同版本包的仓库来源优先级。仓库移动、专用格式 v1 与验证记录见[仓库顺序与来源优先级](exec-plans/M11-repository-order.md)。

M11 为缺少 VPM 清单的已登记 Unity 工程提供「迁移」按钮。Core 创建与新建工程相同的空 VPM 清单，保留现有 UPM 引用和包文件，之后可进入管理页。[实现合同](exec-plans/M11-initialize-vpm.md)

Unity Hub 使用系统登记发现和打开，Editor 优先读取官方安装清单，再通过系统登记补齐。Windows 已通过真实 MSIX 启动请求和隔离 Core 的 Editor 发现验证。macOS 和 Linux 已通过交叉编译，真实桌面流程待验收。[实施与验收记录](exec-plans/unity-application-discovery.md)

**M10 已完成。** 签名候选 `dab76fcd` 的三平台 Hosted CI 和四项 CodeQL 均通过，Chromium 每平台 738 项通过。Rust 与 TypeScript SDK 共覆盖 94 个公开方法，含官方 GUI 的全部 93 个 Core 方法。三个平台的 npm 开发包已完成外部安装和真实 IPC 验收。[M10 验收记录](exec-plans/M10-native-sdk-and-rpc.md#2026-11-20-验收结果)

**M9 已完成。** 第一方 Discord 扩展已通过公开 Extension API 接通 Core 和 Host，并沿用 v3 的 Discord 应用身份。主仓候选 `feca8df3` 的三平台 Hosted CI 和四语言 CodeQL 全部通过，Chromium 各 738 项通过。独立扩展候选 `0ff04bc` 已通过三平台构建及 Actions、Rust 和 Python CodeQL。Windows 已完成真实 Unity 与 Discord 的 IPC 验收，Ubuntu 和 macOS 的真实桌面验收按计划延期。[M9 收尾记录](exec-plans/M9-discord-first-party-extension.md#2026-11-20-m9-收尾)

M8 冻结候选为 `622cb62a`，Windows、Ubuntu 和 CodeQL 已通过。macOS 未获运行器，按所有者决定延期补验。其他遗留验收项见 [M8 收尾记录](exec-plans/M8-mcp-protocol-and-management.md#2026-11-20-m8-收尾)。

## 按任务查合同

已实施包计划的项目内容修订。收藏继续记录登记修订与事件，包候选与已审阅计划使用内容修订。包任务在项目锁内重读并提交，收藏状态随原记录保留。[合同与验收记录](exec-plans/M4-package-transactions.md#2026-11-27-项目内容修订)

| 任务 | 实施合同 |
| --- | --- |
| GUI、仓库、模板、操作日志、共享组件、可访问性、Portable UI | [M7 ExecPlan 任务索引](exec-plans/M7-official-gui-extension-ui.md) |
| 项目动作、包管理 | [项目与包功能收口](exec-plans/M7-project-package-functional-closure.md)、[包候选合同](exec-plans/M7-package-candidate-evidence-stop-a.md)、[VPM 事务](exec-plans/M4-package-transactions.md) |
| Unity 项目版本迁移 | [Unity 版本迁移合同](exec-plans/M7-unity-project-version-stop-a.md) |
| GUI 与公开 RPC 用例对照 | [M7 GUI RPC 覆盖](exec-plans/M7-gui-rpc-coverage.md) |
| Discord 第一方扩展（M9 已完成） | [M9 实施顺序、公共合同与验收记录](exec-plans/M9-discord-first-party-extension.md) |
| 正式安装、完整产品更新、卸载与发行 | [M12 实施计划和审批边界](exec-plans/M12-full-product-distribution.md)、[发行测试矩阵](testing/release-matrix.md) |

## 剩余边界与下一停止点

- H7沿用所有者整体认可及条件收尾授权；新增修正按实际门禁和运行交付验收，不以浏览器fixture冒充原生人工操作。Portable UI原生表单/超时/外部断线等旧未覆盖项保持，见[桌面验收清单](testing/m7-official-gui-manual-checklist.md)。
- 最终功能证据绑定`c46f7544`；此前候选的失败、分轮结果和历史三平台基线分别保留，不替代本轮完整通过。收尾文档为后续独立提交，不声称其新CI已完成。
- 14项原有`#[ignore]`未全部直接单跑；子进程入口部分由父回归调用，联网VRCFury、Windows单实例/注册表、显式公开仓库快照及专用HTTP/代理隔离项不计作本轮直接通过。
- v3 真实工程差分余项仍属 M11。原生安装、更新、卸载和完整发行验收仍属 M12。后续里程碑按各自授权推进。
- M7 已正式完成，M8 已按所有者要求收尾，M9 和 M10 已验收完成。Discord 独立分发的产品构建和交接验收归入 M12。原生 Core 安装登记由 M12 安装器维护。[M10 验收记录](exec-plans/M10-native-sdk-and-rpc.md#2026-11-20-验收结果)

[M7 状态与验收历史](testing/m7-status-history-through-20261107.md) 保存原状态页的候选、签收、遗留事项、失败轮次及证据链接。
