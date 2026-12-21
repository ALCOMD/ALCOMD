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

在包内分别用 [CLI 声明](../../specs/extensions/cli-commands-v1.schema.json)和 [MCP 声明](../../specs/extensions/mcp-tools-provider-v1.schema.json)公开 count，并为 text、count 提供输入输出结构。控制台输出必须使用 stderr。主循环负责握手、拆帧、乱序应答和取消。长工作应检查 context.signal。启动失败时 `serve` 会关闭输入并抛出错误。关闭时应停止工作，在 `shutdown` 中等待独立任务的 `complete` 回执后释放资源并退出。

- `render` 处理打开和刷新，`dispatch` 处理动作。两者返回 PageNode 数组。按 sessionId 区分不同窗口和页面，close 释放临时状态。显示、文件选择和键盘交互由 GUI 自行完成。
- `context.request` 调用公开 NativeRpcMethods。在入口内执行幂等写操作时，以第三个参数提供稳定步骤标识，省略请求中的 idempotencyKey。分别记录多次调用返回的 operationId。独立后台工作无父调用标识，使用普通客户端执行自主写入。
- `context.hello.runMode` 表示启动条件。用 `await context.setRunMode("follow_core")` 保存跟随 Core 的选择，用 `await context.setRunMode("on_demand")` 恢复按需运行。持续服务不登记任务，也不阻止 Core 自动退出。
- `await context.task(id)` 注册可在入口返回后继续的工作。把 operationId 返回给用户。用 `job.progress(0.5)` 报告比例，或用 `job.progress({completed: 3, total: 6, unit: "files"})` 报告计数。支持 bytes、files 和 steps。单位固定，总量可以稍后补上。关注任务的 signal，最终调用 complete 并传入 succeeded、failed 或 cancelled。
- `context.activity.start` 返回 step、complete、fail、cancel。已有事件可用 activity.report 重发。事件编号只用于去重，不能代替任务或请求键。报告正文不放文件内容、凭据或完整参数。

无法衡量进度时，登记后直接执行工作，结束时调用 `job.complete(...)`。不必声明忙碌状态，也不用定时发送零。只知道已完成的数量时可以这样报告。

```ts
await job.progress({ completed: 120, unit: "files" });
// 清点结束后得知共 300 项。同一任务从忙碌条切换为 40%。
await job.progress({ completed: 120, total: 300, unit: "files" });
```

每次上报的是累计值。总量确定后，后续每次都应带上同一个总量。子项的 `progress` 也支持省略未知总量。

有多项并行工作时，先用 `child` 登记所有子项，再分别上报。子项共用同一个 operationId 和取消信号。一个任务可以选择直接报告或子项报告，不能混用。下面假设扩展提供了处理单个文件的 `indexFile` 函数和两组非空的文件列表。第一组处理完 5 个文件中的 2 个时，如果第二组已经完成，整体为 55%。

```ts
import type { TaskReporter } from "@alcomd/extension-sdk";

const job = await context.task(crypto.randomUUID());
async function index(files: readonly string[], child: TaskReporter) {
    for (const [i, file] of files.entries()) {
        if (job.signal.aborted) return;
        await indexFile(file, job.signal);
        await child.progress({ completed: i + 1, total: files.length, unit: "files" });
    }
}

try {
    const images = await job.child({ title: "索引图片", weight: 3 });
    const texts = await job.child({ title: "索引文本", weight: 1 });
    const results = await Promise.allSettled([index(imageFiles, images), index(textFiles, texts)]);
    const failure = results.find(result => result.status === "rejected");
    if (failure) throw failure.reason;
} catch (error) {
    await job.complete(job.signal.aborted ? "cancelled" : "failed");
    throw error;
}
await job.complete(job.signal.aborted ? "cancelled" : "succeeded");
```

每次报告累计完成量。等待所有子项结束后只提交一次任务结果。标题只写简短的工作名称。每组最多 64 项，正整数权重最大为 1000000。详见[独立任务进度](../../specs/extensions/native-protocol-v1.md#独立任务进度)。

在仓库根目录运行 `npm.cmd run check --workspace @alcomd/extension-sdk` 和 `npm.cmd test --workspace @alcomd/extension-sdk`。
