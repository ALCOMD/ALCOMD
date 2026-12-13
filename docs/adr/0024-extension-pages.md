# ADR 0024　各 GUI 自行渲染扩展页面

2026-12-12 按 [A-044](../decisions/accepted.md) 原位修订。

## 决策

扩展用 [页面声明](../../specs/extensions/pages-v1.schema.json)和结构化状态提供一个或多个页面。每个 GUI 在自己的主窗口使用本地组件呈现。官方 GUI 使用 React 和 Material 组件。其他 GUI 无须浏览器引擎。扩展不能向 GUI 注入脚本、样式或页面代码，也不能要求另开窗口。

- 路由 `/extensions/:extensionId/ui/:pageId` 唯一标识扩展页面。分区、表单、按钮、文件选择、分页表格、详情、进度和错误遵循 GUI 的主题、键盘交互和本地化。
- 通过 `extensions.pages.open`、`refresh`、`dispatch` 和 `close` 访问 Core。会话绑定扩展、页面及当前修订，提交业务动作带幂等键。过期会话或修订冲突要求刷新，不盲目重放。
- 单页缺失组件仅影响该页面。其他页面、资源、命令、MCP 工具、数据和进程生命周期各自独立。GUI 与扩展进程之间不建立私有通道。

## 验收

采用现有官方 GUI 验证主窗口呈现、多页导航、刷新重连、草稿、状态冲突、键盘、主题、缩放和三语。中立夹具覆盖页面解码和无需浏览器的组件语义。详见 [T15](../exec-plans/native-extension-system.md)。
