use super::*;
use rmcp::{
    ClientHandler,
    model::{ClientCapabilities, ClientConfig as McpClientConfig, Implementation},
    transport::{
        StreamableHttpClientTransport, streamable_http_client::StreamableHttpClientTransportConfig,
    },
};

struct InitializeClient;

impl ClientHandler for InitializeClient {
    fn get_info(&self) -> McpClientConfig {
        McpClientConfig::new(
            ClientCapabilities::default(),
            Implementation::new("external-2025", "1"),
        )
        .with_protocol_version(ProtocolVersion::V_2025_06_18)
    }
}

real_core_test! {
async fn standard_initialize_uses_the_same_tools_across_stdio_http_and_https() {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/m8-business-tests")
        .join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(root.join("data")).expect("isolated fixture root");
    let root = root.canonicalize().expect("canonical fixture");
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
    .expect("isolated Core");

    let mut command = tokio::process::Command::new(env!("CARGO_BIN_EXE_alcomd"));
    command
        .args(["mcp","stdio", "--no-start-daemon"])
        .kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(0x08000000);
    core.configure_stdio(&mut command);
    let stdio = InitializeClient
        .serve_with_lifecycle(
            TokioChildProcess::new(command).expect("STDIO child"),
            ClientLifecycleMode::Initialize,
        )
        .await
        .expect("standard STDIO handshake");
    let http = HttpFixture::start(&core).await;
    let https = direct_https::HttpsFixture::start(&root, &core).await;
    let ordinary = loopback_client(&http.url)
        .await
        .build()
        .expect("loopback HTTP client");
    let connect = |client, url: String| {
        InitializeClient.serve_with_lifecycle(
            StreamableHttpClientTransport::with_client(
                client,
                StreamableHttpClientTransportConfig::with_uri(url),
            ),
            ClientLifecycleMode::Initialize,
        )
    };
    let http_client = connect(ordinary, http.url.clone())
        .await
        .expect("standard HTTP handshake");
    let https_client = connect(https.client.clone(), https.server.url.clone())
        .await
        .expect("standard HTTPS handshake");
    let expected = [false, true, true];
    let mut original_id = None;
    for (client, replayed) in [&stdio, &http_client, &https_client]
        .into_iter()
        .zip(expected)
    {
        assert_eq!(
            client
                .peer_info()
                .expect("negotiated server")
                .protocol_version,
            ProtocolVersion::V_2025_06_18
        );
        assert!(
            client
                .list_all_tools()
                .await
                .expect("tool catalogue")
                .iter()
                .any(|tool| tool.name == "alcomd_list_projects")
        );
        let command = CallToolRequestParams::new("alcomd_check_state").with_arguments(
            json!({"idempotency_key":"initialize-standard-shared", "confirm":true})
                .as_object()
                .expect("tool arguments")
                .clone(),
        );
        let response = client
            .call_tool_once(command)
            .await
            .expect("business response");
        let CallToolResponse::Complete(result) = response else {
            panic!("terminal tool result");
        };
        let receipt = data(result);
        let id = receipt["operation_id"]
            .as_str()
            .expect("state check operation");
        assert_eq!(receipt["replayed"], replayed);
        assert_eq!(
            id,
            original_id.get_or_insert_with(|| id.to_owned()).as_str()
        );
    }
    for client in [stdio, http_client, https_client] {
        client.cancel().await.expect("close client");
    }
    https.finish().await;
    http.finish().await;
    stop_core.send(()).expect("stop owned Core");
    daemon.await.expect("join Core").expect("Core shutdown");
}
}

#[cfg(windows)]
real_core_test! {
#[ignore = "requires a reviewed Codex executable and an exclusive Windows Core endpoint"]
async fn codex_app_server_lists_and_calls_tools_on_stdio_and_http() {
    use std::process::Stdio;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

    let executable = std::path::PathBuf::from(
        std::env::var_os("ALCOMD_TEST_CODEX_EXE").expect("reviewed Codex executable"),
    );
    assert!(executable.is_absolute() && executable.is_file());
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/m8-business-tests")
        .join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(&root).expect("isolated fixture root");
    let root = root.canonicalize().expect("canonical fixture");
    let profile = root.join("codex-profile");
    std::fs::create_dir_all(&profile).expect("isolated Codex profile");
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
    .expect("isolated Core");
    let http = HttpFixture::start(&core).await;
    let header = authorization(&http.url).await;
    let mut command = tokio::process::Command::new(executable);
    command
        .env_clear()
        .env("CODEX_HOME", &profile)
        .creation_flags(0x08000000)
        .current_dir(&root)
        .args(["app-server", "--listen", "stdio://"])
        .arg("-c")
        .arg(format!(
            "mcp_servers.alcomd_stdio.command={}",
            json!(env!("CARGO_BIN_EXE_alcomd"))
        ))
        .args([
            "-c",
            "mcp_servers.alcomd_stdio.args=[\"mcp\",\"stdio\",\"--no-start-daemon\"]",
        ])
        .arg("-c")
        .arg(format!("mcp_servers.alcomd_http.url={}", json!(http.url)))
        .args(["-c", "mcp_servers.alcomd_http.bearer_token_env_var=\"ALCOMD_MCP_BEARER_TOKEN\""])
        .env("ALCOMD_MCP_BEARER_TOKEN", header.to_str().expect("header text").strip_prefix("Bearer ").expect("bearer"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    for key in ["SystemRoot", "WINDIR", "PATH"] {
        if let Some(value) = std::env::var_os(key) {
            command.env(key, value);
        }
    }
    for key in ["USERPROFILE", "APPDATA", "LOCALAPPDATA", "TEMP", "TMP"] {
        command.env(key, &profile);
    }
    let mut codex = command
        .spawn()
        .expect("start Codex with the isolated profile");
    let mut input = codex.stdin.take().expect("Codex app-server stdin");
    let mut lines = BufReader::new(codex.stdout.take().expect("Codex app-server stdout")).lines();
    let mut exchange = async |id: Option<u64>, method: &str, params: Value| {
        let mut request = json!({"method":method});
        if !params.is_null() {
            request["params"] = params;
        }
        if let Some(id) = id {
            request["id"] = json!(id);
        }
        input
            .write_all(format!("{request}\n").as_bytes())
            .await
            .expect("send Codex app-server message");
        let Some(id) = id else {
            return Value::Null;
        };
        tokio::time::timeout(Duration::from_secs(30), async {
            while let Some(line) = lines
                .next_line()
                .await
                .expect("read Codex app-server response")
            {
                let message: Value = serde_json::from_str(&line).expect("Codex app-server JSON");
                if message["id"] == id {
                    assert!(
                        message.get("result").is_some(),
                        "Codex app-server error for {method}: {}",
                        message["error"]
                    );
                    return message["result"].clone();
                }
            }
            panic!("Codex app-server exited before answering {method}");
        })
        .await
        .expect("Codex app-server request deadline")
    };
    exchange(
        Some(1),
        "initialize",
        json!({"clientInfo":{"name":"ALCOMD acceptance","version":"1"},"capabilities":{"experimentalApi":true}}),
    )
    .await;
    exchange(None, "initialized", Value::Null).await;
    let thread = exchange(Some(2), "thread/start", json!({"ephemeral":true})).await;
    let thread_id = thread["thread"]["id"]
        .as_str()
        .expect("isolated Codex thread");
    let inventory = exchange(
        Some(3),
        "mcpServerStatus/list",
        json!({"threadId":thread_id,"detail":"toolsAndAuthOnly"}),
    )
    .await;
    for (id, server) in [(4, "alcomd_stdio"), (5, "alcomd_http")] {
        let row = inventory["data"]
            .as_array()
            .expect("MCP server inventory")
            .iter()
            .find(|row| row["name"] == server)
            .expect("configured server");
        assert!(
            row["tools"].get("alcomd_list_projects").is_some(),
            "Codex could not list tools for {server}"
        );
        let result = exchange(Some(id), "mcpServer/tool/call", json!({
            "threadId": thread_id, "server": server, "tool":"alcomd_list_projects", "arguments":{},
        })).await;
        assert_ne!(result["isError"], true);
        assert!(
            result["structuredContent"]["data"]["projects"].is_array(),
            "Core project list via {server}"
        );
    }
    drop(input);
    assert!(
        tokio::time::timeout(Duration::from_secs(8), codex.wait())
            .await
            .expect("Codex closes its isolated session")
            .expect("wait Codex")
            .success()
    );
    http.finish().await;
    stop_core.send(()).expect("stop isolated Core");
    daemon.await.expect("join Core").expect("Core shutdown");
}
}
