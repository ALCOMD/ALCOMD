# MCP loopback HTTP v1

回环 HTTP 与 HTTPS 使用同一无会话 MCP 协议与工具调度。TLS 仅用于验证服务端。[直连合同](../../docs/exec-plans/direct-connections.md)。

- `alcomd-mcp serve --port <u16>`，默认0，只绑定`127.0.0.1`；stderr给实际`/mcp` URL，stdout空。仅HTTP/1.1 POST，无重定向、代理、IPv6或持久网络配置。
- `alcomd-mcp serve-https --port <PORT> --tls-cert <CERT> --tls-key <KEY>` 使用同一请求处理流程。证书使用 DER，私钥使用 DER PKCS#8。客户端按其 TLS 信任规则校验 `localhost` 服务端证书。
- 客户端不提交连接凭据。每个业务调用使用受限本机 MCP 角色，每个请求可使用独立 Core 连接。
- Host精确匹配实际IP:port，歧义/冲突400，不允许的authority403。拒绝所有存在的Origin，无CORS；query、旧session/replay头400。其他路径404，非POST405/Allow: POST。
- 两个协议版本均无 HTTP session。`2026-07-28` 请求使用规定的逐请求 metadata，方法、版本及名称由 SDK 核对头和正文。支持 `server/discover`、`tools/list`、`tools/call` 和 `subscriptions/listen`。
- `2025-06-18` 通过同一 `/mcp` 完成 `initialize`。后续 POST 以 `MCP-Protocol-Version: 2025-06-18` 标识版本，可发送 `notifications/initialized`、`ping`、`tools/list` 和 `tools/call`。`notifications/initialized` 返回空的 HTTP 202。工具结果使用 JSON。客户端可通过新 TCP 连接继续调用。
- 两个版本共用 Core 工具目录和调用语义。HTTP 拒绝独立的 `notifications/cancelled`、批量请求或客户端响应。Tasks 和 MRTR 保持不支持。
- 请求头16KiB/32字段，body4MiB流式上限，非identity压缩415；32 TCP/16活跃请求或流，无无界等待队列。头/空闲10秒，body15秒，Core连接/处理60秒，输出10秒；响应预算4MiB，保留3MiB工具数据预算。
- 订阅只接受 `toolsListChanged`。建立和首次确认限 10 秒，流自身限 10 分钟，最后一秒用于发送协议终态。15 秒 SSE 心跳，连续写阻塞限 10 秒。每适配器最多 4 条订阅，所有流与普通请求共享 16 槽上限。关闭流释放对应槽位。
- Accept406、媒体415、body413、头431、读超时408、请求饱和429、业务前Core不可用503。协议错误沿冻结SDK映射；合法工具业务错误仍可HTTP200/isError。SDK原始动态错误不得反射到普通响应。
- 连接关闭、SSE 关闭、截止和停机只取消协议交换，已接受的任务由 Core 继续执行。收不到可信写入回包时报告 `write_outcome_unknown`。调用方可显式提交原工具、参数和幂等键找回原结果，适配器不自动重发。Core 已返回的业务结果继续使用对应错误码。
- 仅请求级SSE及终态JSON，无SSE retry/replay。Cache-Control: no-store；现有tools/list保持ttl0/private。不记录原始 header/body 或秘密，错误有界，内部异常使用opaque diagnostic_id。

验证覆盖真实 Core 上的 HTTP 和 HTTPS，含只读连接观测与业务恢复。
