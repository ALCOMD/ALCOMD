# 原生后端协议 v1

[消息结构](native-protocol-v1.schema.json) · [运行上限](runtime-limits-v1.json) · [公开业务方法](../rpc/native-sdk-v1.methods.json) · [SDK](../../packages/alcomd-extension-sdk/README.md)

## 启动和通信

Core 直接执行当前平台的包内入口，工作目录为扩展自己的资料目录。无需单独安装 ALCOMD 之外的运行服务。程序及依赖由扩展作者提供。所有消息通过 stdin 和 stdout 双向传输。帧前四字节为无符号小端长度，随后是指定字节数的 UTF-8 JSON。长度为 1 至 1,048,576 字节，禁止 BOM、行前缀和 stdout 调试文本。stderr 由 Core 单独排空，不写入操作日志。读到 EOF 后尽快退出。

每个方向各自生成非空请求 id，最长 128 字节。请求包含 id、method、params 对象。应答包含原 id 与 result 或 error 之一。错误含 code 和 message。并发应答可以乱序。读取线程持续分派回调，禁止等待业务结果时阻塞同一管道。过期、取消或已退役实例的响应不能完成新请求。

| 方向 | 方法 | 参数和结果 |
| --- | --- | --- |
| Core → 程序 | `hello` | 第一帧包含 protocol=1、extensionId、instanceId、packageDigest、dataDirectory、runMode。runMode 是本次启动时生效的条件。检查后在 5 秒内原样回送该对象作为 result。Core 完成实例登记后接收回调。 |
| Core → 程序 | `entry.invoke` | kind 为 cli 或 mcp。name 是局部名，handler 缺省等于局部名。arguments 已去掉传输字段。结果为声明的业务对象。 |
| Core → 程序 | `pages.open`、`pages.refresh` | extensionId、pageId、sessionId、locale。返回带 nodes 的对象，结构见[渲染合同](../gui/extension-page-renderer-v1.md)。 |
| Core → 程序 | `pages.dispatch` | 额外携带 expectedRevision、action、values。返回新 nodes，由 Core 校验并推进修订。 |
| Core → 程序 | `pages.close` | 与打开同一会话。释放会话状态并返回空对象。不能依赖关闭必达。 |
| Core → 程序 | `cancel`、`shutdown` | 取消帧携带 requestId 或 taskId，退出帧携带 reason。取消仅请求停止对应工作。退出时关闭活动并结束进程。 |
| 程序 → Core | `core.request` | method 和 params 指向公开业务方法。回调传回该方法的结果或错误。 |
| 程序 → Core | `activity.report` | eventId、action、step、outcome 和可选 details、executionId。返回 accepted 与 executionId。 |
| 程序 → Core | `lifecycle.setMode` | 传入 mode 和可选 callId。Core 核对当前实例后保存并返回 { "mode": "follow_gui" } 等实际值。支持的值见[生命周期](lifecycle-v1.md)。不创建任务。 |
| 程序 → Core | `task.start`、`task.progress`、`task.complete` | taskId 在实例内唯一，含 1 至 64 个 ASCII 字母、数字、横线或下划线。启动返回 operationId。进度 value 介于 0 与 1，响应含 cancelRequested。完成时 outcome 为 succeeded、failed 或 cancelled，释放保活。 |

普通调用限时 30 秒，包含等待队列的时间。每实例最多 8 个在途和 64 个排队请求，反向调用独立限流。读写分离，拒绝超限请求。控制请求无需业务并发槽。按需实例在会话、调用和独立活动均结束后空闲 30 秒退出。协作退出等待 5 秒。主动更新先排空在途调用。安装维护持续报告占用者。完整规则见[生命周期](lifecycle-v1.md)。

## 业务关联

Core 给入口和页面动作附加 callId 与 executionId。该动作内的回调带回对应 callId。不得跨请求复用。以当前业务主体调用幂等写方法时，传稳定 stepId 并从 params 省略 idempotencyKey。Core 将每个步骤与请求指纹绑定，派生独立幂等键，在业务受理时登记 operationId。每次入口合计最多登记 256 个不同业务步骤和独立任务，重取同一步骤不重复计数。超过限制返回 resource_limit。不要用事件编号代替步骤。自主调用以实际连接身份执行。

长时间的 Core 用例返回 operationId，沿用原任务的查询、取消和恢复接口。每实例同时最多 64 个独立任务。Core 以 extensions.invoke 登记，返回持久 operationId，关联入口与原主体。任务进度按整数百分比查询。请求取消后以实际报告为准。报告来源为 extension_report。通信中断未能核实外部结果时，Core 结束任务并写入 core_observation、unknown 和 write_outcome_unknown，不推断文件已回滚。重复入口调用以同一主体、完整入口、幂等键和相同业务参数取回原回执。换参数会冲突。撤下入口后，查回执不再次分派。结果未知的外部操作不可自动重试。

报告 outcome 取 started、waiting、succeeded、failed、cancelled 或 unknown。自主活动首次上报获取 executionId，后续引用此值。每个新事件使用不同 eventId，重发同一事件沿用原值。每扩展每秒最多 60 个新事件。只写简短说明，禁止写凭据、完整参数或文件正文。扩展报告只陈述扩展观察到的事实，不能改变 Core 业务结果。
