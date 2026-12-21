# 固有资源和独立 VRChat 扩展

> **2026-12-12 合同替代说明。** 原资源包结构、执行入口、授权和更新规则已替换。纯资源包只需[资源声明](../../specs/extensions/resources-v1.schema.json)，程序不会介入资源登记。更新按稳定键和内容比对，保留未变项的排序和偏好。原候选的实施和验收记录只对应当时版本。现行定义见[原生扩展合同](native-extension-contract-review.md)，进度见[项目状态](../status.md)。

状态：隔离工作树实施和 Windows 功能验收完成。严格 Clippy 与发行门禁状态见验证记录。

## 2026-12-09 扩展资源重新登记与仓库表格

扩展停用、隔离或进入卸载时，在同一事务撤下固有仓库和模板，并回收登记记录与位置。再次启用按声明顺序重新登记并追加到固有区末尾。模板的 Core 内置项在前，扩展项按登记次序，用户附加项随后。复用目录修订号和不透明分页游标，游标按当前排序键生成。固有模板受现有锁定规则保护。仓库原生、CLI 和 MCP 共用一份分页列表，GUI 使用一张表和一行列标题。State1 表结构沿用现行定义，原生 RPC v1 的不透明分页游标原位修订，旧游标需从第一页重新读取。

Core 撤下扩展仓库后，以现存登记为准清理设置中的隐藏仓库和包偏好，保留其他仓库的设置。Core 启动时也会检查此前遗留的偏好。

## 目标与边界

ALCOMD 全新启动时提供通用 Unity 空白模板和 VPM 功能，VRChat 专用仓库和模板只由启用的 VRChat 扩展提供。固有区允许同源仓库和同 ID 模板共存。仓库导出默认只包含用户附加来源，可选包含固有来源，按当前顺序去重后输出普通仓库配置。模板仍逐条导出，TXT 仅可导入。

ALCOMD 实施限定在 `.local/worktrees/extension-resource-registry` 的 `extension-resource-registry` 分支，基线 `e542c4a9a4ff934a5e26664c72fcade44a2dedd2`。计划文档、通用 Core、扩展宿主、Store、协议、SDK、GUI、CLI、MCP、初始化器和测试在此工作树修改。独立 VRChat 扩展的作者资料、模板、包声明和构建在 `.local/repos/ALCOMD-VRChat`。主仓库只含通用合同和通用测试扩展。前者的已提交基线及现有 `main` 和 `next-work` 工作区不承担本任务写入。

遵守 [Core 架构](../architecture/ALCOMD-V4.md)、[已接受决策](../decisions/accepted.md)、[交接合同](M12-v35-handoff-contract.md) 和 [现行阶段](../status.md)。扩展审批、状态控制和资源授权都走正常 Core 调用。复用现行依赖、签名、Sandbox、模板归档及仓库刷新，新增生产依赖需要独立审查。远端写入、正式签名、提交和发行各自按现有授权边界执行。

## 已批准的公共合同

### 仓库和排序

- 在仓库记录和包候选提供者投影上，以必填 `origin` 替换现有专属 `builtin` 字段。`origin` 是关闭联合类型：`{kind:"userAdded"}` 或 `{kind:"intrinsic",provider:{kind:"core"}|{kind:"extension",extensionId}}`。仓库 URL、声明 ID、显示名称不参与推断类别。认证调用者从已校验的 Core 上下文取得，扩展身份来自活动签名包。
- State1 中仓库记录有类别、提供者及声明键。记录仍以 `repositoryId` 定位。规范化位置只在用户附加区按账号唯一。固有区在同一提供者内仅限制声明键唯一，允许相同位置并存。固有区用提供者和声明键绑定可持久化的条目身份和用户排序。同次启用期间排序偏好可持久化，停用时回收该提供者的登记及排序，重新启用从区内末尾追加。
- 沿用 `repositories.move`、幂等回执和顺序指纹。`beforeRepositoryId` 必须属于被移动项所在区，`null` 为移到本区末尾。Core 列表、仓库详情、候选展示、解析和导出共用可见区顺序。仓库资格与版本判断先于同版本来源顺序；已受理计划固定来源，执行前复核。

### 模板登记身份

- 模板目录记录公布现有 `aggregate_id` 作为 `recordId`（UUID），新增上述 `origin`，`id` 仍是归档中的模板内容 ID。State1 以 `recordId` 标识记录。普通模板内容 ID 在同账号的用户模板内唯一；固有模板在提供者内以声明键唯一，内容 ID 可重复。已锁定的 Core 空白和扩展固有模板的播种与清理按各自提供者隔离。
- GUI、CLI、MCP 和原生 SDK 的详情、创建引用、手动模板基础引用、替换、删除、导出及任务指纹使用 `recordId` 和原有修订语义。涉及模板条目的请求以 `recordId` 表达目录记录，涉及新归档时仍用内容 `id`。归档本身只有现有普通归档信息，不引入 `recordId` 或 `origin`。按所选条目的归档导出。已受理任务继续引用冻结的归档摘要和必要的内容快照。

### 扩展声明和普通添加

- Manifest v1 增加可选 `[resources].catalog`，值固定为 `component/resources.json`。关闭 JSON 声明包含 `repositories` 和 `templates` 两个数组，分别声明 `{key,url}` 和 `{key,archive}`。键在各数组内唯一，比对大小写，使用现行扩展局部 ID 规则。仓库仅接受无凭据的 HTTPS URL。模板归档来自签名内容树内的 `component/templates/`，复用 `.alcomdtemplate` 校验、模板存储与包大小上限。普通安装校验声明和附属内容，安装预览投影有界的资源概要；启用前可以预览会被添加的资源。
- 安装只登记包和现行初始授权。Core 在启用提交时发布整批贡献，禁用、隔离和进入卸载时从业务目录撤下该提供者的贡献。状态和业务可见性在同一存储事务确定。资源可以离线发布，索引由现有后台刷新补齐。撤下、快照失效和过期任务清理可重试，就绪查询和写入均复核提供者资格。扩展只需声明，guest 进程无需轮询或具备后台权限。
- 扩展 Host 增加独立协商的 `alcomd:extension/host-resources@1.0.0` 接口，提供 `register-repository(url: string)` 和 `save-template(archive: string)`，并通过选择性 WIT world 和宿主入口协商启用。后者只可引用当前已验证扩展包内的验证过的模板归档。方法返回有界业务结果，调用者、幂等键和权限由宿主与 Core 绑定。分别复用 `repositories.manage` 与 `projects.manage`，将这两个现有名称加入扩展的显式 `Global/*` grant 目录及 State1 约束。只在实际交互调用者与扩展共同获权时受理这两个方法，不扩大其他宿主接口作用域。普通添加只能生成用户附加仓库和可由用户管理的模板。不接收凭据、任意宿主路径或由 guest 指定的资源归属。无新权限名。

### 导出与迁移

- `repositories.previewListExport` 和 `repositories.exportListFile` 的参数删除 `format`，新增可选 `includeIntrinsic: boolean`，缺省 `false`。预览指纹绑定范围及最终记录内容，提交复核同一范围。只生成 `.alcomdrepositories`。先按范围过滤，再以规范化来源位置按序保留首条，整条保存名称、配置和适用凭据，后续匹配项不参与合并。专用文件沿用普通记录结构，导入解析为用户附加来源。TXT 解析仅供导入，删除 TXT 导出菜单、合同和生成器。
- 从 v3 导入时只登记源资料中显式的仓库。现有交接只在迁移边界读取 v3 的历史设置，隐式 VRChat 来源及其开关不进入新状态。初始化核对以实际用户仓库和模板为准。仅在迁移转换边界为引用旧基底的模板物化普通归档，保留模板内容及依赖。旧 ALCOM 模板交换继续按现有输入合同解析，可用基底以当前目录或原有迁移路径为准。正式 Core 的常规空白路径不依赖 VRChat 工程资源。源模板保全，缺失基底通过现有导入失败路径报告。此计划无新增源资料删除或清理项。
- 上述为首发前 v1 的原位修订。State1 DDL 和受影响的请求类型为破坏性差异。按现行结构校验规范打开资料及接受请求，不保留旧 DTO、旧查找键、旧 State1 兼容分支或 TXT 导出格式别名。专用仓库导出文件保持普通记录结构。同步正式 Schema、SDK、WIT、MCP 绑定、扩展威胁模型、规范与契约快照。

## 实施切片

1. 审批公共合同并实现 Store 身份、排序和可见性规则，接通目录与模板选择的正常 Core 入口。验证两个提供者的重复数据和同版本选源。
2. 接通签名资源、启用事务、关闭与卸载撤下、普通资源宿主方法。用两个通用签名测试扩展完整验证，不依赖 VRChat 业务包。
3. 在独立仓库完成 VRChat 扩展，移除本体默认资源及交接默认资源，保全旧派生模板归档与迁入证据。完成 GUI、CLI、MCP 以及导出和 TXT 删除的合同接线。
4. 在同一候选执行所有验收。更新本 ExecPlan 日志与 `docs/status.md`，实际运行和签名验收分别留证。

## 验证与停止条件

- 定向运行 `cargo test -p alcomd-store`、`cargo test -p alcomd-extensions`、`cargo test -p alcomd-vpm`、`cargo test -p alcomd-protocol --test schema_contract`、`cargo test -p alcomd-testing --test m7_repository_list_rpc --test m7_vpm_semantics`、`cargo test -p alcomd-core --features state-initializer --lib native_state_import`。GUI 跑 `npm run test:browser --workspace @alcomd/gui -- m7-repository-list.spec.ts m7-template-lifecycle.spec.ts m7-template-operations.spec.ts m7-template-pagination.spec.ts` 和扩展启停相关回归。
- 验收仓库同源跨区及区内共存、独立开关和排序、两区边界、同版本首选、离线启用、启动恢复、授权拒绝、两个扩展独立撤下、重复模板选中项的内容一致性、选中版本的冻结任务、导入导出首条生效以及源资料保全。宿主写入覆盖扩展或真实调用者缺授权、授权撤销、未协商接口、来源越界和归档冒用。用同一候选复验原生交接，包括无隐式仓库、显式同源仓库和旧派生模板。
- 最终执行 `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`、`cargo xtask check`、`npm run check`、`npm run build` 和适用的三平台 Hosted CI／CodeQL。验证使用隔离资料，数据或回执异常时保留原始资料与重现证据，以原候选和原始资料核对差异。旧预发布 State1 资料的适用性按重大差异披露。

## 进度与审批记录

- 2026-12-03：用户授权实施总体方案并批准新工作树与独立扩展仓库。已从 `e542c4a9` 建立 `extension-resource-registry`，已初始化独立本地仓库。两个路径在创建前均无占用。
- 2026-12-03：独立扩展仓库已准备基线中附 MIT 许可的 Unity 2019、2022 和 6 项目数据。两份归档与基线 Git 对象逐字节一致，六个 Avatar／Worlds 变体的归档完整性、Editor 版本和 UPM／VPM 清单核对通过。准备范围为构建输入，未生成扩展或修改公共实现。
- 2026-12-03：所有者批准完成计划中的内容，公共 RPC、State1 和扩展 API 合同获准实施。后续新增依赖、改变迁移清理范围、真实环境写入和远端操作需要按各自规则处理。
- 2026-12-03：固有仓库与模板、启停投影、扩展普通写入、配置导出及 v3 交接切片已接入。独立仓库生成可重现的合成签名测试包，生产解析器核对两个仓库与六份模板，真实扩展宿主静态预检通过。
- 截至本轮的通过证据包括仓库 Store 15 项、双扩展同源启停 1 项、模板重复条目归档冻结 1 项、旧派生模板迁入与重开 1 项、导出 VPM 8 项、模板 VPM 11 项、Chromium 仓库和包顺序 44 项、Chromium 模板 37 项、实际 WASM 宿主协商和受限操作测试、前端各工作区类型检查及生产构建。MCP 合同从原生 Schema 重新生成后 `cargo xtask check` 通过。仓库原子文件发布使用隔离临时目录在 Windows 用户环境复验。隔离 Windows 原生 IPC 曾在连接 Core 阶段中断，未计作扩展安装验收。
- 2026-12-03：同一合成签名包分别通过进程内隔离 Core 和正常 Windows 用户的隔离原生 IPC 验收。真实扩展安装后无仓库或模板贡献，启用后显示 2 个仓库和 6 个模板，禁用后撤下全部贡献。原生协议 Schema 56 项通过，独立 v3 导入器全目标编译通过。本轮使用隔离数据和合成扩展包签名。
- 2026-12-03：Windows 用户环境中，完整的 v3 状态初始化器资料测试 9 项和 TXT 导入回归 1 项通过。整仓严格 Clippy 复验只报基线 `e542c4a9` 的 `client_registry.rs` 测试中五处既有 `unwrap`，本次改动未触及该文件。并行整仓测试因 Windows 内存不足退出，降为单编译任务与单测试线程重试。
- 2026-12-03：正常 Windows 用户环境直接复用链接产物，仓库 RPC 2 项和 VPM 语义 33 项通过。整仓单任务构建因盘空间紧张在 PDB 写入阶段失败，已清理本次产生的可重建缓存并保留测试程序及扩展包，回收约 40 GiB 后继续整仓测试。普通资源 Host 接口验证覆盖真实 WASM 协商、权限拒绝与操作结果传递，尚无单独的正向 SQLite 写入端到端验收。
- 2026-12-03：整仓首次完整串行执行为 1,140 通过、11 失败、27 忽略。已同步空白模板首启、原生／MCP 模板回执、State1 视图、包候选来源和扩展授权目录的验收夹具。Core 库 50 项通过（带工作区所有测试特性的整仓结果待重跑），扩展真实签名安装及授权目录回归通过。另四项本地软件包和备份用例换回 Windows 常规临时目录后均通过，整仓复验也使用常规临时目录。
- 2026-12-03：扩展工作区及安装流程的 13 项 Chromium 回归通过，本轮定向浏览器回归共 94 项。候选合同 6 项与扩展管理合同 4 项在重新链接后均通过。独立扩展的合成签名测试包保存在独立仓库的 `dist/alcomd-vrchat-test.alcomdextension`，SHA-256 为 `7cac6847ad99cd016ed3d04c9bb1c86d7b0b1433503b6586fe0cbfdc803d5c0f`。
- 2026-12-03：最终 Windows 整仓复验 `cargo test --locked --workspace --no-fail-fast -j 1 -- --test-threads=1` 退出码为 0，共 1,151 通过、0 失败、27 忽略。Core 库 74 项通过，MCP 业务套件 23 项通过，模板删除、重建、重放和固有锁定另作定向复验并通过。`cargo fmt --all -- --check`、`git diff --check` 和 `cargo xtask check` 通过。为 Windows 子进程临时补全 Node PATH 和脚本 shell 后，仓库根目录的 `npm run check`、`npm run build` 均通过。严格 Clippy 仍受基线五处测试 `unwrap` 阻挡。三平台 Hosted CI、CodeQL、正式签名与发行未执行，两套源码均作为隔离的本地改动交付。
- 2026-12-03：PR #22 首轮 CodeQL 四项通过。Windows 与 Ubuntu 在基线的客户端登记测试 Clippy 步骤失败，macOS 作业因托管 runner 未接单被取消。审查修订让 GUI 权限管理支持 Core 目录中的 `projects.manage` 与 `repositories.manage`，并把 State1 模板声明键上限对齐到已批准合同的 64 字符。扩展启用回归使用两个提供者共同登记同一个 64 字符键。客户端登记测试采用带上下文的断言，启动器命令帮助模块只在其实际使用的 Windows 与 Linux 编译。沿用首发前 State1 v1 原位修订。
- 2026-12-03：PR #22 第二轮 macOS 拿到 runner 后通过启动器库编译，在启动器二进制入口报出三个仅用于 Windows／Linux 的未用导入。按调用点限定这三个导入的编译平台后，Windows 启动器严格 Clippy 与整仓格式检查通过。本机 macOS 交叉检查缺少 Darwin C 工具链，原生结论由 Hosted CI 验证。
- 2026-12-03：PR #22 的 Windows、Ubuntu 和 macOS 托管 `Check` 均通过。Ubuntu 和 macOS 的全量 Chromium 分别报告 11 和 12 项失败；在隔离的 `e542c4a9` 基线快照上复现全部 12 项。经所有者批准，单独修正受影响的浏览器用例，验证 Projects 的既有刷新动作和 Settings 的规范子路由，并在 Material 对话框完成打开后再测量标题栏几何，保留原有交互与位置断言。相关 Chromium 96 项和前端工作区检查均通过。未修改产品行为。
