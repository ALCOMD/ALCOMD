# 原生扩展系统本地验收

2026-12-12，Windows x86_64 开发工作树。基线 `fa7bfab3c310c93f31641d1b8805d0d73c74dc71`，同时整合送审基线 `7ce1ea33` 新增的首次引导变更和本地扩展页改动。所有测试使用新建的 State1、合成文件及临时工程，网络相关测试使用隔离服务或单独注明的公开附件。未改动用户的既有数据库、发布页、签名或远端配置。工作树未提交。本文记录本地验证，不能据此签发正式发布。

[实施步骤](../exec-plans/native-extension-system.md) · [决策和切换边界](../exec-plans/native-extension-contract-review.md) · [GUI 证据](native-extension-gui.md) · [独立项目与重发证据](native-extension-reissue.md)

## 2026-12-13 单向生命周期复验

使用 Windows x86_64 本地优化构建，候选摘要见[清单](native-extension-reissue.json)。本节取代 12 月 12 日的旧驻留结论。未启动真实 Unity 会话，没有向 Discord 发布状态。未在其他操作系统实机验收。

- 隔离 Core 安装 Discord 后默认不启动。启用状态显示并跟随 GUI，关闭一个 GUI 连接后仍运行，最后一个断开后停止，CLI 仍可查询。重连 GUI 后自动启动。关闭显示后空闲释放。跟随 Core 且开启全局后台运行时，无客户端 32 秒仍运行。停用后停止，重新启用恢复条件。关闭全局后台运行并断开最后一个客户端后，Core 自动退出。
- CLI 返回扩展任务编号后断开。两秒后新连接查询同一任务为运行中，随后成功，断开后 Core 正常退出。Inspector 页面、CLI 和 MCP 共享实例测试通过。Windows 作业句柄释放后，无响应的受管子进程终止。
- 现有 GUI 的窗口、全屏和扩展审阅共 22 项浏览器用例通过。设置自动保存 43 个场景和扩展 SDK 协议 3 项通过。Discord 后端 5 项、打包 3 项通过。两份候选均通过离线附件、索引及恢复演练。未进行线上替换或历史资料迁移。

## 未提交候选

摘要用于核对本机审查内容。以各仓 HEAD 为基线，合并 `git diff --no-renames --name-only -z HEAD` 和 `git ls-files -z --others --exclude-standard` 的路径集合，排除本记录自身。按路径的 UTF-8 字节升序排列。逐行拼接路径、一个零字节、文件原始字节的 SHA-256 小写十六进制值和 LF，已删除文件以短横线代替文件摘要。最后计算整个序列的 SHA-256。绝对路径不进入摘要。切换行尾、创建提交或另行修改都会改变结果。

| 检出 | HEAD 前八位 | 变更路径数 | 工作树变化 SHA-256 |
| --- | --- | --- | --- |
| ALCOMD | fa7bfab3 | 444 | `8749f1ea6eeac68a996e183890ada974390d556b9408f440bfb30743d15cc7e4` |
| Template-Extension-Listing-Rebuild | 2d6cdb89 | 14 | `2631ba2be45c5759fbff8a74ff6b2c98fc39712df051d6e2c55d81d846a3a4d1` |
| ALCOMD-VRChat | 854c6591 | 22 | `4d714b6a7adcc886745a1e97ef8f12fce0bd645bf472f1cf1f0e8b24ec799264` |
| ALCOMD-Discord-Presence | f51f8d04 | 31 | `c51a719a5f25d09c64c4ea7621e70aa0465e127b3bf54c43b0f9137318e4940d` |

## 可直接复核的业务链

1. 按[检查器示例](../../extensions/examples/unitypackage-inspector/README.md)构建包，使用新资料预览。确认包来源和目标，安装并启用。此时查看 CLI 命令和 MCP 目录，进程仍处于停止状态。
2. 在同一 Core 下并发打开 Inspect、执行 CLI 命令与调用 MCP 工具。正常样本返回相同的目录、大小及 GUID，共 28 项，分别取 25 和 3 项。损坏包在三端均可复现输入错误。切换到 About 页后返回。原路径含非 ASCII 字符，显示格式不会写回输入。
3. [写入样板](../../apps/alcomd-mcp/tests/support/extension_tools_flow.rs)在临时项目内通过 Core 预演并提交包变更。调用期间切断回包、返回错误格式、取消等待或使进程退出。客户端重连后按原业务主体和键取回同一个执行编号及各子任务，已受理的 Core 任务继续。停用或隔离后原回执可取，新调用失败。
4. [存储层故障注入](../../crates/alcomd-store/src/operation_logs/tests/extension_tests.rs)分别在两步中的第一步受理后、两步全部受理后模拟未回包重启。核对原顺序、任务数和两次读取结果。普通业务步骤和独立扩展任务共用 256 个回执位置，重试不重复计数。核心观察、核心执行和扩展上报分别验证。
5. 在日志页以扩展或来源筛选，定位跨页关联记录。独立扩展任务上报 75% 并完成的实际调用可通过 operations.get 检查。收到取消请求后仍以实际报告为准。无终态报告就中断时，任务结束并标记外部结果未知，不自动重做。

本机检查器 ZIP 的 SHA-256 为 `9fae5fe116dd988d6aa62186e9df66ebb763d8aa6685562c9a33c1205311a08b`。正常和损坏输入的 SHA-256 依次为 `42622de9654f5a2ff294820599e778b0314954da7ad9461f57a2a1b6d02cddc4`、`7bdeb09db6f054b88a7e5a42276169e95fa36d065741bf86d5022e3aa746c539`。重新编译、重新生成样本可能改变字节摘要。实际桌面记录在 `target/extension-desktop-RKkzeG/result.json`，构建目录不作为版本库中的持久证据。

## T01 至 T18

“本地通过”仅指该行所列场景。“部分”表示仍有单独的环境或发行条件，未覆盖项不算通过。

| 项目 | 结果及证据 |
| --- | --- |
| T01 | 本地通过。真实 VRChat 纯资源包启停按预期增删两个仓库和六份模板，后端保持停止。未声明载荷和路径异常被拒。见[第一方证据](native-extension-reissue.md)。 |
| T02 | 本地通过。[归档检查](../../crates/alcomd-extensions/src/package.rs)、[真实 HTTPS](../../apps/alcomd-mcp/tests/support/extension_sources_flow.rs)和[生命周期](../../crates/alcomd-store/tests/m6_runtime.rs)覆盖默认停用、平台、摘要、重复声明、链接、来源和确认。 |
| T03 | 本地通过。引导、重看、跳过、继续、请求恢复及候选限制见 GUI 套件和 Store 的 onboarding 测试。正式索引未切换，不保证当前线上旧包能安装。 |
| T04 | 部分。实际 STDIO、HTTP、HTTPS 客户端覆盖两版协议、匿名、重复头、监听间凭据隔离、轮换及取消。[传输测试](../../apps/alcomd-mcp/tests/http_transport.rs)和[初始化测试](../../apps/alcomd-mcp/tests/support/initialize_lifecycle.rs)可复查。未切换到第二个真实系统账号，未使用外部 AI 客户端的真实资料。 |
| T05 | 本地通过。CLI 子命令、MCP 发起和恢复、本机决定、计划失效、拒绝、撤销、重复同意、到期及原键冲突。受理后可重取任务。 |
| T06 | 本地通过。下载暂停期间修改受管依赖会使计划失效，收藏和不相关素材的变化不会阻止原计划。见[临时项目实验](native-extension-reissue.md)。 |
| T07 | 本地通过。上述两阶段中断、双任务回执、相同步骤去重、异参冲突、失效实例和撤下入口后查询均通过。 |
| T08 | 本地通过。进程内回调并发、跨调用伪造、报告限流、重复启动、取消后完成、关闭与中断的实际结果见 [SDK 测试](../../packages/alcomd-extension-sdk/tests/protocol.test.mjs)、存储和写入样板。 |
| T09 | 本地通过。跨 500 条缓存边界，Core 在读取范围内检索并分页。GUI 以 620 行验证定位与返回。扩展快照和受限摘要分别验证。 |
| T10 | 本地通过。更新按资源身份比较，核对顺序、隐藏、来源、模板和保留资料。提交时拒绝过期修订及卸载重装同一份包前的计划。预览显示新旧作者、来源、版本、模式及变更名称。未对所有文件系统操作逐条执行系统断电实验。 |
| T11 | 本地通过。保留、同源复用、换源重新选择、保留副本和主动清除使用临时资料。链接和路径异常按包及文件系统测试拒绝，未删除真实资料。 |
| T12 | 本地通过。[并发冷启动](../../crates/alcomd-testing/tests/native_extension.rs)和[进程控制](../../apps/alcomd/src/m6_runtime.rs)覆盖确认前等待、中断清理、8 个在途加 64 个排队、超额拒绝、取消及空闲条件。 |
| T13 | 部分。Store 验证五分钟三次故障、延迟、跨重启隔离和人工重试，真实工具进程验证崩溃与隔离。本机独立包通过实际 Core 打开设置页。关闭页面、断开最后客户端 33 秒后，重新连接确认常驻实例仍在运行。通过 CLI 身份的本机客户端停用后实例停止。未连接真实 Discord 或实际编辑器。 |
| T14 | 部分。阻塞子进程验证排空、报告 PID、控制帧去重及取消维护后恢复。未对真实 Windows 安装进行卸载、替换或强制终止实验。 |
| T15 | 本地通过。仅用官方 GUI 和中立页面夹具。Chromium 及真实 Windows WebView2 分开记录，详见[桌面记录](native-extension-gui.md)。 |
| T16 | 本地通过。检查器三入口结果一致，帮助、工具变化通知、失效目录、停用后旧键和新键分别验证。 |
| T17 | 部分。产品清单、更新器、平台与分发脚本已删旧宿主。本机未验收 Windows 三种完整安装包、Linux AppImage 和 DEB、macOS DMG、托管 CI、CodeQL 和发行签名流程。 |
| T18 | 部分。两款 0.1.0 已完成[隔离重发](native-extension-reissue.md)，旧包只读核对，新包与索引失配则停止。真实旧资料处置、线上附件替换、固定独立仓库正式提交与全平台打包均未执行。 |

## 验证命令与结果

- 最后一轮 `cargo test --offline --workspace --no-fail-fast --message-format short -- --test-threads=2` 退出码为 0。101 个测试目标共 1,101 项通过、0 项失败、25 项按默认标记忽略。此统计没有把后续单跑的项目计入。
- 同轮测试二进制单独运行 `independent_vrchat_package_enables_in_isolated_core_without_client_transport` 和 `discord_stays_resident_after_last_client_closes_and_stops_on_disable`。先复核两款 0.1.0 候选摘要和空编辑器环境，再由环境变量 ALCOMD_VRCHAT_TEST_PACKAGE、ALCOMD_DISCORD_TEST_PACKAGE 指定本机归档，分别使用 --ignored 运行。两项均通过，输出在 `target/ext-first-party-final.log`。Discord 运行 33.67 秒，无活动编辑器，不向 Discord 发布状态。

- 主仓和三个独立检出的 `git diff --check` 均通过。修改范围内的 JSON 可解析，新增说明文档的相对路径可解析。
- `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo xtask check` 通过。首发合同检查覆盖 117 个 RPC 方法、42 项协商能力和 98 个内置 MCP 工具。原生 SDK 检查覆盖 111 个方法、100 个 GUI 方法和 26 组错误。产品元数据及派生 MCP 文件校验通过。
- `npm.cmd run check`、`npm.cmd run build` 通过。原生客户端 SDK 测试 8 项、后端 TypeScript SDK 测试 3 项通过。界面验收见单独记录。
- 临时输出位置包括 `target/ext-fmt-final.log`、`target/ext-clippy-final.log`、`target/ext-xtask-final.log` 和 `target/ext-workspace3.log`。首轮命令帮助目录只登记了父命令，现按叶命令列出四个动作。独立任务只有子记录时，关联查询原先无法从父编号定位。现从当前主体可以读取的记录中匹配父编号和根编号。保留了原来的完整断言。

## 验证边界

- 全仓命令见[实施计划](../exec-plans/native-extension-system.md)。Rust 使用现有依赖锁、离线模式、调试符号级别 0、关闭增量编译及工作树短临时目录。Windows 的同账号端点和硬链接测试在真实账号下执行，测试使用自己的资料目录。所有未执行的 ignored 场景保持原标注。
- Chromium 全量首轮 824/829。修正宽屏页眉样式和设置页遗漏的产品更新断言，首轮失败项复测 5/5，后续独立任务和更新审阅分别 5/5 与 10/10。没有将合并结果表述为同一轮全量通过。桌面进程退出时 WebView2 报告类注销警告，退出码为 0。Vite 对主脚本块大小有提示。
- 额外执行的默认忽略联网用例 [VRCFury 冷安装及重装](../../apps/alcomd/src/vrcfury_install_test.rs#L193)失败。冷安装成功后故意损坏缓存，重装被拒，原安装目录仍在。该断言期望目录不存在。没有修改这条独立断言，不将它计为通过。
- [尚未核定的发行条件](../decisions/open.md)单列。既有数据库不能由候选自动迁移或重建，测试通过不表示可在原资料目录试运行。
