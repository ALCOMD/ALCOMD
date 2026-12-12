use super::*;
use rmcp::transport::{
    StreamableHttpClientTransport, streamable_http_client::StreamableHttpClientTransportConfig,
};

pub(super) const CERT: &[u8] =
    include_bytes!("../../../../crates/alcomd-testing/fixtures/m8/localhost.test-certificate.der");
pub(super) const KEY: &[u8] =
    include_bytes!("../../../../crates/alcomd-testing/fixtures/m8/localhost.test-key.pkcs8");

pub(super) struct HttpsFixture {
    pub(super) server: HttpFixture,
    pub(super) client: reqwest::Client,
    address: std::net::SocketAddr,
}

impl HttpsFixture {
    pub(super) async fn start(root: &Path, config: &CoreConfiguration) -> Self {
        let cert = root.join("fixture-certificate.der");
        let key = root.join("fixture-key.pkcs8");
        std::fs::write(&cert, CERT).expect("public test certificate");
        std::fs::write(&key, KEY).expect("public test key");
        let server = alcomd_mcp::HttpServer::bind_https(0, config.client.clone(), cert, key)
            .await
            .expect("loopback HTTPS server");
        let address = server.local_addr().expect("bound address");
        assert!(address.ip().is_loopback());
        let url = format!("https://localhost:{}/mcp", address.port());
        let (stop_server, server_stopped) = tokio::sync::oneshot::channel();
        let task = tokio::spawn(server.run_until(async {
            let _ = server_stopped.await;
        }));
        let client = loopback_client(&url)
            .await
            .resolve("localhost", address)
            .add_root_certificate(
                reqwest::Certificate::from_der(CERT).expect("explicit test trust"),
            )
            .build()
            .expect("trusted TLS client");
        Self {
            server: HttpFixture {
                url,
                stop: Some(stop_server),
                task,
            },
            client,
            address,
        }
    }

    pub(super) async fn sdk(&self) -> Sdk {
        let transport = StreamableHttpClientTransport::with_client(
            self.client.clone(),
            StreamableHttpClientTransportConfig::with_uri(self.server.url.clone()),
        );
        ().serve_with_lifecycle(
            transport,
            ClientLifecycleMode::Discover {
                preferred_versions: vec![ProtocolVersion::V_2026_07_28],
            },
        )
        .await
        .expect("same-account discovery over trusted TLS")
    }

    pub(super) async fn finish(self) {
        self.server.finish().await;
    }
}

real_core_test! {
async fn trusted_https_requires_same_account_credentials_for_mcp_tools() {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/m8-business-tests")
        .join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(root.join("data")).expect("isolated fixture root");
    let root = root.canonicalize().expect("canonical test root");
    let config = CoreConfiguration::new();
    let (stop_core, stopped) = tokio::sync::oneshot::channel();
    let daemon = alcomd_daemon::test_support::start_with_data_until(
        config.ipc.clone(),
        DataConfig::isolated(root.join("data")),
        async {
            let _ = stopped.await;
        },
    )
    .await
    .expect("isolated Core");
    let mut owner = AlcomdClient::connect(config.client.clone())
        .await
        .expect("Core observer");
    let https = HttpsFixture::start(&root, &config).await;
    let untrusted = reqwest::Client::builder()
        .no_proxy()
        .resolve("localhost", https.address)
        .build()
        .expect("standard TLS client");
    assert!(untrusted.post(&https.server.url).send().await.is_err());
    let anonymous = reqwest::Client::builder()
        .no_proxy()
        .resolve("localhost", https.address)
        .add_root_certificate(reqwest::Certificate::from_der(CERT).expect("explicit test trust"))
        .build()
        .expect("trusted TLS client without listener credential");
    for method in ["initialize", "server/discover", "tools/list", "tools/call", "subscriptions/listen"] {
        let response = anonymous.post(&https.server.url)
            .json(&json!({"jsonrpc":"2.0","id":7,"method":method}))
            .send().await.expect("trusted HTTPS server");
        assert_eq!(response.status(), 401);
    }
    let sdk = https.sdk().await;
    assert!(
        sdk.list_all_tools()
            .await
            .expect("tool catalogue")
            .iter()
            .any(|tool| tool.name == "alcomd_list_projects")
    );
    let mut trace = Vec::new();
    let receipt = data(
        call(
            &sdk,
            &mut trace,
            "check_state",
            json!({"idempotency_key": "https-state-check", "confirm": true}),
        )
        .await
        .expect("write over HTTPS"),
    );
    let id = receipt["operation_id"]
        .as_str()
        .expect("state check operation");
    assert_eq!(terminal(&sdk, &mut trace, id).await["state"], "succeeded");

    let stream = https
        .client
        .post(&https.server.url)
        .header("Accept", "application/json,text/event-stream")
        .header("MCP-Protocol-Version", "2026-07-28")
        .header("Mcp-Method", "subscriptions/listen")
        .json(
            &json!({"jsonrpc":"2.0","id":91,"method":"subscriptions/listen","params":{
                "notifications":{"toolsListChanged":true},
                "_meta":{
                    "io.modelcontextprotocol/protocolVersion":"2026-07-28",
                    "io.modelcontextprotocol/clientCapabilities":{},
                    "io.modelcontextprotocol/clientInfo":{"name":"HTTPS test client","version":"1"}
                }
            }}),
        )
        .send()
        .await
        .expect("opening a named subscription");
    assert_eq!(stream.status(), 200);
    assert!(!stream.headers().contains_key("www-authenticate"));
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let snapshot = owner
                .mcp_transport_snapshot(Default::default())
                .await
                .expect("transport snapshot");
            if snapshot
                .observers
                .iter()
                .any(|row| row.transport == McpTransportKind::Https)
                && snapshot.connections.is_some_and(|rows| {
                    rows.items
                        .iter()
                        .any(|row| row.client_name.as_deref() == Some("HTTPS test client"))
                })
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("Core observes the name without requiring it for the connection");
    drop(stream);
    stop(sdk).await;
    https.finish().await;
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let snapshot = owner
                .mcp_transport_snapshot(Default::default())
                .await
                .expect("transport snapshot after listener shutdown");
            if snapshot
                .connections
                .is_none_or(|rows| rows.items.is_empty())
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("closed HTTPS connections disappear from Core observability");
    drop(owner);
    stop_core.send(()).expect("stop Core");
    daemon.await.expect("join Core").expect("Core shutdown");
}
}
