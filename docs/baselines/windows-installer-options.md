# Windows 全产品安装器基线

A-024 与 M12 阶段 0 已冻结 Windows 安装合同。永久 AppId 从产品清单读取，当前用户和所有用户共用该值。[产品清单](../../alcomd.product.toml) · [阶段 0 发行合同](../exec-plans/M12-stage-0-release-contract.md)

安装向导和卸载选项于 2026-12-07 修订。实包验收另见 [M12 实施计划](../exec-plans/M12-full-product-distribution.md)。

## 产品边界

ALCOMD 是多组件 Rust 本地应用平台，只有 `alcomd-gui` 是 Tauri 应用。Windows 安装器部署
完整产品，不是单独的 Tauri GUI bundle。以下旧候选已被全产品打包模型替代：

- 单个 Tauri NSIS `installMode = both`。
- 两个 Tauri NSIS 安装器。
- 当前用户 NSIS + 全局 WiX/MSI。
- Tauri Updater 作为整个产品的权威安装/更新系统。

Superseded by the full-product packaging model.

## 正式安装器

Windows x86_64 主安装器是单文件 Inno Setup EXE：

```text
ALCOMD_4.0.0_windows_x86_64_setup.exe
```

同一安装器支持两个互斥模式：

| 模式 | 默认 | 提权 | 安装路径 | PATH scope |
| --- | ---: | ---: | --- | --- |
| 当前用户 | 是 | 否 | `%LOCALAPPDATA%\Programs\ALCOMD\` | 用户 PATH |
| 所有用户 | 否 | 用户明确选择后请求 | `%ProgramFiles%\ALCOMD\` | 系统 PATH |

当前用户与所有用户安装不得同时存在。安装器必须发现另一 scope，生成可理解的转换计划，并在
成功安装、bootstrap 健康检查和旧 scope 清理之间保持可恢复性。

## 安装向导

- 英语、日语及简体中文覆盖安装与卸载界面。安装程序使用产品图标、现代向导和产品许可证。
- 两个范围均创建开始菜单入口。首装默认在对应范围的桌面创建同名入口，用户可以取消勾选。Inno 在安装、更新和修复时按产品显示名直接替换选中位置的同名普通快捷方式，实际写入失败时报告安装失败。卸载只移除路径和摘要仍与归属记录匹配的快捷方式。
- 交互式同版本修复可选择创建桌面快捷方式，并补齐缺失的开始菜单入口。核验通过后完成页可启动 GUI。传入 `/NOICONS` 会在当次运行跳过两类快捷方式。
- 官网 EXE 在写入前比较同范围安装的签名载荷清单。版本与载荷一致时走修复。版本一致且已验签的载荷不同，或遇到另一安装渠道时，交互向导可在确认后打开经过核验的 Inno 或 MSI 卸载器。只有卸载成功、旧安装登记已清除且重新检测通过，才继续原向导。取消、失败、无法核验或转到 Windows 设置时停止安装。静默安装只报告冲突。发现已知较新版本时在卸载和写入前阻止降级。
- 交互式首装成功后，完成页可启动产品，默认勾选，在原始登录账号下执行。静默部署、更新、修复和范围转换继续按各自流程驱动程序。安装完成页通知用户重新打开终端即可使用 CLI。
- 已经登记的 `alcomd://` 协议继续按安装实例管理。EXE 的模板文件关联延期。

### MSI 快捷方式

两个安装范围均创建开始菜单入口，首装默认勾选桌面快捷方式。桌面入口是独立的 Windows Installer 功能 `DesktopIcon`，重大升级继承选择。安装器直接替换选中位置的同名快捷方式。创建后在事务内读回，入口缺失、目标不符或携带额外参数均使安装失败。卸载由 Windows Installer 管理对应组件。

## 卸载资料选项

普通卸载默认保留用户资料。当前用户 Inno 安装的交互卸载可勾选移除本机应用资料，勾选后须再次确认。该选项仅在程序卸载完成后处理当前账号的 `%LOCALAPPDATA%\ALCOMD\data`，范围限于可核验的状态库、设置和包缓存。保留其他位置的资料，以及系统凭据、项目和备份。发现未知内容、安装的扩展资料、待恢复文件或重解析点时保留整个资料目录并提示用户。

全用户卸载、静默卸载、渠道切换的默认卸载和范围转换自动退役都保留账号资料。

## 产品布局与 CLI

```text
ALCOMD/
├─ alcomd.exe
├─ alcomd-core.exe
├─ alcomd-gui.exe
├─ alcomd-updater.exe
└─ 运行库、许可证与签名清单
```

Inno 与 MSI 将已登记的安装根目录加入对应范围的 PATH。扩展程序与资料独立存放，程序维护时由 Core 协调其退出。

PATH 合同：

- 当前用户安装只写用户 PATH；所有用户安装只写系统 PATH。
- 更新幂等，不重复添加相同条目。
- scope 转换先建立新入口，Commit 后删除旧 scope 精确条目。
- 卸载只删除安装器创建且与当前安装目录精确匹配的条目。
- 安装结果提示已打开终端可能需要重新启动。

## Inno Setup、Updater 与 Core 职责

Inno Setup 部署完整产品，登记卸载程序、快捷方式、协议和 CLI。安装器调用 Updater 核验载荷、执行装卸预检与范围转换，并协调程序停止、版本切换和中断恢复。正常更新使用 Updater 和应用层已验签的 Inno 包。

用户关闭应用后可直接运行已下载的官网新版 EXE。当前用户和全用户安装沿用各自的安装根和范围原位升级。此入口要求包内离线验签、资料保全和可恢复切换，随首发实包验收。

客户端按受验证的安装位置直接启动 Core。已安装的 Core 核验载荷与平台归属，完成当前账号的产品登记，并在持有适用的运行租约时提供 IPC。

安装和更新使用系统 WebView2 Evergreen Runtime。当前用户安装接受机器或本账号的运行时，全用户安装要求机器运行时。缺少运行时会在写入产品前阻止安装或更新，向导提供 Microsoft 下载入口。离线环境可从其他设备下载后独立安装 WebView2。产品 EXE 无内置 WebView2 安装器。

现行 v3 交接由 [v3.5 独立交接程序](../exec-plans/M12-v35-handoff-contract.md) 执行。Windows 官网安装器只处理普通 v4 安装。

## 正式发行流水线边界

`cargo xtask dist --target x86_64-pc-windows-msvc` 已接通组件构建、暂存、载荷验签与 Inno 夹具导出。正式 Inno 打包、资产清单、应用层签名和更新接线按 M12 实施。Tauri 构建提供 `alcomd-gui.exe`，由全产品打包流水线收集。[M12 实施计划](../exec-plans/M12-full-product-distribution.md)

## 必测合同

- Windows 原生验收按 M12 当前批准的客户端矩阵完成。
- 复验已安装系统 WebView2 和缺失两种情况，核对当前用户和机器级运行时的识别、下载入口及阻止写入。
- 当前用户安装在无管理员凭据账号中成功且不出现 UAC。
- 只有用户明确选择所有用户安装时请求 UAC；覆盖同意、取消、凭据错误和恢复。
- 两 scope 不可并存；覆盖双向转换、应用关闭时的双范围独立 EXE 离线升级、降级阻止和崩溃恢复。
- PATH 添加、去重、转换、卸载和同名第三方条目保留。
- 完整组件清单、版本一致性、应用层验签、未签名 SmartScreen 路径、错误架构、损坏/缺少
  组件和许可证清单。
- Unicode、空格、长路径、文件占用、磁盘不足、重启和 WebView2 缺失/离线。
- 安装、更新、卸载、repair/reinstall 和未知文件保留。
- 英、日、简中交互首装覆盖语言、品牌、许可、桌面快捷方式选中与取消、交互式完成后启动及静默不启动。检查更新保留选项、直接替换选中位置的同名快捷方式、卸载精确移除并保留后来被修改的入口。
- 复验交互卸载默认保留、勾选与确认移除、确认取消、发现未知或重解析内容后保留资料。核对全用户与静默卸载保留资料。
- v3 bridge 在启动安装器、UAC、部署、bootstrap、Health Check 和旧版卸载每个故障点恢复
  v3.4.0 与用户数据。
- 验证 v3 交接后 v4 已批准的独立系统入口仍有效。EXE 的模板文件关联延期。

## 官方依据

- Inno scope override：`https://jrsoftware.org/ishelp/topic_setup_privilegesrequiredoverridesallowed.htm`
- Inno command line：`https://jrsoftware.org/ishelp/topic_setupcmdline.htm`
- Inno AppId：`https://jrsoftware.org/ishelp/topic_setup_appid.htm`
