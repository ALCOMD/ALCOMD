# 原生扩展的官方 GUI 验收

对应[原生扩展计划的 T15](../exec-plans/native-extension-system.md)。只测试仓库现有 GUI。Chromium 检查界面行为，Windows 桌面测试还经过真实 WebView2、Tauri 命令、账号 IPC、Core 和示例扩展进程。

## Chromium

在仓库根目录安装好工作区依赖和 Playwright Chromium 后执行以下命令。

```powershell
npm.cmd run check
npm.cmd run test:browser --workspace @alcomd/gui -- --project=chromium m7-extension-workspace.spec.ts m7-extension-pages.spec.ts m7-extension-review.spec.ts m7-h4-management.spec.ts m8-extension-sources.spec.ts m8-extension-tools.spec.ts onboarding.spec.ts desktop-links.spec.ts m7-request-errors.spec.ts
```

这些用例覆盖从网址、文件、系统关联和引导进入安装流程，关闭、拒绝、恢复确认，手动更新以及回执丢失时复用请求。多页测试覆盖独立会话、前进后退、修订冲突、草稿、断线、迟到响应、键盘、缩放、三种语言、Windows 原始路径和部分组件不可用。明暗主题、小窗口滚动和从其他客户端停用扩展还分别由 Material、响应式布局和事件套件验证。

浏览器使用可控的 Core 夹具。页面内容由官方 GUI 按协议构建控件树，扩展不提供 Web 页面。对其他图形客户端不要求浏览器能力，也不要求用第二个 GUI 复测本轮功能。

2026-12-12 的 Windows 本地验证使用仓库的 Chromium 配置与浏览器夹具。默认测试启动器未能从环境中找到 Node，本轮显式使用本机 Node，配置独立的本地预览端口和输出目录。全量首轮 829 项中 824 项通过，5 项失败。扩展页面标题在常规窗口错误换行，修复后仅窄窗口使用换行布局。另四项的设置分区断言漏掉了现有的「产品更新」，现已在三语分区及设置与日志组合测试中逐项核对该分区。修复后合并复测这 5 项全部通过，另有覆盖缩放、窄窗滚动、页头与日志卡片的 7 项定向回归通过。未对最后的修改再跑第二轮全量套件。

工作区 `npm.cmd run check`、`npm.cmd run build` 和 `npm.cmd test --workspace @alcomd/sdk` 通过。Vite 对体积超过 500 kB 的主脚本块发出提示。复测以上 5 项可运行以下命令。

```powershell
npm.cmd run test:browser --workspace @alcomd/gui -- --project=chromium m7-settings-sections.spec.ts m7-utility-pages.spec.ts m7-accessibility.spec.ts --grep "every M1-M7|Settings switches|Settings uses shared sections"
```

单独补测了扩展任务 `extensions.invoke`。三种语言分别验证扩展上报 37% 进度后，Core 无法确认结果时任务详情与列表均标出「结果未知」，不再显示进度，也不引导直接重试。连同普通任务分页、错误详情共 5 项通过。此组新增 3 个三语用例，不计入上方首轮 829 项。此轮前端检查与构建也已通过。

```powershell
npm.cmd run test:browser --workspace @alcomd/gui -- --project=chromium m7-h3-contextual.spec.ts --grep "extension tasks|operation detail retries|Tasks preserve"
```

更新审阅 `m7-extension-review.spec.ts` 定向 10 项通过。三语新增用例验证从纯资源更新到常驻原生程序的提示、新旧版本和作者、安装来源、运行模式、发生变化的入口与资源，以及完整的新版本清单。URL 与本地文件切换、同源更新沿用已有重试用例。三语新增的 3 项未计入首轮。复测时简体中文和日语窗口宽度为 480 像素。当前协议合并列出新增、移除或内容变化的名称，界面不自行推断每一项的变化方向。

## Windows 真实窗口

使用已安装 WebView2 的交互式 Windows 会话。运行期间当前账号的 Core 端点需要空闲。启动器为本轮建立独立的 `target/extension-desktop-*`，将新建数据库、WebView2 资料、引导状态、测试扩展和合成输入限制在该目录。Core 在建库前取得实例互斥锁。已有实例占用时启动器终止，不关闭已有实例。只使用下方命令由项目示例生成的测试包。

```powershell
npm.cmd run build --workspace @alcomd/gui
cargo build -p alcomd --bin alcomd
cargo build -p alcomd-testing --example unitypackage-inspector
python extensions/examples/unitypackage-inspector/package.py --samples
$artifacts = cargo test -p alcomd-gui --test extension_desktop --features tauri/custom-protocol --no-run --message-format=json
if ($LASTEXITCODE -ne 0) { throw "Tauri integration build failed" }
$test = $artifacts | ConvertFrom-Json | Where-Object { $_.target.name -eq "extension_desktop" -and $_.executable }
node apps/alcomd-gui/scripts/test-extension-desktop.mjs $test.executable
```

测试窗口使用正式前端构建、相同的命令注册表和窗口启动代码。测试目标关闭自动启动 Core，使用独立窗口标识，绕开生产单实例转发和系统关联注册。测试专用脚本只通过窗口的实际控件完成操作，借助测试事件把结果返回给启动器。无需开启调试端口。脚本成功时输出 `passed: true`，同时在临时目录保留 `result.json`。默认整仓测试忽略该交互式用例，须单独运行上述命令。

2026-12-12 在 Windows 本机通过的路径包括检查安装摘要，安装并启用 Unity Package Inspector，填写含非 ASCII 字符和空格的原路径，切换页面时保留草稿，解析 28 个资产，分别显示 25 和 3 条记录，刷新第二页，展示损坏包错误，打开说明页并返回新会话。退出时 WebView2 报告一次窗口类注销警告（Windows 1412），测试进程退出码为 0。桌面场景只覆盖当前 Windows 窗口。断线注入、冲突、键盘、三语和缩放由 Chromium 验证。
