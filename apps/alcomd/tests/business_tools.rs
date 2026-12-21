//! Real frozen SDK -> STDIO executable or loopback HTTP -> Core -> project transaction.
use alcomd_client::{AlcomdClient, ClientConfig};
use alcomd_platform::{DataConfig, IpcConfig};
use alcomd_protocol::*;
use connection_fixture::CoreConfiguration;
use rmcp::{
    ClientLifecycleMode, ClientServiceExt, RoleClient, ServiceError,
    model::{CallToolRequestParams, CallToolResponse, CallToolResult, ProtocolVersion},
    service::RunningService,
    transport::TokioChildProcess,
};
use serde_json::{Value, json};
use std::{path::Path, time::Duration};
type Sdk = RunningService<RoleClient, ()>;
static REAL_CORE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

// The Windows test Core uses the real per-user pipe. Keep its exclusive guard
// until all runtime tasks and their pipe handles have been dropped, even when
// an assertion unwinds the test.
macro_rules! real_core_test {
    ($(#[$attribute:meta])* async fn $name:ident() $body:block) => {
        #[test]
        $(#[$attribute])*
        fn $name() {
            let _endpoint = $crate::REAL_CORE_LOCK
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let runtime = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(4)
                .enable_all()
                .build()
                .expect("start isolated Core test runtime");
            runtime.block_on(async $body);
        }
    };
}

#[path = "support/connection_fixture.rs"]
mod connection_fixture;
#[path = "support/extension_tools_flow.rs"]
mod extension_tools_flow;
#[path = "support/package_catalog_flow.rs"]
mod package_catalog_flow;
#[path = "support/project_assets_flow.rs"]
mod project_assets_flow;
#[path = "support/project_catalog_parity.rs"]
mod project_catalog_parity;
#[path = "support/project_workflows_flow.rs"]
mod project_workflows_flow;

#[path = "support/extension_sources_flow.rs"]
mod extension_sources_flow;

#[path = "support/direct_https.rs"]
mod direct_https;
#[path = "support/direct_https_tools.rs"]
mod direct_https_tools;
#[path = "support/initialize_lifecycle.rs"]
mod initialize_lifecycle;
#[path = "support/log_actor_transport.rs"]
mod log_actor_transport;

#[path = "support/subscriptions_transport_flow.rs"]
mod subscriptions_transport_flow;

async fn authorization(url: &str) -> hyper::header::HeaderValue {
    let port = url
        .parse::<hyper::Uri>()
        .expect("test adapter URL")
        .port_u16()
        .expect("test adapter port");
    alcomd::loopback_authorization(port)
        .await
        .expect("private same-account credential channel")
}

async fn loopback_client(url: &str) -> reqwest::ClientBuilder {
    let mut headers = hyper::HeaderMap::new();
    headers.insert(hyper::header::AUTHORIZATION, authorization(url).await);
    reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .default_headers(headers)
}

struct HttpFixture {
    url: String,
    stop: Option<tokio::sync::oneshot::Sender<()>>,
    task: tokio::task::JoinHandle<std::io::Result<()>>,
}
impl HttpFixture {
    async fn start(core: &CoreConfiguration) -> Self {
        let server = alcomd::HttpServer::bind(0, core.client.clone())
            .await
            .expect("owned HTTP listener");
        let url = format!(
            "http://{}/mcp",
            server.local_addr().expect("loopback address")
        );
        let (stop, stopped) = tokio::sync::oneshot::channel();
        Self {
            url,
            stop: Some(stop),
            task: tokio::spawn(server.run_until(async {
                let _ = stopped.await;
            })),
        }
    }
    async fn finish(mut self) {
        self.stop
            .take()
            .expect("HTTP stop sender")
            .send(())
            .expect("normal HTTP shutdown");
        tokio::time::timeout(Duration::from_secs(6), &mut self.task)
            .await
            .expect("HTTP shutdown deadline")
            .expect("HTTP join")
            .expect("HTTP stop");
    }
}
impl Drop for HttpFixture {
    fn drop(&mut self) {
        self.task.abort();
    }
}

// A test-only TCP fault injector: after durable acceptance, deliver only a
// genuine HTTP response prefix to the actual SDK, then close both directions.
struct HttpResponseFault {
    armed: std::sync::Arc<std::sync::atomic::AtomicBool>,
    task: tokio::task::JoinHandle<()>,
}
impl Drop for HttpResponseFault {
    fn drop(&mut self) {
        self.task.abort();
    }
}
impl HttpResponseFault {
    async fn start(target: &str) -> (Sdk, Self) {
        use rmcp::transport::{
            StreamableHttpClientTransport,
            streamable_http_client::StreamableHttpClientTransportConfig,
        };
        use std::sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        };
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
            .await
            .expect("owned response fault listener");
        let url = format!(
            "http://{}/mcp",
            listener.local_addr().expect("fault address")
        );
        let authority = target
            .strip_prefix("http://")
            .and_then(|v| v.strip_suffix("/mcp"))
            .expect("real HTTP authority")
            .to_owned();
        let upstream = authority.clone();
        let armed = Arc::new(AtomicBool::new(false));
        let fault = Arc::clone(&armed);
        let task = tokio::spawn(async move {
            let mut connections = tokio::task::JoinSet::new();
            loop {
                tokio::select! {
                    accepted=listener.accept()=>{
                        let (client,_)=accepted.expect("fault client socket");
                        let upstream=upstream.clone();let fault=Arc::clone(&fault);
                        connections.spawn(async move {
                            let server=tokio::net::TcpStream::connect(upstream).await.expect("real server connection");
                            let (mut from_client,mut to_client)=client.into_split();
                            let (mut from_server,mut to_server)=server.into_split();
                            let outbound=tokio::io::copy(&mut from_client,&mut to_server);
                            let inbound=async {
                                let mut bytes=[0u8;8192];
                                loop {
                                    let count=from_server.read(&mut bytes).await?;
                                    if count==0 {return Ok::<(),std::io::Error>(());}
                                    if fault.swap(false,Ordering::SeqCst) {
                                        to_client.write_all(&bytes[..count.min(16)]).await?;
                                        to_client.shutdown().await?;
                                        return Ok(());
                                    }
                                    to_client.write_all(&bytes[..count]).await?;
                                }
                            };
                            tokio::select! { _=outbound=>{}, _=inbound=>{} }
                        });
                    },
                    _=connections.join_next(),if !connections.is_empty()=>{},
                }
            }
        });
        let headers = std::collections::HashMap::from([(
            hyper::header::HOST,
            authority.parse().expect("real host"),
        )]);
        let transport = StreamableHttpClientTransport::with_client(
            loopback_client(target)
                .await
                .build()
                .expect("fault SDK client"),
            StreamableHttpClientTransportConfig::with_uri(url).custom_headers(headers),
        );
        let sdk = ()
            .serve_with_lifecycle(
                transport,
                ClientLifecycleMode::Discover {
                    preferred_versions: vec![ProtocolVersion::V_2026_07_28],
                },
            )
            .await
            .expect("real SDK Discover through transparent fault connection");
        (sdk, Self { armed, task })
    }
}

async fn sdk(url: Option<&str>, core: &CoreConfiguration) -> Sdk {
    if let Some(url) = url {
        use rmcp::transport::{
            StreamableHttpClientTransport,
            streamable_http_client::StreamableHttpClientTransportConfig,
        };
        let transport = StreamableHttpClientTransport::with_client(
            loopback_client(url)
                .await
                .build()
                .expect("local HTTP client"),
            StreamableHttpClientTransportConfig::with_uri(url.to_owned()),
        );
        return ()
            .serve_with_lifecycle(
                transport,
                ClientLifecycleMode::Discover {
                    preferred_versions: vec![ProtocolVersion::V_2026_07_28],
                },
            )
            .await
            .expect("actual frozen SDK HTTP Discover");
    }
    stdio_sdk(|command| core.configure_stdio(command)).await
}

async fn stdio_sdk(configure: impl FnOnce(&mut tokio::process::Command)) -> Sdk {
    let mut command = tokio::process::Command::new(env!("CARGO_BIN_EXE_alcomd"));
    command
        .args(["mcp", "stdio", "--no-start-daemon"])
        .kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(0x08000000);
    configure(&mut command);
    let transport = TokioChildProcess::new(command).expect("owned MCP STDIO process");
    ().serve_with_lifecycle(
        transport,
        ClientLifecycleMode::Discover {
            preferred_versions: vec![ProtocolVersion::V_2026_07_28],
        },
    )
    .await
    .expect("real SDK Discover, no legacy fallback")
}
async fn stop(client: Sdk) {
    tokio::time::timeout(Duration::from_secs(10), client.cancel())
        .await
        .expect("SDK close deadline")
        .expect("SDK close");
}

// One real keep-alive TCP stream reuses JSON-RPC IDs without a session.
async fn http_shared_identity_and_admission(
    url: &str,
    project_id: &str,
    expected_projects: &[&str],
    operation_id: &str,
) {
    use http_body_util::{BodyExt, Full};
    use hyper::{Request, body::Bytes};
    use hyper_util::rt::TokioIo;
    let authority = url
        .strip_prefix("http://")
        .and_then(|v| v.strip_suffix("/mcp"))
        .expect("local URL");
    let stream = tokio::net::TcpStream::connect(authority)
        .await
        .expect("owned TCP stream");
    let (mut sender, connection) = hyper::client::conn::http1::handshake(TokioIo::new(stream))
        .await
        .expect("HTTP/1 connection");
    let connection = tokio::spawn(connection);
    let request = json!({"jsonrpc":"2.0","id":7,"method":"tools/call","params":{
        "name":"alcomd_list_projects","arguments":{},"_meta":{
            "io.modelcontextprotocol/protocolVersion":"2026-07-28",
            "io.modelcontextprotocol/clientCapabilities":{}}}});
    let operation_request = json!({"jsonrpc":"2.0","id":7,"method":"tools/call","params":{
        "name":"alcomd_list_operations","arguments":{},"_meta":{
            "io.modelcontextprotocol/protocolVersion":"2026-07-28",
            "io.modelcontextprotocol/clientCapabilities":{}}}});
    let auth = authorization(url).await;
    for _ in 0..3 {
        let request = Request::builder()
            .method("POST")
            .uri("/mcp")
            .header("Host", authority)
            .header("Authorization", auth.clone())
            .header("Content-Type", "application/json")
            .header("Accept", "application/json,text/event-stream")
            .header("MCP-Protocol-Version", "2026-07-28")
            .header("Mcp-Method", "tools/call")
            .header("Mcp-Name", "alcomd_list_operations")
            .body(Full::new(Bytes::from(
                serde_json::to_vec(&operation_request).expect("request JSON"),
            )))
            .expect("HTTP request");
        sender.ready().await.expect("same TCP connection ready");
        let response = sender
            .send_request(request)
            .await
            .expect("same TCP request");
        assert_eq!(response.status(), 200);
        assert!(!response.headers().contains_key("mcp-session-id"));
        assert_eq!(response.headers()["cache-control"], "no-store");
        let bytes = tokio::time::timeout(Duration::from_secs(10), response.into_body().collect())
            .await
            .expect("SSE deadline")
            .expect("complete response")
            .to_bytes();
        let text = std::str::from_utf8(&bytes).expect("UTF-8 response");
        let value = http_rpc_result(text);
        assert_eq!(value["id"], 7);
        let operations = value["result"]["structuredContent"]["data"]["operations"]
            .as_array()
            .expect("operations for the local MCP caller");
        assert!(
            operations
                .iter()
                .any(|operation| operation["operation_id"] == operation_id)
        );
    }
    drop(sender);
    connection
        .await
        .expect("HTTP connection join")
        .expect("normal TCP close");

    let client = loopback_client(url)
        .await
        .build()
        .expect("HTTP test client");
    for (body, method, name, version, status, code) in [
        (
            json!({"jsonrpc":"2.0","id":7,"method":"tools/list","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{}}}}),
            "tools/call",
            None,
            "2026-07-28",
            400,
            -32020,
        ),
        (
            request.clone(),
            "tools/call",
            Some("alcomd_get_project"),
            "2026-07-28",
            400,
            -32020,
        ),
        (
            request.clone(),
            "tools/call",
            Some("alcomd_list_projects"),
            "2025-11-25",
            400,
            -32020,
        ),
        (
            request.clone(),
            "tools/call",
            Some("alcomd_list_projects"),
            "2025-06-18",
            400,
            -32020,
        ),
        (
            json!({"jsonrpc":"2.0","id":7,"method":"tools/list","params":{}}),
            "tools/list",
            None,
            "2026-07-28",
            400,
            -32602,
        ),
        (
            json!({"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":7}}),
            "notifications/cancelled",
            None,
            "2026-07-28",
            400,
            -32600,
        ),
        (json!([]), "tools/list", None, "2026-07-28", 400, -32600),
        (
            json!({"jsonrpc":"2.0","id":7,"result":{}}),
            "tools/list",
            None,
            "2026-07-28",
            400,
            -32600,
        ),
        (
            json!({"jsonrpc":"2.0","id":7,"method":"initialize","params":{}}),
            "initialize",
            None,
            "2026-07-28",
            400,
            -32602,
        ),
        (
            json!({"jsonrpc":"2.0","id":7,"method":"initialize","params":{
                "protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"fixture","version":"1"}
            }}),
            "initialize",
            None,
            "2026-07-28",
            400,
            -32020,
        ),
        (
            json!({"jsonrpc":"2.0","id":7,"method":"ping","params":{}}),
            "ping",
            None,
            "2026-07-28",
            404,
            -32601,
        ),
    ] {
        let mut request = client
            .post(url)
            .header("Accept", "application/json,text/event-stream")
            .header("MCP-Protocol-Version", version)
            .header("Mcp-Method", method)
            .json(&body);
        if let Some(name) = name {
            request = request.header("Mcp-Name", name);
        }
        let response = request.send().await.expect("HTTP negative response");
        assert_eq!(
            response.status().as_u16(),
            status,
            "boundary {method}/{version}"
        );
        let text = response.text().await.expect("bounded JSON error");
        assert_eq!(
            serde_json::from_str::<Value>(&text).expect("JSON error")["error"]["code"],
            code
        );
    }
    // Reuse an ID concurrently across separate HTTP exchanges.
    let post = || {
        client
            .post(url)
            .header("Accept", "application/json,text/event-stream")
            .header("MCP-Protocol-Version", "2026-07-28")
            .header("Mcp-Method", "tools/call")
            .header("Mcp-Name", "alcomd_list_projects")
            .json(&request)
            .send()
    };
    let (first, second) = tokio::join!(post(), post());
    let first = first
        .expect("concurrent A")
        .text()
        .await
        .expect("A response");
    let second = second
        .expect("concurrent B")
        .text()
        .await
        .expect("B response");
    assert!(first.contains(project_id) && !first.contains("permission_denied"));
    assert!(second.contains(project_id) && !second.contains("permission_denied"));
    for id in expected_projects {
        assert!(first.contains(id) && second.contains(id));
    }
    for (encoded, status, code) in [
        (
            "=?base64?YWxjb21kX2xpc3RfcHJvamVjdHM=?=".to_owned(),
            200,
            None,
        ),
        ("=?base64?%%%?=".to_owned(), 400, Some(-32020)),
        (
            format!("=?base64?{}eA==?=", "eHh4".repeat(1365)),
            400,
            Some(-32020),
        ),
    ] {
        let response = client
            .post(url)
            .header("Accept", "application/json,text/event-stream")
            .header("MCP-Protocol-Version", "2026-07-28")
            .header("Mcp-Method", "tools/call")
            .header("Mcp-Name", encoded)
            .json(&request)
            .send()
            .await
            .expect("Base64 HTTP header response");
        assert_eq!(response.status().as_u16(), status);
        let text = response.text().await.expect("header response body");
        assert!(!text.contains(&"x".repeat(100)));
        if let Some(code) = code {
            assert_eq!(
                serde_json::from_str::<Value>(&text).expect("bounded error")["error"]["code"],
                code
            );
        } else {
            assert!(text.contains(project_id));
        }
    }
    let mut unsupported = request.clone();
    unsupported["params"]["_meta"]["io.modelcontextprotocol/protocolVersion"] = json!("2027-01-01");
    let response = client
        .post(url)
        .header("Accept", "application/json,text/event-stream")
        .header("MCP-Protocol-Version", "2027-01-01")
        .header("Mcp-Method", "tools/call")
        .header("Mcp-Name", "alcomd_list_projects")
        .json(&unsupported)
        .send()
        .await
        .expect("unsupported future version");
    assert_eq!(response.status(), 400);
    assert_eq!(
        response.json::<Value>().await.expect("protocol error")["error"]["code"],
        -32022
    );
    http_request_limits(url).await;
}

fn http_rpc_result(text: &str) -> Value {
    serde_json::from_str(text).unwrap_or_else(|_| {
        let data = text.lines().find_map(|line| line.strip_prefix("data:"));
        serde_json::from_str(data.expect("SSE data").trim()).expect("SSE JSON")
    })
}

async fn http_request_limits(url: &str) {
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
    let authority = url
        .strip_prefix("http://")
        .and_then(|v| v.strip_suffix("/mcp"))
        .expect("local authority");
    let header = authorization(url).await;
    let auth = header.to_str().expect("valid credential header");
    let mut held = Vec::new();
    // 100 Continue is emitted only when the admitted request polls its body,
    // after the request semaphore has been acquired.
    for _ in 0..16 {
        let mut stream = BufReader::new(
            tokio::net::TcpStream::connect(authority)
                .await
                .expect("held upload"),
        );
        stream.get_mut().write_all(format!("POST /mcp HTTP/1.1\r\nHost: {authority}\r\nAuthorization: {auth}\r\nContent-Type: application/json\r\nAccept: application/json,text/event-stream\r\nContent-Length: 1\r\nExpect: 100-continue\r\n\r\n").as_bytes()).await.expect("held headers");
        let mut first = String::new();
        tokio::time::timeout(Duration::from_secs(5), stream.read_line(&mut first))
            .await
            .expect("admission deadline")
            .expect("100 response");
        assert_eq!(first, "HTTP/1.1 100 Continue\r\n");
        first.clear();
        stream.read_line(&mut first).await.expect("100 header end");
        assert_eq!(first, "\r\n");
        held.push(stream);
    }
    let client = loopback_client(url).await.build().expect("limit client");
    let response = client
        .post(url)
        .header("Accept", "application/json,text/event-stream")
        .header("Content-Type", "application/json")
        .body("{}")
        .send()
        .await
        .expect("saturation response");
    assert_eq!(response.status(), 429);
    assert_eq!(response.headers()["retry-after"], "1");
    drop(held);
    // Await cleanup of our disconnected uploads without starting any writes.
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let response = client
                .post(url)
                .header("Accept", "application/json,text/event-stream")
                .header("Content-Type", "application/json")
                .body("{}")
                .send()
                .await
                .expect("released request");
            if response.status() != 429 {
                assert_eq!(response.status(), 400);
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("disconnect releases request quota");

    let mut stream = BufReader::new(
        tokio::net::TcpStream::connect(authority)
            .await
            .expect("chunked upload"),
    );
    stream.get_mut().write_all(format!("POST /mcp HTTP/1.1\r\nHost: {authority}\r\nAuthorization: {auth}\r\nContent-Type: application/json\r\nAccept: application/json,text/event-stream\r\nTransfer-Encoding: chunked\r\nExpect: 100-continue\r\nConnection: close\r\n\r\n").as_bytes()).await.expect("chunk headers");
    let mut first = String::new();
    stream.read_line(&mut first).await.expect("chunk admission");
    assert_eq!(first, "HTTP/1.1 100 Continue\r\n");
    first.clear();
    stream.read_line(&mut first).await.expect("100 end");
    let mut chunk = b"10000\r\n".to_vec();
    chunk.extend(vec![b' '; 65536]);
    chunk.extend_from_slice(b"\r\n");
    for _ in 0..64 {
        stream
            .get_mut()
            .write_all(&chunk)
            .await
            .expect("within-limit chunk");
    }
    stream
        .get_mut()
        .write_all(b"1\r\nx\r\n0\r\n\r\n")
        .await
        .expect("one byte over limit");
    let mut response = String::new();
    tokio::time::timeout(Duration::from_secs(5), stream.read_to_string(&mut response))
        .await
        .expect("413 deadline")
        .expect("413 response");
    assert!(
        response.starts_with("HTTP/1.1 413"),
        "chunked cannot bypass cumulative limit"
    );

    let exact = json!({"jsonrpc":"2.0","id":19,"method":"tools/list","params":{"_meta":{
        "io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{}}}}).to_string();
    let request = client
        .post(url)
        .header("Accept", "application/json,text/event-stream")
        .header("Content-Type", "application/json")
        .header("MCP-Protocol-Version", "2026-07-28")
        .header("Mcp-Method", "tools/list");
    let baseline = request
        .try_clone()
        .expect("clone request headers")
        .body(exact.clone())
        .send()
        .await
        .expect("ordinary catalog request");
    assert_eq!(baseline.status(), 200);
    let baseline = http_rpc_result(&baseline.text().await.expect("ordinary catalog response"));
    let mut exact = exact.into_bytes();
    exact.resize(4 * 1024 * 1024, b' ');
    let response = request
        .body(exact)
        .send()
        .await
        .expect("exact maximum request");
    assert_eq!(response.status(), 200, "4 MiB valid JSON remains accepted");
    let page = http_rpc_result(&response.text().await.expect("maximum request response"));
    assert_eq!(page["id"], 19);
    let tools = page["result"]["tools"]
        .as_array()
        .expect("tool catalog page");
    assert!(!tools.is_empty());
    assert_eq!(page["result"]["tools"], baseline["result"]["tools"]);

    let mut slow = BufReader::new(
        tokio::net::TcpStream::connect(authority)
            .await
            .expect("slow body connection"),
    );
    slow.get_mut().write_all(format!("POST /mcp HTTP/1.1\r\nHost: {authority}\r\nAuthorization: {auth}\r\nContent-Type: application/json\r\nAccept: application/json,text/event-stream\r\nContent-Length: 1\r\nExpect: 100-continue\r\nConnection: close\r\n\r\n").as_bytes()).await.expect("slow body headers");
    let mut first = String::new();
    slow.read_line(&mut first)
        .await
        .expect("admitted slow body");
    assert_eq!(first, "HTTP/1.1 100 Continue\r\n");
    first.clear();
    slow.read_line(&mut first).await.expect("100 end");
    let mut response = String::new();
    tokio::time::timeout(Duration::from_secs(17), slow.read_to_string(&mut response))
        .await
        .expect("15 second body deadline")
        .expect("408 response");
    assert!(response.starts_with("HTTP/1.1 408"));
}

async fn call(
    client: &Sdk,
    trace: &mut Vec<Value>,
    name: &str,
    args: Value,
) -> Result<CallToolResult, ServiceError> {
    let params = CallToolRequestParams::new(format!("alcomd_{name}"))
        .with_arguments(args.as_object().expect("tool args").clone());
    let response = tokio::time::timeout(Duration::from_secs(30), client.call_tool_once(params))
        .await
        .expect("tool response deadline");
    match response {
        Ok(CallToolResponse::Complete(result)) => {
            trace.push(json!({"name":format!("alcomd_{name}"),"arguments":args,"result":result}));
            Ok(result)
        }
        Ok(_) => panic!("no Tasks or MRTR in this toolset"),
        Err(error) => {
            trace.push(
                json!({"name":format!("alcomd_{name}"),"arguments":args,"protocol_error":true}),
            );
            Err(error)
        }
    }
}
fn data(result: CallToolResult) -> Value {
    assert_ne!(result.is_error, Some(true), "business success required");
    result.structured_content.expect("structured data")["data"].clone()
}
fn error(result: CallToolResult, code: &str) {
    assert_eq!(result.is_error, Some(true));
    assert_eq!(
        result.structured_content.expect("structured error")["error"]["code"],
        code
    );
}
fn project(root: &Path, risk: bool) {
    std::fs::create_dir_all(root.join("ProjectSettings")).expect("isolated project");
    std::fs::create_dir(root.join("Packages")).expect("isolated packages");
    std::fs::create_dir(root.join("Assets")).expect("isolated assets");
    std::fs::write(
        root.join("ProjectSettings/ProjectVersion.txt"),
        "m_EditorVersion: 2022.3.22f1\n",
    )
    .expect("version");
    std::fs::write(
        root.join("Packages/manifest.json"),
        r#"{"dependencies":{}}"#,
    )
    .expect("UPM");
    let package = |name: &str, dependencies: Value| {
        let path = root.join("Packages").join(name);
        std::fs::create_dir(&path).expect("package folder");
        std::fs::write(
            path.join("package.json"),
            json!({"name":name,"version":"1.0.0","dependencies":dependencies}).to_string(),
        )
        .expect("package manifest");
    };
    let manifest = if risk {
        package("com.example.a", json!({"com.example.b":"1.0.0"}));
        package("com.example.b", json!({}));
        json!({"dependencies":{"com.example.a":{"version":"1.0.0"}},"locked":{"com.example.a":{"version":"1.0.0","dependencies":{"com.example.b":"1.0.0"}},"com.example.b":{"version":"1.0.0"}}})
    } else {
        package("com.example.fixture", json!({}));
        json!({"dependencies":{"com.example.fixture":{"version":"1.0.0"}},"locked":{"com.example.fixture":{"version":"1.0.0"}}})
    };
    std::fs::write(
        root.join("Packages/vpm-manifest.json"),
        manifest.to_string(),
    )
    .expect("VPM");
}
async fn terminal(client: &Sdk, trace: &mut Vec<Value>, id: &str) -> Value {
    tokio::time::timeout(Duration::from_secs(30), async {
        loop {
            let op = data(
                call(client, trace, "get_operation", json!({"operation_id":id}))
                    .await
                    .expect("operation read"),
            );
            if ["succeeded", "failed", "cancelled"].contains(&op["state"].as_str().expect("state"))
            {
                return op;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("business terminal deadline")
}

real_core_test! {
async fn cli_and_stdio_use_core_for_product_updates() {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/product-update-tests")
        .join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(&root).expect("fixture");
    let core = CoreConfiguration::new();
    let (stop_core, stopped) = tokio::sync::oneshot::channel();
    let daemon = alcomd_core::test_support::start_with_data_until(
        core.ipc.clone(),
        DataConfig::isolated(root.canonicalize().expect("fixture root")),
        async { let _ = stopped.await; },
    ).await.expect("owned Core");
    let mut command = tokio::process::Command::new(env!("CARGO_BIN_EXE_alcomd"));
    core.configure_stdio(&mut command);
    let output = command.args(["--no-start-daemon","--json","product-update","status"])
        .output().await.expect("CLI status");
    assert!(output.status.success(),"{:?}",output.stderr);
    let status = serde_json::from_slice::<Value>(&output.stdout).expect("CLI result")["result"].clone();
    assert_eq!(status,json!({"state":"unsupported"}));
    let client = sdk(None, &core).await;
    let mut trace = Vec::new();
    for (name, args) in [
        ("get_product_update_status",json!({})),
        ("check_product_update",json!({})),
        ("download_product_update",json!({"version":"4.1.0"})),
        ("cancel_product_update",json!({})),
        ("install_product_update",json!({"version":"4.1.0","confirm":true})),
    ] {
        assert_eq!(data(call(&client,&mut trace,name,args).await.expect("update tool")),status);
    }
    for (name,args) in [
        ("install_product_update",json!({"version":"4.1.0"})),
        ("check_product_update",json!({"url":"https://invalid.example"})),
        ("download_product_update",json!({"version":"4.1.0","path":"untrusted"})),
    ] {
        assert!(call(&client,&mut trace,name,args).await.is_err());
    }
    stop(client).await;
    stop_core.send(()).expect("stop");
    daemon.await.expect("joined").expect("shutdown");
}
}

real_core_test! {
async fn registry_page_limits_are_request_errors_and_leave_connections_usable() {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/registry-limit-tests")
        .join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(&root).expect("fixture");
    let core = CoreConfiguration::new();
    let (stop_core, stopped) = tokio::sync::oneshot::channel();
    let daemon = alcomd_core::test_support::start_with_data_until(
        core.ipc.clone(),
        DataConfig::isolated(root.canonicalize().expect("fixture root")),
        async { let _ = stopped.await; },
    ).await.expect("owned Core");
    let mut owner = AlcomdClient::connect(core.client.clone()).await.expect("native client");
    let client = sdk(None, &core).await;
    let mut trace = Vec::new();
    for limit in [0, 1001] {
        let mut command = tokio::process::Command::new(env!("CARGO_BIN_EXE_alcomd"));
        core.configure_stdio(&mut command);
        let output = command
            .args(["--no-start-daemon", "--json", "repository", "list", "--limit"])
            .arg(limit.to_string())
            .output().await.expect("CLI list");
        assert!(!output.status.success());
        let failure: Value = serde_json::from_slice(&output.stderr).expect("CLI error");
        assert_eq!(failure["error"]["code"], error_code::INVALID_REQUEST);
        for err in [
            owner.repositories_list(None, Some(limit)).await.expect_err("repositories limit"),
            owner.repository_list_packages(uuid::Uuid::new_v4().to_string(), None, Some(limit))
                .await.expect_err("repository packages limit"),
            owner.projects_list(None, Some(limit)).await.expect_err("projects limit"),
            owner.projects_list_with_view(ProjectsListParams {
                view: Some(ProjectListView {
                    search: None,
                    sort: ProjectListSort::Name,
                    descending: false,
                }),
                limit: Some(limit),
                ..Default::default()
            }).await.expect_err("project view limit"),
        ] {
            assert!(matches!(err, alcomd_client::ClientError::Remote(ref e)
                if e.code == error_code::INVALID_REQUEST), "{err:?}");
        }
        error(
            call(&client, &mut trace, "list_repositories", json!({"limit":limit}))
                .await.expect("tool result"),
            error_code::INVALID_REQUEST,
        );
    }
    for limit in [1, 1000] {
        owner.projects_list(None, Some(limit)).await.expect("valid limit");
        data(call(&client, &mut trace, "list_repositories", json!({"limit":limit}))
            .await.expect("valid tool call"));
    }
    drop(owner);
    stop(client).await;
    stop_core.send(()).expect("stop");
    daemon.await.expect("joined").expect("shutdown");
}
}

real_core_test! {
async fn cli_and_stdio_share_reviewed_import_with_core() {
    reviewed_import(false).await;
}
}

real_core_test! {
async fn reviewed_import_replays_with_the_original_package_path() {
    reviewed_import(true).await;
}
}

async fn reviewed_import(ordinary_path: bool) {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/import-tests")
        .join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(root.join("data")).expect("fixture");
    let root = root.canonicalize().expect("fixture root");
    let source = root.join("source");
    let package = root.join("local package");
    std::fs::create_dir_all(&source).expect("source folder");
    std::fs::create_dir_all(&package).expect("package folder");
    let source = source.canonicalize().expect("absolute source");
    let package = package.canonicalize().expect("absolute package");
    let mut submitted = package.clone();
    if ordinary_path {
        #[cfg(windows)]
        {
            submitted = package
                .to_str()
                .expect("path")
                .strip_prefix(r"\\?\")
                .expect("canonical Windows fixture")
                .into();
        }
        #[cfg(unix)]
        submitted.push("");
        assert_ne!(submitted.as_os_str(), package.as_os_str());
    }
    std::fs::write(
        package.join("package.json"),
        json!({"name":"test.imported","version":"1.0.0"}).to_string(),
    )
    .expect("manifest");
    let settings = source.join("settings.json");
    let original = json!({"userRepos":[],"userPackageFolders":[submitted]}).to_string();
    std::fs::write(&settings, &original).expect("source settings");
    let core = CoreConfiguration::new();
    let (stop_core, stopped) = tokio::sync::oneshot::channel();
    let daemon = alcomd_core::test_support::start_with_data_until(
        core.ipc.clone(),
        DataConfig::isolated(root.join("data")),
        async {
            let _ = stopped.await;
        },
    )
    .await
    .expect("owned Core");
    let mut command = tokio::process::Command::new(env!("CARGO_BIN_EXE_alcomd"));
    core.configure_stdio(&mut command);
    let output = command
        .args([
            "--no-start-daemon",
            "--json",
            "import",
            "preview",
            "--source",
            "vcc",
            "--category",
            "resources",
            "--source-root",
        ])
        .arg(&source)
        .output()
        .await
        .expect("preview");
    assert!(output.status.success(), "{output:?}");
    let preview =
        serde_json::from_slice::<Value>(&output.stdout).expect("CLI response")["result"].clone();
    assert_eq!(preview["localPackages"], 1);
    let client = sdk(None, &core).await;
    let mut trace = Vec::new();
    let mut params = json!({"source_root":source,"source":"vcc","category":"resources"});
    let reviewed = data(
        call(&client, &mut trace, "preview_import", params.clone())
            .await
            .expect("MCP preview"),
    );
    assert_eq!(reviewed["plan_digest"], preview["planDigest"]);
    params["plan_digest"] = preview["planDigest"].clone();
    assert!(
        call(&client, &mut trace, "apply_import", params.clone())
            .await
            .is_err()
    );
    params["confirm"] = json!(true);
    std::fs::write(&settings, r#"{"userRepos":[],"userPackageFolders":[]}"#)
        .expect("changed source");
    let stale = call(&client, &mut trace, "apply_import", params.clone()).await;
    assert!(stale.is_err() || stale.expect("result").is_error == Some(true));
    let mut owner = AlcomdClient::connect(core.client.clone())
        .await
        .expect("native owner");
    assert!(
        owner
            .user_packages_list(UserPackagesListParams {
                cursor: None,
                limit: None
            })
            .await
            .expect("before")
            .user_packages
            .is_empty()
    );
    std::fs::write(&settings, &original).expect("same reviewed source");
    for _ in 0..2 {
        let receipt = data(
            call(&client, &mut trace, "apply_import", params.clone())
                .await
                .expect("MCP apply"),
        );
        assert_eq!(receipt["merged"]["local_packages_confirmed"], 1);
    }
    assert_eq!(
        owner
            .user_packages_list(UserPackagesListParams {
                cursor: None,
                limit: None
            })
            .await
            .expect("after")
            .user_packages
            .len(),
        1
    );
    assert_eq!(
        std::fs::read_to_string(settings).expect("readonly source"),
        original
    );
    drop(owner);
    stop(client).await;
    stop_core.send(()).expect("stop");
    daemon.await.expect("joined").expect("shutdown");
}

real_core_test! {
/// Bind the real per-user endpoint before any client is created. On Windows the
/// authorized preservation runner must release the original Core first.
async fn frozen_sdk_package_removal_real_core_flow() {
    package_removal_flow(false).await;
}
}
real_core_test! {
async fn frozen_sdk_http_package_removal_real_core_flow() {
    package_removal_flow(true).await;
}
}
async fn package_removal_flow(http: bool) {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/m8-business-tests")
        .join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(&root).expect("owned evidence root");
    let root = root.canonicalize().expect("fixture root");
    let data_root = root.join("data");
    std::fs::create_dir(&data_root).expect("isolated Core data");
    let core = CoreConfiguration::new();
    let ipc = core.ipc.clone();
    let config = core.client.clone();
    let (stop_core, core_stopped) = tokio::sync::oneshot::channel();
    let daemon = alcomd_core::test_support::start_with_data_until(
        ipc.clone(),
        DataConfig::isolated(data_root.clone()),
        async { core_stopped.await.expect("restart requested") },
    )
    .await
    .expect("exclusive real Core bind");
    let http = if http {
        Some(HttpFixture::start(&core).await)
    } else {
        None
    };
    let url = http.as_ref().map(|value| value.url.as_str());
    let mut owner = AlcomdClient::connect(config.clone())
        .await
        .expect("native test owner");
    let p = root.join("Project");
    let risk = root.join("Risk");
    let cancel = root.join("Cancellation");
    let detached = root.join("Detached");
    project(&p, false);
    project(&risk, true);
    project(&cancel, false);
    project(&detached, false);
    let first = owner
        .project_register(alcomd_protocol::ProjectRegisterParams {
            source: alcomd_protocol::ProjectSource::Absolute {
                path: p.to_string_lossy().into_owned(),
            },
            idempotency_key: "register-one".into(),
        })
        .await
        .expect("register")
        .project;
    let risk_record = owner
        .project_register(alcomd_protocol::ProjectRegisterParams {
            source: alcomd_protocol::ProjectSource::Absolute {
                path: risk.to_string_lossy().into_owned(),
            },
            idempotency_key: "register-risk".into(),
        })
        .await
        .expect("register risk")
        .project;
    let cancel_record = owner
        .project_register(alcomd_protocol::ProjectRegisterParams {
            source: alcomd_protocol::ProjectSource::Absolute {
                path: cancel.to_string_lossy().into_owned(),
            },
            idempotency_key: "register-cancel".into(),
        })
        .await
        .expect("register cancellation")
        .project;
    let detached_record = owner
        .project_register(alcomd_protocol::ProjectRegisterParams {
            source: alcomd_protocol::ProjectSource::Absolute {
                path: detached.to_string_lossy().into_owned(),
            },
            idempotency_key: "register-detached".into(),
        })
        .await
        .expect("register detached")
        .project;
    let id = first.project_id.clone().expect("ID");
    let rid = risk_record.project_id.clone().expect("risk ID");
    let cid = cancel_record.project_id.clone().expect("cancel ID");
    let before = std::fs::read(p.join("Packages/vpm-manifest.json")).expect("before manifest");
    let risk_before = std::fs::read(risk.join("Packages/vpm-manifest.json")).expect("risk before");
    let upm_before = std::fs::read(p.join("Packages/manifest.json")).expect("UPM before");
    let sa = sdk(url, &core).await;
    let sb = sdk(url, &core).await;
    let mut trace = vec![];
    let definitions = sa
        .list_all_tools()
        .await
        .expect("complete SDK tool catalog");
    assert!(
        definitions
            .iter()
            .any(|tool| tool.name == "alcomd_get_project")
    );
    assert!(
        definitions
            .iter()
            .any(|tool| tool.name == "alcomd_apply_package_changes")
    );
    if let Some(url) = url {
        let mut authenticated = AlcomdClient::connect(config.clone().with_mcp_local())
            .await
            .expect("the local MCP caller owns an operation");
        let a_operation = authenticated
            .state_check("http-tcp-owner".into())
            .await
            .expect("operation accepted as local MCP");
        http_shared_identity_and_admission(
            url,
            &id,
            &[
                &id,
                &rid,
                &cid,
                detached_record.project_id.as_deref().expect("detached"),
            ],
            &a_operation.operation_id,
        )
        .await;
    }
    let listed = data(
        call(&sa, &mut trace, "list_projects", json!({"limit":1}))
            .await
            .expect("filtered read"),
    );
    assert_eq!(listed["projects"].as_array().expect("projects").len(), 1);
    assert!(
        [
            id.as_str(),
            rid.as_str(),
            cid.as_str(),
            detached_record.project_id.as_deref().expect("detached")
        ]
        .contains(&listed["projects"][0]["project_id"].as_str().expect("ID"))
    );
    let list_entry = owner
        .project_get(
            listed["projects"][0]["project_id"]
                .as_str()
                .expect("ID")
                .to_owned(),
        )
        .await
        .expect("same project in the native registry")
        .project;
    assert_eq!(listed["projects"][0]["root_path"], list_entry.root_path);
    assert_eq!(
        data(
            call(&sa, &mut trace, "get_project", json!({"project_id":rid}))
                .await
                .expect("global read covers every registered project")
        )["project_id"],
        rid
    );
    let read = data(
        call(&sa, &mut trace, "get_project", json!({"project_id":id}))
            .await
            .expect("snapshot"),
    );
    assert_eq!(
        read["locked_dependencies"][0]["package_id"],
        "com.example.fixture"
    );
    assert_eq!(read["root_path"], first.root_path);
    assert_eq!(read["content_revision"], json!(first.content_revision));
    error(call(&sa,&mut trace,"plan_package_remove",json!({"project_id":id,"expected_content_revision":first.content_revision.expect("content revision"),"package_id":"com.example.absent"})).await.expect("real business failure"),"package_not_found");
    let old_plan=data(call(&sa,&mut trace,"plan_package_remove",json!({"project_id":id,"expected_content_revision":first.content_revision.expect("content revision"),"package_id":"com.example.fixture"})).await.expect("real plan"));
    let args = json!({"plan_id":old_plan["plan_id"],"idempotency_key":"apply","confirm":true});
    let mut unconfirmed = args.clone();
    unconfirmed["confirm"] = json!(false);
    assert!(
        call(&sa, &mut trace, "apply_package_changes", unconfirmed)
            .await
            .is_err()
    );
    assert_eq!(
        std::fs::read(p.join("Packages/vpm-manifest.json")).expect("no pre-confirm write"),
        before
    );
    let mut changed: Value = serde_json::from_slice(&before).expect("manifest");
    changed["dependencies"]["com.example.fixture"]["version"] = json!("^1.0.0");
    std::fs::write(p.join("Packages/vpm-manifest.json"), changed.to_string())
        .expect("authorized disposable external edit");
    let refresh = owner
        .projects_refresh_all(alcomd_protocol::ProjectRefreshAllParams {
            idempotency_key: "refresh-fixture".into(),
        })
        .await
        .expect("current registry refresh");
    assert_eq!(refresh.updated, 1);
    let refreshed = owner
        .project_get(id.clone())
        .await
        .expect("read refreshed project")
        .project;
    assert!(refreshed.revision > first.revision);
    error(
        call(&sa, &mut trace, "apply_package_changes", args)
            .await
            .expect("old plan must fail"),
        "plan_stale",
    );
    let risks=data(call(&sa,&mut trace,"plan_package_remove",json!({"project_id":rid,"expected_content_revision":risk_record.content_revision,"package_id":"com.example.b"})).await.expect("dependency risk plan"));
    assert_eq!(
        risks["change_set"]["removal_conflicts"][0]["package_id"],
        "com.example.b"
    );
    let plan=data(call(&sa,&mut trace,"plan_package_remove",json!({"project_id":id,"expected_content_revision":refreshed.content_revision,"package_id":"com.example.fixture"})).await.expect("fresh plan"));
    let apply =
        json!({"plan_id":plan["plan_id"],"idempotency_key":"accepted-removal","confirm":true});
    let accepted = data(
        call(&sa, &mut trace, "apply_package_changes", apply.clone())
            .await
            .expect("actual Core Apply"),
    );
    let operation = accepted["operation_id"]
        .as_str()
        .expect("operation ID")
        .to_owned();
    let observed = data(
        call(
            &sb,
            &mut trace,
            "get_operation",
            json!({"operation_id":operation}),
        )
        .await
        .expect("independent MCP connection reads the shared task"),
    );
    assert_eq!(observed["operation_id"], operation);
    let completed = terminal(&sa, &mut trace, &operation).await;
    assert_eq!(completed["state"], "succeeded");
    assert_eq!(completed["result"]["plan_id"], plan["plan_id"]);
    assert_eq!(
        completed["result"]["change_set_fingerprint"],
        plan["change_set_fingerprint"]
    );
    let replay = data(
        call(&sb, &mut trace, "apply_package_changes", apply.clone())
            .await
            .expect("same key replay from a second MCP connection"),
    );
    assert_eq!(replay["operation_id"], operation);
    assert_eq!(replay["replayed"], true);
    assert!(!p.join("Packages/com.example.fixture").exists());
    let after: Value = serde_json::from_slice(
        &std::fs::read(p.join("Packages/vpm-manifest.json")).expect("actual manifest"),
    )
    .expect("actual JSON");
    assert!(after["dependencies"].get("com.example.fixture").is_none());
    assert!(after["locked"].get("com.example.fixture").is_none());
    assert_eq!(
        std::fs::read(p.join("Packages/manifest.json")).expect("UPM after"),
        upm_before
    );
    let cancel_plan=data(call(&sa,&mut trace,"plan_package_remove",json!({"project_id":cid,"expected_content_revision":cancel_record.content_revision,"package_id":"com.example.fixture"})).await.expect("cancel plan"));
    let cancel_apply=data(call(&sa,&mut trace,"apply_package_changes",json!({"plan_id":cancel_plan["plan_id"],"idempotency_key":"cancel-task","confirm":true})).await.expect("cancel candidate"));
    let cancel_id = cancel_apply["operation_id"].as_str().expect("cancel ID");
    let state = data(
        call(
            &sa,
            &mut trace,
            "get_operation",
            json!({"operation_id":cancel_id}),
        )
        .await
        .expect("current task revision"),
    );
    let cancellation=call(&sb,&mut trace,"cancel_operation",json!({"operation_id":cancel_id,"expected_revision":state["revision"],"idempotency_key":"cancel"})).await.expect("real cancellation response");
    if cancellation.is_error == Some(true) {
        let code = &cancellation.structured_content.expect("cancel error")["error"]["code"];
        assert!(code == "operation_not_cancellable" || code == "revision_conflict");
    } else {
        let returned = data(cancellation);
        assert!(
            returned["operation"]["state"] == "cancelling"
                || returned["operation"]["state"] == "cancelled"
                || returned["operation"]["state"] == "succeeded"
        );
    }
    let detached_id = detached_record.project_id.expect("detached project ID");
    let cancel_terminal = terminal(&sa, &mut trace, cancel_id).await;
    assert!(cancel_terminal["state"] == "succeeded" || cancel_terminal["state"] == "cancelled");
    let mut native = AlcomdClient::connect(config.clone().with_mcp_local())
        .await
        .expect("same identity on Core IPC");
    let check = native
        .state_check("owned-state-check".into())
        .await
        .expect("existing Core state check");
    drop(native);
    let check_status = terminal(&sa, &mut trace, &check.operation_id).await;
    assert_eq!(check_status["kind"], "state.check");
    assert_eq!(check_status["state"], "succeeded");
    assert_eq!(
        check_status["result"],
        json!({"integrity":"ok","foreign_keys":"ok"})
    );
    let detached_plan=data(call(&sa,&mut trace,"plan_package_remove",json!({"project_id":detached_id,"expected_content_revision":detached_record.content_revision,"package_id":"com.example.fixture"})).await.expect("detached plan"));
    let detached_op=data(call(&sa,&mut trace,"apply_package_changes",json!({"plan_id":detached_plan["plan_id"],"idempotency_key":"disconnect-after-accept","confirm":true})).await.expect("accepted before EOF"));
    // Close the actual SDK/STDIO process immediately after acceptance. Query the
    // accepted task using a new independent MCP connection.
    stop(sa).await;
    let reconnected = sdk(url, &core).await;
    let detached_terminal = terminal(
        &reconnected,
        &mut trace,
        detached_op["operation_id"]
            .as_str()
            .expect("detached operation"),
    )
    .await;
    assert_eq!(detached_terminal["state"], "succeeded");
    assert!(!detached.join("Packages/com.example.fixture").exists());
    stop(reconnected).await;
    stop(sb).await;
    drop(owner);
    stop_core.send(()).expect("request Core shutdown");
    daemon
        .await
        .expect("join Core")
        .expect("complete Core shutdown");
    let daemon = alcomd_core::test_support::start_with_data_until(
        ipc,
        DataConfig::isolated(data_root.clone()),
        std::future::pending(),
    )
    .await
    .expect("restart authoritative data");
    let sa = sdk(url, &core).await;
    let sb = sdk(url, &core).await;
    let persisted = data(
        call(
            &sa,
            &mut trace,
            "get_operation",
            json!({"operation_id":operation}),
        )
        .await
        .expect("persisted result"),
    );
    assert_eq!(persisted["state"], "succeeded");
    let persisted_replay = data(
        call(&sa, &mut trace, "apply_package_changes", apply)
            .await
            .expect("persistent idempotency"),
    );
    assert_eq!(persisted_replay["operation_id"], operation);
    assert_eq!(
        data(
            call(&sb, &mut trace, "get_project", json!({"project_id":id}))
                .await
                .expect("independent B")
        )["project_id"],
        id
    );
    stop(sa).await;
    stop(sb).await;
    daemon.abort();
    let _ = daemon.await;
    assert_eq!(
        std::fs::read(risk.join("Packages/vpm-manifest.json")).expect("risk unchanged"),
        risk_before
    );
    let db = rusqlite::Connection::open_with_flags(
        data_root.join("state.db"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .expect("isolated read-only evidence");
    let owner_id: String = db
        .query_row(
            "SELECT owner_principal_id FROM projects WHERE project_id=?1",
            [&id],
            |r| r.get(0),
        )
        .expect("resource owner");
    assert_eq!(owner_id, "builtin:local-owner");
    let task_owner: String = db
        .query_row(
            "SELECT owner_principal_id FROM operations WHERE operation_id=?1",
            [&operation],
            |r| r.get(0),
        )
        .expect("caller owner");
    assert_eq!(task_owner, "mcp:local");
    let stored_plan: String = db
        .query_row(
            "SELECT plan_id FROM package_plans WHERE apply_operation_id=?1",
            [&operation],
            |r| r.get(0),
        )
        .expect("original plan");
    assert_eq!(stored_plan, plan["plan_id"]);
    let trace_json = serde_json::to_vec_pretty(&trace).expect("trace");
    for entry in &trace {
        let project_read = matches!(
            entry["name"].as_str(),
            Some("alcomd_list_projects" | "alcomd_get_project")
        );
        let result = &entry["result"]["structuredContent"];
        if !project_read || result.get("data").is_none() {
            assert!(!entry["result"].to_string().contains("\"root_path\""));
        }
    }
    std::fs::write(root.join("tool-trace.json"), trace_json).expect("public contract evidence");
    std::fs::write(root.join("coverage.json"),json!({"cancelTerminal":cancel_terminal["state"],"realSdk":"rmcp 3.10.0 Discover","business":"removed actual VPM package","sharedMcpPrincipal":true,"resourceOwnerPreserved":true}).to_string()).expect("coverage");
    if let Some(http) = http {
        http.finish().await;
    }
    println!(
        "Frozen SDK business closure verified; isolated evidence: {}",
        root.display()
    );
}

real_core_test! {
/// A real Apply is durably accepted before each transport fault is released.
/// No mocked result, owner substitution, automatic retry or business cancel.
async fn frozen_sdk_inflight_cancel_and_lost_write_response() {
    transport_risks(false).await;
}
}
real_core_test! {
async fn frozen_sdk_http_inflight_cancel_and_lost_write_response() {
    transport_risks(true).await;
}
}
async fn transport_risks(http: bool) {
    use rmcp::model::{ClientRequest, Request};
    use rmcp::service::PeerRequestOptions;

    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/m8-business-tests")
        .join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(&root).expect("owned risk evidence");
    let root = root.canonicalize().expect("risk root");
    let data_root = root.join("data");
    std::fs::create_dir(&data_root).expect("isolated data");
    let core = CoreConfiguration::new();
    let daemon = alcomd_core::test_support::start_with_data_until(
        core.ipc.clone(),
        DataConfig::isolated(data_root.clone()),
        std::future::pending(),
    )
    .await
    .expect("exclusive isolated Core");
    let http = if http {
        Some(HttpFixture::start(&core).await)
    } else {
        None
    };
    let url = http.as_ref().map(|value| value.url.as_str());
    let mut owner = AlcomdClient::connect(core.client.clone())
        .await
        .expect("isolated native owner");
    let mut projects = Vec::new();
    let mut names = vec!["RequestCancellation", "LostWriteResponse"];
    if http.is_some() {
        names.push("LostHttpResponse");
        names.push("CoreDeadline");
        names.push("ServerShutdown");
    }
    for name in names {
        let directory = root.join(name);
        project(&directory, false);
        let snapshot = owner
            .project_register(alcomd_protocol::ProjectRegisterParams {
                source: alcomd_protocol::ProjectSource::Absolute {
                    path: directory.to_string_lossy().into_owned(),
                },
                idempotency_key: name.into(),
            })
            .await
            .expect("isolated registration")
            .project;
        projects.push((directory, snapshot));
    }
    let mut trace = Vec::new();
    let mut expected_requests = 0;
    let mut operations = Vec::new();
    for (index, (directory, snapshot)) in projects.iter().enumerate() {
        let id = snapshot.project_id.as_deref().expect("project ID");
        let stopping_server = if index == 4 {
            Some(HttpFixture::start(&core).await)
        } else {
            None
        };
        let request_url = stopping_server
            .as_ref()
            .map(|server| server.url.as_str())
            .or(url);
        let (sdk_session, wire_fault) = if index == 2 {
            let (sdk, fault) = HttpResponseFault::start(url.expect("HTTP risk URL")).await;
            (sdk, Some(fault))
        } else {
            (sdk(request_url, &core).await, None)
        };
        let plan = data(call(&sdk_session, &mut trace, "plan_package_remove", json!({
            "project_id":id,"expected_content_revision":snapshot.content_revision,"package_id":"com.example.fixture"
        })).await.expect("real frozen removal plan"));
        let args = json!({"plan_id":plan["plan_id"],            "idempotency_key":format!("risk-apply-{index}"),"confirm":true});
        let gate = daemon.hold_next_mcp_apply_response(index == 1).await;
        if let Some(fault) = &wire_fault {
            fault.armed.store(true, std::sync::atomic::Ordering::SeqCst);
        }
        let request = sdk_session
            .send_cancellable_request(
                ClientRequest::CallToolRequest(Request::new(
                    CallToolRequestParams::new("alcomd_apply_package_changes")
                        .with_arguments(args.as_object().expect("args").clone()),
                )),
                if index == 3 {
                    PeerRequestOptions::with_timeout(Duration::from_secs(75))
                } else {
                    PeerRequestOptions::no_options()
                },
            )
            .await
            .expect("actual SDK Apply request");
        let accepted = tokio::time::timeout(Duration::from_secs(10), gate.accepted())
            .await
            .expect("real acceptance before response fault");
        assert!(!accepted.replayed);
        expected_requests += 1;
        assert_eq!(daemon.mcp_apply_request_count(), expected_requests);
        if index == 0 {
            // Observe the SDK cancellation separately: STDIO sends its existing
            // notification; modern HTTP closes the POST, without a cancel RPC.
            let mut request = request;
            let (_unused, replacement) = tokio::sync::oneshot::channel();
            let response = std::mem::replace(&mut request.rx, replacement);
            request
                .cancel(Some("isolated request cancellation".into()))
                .await
                .expect("cancel notification");
            assert!(matches!(
                response.await.expect("SDK cancellation response"),
                Err(ServiceError::Cancelled { .. })
            ));
            // Before the held Core response is released, cancellation must free
            // the adapter's handler and quarantine its interrupted IPC stream.
            let followup = tokio::time::timeout(
                Duration::from_secs(5),
                call(
                    &sdk_session,
                    &mut trace,
                    "get_project",
                    json!({"project_id":id}),
                ),
            )
            .await
            .expect("cancelled handler releases its interrupted connection")
            .expect("follow-up read on a fresh Core connection");
            // STDIO replaces its interrupted stream within the same SDK session.
            // HTTP already opens a separate stream for each request.
            assert_eq!(data(followup)["project_id"], id);
            gate.release();
        } else if index == 1 {
            // Send a genuine length-prefixed Core response, truncate its body
            // and close IPC after the durable acceptance transaction.
            gate.release();
            let response = tokio::time::timeout(Duration::from_secs(10), request.await_response())
                .await
                .expect("truncated write response deadline")
                .expect("MCP business error response");
            let rmcp::model::ServerResult::CallToolResult(result) = response else {
                panic!("tool result")
            };
            assert_eq!(
                result
                    .structured_content
                    .as_ref()
                    .expect("unknown response")["error"]["outcome"],
                "unknown"
            );
            assert_eq!(
                result
                    .structured_content
                    .as_ref()
                    .expect("unknown response")["error"]["retryable"],
                false
            );
            trace.push(
                json!({"name":"alcomd_apply_package_changes","arguments":args,"result":result}),
            );
            error(
                serde_json::from_value(trace.last().expect("trace")["result"].clone())
                    .expect("result"),
                "write_outcome_unknown",
            );
            let followup = call(
                &sdk_session,
                &mut trace,
                "get_project",
                json!({"project_id":id}),
            )
            .await
            .expect("post-fault request");
            // The failed exchange closed its IPC stream. Named STDIO calls and
            // HTTP requests each open a separate stream for a follow-up read.
            assert_eq!(data(followup)["project_id"], id);
        } else if index == 2 {
            gate.release();
            let response = tokio::time::timeout(Duration::from_secs(10), request.await_response())
                .await
                .expect("truncated HTTP response deadline");
            assert!(
                response.is_err(),
                "actual SDK cannot read a truncated real HTTP response"
            );
        } else if index == 3 {
            // Exercise the real production 60-second Core handling deadline,
            // with a durable Operation already accepted and no response released.
            let response = tokio::time::timeout(Duration::from_secs(65), request.await_response())
                .await
                .expect("real Core processing deadline")
                .expect("complete unknown outcome tool response");
            let rmcp::model::ServerResult::CallToolResult(result) = response else {
                panic!("tool result")
            };
            let structured = result.structured_content.as_ref().expect("unknown result");
            assert_eq!(structured["error"]["code"], "write_outcome_unknown");
            assert_eq!(structured["error"]["outcome"], "unknown");
            assert_eq!(structured["error"]["retryable"], false);
            trace.push(
                json!({"name":"alcomd_apply_package_changes","arguments":args,"result":result}),
            );
            gate.release();
        } else {
            stopping_server
                .expect("owned shutdown target")
                .finish()
                .await;
            let response = tokio::time::timeout(Duration::from_secs(5), request.await_response())
                .await
                .expect("shutdown closes only protocol exchange");
            assert!(response.is_err());
            gate.release();
        }
        assert_eq!(
            daemon.mcp_apply_request_count(),
            expected_requests,
            "no automatic Apply retry"
        );
        stop(sdk_session).await;
        drop(wire_fault);
        // Explicit operator recovery: same identity, original Plan/revision/key.
        let recovered = sdk(url, &core).await;
        let replay = data(
            call(
                &recovered,
                &mut trace,
                "apply_package_changes",
                args.clone(),
            )
            .await
            .expect("explicit idempotent recovery"),
        );
        expected_requests += 1;
        assert_eq!(daemon.mcp_apply_request_count(), expected_requests);
        assert_eq!(replay["operation_id"], accepted.operation_id);
        assert_eq!(replay["replayed"], true);
        let completed = terminal(&recovered, &mut trace, &accepted.operation_id).await;
        assert_eq!(
            completed["state"], "succeeded",
            "protocol fault never cancels accepted business"
        );
        let current = data(
            call(
                &recovered,
                &mut trace,
                "get_project",
                json!({"project_id":id}),
            )
            .await
            .expect("post-removal project"),
        );
        assert_eq!(
            current["revision"],
            snapshot.revision.expect("revision") + 1,
            "project commits once"
        );
        assert!(!directory.join("Packages/com.example.fixture").exists());
        stop(recovered).await;
        operations.push(accepted.operation_id);
    }
    daemon.abort();
    let _ = daemon.await;
    let db = rusqlite::Connection::open_with_flags(
        data_root.join("state.db"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .expect("read-only isolated authority evidence");
    for operation in &operations {
        let (state, cancel, owner): (String,i64,String) = db.query_row(
            "SELECT state,cancel_requested,owner_principal_id FROM operations WHERE operation_id=?1", [operation],
            |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?)),
        ).expect("authoritative operation");
        assert_eq!(state, "succeeded");
        assert_eq!(cancel, 0);
        assert_eq!(owner, "mcp:local");
        let accepted: i64 = db.query_row("SELECT count(*) FROM package_filesystem_journal WHERE operation_id=?1 AND phase='accepted' AND state='completed'", [operation], |r|r.get(0)).expect("acceptance journal");
        assert_eq!(accepted, 1);
    }
    let count: i64 = db
        .query_row(
            "SELECT count(*) FROM operations WHERE kind='packages.apply'",
            [],
            |r| r.get(0),
        )
        .expect("operation count");
    assert_eq!(
        count,
        projects.len() as i64,
        "one Operation per original Plan, no duplicate execution"
    );
    let visible = serde_json::to_string_pretty(&trace).expect("public trace");
    std::fs::write(root.join("risk-tool-trace.json"), visible).expect("risk trace");
    std::fs::write(root.join("risk-coverage.json"),json!({"protocol":"2026-07-28","cancelledRequestPreservedOperation":true,"truncatedCoreWriteResponse":true,"truncatedHttpResponse":http.is_some(),"coreDeadline":http.is_some(),"serverShutdown":http.is_some(),"automaticApplyRetries":0,"explicitRecoveryRequests":projects.len(),"applyRequests":expected_requests,"operations":operations,"businessCancelRequested":false,"terminal":"succeeded"}).to_string()).expect("coverage");
    if let Some(http) = http {
        http.finish().await;
    }
    println!(
        "Frozen SDK transport risks verified; isolated evidence: {}",
        root.display()
    );
}
