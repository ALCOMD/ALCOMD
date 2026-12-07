use super::*;
use alcomd_application::{OperationLogQuery, OperationLogStore, PrincipalId};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, DuplexStream, ReadHalf, WriteHalf};

fn registration(root: &Path, key: &str, name: Option<&str>, discovery: bool) -> Value {
    let path = root.join(key);
    project(&path, false);
    let mut request = json!({"jsonrpc":"2.0", "id":1, "method":"tools/call", "params":{
        "name":"alcomd_register_project", "arguments":{
            "source":{"kind":"absolute", "path":path}, "idempotency_key":key
        }
    }});
    if discovery {
        request["params"]["_meta"] = json!({
            "io.modelcontextprotocol/protocolVersion":"2026-07-28",
            "io.modelcontextprotocol/clientCapabilities":{}
        });
        if let Some(name) = name {
            request["params"]["_meta"]["io.modelcontextprotocol/clientInfo"] =
                json!({"name":name, "version":"1"});
        }
    }
    request
}

async fn stdio_write(writer: &mut WriteHalf<DuplexStream>, message: Value) {
    let line = format!("{message}\n");
    writer
        .write_all(line.as_bytes())
        .await
        .expect("send STDIO request");
}

async fn stdio_read(reader: &mut BufReader<ReadHalf<DuplexStream>>) -> Value {
    let mut line = String::new();
    tokio::time::timeout(Duration::from_secs(10), reader.read_line(&mut line))
        .await
        .expect("STDIO response deadline")
        .expect("read STDIO response");
    serde_json::from_str(&line).expect("STDIO response JSON")
}

fn stdio_pair(
    core: &CoreConfiguration,
) -> (
    BufReader<ReadHalf<DuplexStream>>,
    WriteHalf<DuplexStream>,
    tokio::task::JoinHandle<anyhow::Result<()>>,
) {
    let (user, server) = tokio::io::duplex(8192);
    let (read, write) = tokio::io::split(user);
    let (input, output) = tokio::io::split(server);
    let server = tokio::spawn(alcomd_mcp::serve_connected_stdio(
        input,
        output,
        core.client.clone(),
    ));
    (BufReader::new(read), write, server)
}

fn assert_registered(result: &Value) {
    assert!(
        result["result"]["structuredContent"]["data"]["project"]["project_id"].is_string(),
        "project registration failed: {result}"
    );
}

real_core_test! {
async fn mcp_operation_logs_distinguish_reported_clients_without_reusing_names() {
    let root = std::env::temp_dir().join(format!("alcomd-mcp-log-actors-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir(&root).expect("isolated fixture root");
    let root = root.canonicalize().expect("canonical fixture root");
    let configuration = CoreConfiguration::new();
    let (stop_core, stopped) = tokio::sync::oneshot::channel();
    let daemon = alcomd_daemon::test_support::start_with_data_until(
        configuration.ipc.clone(), DataConfig::isolated(root.join("data")), async { let _ = stopped.await; },
    ).await.expect("isolated Core");

    let mut expected = Vec::new();
    let (mut read, mut write, stdio) = stdio_pair(&configuration);
    for (key, name, actor) in [("stdio-first", Some("Codex"), "MCP · Codex"),
        ("stdio-second", Some("Other desktop"), "MCP · Other desktop"),
        ("stdio-unnamed", None, "MCP")] {
        stdio_write(&mut write, registration(&root, key, name, true)).await;
        assert_registered(&stdio_read(&mut read).await);
        expected.push((key, actor));
    }
    drop(read);
    write.shutdown().await.expect("close discovery STDIO");
    stdio.await.expect("join discovery STDIO").expect("stop STDIO");

    let (mut read, mut write, stdio) = stdio_pair(&configuration);
    stdio_write(&mut write, json!({"jsonrpc":"2.0", "id":0, "method":"initialize", "params": {
        "protocolVersion":"2025-06-18", "capabilities":{}, "clientInfo":{"name":"Classic STDIO", "version":"1"}
    }})).await;
    assert_eq!(stdio_read(&mut read).await["result"]["protocolVersion"], "2025-06-18");
    stdio_write(&mut write, json!({"jsonrpc":"2.0", "method":"notifications/initialized"})).await;
    stdio_write(&mut write, registration(&root, "stdio-classic", None, false)).await;
    assert_registered(&stdio_read(&mut read).await);
    expected.push(("stdio-classic", "MCP · Classic STDIO"));
    drop(read);
    write.shutdown().await.expect("close classic STDIO");
    stdio.await.expect("join classic STDIO").expect("stop STDIO");

    let http = HttpFixture::start(&configuration).await;
    let https = direct_https::HttpsFixture::start(&root, &configuration).await;
    let plain = reqwest::Client::builder().no_proxy().build().expect("loopback HTTP");
    for (client, url, key, name, actor, discovery) in [
        (&plain, &http.url, "http-named", Some("HTTP desktop"), "MCP · HTTP desktop", true),
        (&plain, &http.url, "http-unnamed", None, "MCP", false),
        (&https.client, &https.server.url, "https-named", Some("HTTPS desktop"), "MCP · HTTPS desktop", true),
        (&https.client, &https.server.url, "https-unnamed", None, "MCP", true),
    ] {
        let response = client.post(url)
            .header("Accept", "application/json,text/event-stream")
            .header("MCP-Protocol-Version", if discovery { "2026-07-28" } else { "2025-06-18" })
            .header("Mcp-Method", "tools/call")
            .header("Mcp-Name", "alcomd_register_project")
            .json(&registration(&root, key, name, discovery)).timeout(Duration::from_secs(10)).send().await
            .expect("loopback registration");
        assert_eq!(response.status(), 200);
        assert_registered(&http_rpc_result(&response.text().await.expect("HTTP result")));
        expected.push((key, actor));
    }
    https.finish().await;
    http.finish().await;
    stop_core.send(()).expect("stop isolated Core");
    daemon.await.expect("join Core").expect("Core stopped");

    let store = alcomd_store::StateStoreHandle::open(root.join("data/state.db")).expect("isolated log store");
    let logs = store.read_operation_logs(
        PrincipalId::parse("mcp:local").expect("shared MCP principal"),
        OperationLogQuery { limit: 50, ..Default::default() },
    ).await.expect("MCP log entries");
    for (key, actor) in expected {
        assert!(logs.entries.iter().any(|entry| entry.action == "projects.register" && entry.step == "registered"
            && entry.actor == actor && entry.target.as_ref().and_then(|target| target.path.as_deref())
                .is_some_and(|path| path.ends_with(key))), "wrong source for {key}, expected {actor}: {logs:?}");
    }
}
}
