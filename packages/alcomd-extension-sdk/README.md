# @alcomd/extension-sdk

这个工作区包是[原生后端协议](../../specs/extensions/native-protocol-v1.md)的 TypeScript 实现。TypeScript 是可选开发工具。其他语言也可以按协议直接实现。ALCOMD 不内置脚本运行环境，发布时须把入口构建为目标平台可执行文件并带齐依赖。

```ts
import { serve, BackendError } from "@alcomd/extension-sdk";

await serve({
    async invoke(input, context) {
        if (input.handler !== "count" || typeof input.arguments.text !== "string") {
            throw new BackendError("invalid_input");
        }
        const work = await context.activity.start("count");
        const count = Array.from(input.arguments.text).length;
        await work.complete("counted");
        return { count };
    },
}, process.stdin, bytes => new Promise<void>((resolve, reject) => {
    process.stdout.write(bytes, error => error ? reject(error) : resolve());
}));
```

在包内分别用 [CLI 声明](../../specs/extensions/cli-commands-v1.schema.json)和 [MCP 声明](../../specs/extensions/mcp-tools-provider-v1.schema.json)公开 count，并为 text、count 提供输入输出结构。控制台输出必须使用 stderr。主循环负责握手、拆帧、乱序应答和取消。长工作应检查 context.signal。退出时释放资源并结束程序，不再读写业务数据。

- `render` 处理打开和刷新，`dispatch` 处理动作。两者返回 PageNode 数组。按 sessionId 区分不同窗口和页面，close 释放临时状态。显示、文件选择和键盘交互由 GUI 自行完成。
- `context.request` 调用公开 NativeRpcMethods。在入口内执行幂等写操作时，以第三个参数提供稳定步骤标识，省略请求中的 idempotencyKey。分别记录多次调用返回的 operationId。独立后台工作无父调用标识，使用普通客户端执行自主写入。
- `context.hello.runMode` 表示启动条件。用 `await context.setRunMode("follow_gui")` 保存跟随 GUI 的选择。也可选 follow_core、follow_cli、follow_mcp 或 on_demand。持续服务不登记任务，也不阻止 Core 自动退出。
- `await context.task(id)` 注册可在入口返回后继续的工作。把 operationId 返回给用户。用 progress 报告 0 到 1 的进度，关注独立任务的 signal，最终调用 complete 并传入 succeeded、failed 或 cancelled。
- `context.activity.start` 返回 step、complete、fail、cancel。已有事件可用 activity.report 重发。事件编号只用于去重，不能代替任务或请求键。报告正文不放文件内容、凭据或完整参数。

在仓库根目录运行 `npm.cmd run check --workspace @alcomd/extension-sdk` 和 `npm.cmd test --workspace @alcomd/extension-sdk`。完整的无脚本示例见 [Unity Package Inspector](../../extensions/examples/unitypackage-inspector/README.md)。
