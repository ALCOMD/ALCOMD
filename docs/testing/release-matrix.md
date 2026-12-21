# 4.0.0 发布测试矩阵

状态：产品、打包与平台技术基线已由 A-024/A-025 批准。2026-12-10 原生安装生命周期重构仍在验收，沿用下文历史证据作为基线。新候选的通过、失败及未执行项见 [M12 本轮取证](../exec-plans/M12-full-product-distribution.md#实施切片和取证)。

2026-11-28 按所有者决定，M12 工程收尾使用 Windows 11 与 Ubuntu 22.04 的原生发行件证据。Windows 两种安装范围和 Ubuntu DEB、AppImage 均通过 `807b55b6` 的隔离 v3 迁移清理对账。Win10 和 macOS 原生测试跳过，Win11 剩余桌面用例延期，均记为未执行。公开 4.0.0 暂缓，仍按 A-017 放行。实施顺序、签名和生产放行见 [M12 实施计划](../exec-plans/M12-full-product-distribution.md)。

已用合成签名完成三目标离线验签和 Windows 实际运行文件的暂存核对。六种完整包及对应客户端验收按下表追踪。[阶段 1 运行载荷证据](../exec-plans/M12-full-product-distribution.md#阶段-1-运行载荷)

## 产品发行单元

ALCOMD 是一个基于 Rust 的本地应用平台，其官方 GUI 使用 Tauri 构建。

正式发行物包含 `alcomd-core`、`alcomd-gui`、`alcomd` 和 `alcomd-updater`。第一方扩展使用通用包合同独立发行。
`tauri build` 生成的单一 GUI bundle 不是完整产品发行物。

## 三个平台、六种主要发行格式

| 平台 | 主要用户格式 | 建议资产名称 | 4.0.0 blocker |
|---|---|---|---:|
| Windows x86_64 | Inno Setup EXE | `ALCOMD_4.0.0_windows_x86_64_setup.exe` | 是 |
| Windows 11 x86_64 | 官网 MSI | `ALCOMD_4.0.0_windows_x86_64.msi` | 是 |
| Windows 11 x86_64 | 微软商店 MSIX | `ALCOMD_4.0.0_windows_x86_64.msix` | 是 |
| macOS arm64 | DMG | `ALCOMD_4.0.0_macos_aarch64.dmg` | 是 |
| Linux x86_64 | AppImage | `ALCOMD_4.0.0_linux_x86_64.AppImage` | 是 |
| Linux amd64 | DEB | `ALCOMD_4.0.0_linux_amd64.deb` | 是 |

DEB 应用内升级须使用相邻签名版本验证。检查 Core 只选择 DEB，用户确认后桌面请求 Polkit 授权，APT 完成升级，原账号重新打开 GUI，dpkg 版本与目标一致。另测取消授权、缺少认证代理、包管理器占锁及包被篡改，确保不误报成功并可重试。

官网 EXE 和 MSI 各用一个文件提供当前用户和全用户安装。对应的签名和更新清单作为辅助资产交付。

MSI 另核对[应用内更新](../exec-plans/M12-full-product-distribution.md#六格式更新入口与-msi-升级2026-12-21)。两种范围均保留原目录和资料，检查取消后重试、协作退出、占用中止、同范围升级及安装失败回滚。全用户安装另核对 UAC。已有 WiX 合成包与隔离条件记录，实际升级结果单独登记。

WinGet 社区源使用已冻结的官网 MSI，并核对包地址与 SHA-256。WinGet 的 `msstore` 源按正式 Store ID 获取商店版。分别验收安装、更新、卸载和渠道选择。[WinGet 验收合同](../exec-plans/M12-full-product-distribution.md#winget)

每种格式分别用隔离账号验证应用内取消、确认前提示自动重启、删除成功后自动重启进入首次引导、卸载和重装、其他客户端或任务阻止删除，以及 Core 无法启动时的本机 CLI 清理。确认扩展包、私有数据、所有内部模板和整个 Unity 迁移恢复目录被删除，项目、项目备份、外部导出的模板、专用目录之外的未知文件和链接目标保留。确认内部目录内其他未知文件、改名缓存和浏览器资料均被删除。验证历史路径重叠和内部备份目录非空均在删除前中止。项目和备份路径与内部目录相同、包含或被包含时应拒绝保存，相邻目录应允许。EXE 和 MSI 另测默认保留、显式选择、取消、静默、全用户安装与修复升级。MSI 另测 SID 不匹配和显式静默清理。系统直接删除程序与应用内主动删除分别记录。

各渠道都验证关闭旧版后从发行件原位更新、外部 CLI／SDK 首次连接、默认卸载保全和重装读回。可由产品控制的入口还需验证降级拒绝、同包重装和不同来源接管拒绝。通过系统工具执行的操作按各自承担的安装事务验收。[六格式安装合同](../exec-plans/M12-full-product-distribution.md#六格式安装更新与卸载一致性)

## Windows 安装范围矩阵

MSI 在两个范围分别检查开始菜单和默认勾选的桌面入口。预置同名失效入口后确认替换并启动 GUI。取消勾选时确认桌面未被改动，重大升级继承选择，修复补回缺失的已选入口，卸载清除所安装的入口。模拟选中位置不可写，确认安装失败并回滚。

官网 EXE 和 MSI 都支持原范围升级与修复。跨范围通过系统卸载与重装显式切换。商店版在首次激活前检查其他 v4 入口，三个渠道均核对卸载后资料保全和包外 IPC。

| 场景 | 预期行为 |
|---|---|
| 当前用户默认安装 | 不提升；安装至 `%LOCALAPPDATA%\Programs\ALCOMD\`；只写用户 PATH |
| 所有用户显式安装 | 仅在用户选择后请求 UAC；安装至 `%ProgramFiles%\ALCOMD\`；只写系统 PATH |
| 当前用户转所有用户 | 在系统卸载原范围并默认保留资料，再选择全用户安装，核对旧用户 PATH 与登记已撤下 |
| 所有用户转当前用户 | 在系统卸载原范围并默认保留资料，再选择当前用户安装，核对旧系统 PATH 与登记已撤下 |
| 多用户 | 用户数据与全局程序文件隔离，非安装用户不得继承错误的用户级状态 |
| 自定义路径 | 所有写入、升级、卸载和恢复均使用解析后的真实安装根，不能退回默认路径 |

Inno 和 MSI 应在安装根目录各放一份 Core、GUI、客户端和更新器。核对根目录的签名清单、快捷方式、文件关联、客户端命令与 MCP STDIO。只向所选范围的 PATH 添加安装根目录，更新不得重复添加 PATH，卸载只移除安装器创建的精确条目。

Windows 官网 EXE 的安装、修复、覆盖、升级和卸载由 Inno Setup 执行。应用内更新校验完整新版 EXE 的应用层签名和摘要，并按原安装范围和目录启动它。手动打开同一份 EXE 使用相同的部署入口。Windows 实包复验需核对双范围、由另一管理员提供 UAC 凭据时的登录用户资料、同版本异构建替换、损坏组件后的修复和卸载。Windows Authenticode 按 A-025 为可选项。

Windows 正式测试 Windows 10 22H2 与 Windows 11，不增加主动拒绝更旧版本的应用级检查。
WebView2 Evergreen Runtime 必须覆盖已安装、缺失后在线 Bootstrapper、离线 Standalone
Installer、安装取消与失败恢复。

Windows 11 Sandbox 已通过当前用户与全用户夹具的登记和卸载验证，并打开了使用已安装 WebView2 的原生 GUI。正式 Windows 10 22H2 与 Windows 11 矩阵仍需使用完整产品验证安装、启动、WebView2 部署、托盘、注册表、用户数据路径、升级、回滚和卸载。[Windows 登记及夹具验收](../exec-plans/M12-full-product-distribution.md#2026-11-25-windows-core-安装登记)

Windows 11 的完整 Inno 实包 `72a85893` 已通过双范围的 12 项卸载与启动互斥检查。全用户验收使用两个普通账号和实际 SDK 持续连接。[Windows 跨账号卸载](../exec-plans/M12-full-product-distribution.md#2026-11-25-windows-跨账号卸载)

## macOS 安装与 CLI

- DMG 中的 `ALCOMD.app` 必须包含目标平台所需的完整产品组件，所有 arm64 产物使用
  `MACOSX_DEPLOYMENT_TARGET=11.0`；不增加额外应用级系统版本门槛。
- 当前允许未做 Developer ID 签名与 notarization。按所有者决定，本轮跳过真实 macOS 的
  复制、首次启动、Gatekeeper 用户操作和升级等原生验收。Hosted 用只读挂载核对实际 DMG，
  并保留三平台自动化门禁。
- 拖入 Applications 不得隐式修改 shell 配置。
- 退出旧版后用 Finder 在同一路径替换整个应用。验证包外 CLI／SDK 在 GUI 启动前找到新版，及旧版拒绝接管已登记资料。移到废纸篓保留用户资料。
- GUI 提供用户主动触发的“安装命令行集成”，创建稳定的 `alcomd` 入口；重复执行、升级
  与移除必须幂等且可审计。
- 4.0.0 不以 PKG 作为普通用户主发行格式。

## Linux 安装与 CLI

AppImage 首次运行不自动写入应用菜单。从「关于」添加后核对图标和启动目标，移动镜像后重新打开并修复，再移除。检查外部修改的入口得到保留，CLI、协议关联和 DEB 菜单均不受影响。

- AppImage 与 DEB 在 Ubuntu 22.04 x86_64 基线构建；逐个扫描 ELF，最高所需 glibc 符号版本
  不得超过 `GLIBC_2.35`。
- DEB 将公开命令安装为 `/usr/bin/alcomd`，内部组件位于软件包管理器控制的应用目录；
  应用不得自行覆盖 `/usr/bin` 或其他由软件包管理器拥有的文件。
- AppImage 是便携格式；GUI 可在用户明确请求后创建 `~/.local/bin/alcomd` 命令入口，
  入口不得假定 AppImage 永久位于某个固定路径。
- RPM、Flatpak 与 Snap 不属于 4.0.0 blocker。

Ubuntu 22.04 的签名工程 DEB 已验证缺失依赖时拒绝首装及依赖恢复，并覆盖更新下载中断、解包存储故障和实际配置触发器中断。正式 DEB 按冻结资产摘要复验。[缺失依赖](../exec-plans/M12-full-product-distribution.md#2026-11-27-deb-缺失依赖复验) · [下载中断](../exec-plans/M12-full-product-distribution.md#2026-11-27-deb-下载中断复验) · [存储故障](../exec-plans/M12-full-product-distribution.md#2026-11-27-deb-解包存储故障复验) · [配置触发器中断](../exec-plans/M12-full-product-distribution.md#2026-11-27-deb-配置触发器中断复验)

独立下载 DEB 的隔离演练覆盖签名清单、包摘要、撤回、相同字节恢复、离线 APT 安装及 Core 冷启动。[DEB 独立下载发行演练](../exec-plans/M12-full-product-distribution.md#2026-11-27-deb-独立下载发行演练)

## 统一发行流水线

全产品发行通过 `cargo xtask dist --target <target>` 分阶段完成。

1. 构建目标平台 Rust 组件与 GUI 前端。
2. 使用 Tauri 编译 `alcomd-gui`，但不把其 bundle 当作最终产品。
3. 核对主产品的四个程序和独立扩展的发行边界。独立包另行验证来源、目标和摘要。
4. 收集所有 release-blocker 组件到统一 staging 目录。
5. 验证组件清单、版本一致性、权限、许可证与禁止旧身份。
6. 调用 Inno Setup、MSI、MSIX、DMG、AppImage 或 DEB 打包工具链。
7. 生成应用层签名/摘要与更新 Manifest；仅在当前策略启用时执行 Authenticode 或 Apple
   Developer ID/notarization。
8. 执行安装、升级、卸载、范围转换、更新恢复和残留测试。

`npm run gui:build` 仍可用于 GUI 构建验证，但不是完整产品发行命令。

Windows Inno、macOS DMG、Linux AppImage 和 Linux DEB 的原生输入由 `--package-layout` 导出。使用 `--package` 可以在对应系统上直接组装完整资产。该步骤读取经签名的运行目录，核对当前干净检出的 SHA 和 Git 签名，并在新目录中原子发布资产及工程回执 `asset.json`。

```text
cargo xtask dist --target x86_64-unknown-linux-gnu --package --format deb \
  --source-sha <signed-commit> --staging <signed-runtime> --output <new-directory> \
  --packager /usr/bin/dpkg-deb --packager-sha256 <tool-sha256>
```

Inno 使用 `--format inno`，提供 ISCC 和既有的 `--webview2-bootstrapper`、`--webview2-bootstrapper-sha256`。AppImage 使用 `--format appimage`，提供 appimagetool 及 `--appimage-runtime`、`--appimage-runtime-sha256`。macOS arm64 使用 `--target aarch64-apple-darwin --format dmg --packager /usr/bin/hdiutil --packager-sha256 <tool-sha256>`。组装后只读挂载 DMG，复验完整运行载荷、GUI 入口、bundle 元数据及 Applications 快捷方式。

输出目录的父目录须已存在，源码树内的暂存应位于 Git 忽略目录。工程回执记录格式、目标、源码与版本、实际资产字节和摘要、签名运行清单摘要及打包工具摘要。正式发布清单的签署和公开继续按审批矩阵执行。

## 迁移入口与更新源

- ALCOMD3 3.4.0 是最后一个受支持的 v3 迁移入口版本，不执行完整 v4 替换迁移。
- 更早公开 v3.x 必须先通过旧更新链升级到 3.4.0。
- Windows 3.4.0 从冻结更新 API 发现、验签并启动 v4 bridge installer。Windows 旧版在启动被接受后退出。
- AppImage 和 macOS 使用用户主动启动的独立 bridge。公共旧源须验证相应客户端不会执行原位替换式更新。DEB 由包管理器交接程序文件，数据迁移按账号执行。
- v4 bridge installer 安装完整 v4 产品，并包含或调用 `alcomd-bootstrap` 完成迁移协调、健康
  检查、清理与回滚。
- 不支持的旧 v3.x 直接启动 bridge 时必须安全拒绝并提示先升级到 3.4.0。

必须覆盖：旧版到 3.4.0、3.4.0 到签名 bridge、bridge 到完整 v4、任一故障点保持可恢复，
以及 DEB 由软件包管理器接管程序文件升级的独立路径。

## 用户目录与功能对照

- 默认 Documents、OneDrive 重定向、非 ASCII 用户名与路径、自定义项目/备份目录。
- 目标目录已存在、文件被占用、权限不足与磁盘空间不足。
- v3 与 v4 对相同项目副本的最终结果。
- GUI、CLI、MCP、RPC 和扩展入口调用同一用例；JSON 输出与错误码保持合同。
- GUI 功能、状态、错误、进度和可访问性等价，不要求像素复刻。

## 并发、扩展与故障注入

同时验证一个 GUI、两个 CLI、多个 MCP 客户端与多个扩展；同项目写入串行、不同项目并行，
取消和断线可恢复。通过「客户端」页核对连接的建立、释放和重连。测试 STDIO 及带同账号监听期凭据的 HTTP 和 HTTPS。Discord 独立安装，启用后在 GUI 关闭时继续运行，停用或卸载后清除 Presence。

原生扩展按 [T01 至 T18](../exec-plans/native-extension-system.md) 逐项取证。核验资源包零执行、窗口内页面、CLI 和 MCP 目录变化、受理回执、同键恢复、日志归属、维护退出及安装资料保全。

每个平台和格式都要覆盖安装快照、迁移、升级、卸载与 residue audit，并在迁移、数据库提交、
网络、包校验、签名、扩展后端、daemon、bootstrap 和 updater 的关键阶段注入故障。
