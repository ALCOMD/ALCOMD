# M6：统一扩展运行时与公开 Extension API

> **2026-12-12 合同替代说明。** 本文中的扩展包、宿主、授权、资料和生命周期条款全部由原生程序和纯资源包合同替代。原候选的实施和验收记录只对应当时版本。现行定义见[原生扩展合同](native-extension-contract-review.md)，进度见[项目状态](../status.md)。

状态：M6 已完成，并通过本地完整验收、三平台 Hosted CI 和项目所有者最终人工验收；尚未开始 M7

## 2026-12-07 已安装扩展的展示文案

项目所有者批准补齐已安装扩展的名称、简介和多语言展示。Core 从经过验证的包清单提取本版本的
`displayName`、可选 `description` 和 `localizations`，在安装计划固定，并在安装事务内写入
扩展登记。首发前 State1 在 `extension_plans` 和 `extensions` 增加必填的 `presentation_json`，
存放至多 32 KiB 的 JSON 对象。安装恢复复核同一份快照，停用、隔离和重启后仍能读取已安装版本的文案。

四个已有返回 `ExtensionRecord` 的原生 RPC 同步投影这些字段，CLI 和 MCP 使用同一份展示数据。
GUI 在已安装列表和详情逐字段使用已有的完整标签、仅地区不同和原文回退规则。扩展 ID 用于标识和操作。
展示投影沿用 VPM 的 16 KiB 本地化映射预算，超限时使用原始文案。列表页遵循现有传输预算，以实际
返回的最后一项作为续页游标。包清单、在线源及其版本选择维持既有合同。

此项是首发前 State1 和原生 RPC v1 的原位修订。定向验证覆盖安装后列表与详情读回、生命周期响应、
Core 重启与恢复、CLI/MCP 字段映射和 GUI 切换语言。真实 HTTPS 安装验证重启后读回相同文案，读取期间无需再次访问发布源。超大附件夹具直接使用现行共享归档上限。原生生命周期 11 项、State1 生命周期 18 项、原生 RPC 4 项、MCP 2 项、真实 CLI 安装和 Chromium 40 项通过。受影响的四个 MCP 工具与投影生成器一致。

## 2026-12-06 扩展包作者、许可证和关键词

项目所有者批准扩展清单与 VPM 的作者、许可证和关键词字段对齐。首发前的 v1 清单原位修订，使用 `author` 对象，并可提供 `licensesUrl` 与 `keywords`。这是破坏性变更。模板和 Core 验证同一份清单，现有两款扩展和示例同步更新。扩展清单校验复用锁定的 `url` 2.5.8，直接声明现有依赖可用标准 URL 解析器校验展示链接，避免自写解析器，无新增传递依赖。

项目所有者批准取消 `license` 独立长度上限。Core、JSON Schema 和发布模板沿用非空白且无控制字符的元数据规则。项目所有者批准移除扩展包专用的体积门槛。Core 和发布模板与 ALCOMD 的 VPM 安装路径采用相同的资源兜底，ZIP 和单文件各 1 GiB、解压合计 4 GiB、单条目解压倍率 1,000 倍。Core 在校验包摘要时流式计算模板文件的摘要，使用时逐个读取并复验，避免同时保留整个模板集合。此项是首发前 v1 的原位修订。项目所有者同时批准在 ZIP 根含普通文件 `LICENSE.md` 时省略 `license`。清单 Schema 验证已提供的字段，Core 和发布模板在验包时检查根文件条件。该文件适用普通归档文件限额，并计入包内容摘要。

项目所有者批准两套目录在构建时生成网页入口 `app.js`，把展示数据和网页交互放进同一个发布文件。VPM 的类别与同一 Release 的 UnityPackage 附件地址继续进入网页展示数据。VPM 与 ALCOMD 各自发布根 `index.json` 和单项安装索引。两个目录按 SemVer 优先展示正式版，仅在没有正式版时展示最新预发布版。扩展宿主的安装资格按扩展源和 Core 合同判断。

通过扩展库 35 项、M4、M6 与 M7 合同各 6 项、VPM 模板 24 项、扩展模板 36 项及定向 Clippy。独立 VRChat 资源扩展通过隔离环境启停回归。Chromium 检查各自的数据文件、详情链接和关键词，并对比 1100 px、390 px 视口下的详情区块尺寸及相对位置。在五套 VPM 预览中，根索引及单包索引与此前产物逐字节一致。ALCOMD 默认和自定义主题两套预览的根索引及逐扩展索引也与改动前逐字节一致。两个独立扩展、模板 starter 和两个演示 ZIP 通过清单及发布校验和复核。

发布前先使采用新清单的 Template-Extension-Listing 提交可从 GitHub 检出，再更新 VRChat Resources 和 Discord Presence 的 `.github/workflows/publish-listing.yml` 中对该模板的固定提交引用。用新模板和现行清单构建两套 Pages 产物，并核对将被扫描的归档可以通过同一清单校验，然后进入获批的发布流程。

## 2026-12-06 扩展展示文案与 VPM 列表对齐

项目所有者批准统一目录展示和多语言规则。扩展清单以 `displayName` 作为显示名称，并可提供 `description` 和 `localizations`。扩展源的每个版本携带本版本的显示文案。在线安装预览根据用户选中的版本显示名称和简介。站点目录本身的文案继续在 `source.json` 维护。语言键包含语言和地区，逐字段按完整标签、仅地区不同的标签、原文依次取值。同地区回退候选按小写完整标签排序。扩展名称可以在每个语言条目里使用原名。

本次原位修订首发前的 v1 Manifest、扩展源和安装预览结果合同。同一索引仍只指向一个扩展。网页保留每行的独立安装和专用归档下载。第一方扩展和示例使用新版本候选，现有线上归档等各自的发行授权。

本地通过扩展库 31 项测试、6 项清单和内容摘要合同测试、桌面扩展源及深链 Chromium 13 项回归和发布模板 25 项 Python 测试。桌面前端类型检查和生产构建通过。两个 `0.2.0` 候选均在隔离 Core 完成原生安装。VRChat Resources 通过启用和禁用的资源登记复验，Discord Presence 通过作用域授权与 Portable UI 复验。两个候选的逐版本扩展源均与包内文案及 ZIP 摘要一致。模板本地浏览器覆盖中、英、日和窄屏菜单。受本机磁盘空间限制，MCP 库单测和真实 HTTPS 全链路未重新链接运行。现有线上发布和第一方工作流的模板固定引用待同一候选正式提交及发布时更新。

## 2026-12-05 根目录 JSON 清单合同修订

项目所有者批准参照 VPM 的包清单命名及 JSON 格式。扩展的唯一 v1 包清单是归档根目录下的 `package.json`。解析规则要求 UTF-8、无 BOM 和唯一对象键，字段按 [Manifest v1](../../specs/extensions/manifest-v1.md) 校验。扩展 ID、权限、入口和安装条款沿用现行字段语义，目录继续按 [在线安装 v1](../../specs/extensions/source-v1.md) 提供索引。摘要以清单文件的原始字节计算。

这是 v1 的破坏性原位修订。Core 的包检查、安装准备、安装目录复核以及构建工具均读取根目录 `package.json`。VRChat Resources、Discord Presence 和发布模板也使用该格式。Windows 上新版 Core 在隔离资料中安装通过两个独立扩展与两个 `1.0.0` 示例的实际归档，并核对 VRChat Resources 声明的两个仓库和六个模板。旧归档因不符合现行包布局而被拒绝。Core 单元测试 28 项和 M6、M7 合同测试 12 项通过。Host 完整生命周期套件因本机磁盘空间不足暂未执行。

两个 `1.0.0` 示例通过 GitHub Release 发布。附件包含两个扩展 ZIP、两份与 ZIP 内原始字节一致的 JSON 清单，以及覆盖四份文件的 `SHA256SUMS.txt`。Pages 只发布示例页和索引，索引直接链接到 Release 附件。已通过匿名 HTTPS 核对两条安装链接和下载摘要，并由新版 Core 在隔离资料中完成两次在线安装。 [示例发布](https://github.com/ALCOMD/Template-Extension-Listing/releases/tag/v1.0.0) · [在线示例](https://alcomd.github.io/Template-Extension-Listing/)

## 2026-12-05 扩展身份与无签名包合同修订

项目所有者批准原位修订首发前的 v1 包格式、公开 DTO 和 State1。ExtensionId 是唯一身份。已安装的同 ID 扩展沿用安装冲突。同 ID、同版本的已记录包内容冲突时仍拒绝覆盖。卸载保留的数据由同 ID 重装接入，权限按新的安装计划确认。

- 包格式删除签名及发布者指纹，按 [内容校验合同](../../specs/extensions/package-content-v1.md) 冻结 ZIP 解包边界、内容树、Manifest、组件及 Plan/Apply 证据。在线格式继续强制 HTTPS、索引快照和每个版本的 ZIP SHA-256。
- State1 按扩展 ID 归属留存数据。RPC、MCP、SDK、CLI 和 GUI 同步删除发布者指纹与相关错误。当前合同在 v1 原位修订，开发样本按当前格式重新创建。
- 独立发布模板、VRChat Resources、Discord Presence 和示例扩展同步改为普通扩展归档。验收覆盖包与索引解析、通过 Core 安装、同 ID 冲突与重装、重新授权、浏览器交互及生产构建。

本地验收通过扩展包单元测试 25 项、原生生命周期 11 项、来源合同 1 项、State1 合同 6 项和 16 项桌面 Chromium 回归。独立构建的 VRChat Resources 和 Discord Presence 分别通过同一 Windows Host 测试二进制的安装与运行验收。真实 HTTPS 测试通过 ZIP 摘要、索引变更拒绝及后续安装，前端检查、前端构建和 `cargo xtask check` 通过。独立模板 9 项测试和本地 Chromium 演示通过。

最终 State1 通过 18 项生命周期与 6 项结构测试。其中覆盖同 ID 不同版本重装接回数据并重新确认授权，以及并行准备同 ID、同版本的不同内容时在运行中和卸载后拒绝冲突，原内容重装和原请求回读仍可使用。改动及新归档留在本地，待后续发行。

## 目标

在 M1-M5 已完成的 RPC、Principal、Operation、Event、Revision、资源锁和本地工作流基础上，交付
第一方与第三方完全共用的最小 Extension Runtime 垂直切片：

```text
.alcomdext
    -> alcomd manifest/package validation
    -> immutable install plan / lifecycle state / scoped Principal
    -> one alcomd-extension-host OS process per enabled ExtensionId
        -> WASI 0.2 Component Model + Extension ABI v1
        -> versioned WIT imports/exports
        -> deny-by-default Host Capabilities
    -> alcomd-application use cases
```

M6 优先证明一个无隐藏权限的测试扩展可以安装、启用、通过 `projects.read` 读取一个指定 ProjectId
的安全摘要、被撤销、崩溃隔离、
禁用并卸载。第一方扩展必须走完全相同的包、Manifest、ABI、权限、Principal、宿主和数据 API。
不在本里程碑预建通用插件框架、service locator、任意依赖注入或 workflow engine。

## 前置条件

- M5 最终技术候选 `48b188e3bf3f90c10b5cb3257365fa2ff8259faf` 与 GitHub Actions run
  `32668802957` 已通过三平台验收并由项目所有者最终人工验收；M5 正式完成。
- M5 acceptance closure `c39fa0fc4107bc6fcb2f3873135ede04618346b7` 对应 run `32671272354`
  的 Windows Server 2025、Ubuntu 22.04 与 macOS 15 arm64 均成功。
- A-022 已冻结 ABI 方向：WASI 0.2 Component Model、版本化 WIT、固定合适的 Wasmtime LTS 主版本线，
  并持续接收兼容的安全与关键正确性补丁；首发扩展接口按 Extension ABI v1 的现行定义实现。
- `specs/extensions/*.md`、`specs/security/extension-threat-model.md` 仍是 Draft；本计划已获准直接完成
  contract-first 工件，但所有工件必须在统一 Stop A 再次取得人工审批后才允许生产实现。

## 最小交付物与完成定义

1. Extension Manifest/package v1：稳定 identity/version/API range、entrypoint、贡献项、权限、资源限制、
   无歧义的 canonical package content digest。
2. Extension API/ABI v1：WASI 0.2 Component Model、版本化 WIT world、兼容协商和稳定 machine error。
3. daemon-owned 生命周期：Plan install、Apply install、enable、disable、uninstall、crash/quarantine/restart；
   状态、revision、Event、幂等与恢复均由 `alcomd` 权威持有。
4. 每扩展独立 Principal、deny-by-default permission grant、resource scope、即时 revocation、
   `ExtensionInstanceLease` 和独立数据命名空间。
5. 每个 enabled ExtensionId 独占一个 `alcomd-extension-host` OS process；第一条垂直切片每 Host 只有一个
   active Component instance，并冻结 CPU/instruction、wall timeout、内存、table、并发、消息和后台租约硬限制。
6. 最小 Project-summary read Host Capability 与 UI Bridge 安全基础；扩展不能获得数据库、RPC socket、裸文件系统、
   任意进程、环境变量、凭据或 Tauri private command。
7. 第一方/第三方 parity 与 sandbox-abuse 合同测试冻结；未来生产实现必须在三平台通过，真实第一方 Manifest
   可被同权限测试扩展替换，
   不存在隐藏 privileged API。
8. Stop A 的 Schema/WIT/spec/fixtures/contract tests 与依赖评估通过完整本地门禁、锁文件无变化并取得人工审批；
   后续生产完成仍需三个 hosted job、工作树干净，并停止在 M7 前等待人工验收。

## Contract-first 顺序

生产代码前依次冻结并测试：

1. 更新 ADR 0007，并新增窄 Extension ABI/lifecycle ADR。
2. 冻结 `manifest-v1` 文档、JSON Schema、canonicalization、包目录和 hostile package vectors。
3. 冻结 Extension API v1/WIT world、ABI negotiation 与 compatibility matrix。
4. 冻结 permission/resource-scope/revocation、Host Capability、UI Bridge 和 extension-owned data contract。
5. 冻结 lifecycle 和 State1 持久化、RPC v1 方法、错误、Operation/Plan/Apply 和 crash recovery。
6. 冻结 exact runtime limits、Host process topology、package content、State migration draft、RPC/Plan/Apply/recovery
   与 Wasmtime/WASI 依赖候选评估。
7. 运行 Schema/WIT/Manifest/permission/migration snapshot tests；全部工件在统一 Stop A 报告并取得人工审批后
   才开始生产实现。

## Manifest、身份与版本

- Extension ID 使用稳定 reverse-DNS；品牌代际、显示名称和安装路径不参与 identity。
- `version` 使用标准 SemVer；`api` 只表达 Extension API/ABI compatibility，不等于产品版本或 RPC major。
- ExtensionId 是扩展身份。canonical package、Manifest 和组件各有内容 SHA-256。Core 根据实际受控发行来源判定第一方身份。
- entrypoint 只能是包内规范化相对路径；拒绝绝对路径、`..`、symlink/reparse、Unicode/case collision、
  duplicate entry、unsupported file type 和超额 archive。
- 安装计划固定 package digest、publisher identity、Manifest digest、entrypoint digest、requested permissions
  和目标版本；Apply 必须重新验证且不得静默改成另一版本。
- `.alcomdext` v1 若使用 ZIP，必须复用现有 `zip 8.6.0`、hostile path validation、`sha2` 与 Unicode
  normalization/collision helpers，并冻结 Extension 专用 quota；不引入第二套 archive stack，也不复用未说明
  理由的 Template/Backup quota。拒绝 traversal、absolute/device/UNC、symlink/reparse、duplicate、case/Unicode/
  file-directory collision、special entry 与 unsupported codec。
- M6 只规划一个原生 `.alcomdext` v1，不导入 v3 扩展格式，也不支持原生 DLL/`.so`/`.dylib`、tar/gzip/zstd。

## Host、core/application 与依赖方向

```text
alcomd RPC adapter
    -> alcomd-application extension use cases
        -> alcomd-domain lifecycle/permission values
        -> extension registry/data/runtime ports

alcomd-extensions
    -> manifest/package/WIT/runtime adapter
alcomd-extension-host
    -> exactly one ExtensionId per OS process
        -> one active Component instance in the first vertical slice
```

- `alcomd` 仍是唯一状态、权限和 extension-owned durable data 写入者。
- Host 不直接打开 `state.db`、项目、package cache 或 daemon 私有数据；只经认证的窄 host protocol 调用
  application 用例。该 host protocol 是内部进程合同，不作为绕过 RPC/权限的第二套业务 API。
- 每个 enabled ExtensionId 对应一个独立 Host process；Host 不得装载另一个 ExtensionId，不建立跨扩展 pool，
  第一方也不共享 privileged Host。Host crash/hang/OOM 只影响该 ExtensionId。同一扩展未来需要多个 Component
  instance 时仍受该扩展 instance quota；Host pooling 属于未来独立评估，不是 ABI v1 能力。
- `alcomd-domain` 不依赖 Wasmtime、WASI、WIT、archive、SQLite、Tauri 或 OS API。
- `alcomd-extensions` 不演变成通用 utilities；只负责 M6 Manifest、ABI、runtime、capability 和 package adapter。
- UI Bridge 只冻结消息/会话/撤销合同和 headless harness；完整 GUI 容器与产品页面属于 M7。

## 权限、资源范围与撤销

- 新扩展 Principal 默认没有任何权限。required grant 未满足则不能 enable；optional grant 未满足只能降级。
- 权限名不形成隐式层级；每次 Host Capability/application 调用都重新检查 extension identity、当前 grant、
  resource scope、instance lease 和必要 revision。
- scope 使用稳定资源 ID/opaque selector，不把路径、URL、Manifest、capability 或自报 metadata 当作授权。
- revoke/disable/uninstall 必须使新调用立即失败，并取消或关闭旧 session、lease、subscription、capability
  handle 与待处理请求；不能只更新数据库后等待进程自然退出。
- durable grant revision 更新是 revoke 的 authority linearization point。此后尚未被 application 接受的调用失败、
  Host 队列中的旧调用取消、旧 handle/session 失效，且每个新 call 必须重新检查 grant revision；guest 不能缓存旧授权。
- 已进入核心 Operation 的高影响写入遵循既有 Operation/Plan/Apply 语义；扩展进程终止不自动回滚已由
  `alcomd-application` 正式接受并获得 OperationId 的 Operation，也不能继续扩大任何后续 capability authority。
- daemon 每次启动 instance 都创建 guest 无法自报的 `ExtensionInstanceLease`，至少绑定 ExtensionId、InstanceId、
  PrincipalId、current grant revision、lifecycle generation 与 expiry/cancellation。guest/Host 参数不得指定或决定
  PrincipalId、ExtensionId、publisher、first-party status 或任意 permission scope；daemon/application 每次调用均
  以 lease 重新解析真实 Principal、grant 与 scope。长期 bearer credential 不得写入包、data、log 或 Event。
- 第一方只允许预设默认安装/启用策略和官方 publisher trust，不允许额外权限名、private endpoint 或
  跳过审批/revocation。

## 生命周期与持久状态

durable desired state、quarantine enforcement 与瞬时 runtime instance state 分开建模：

- durable lifecycle/desired state：`installed_disabled`、`enabled`、`uninstalling`；
- quarantine state：`clear`、`quarantined`；
- runtime instance state：`stopped`、`starting`、`running`、`stopping`、`crashed`。

`desired_state = enabled + quarantine_state = quarantined + instance_state = stopped` 是合法组合。quarantine 不覆盖或
丢失用户 enabled intent。数据库中的 `enabled` 不代表进程仍存在，daemon/Host crash 不得产生 phantom running
instance；解除 quarantine 与重启后的自动启动只由 bounded restart policy 决定。不存在或未复验的包不能仅凭
数据库行启动。每 ExtensionId crash evidence 最多保留 16 条。

- install/uninstall 是高影响 Operation，使用 immutable Plan、digest revalidation、Extension(id) 资源锁、
  staging、atomic publish、journal 与恢复；不能直接解压到 live directory。
- enable 在启动 Host 前验证 package、ABI、grant 和 data namespace；disable 先撤销 lease，再有界停止 Host。
- crash 产生脱敏 Event/error，并按冻结的有界策略重启或 quarantine；不得无限 crash loop。
- uninstall 默认先 disable/revoke，再移除 live package。extension-owned data 的保留或删除必须在 Plan 中
  明示；M6 不静默删除用户数据，也不实现未来迁移清理。retained namespace 绑定 ExtensionId + publisher
  fingerprint，uninstall 总是撤销所有 grants，reinstall 从 deny-by-default 开始。
- 最小 State Schema 只容纳真实需要的 extension registry、grant/scope、instance/crash 状态、install plan
  和 journal；具体 Schema 版本及 migration 必须另行人工审批。

## Extension-owned data isolation

- M6 v1 只冻结 extension-owned bounded key/value store；value 是 opaque bytes，最小 API 为 `get`、`set`、`delete`。
  `list`/prefix scan 仅在 contract-first 证明真实需求时加入；不创建 blob object store、streaming blob、共享 store
  或 filesystem-backed virtual disk。
- 每个 ExtensionId 获得独立逻辑 namespace、byte quota、key count quota、key/value size limit 与 transaction/revision；
  第一方无共享 namespace，写入经 daemon transaction、revision 和 quota 原子校验。
- 扩展只能读取自己的 namespace；跨扩展共享必须未来通过显式公共 capability 设计，不在 M6 暗中开放。
- disable 保留数据但阻止后台访问；uninstall 默认保留数据。删除 extension-owned data 必须是显式 high-impact
  immutable uninstall Plan 参数，不得静默删除。日志、Event 和错误不返回
  原始私密路径、argv、token、Authorization 或其他扩展数据。

## UI contribution 与后台能力

### Pre-release UI contract supersession

M6 backend runtime acceptance remains valid; its unshipped Web UI contribution contract is superseded
by the M7 Portable Extension UI architecture reset.

因此 M6 已验收的 package/content validation、Wasmtime/WASI Component Host、one ExtensionId per Host process、
Principal、grant/scope、`ExtensionInstanceLease`、revocation、lifecycle、quarantine、extension-owned data、crash
isolation 与 first-party/third-party parity 继续有效。以下未发布的 UI-specific 合同不再作为当前产品方向：packaged
static `ui/` assets、`ui_entry`、HTML/JavaScript contribution、Web UI Bridge physical/container assumptions、logical
Web origin authority 和 headless Web UI ping 作为最终 GUI integration model。

Portable UI 的 Manifest/WIT/package/State/RPC/permission/Host protocol 调整属于新的 M7 contract-first Stop A；本注记
不修改既有合同或生产实现，也不重新打开 M6 backend 验收。

- M6 只冻结 packaged static UI asset identity、sandbox/origin、versioned Bridge session、request/response/event
  envelope、request ID、replay protection、size/rate/concurrency limit、permission/revocation 与 headless malicious-UI
  harness；不冻结 sidebar、settings page、toolbar、context menu 或 navigation placement，这些属于 M7 产品合同。
- 合同测试若需要 UI contribution，只使用明确标记为 `headless/test contribution` 的 synthetic fixture，不形成
  M7 public placement API，也不实现完整页面、导航或 Material Design 3 产品体验。
- UI 不能访问主 DOM、Tauri IPC、Node API、Host filesystem 或其他扩展 frame；所有消息有版本、request ID、
  大小/频率/并发上限和当前 permission check。
- UI-only 扩展不因此获得 `background.run`；后台扩展也不自动获得 `ui.contribute`。
- background lease 有明确激活原因、空闲/总时限和取消；GUI 关闭不等于授予永久后台执行权。

## 第一条 Host Capability 与其余敏感能力

- 第一条 vertical slice 唯一业务 capability 是窄 Project summary/read：Extension WIT -> Host Capability ->
  既有 `alcomd-application` project read use case；权限为 `projects.read`，scope 为 specific ProjectId。
  DTO 只含 extension-safe projection。扩展不得直接读取 Project filesystem 或 `state.db`，也不得复制 Project backend。
- 该切片真实验证 deny by default、grant、ProjectId scope、Host -> application routing、revoke、stale lease 与
  first/third-party parity。
- `host.network.request`、filesystem、clipboard、notification、Discord/external-config 在 M6 Stop A 仅保持
  planned/not implemented，不进入第一条切片。不得提供 raw socket、任意 filesystem 或隐藏第一方能力。

## ABI、兼容性与稳定错误

- ABI v1 使用 WASI 0.2 Component Model 与版本化 WIT world。Host 返回实际支持的 ABI/API capability；
  Manifest 自报版本不是安全身份。
- Component Model 是 ABI/runtime 基础，不是 ambient authority。guest 默认没有 preopened/arbitrary filesystem、
  inherited env/argv/stdin/stdout/stderr、socket/DNS、process/terminal、daemon RPC socket、Host private IPC 或 OS
  credential store；不得使用 `inherit_env`、`inherit_args`、`inherit_stdio`、`inherit_network`、preopened current
  directory 等 convenience configuration。每个 import 必须是已冻结 ALCOMD WIT interface 或单独批准的 WASI 0.2
  interface；第一条切片不需要的 clocks/random 等接口不自动开放。
- 已发布 WIT function signature 或现有 type 的 record field 增删改、variant/enum 语义变化、tuple/result/option
  变化、parameter/result 类型变化、existing required import 变化均默认是 breaking ABI change。WIT record 不使用
  JSON unknown-field 兼容规则。
- 兼容扩展通过新的独立 optional interface、negotiated capability、optional function group 或新 world/version；
  Host/Manifest negotiation 决定 guest 是否要求新增接口。ABI v1 发布后现有 type/function shape frozen，并以
  compatibility matrix 和 当前 WIT Component golden fixture 固定。
- 未知 optional capability 可忽略；不支持 required import 返回稳定 `extension_api_unsupported`，不得 trap
  后伪装成内部错误。
- 至少冻结：`extension_manifest_invalid`、`extension_package_untrusted`、`extension_already_installed`、
  `extension_not_installed`、`extension_permission_denied`、`extension_scope_denied`、
  `extension_api_unsupported`、`extension_resource_limit`、`extension_crashed`、`extension_quarantined`、
  `extension_plan_stale`、`extension_data_quota_exceeded`、`internal_error + diagnostic_id`。
- 普通错误不携带 trap backtrace、宿主路径、环境变量或其他扩展数据；诊断访问仍受既有诊断边界控制。

## 资源限制、取消与崩溃隔离

- 生产前必须冻结可机器测试的 exact max linear memory、table elements、Component instances、concurrent guest calls、
  WIT input/output/message bytes、host-call rate、fuel 或等价 instruction budget、epoch/wall timeout、background lease
  duration 与 crash-loop threshold/window；不得使用 `reasonable`、`bounded` 或 `implementation-defined` 代替数值。
- 若 fuel + epoch 组合有明显性能或实现成本，Stop A 依赖评估比较后只选实际需要的组合。
- timeout/cancel 会中断 guest 执行并撤销临时 handle；Host hang/crash 不阻塞 daemon 单写者和其他扩展。
- Host 进程退出、guest trap、OOM、fuel exhaustion、host-call timeout 和 malformed component 映射为不同稳定
  internal states，但公开错误保持脱敏。
- 扩展不能控制 kill/signal/priority，也不能要求 daemon 加载 native code。

## 测试与三平台验收

### Contract/unit

- Manifest/Schema/WIT golden、API negotiation、SemVer compatibility、canonical digest、hostile package vectors
  和 当前接口的 Component fixture。
- permission deny/default、required/optional、scope intersection、revocation race、namespace isolation 和 quota。
- lifecycle desired/runtime transition、lease generation/grant revision、revision/idempotency、crash-loop quarantine、
  install/uninstall journal recovery。

### Integration/fault/security

- 生产阶段以真实 daemon + 每 ExtensionId 独立 Host + 最小 Component 执行 install -> enable -> scoped Project
  summary read -> revoke -> disable -> uninstall；Stop A 只冻结并验证 synthetic contract fixtures，不广告 capability。
- 在 package publish、registry commit、Host start、grant revoke、data commit 和 uninstall 各 durable boundary
  强制终止/重启；不得产生 phantom enabled、混合包或虚假 succeeded。
- malicious components 覆盖 trap、无限循环/instruction budget、memory growth、oversized message、host-call flood、invalid WIT、
  data cross-read、scope escape、revocation in-flight 和 crash loop。
- malicious UI harness 覆盖 origin spoof、replay/request-ID collision、oversized/flood、DOM/Tauri/private channel 尝试。
- 同一个测试扩展分别以“第一方发行策略”和普通第三方安装，断言其公开能力集合完全相同；测试扫描禁止
  first-party-only method、permission bypass、private IPC 和 hidden Tauri command。
- 网络测试只用本地 mock，不执行攻击性公网、真实 credential 或凭据传播测试。

### Hosted

- Windows Server 2025、Ubuntu 22.04、macOS 15 arm64 运行 setup/check/test、M0-M6 contract/fault/security、
  release、Tauri no-bundle、锁文件、unsafe 和 final diff。
- Ubuntu 继续验证最高 `GLIBC_2.35` 上限；macOS 验证全部预期产物 arm64/minos 11.0。
- hosted 测试不替代 M12 Windows 10/11 完整客户端安装、WebView2、更新和卸载验证。

## 允许修改范围（获批生产实施后）

```text
apps/alcomd-core/                         # lifecycle/RPC/recovery adapter
apps/alcomd-extension-host/          # sandboxed background host
crates/alcomd-application/           # extension use cases/ports
crates/alcomd-domain/                # pure lifecycle/permission values
crates/alcomd-extensions/            # manifest/package/ABI/runtime adapter
crates/alcomd-protocol/              # compatible RPC DTO only
crates/alcomd-store/                 # approved minimal Schema/migration only
crates/alcomd-client/                # official typed client
extensions/                          # same-contract examples/first-party manifests
specs/extensions/
specs/security/extension-threat-model.md
specs/rpc/                           # approved compatible additions only
specs/storage/                       # approved M6 Schema only
docs/adr/
docs/testing/
docs/exec-plans/M6-extension-runtime.md
docs/status.md
feature-parity.toml
xtask/src/main.rs
scripts/
.github/workflows/ci.yml             # only M6 acceptance commands
```

任何公共 RPC、State Schema、permission name、WIT/Extension API、host capability 或数据删除语义在修改前
仍需人工审批。本次审阅只授权 Stop A 的 ADR/spec/Schema/WIT/metadata/synthetic fixtures/contract tests/
migration contract draft；不得修改 production Rust/TS implementation、advertise capability 或发布 CLI/GUI backend。

## 明确排除

- M7 完整 GUI 产品页面、扩展商店、Material Design 3 管理体验和截图 parity。
- M8 MCP 协议/管理产品；M9 Discord Presence 产品逻辑；Local API 与新 SDK。
- v3 migration、bootstrap/updater、installer/signing/dist 和 M12 客户端发行验证。
- 原生动态库、任意 shell/process control、raw socket、任意 filesystem、通用 browser/desktop automation。
- WASI 0.3、热重载、跨扩展 service discovery、通用 dependency injection/workflow engine。
- M6 第一条切片不实现 network、filesystem、clipboard、notification、Discord 或 M7 产品 UI placement。

## 生产依赖审批点

Stop A review 已批准以下精确 production dependency，除此之外均需重新人工审批：

- `wasmtime = 48.0.0`，defaults off，仅 `async/component-model/cranelift/runtime/std`，只进入 Extension Host graph。

明确不批准 `wasmtime-wasi`、`component-model-async`、direct `wit-component`、新 platform sandbox crate 或新
`windows-sys`/`rustix` feature。首次写入 manifest 后立即检查 active graph 与 lock diff。任何其他 Component
tooling、archive dependency 或平台 primitive 都必须重新提交 exact version/features/license/MSRV/
unsafe/native/build-script/lock diff 评估；不得用通用 RPC/HTTP/framework crate 替代窄 Host protocol。

## Release blockers 与风险

- 第一方隐藏能力、权限撤销后仍可调用、跨扩展数据读取或直接项目/数据库访问是 blocker。
- daemon 内加载不受信任 native code、无限 guest 执行、无硬内存/并发限制或 crash loop 是 blocker。
- install/uninstall 半提交、digest 复验缺失、symlink/path collision 或 stale Plan 静默重规划是 blocker。
- UI origin/session 验证不足或 Bridge 暴露 Tauri/private RPC 是 blocker。
- Wasmtime 主版本/LTS 选择不明确、无法及时接收兼容安全修复或三平台行为未经实测是 blocker。
- 将 synthetic parity 描述为真实 v3/Discord/MCP 产品验证是 blocker。

## 统一 Stop A 人工审批结果

统一 Stop A 已于 2026-08-24 通过项目所有者人工审批。review closure 作为独立提交完成并通过 contract gates 后，
可按批准的 Slice A-F 开始 production：

1. `.alcomdext` exact layout/quota、canonical package/publisher/signature、ExtensionId/version/API negotiation。
2. exact WIT world/interfaces、compatibility matrix、当前接口的 Component fixture 与 ambient WASI deny list。
3. exact permission names、specific ProjectId read scope、ExtensionInstanceLease 与 revoke-in-flight semantics。
4. durable desired/runtime state、install/uninstall Plan/Apply/recovery、Schema version/tables 与 RPC/errors/capability。
5. extension-owned key/value API/quota、UI Bridge security envelope/headless harness、exact runtime limits 与 one-host-per-ID topology。
6. Wasmtime/WASI/WIT dependency assessment 及任何生产 dependency/unsafe/platform API 需求。

closure commit 前不得修改 production Rust/TS implementation 或 Cargo manifest/lock。closure 后 production 必须保持
Wasmtime 只进入 Host graph、daemon 不实例化 guest、无 ambient WASI、无 M7 placement，并遵守新的停止条件。

## 验证命令

ExecPlan 修正至少运行：

```text
cargo xtask check
<fixed-python> scripts/validate-metadata.py
pwsh -NoProfile -File scripts/freeze-baselines.ps1 -Check
git diff --check
```

Stop A 完成后至少运行完整 `fmt`、`clippy --locked`、Workspace tests、xtask、metadata、baseline freeze 与 diff gate，
并确认三份锁文件不变。生产实现完成后还必须运行 setup/check/test、WIT/Schema/Manifest compatibility、sandbox
fault matrix、Tauri no-bundle、dependency/unsafe/lockfile gates 和三平台 CI。

## M7 前停止条件

1. contract-first 工件与所有公共合同在统一 Stop A 取得人工审批后才允许 M6 生产实现。
2. 最小 extension lifecycle/ABI/capability/data 垂直切片和真实 hostile/fault tests 全部通过。
3. 第一方/第三方 parity 证明无隐藏 privileged API；`extensions.runtime`/`extensions.abi-v1` 只按真实覆盖更新。
4. 最终提交三平台 hosted CI 成功、SHA 对齐、工作树干净。
5. 项目所有者完成人工验收后 M6 才可正式完成；随后仍停止在 M7 前，不自动开始 GUI 实现。

## 进度日志

- 2026-08-24：M5 已通过最终人工验收并正式完成；acceptance closure
  `c39fa0fc4107bc6fcb2f3873135ede04618346b7` 对应 CI run `32671272354` 三平台全部成功。
- 2026-08-24：创建本 M6 ExecPlan 草案。只规划统一 Extension Runtime、公开 ABI/API、权限、生命周期、
  数据隔离、Host/UI 边界和验收；未修改生产代码、RPC、State Schema、permissions、依赖或 M6 feature/test 状态。
- 2026-08-24：项目所有者完成人工审阅并附最小修正批准 M6 contract-first。冻结 one enabled ExtensionId per Host
  process、无 ambient WASI authority、WIT shape breaking 规则、lease/revocation linearization、desired/runtime
  分离、bounded key/value、Project summary read 第一能力、publisher 信任分层、exact runtime limit 与统一 Stop A；
  production implementation 和 Wasmtime/WASI/WIT 依赖仍未批准。
- 2026-08-24：统一 Stop A 已形成 Manifest/package/signature/archive、WIT ABI v1、permission/lease/revocation、
  lifecycle/State1 persistence contract、RPC/error/hello optional contract、bounded key/value、UI Bridge headless
  envelope、threat model、synthetic fixtures 与 contract tests。隔离依赖评估推荐 `wasmtime 48.0.0` 和
  `ed25519-dalek 3.0.0`，但未修改 Cargo manifest 或 lock file，也未接入生产代码。`fmt`、Clippy、Workspace
  tests、xtask、metadata、baseline freeze、diff/lock gates 全部通过；停止等待项目所有者审批。
- 2026-08-24：项目所有者批准 Stop A 与精确 `wasmtime 48.0.0`、`ed25519-dalek 3.0.0` production dependency，要求先
  以独立 closure commit 修正 desired/quarantine/runtime 三分模型、publisher-bound retained data、uninstall grant
  revocation、logical UI origin、两个 exact Operation kind、16 条 crash evidence 上限与本地/first-party source kind；
  closure contract gates 通过后可直接按 Slice A-F 实施，不得进入 M7。
- 2026-08-24：review closure 已完成：desired/quarantine/runtime 三分、publisher-bound retained namespace、uninstall
  grant revocation、logical UI origin、仅 `extensions.install/uninstall` 两个 Operation kind、每 ExtensionId 16 条
  crash evidence、受控本地 source kind 与 Host child/protocol hardening 均已冻结。M6 contract 6/6、RPC Schema
  22/22、fmt、xtask、metadata、baseline freeze、diff/三锁文件门禁通过；production source 与 Cargo manifest 未修改。
- 2026-08-24：项目所有者批准三个窄 production 合同补充：RPC list 使用版本化 opaque keyset cursor，Host
  protocol 使用显式 `capability-result`，持久化 install plan 固定 `version`、`api_major` 与
  `profile_version`。对应合同测试已永久化，未扩大 RPC/WIT/permission、依赖、unsafe 或平台 API。
- 2026-08-24：M6 Slice A-F 最小 production implementation 已完成：精确 `wasmtime 48.0.0` 仅进入
  `alcomd-extension-host` graph，精确 `ed25519-dalek 3.0.0` 仅进入 `.alcomdext` 验签路径；数据库、
  install/uninstall Plan/Apply/recovery、deny-by-default grant/scope/lease、extension-owned bounded data、
  versioned RPC、one-host-per-ExtensionId、无 ambient WASI 的 Component Model Host、UI Bridge headless
  envelope、crash/quarantine 与 revoke-in-flight 已接入。真实 Component/Host/daemon 测试覆盖 install -> grant ->
  enable -> scoped Project summary -> revoke -> disable -> uninstall、trap/fuel limit/quarantine，以及
  `archive_verified`、`staging_complete`、`package_published`、`state_committed`、`package_moved_to_backup`
  kill/restart checkpoints；均复用原 OperationId/Plan/idempotency。第一方与第三方通过相同 package、grant、
  Host capability 和 data authority 路径。完整 `scripts/check.ps1` 与本地合同/metadata/baseline/unsafe/lock
  门禁通过；等待最终提交自身的三平台 Hosted CI，未进入 M7。
- 2026-08-24：项目所有者确认 M6 最终人工验收通过。最终 SHA
  `b666e8fcac6fd4153750c401b76f2f61f6d2a34a`，production commit
  `9fcd7c31dc1c5707f9490555e2b298d0fa28ca01`，CI run `32724915827`；Windows Server 2025
  成功，Ubuntu 22.04 成功且最高 `GLIBC_2.34`，macOS 15 arm64 成功且九个预期产物均为 arm64 / minos 11.0。
  M6 正式完成，尚未开始 M7。
- 2026-08-25：公开发布前 Extension UI 方向重置为 GUI-neutral Portable UI。M6 backend runtime acceptance 保持有效；
  未发布的 static Web UI、`ui_entry`、Web origin/container 和 headless Web UI integration contract 被 M7 Portable UI
  方向 supersede。此次仅记录 pre-release supersession，不修改 Manifest/WIT/RPC/Permission/State 或生产实现。
