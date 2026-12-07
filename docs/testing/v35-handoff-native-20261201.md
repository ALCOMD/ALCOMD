# 3.5.0 → v4 原生交接测试（2026-12-01）

结论：**正常升级未通过，当前候选不能计为交接验收完成。** Windows 在源程序退出握手前失败；Linux AppImage 已通过握手并执行现行格式初始化器，但初始化失败。stable 拒绝预发布目标的产品断言通过。两处正常升级失败后，源程序、资料和外部工程的保全检查通过。

## 范围与候选

所有者明确授权了本次签名提交、隔离测试检出、临时测试公钥与本地 HTTPS，以及隔离实例的安装、升级和清理。没有授权发布、推送、修改真实端点或正式签名材料；本轮未执行这些写入操作。

- v4：`cd7cc11eb148f282a0d62282606574fa7d57c8f2`。
- 原 v3：`704077760c04fa406b9268f1349a41af784b3cc6`、`05f0260cb881865bd393b2822b01322b0397147e`；临时信任的隔离源码：`41f71a364ea3b08288ebcbaa2674c2ba5ffc08e9`。
- Windows 11 Sandbox 和新建 Ubuntu 22.04 Jammy 隔离根；业务调用使用真实普通账号或 UID 1000。SYSTEM 只用于工具编译和只读证据收集，没有代替业务调用者。
- 使用真实 3.5.0 GUI 创建 indexed LiteDB，包含合成项目、收藏、启动参数、Unity 登记、仓库、模板、备份和未知文件。Unity 是具备真实所需目录与版本元数据的合成探针，不代表实际 Unity 编辑器启动验收。
- 普通 v4、桥接包及初始化器由固定候选构建，使用临时测试信任。Windows 源 GUI 启用既有 devtools，Linux 源 GUI 启用既有测试 WebDriver；其业务源码和五秒握手时限均未修改。
- 测试期间主工作区出现其他任务的改动；它们保留，未并入本轮候选，也未作为本轮验证结果。

Windows v4 产品清单摘要为 `dd7d29256f0ecbc11f5d4c195b80b23c141113dc82c00b3718dd5b7479011e9a`，桥接资产为 `6121208d082f42ce1fcf57d8ebb108049034ce889300a8b4833e602995e8f929`。Linux 清单摘要为 `2b9e4b40f097d899438686d7418ed7da3c80d48ff4bac8e3632b625b056b5c72`，AppImage 桥接资产为 `8661d3dd5eb361390cebf6505e7dac59244e4decf5f42c448092a1e9d8a92cee`。两平台产品签名和实际文件摘要经独立检查，测试私钥未映射给来宾。

## 原生结果

| 场景 | 结果 | 实际达到的边界 |
| --- | --- | --- |
| Windows stable 接收合法签名的 alpha 目标 | 产品断言通过；控制器收尾失败，证据救援后独立核对通过 | 仅请求声明与分离签名，未下载资产、未创建事务，旧 GUI 保持运行，业务资料未改变 |
| Windows 当前用户正常升级，源 helper 为 release + 静态 CRT | 失败 | 真实安装、GUI、资料准备、签名预览和 199,192,064 字节下载通过；helper 生成事务锁后约 0.42 秒退出，无 ACK、部署或清理 |
| Linux AppImage 正常升级，源 helper 为 release | 失败 | 真实 FUSE GUI、签名下载、nonce ACK、旧 GUI 正常退出通过；实际桥接和初始化器均以 UID 1000 执行，资料暂存时扩展预检失败 |
| 已有独立 v4 的拒绝覆盖、丢回执离线恢复、跨账号完成及最后账号清理 | 未执行 | 正常升级前置条件已失败；没有把准备脚本或单元测试记为原生通过 |
| DEB 完整交接 | 未执行 | 工程包与签名 APT 测试源准备完成；没有完整原生升级结果 |
| macOS 原生交接 | 未执行 | 没有原生 macOS 环境 |

stable 用例 `fa28df96-981a-4677-ba8d-ed6c676d9941` 的原始总回执保留为失败：PowerShell 将单条 token 记录解包为标量，收尾读取 `.Count` 时抛错，尚未导出证据。随后仅复制来宾既有证据，确认普通账号 GUI、合法签名声明、两次声明请求及保全断言均通过；没有修改原始回执或用 SYSTEM 重新执行产品。独立结论在该运行目录的 `validation.json`。

## Windows：卸载器路径比较误拒绝

正常升级运行 `716c6001-6589-45a1-9fd9-b880923b4549`，事务 `52a84b37-17f3-49bc-b17e-5ae51cdaaff4`。

`request_context` 通过 `storage::normalize_location` 将源程序路径规范化为 `\\?\C:\...`。`retirement::observe` 也规范化登记的安装目录，因此两者能够匹配。随后它仅从实际 `UninstallString` 剥去双引号，将仍为 `C:\...\unins000.exe` 的路径直接转换为 `PathBuf`，再与规范化目录进行父路径文本比较。Rust 的 `Disk` 与 `VerbatimDisk` 前缀不同，这个比较拒绝了同一个实际目录。

实际 Inno 卸载字符串有正确双引号，没有附加参数。优化版 helper `9ba2081828c0be87d17735c5733a865b9e27e9879bdfea6638df155ff8eeb7cb` 已通过静态 CRT 和 16 项系统 DLL 门禁；其启动至 GUI 错误约 0.42006 秒，事务锁存在，但 `program-retirement.json`、`pending.json` 和 `ready-*.json` 均不存在。因此不能再将失败归因于五秒超时。

使用宿主上已存在的测试目录另行运行了纯只读 Rust 探针：普通父路径与 `canonicalize` 结果不相等，再规范化后相等；探针没有读取真实安装登记或运行产品。精确源码链为原 v3 的 `transaction.rs`、`storage.rs` 和 `retirement.rs:97`。当前用户和全用户分支共用这个比较。

待修复方向（未实施）：复用现有路径规范化或同对象检查，同时保留卸载器格式、归属、文件身份和摘要校验。无需添加兼容别名或放宽目录限制。

## Linux：初始化器选错扩展宿主目录

运行 `310b24ca-acf9-430f-97b8-69cb4e6bb661`，事务 `75a332fb-8f0f-439e-96f7-cbf43babd3c6`。

源 helper `4664915164725c698965487db82c98726b22704b2063d6d551097220acc45ae1` 完成 ACK，旧 GUI 正常退出。实际观察到匹配摘要的源 helper、桥接程序和初始化器，均为 UID 1000。初始化器返回：`state population failed → request failed: PackageInvalid → No such file or directory (os error 2)`。

`native_discord_import.rs:172` 使用 `PlatformExtensionRuntime::new` 的默认宿主位置。该位置由当前可执行文件的同级路径派生，于是独立初始化器寻找 `product-deployment/alcomd-extension-host`。实际已验证的宿主在 `product-deployment/runtime/alcomd-extension-host`。前者不存在，后者摘要匹配产品清单；`ExtensionEngine` 启动预检宿主时将这个 OS 错误映射为 `PackageInvalid`。

Discord 扩展归档本身存在，摘要匹配。暂存数据库以只读方式核对有 8 个模板、0 个扩展和 0 个扩展安装计划，说明失败发生在扩展预检阶段，并非缺少模板种子或 Discord 归档。

原始运行另有一个测试脚本错误：它按字符串匹配 `sourceRoot`，未接受本次合法路径末尾的 `/`，因此总回执显示事务发现超时。实际事务、ACK 和初始化器失败日志均已独立定位；仅修正后续测试脚本的同对象比较，没有重跑或改写此事务。

待修复方向（未实施）：由已经验证的 `productRuntime` 显式指定扩展宿主，保留现有宿主和扩展包验证。不要以搜索路径或回退分支绕过问题。

## 失败后的保全与证据

Windows：六项源业务文件与 GUI 准备后的基线逐项匹配；七项外部项目、备份和 Editor 文件匹配，未知资料文件及程序目录备注保留。旧 GUI、helper 和卸载器仍在，普通 v4 正式资料目录不存在。

Linux：七项外部文件、未知备注、原 AppImage 及邻接回执均匹配。按源 `Snapshot` 的 BTreeMap 算法重算，当前完整源资料和恢复副本均匹配本次 `prepared` 快照及原目录身份。正式 v4 资料目录不存在，成功回执及清理开始标记均不存在；五组暂存资料保留，没有把暂存数据库算成已发布资料。

主要本机证据位于 `target/m12-v35-e2e/`：

- `runs/current-normal-716c6001/`：原始回执、源诊断、进程 token、失败保全与根因分类。
- `diagnostics/windows-path-prefix/`：只读 Rust 复现源码及结果。
- `runs/linux-appimage-normal-310b24ca/`：输入、HTTPS、原生 GUI、进程摘要、事务和失败日志。
- `linux-initializer-host-finding.md`、`linux-failure-preservation.json`：初始化器根因和完整保全对账。
- `v4-artifact-audit.json`、`v4-linux/artifact-audit.json`、`v4-linux/host-signature-audit.json`：产品字节及临时签名验证。

所有 Windows 测试 Sandbox 已按精确 ID 关闭并核对空清单。Linux 本次 HTTPS、图形会话已结束，失败事务及隔离根保留；没有卸载此前借用的 `/proc` 或 `/dev/fuse` 挂载。

## 其他公开前缺口与限制

只读检查另发现两项既有发行设计缺口，未修改公共合同：

1. 同一 stable/beta URL 返回单个平台与格式的声明，但请求没有平台或格式选择信息，不能按当前合同同时开放 Windows、AppImage、DEB 和 macOS。各平台独立本地 feed 的通过不能覆盖此缺口。
2. DEB 首次保留恢复包仅执行 `apt-get download alcomd3=3.5.0-1`。普通独立下载的 DEB 安装并不自动建立这个精确版本的 APT 来源；已配置签名测试源只覆盖带 APT 来源的情形。

此外，Linux 源 helper 的严格 Clippy 仍报告 `retirement.rs` 的 `unused_mut` 和 `cleanup.rs` 的未使用函数；没有改断言或降低门禁。已有 Windows dev 构建失败、构建脚本的空 `CARGO_ENCODED_RUSTFLAGS` 问题、早期夹具顺序和路径问题均保留原始证据，修复测试准备后才使用优化版重新测试；它们没有替代上述产品失败。

本轮没有修复产品代码、改写合同、推送、发布或开放真实桥接端点。需要先修复两处原生阻塞，再重新构建固定候选，完成正常升级及其后的拒绝覆盖、故障恢复和跨账号清理矩阵。M12 仍未完成。
