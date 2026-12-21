# ALCOMD RPC v1

状态：M1-M7 已完成人工验收。M8 实施状态见 `docs/status.md` 与 [直连合同](../../docs/exec-plans/direct-connections.md)。

[首发合同清单](../first-release-contracts.json)登记全部原生、服务专用方法和协商能力。

## 首发合同修正

ALCOMD 自有合同首次发布前只有一份有效定义，版本号始终为 1，破坏性变更也原位修订。输入只按现行结构校验；相同结构具有相同语义。禁止旧合同专属识别、别名、迁移、回退或拒绝分支。GUI、CLI、MCP 具备相同业务权限，Core 检查业务调用身份和资源归属。原生扩展按当前系统账号运行。Core 绑定受管调用的原主体、实例和任务。验收以现行定义为准，覆盖合规输入成功、违反定义的输入正常报错，并检查实现中没有旧合同专属路径。

## 1. M1 合同范围

M1 只冻结并实现：

- 每用户本地 IPC 与单实例所有权。
- 长度前缀帧。
- JSON-RPC-inspired request/response/error envelope。
- 每连接 `system.hello` 握手。
- 只读 `system.status`。

本协议受 JSON-RPC 2.0 的 request ID、method、params、result/error 分离启发，但没有
`jsonrpc: "2.0"` 字段，也不采用 JSON-RPC 2.0 的全部错误码、通知、批处理或传输规则。因此
ALCOMD RPC v1 **不是 JSON-RPC 2.0 兼容实现**。

M2 以兼容增加方式冻结最小 Operation/Event/Revision/幂等/Principal 合同；不改变 M1 framing、
envelope、握手、status 或错误行为。

## 2. 传输与端点

官方客户端使用当前用户范围的本地 IPC，不通过 TCP：

```text
Windows: \\.\pipe\vrclearn.ALCOMD.<current-user-SID>.rpc-v1
Linux:  $XDG_RUNTIME_DIR/alcomd/rpc-v1.sock
macOS:  经过所有权检查的短 per-user runtime/temp 目录中的 rpc-v1.sock
```

Windows Named Pipe 的 DACL 必须明确限制为当前用户，不授予 Everyone 或 Anonymous。SID 只用
于端点隔离，不是应用层 Principal。

Linux 的 `alcomd` runtime 目录为 `0700`，socket 为 `0600`。实现必须使用 `lstat`/等价的
不跟随 symlink 检查验证 runtime directory 与既有 socket 的类型和所有权。若
`XDG_RUNTIME_DIR` 缺失或不安全，只能使用经过相同检查的短 per-user fallback，不能把 socket
直接置于共享可写目录。

macOS 使用满足 `sockaddr_un` 长度限制的短 per-user 路径，父目录为 `0700`、socket 为 `0600`，
并执行所有权和 symlink 检查；不得使用可能过长的 Application Support 路径。

## 3. 帧

每条消息是：

```text
u32 little-endian payload_length
payload_length bytes UTF-8 JSON payload
```

- payload 最大为 `4 MiB`（`4 * 1024 * 1024 = 4_194_304` bytes）。
- 长度是 UTF-8 JSON payload 的字节数，不包含 4-byte 前缀。
- 零长度、超过上限、EOF 导致的前缀/正文截断，或无法取得完整 payload，均为 framing error。
- framing error 立即关闭当前连接；服务器不得猜测 request ID 或伪造 RPC error response。
- 完整 payload 的非 UTF-8、JSON 语法、envelope 或 params 错误是 RPC-level
  `invalid_request`，服务器返回结构化 error 后可继续处理该连接。
- 服务器必须在按声明长度分配 payload 前检查上限。
- 公共 RPC 与 MCP 的 JSON 整数范围为 `-9007199254740991` 至 `9007199254740991`。各字段继续遵守其 Schema 的具体范围。Core、GUI、CLI 和 SDK 不截断或舍入超出公共范围的整数。
- M1 不支持 batch、compression、notification 或 server-initiated request。

## 4. Envelope

请求：

```json
{
    "id": "request-1",
    "method": "system.status",
    "params": {}
}
```

成功响应：

```json
{
    "id": "request-1",
    "result": {}
}
```

错误响应：

```json
{
    "id": "request-1",
    "error": {
        "code": "method_not_found",
        "message": "The requested method is not available."
    }
}
```

完整 payload 尚不能取得合法 request ID 时，错误响应的 `id` 为 `null`。成功响应的 `id` 必须
是对应请求的原值。响应必须且只能包含 `result` 或 `error` 之一。

请求限制：

| 字段 | 合同 |
|---|---|
| `id` | 非空 UTF-8 字符串，最多 64 bytes |
| `method` | ASCII 方法名，最多 128 bytes，格式为 `segment.segment` |
| `params` | JSON object；具体方法 Schema 决定字段 |

所有公开错误使用稳定字符串 `error.code` 作为机器可读事实来源。`message` 是稳定、安全的简短
说明，客户端不得解析它判断错误类型。`internal_error` 必须携带非敏感 `diagnosticId`；普通响应
不得包含堆栈、完整路径、环境变量、凭据或原始内部错误。

客户端必须忽略响应中的未知可选字段和未知 capability。兼容增加新 method、capability 或可选
响应字段不提升 RPC major；删除字段、改变既有字段类型/语义或改变既有方法语义属于破坏性
变化。已发布合同必须提升 major 或经过批准提供明确兼容路径；未发布合同的直接修订同样
必须经过项目所有者明确批准，并同步 Schema、调用方和测试，不自动增加别名或回退。
A-034 的数据库开发兼容策略本身不授权 RPC、Extension API 或权限变更。

权威 Schema：

- `request-envelope.schema.json`
- `response-envelope.schema.json`
- `rpc-error.schema.json`
- `system-hello.request.schema.json`
- `system-hello.response.schema.json`
- `system-status.request.schema.json`
- `system-status.response.schema.json`

## 5. 握手状态机

每条连接的第一条有效请求必须为 `system.hello`：

- M1 只支持 `rpcVersion = 1`。
- 不支持的 major 返回 `rpc_version_unsupported`，随后关闭连接。
- hello 前调用其他方法返回 `handshake_required`；连接保持可用，客户端仍可发送 hello。
- 握手完成后再次 hello 返回 `handshake_already_completed`；连接保持可用。
- capability 是稳定、唯一的 ASCII 字符串集合。客户端最多声明 64 项，每项最多 128 bytes。
- 服务器只返回双方实际接受且由服务端支持的 capability；未知 capability 安全忽略。
- `client.name` 用于客户端目录、活动连接展示和操作日志分类，`client.version` 和 `client.instanceId` 用于诊断和能力协商。三者均不参与授权。

握手请求示例：

```json
{
    "id": "hello-1",
    "method": "system.hello",
    "params": {
        "rpcVersion": 1,
        "client": {
            "name": "alcomd",
            "version": "4.0.0-alpha.0",
            "instanceId": "e0d74a54-0fd9-4b7d-91eb-a408658f0253"
        },
        "capabilities": []
    }
}
```

握手返回协商结果、已就绪的数据库与配置合同编号，以及Core 提供的扩展 API 与原生进程协议版本。

```json
{
    "id": "hello-1",
    "result": {
        "rpcVersion": 1,
        "daemonVersion": "4.0.0-alpha.0",
        "capabilities": [],
        "dataSchema": 1,
        "configSchema": 1,
        "extensionApi": {"major": 1, "protocol": 1}
    }
}
```

客户端 metadata 限制：

| 字段 | 最小 | 最大 UTF-8 bytes |
|---|---:|---:|
| `client.version` | 1 | 64 |
| `client.instanceId` | 1 | 128 |

`client.name` 可省略。活动连接展示接受去掉首尾空白后最多 128 字节且不含控制字符的名称。操作日志使用下文的来源长度与字符约束。

## 6. system.status

`system.status` 是握手后的无参数只读方法：

```json
{
    "id": "status-1",
    "method": "system.status",
    "params": {}
}
```

M1 结果：

```json
{
    "id": "status-1",
    "result": {
        "product": "ALCOMD",
        "daemonVersion": "4.0.0-alpha.0",
        "rpcVersion": 1,
        "state": "ready",
        "capabilities": []
    }
}
```

不得返回 PID、完整本地路径、环境变量、凭据、虚构的子系统版本或尚未存在的 Operation/Store
状态。

## 7. M1 错误合同

| `error.code` | 语义 | 连接行为 |
|---|---|---|
| `invalid_request` | 完整 payload 的 UTF-8、JSON、envelope 或 params 无效 | 保持连接 |
| `method_not_found` | 握手后请求未知 method | 保持连接 |
| `handshake_required` | hello 前调用其他 method | 保持连接 |
| `handshake_already_completed` | 同一连接重复 hello | 保持连接 |
| `rpc_version_unsupported` | hello 请求不支持的 major | 响应后关闭 |
| `component_upgrade_required` | 对端组件版本不能满足已冻结的调用要求 | 保持连接，除非方法另有合同 |
| `internal_error` | 未知内部错误；必须包含 `diagnosticId` | 默认保持连接 |

`rpc_version_unsupported` 的非敏感 `data` 固定包含 `requestedVersion` 与
`supportedVersions`。其他 error data 必须由对应方法 Schema 明确允许。

## 8. 单实例与 CLI 按需启动

- 单实例使用与进程生命周期绑定的 OS advisory lock/所有权机制；lock 文件存在本身不是存活
  证据。本锁只拥有 daemon 生命周期，不是 M2 业务 Resource Lock。
- Unix stale socket 只有在已取得唯一实例锁、`lstat` 确认为 Unix socket、所有者为当前用户且
  位于已验证 runtime directory 后才能删除。
- GUI、CLI、MCP 和原生客户端在端点不存在或拒绝连接时，默认按原安装定位与数据目录启动 Core，启动等待和重试上限为 5 秒。
- GUI 的事件订阅按退避策略重连，重新同步视图。CLI 在调用时连接，MCP 的 STDIO 会话可以在下一次业务请求时恢复，回环入口按请求连接。重连重新握手，保留客户端名称和角色，不复用旧 Core 的连接 ID。
- 存量连接出现断管、连接重置或意外 EOF 时，已知读请求在原截止时间内至多重试一次。写请求只允许在未发完请求帧时重试一次。已发完写帧但未获得可靠响应时返回 `write_outcome_unknown`，不得自动重发。
- permission denied、协议版本或其他错误不得触发自动启动来掩盖问题。
- 并发 CLI 可以竞争启动，但最终只有一个 daemon 获得权威实例；daemon 与某个 CLI 进程独立，关闭单个客户端不直接停止 daemon。
- 所有 IPC 连接（包括事件订阅）关闭后，经1秒交接缓冲并确认未开启全局后台运行、没有非终态 Operation（含扩展任务）或 Core 内部在途工作时，daemon 正常退出；新连接取消旧空闲判断。启动后尚无连接时留5秒首次连接窗口。状态读取失败不视为空闲，等待输入、interrupted 和 recovering 均为未完成；只有 succeeded、failed、cancelled 为完成。不新增退出 RPC，也不自动取消任务。
- MCP 适配器服务客户端期间保持实际 IPC 连接，上游客户端关闭后释放相应连接。扩展进程及其运行条件不阻止空闲退出。用户可通过 settings.update 设置 window.runInBackground，默认为 false。Core 等待启动同步、发现和仓库刷新完成。维护时协调扩展进程退出。
- `--no-start-daemon` 禁止自动启动，供脚本、诊断和测试使用。
- M1 不建立 daemon supervisor、system service、插件式 launcher 或正式安装布局；M12 再验证
  完整产品中的启动与生命周期。

## 9. M2 capability 与 hello 兼容增加

M2 capability 固定为：

| capability | 允许的方法 |
|---|---|
| `state.check.v1` | `state.check` |
| `operations.v1` | `operations.get`、`operations.list`、`operations.cancel` |
| `events.replay.v1` | `events.list` |

客户端必须在本连接的 `system.hello.params.capabilities` 中请求，server 也实际支持并返回对应值后
才能调用。缺少协商结果返回 `capability_required`。capability 只对当前连接有效，不是 Principal
或 permission。

Core 完成持久化初始化后接受握手。`dataSchema` 和 `configSchema` 均为必填整数，首发值为 1。产品版本由 `daemonVersion` 单独报告。每个连接独立协商 `capabilities`。

## 10. M2 Principal 与 permission

GUI 和 CLI 使用受平台保护的同账号端点，对应 `builtin:local-owner`。MCP 公开工具共用 `mcp:local`。三端使用同一组业务权限，每个用例检查资源归属、可见性与权限。扩展以当前系统账号运行，普通原生连接使用该连接的身份。客户端元数据和操作 ID 不能指定调用者身份。

## 11. M2 method

### state.check

需要 capability `state.check.v1` 与 permission `state.check`。

```json
{
    "id": "check-1",
    "method": "state.check",
    "params": {
        "idempotencyKey": "check-2026-08-18"
    }
}
```

成功接受结果：

```json
{
    "id": "check-1",
    "result": {
        "operationId": "00000000-0000-4000-8000-000000000001",
        "replayed": false
    }
}
```

它只读执行有严格数量/大小上限的 `PRAGMA integrity_check` 与
`PRAGMA foreign_key_check`，不 repair/VACUUM/REINDEX。公开 Operation 结果只包含安全分类。

### operations.get

任务接口只暴露 Core 受理的任务。同步命令 `desktop.focusProjectUnity`、`desktop.openProjectDirectory`、
`desktop.openUnityHubDownload`、`settings.update`、`unity.hub.open` 和 `repositories.exportListFile`
只写操作日志和内部执行回执，不产生任务事件。其内部标识对 get 和 cancel 返回 `operation_not_found`。
list 在排序分页和计算 activeCount 之前排除普通操作。普通查询不会创建任务。

需要 capability `operations.v1` 与 permission `operations.read`。必填 `operationId`。只返回当前 Principal
可见的 Operation。可选布尔值 `includeProgressItems` 默认关闭，开启后返回该任务的逐包或扩展子任务明细。
结果字段由 [Operation Schema](operation.schema.json) 冻结。

#### 任务整体进度

Core 以同一个 operationId 管理全过程。默认 `operations.get`、`operations.list` 和取消回执只给摘要。
`progress.overallPercent` 是按已完成工作量和业务检查点聚合的整数百分比，缺省表示无法计量。
只有 succeeded 可以达到 100。没有快照时不得推算进度。失败、取消和恢复不代表工作完成。
`phase` 是当前工作或事务检查点，不能用来推算子任务的执行顺序。
`completed` 和可选 `total` 表示当前计量阶段的实际读数，单位 `unit` 可以是 bytes、files、packages、steps、tasks 或 percent。
切换阶段可改变单位和总数。总数未知时仍可显示计数。只有阶段检查点时可以有整体百分比而没有局部计数，例如不使用模板创建项目时的暂存完成。任务成功时整体为 100，计数保留最后的实际值。用户界面默认展示一条整体进度。
没有 overallPercent 时允许显示线性忙碌条，同时展示已知的 completed 和 unit。不可据此推断百分比。没有上报计量的扩展任务也可正常完成。
`waitingFor` 可为 `file_inventory`（清点文件，显示本阶段已清点条目数）、`resource_lock`（等待资源锁）、`unity`（等待 Unity 进程）或 `extension_backend`（等待扩展工作结束）。后三种等待保留整体进度，隐藏之前的局部计数。等待时不按时间填充进度。

扩展可以通过[原生后端协议](../extensions/native-protocol-v1.md#独立任务进度)报告比例或工作量，也可以先登记一组有权重的子任务。
分组时单位为 tasks，计数表示已完成的子任务数和总数。`children` 仅在请求明细时返回，最多 64 项。每项含 id、title、weight。
尚未报告的子项没有计数。已报告的子项至少有 completed 和 unit，总量确定后才有 total 和 percent。权重只用于整体进度。

多包操作使用 `packageActivity` 给出 downloading、verifying、extracting 的并发数量，
`activeItems` 表示当前活跃项总数，`completed` 表示已经验证并暂存就绪的包数。
明细 `items` 最多 1024 项，每项给出 packageId、stage、包内 percent 及当前阶段已处理字节 completed，
已知总字节数时给出 total。pending 和 ready 阶段没有正在处理的字节。包内 100 表示准备就绪，
项目写入和登记仍由父任务统一提交。终态的明细是最后一次观察，活跃数量为零。
Core 按各阶段工作量汇总整体百分比。缓存命中不计入下载总量，校验按压缩字节、解压按未压缩字节加权。
未知总量可随传输和归档检查更新估算。客户端直接呈现整体百分比，不能从就绪包数或包内百分比的平均值推算。
进度中不传文件路径、凭据、地址或归档内容。

按 `(operation.revision, operation.progress.revision)` 依次比较快照。生命周期和持久业务检查点
沿用 Operation 修订。高频计量按任务约 150 ms 合并，工作结束时刷新，独立更新 progress.revision，
不改变取消命令使用的 expectedRevision。事件和进度同事务提交。按事件 sequence 去重，收到
`operation.progress` 后按 ID 重读，即便 aggregateRevision 未改变。断线重连重新取得活跃快照，
不能将通知数量或到达时间当作完成量。重启后恢复依据仍为各业务事务日志。

CLI 的 `operation follow` 和发起批次的命令在交互终端的 stderr 刷新整体进度，`--quiet` 关闭该显示。
NDJSON 依次输出结构化快照与进度。使用 `operation get <id> --include-progress-items` 读取明细。
MCP 的 `alcomd_get_operation` 接受 `include_progress_items`，字段使用 snake_case，
`alcomd_list_operations` 只返回摘要。扩展任务运行时，可折算为百分比的报告在 `result.progress` 中提供整数百分比，
可以先于任务完成达到 100。各客户端用 `progress.overallPercent` 显示整体进度，未成功时至多 99。
外部结果未知时不再把此前报告当作已确认的进度。

#### 批量任务

以下批量工作在处理期间登记可查询的任务。调用者仍从对应 RPC 取得业务结果。项目刷新和清单导入可直接重放完整回执，重放时不再登记任务。仓库刷新依次核对各仓库的回执，Unity 安装发现需重新核对候选身份集合，这两种批次重新执行检查时会登记任务。失败行、跳过项和部分成功以各业务结果为准，批次成功表示处理结束。

| kind | Core 计量 |
| --- | --- |
| `repositories.refreshAll` | 按本批仓库刷新结束数计量，单仓失败也计入已处理。独立的定期刷新只在有到期仓库时受理。 |
| `repositories.listImport.preview` | 按读取、复用或筛除的清单项计量。 |
| `repositories.listImport.apply` | 按确认后需处理的条目计量，未处理项不计入已处理。 |
| `projects.refreshAll` | 从已登记项目的刷新数量推进到目录发现与登记数量，扫描复用同一任务。 |
| `projects.discover` | 自动扫描产生候选目录时登记，按已检查的候选数计量。该标识只用于任务类型，没有同名 RPC。 |
| `unity.installations.refresh` | 按已核验的安装候选项计量。 |

调用前订阅事件。显式请求的 `operation.created` 以 aggregateId 标识任务，payload 包含 state、kind 和 batchTag。
batchTag 是方法名、一个 LF 和原幂等键拼接后的 UTF-8 字节的 SHA-256 小写十六进制摘要。
调用者核对 kind 和 batchTag 后按 ID 读进度，不依据时间、列表首项或同名方法猜测。
自动扫描与维护没有 batchTag。任务事件和查询均遵循 Principal 可见性。业务结果和敏感输入不进入关联标签。
停止操作只阻止后续工作，已发出的写入以实际结果为准。清单导入的专用停止命令与 `operations.cancel` 使用同一停止信号。
批次执行失败用 `batch_failed`，丢失执行上下文用 `batch_interrupted`。原请求返回对应业务错误或逐项结果。

### operations.list

需要 capability `operations.v1` 与 permission `operations.read`。默认 limit 100、最大 1000，
按 `(createdAtMs DESC, operationId DESC)` 排序。可选 cursor 是 opaque DTO，包含上一页最后一项
的 createdAtMs/operationId；下一页使用严格 tuple comparison。客户端不得构造或解释 cursor，
只应原样回传。有后续记录时返回 `nextCursor`，末页和空页均省略。首次请求省略 `cursor`。
新 Operation 插入不改变已继续向后的分页边界。

M7 已批准的 `activeOnly` 默认为 false；true 只返回非终态任务，仍使用同一排序与独立分页。
`activeCount` 是当前 Principal 可见的全部非终态任务数量，不受分页或 activeOnly 过滤影响，
与本次列表来自一致读取依据。首次/重新同步分别读取近期历史和全部活跃任务，不能用 count
代替活跃任务内容，也不能把活跃分页游标作为历史继续位置。

### operations.cancel

需要 capability `operations.v1` 与 permission `operations.cancel`。params 固定包含 operationId、
expectedRevision 与 idempotencyKey。接受取消意图不承诺最终 cancelled；合作式取消与完成竞态可
得到 succeeded/failed/cancelled。返回最新 Operation 与 replayed。

### events.list

需要 capability `events.replay.v1` 与 permission `events.read`。`afterSequence` 是 exclusive
cursor，limit 默认 100、最大 1000，结果严格 sequence ASC。非空页 nextSequence 是本页最后
Event sequence；空页等于输入。下一页直接把 nextSequence 作为 afterSequence，不做 `+1`。
可选的 `limit` 省略时使用默认值。
事件读取同时受4MiB字节预算限制，可在数量上限之前返回有界前缀；nextSequence仍只推进到
已返回事件。单条事件无法容纳时明确失败，不静默跳过。订阅发送另检查完整编码帧大小。

M2 不删除 Event，因此不会产生 `event_cursor_expired`；该错误名只为未来 retention 保留。

### events.subscribe（M7 已批准增量）

完整合同见 [m7-events-live.schema.json](m7-events-live.schema.json) 与独立的
[notification-envelope.schema.json](notification-envelope.schema.json)。需要 `events.live.v1` 和
`events.read`，适用于已认证的 GUI、CLI 和 MCP；事件不授予任何后续资源查询权限。

订阅独占一条已认证/协商的连接：普通带 id 的 events.subscribe 请求、带相同 id 的就绪响应，
随后是无 id 的 events.batch/events.closed Notification Envelope。普通请求/响应 id 合同不变，
不以 id:null 代替通知。订阅期间不接受其他请求，关闭连接取消订阅，不影响命令连接。

就绪结果含 subscriptionId、instanceId、baselineCursor 与 resyncRequired。首次订阅取得基线 B，
接收 B 之后的事件，再读取所需快照。有效同实例游标从已接纳位置补发；实例变化或合法游标
不可恢复时明确 resyncRequired=true 并给新基线，同时继续传递其后的事件。

events.batch 包含订阅/实例关联、递增 batchId、sequence 升序事件和 nextCursor。owner 过滤
导致的 sequence 间隔合法。默认每批100、最多1000条，完整编码帧不得超过现有4MiB；达到
字节界限时分为较小批次，游标只推进到已包含记录，不丢弃剩余事件。单条超限明确失败。

游标另含必填 `resourcesRevision`，批次必含 `invalidatedScopes`。本轮唯一失效类别为
`extensions`：扩展安装、更新、启停和隔离的修订变化没有对应持久 Event，故由实际写入边界
推进此独立内存水位，不伪造 Event、不改变数据库聚合约束、不新增活动记录。无变化、回滚
和幂等重放不推进。资源水位非递减，推进时必须带相应失效类别；类别数组最多一项。

仅资源失效时 events 可以为空，但 invalidatedScopes 必须非空、resourcesRevision 必须
严格前进，而持久 sequence 保持上次位置。有真实事件时 sequence 仍严格上升且 nextCursor
指向最后返回事件。没有事件也没有新失效的普通空批次仍禁止。未知失效类别为协议错误。
同实例旧资源水位不保留内存历史；不能连续恢复时返回 resyncRequired=true 与新基线，
由当前权威查询恢复状态，不能假装仅补发持久事件便已同步。

服务端最多持有一份待发送批次，完整内容来自持久 Events；Store 在实际提交边界更新保存
最新水位的信号。先登记监听再检查/等待，避免提交恰好落在检查与等待之间。写线程不等待
传输、前端 ACK 或页面查询；回滚/无变化/重放不产生新事件。

订阅就绪等待上限5秒，发送和前端 ACK 等待各10秒；健康空闲没有周期性读超时、空批次或
业务心跳。服务端发送位置、原生接收位置和前端接纳位置分别维护。断线可重复补发，依据
已安全接纳游标恢复，不承诺传输恰好一次。前端状态丢失必须重新取得快照基线。

events.closed 携带明确错误和 retryable。非法帧、未知通知、协议/权限错误永久停止自动重连；
暂时传输错误使用250ms起、最高30秒的故障退避。原生最多一个待确认批次，ACK绑定订阅、
连接代际及批次；仅表示共享入口已登记失效信息，不等待页面读取/渲染。旧 ACK/取消不影响
新订阅，消费者停滞或窗口重载可取消并重新同步。客户端不得静默退回业务轮询。

项目最近活动时间推进使用 `project.activity-recorded`，仓库内容未变而公开检查时间推进使用
`repository.observed`；沿用当前资源 revision，不改变项目内容或 Plan 的 revision 语义。
`project.activity-recorded` 同时投影为“请求在Unity中打开”的活动，不代表编辑器已成功打开。
`repository.observed` 与 `operation.progress` 不投影为独立活动条目；时间未变、
回滚和幂等重放不产生新事件。公开任务恢复状态的变化仍须递增 revision，并同事务发布
对应状态事件；已经处于相同恢复状态的重复恢复不产生变化。

## 12. Operation、revision 与 recovery

Operation 状态为：queued、planning、waiting_for_input、running、cancelling、succeeded、failed、
cancelled、interrupted、recovering。M2 `state.check` 不进入 planning/waiting_for_input。终态不可变。

- revision 从 1 开始，生命周期与事务检查点变化递增。progress.revision 从 0 开始，独立计量变化递增。no-op 与幂等重放不递增。
- 既有 Operation 写命令必须携带 expectedRevision；stale 返回 `revision_conflict`。
- Event aggregateRevision 等于提交后的 revision。
- 公开 u64 在 store 限制为 SQLite signed i64 正整数范围。
- queued 重启保持 queued 并重新调度。
- running/cancelling/recovering 重启后依次进入 interrupted、recovering，每步增加 revision/Event。
- interrupted/recovering 再次崩溃遵守同一规则。
- state.check 在检查前、两个 pragma 之间与检查后观察 cancellation；不承诺中断单条 pragma。

## 13. Event sequence

Event sequence 是数据库全局 AUTOINCREMENT 正整数，允许空洞。Event 与聚合状态在同一 transaction
提交。客户端按 sequence 去重并在断线后从最后成功处理的 sequence 继续。M2 不提供 notification、
server-initiated request、无限流或 retention。

## 14. 幂等

scope 固定为 `(PrincipalId, method, idempotencyKey)`。key 是非空 ASCII，最多 128 bytes。
同 key + 同 method-specific、版本化、类型化、非敏感 canonical fingerprint 返回原 Operation/响应；
不同 fingerprint 返回 `idempotency_conflict`。M2 不删除记录、不按时间过期，也不允许 key 因时间
经过重新使用。fingerprint 不使用 Rust DefaultHasher 或随机 hash。

当写入请求可能已经到达 Core，而客户端没有收到可验证的回包时，客户端报告 `write_outcome_unknown`。
支持幂等恢复的方法可用原方法、原参数和原幂等键显式恢复。连接适配器不自动重发写入。
Core 返回的业务结果继续使用业务错误码，包括 `external_write_outcome_unknown`。

## 15. M2 稳定错误

除 M1 错误外，M2 冻结：

| `error.code` | 语义 |
|---|---|
| `capability_required` | 当前连接未协商 method 所需 capability |
| `permission_denied` | Principal 缺少 permission 或 owner visibility |
| `revision_conflict` | expectedRevision 与当前值不一致 |
| `idempotency_conflict` | 同 scope key 对应不同 fingerprint |
| `operation_not_found` | 当前 Principal 可见范围中不存在该 Operation |
| `operation_not_cancellable` | Operation 已终态或当前转换不能取消 |
| `operation_cancelled` | 批量刷新或发现已按取消请求停止 |
| `event_cursor_expired` | 未来 retention 后 cursor 过旧；M2 当前不产生 |
| `data_schema_unsupported` | 本地状态库版本不受支持，或版本号相同但可读取的表、约束或索引定义不符合当前结构。启动时拒绝打开，保留原数据 |
| `store_unavailable` | 启动时无法读取或初始化状态库，或运行期间存储操作失败 |

公开错误不包含 SQL、数据库路径、完整 SQLite 文本、堆栈或凭据。启动期 Schema 不支持不会把
daemon 暴露成 half-ready，也不改变 `system.status state="ready"` 的成功合同。

## 16. M2 仍不支持

- notification、batch、server-initiated request、新 transport。
- planning/waiting_for_input 的公开 input/approve/reject/resume。
- 外部 credential/pairing/revocation 与未来业务权限。
- Event retention/compaction 与实际 `event_cursor_expired`。
- 项目、VPM、文件事务或通用 workflow/job API。

## 17. M3 兼容增加：项目与 Repository

M3 在 RPC major 1 上增加四项 capability：`projects.read.v1`、`projects.registry.v1`、
`repositories.read.v1`、`repositories.registry.v1`。
M11 在 RPC major 1 上增加 `projects.initialize-vpm.v1`。

| method | capability | permission | 语义 |
|---|---|---|---|
| `projects.list` | `projects.read.v1` | `projects.read` | 注册项目稳定分页，可指定 Core 搜索和排序视图 |
| `projects.get` | `projects.read.v1` | `projects.read` | 读取一个已注册 snapshot |
| `projects.register` | `projects.registry.v1` | `projects.manage` | 校验指定的 Unity 工程根目录并登记 |
| `projects.refreshAll` | `projects.registry.v1` | `projects.read` + `projects.manage` | 刷新调用者有权管理的全部已登记项目，按设置发现并登记新工程 |
| `projects.initializeVpm` | `projects.initialize-vpm.v1` | `projects.read`、`projects.manage`、`unity.read` | 为缺少 VPM 清单的已登记 Unity 工程创建空清单 |
| `projects.unregister` | `projects.registry.v1` | `projects.manage` | 只删 registry row，不删目录 |
| `repositories.inspect` | `repositories.read.v1` | `repositories.read` | 读取 local/remote source，不修改 registry；远程预览可供同一连接确认登记时复用 |
| `repositories.list` | `repositories.read.v1` | `repositories.read` | 按实际来源优先级分页，固有来源区在用户附加来源区之前 |
| `repositories.get` | `repositories.read.v1` | `repositories.read` | 读取一个 last-known-good snapshot |
| `repositories.listPackages` | `repositories.read.v1` | `repositories.read` | raw package/version identity 分页 |
| `repositories.register` | `repositories.registry.v1` | `repositories.manage` | 完整读取成功后写 registry/cache；同一连接可复用 60 秒内同一规范化远程来源的预览 |
| `repositories.refresh` | `repositories.registry.v1` | `repositories.manage` | 条件刷新并保留 last-known-good |
| `repositories.refreshAll` | `repositories.registry.v1` | `repositories.read` + `repositories.manage` | Core 滚动刷新调用者已登记的仓库，复用共享下载额度 |
| `repositories.setCredentials` | `repositories.registry.v1` | 本机所有者及 `repositories.manage` | 用仓库 revision 和幂等键替换认证引用，显式 `credentials: null` 清除 |
| `repositories.setDisplayName` | `repositories.registry.v1` | `repositories.manage` | 设置已登记仓库的本地显示名，显式 `displayName: null` 清除 |
| `repositories.move` | `repositories.registry.v1` | 本机所有者及 `repositories.manage` | 按顺序指纹在所属区内移动仓库 |
| `repositories.unregister` | `repositories.registry.v1` | `repositories.manage` | 只删 registry/cache，保留 local source。固有仓库由其提供者管理，直接删除返回 `permission_denied` |

`projects.refreshAll` 接收 `idempotencyKey`。Core 读取授权范围内的全部登记项目，校验目录身份，更新发生变化的登记快照。单项失败保留原快照，其余项目继续刷新。具备自动登记所需权限时，Core 只在启用自动发现的情况下扫描配置的项目目录。

响应返回 `updated`、`unchanged`、`failed`、`failures`、`registered`、`discoveryIncomplete` 和 `replayed`。`failed` 是完整的失败计数，`failures` 最多列出 512 项，每项包含项目 ID 和稳定错误码。Core 保存批次进度，结果未知时复用原幂等键。已完成的同键请求重放结果。

`projects.initializeVpm` 接收 `projectId`、`expectedRevision` 和 `idempotencyKey`，其中修订号为项目登记修订。
Core 核对项目目录和 Unity 写入状态，创建仅包含空 `dependencies` 与 `locked` 的 `Packages/vpm-manifest.json`，随后返回更新后的 `project` 和 `replayed`。既有 UPM 引用及包内容保留原样。遇到结果未知的响应时，使用相同参数和幂等键重试。

仓库列表响应包含 `orderFingerprint` 及可选 `nextCursor`。继续分页时传入返回的游标，
其中的顺序指纹绑定完整仓库列表。列表成员或顺序变化后，Core 对旧游标返回
`revision_conflict`，客户端从首页重读。

`repositories.move` 接收 `repositoryId`、`beforeRepositoryId`、`expectedOrderFingerprint`
和 `idempotencyKey`。显式传 `beforeRepositoryId: null` 可移动到所属区末尾。指定锚点时，锚点与被移动项必须属于同一区。
Core 在一个事务中核对顺序指纹、保存顺序并写入幂等回执。返回 `changed` 和 `replayed`。
新请求的指纹过期时返回 `revision_conflict`。仓库顺序变更可通过 `repository.order-changed` 事件刷新相关视图。
Core 在同一版本的合格仓库来源之间按列表顺序选择，已关闭来源仍保留列表位置。

显示名适用于固有与用户附加仓库。输入最多 128 个 Unicode 标量值，拒绝控制字符。
Core 去掉首尾空白，空值恢复默认名称。读取及写入结果中的 `displayName` 仅在设置覆盖值时出现。
沿用仓库修订及幂等键，只有实际变化才写入 `repository.display-name-changed` 事件。
已登记仓库的读取和写入结果提供 `actions.canRemove` 与 `actions.canEditAuthentication`。
Core 结合调用者权限和仓库类别判定资格。`origin` 表示 `userAdded` 或 `intrinsic`，固有来源以 `provider` 标识 Core 或已启用的扩展。用户附加区内按规范化来源位置去重，固有区及跨区的同源条目分别登记。普通来源预览使用 `userAdded`。

本机所有者可在 `repositories.inspect` 和 `repositories.register` 传入写入专用 `credentials`。
`headers` 最多 16 项，完整凭据 JSON 上限 2560 字节。旧 `allowedOrigins` 字段被拒绝，旧凭据需重新输入。
索引和 ZIP 首跳直接使用仓库头，ZIP 同名包头优先。重定向更换协议、主机或端口时移除
`Authorization`、`Cookie`、`Cookie2`、`Proxy-Authorization` 和 `WWW-Authenticate`，其余已验证的头继续发送。
首次下载缺少发布方摘要的 ZIP 可使用 HTTP(S)，验证后固定摘要。列表导入支持 `vcc://vpm/addRepo` 的 `headers[]`，
内层仓库允许 HTTP(S)，忽略未知查询参数。
读取只显示 `credentialsConfigured`，显式导出认证仓库时，专用配置文件包含该仓库的明文请求头。包计划固定仓库修订和内部引用，轮换使旧计划失效。

`projects.register` 接收 Unity 工程根目录的绝对路径，由 Core 在登记前验证并读取项目结构。CLI 可先解析相对路径。local repository path 同样
必须绝对，remote URL 只允许无 userinfo 的 HTTP(S)。DTO、枚举、长度、cursor 与可选字段由
`m3-project-repository.schema.json` 冻结。列表默认 limit 100、最大 1000；无 `view` 的项目列表按
`(registeredAtMs DESC, id DESC)`，package page 按 `(packageId ASC, version ASC)`，cursor exclusive。
`ProjectSnapshot.displayName` 是 Core 从项目根目录提取的名称。`projects.list` 的 `view` 可指定
`search` 和 `sort`（`name`、`type`、`unity`、`added`、`modified`）、`descending`。搜索按名称做 Unicode 小写
子串匹配，最多 256 个字符，禁止控制字符。Core 始终先返回收藏项目，按所选字段和方向排序，最后按项目 ID
升序打破并列；按修改时间排序时，各收藏分组内未知时间始终排在已知时间之后。
视图结果返回 `viewSequence`，续页提交同一 `view`、`nextCursor` 和原 `viewSequence` 作为
`expectedViewSequence`。Core 在同一读取快照核对项目事件水位并读取分页结果。水位改变或游标不再有效时
返回 `revision_conflict`，客户端从首页重读。
`repositories.refresh` 返回当次公开仓库快照。Core 按调用者、原参数和幂等键保存回执，包含来源与声明 URL、名称、修订、问题、刷新时间及认证配置状态。包清单、下载认证头、凭据和条件请求验证器只在各自的数据路径使用。重放直接返回原结果，即使仓库已变更或移除，也不会再次下载。

`repositories.refreshAll` 接收单个最多 64 字节的幂等键。Core 对本 principal 最多 4096 个已登记的源
滚动发起刷新，修订冲突时读取当前修订并重试一次。结果按登记快照顺序逐仓库返回 `refreshed` 或
`failed`，失败附稳定错误码。单仓失败时保留其 last-known-good 状态。
注册项目的 `ProjectSnapshot` 通过 `registeredAtMs` 返回注册时间（Unix epoch milliseconds）。
如果字段缺失，客户端应显示未知。

`ProjectSnapshot.lastModifiedAtMs` 为兼容增加的可选 Unix epoch milliseconds 字段，由 Core
维护对应 v3 用户语义的项目最近活动／修改时间。Core 仅在存在权威记录时返回该字段。
字段缺失时客户端显示未知，不得以
检查时间、`registeredAtMs` 或数据库 `updatedAtMs` 替代。该字段不新增 method、capability、
permission 或请求参数，不改变 registry 分页顺序／cursor、Plan/Apply 或项目内容 revision 语义。

Unity 安装扫描、项目复制和删除可记录检查时间。普通项目重新检查只产生项目内容，no-op refresh 不改变
revision、最后修改时间或候选权威指纹；内容变化仍按现有 revision／Plan 验证处理。

同步写命令使用 M2 永久幂等 scope，但成功响应不需要 OperationId。`register` 返回注册后的
aggregate 与 `replayed`；`repositories.refresh` 返回更新的仓库与 `replayed`；`unregister` 返回资源 ID、
删除前 revision + 1、`unregistered: true` 与 `replayed`。同 Principal、method、key、fingerprint
重放 durable response；不同 fingerprint 返回 `idempotency_conflict`。外部 fetch/parse 失败发生在
reservation 前，不消耗 key。

Project/Repository Event kind 固定为 `project.registered/refreshed/unregistered` 与
`repository.registered/refreshed/unregistered`。no-op、HTTP 304、validator-only update 与失败不增加
revision、不写 Event。unregister Event 保留在历史中，重新注册生成新 ID。

M3 增加稳定错误：`path_encoding_unsupported`、`project_not_found`、
`project_not_registered`、`project_already_registered`、`project_inaccessible`、
`project_version_missing`、`project_version_invalid`、`project_manifest_invalid`、
`repository_not_found`、`repository_not_registered`、`repository_already_registered`、
`repository_source_invalid`、`repository_inaccessible`、`repository_unavailable`、
`repository_document_invalid`、`repository_document_too_large` 与
`repository_credentials_unsupported`。普通错误不返回完整路径、URL userinfo、原始文档、parser
debug、HTTP header、SQL 或 credential；未知错误继续使用 `internal_error + diagnosticId`。

M3 仍不增加 notification、background refresh、credential、package payload、SemVer、resolver、
Plan/Apply 或项目写入。新增 method/capability/可选响应字段是兼容增加；既有 M1/M2 方法语义不变。

## 18. 软件包 Plan 与 Apply

软件包计划和执行分别使用以下能力。

| capability | method |
|---|---|
| `packages.plan.v1` | `packages.planInstall`、`packages.planRemove`、`packages.planUpgrade`、`packages.planDowngrade`、`packages.planResolve`、`packages.planReinstall`、`packages.planBulk` |
| `packages.apply.v1` | `packages.applyPlan` |

包计划使用首发 State1 持久化。单包与批量默认安装、升级均省略版本范围、来源和预发布策略。Core 使用当前候选目录与软件包偏好求解。显式选择来源时附带 `source`，仅稳定版操作发送 `includePrerelease: false`。

所有 Plan 方法是 bounded 同步 RPC，需要 `projects.read + repositories.read + packages.read` 及目标
resource scope。它们保存 immutable durable Plan，安装、更新等来源选择使用已登记的 resolver-ready snapshot，不写 Unity
项目或触发 repository refresh。Plan 不下载仓库软件包归档；旧资源清理由登记来源身份和清单指纹固定的元数据计算，
已登记用户包使用已拥有的归档快照。所有动作使用 `formatVersion: 1` 保存完整的确认范围。来源证据以 `kind` 区分 `repository` 与 `user_package`。
仓库 source pin 的 `archiveSha256` 可缺省，表示发布方未提供有效摘要且本地尚未固定实际摘要；已有摘要不变，用户包摘要仍必需。
确认后的 Apply 才下载、校验和暂存归档。缺省摘要在执行阶段按同一来源修订、清单指纹、包身份及 URL 固定实际 SHA-256，
与并发或已有摘要冲突时拒绝执行；不可改写已确认 Plan。归档的依赖、Unity 要求或有效旧资源声明与计划依据不一致时，
在替换项目包或删除旧资源前以 `plan_stale` 停止（元数据不符为 `manifest_fingerprint_changed`，清理目标变化为 `project_snapshot_changed`），
客户端须重新生成并确认计划，不静默求解或扩大删除。索引中已确认的旧资源声明仍为权威，归档省略它们不撤销清理；归档新增声明不能增加未经确认的删除。

单包卸载和纯卸载批量意图依据项目现有锁定依赖图及未锁定本地包的清单依赖，不读取仓库候选、不为保留包重新选择版本，
亦不因缺少来源而拒绝保留已安装包。包计划的项目指纹及 Apply 复验覆盖项目身份、VPM/UPM 清单、
已锁定包目录身份与有界包清单，以及 Packages 直属未锁定目录的身份和有界包清单，
不遍历包内容文件；内容独立编辑不作依赖计划失效依据。
归档摘要、路径边界、旧资产清理证据及事务恢复继续按原合同校验。

2026-11-09 所有者批准卸载确认修正：`packages.planRemove`及仅含remove的
`packages.planBulk`以locked中的已安装记录判断目标存在，允许传递包；明确目标必须实际
移除其安装目录、直接声明及锁定记录，不以仅撤声明代替卸载。不存在的已安装记录返回
`package_not_found`。保留包不自动级联删除，其版本、元数据和原有依赖声明保持；仅按
所选目标旧依赖闭包清理不再使用的锁定包，无关孤立包保留；未锁定本地包依赖参与保留和冲突判断。
混合批量和其他计划的依赖拒绝规则保持。目录在计划前已缺失的待移除项以内部证据冻结，
允许仅移除清单记录；计划后目录出现/消失仍拒绝执行，该内部证据不投影到公开 DTO。

若仍保留的包依赖明确移除的目标，ChangeSet 包含
`removalConflicts: [{packageId, requiredBy: [{packageId, range}]}]`，无冲突时省略。
目标及依赖方确定排序、去重；目标最多1024，总依赖关系最多4096。
每个目标必须对应remove mutation，每个依赖方必须保留，关系必须存在于冻结的
dependencyEdges中；该字段仅允许用于单包/纯卸载计划。Core计算并纳入不可变计划、
摘要和恢复证据，公开DTO不暴露路径或内部对象。GUI在现有确认框中列出实际移除项及
依赖冲突，用户取消不写项目，明确Apply后允许该冻结卸载造成已审阅的依赖缺失。
Apply继续复验原项目身份、修订、清单、包目录身份和包元数据，不重新求解或扩大范围。
无新增RPC、权限、数据库迁移、自动级联删除或失败呈现流程。

2026-11-09 所有者进一步批准七项行为修正，见
[实施合同](../../docs/exec-plans/M7-vpm-seven-gaps.md)：

- 关闭仓库、本地用户源及预发布版本是Core资格，候选读取与resolver目录使用同一配置快照先行过滤。
  隐藏的未索引仓库不阻挡可用来源。Plan准备完成前、Apply复验及事务提交前再次检查，
  关闭相关来源使旧未执行计划返回`plan_stale`，显式来源或请求中的预发布选项不能绕过。
  已安装事实保留，无来源不阻挡纯卸载；已接受事务先按原合同恢复必要的文件系统状态。
- 普通安装、升级和新依赖统一识别顶层`yanked`及`vrc-get.yanked`的布尔/有界原因文字，
  不自动选择撤回版本。展示字段解析失败不清除撤回资格。
- 批量非纯卸载按所选意图增量求解，保留未选包和无关孤立包，不要求无关包来源；
  重装不提升传递包为直接依赖。安装/升级/降级只清理本次变更旧依赖闭包中的无用包。
- Resolve认可已经存在的未锁定本地提供方，不重复安装或覆盖。真正缺失的依赖保留准确错误。
  Reinstall按计划时目录状态冻结Install/Replace，确认后目录变化仍拒绝；无清单变更时保持原字节。
- Resolve/Reinstall及批量重装对已有locked的精确版本允许恢复其撤回或Unity不兼容版本，
  新添加依赖继续执行普通资格。该例外不采用`allowUnityIncompatible`开关、不放行关闭来源、
  不放宽来源消歧、归档摘要、权限、项目过期和恢复校验。SDK专用Unity规则仍保持此前选择。

该轮更新了普通包元数据指纹域，既有未执行包计划需重新生成。

包 Plan 请求的 `expectedContentRevision` 取注册项目的 `contentRevision`。Plan 的 action 与 method 一一对应，返回
`planId`、`state=unapplied`、`contentRevision`（计划绑定的内容修订）和 byte-stable
ChangeSet 与 SHA-256 fingerprint。ChangeSet 最多 1,024 package mutation 与 4,096 dependency edge，
同时受 4 MiB RPC frame 限制；超限返回 `plan_too_large`，不得截断。Plan 无 TTL/expiry/自动清理，
状态只有 `unapplied`/`applied`，一个 Plan 最多绑定一个 Apply Operation。

`packages.applyPlan` 参数固定为：

```json
{
    "planId": "00000000-0000-4000-8000-000000000401",
    "idempotencyKey": "apply-package-plan-once"
}
```

Core 使用原计划保存的 `contentRevision`。Apply 需要 `packages.apply.v1` 及
`packages.manage` 能力，并重新验证 read 权限、Plan owner、项目身份、内容修订和文件指纹，以及每个 pinned repository ID/revision、source
identity、manifest fingerprint、package version、artifact URL 与 SHA-256。任一前提变化返回
`plan_stale` 与 `m4-package-transaction.schema.json#/$defs/planStaleReason` 中的稳定 subreason；Apply
不得重新 resolve、fallback source、改变版本或产生新 ChangeSet。

成功接受返回 `{operationId,replayed}`。永久幂等 scope 仍为
`(PrincipalId, packages.applyPlan, idempotencyKey)`；fingerprint 绑定 planId 和原计划的内容修订。
请求连接断开不取消已返回的 OperationId。Apply Operation kind 是 `packages.apply`，复用 M2 state、
revision、Event、cancel/recovery 语义。每个包在自身归档就绪后即可解压并验证，下载与解压分别限制并发。
缓存命中仍须验证。全部包都就绪后才允许项目提交。任务整体进度遵循 operations.get 的进度合同。

仓库声明 `zipSHA256` 时接受 64-lower-hex SHA-256 并严格比对，畸形值返回 `package_hash_required`。
字段缺省时在确认后的首次下载中本地固定摘要；Plan 中的仓库 `archiveSha256` 可省略。
Apply 使用计划中已有的摘要，或执行时绑定到同一来源的实际摘要核对归档。
作者（对象或字符串）、显示名和描述是展示信息，缺省或无法归一化时不排除安装候选；缺少作者保存为空，显示名缺省使用包 ID。`legacyFolders`/`legacyFiles` 的 null GUID 表示按路径声明，实际清理仍受既有范围与证据校验约束。Yanked 版本不参与新选择。

所有者于2026-11-08批准手动Unity兼容性窄例外：`packages.planInstall`、
`packages.planUpgrade`、`packages.planDowngrade` 增加可选布尔值
`allowUnityIncompatible`，缺省 false。true 只适用于单个精确根目标；
Install/Upgrade需`=完整SemVer`，Downgrade沿用精确version。项目Unity必须已知。
只跳过该根包该版本的Unity最低版本限制，不放宽依赖、来源、撤回、范围、权限及安全校验。
GUI依据Core候选的可选`manualUnityOverrideAllowed`资格展示确认，取消不创建Plan；
自动更新和批量请求不发送覆盖意图，也不获得新资格。

确认后的 ChangeSet 可包含
`unityCompatibilityOverrides: [{packageId, version}]`至多一项，必须对应有固定来源的mutation。
该意图进入不可变Plan摘要和既有持久JSON；Apply和recovery只执行固定证据，不重新求解。
未覆盖时字段省略，既有计划不会自动获得覆盖权，无SQL迁移、权限或新RPC方法。

`changeSet.duplicatePackages` 可选，逐项返回 `packageId` 和 `paths`（项目相对目录数组）。
无关安装保留各副本及锁记录，依赖清理同时保留各副本所需依赖。需要选取或修改歧义副本时
返回 `package_duplicate_id`。仅在明确指定仓库的安装意图（含批量中的安装）下，单个
未锁定且清单 ID 匹配的包可被替换。即使版本相同，也生成 `replace` 变更。
`changeSet.localReplacements` 可选，逐项返回 `packageId` 和将移除的项目相对目录 `path`。
版本与所选仓库见对应变更，MCP 的来源见 `sources`。确认前必须独立展示，不能混入旧资产清理。
目录冲突、Unity 依赖占用或无法安全固定本地内容时返回 `package_local_conflict`。
Core 在计划内固定目录身份和内容摘要，不对外发送。Apply 重新校验并在暂存验证完成后备份旧目录，
按 ID 发布并更新锁，失败时按原路径回滚。未指定仓库、间接依赖和解析操作不授予替换权。

普通包安装、更新和解析计划处理 VPM 的 `legacyFiles`、`legacyFolders` 和
`legacyPackages`。Plan 使用固定来源元数据清单，依据项目相对路径和 GUID 匹配旧资产，
随资产纳入存在的 `.meta`，并为仍登记的旧包生成 remove mutation。若所选依赖仍需要
待移除的旧包，返回 `package_dependency_conflict`。

对同一已安装包，更新时目标版本继续声明的旧资源路径不重复迁移，仅新增的
文件/目录声明参与发现；已安装包目录或清单缺失时没有旧声明排除依据。
重装重新检查显式所选包的全部声明，适用于单包、全部重装和批量中的重装意图；
混合批量中其他更新目标仍使用上述更新规则。重装保留原版本和依赖身份，
在同一事务中执行确认后的冻结旧资源清理和包替换，失败时回滚。
内部重装目标证据进入ChangeSet摘要和既有持久JSON，不新增公开DTO字段或SQL迁移。
路径缺失且提供GUID时继续递归查找移动资源，不限制为浅层目录。
GUID元数据流式读取，不因单个文件或行超过64KiB而拒绝；整体读取预算、
重复GUID、文件变化及事务证据校验保持。

非空 `legacyRemovals` 为最多
4096 项的有序数组，每项包含项目相对 `path`、`kind`（`file` 或 `directory`）与
声明来源 `packageId`。清单及内部身份、内容证据由 ChangeSet 摘要绑定。
Apply 复验并在现有事务中隔离旧项。目标清单变化时返回 `plan_stale`，
无法安全确认的路径返回 `package_legacy_cleanup_required`。

M4 新增的稳定错误由 `rpc-error.schema.json` 枚举冻结，包括 package manifest/range/dependency/
Unity/source/hash/cache/archive/path、Plan、refresh 与 project transaction 错误。普通 `error.data` 只
允许安全 subreason、opaque ID 和 revision，不得包含完整路径、credential/header、raw manifest、
archive、SQL 或 parser/OS debug。未知错误仍为 `internal_error + diagnosticId`。

包计划 DTO、长度与枚举由 `m4-package-transaction.schema.json` 冻结。任务进度由 `operation.schema.json` 统一定义。

## 19. M5 contract-first 兼容增加：Unity registry 与 launch

M5 在 RPC major 1 上兼容增加并实现三项 capability：

| capability | method | permission |
|---|---|---|
| `unity.read.v1` | `unity.installations.list/get`、`unity.projectLaunchConfig.get`、`unity.getWriterState` | `unity.read` |
| `unity.manage.v1` | `unity.installations.register/remove/refresh`、`unity.projectLaunchConfig.set/clear` | `unity.manage` |
| `unity.launch.v1` | `unity.getLaunchOptions`、`unity.launch` | `unity.launch` |

manual register 与 discovery candidate 必须经同一 executable validator。`unity.installations.register`
只接受绝对 executable path 与 idempotencyKey；path、Hub/CLI 声明或显示版本本身不能证明 identity。
`refresh` 是 bounded registry synchronization，可返回显式 partial diagnostics，但 malformed/不存在的
candidate 不得注册为有效 installation。Hub CLI 不成为权威依赖。

Project launch config 只保存 bounded argv array，不保存 InstallationId 或选择状态。缺失 config 规范化为
`arguments=[]`、`revision=0`、`updatedAtMs=0`；`expectedRevision=0` 要求 config 尚不存在，正整数要求精确
stored revision。same-value set 与 clear-missing 是 semantic no-op。参数不得包含 `-projectPath` 或等价重复
project selector；daemon 固定把已验证 absolute project root 作为独立 `-projectPath` argv 传给已验证 Editor，
不得经 shell。

`unity.getWriterState` 返回 `running_confirmed`、`running_suspected`、`not_observed` 或 `unknown` 及有界、
脱敏 evidence。process/path/argv 检查失败必须为 unknown；not_observed 不表示 definitely not running。
`running_suspected` 需要正向项目关联证据：进程的项目目录身份匹配目标，但 executable 身份尚未核实。
已明确属于其他项目的进程不影响目标项目；无法关联的同名进程或进程观察失败保留为 `unknown`，不谎称未运行。
package/backup mutation 对 confirmed 返回 `unity_project_running`，suspected/unknown 仅 advisory
并继续 live fingerprint gate。Unity launch 仅对目标项目 confirmed 拒绝第二实例，对目标项目 suspected 返回
`unity_launch_state_uncertain`；not_observed 与无法关联的 unknown 允许 spawn，不因其他或身份不明进程形成全局启动禁令。
项目删除和 Unity 版本迁移同样只对目标项目 confirmed/suspected 拦截，无法归属的 unknown 不作全局阻断。
保留目标目录身份、内容、权限及文件系统边界复验；删除在隔离目录前再次观察目标占用。
迁移已观察到自有 Unity 子进程退出时，unknown 不妨碍目标目录/版本复验；中断后没有退出证据时仍要求恢复核实，禁止仅凭 unknown 自动报成功或重启 Unity。

`unity.projectLaunchConfig.get` 返回必需 `config`、`defaultArguments`、`effectiveArguments`；
`config.arguments` 保留项目覆盖语义。优先使用已保存项目覆盖（含空数组），其次全局覆盖，最后内置空数组；
整组替换，不拼接。项目 revision 0 表示继承，clear 恢复继承。get 沿用 `projects.read + unity.read`，
set/clear 的结果形状及权限保持。已接受 launch 固定有效参数，后续设置变更不改已接受启动；相同幂等键的有效参数变化返回冲突。
flag 和 value 各占一项，通过无 shell 的 argv 数组传递；带空格路径保持为一个字符串，不要求额外 shell 引号。

`unity.installations.list` 的首个请求可设置 `includeVersionOptions: true`，不带 `cursor`。除原分页外，Core 返回
`versionOptions`，覆盖调用者所有已登记安装的有效规范版本。版本去重后按规范字符串顺序排列，仅有一个版本时返回
`defaultVersion`。默认版本按版本数判定，同版本存在多个安装也可预选该版本。

`unity.getLaunchOptions` 由 Core 按 canonical exact Unity version 返回确定排序的匹配 installation。设置
`includeMigrationVersionOptions: true` 时，另返回 `migrationVersionOptions`。Core 按规范版本分组，排除当前版本，
按规范字符串排序，每组返回安装 ID 和架构。仅有一个安装的组同时返回 `defaultInstallationId`。候选用于迁移审阅，
迁移计划和应用仍各自检查版本、安装、权限和项目修订。`unity.launch`
要求调用方提供 one-shot InstallationId；该选择不持久化，并在启动前复验 project/installation identity、
project revision、canonical exact version、permission 与永久 idempotency。成功
只返回 opaque launch record 且 `state=opening`/`spawnAccepted=true`，不宣称 Unity 已完全打开。
启动请求接受与失败继续写入正常启动幂等记录；客户端断开不终止 Unity。不提供按启动记录手动复查进程状态的 RPC、SDK 或 CLI 接口，
也不建立替代轮询或通用 supervisor。foreground/activation 不在本合同中。

新增稳定错误为 `confirmation_required`、`unity_installation_not_found`、
`unity_installation_invalid`、`unity_installation_in_use`、`unity_version_unverified`、
`unity_version_mismatch`、`unity_architecture_unsupported`、`unity_project_running`、
`unity_launch_state_uncertain`、`unity_project_selector_forbidden`、`unity_launch_failed` 与
`unity_launch_not_found`。普通 error 不包含完整进程命令行、私密路径、PID 列表或 OS debug。

完整 DTO、enum 与上限由 `m5-unity.schema.json` 冻结。项目启动参数由 Core 单独保存。握手报告 `dataSchema: 1` 和协商成功的能力。

## 20. M7 新建项目与模板声明

Core 通过 `projects.create.v1` 发布 `projects.create`。已认证的调用者持有 `projects.create` 权限时可提交
`{target,unityVersion,idempotencyKey}`，并获得持久任务和预分配项目
`{operationId,projectId,replayed}`。完整 Unity Editor 版本不要求已安装。同一 owner、方法和幂等键下，
相同请求返回原任务，不同请求返回 `idempotency_conflict`。成功的任务结果包含 `projectId`。
Core 校验目标父目录的身份，只向不存在的目标发布，并在同一事务登记项目、完成任务和写入事件。

模板目录通过 `projectTemplates.v1` 发布 `projectTemplates.list`、`projectTemplates.save`、
`projectTemplates.export` 和 `projectTemplates.remove` 的本机入口。M8 的 MCP 调用
使用同一方法，列表沿用项目流程协商，写入通过 `project-templates.edit.v1` 协商并检查 `projects.manage`。
列表按内容 `id` 和登记 `recordId` 分页。记录另包含固有或用户附加的 `origin`、显示名、可选 Unity 版本、修订和锁定标记。变更提交 `project-template.changed` 事件。用户模板同内容 ID、同内容的导入复用原记录，替换须同时提供 `recordId` 与 `expectedRevision`。多个固有模板可共享内容 ID，锁定记录拒绝替换或删除。停用扩展后其模板退出可见目录，已受理的任务仍持有归档引用。

保存支持已选模板文件、已登记项目及手动填写三种来源。原生 `.alcomdtemplate` 归档须在
`ProjectSettings/ProjectVersion.txt` 声明一个完整 Unity 版本。仅保留 ID 的内置 Blank 归档可省略该文件，并在创建时使用显式选择的完整版本。
vrc-get 的 `.alcomtemplate` 文件来源接受当前 1.0 JSON 交换格式。Core 使用账号可见的基础
模板和范围内的编辑器版本生成原生归档。内置 Blank 优先采用范围内最高的已登记 Unity 版本，
无匹配登记时使用范围内的默认编辑器版本。同名 VPM 依赖须同时满足两个范围。交集无法在单一原生范围中
保持预发布匹配语义，或文件引用外部 `.unitypackage` 时，导入以 `invalid_request` 失败。
项目来源要求所选项目的 `projects.read` 和当前修订，两个可选开关默认关闭。
手动创建必须指定 `baseTemplate: {recordId,revision}`，可以选择固有模板或用户模板。成品内容包含继承的工程文件，模板记录和导出文件不保存基底 ID 或修订。GUI 默认选择内置 Blank。基础归档与修订在接受事务中冻结并保留引用，恢复或执行期间不重新跟随目录记录；派生归档复制基础工程文件、UPM 清单和 VPM 依赖/锁，再按填写的包 ID 覆盖或追加直接依赖。基础模板声明完整版本时必须精确匹配，Blank 允许任意合法完整版本。保存结果自包含，后续替换或删除基础模板不改变派生模板。
保存与导出使用持久幂等任务，接受后返回 `{operationId,replayed}`。
保存成功结果为 `{template}`，导出成功结果为 `{recordId,revision}`。
移除要求 `{recordId,expectedRevision,idempotencyKey}`。删除事务保存同一调用者的回执
`{recordId,revision}`，相同请求可找回原回执，即使同内容 ID 已重建。
导出目标通过独占发布产生，使用选中的原生模板归档。归档包含标准 ZIP 及 VCC 目录结构，登记 ID 和来源由 Core 目录管理。

`projects.create` 以 `template: {recordId, revision}` 选择当前归档，在接受事务中冻结模板。
过期引用返回 `revision_conflict`。使用模板依赖仍检查 `packages.read`、`repositories.read`
和 `packages.manage`。除保留 ID 的内置 Blank 外，请求的 Unity 版本必须与模板声明精确匹配。以前登记的其他无版本模板须
补全后替换才能用于创建项目。安装锁定或求解后的包后才发布。
公开任务失败可通过结果的 `packageId` 标识受影响的软件包。
精确 DTO 见 `m7-project-create.schema.json`。

### MCP project and backup workflows

All clients call `projects.register` with an absolute project path on the Core machine. `projects.create` and `projects.planCopy` accept a tagged destination under the default directory, or an absolute parent directory and a separate leaf name. Core validates each leaf, binds the actual directory identity, and rechecks it before writing. Registration returns its original project snapshot on replay and copy planning returns its original immutable plan. Retries use the original arguments and key even if the configured directory changes or the source disappears. Core checks the caller’s authority on each replay. [Project path definitions](m3-project-repository.schema.json)

## 21. Unity project ZIP

`backups.create` negotiates `backups.create.v1`. It accepts `projectId`, `expectedRevision`,
`idempotencyKey`, and optional `compressionMode`, `excludeVpmPackages`, `includeLibrary`, and
`destinationFile`. Core freezes the effective defaults at acceptance. The compression choices are
`store`, `fast`, `level3`, `level5`, `level7`, and `maximum`, with levels 0, 1, 3, 5, 7, and 9.
`destinationFile` specifies a new absolute ZIP file. With no explicit destination, Core uses its
configured backup directory and generates a file name from the project directory name and the
local creation time to the second. A file with the same name is never overwritten.

`backups.createDefaults` uses `backups.create.v1` and accepts `projectId`. It returns
`backupDirectory`, a complete suggested ZIP `fileName` generated by Core at local second precision,
and the effective compression and content `options`. This native read uses the same project and
backup permissions as creation. It does not create directories, reserve a file, or submit a task.
Clients that show a confirmation can submit the displayed or edited path and options to
`backups.create`. Creation still checks the revision, permissions, and destination.

`backups.restore` negotiates `backups.restore.v1`. It accepts `archivePath`, `idempotencyKey`,
and optional `projectName` or `destinationDirectory`. `archivePath` identifies an absolute ZIP file
on the Core host. The archive must have a Unity project at its root. Core restores into a
new directory and registers it. The MCP tool confirms the request before calling `backups.restore`.

`backups.restoreDefaults` uses the same capability and permissions. Given `archivePath`, it
returns the effective `parentDirectory` and a suggested `projectName` without reading the ZIP or
submitting a task. Core derives the suggestion from the file stem with surrounding space removed.
Automatic restore uses the same rule. Supply an explicit name or directory if the suggestion
cannot be used.

Both methods return `operationId` and `replayed`. Recover an interrupted reply using the original
input and idempotency key. A successful create task returns `archiveName` and `archiveBytes`. A
successful restore task returns `projectId` and `targetName`. Filesystem identity checks, quotas,
and no-replace publication run in Core. Ordinary responses and errors expose bounded result fields.
[ZIP RPC Schema](zip-backup.schema.json)

## 22. 原生扩展的安装、更新和运行

[生命周期 RPC](m6-extension-runtime.schema.json)与[原生 SDK 方法表](native-sdk-v1.methods.json)定义调用结构。所有同账号客户端通过 Core 管理相同的安装目录。没有扩展权限目录。

- 通过 extensions.lifecycle.v1 使用 extensions.list、extensions.get、extensions.install、extensions.update、extensions.planInstall、extensions.planUpdate、extensions.planUninstall、extensions.applyInstall、extensions.applyUpdate、extensions.applyUninstall、extensions.enable 和 extensions.disable。
- 通过 extensions.remote-install.v1 使用 extensions.inspectSource、extensions.checkUpdate 和 extensions.planInstallFromSource。冻结来源指纹、版本、目标、条款、资料选项和包摘要。受理前验证内容变化。失配时需重新预览。
- extensions.install 和 extensions.update 接收 packagePath 或 url 与 version，加 idempotencyKey。更新还需 extensionId。远程指纹与更新修订可省略，Core 会在执行中解析。受理后按原输入与原键重试直接读取回执，不需要原文件或在线源仍可用。
- 预演是可选操作。仅选择提交预演结果时，由预演主体提交 planId 与 idempotencyKey。相同输入可重取回执。默认安装后停用。首次引导仅能自动启用核准来源且不含程序、条款或交互声明的 VRChat 资源包。
- unity.sessions.current 使用 unity.read.v1，提供当前 Unity 会话和编辑器数。扩展可通过普通原生客户端调用公开业务合同。

## 23. 主窗口语义页面和入口

各 GUI 按[渲染合同](../gui/extension-page-renderer-v1.md)在主窗口自行渲染[页面结构](extension-pages.schema.json)。页面使用 extensions.pages.v1，extensions.pages.open 创建会话，refresh 刷新快照，dispatch 带页面修订和幂等键提交表单，close 释放会话。连接中断后需重新打开。页面包含不支持的控件时只有该页面不可用。客户端不执行包中界面脚本。

extensions.cliCommands.list 和 extensions.cliCommands.invoke 提供[命令](extension-cli-commands-v1.schema.json)。MCP 使用 mcp.tools.catalog 和 extensions.mcpTools.call 提供[工具](m8-extension-tools-v1.schema.json)。已提交的版本、启用意图和隔离状态决定目录。按照方法表协商能力。客户端可以提交已见目录指纹，指纹过期时须重新查询。每次业务入口调用拥有独立执行号与多个受理任务标识。实际效果无法证实时原键只能找回记录。

## 24. M7：Official GUI settings

M7 保留设置 base methods 与独立 `unity.hub.open.v1`。所有者于2026-11-05批准撤销日志、活动记录及提示系统，这是未发布RPC major 1的破坏性删除：`activity.list/get`、`diagnostics.list`、`diagnostics.log.read/history/health`、`diagnostics.log.v1`及其专属权限/DTO不再提供，无兼容别名；旧方法按未知方法拒绝。业务Operation、Event与`events.live.v1`不受影响。

| method | params | result | permission |
|---|---|---|---|
| `settings.get` | `{}` | `configSchema`, `revision`, full normalized `settings`, derived `unityHub` | `settings.read` |
| `settings.update` | `expectedRevision`, closed partial `update` | new `revision`, full normalized `settings`, derived `unityHub` | `settings.manage` |
| `unity.hub.open` | `expectedRevision`, required nullable `expectedTargetToken` | `outcome: launch_requested \| download_required` | `settings.read` + `unity.hub.open`, authenticated interactive client |

Config1 的 `settings.packages.hiddenRepositoryPackages` 按仓库 ID 分组保存关闭的包 ID，默认空清单。
每组关闭该来源的全部现有及未来版本，不影响其他仓库或本地用户来源；整库开关叠加且保留包偏好。
Core 在候选、提供方、依赖求解、Plan 与冻结 Apply 来源复验中统一过滤。已安装包事实保留，
没有其他开启来源时显示未知来源，本地卸载保持；仅仓库筛选管理查询保留关闭项供重开。
省略字段保留，空清单清除，null 非法，保存沿用设置 revision CAS。容量和规范化规则见
[Config1](../config/settings-v1.md)。严格客户端须同步新增必填字段，不增加 RPC 方法、权限或 State Schema。

Config1 的 `settings.network.proxy` 是完整的代理模式对象。省略 `update.network` 保留当前偏好。
显式更新复用 settings revision CAS，保存成功后新请求采用该偏好。模式和地址边界见
[Config1](../config/settings-v1.md)。

已批准的 Unity Hub 位置合同增加 `settings.unity.hubPath: string | null`；它只保存 Hub 可执行文件
偏好，不修改该可执行文件或项目。省略保持原值，null 清除显式路径，unity 容器 null／空对象及
未知字段拒绝；无效显式路径与同行更新整次拒绝。Core 校验绝对路径、实际文件及可执行性，
不执行所选程序或验证厂商身份。公开 `unityHub` 证据包含 status、source、path、
configuredPathStatus；读取使用该响应的准确 ConfigSnapshot，派生状态不持久化、不推进 revision。
已成功提交后的证据检测失败返回 unavailable 证据，不将提交改报失败。具体枚举、4096 UTF-8
字节路径界限、三平台发现顺序、16 KiB 配置上限及尚未覆盖的 Hub 行为见
`../config/unity-hub-location.proposal.contract.json` 和 `../config/settings-v1.md`。

settings.read/manage 明确授权的设置响应可返回所请求的 Hub 绝对路径，这是通用 redaction
denylist 的窄例外；Event和普通错误不得因此泄露路径。位置偏好本身不新增
method、capability、permission、Config version 或 State migration；严格旧客户端须更新新增的发布前响应字段。

已另行批准的 `unity.hub.open` 使用独立 capability `unity.hub.open.v1` 和权限
`unity.hub.open`；它不扩大 Project／Editor 的 `unity.launch` 或 registry 的 `unity.manage`。
经过认证的 GUI、CLI 和 MCP 可调用，同时要求 `settings.read`，在配置／文件／进程访问前
完成 Principal 与权限校验。closed params 的 `expectedRevision` 至少为 1。设置响应的
`unityHub.targetToken` 与请求的 `expectedTargetToken` 均为必需可空字段。非空令牌是 64 位小写
十六进制字符串，绑定 Core 解析的启动目标。可用的 MSIX 或 Flatpak 目标可以没有显示路径。

Core 读取当前配置并重新查询 Hub。revision 或目标令牌变化时拒绝启动，目标变化沿用
`hub_path_changed`。可用的手动目标优先，失效的手动路径可以使用已登记目标。系统接受启动请求时
返回 `launch_requested`。只有未配置手动路径且查询确认未安装、令牌为 null 时才返回
download_required`，不启动进程；坏的显式路径无 fallback
返回 `hub_path_invalid`，I/O 无法验证返回 `hub_unavailable`。GUI 只在 download_required 后
通过封闭系统适配器打开固定官网 `https://unity.com/download`，Core 不联网或安装程序。

`spawned` 只证明 OS 接受创建进程，不证明 Hub 窗口就绪。实际程序仅使用 Core 解析且派发前
再次校验的路径、零参数、null 标准流，不经 shell、不接受环境覆盖。只证明当时文件可执行，
不证明 Unity 厂商身份、签名或抵御二进制替换；这是打开所有者选择的本地程序的权限。
独立 launcher port 预留最多 4 个 reaper，先成功建立 worker 再 spawn；worker 即使响应接收者
消失也负责 wait 自己的 Child，不等待无关进程，不因 GUI 断开主动 kill Hub，也不阻塞 daemon
退出。容量不足返回 `hub_open_busy`，OS 启动失败返回 `hub_open_failed`，意外内部故障使用现有
`internal_error` 和 diagnosticId。所有错误文案固定且不含路径、argv、原始 I/O 或进程详情。

Core 按实际调用者、方法、原始业务参数和必填 `idempotencyKey` 持久受理。接受时验证调用者和目标，运行中的任务与 pending 回执在同一 State1 事务创建，启动结果与终态一起保存。同键重放返回原结果。若 Core 在系统动作和保存结果之间退出，重开后返回 `external_write_outcome_unknown`。只有用户明确再发起一次操作时才使用新键。

`settings.update` 和 `repositories.exportListFile` 使用同一规则，分别在发布 Config1 和创建导出文件之前受理。Core 返回原保存修订对应的设置快照，或原导出文件的数量、长度和摘要。即使设置已再次修改或文件已存在，同键重放照常生效。请求提供的修订、目的位置、指纹或配置字段变化时，复用原键返回 `idempotency_conflict`。

## 25. M7 兼容增加：Project Copy

M7 在 RPC major 1 上实现并广告 `projects.copy.v1`：

| method | params | result | permission |
|---|---|---|---|
| `projects.planCopy` | source ProjectId/revision、target parent/leaf、idempotency key | immutable bounded Copy Plan、`replayed` | `projects.read + projects.create` |
| `projects.applyCopy` | PlanId、可选源项目修订、idempotency key | durable OperationId、预分配 target ProjectId、`replayed` | `projects.read + projects.create` |

Core 在文件写入前复验调用者、原 Plan 与源项目修订。省略 `expectedRevision` 时使用原计划绑定的登记修订，显式提供时须与原计划修订一致。Plan 有效期固定为 900000ms，只做 bounded
identity/writer/target preflight，不遍历 source、不计算 inventory 或内容 digest。Apply 返回
`projects.copy` Operation；完整 inventory 是 Operation-owned、versioned JSON Lines 私有文件，不进入 RPC、Event、日志或
SQLite inventory table。

Operation phase、Copy Profile v1、quota、source 两遍 SHA-256 一致性、sibling staging、forward recovery、取消边界、
资源锁和稳定错误由 `m7-project-copy.proposal.schema.json` 规定。State1 的 `project_copy_plans`、`project_copy_filesystem_journal` 和 `projects.copy` 任务记录复制和恢复进度。

## 26. M7 兼容增加：Project Favorite 与 Unity product-model replacement

Project Favorite 继续使用既有 compatible addition：

| method | params | result | capability / permission |
|---|---|---|---|
| `projects.setFavorite` | ProjectId、boolean Favorite、positive exact Project revision、idempotency key | 既有 `ProjectWriteResult` | `projects.registry.v1` / `projects.manage` |

注册 Project 的 `ProjectSnapshot` 提供 `favorite: boolean`。
Favorite 是 registry metadata，不进入 filesystem observation 或 `snapshot_json`。Core list ordering/cursor 不变；真实 mutation
增加 Project revision并写 `project.favorite_changed`，精确 same-value request 是保存幂等结果的 semantic no-op。
注册项目还返回 `contentRevision`。登记时两个修订均为 1。刷新提交新的项目观察、包事务成功提交或 Unity 迁移成功提交时，
`contentRevision` 取本次提交后的 `revision`。收藏继续使用登记 `revision`，仅改变该修订。

项目指定的 Unity 版本决定默认目标，启动参数在 `project_unity_launch_config` 中单独保存。当前 active DTO、CAS、one-shot launch 与
exact candidate resolution 由 `m5-unity.schema.json` 和 `m7-unity-project-version.proposal.schema.json` 冻结。

## 27. M7 兼容增加：Project Directory Delete

M7 在 RPC major 1 上实现并广告 `projects.delete.v1`：

| method | params | result | permission |
|---|---|---|---|
| `projects.planDeleteDirectory` | ProjectId、expected Project revision、idempotency key | immutable bounded Delete Plan、`replayed` | `projects.read + projects.delete` |
| `projects.applyDeleteDirectory` | PlanId、可选项目修订、idempotency key | durable OperationId、ProjectId、`replayed` | `projects.delete` |

调用只接受 `ProjectId`，不接受路径。Core 按实际调用主体校验 `projects.delete` 及原计划归属。Plan 有效期固定为 900000ms，只冻结 canonical root/parent、filesystem identity、
leaf、ProjectVersion marker、writer evidence、profile 与 fingerprint，不保存 recursive inventory。Apply 必须重新校验当前状态，并返回 `projects.delete-directory` Operation。省略 `expectedRevision` 时使用原计划绑定的登记修订，显式提供时须与原计划修订一致。

Operation phase 固定为 `accepted`、`preflight_complete`、`quarantine_intent`、`root_quarantined`、
`registry_commit_intent`、`state_committed`、`deleting`、`cleanup_complete` 与 `recovery_required`。
`quarantine_intent` 是最后取消边界。所有者于2026-11-10明确要求占用导致删除失败时直接 failed，而不是等待：rename 明确失败后，可信 adapter 复验 original root identity、parent identity、无 payload 且未观测到 quarantine identity，可终结 failed；空准备目录尽力清理，清理失败仅补充诊断。此失败沿用 `project_delete_source_unsafe`，真实 OS 原因保留于日志，终态后不会在解锁或重启时自动再删，须显式重新发起删除。已移动或实际状态不明仍只允许 forward recovery，不允许取消或猜测回滚。root 只可 rename 到同一 parent 下
`.alcomd-delete-<operation-id>.quarantine/payload/`，成功只写一个 `project.directory_deleted` Event，不同时写
`project.unregistered`。quarantine 后重建的 original path 永远不得被 recovery 触碰。

2026-11-12补充不可继续的缺失目标处理：可信adapter验证owned wrapper，尚无quarantine identity且source与payload均明确NotFound时，以既有`project_delete_source_missing`结束为failed，保留项目登记，不宣称删除成功；空准备目录清理故障仅补充诊断。恢复状态因此不永久占用活动任务，也不在同路径重建后自动再删。已有移动证据、payload存在、重解析对象或访问错误不适用此分支，继续原恢复与取消边界。

新增的 delete 专用稳定错误只有 `project_delete_plan_not_found`、`project_delete_plan_stale`、
`project_delete_source_missing`、`project_delete_source_unsafe`、`project_delete_source_changed` 与
`project_delete_recovery_required`；既有通用 `project_not_registered`、`revision_conflict`、
`unity_project_running`、`idempotency_conflict`、`permission_denied` 与 `internal_error` 继续复用。
完整 DTO、phases、path/link/mount 与 recovery vectors 由 `m7-project-delete.proposal.schema.json`、
`../security/m7-project-delete-path-vectors.json` 与 [State1](../storage/state-v1.md) 冻结。unregister 只删除登记记录。

## 28. M7 兼容增加：Project Unity Version migration

M7 在 RPC major 1 上实现并广告 `projects.unity-migration.v1`：

| method | params | result | permission |
|---|---|---|---|
| `projects.planUnityMigration` | ProjectId、target InstallationId、expected Project revision、idempotency key | no-change 或 immutable bounded Plan | `projects.read + unity.read + projects.unity-migrate` |
| `projects.applyUnityMigration` | `planId`、`idempotencyKey`、可选 `target` | durable `operationId`、`replayed` | `projects.unity-migrate` |

Plan 只接受 verified InstallationId，target canonical version 由 Core 推导；TTL 固定 900000ms。Apply 不重新
Plan，不创建 public package child Operation，由 Core 复验计划归属并执行文件变更。
Unity 6 SDK 迁移必须指定 `target`。原地写入使用 `{ "kind": "inPlace" }`，副本写入使用 `{ "kind": "copy", "operationId": "…" }`。复制任务必须由原调用者成功完成，其目标项目必须与迁移计划一致。重试使用同一 `planId`、`target` 和幂等键。
版本降级默认 `supportedForApply=false`；writer state 只有 `not_observed` 可进入 Plan/Apply。

`projects.unity-migration` Operation 复用既有 Project Resource Lock，并使用 State1 的 immutable Plan 与 append-only
journal。`preparation_intent` 或 `launch_intent` 后禁止普通取消；daemon restart 不自动 respawn、不得 kill Unity。最终成功必须
重新观察同一 Project root identity 且 canonical version exact target，随后只提交一次 Project revision `+1` 和一个
`project.unity_version_migrated` Event；Unity exit status 本身不是成功 authority。

公开 Plan/Event/error 不包含 project/executable 完整路径、argv、PID、stdout/stderr 或 private recovery locator。受控本地技术
日志可以保留诊断所需的准确绝对路径，但不得改变 RPC、Event或普通错误 的脱敏合同。完整 DTO、phase、
permission 与稳定错误由 `m7-unity-project-version.proposal.schema.json`、[State1](../storage/state-v1.md)
和 M7 Unity ExecPlan 冻结。


## 29. M7 H2-A 兼容增加：Project package candidate evidence

项目所有者批准单个只读 `packages.queryProjectCandidates`，协商 capability
`packages.candidates.v1`；RPC major 仍为 1，复用原读权限。候选列表使用当前项目和来源快照。

候选 summary 新增 `description?`、`installedYanked?` 和必需的 `presentationState`（complete/partial/unobserved）；缺失撤回信息表示未知。provider 提供 `displayName?`、`name?`、`origin`、`sourceKind` 和 `displayOrder`，只返回可见来源。所有候选页必需返回 `presentationComplete`。summary 的可选 `requestedRange` 与 installed 均来自本次正常读取的项目清单。关键词/别名仅由 Core 搜索，不下发；完整仓库清单只供管理/筛选。Core 在普通首读直接读取项目文件，分页/筛选使用有界内存快照。请求的 `expectedContentRevision` 与响应 `snapshot.contentRevision` 都是项目内容修订。候选快照绑定项目内容、来源和设置证据，收藏或活动时间变化不使现有游标失效。规范形状见候选 Schema。
所有调用必须同时满足 `projects.read + repositories.read + packages.read + settings.read`
及既有 Principal / Project / source scope。此查询与后续 Package Plan 使用同一应用层。

请求有 summary / versions 两种视图；closed DTO、排序、选择集合和额度见
`m7-package-candidates.proposal.schema.json` 与已批准的
`../../docs/exec-plans/M7-package-candidate-evidence-stop-a.md`。历史 proposal 文件名保留。
Latest 在确认展示来源集合中按 Core precedence 选择，Project Latest 额外检查直接 Unity 条件；
只有明确较新的项目候选产生 update.target。依赖图及实际 Apply 可行性仍由原 Plan/Apply 验证。
版本和来源身份不可分离，同 source 同 precedence build 变体在分页前判歧义。

Summary 的 `bulkPackageIds` 请求返回同一候选快照上的批量动作与排除原因。空数组只查看全项目更新；传入 ID 同时计算所选包的安装、更新、移除及重新安装。该投影不分页，不与 `filter` 或 `packageIds` 同用。Core 生成精确版本和来源的计划意图；目标超过 256 项、目录证据不完整或选中项不符合条件时，相应动作没有可提交意图。排除明细最多返回 256 项，并给出其余项数量。实际变更仍通过既有批量 Plan/Apply。

候选查询使用正常读取的 Project 与已登记 source/Config 快照，本身不得网络访问、刷新可变源、下载、写业务状态或创建
Plan/Operation/Event。成功的本机仓库 list/get/packages 或项目候选读取可通知独立 Core 维护任务：先返回已有索引，后台合并通知并按5分钟时效刷新；关闭仓库跳过，失败尝试同样限频，手动刷新不受时效限制。维护任务沿用现有刷新用例、权限和 repository 事件，客户端重查取得新索引。无新增 RPC、权限或存储结构；不改变任何已返回页的快照，期间的源变化仍由既有过期检测拒绝。
无持久 snapshot/session/catalog revision。指纹和 cursor 绑定快照及查询，
每页重新鉴权；快照变化返回 `package_candidate_evidence_stale`，额度失败返回
`package_candidate_limit_exceeded`。其余权限、参数、项目/revision 错误复用已有 code。
请求最多 64 KiB、响应最多 1 MiB（实际编码且符合 envelope 后 RPC frame 边界），每页默认64/最大128，
显式 IDs 最多256，最多4096来源/100000相关版本；完整小页和 cursor 可替代超大页，禁止静默截断。

这是兼容增加：既有 repository lexical cursor、source selector、版本范围、来源优先级、resolver、
Plan/Apply DTO/结果/错误及 permissions 全部保留。候选 capability 缺失时 GUI 不自行推导 Latest。

摘要的 `providers` 只增加必要的完整来源归属证据（现有 source selector + sourceRevision，
最多4096、遵守已有响应字节上限），避免用获胜来源冒充完整来源集合或为来源筛选拉取全版本。
它包含确认可见的非获胜/未知来源，不受单行显式来源选择缩窄；不改变 resolver 来源策略。

候选摘要按 Core 的包 ID 顺序分页，并从同一快照返回可选的 `displayName` 和 `links`。
Core 优先选取可见来源中与已锁定版本完全一致的记录，否则按项目候选、一般候选选择名称。
已锁定包的链接仅取自精确版本，并按仓库列表顺序选择合格的仓库来源。无法确定来源时省略链接。未安装包使用所选候选的链接。
Core 校验 HTTP(S) 地址，去掉含凭据或无效的链接。

摘要请求可带 `view.filter`。Core 对 `search`（最多 256 个 Unicode 标量值）按包 ID、包显示名和可见来源的登记名称做不区分大小写的匹配，也可按 `status` 和 `source` 筛选。各条件同时生效。来源匹配覆盖完整的可见提供者，包括未被选中的提供者。`missing` 要求包未安装、没有可见提供者且 Core 明确返回无候选。Core 在分页前筛选，保留摘要原顺序。游标绑定筛选条件，快照标识仍与完整清单一致。

Package mutation 与候选查询的 source DTO 分别遵守各自冻结 Schema。P6
`m7-p6-package-closure.proposal.schema.json` 的 source selector 使用
`repositoryId`/`userPackageId`，reinstall selection 使用 `packageIds`，bulk intent 使用
`packageId`/`versionRange`/`includePrerelease`；kind 值不变。候选查询使用独立
`CandidateSource`，保持 `repository_id`/`user_package_id`，请求和响应均如此。
2026-10-31 项目所有者批准将 P6 Rust 序列化修正为其冻结 camelCase 合同；这是对当前实际
P6 snake_case wire 的直接替换，不接受旧字段或混合格式，不增加别名、capability 或 RPC major。

## 30. M7 H2-B：仓库列表文件交换

项目所有者批准在 RPC major 1 增加 `repositories.list-files.v1` 和 `repositories.list-import.v1`，
使用 `m7-repository-list.schema.json` 的独立公开 DTO。列表导入复用仓库登记事务和事件。

| Method | Params / Result | Access |
| --- | --- | --- |
| repositories.listImport.inspect | inspectListFileParams / inspectListFileResult | repositories.read |
| repositories.listImport.preview | previewListImportParams / previewListImportResult | repositories.read + repositories.manage |
| repositories.listImport.listPackages | listImportPackagesParams / listImportPackagesResult | repositories.read + repositories.manage |
| repositories.listImport.apply | importListFileParams / importListFileResult | repositories.read + repositories.manage |
| repositories.listImport.cancel | cancelListRegistrationParams / cancelListRegistrationResult | repositories.manage |
| repositories.previewListExport | previewListExportParams / previewListExportResult | repositories.read |
| repositories.exportListFile | exportListFileParams / exportListFileResult | 同用户原生客户端或 MCP + repositories.read / settings.read |

仓库清单导入供本机所有者与 MCP 调用身份使用。原生清单的准备、包页和提交还按现行设置权限检查配置。

旧兼容输入为最多 1 MiB、4096 个非空条目的 UTF-8 文本，接受可选 BOM、LF/CRLF、trim 与 `#` 行内注释。
普通 HTTP(S) URL 与 `vcc://vpm/addRepo?url=...` 可以成为 candidate。添加链接可通过 `headers[]`
为内层 HTTP(S) 仓库携带请求头，预览只显示是否配置认证。重复来源标为 duplicate，无效或不支持条目
保留行号和稳定原因。含 userinfo 或无法完整表达的认证项不降级为匿名 URL。不返回或记录原始无效行和认证秘密。
`repositories.listImport.inspect` 只读解析并返回文件精确
字节的 SHA-256 fingerprint，不登记、不下载。
确认文件清单后调用 `repositories.listImport.preview`。Core 复验文件指纹，在共享的 64 路下载额度内下载并解析仓库，
返回 `previewId` 和按原行号排列的逐项预览。预览不写登记、配置或凭据。条目状态为 `ready`、`update`、
`existing`、`failed` 或 `unprocessed`。每项可带仓库名、完整包数量、包名摘要和稳定错误码。单项最多返回
8 个包名。用 `repositories.listImport.listPackages` 提交 `previewId`、`line` 与从零开始的 `offset` 读取后续包名。
包页读取可能重新下载仓库以核对预览证据。原生客户端为包页设置 45 秒总读取时限，供排队和下载使用。
重试前次失败项时提交 `previousPreviewId` 和新键。若准备回包丢失，使用原请求和键在当前 Core 中恢复仍有效的预览。
预览有效期为 10 分钟，短期回执随同 Core 进程和有界记录收敛。Core 重启后重新准备。

再次确认后，以 `{previewId, idempotencyKey}` 调用 `repositories.listImport.apply`。Core 复核当前权限、文件指纹及本次导入相关证据，
只登记或更新预览中可写的条目。来源变化返回 `repository_list_changed`，预览无法再使用时返回 `repository_list_preview_expired`。
回执按原文件行号报告 `added`、`updated`、`existing`、`failed`、`unknown` 或 `unprocessed`，失败或未知项带有界错误码。
预览和写入结果均最多 4096 项，继续受 RPC 帧限制。重用同一确认键恢复丢失的写入回执。
`repositories.listImport.cancel` 按准备或写入阶段的键停止接纳新项。`stopped: true` 表示 Core 已记录停止，包括停止先于请求到达。

仅允许新建输出文件：已存在目标返回 repository_list_target_exists 并保持原文件；Core 数据和
已登记项目内目标拒绝。写入失败只清理本次创建且身份匹配的半成品，不删除其他文件；保存选择
取消不调用写 RPC。稳定错误另包括 repository_list_invalid、repository_list_target_invalid、
repository_list_io_error；普通错误与日志均不包含原始秘密。

仓库导出使用 `.alcomdrepositories`。`previewListExport` 和 `exportListFile` 接受可选
`includeIntrinsic: boolean`，默认 false。可选 `repositoryIds` 为非空、不重复的非空字符串数组，省略时选择范围内全部记录。显式选择必须全部属于当前范围，缺失或越界返回 `repository_list_changed`，空集合、空 ID 或重复返回 `repository_list_invalid`。预览与写入使用相同选择，指纹绑定范围、按当前顺序排列的显式 ID 及导出内容。先筛选，再按当前顺序保留同源首项。CLI 可重复传入 `--repository-id`，MCP 使用 `repository_ids`。
导出文件不存类别或提供者。预览指纹绑定范围与实际输出配置，无关索引刷新不使预览过期。
导出可能写出明文凭据。写入时提供 `destinationFile` 绝对路径、预览指纹、幂等键与 `confirm: true`。未确认返回 `confirmation_required`。同用户原生客户端与 MCP 复用仓库和设置读取权限及这项确认。格式参见 [存储库配置文件 v1](../formats/repository-configuration-v1.md)。
`repositories.listImport.inspect` 按内容识别，native 结果带 `format: native`，每项可带 `configuration`，
source 另支持 `{kind: local, path}`；认证仍仅预览 `credentialsConfigured`，不返回值。
native 导入按来源映射本机 ID 并恢复已有项，保留文件未包含的仓库，逐项结果新增 `updated`。
`repositories.listImport.preview` 的 `overwriteExisting` 默认 true。false 时只新增并将新来源追加，已有配置和认证保持。
VCC TXT 导入继续使用追加语义。
配置保存不宣称跨 SQLite/设置文件原子性，未完整保存返回
`repository_list_configuration_failed`，已生效项保留并要求核对后重新预览。

## M7 实现依据整改：创建版本与兼容语义（2026-11-05已批准）


包/锁依赖的普通范围与项目直接依赖范围分开；普通完整裸版本为exact，项目直接依赖单版本沿有据的minimum语义。unityRelease补充unity最低版本判断，Core候选与Plan一致；无unity时不施加此门槛。权限、来源、强摘要、Plan/Apply和启动exact匹配保持。

计划固定范围上下文、锁元数据和输出摘要。Apply 依据同一摘要校验项目清单，恢复沿用原计划。

## M7 单页业务日志（2026-11-06，所有者已批准实施）

范围和存储以`docs/exec-plans/M7-official-gui-extension-ui.md`的“单页业务操作日志”为准。这是向RPC v1新增只读方法和经能力协商的失效范围，不恢复diagnostics/activity接口。

- `logs.read` 由 `logs.read.v1` 协商，要求 `operations.read`，仅供查询。调用者可读本人记录。本机所有者还可读同账号、经核心验证的 MCP 扩展调用和相关任务的必要摘要。此投影隐藏具体客户端名、任务 ID、目标、明细、内部阶段和扩展报告的动作与步骤。MCP 不能读本机所有者记录。先确定可见内容再搜索、统计和分页。关联编号不赋予查询其他主体任务、取消或重提的权利。
- 每条记录含实际主体 `principalId` 和 `source`。来源为 `core_execution`、`core_observation` 或 `extension_report`。中断时无法确认外部作用的结果用 `unknown`，`request_cancel` 表达已请求取消。后续核实的事实另行追加。有关联的记录包含 `parentExecutionId` 和扩展快照 `extension`，其中含 ID、版本、包摘要、显示名及多语言名称，卸载后仍可读取。
- `filter.source` 与 `filter.extensionId` 可与其他条件组合。`filter.relatedExecutionId` 在可见记录中找到对应根执行，限定其关联历史，未命中返回空集。搜索同时匹配可见的扩展名称、扩展 ID、来源、实际主体和父执行编号。
- params：可选`beforeSequence`、`afterSequence`互斥，limit默认100、最大200；无位置读最近记录，before向旧、after向新。所有位置为非负JSON安全整数。
- 可选`filter`将`actor`、`outcome`、`type`和`search`组合为交集，由Core在游标范围内筛选后分页。`type`由Core根据操作与发起入口判定，分类为`read`、`write`、`passive`、`open`或`maintenance`。`search`最长256字符，忽略首尾空白和大小写，匹配已保存的发起入口、操作和步骤标识、状态、Core操作类型、执行 ID、目标名称和路径及详情。GUI本地化标签不参与搜索。
- result：`entries`始终sequence升序；`highWatermark`为同一数据库读取快照中该owner的最新日志sequence；`hasMore`及有剩余时的`nextSequence`支持内部续读。before的next为本批最小sequence，after的next为最大sequence；无位置按before处理。单条512KiB、帧4MiB，按完整条目编码大小控制批次，不截断或跳过剩余条目。
- `actors` 和 `extensionIds` 从当前可见范围或指定关联历史选取最近记录的各 256 个发起来源和扩展 ID，按二进制字序排列，独立于其他条件、游标和分页。`highWatermark` 也只统计该范围。精确筛选和搜索仍可检索全部可见历史。
- 每行保存稳定`action`/`step`、实际发生时的`outcome`、目标快照、真实必要详情，GUI负责标签本地化。sequence和entryId跨重启保持；不从RPC响应、事件投影或GUI提示生成日志。
- 包变更、项目复制、项目目录删除、Unity 迁移、扩展安装、更新及卸载计划在提交时，将当次预演的业务细节一并写入 `step: "planned"` 行的 `details`，并将计划 ID 用作该行的 `executionId`。成功生成仓库登记预览时，同类日志行记录预览 ID、仓库声明的 ID 和名称。
- 计划详情通过 `details` 字符串提供缩进后的 JSON 文本。详情最多 64 KiB UTF-8，超限处显示省略号，客户端应按文本展示。凭据、源 URL、身份令牌和内部校验证据不进入计划详情。路径仍受既有日志目标字段约束。日志内容沿用 `logs.read` 的权限、归属和查询范围。没有保存计划详情的既有行显示原有步骤。
- `actor` 记录发起来源。原生及 MCP 连接使用 `system.hello` 中的客户端名称生成 `Local IPC · <名称>` 或 `MCP · <名称>`。名称缺失或包含控制字符、路径、URL 或凭据分隔符，或者生成的名称超过 64 字节时，只记录连接类别。Core 自主触发时记录 `Core`。客户端名称只用于日志展示和筛选，任务执行及恢复沿用原发起来源，取消请求记录发出取消的来源。
- 既有`events.batch.invalidatedScopes`拟增加`operation-log`；由Store提交后的日志水位变化唤醒，共用订阅/ACK/取消和重连，不新增计时轮询或第二条页面通知连接。失效不包含日志正文、不授予读取权限。
- 页面无用户分页，自动按滚动范围续读；历史仍在Core，展示缓存有界。读取失败按现有错误响应处理，不能返回空成功；Core离线保留已读内容并明确过期/重试。

以下仅为预期数据形状，非实际运行记录：

```json
{
  "sequence": 4,
  "entryId": "11111111-1111-4111-8111-111111111111",
  "executionId": "22222222-2222-4222-8222-222222222222",
  "actor": "Local IPC · alcomd-gui",
  "occurredAtMs": 1793937603000,
  "action": "projects.register",
  "step": "read_manifest",
  "outcome": "failed",
  "target": {
    "kind": "project",
    "name": "项目A",
    "path": "C:\\ALCOMD-Test\\项目A\\Packages\\vpm-manifest.json"
  },
  "details": "Failed to read project manifest: C:\\ALCOMD-Test\\项目A\\Packages\\vpm-manifest.json\ncaused by: access denied (os error 5)"
}
```

owner仅为内部归属，不在条目中暴露；operationId仅关联已接受任务时存在。数据库不可用无法保证写历史，不能由前端补造。普通业务RPC错误不因此增加任意技术正文。

## 只读连接与 MCP 适配器

软件连接使用同账号 IPC。可选的 `connectionRole` 在受保护的端点内选择受限本机 MCP 调用者或只读传输报告角色。`clients.connections.list` 在 `clients.connections.v1` 返回当前原生连接。MCP 运行时和传输快照单独展示实际活动。显示名称不参与授权。HTTP 与 HTTPS 每次请求还需验证同账号通道发放的监听期凭据。见[直连合同](../../docs/exec-plans/direct-connections.md)。

## 在线来源

[单扩展来源](../extensions/source-v1.md)同时用于安装和手动更新。预览不会运行程序。来源信息来自冻结索引和验证过的归档，详情查询不依赖网络。

更新计划的 `updateReview` 绑定原安装版本记录。它给出前一版本、来源、运行模式、新旧作者联系方式与发生变化的页面、CLI、MCP、仓库 URL 和模板键。仓库改源时显示受影响的旧、新地址。模板按键和归档摘要比较，同名内容变化也会列出。确认和稍后恢复查看同一冻结快照。缺少 previousSource 表示原包来自本地文件。

程序独立工作使用[后端协议](../extensions/native-protocol-v1.md)的 task.start 登记为 `extensions.invoke` 任务。使用 operations.get、operations.list、operations.cancel 查询或请求取消。上报比例、计数和子任务的显示遵循[任务整体进度](#任务整体进度)。扩展完成报告使用 extension_report。进程中断后由 Core 确认的未知外部效果使用 core_observation 与 write_outcome_unknown。

## M8 directory subscriptions and transport observations

The approved additive contracts are [tools-list invalidation](m8-mcp-notifications-v1.md)
and [transient adapter reports](m8-mcp-transport-v1.md). Existing catalogue responses
now include a required catalogFingerprint. Observer hello is an explicit restricted
protected-local-IPC role; it is never local-owner or a business MCP Principal.
Transport reads use separate negotiated capabilities and existing/approved group
permissions. Config1 and existing business tool/identity contracts are unchanged.

## M8 installed package inventory and template editing

[Project assets Schema](m8-project-assets-v1.schema.json) describes the three shared IPC
methods. Negotiate `packages.project-inventory.v1` for `packages.getProjectInventory` and
`project-templates.edit.v1` for `projectTemplates.get` and `projectTemplates.edit`.

Inventory compares the registered project's direct VPM declarations and lock with verified
local package manifests. The response distinguishes missing files, differing versions, and
incomplete evidence. It reports observations and performs no resolution or project writes.
The inventory requires `projects.read` and `packages.read`. Template detail uses
`projects.create` and returns declared dependencies plus attachment names.

Read pages default to 50, with at most 200 items. A continuation binds the caller, resource
and evidence snapshot. Invalidated snapshots return `package_candidate_evidence_stale`.

Editing requires `projects.manage`, an explicit confirmation, the current template revision
and an idempotency key. Core rejects built-in template changes and validates attachment
inputs before acceptance. Attachment destinations are relative to the archive, under
`Assets/`. Core freezes the edited archive and uses the existing template save Operation.
An unknown acceptance outcome can be recovered by explicitly resubmitting the original
request with its original key. The Operation belongs to the caller. The template keeps its
existing owner.

## M10 native SDK

The public desktop contract records each method's capability alternatives, operation
semantics, wire schemas and error profiles. Both SDKs send these requests through the
same per-user native IPC used by the official GUI. Clients establish RPC v1 with
`system.hello` and can use the negotiated capabilities to check which versioned methods
the active Core supports. [Native method catalogue](native-sdk-v1.methods.json)

The catalogue lists the request-level codes and the code for an unmet capability.
Each method references the stable error families of its dispatcher. Some codes
require a particular request variant or resource state. Async failures after Core
accepts a task are reported through the operation result and event contracts.

Ordinary calls are sequential per connection. `events.subscribe` takes over a separate
connection for the live stream. Interrupted writes are resolved by inspecting Core
state or explicitly recovering with the original idempotency key and payload.
TypeScript rejects numeric values outside its safe integer range while the native
wire retains its existing integer types.

## 客户端目录与原生连接

`clients.connections.list` 返回当前原生连接。连接 ID 只用于观察，客户端名称可缺省。关闭连接后从列表移除。[连接 Schema](client-registry-v1.schema.json)

`clients.catalog.list` 使用 `clients.catalog.v1`，供本机所有者查询 Core 记录的客户端目录。可选 `kind` 取 `native` 或 `ai`，缺省时返回两类。每类按声明的显示名称归并，返回传输方式、当前状态和连接数。缺少安装声明时，Core 从首次成功的具名握手补登记。已登记的离线客户端保持在目录中，未命名的活动连接可暂时归并展示。结果最多 4096 条，显示名称最长 128 个 UTF-8 字节。部分结果使用 `coverageIncomplete` 标明。

同一能力提供 `clients.catalog.declare`。本机软件和安装器在原生连接中用 `system.hello` 声明名称，再传入 `installed: true` 或 `installed: false` 报告自身的安装或卸载。重复声明目标状态时语义相同，`registered` 返回声明后目录中的登记状态。卸载声明移除该客户端的展示记录，后续新连接可以再次登记。目录只用于展示，连接仍沿用现有本机 IPC 规则。[目录 Schema](client-catalog-v1.schema.json)

## 账户资料导入

`import.preview` 读取绝对目录 `sourceRoot` 中 `source` 指定来源的 `category` 类别。返回分类摘要和 `planDigest`，不返回源数据或凭据。`import.apply` 还要求同一次预览的 64 位小写十六进制 `planDigest`。Core 先校验分类权限，再重新读取所选内容、目录身份并复核摘要。非法选择或摘要不符返回 `invalid_request`，不执行合并。成功返回 `planDigest` 和 `merged`。各步骤沿用原权限、错误和幂等行为，失败不撤销已成功步骤，重试时先重新预览。见 [Schema](import-v1.schema.json) 和 [来源类别](../../migrations/v3/README.md)。

## 产品更新

[更新合同](product-update-v1.schema.json)对 GUI、CLI、MCP 和 SDK 一致。所有请求要求 `settings.read`，除查询外还要求 `settings.manage`。Core 只接受当前安装的已验证更新，客户端不能传入路径、更新源、命令行或资产。

| 方法 | 参数 | 行为 |
|---|---|---|
| `productUpdate.status` | `{}` | 查询共享状态，不启动检查 |
| `productUpdate.check` | `{}` | 启动检查，等待 `available` 或 `current` |
| `productUpdate.download` | `{version}` | 仅下载已检查的版本，等待 `ready` |
| `productUpdate.cancel` | `{}` | 取消检查或下载，返回 `idle` |
| `productUpdate.install` | `{version, confirm: true}` | 仅交接确认过的就绪版本，等待 `installerOpen` 或 `restarting` |

动作返回当下状态，受理不代表安装成功。通过 `productUpdate.status` 轮询。请求结构错误或未确认返回 `invalid_request`，版本或阶段冲突返回 `revision_conflict`。后台失败进入 `failed`，AppImage 或 DEB 上次交接失败可见 `installFailed`。检查和下载在发起端断开后继续。可用和就绪状态在 Core 内存中保留 15 分钟，Core 重启或到期后重新检查。

| 初始 `state` | 更新途径 |
| --- | --- |
| `idle` | Inno EXE 或 AppImage 可发起 `check`。 |
| `windowsInstaller` | MSI 可发起 `check`。Core 只选当前安装格式，下载并验证完整 MSI。确认版本后由 Windows Installer 在原范围和原目录升级。 |
| `microsoftStore` | 交给 Microsoft Store 更新。 |
| `debianPackage` | 可发起 `check`。Core 下载并验签同渠道 DEB。确认后退出，由系统请求管理员授权，再复验并交给 APT 升级。 |
| `macosBundle` | 官方 GUI 可在 Core 受理检查后打开 Sparkle。也可从新版 DMG 整包替换应用。 |
| `unsupported` | 隔离数据目录、开发环境或未识别的安装。 |

`microsoftStore`、`macosBundle` 和 `unsupported` 不会启动 Core 下载或安装任务，收到后停止轮询。客户端不得将它们解释为已是最新版本。EXE 与 MSI 的 `ready.installer` 为 `true`，`installerOpen` 表示已交给安装程序。安装程序退出且原会话仍在时，可对同一就绪版本重新确认。AppImage 和 DEB 的 `ready.installer` 为 `false`，确认后客户端应配合退出。所有入口均不得仅凭交接结果报告安装成功。
