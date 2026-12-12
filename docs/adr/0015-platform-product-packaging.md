# ADR: 多组件产品与跨平台全产品打包

- 状态：Accepted
- 日期：2026-08-16

## 背景

ALCOMD 的六个发行程序为 Core、GUI、CLI、MCP、Updater 和 Importer。只有
`alcomd-gui` 使用 Tauri。把 Tauri GUI bundle 当作完整产品发行物，会遗漏非 GUI 组件，并让
Tauri Bundler 错误地主导产品组成、安装、更新和迁移生命周期。

统一产品描述：

> ALCOMD is a Rust-based local application platform with a Tauri-powered official GUI.

> ALCOMD 是一个基于 Rust 的本地应用平台，其官方 GUI 使用 Tauri 构建。

## 决策

1. ALCOMD 是 Rust Workspace 和多组件本地应用平台；`alcomd-gui` 是唯一使用 Tauri 构建的
   官方 GUI 子应用。
2. 安装器和发行包安装完整 ALCOMD 产品，不是单独安装 Tauri GUI。
   扩展独立发行。安装包内只交付产品自身程序。扩展程序从已经核验的独立安装目录启动。[原生扩展合同](../exec-plans/native-extension-contract-review.md)
3. 正式发行由未来的 `cargo xtask dist --target <target>` 统一构建、收集、验证、签名和打包
   release-blocker 组件。这里不是全面禁止 Tauri Bundler：`tauri build`/Tauri Bundler 可以
   构建 GUI，也可以参与适合的平台打包步骤，但必须是由 ALCOMD 流水线控制的子步骤。
4. Windows x86_64 官网提供 Inno Setup EXE 和 MSI，微软商店提供 MSIX。单个 EXE 与单个 MSI
   分别支持当前用户和所有用户安装，均默认当前用户。选择所有用户时请求管理员权限。
   新增 MSI 与 MSIX 首发面向 Windows 11。
5. macOS Apple Silicon 主格式是包含完整 `ALCOMD.app` 产品组件的 DMG；4.0.0 普通用户
   主格式不采用 PKG。当前 Apple Developer ID 签名与 notarization 不是发布 blocker，允许
   未签名、未公证发行，但必须验证并记录真实用户启动路径和系统警告。
6. Linux x86_64/amd64 同时发布 AppImage 与 DEB，二者都包含各自发行范围要求的完整组件；
   RPM、Flatpak、Snap 不阻塞 4.0.0。
7. Inno 和 AppImage 的整产品更新使用 `alcomd-updater` 和经过 ALCOMD 应用层签名校验的完整发行载荷。MSI、MSIX、DMG 和 DEB 使用系统支持的程序替换入口，Core 在接入账号资料前核对适用的发行和安装归属。各格式默认保留用户资料。[六格式安装合同](../exec-plans/M12-full-product-distribution.md#六格式安装更新与卸载一致性)
8. 按 2026-12-03 修订，ALCOMD3 3.5.0 是唯一自动迁移入口。其一次性交接程序验签并部署对应格式的普通 4.0.0 安装包，负责旧资料转换、恢复源、事务和获批的旧实例清理。配对 v4 初始化器随 3.5.0 交付。v4 的通用手动导入继续读取 v3、ALCOM、VCC 来源。安装器脚本不得解析 v3 数据库或修改 Unity 项目。

## 平台 CLI 集成

- Windows：产品布局分为公开 `bin/alcomd-cli.exe` 与内部 `runtime/`。仅把 `ALCOMD/bin`
  加入用户或系统 PATH；内部程序不作为普通终端命令公开。
- macOS：DMG 中的 `ALCOMD.app` 包含 CLI。拖入 Applications 不修改 shell 配置；用户通过
  GUI 的“安装命令行集成”操作主动创建稳定入口。
- Linux DEB：公开 CLI 安装到 `/usr/bin/alcomd-cli`，内部程序进入受包管理器管理的应用目录；
  应用不得覆盖包管理器拥有的文件。
- Linux AppImage：GUI 提供用户主动启用的集成，可在 `~/.local/bin/alcomd-cli` 创建稳定入口；
  不假设 AppImage 本体位于固定路径。

## 安装维护与 Core 启动

Inno Setup 负责部署文件、卸载登记、快捷方式、`alcomd://`、文件关联、CLI PATH 入口和调用
`alcomd-updater`。它不得持有业务迁移逻辑。

Updater 负责 v4 安装和更新期的组件停止、恢复与协调。官方和第三方客户端复用产品定位并直接启动 Core，由 Core 核验安装与当前账号的登记。旧资料转换、
恢复及清理由 3.5.0 交接程序负责，随 3.5.0 交付的初始化器核对并发布现行格式状态。普通 v4 继续提供手动导入。
当前用户与所有用户安装不得同时存在；安装范围转换必须被显式检测、计划并验证。

## 结果

- Tauri Bundler 仍是允许评估和使用的构建/打包工具；被否定的是它作为整个 ALCOMD 产品
  安装框架或生命周期权威的地位，而不是工具本身。
- 当前允许 Windows 安装器没有 Authenticode、macOS DMG/app 没有 Developer ID 签名与
  notarization；这只放宽操作系统平台签名门槛，不放宽安装资产、updater、Manifest、扩展和
  包完整性合同。
- `npm run gui:build` 与 `tauri build` 只证明 GUI 可构建，不是产品发行命令。
- Windows EXE 与 MSI 各有当前用户和所有用户两种范围。MSIX 由微软商店分发。签名、更新包和清单是辅助发行产物。
- 正式发行必须验证 staging 中所有组件版本、权限、许可证、签名和原子更新兼容性。
- Inno Setup、DMG、AppImage、DEB 和 `xtask dist` 的实现进入独立后续 ExecPlan；本 ADR 不
  授权在 M-1 编写安装器、安装工具、生成发行包或修改当前计算机。

## 被替代方案

以下方案均被全产品打包模型替代（Superseded by the full-product packaging model）：

- 单个 Tauri NSIS `installMode = both`。
- 两个 Tauri NSIS 安装器。
- 当前用户 NSIS + 全局 WiX/MSI。
- Tauri Updater 作为整个 ALCOMD 产品的权威安装/更新系统。
