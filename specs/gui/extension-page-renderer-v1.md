# 扩展页面渲染合同 v1

每个 GUI 在主窗口内使用自己的组件渲染扩展页面。第三方 GUI 可以完全不使用浏览器引擎。官方 GUI 使用 React 和 Material 组件。应用标识、页面导航、主题、交互反馈和安装确认由 GUI 负责。程序包不注入脚本、样式、网页、私有控件或独立窗口。

[页面声明](../extensions/pages-v1.schema.json) · [会话与动作](../rpc/extension-pages.schema.json) · [信任边界](../security/extension-threat-model.md)

## 发现与会话

1. 从 `extensions.get` 读取当前安装的包摘要、运行信息和页面列表。一个扩展可以有多个页面，每个页面拥有独立 ID。入口使用 `/extensions/:extensionId/ui/:pageId`。单页缺失组件或拒绝呈现时，提供返回详情的路径，其他页面和业务入口保持可用。
2. 通过 `extensions.pages.open` 传入 `extensionId`、`pageId` 和 `locale`。检查回复中的扩展、页面和会话身份。打开期间若版本或生命周期代次变化，废弃旧状态。关闭路由时使用 `extensions.pages.close` 释放当前会话。
3. `extensions.pages.refresh` 按会话读取快照。业务动作使用 `extensions.pages.dispatch`，携带 `action`、`expectedRevision`、`values` 和一次生成的 `idempotencyKey`。输入值按节点 ID 对应字符串或布尔值。遇到冲突、失效或断线时不自动重放写入。仅同一次请求可以使用原键恢复回执。Core 先按调用主体、扩展、页面、幂等键和请求指纹查找回执。连接断开或页面关闭后可取回原快照和任务编号，不恢复旧会话，也不重新执行动作。
4. 草稿保存在 GUI 内存中，限定于当前页面、会话和修订。刷新、切换和重连时防止静默丢弃或把草稿合并进另一份快照。关闭页面不代表取消 Core 已受理的任务。

## 组件与交互

- 按声明顺序呈现分区、文本、表单、输入框、复选框、文件选择、按钮、分页表格、详情、进度和错误。遵守[结构限制](../extensions/runtime-limits-v1.json)，拒绝未知类型、超限和不符合定义的内容。扩展文本只按纯文本展示。
- 文件控件调用本地选择器。保留选定的原始路径，包括大小写、空格和非 ASCII 字符。取消选择不提交动作。路径只作为业务输入，选择文件不创建授权记录。
- 表格分页使用页面声明的前后页动作。禁用动作不得触发。请求处理中防止重复提交，明确区分正在处理、操作失败、结果未知和可重试的状态。
- GUI 负责关联可访问名称、字段错误、状态提示和进度。按控件顺序支持键盘操作，遵循系统主题、缩放和减少动态效果的偏好。扩展文字不接管系统提示或安装审阅。
- 不将草稿、完整动作参数、文件内容或凭据写入日志和诊断。错误按稳定代码呈现，业务执行以 Core 回执为准。

## 验收

[中立夹具](../../crates/alcomd-testing/fixtures/m7/extension-page.json)和[合同测试](../../crates/alcomd-testing/tests/m7_contract.rs)校验节点类型、必填字段、封闭结构和会话动作。现有官方 GUI 负责 [T15](../../docs/exec-plans/native-extension-system.md) 的浏览器与桌面交互验收。中立夹具不计作另一套 GUI 实测。
