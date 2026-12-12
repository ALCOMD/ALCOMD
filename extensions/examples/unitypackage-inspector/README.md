# Unity Package Inspector

这个按需原生扩展示范同一个解析器供嵌入页面、CLI 和 MCP 调用。它直接读取本机 gzip/tar 文件，按 GUID 汇总资源路径和字节数。不会启动 Unity、导入资源、解包到工程或改写文件。只展示包目录，不解析 Unity 对象引用。

## 本地构建

从主仓根目录执行。需要工作区使用的 Rust 工具链和 Python 3。打包脚本按本机目标写入程序和四份声明。

```powershell
cargo build -p alcomd-testing --example unitypackage-inspector
python.exe -B extensions/examples/unitypackage-inspector/package.py --samples
```

仅在新建的隔离测试资料中使用当前开发版。打开 ALCOMD 的扩展页，选择本地安装 `target/unitypackage-inspector.alcomdextension`，查看计划后安装并启用。普通安装默认停用。打开 Inspect 选择 `target/assets.unitypackage`。首屏 25 项，下一屏 3 项。About 是同一扩展的另一个独立页面。选择 `target/broken.unitypackage` 应看到格式错误。

## 其他入口

```powershell
$id = 'dev.alcomd.unitypackage-inspector'
$inputJson = @{path=(Resolve-Path -LiteralPath 'target/assets.unitypackage').Path; offset=0} | ConvertTo-Json -Compress
alcomd-cli extension commands --extension-id $id
alcomd-cli extension run $id inspect --arguments $inputJson --idempotency-key inspect-page-1
```

在 ALCOMD MCP 的 `tools/list` 中找到该扩展的 inspect 工具，使用 `tools/call` 传入同一个绝对路径和 offset。下一页 offset 取 25，换一个请求键。参数是 Core 所在系统的路径。重交原键同参只取回执。同键换参会冲突。

[端到端回归](../../../crates/alcomd-testing/tests/native_extension.rs)会从临时目录启动真实 Core 和后端，覆盖并发、页面修订、输入错误、回执与停用。桌面测试见[GUI 验证](../../../docs/testing/native-extension-gui.md)。
