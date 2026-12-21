//! Real installed native process exercised through all public entry kinds.
#[path = "../fixtures/m8/mcp_package.rs"]
mod fixture_package;

use alcomd_client::{AlcomdClient, ClientConfig};
use alcomd_platform::{DataConfig, IpcConfig};
use alcomd_protocol::*;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::sync::oneshot;

fn isolated_ipc(root: &Path) -> (IpcConfig, ClientConfig) {
    let config = ClientConfig::default().without_daemon_start();
    #[cfg(unix)]
    {
        let runtime = root.join("alcomd");
        (
            IpcConfig::isolated(runtime.clone()),
            config.with_runtime_directory(runtime),
        )
    }
    #[cfg(windows)]
    {
        let _ = root;
        let token = PathBuf::from(uuid::Uuid::new_v4().simple().to_string());
        (
            IpcConfig::isolated(token.clone()),
            config.with_runtime_directory(token),
        )
    }
}
struct Fixture {
    base: PathBuf,
    path: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        #[cfg(target_os = "macos")]
        let base = PathBuf::from("/private/tmp");
        #[cfg(not(target_os = "macos"))]
        let base = std::env::temp_dir()
            .canonicalize()
            .expect("canonical temp root");
        let path = base.join(format!("ac-entries-{}", uuid::Uuid::new_v4().simple()));
        fs::create_dir(&path).expect("unique fixture root");
        Self { base, path }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        if self
            .path
            .canonicalize()
            .is_ok_and(|path| path == self.path && path.parent() == Some(&self.base))
        {
            let _ = fs::remove_dir_all(&self.path);
        }
    }
}

const ID: &str = "dev.alcomd.text-fixture";
async fn install(
    client: &mut AlcomdClient,
    path: &Path,
    expected: &str,
    pages: usize,
    mode: ExtensionRunMode,
) {
    let plan = client
        .extension_plan_install(ExtensionPlanInstallParams {
            enable: true,
            data_choice: None,
            source_kind: ExtensionSourceKind::LocalOwnerSelected,
            expected_revision: 0,
            package_path: path.to_string_lossy().into_owned(),
        })
        .await
        .expect("inspect local archive")
        .plan;
    assert_eq!(plan.extension_id, expected);
    assert_eq!(plan.pages.len(), pages);
    assert_eq!(plan.run_mode, mode);
    let apply = ExtensionInstallApplyParams {
        plan_id: plan.plan_id,
        idempotency_key: "install".into(),
    };
    let result = client
        .extension_apply_install(apply.clone())
        .await
        .expect("direct install");
    let replay = client
        .extension_apply_install(apply)
        .await
        .expect("isolated Core request");
    assert_eq!(result.operation_id, replay.operation_id);
    assert!(replay.replayed);
    tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            let op = client
                .operation_get(result.operation_id.clone())
                .await
                .expect("isolated Core request");
            match op.state {
                OperationState::Succeeded => {
                    let progress = op.progress.expect("extension installation progress");
                    assert_eq!(progress.overall_percent, Some(100));
                    assert_eq!(progress.unit, Some(alcomd_protocol::ProgressUnit::Bytes));
                    assert!(progress.total.is_some_and(|total| total > 0));
                    assert_eq!(progress.completed, progress.total);
                    break;
                }
                OperationState::Queued | OperationState::Running => {
                    tokio::time::sleep(Duration::from_millis(20)).await
                }
                _ => panic!("installation failed {op:?}"),
            }
        }
    })
    .await
    .expect("installation completed");
}
fn command(path: &Path, offset: usize, key: &str) -> ExtensionCliCommandsInvokeParams {
    ExtensionCliCommandsInvokeParams {
        extension_id: ID.into(),
        name: "read".into(),
        catalog_fingerprint: None,
        arguments: json!({"path":path,"offset":offset,"idempotency_key":key}),
    }
}
fn tool(path: &Path, offset: usize, key: &str) -> ExtensionMcpToolsCallParams {
    ExtensionMcpToolsCallParams {
        name: alcomd_application::tool_public_name(ID, "read"),
        catalog_fingerprint: None,
        arguments: command(path, offset, key).arguments,
    }
}
fn action(
    page: &ExtensionPageResult,
    path: &Path,
    key: &str,
    action: &str,
) -> ExtensionPagesDispatchParams {
    ExtensionPagesDispatchParams {
        extension_id: ID.into(),
        page_id: page.page_id.clone(),
        session_id: page.session_id.clone(),
        expected_revision: page.revision,
        action: action.into(),
        values: BTreeMap::from([("path".into(), json!(path))]),
        idempotency_key: key.into(),
    }
}
fn assert_page_matches(result: &ExtensionPageResult, expected: &Value) {
    let PageNode::Table { rows, .. } = result.nodes.last().expect("valid fixture") else {
        panic!("missing table")
    };
    assert_eq!(
        expected["lines"].as_array().expect("array").len(),
        rows.len()
    );
    for (row, entry) in rows
        .iter()
        .zip(expected["lines"].as_array().expect("array"))
    {
        assert_eq!(row[0], entry["number"].to_string());
        assert_eq!(row[1], entry["text"]);
        assert_eq!(row[2], entry["bytes"].to_string());
    }
}
fn text_fixture(root: &Path) -> PathBuf {
    let archive = root.join("text.alcomdextension");
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/m7/text_backend.rs");
    let manifest = json!({
        "schema":1,"api":1,"version":"1.0.0","id":ID,"displayName":"Text fixture",
        "description":"Temporary input for page and command tests.",
        "author":{"name":"Test publisher","email":"test@example.test"},"license":"MIT",
        "mcp":{"tools":"mcp/tools.json"},"cli":{"commands":"cli/commands.json"}
    });
    let pages = json!({"version":1,"pages":[
        {"id":"read","title":"Read","components":["form","file","button","detail","table","error"]},
        {"id":"about","title":"About","components":["text","button"]}
    ]});
    let tools = json!({"version":1,"tools":[{
        "name":"read","title":"Read lines","description":"Read a page of test lines.",
        "inputSchema":{"type":"object","properties":{"path":{"type":"string","minLength":1},
            "offset":{"type":"integer","minimum":0,"maximum":8192}},"required":["path"],"additionalProperties":false},
        "outputSchema":{"type":"object","properties":{
            "lines":{"type":"array","maxItems":25,"items":{"type":"object","properties":{
                "number":{"type":"integer"},"text":{"type":"string"},"bytes":{"type":"integer"}},
                "required":["number","text","bytes"],"additionalProperties":false}},
            "total":{"type":"integer"},"offset":{"type":"integer"},"hasMore":{"type":"boolean"}},
            "required":["lines","total","offset","hasMore"],"additionalProperties":false}
    }]});
    fixture_package::write_package(&archive, &source, manifest, tools, Some(pages));
    let lines: String = (1..=28).map(|n| format!("示例 {n:02}\n")).collect();
    fs::write(root.join("拡張機能 Test.txt"), lines).expect("text fixture");
    fs::write(root.join("broken.txt"), [0xff, 0xfe]).expect("invalid UTF-8 fixture");
    archive
}

#[test]
#[ignore = "invoked by the isolated desktop test launcher"]
fn prepare_desktop_text_fixture() {
    let root = PathBuf::from(
        std::env::var_os("ALCOMD_TEST_EXTENSION_WINDOW").expect("desktop test directory"),
    );
    let inputs = root.join("inputs");
    fs::create_dir(&inputs).expect("new input directory");
    text_fixture(&inputs);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn new_clients_connect_while_a_backend_waits_to_exit() {
    let fixture = Fixture::new();
    let archive = text_fixture(&fixture.path);
    let (ipc, config) = isolated_ipc(&fixture.path);
    let data = fixture.path.join("data");
    fs::create_dir(&data).expect("valid fixture");
    let (stop, shutdown) = oneshot::channel::<()>();
    let daemon =
        alcomd_core::test_support::start_with_data_until(ipc, DataConfig::isolated(data), async {
            let _ = shutdown.await;
        })
        .await
        .expect("isolated Core");
    let mut owner = AlcomdClient::connect(config.clone()).await.expect("owner");
    install(&mut owner, &archive, ID, 2, ExtensionRunMode::OnDemand).await;
    let page = owner
        .extension_pages_open(ExtensionPagesOpenParams {
            extension_id: ID.into(),
            page_id: "read".into(),
            locale: "en".into(),
        })
        .await
        .expect("open");
    // Exercise the on-demand idle deadline with a deliberately slow shutdown.
    let marker = fixture.path.join("waiting");
    owner
        .extension_pages_dispatch(action(&page, &marker, "slow", "wait"))
        .await
        .expect("arm slow shutdown");
    owner
        .extension_pages_close(ExtensionPagesCloseParams {
            extension_id: ID.into(),
            page_id: page.page_id,
            session_id: page.session_id,
        })
        .await
        .expect("release session");
    tokio::time::timeout(Duration::from_secs(40), async {
        while !marker.exists() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("backend received shutdown");
    let peer = tokio::time::timeout(Duration::from_secs(3), AlcomdClient::connect(config)).await;
    fs::remove_file(marker).expect("let backend exit");
    drop(
        peer.expect("handshake while shutdown is blocked")
            .expect("new client"),
    );
    drop(owner);
    let _ = stop.send(());
    daemon.await.expect("join").expect("shutdown");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn pages_commands_and_tools_share_one_native_instance() {
    let fixture = Fixture::new();
    let archive = text_fixture(&fixture.path);
    let path = fixture.path.join("拡張機能 Test.txt");
    let bad = fixture.path.join("broken.txt");
    let (ipc, config) = isolated_ipc(&fixture.path);
    let data = fixture.path.join("data");
    fs::create_dir(&data).expect("valid fixture");
    let (stop, shutdown) = oneshot::channel::<()>();
    let daemon =
        alcomd_core::test_support::start_with_data_until(ipc, DataConfig::isolated(data), async {
            let _ = shutdown.await;
        })
        .await
        .expect("isolated Core");
    let mut gui = AlcomdClient::connect(config.clone())
        .await
        .expect("isolated Core request");
    let mut cli = AlcomdClient::connect(config.clone())
        .await
        .expect("isolated Core request");
    let mut mcp = AlcomdClient::connect(config.with_mcp_local())
        .await
        .expect("isolated Core request");
    install(&mut gui, &archive, ID, 2, ExtensionRunMode::OnDemand).await;
    let commands = cli
        .extension_cli_commands_list(ExtensionCliCommandsListParams {
            extension_id: Some(ID.into()),
            ..Default::default()
        })
        .await
        .expect("isolated Core request");
    assert_eq!(commands.commands.len(), 1);
    let tools = mcp
        .mcp_tools_catalog(McpToolsCatalogParams {
            name: Some(tool(&path, 0, "example").name),
            ..Default::default()
        })
        .await
        .expect("isolated Core request");
    assert_eq!(tools.tools.len(), 1);
    let mut stale = command(&path, 0, "stale");
    stale.catalog_fingerprint = Some("0".repeat(64));
    assert!(cli.extension_cli_commands_invoke(stale).await.is_err());
    assert_eq!(
        gui.extension_get(ID.into())
            .await
            .expect("isolated Core request")
            .extension
            .runtime_state,
        ExtensionRuntimeState::Stopped
    );
    let mut cmd = command(&path, 0, "one");
    cmd.catalog_fingerprint = Some(commands.catalog_fingerprint);
    let mut request = tool(&path, 0, "one");
    request.catalog_fingerprint = Some(tools.catalog_fingerprint);
    let (opened, command_result, tool_result) = tokio::join!(
        gui.extension_pages_open(ExtensionPagesOpenParams {
            extension_id: ID.into(),
            page_id: "read".into(),
            locale: "zh-CN".into()
        }),
        cli.extension_cli_commands_invoke(cmd),
        mcp.extension_mcp_tools_call(request)
    );
    let page = opened.expect("valid fixture");
    let first = command_result.expect("valid fixture");
    let other = tool_result.expect("valid fixture");
    assert_eq!(first.error, None);
    assert_eq!(first.data, other.data);
    assert_ne!(first.execution_id, other.execution_id);
    assert_eq!(first.data["total"], 28);
    assert_eq!(
        first.data["lines"][0],
        json!({"number":1,"text":"示例 01","bytes":9})
    );
    assert!(first.data["hasMore"].as_bool().expect("valid fixture"));
    let submit = action(&page, &path, "choose", "read");
    assert!(cli.extension_pages_dispatch(submit.clone()).await.is_err());
    let page = gui
        .extension_pages_dispatch(submit.clone())
        .await
        .expect("isolated Core request");
    assert_page_matches(&page, &first.data);
    assert_eq!(
        page,
        gui.extension_pages_dispatch(submit.clone())
            .await
            .expect("isolated Core request")
    );
    assert!(
        gui.extension_pages_dispatch(ExtensionPagesDispatchParams {
            idempotency_key: "stale_revision".into(),
            ..submit
        })
        .await
        .is_err()
    );
    let next = gui
        .extension_pages_dispatch(action(&page, &path, "next", "next"))
        .await
        .expect("isolated Core request");
    let second = cli
        .extension_cli_commands_invoke(command(&path, 25, "two"))
        .await
        .expect("isolated Core request");
    assert_eq!(
        second.data,
        mcp.extension_mcp_tools_call(tool(&path, 25, "two"))
            .await
            .expect("isolated Core request")
            .data
    );
    assert_page_matches(&next, &second.data);
    assert_eq!(second.data["lines"].as_array().expect("array").len(), 3);
    let invalid = gui
        .extension_pages_dispatch(action(&next, &bad, "bad", "read"))
        .await
        .expect("isolated Core request");
    assert!(matches!(invalid.nodes.last(), Some(PageNode::Error { .. })));
    assert_eq!(
        cli.extension_cli_commands_invoke(command(&bad, 0, "bad"))
            .await
            .expect("isolated Core request")
            .error
            .as_deref(),
        Some("invalid_input")
    );
    assert_eq!(
        mcp.extension_mcp_tools_call(tool(&bad, 0, "bad"))
            .await
            .expect("isolated Core request")
            .error
            .as_deref(),
        Some("invalid_input")
    );
    assert!(
        cli.extension_cli_commands_invoke(command(&bad, 0, "one"))
            .await
            .is_err()
    );
    let replay = cli
        .extension_cli_commands_invoke(command(&path, 0, "one"))
        .await
        .expect("isolated Core request");
    assert!(replay.replayed);
    assert_eq!(first.execution_id, replay.execution_id);
    let about = gui
        .extension_pages_open(ExtensionPagesOpenParams {
            extension_id: ID.into(),
            page_id: "about".into(),
            locale: "ja".into(),
        })
        .await
        .expect("isolated Core request");
    assert_ne!(about.session_id, page.session_id);
    assert!(matches!(about.nodes.first(), Some(PageNode::Text { .. })));
    let mut task = action(&about, &path, "page_task", "task");
    task.values.clear();
    let original = gui
        .extension_pages_dispatch(task.clone())
        .await
        .expect("accepted page task");
    assert!(original.operation_id.is_some());
    for session in [page, about] {
        let closed = gui
            .extension_pages_close(ExtensionPagesCloseParams {
                extension_id: ID.into(),
                page_id: session.page_id,
                session_id: session.session_id,
            })
            .await
            .expect("isolated Core request");
        assert!(closed.closed);
    }
    let live = gui
        .extension_get(ID.into())
        .await
        .expect("isolated Core request")
        .extension;
    assert_eq!(live.runtime_state, ExtensionRuntimeState::Running);
    let disable = ExtensionLifecycleParams {
        extension_id: ID.into(),
        expected_revision: live.revision,
        idempotency_key: "disable".into(),
    };
    gui.extension_disable(disable.clone())
        .await
        .expect("isolated Core request");
    assert!(
        cli.extension_cli_commands_list(Default::default())
            .await
            .expect("isolated Core request")
            .commands
            .is_empty()
    );
    // Recover on a different connection after the page and provider are gone.
    assert_eq!(
        cli.extension_pages_dispatch(task.clone())
            .await
            .expect("durable page receipt"),
        original
    );
    let mut changed = task.clone();
    changed.expected_revision += 1;
    assert!(matches!(cli.extension_pages_dispatch(changed).await,
        Err(alcomd_client::ClientError::Remote(error)) if error.code == error_code::IDEMPOTENCY_CONFLICT));
    task.idempotency_key = "fresh_task".into();
    assert!(matches!(cli.extension_pages_dispatch(task).await,
        Err(alcomd_client::ClientError::Remote(error)) if error.code == error_code::EXTENSION_PAGE_SESSION_STALE));
    let saved = cli
        .extension_cli_commands_invoke(command(&path, 0, "one"))
        .await
        .expect("CLI receipt after withdrawal");
    assert!(saved.replayed);
    assert_eq!(saved.execution_id, first.execution_id);
    let saved = mcp
        .extension_mcp_tools_call(tool(&path, 0, "one"))
        .await
        .expect("MCP receipt after withdrawal");
    assert!(saved.replayed);
    assert_eq!(saved.execution_id, other.execution_id);
    assert!(
        cli.extension_cli_commands_invoke(command(&path, 0, "new"))
            .await
            .is_err()
    );
    assert!(
        mcp.extension_mcp_tools_call(tool(&path, 0, "new"))
            .await
            .is_err()
    );
    assert_eq!(
        gui.extension_get(ID.into())
            .await
            .expect("stopped provider")
            .extension
            .runtime_state,
        ExtensionRuntimeState::Stopped
    );
    let disabled = gui
        .extension_get(ID.into())
        .await
        .expect("disabled")
        .extension;
    gui.extension_enable(ExtensionEnableParams {
        recover: false,
        onboarding: false,
        extension_id: ID.into(),
        expected_revision: disabled.revision,
        idempotency_key: "enable_again".into(),
    })
    .await
    .expect("enable new generation");
    let reopened = gui
        .extension_pages_open(ExtensionPagesOpenParams {
            extension_id: ID.into(),
            page_id: "about".into(),
            locale: "en".into(),
        })
        .await
        .expect("new backend session");
    gui.extension_disable(disable)
        .await
        .expect("old disable receipt");
    let refreshed = gui
        .extension_pages_refresh(ExtensionPagesRefreshParams {
            extension_id: ID.into(),
            page_id: reopened.page_id.clone(),
            session_id: reopened.session_id.clone(),
        })
        .await
        .expect("old disable must not stop the new backend");
    assert_eq!(refreshed.session_id, reopened.session_id);
    let mut malformed = action(&refreshed, &path, "duplicate_ids", "invalid");
    malformed.values.clear();
    let rejected = gui
        .extension_pages_dispatch(malformed.clone())
        .await
        .expect("accepted work survives invalid output");
    assert!(rejected.operation_id.is_some());
    assert!(
        matches!(rejected.nodes.as_slice(), [PageNode::Error { text, .. }] if text == error_code::EXTENSION_PAGE_INVALID)
    );
    assert_eq!(
        cli.extension_pages_dispatch(malformed)
            .await
            .expect("invalid output receipt"),
        rejected
    );
    let refreshed = gui
        .extension_pages_refresh(ExtensionPagesRefreshParams {
            extension_id: ID.into(),
            page_id: reopened.page_id.clone(),
            session_id: reopened.session_id.clone(),
        })
        .await
        .expect("restore controls after invalid output");
    assert!(refreshed.revision > rejected.revision);
    let mut crash = action(&refreshed, &path, "interrupt", "crash");
    crash.values.clear();
    let interrupted = gui
        .extension_pages_dispatch(crash.clone())
        .await
        .expect("accepted work survives backend exit");
    assert!(interrupted.operation_id.is_some());
    assert!(
        matches!(interrupted.nodes.as_slice(), [PageNode::Error { text, .. }] if text == "write_outcome_unknown")
    );
    assert_eq!(
        cli.extension_pages_dispatch(crash)
            .await
            .expect("interrupted receipt"),
        interrupted
    );
    drop((gui, cli, mcp));
    let _ = stop.send(());
    daemon
        .await
        .expect("isolated Core request")
        .expect("valid fixture");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "requires a reviewed ALCOMD_DISCORD_TEST_PACKAGE and no active editors"]
async fn discord_follows_core_without_preventing_idle_exit() {
    const DISCORD: &str = "com.vrclearn.alcomd-discord-presence";
    let archive =
        PathBuf::from(std::env::var_os("ALCOMD_DISCORD_TEST_PACKAGE").expect("local build"));
    let fixture = Fixture::new();
    let (ipc, config) = isolated_ipc(&fixture.path);
    let data = fixture.path.join("data");
    fs::create_dir(&data).expect("isolated data");
    let (_stop, shutdown) = oneshot::channel::<()>();
    let daemon =
        alcomd_core::test_support::start_with_data_until(ipc, DataConfig::isolated(data), async {
            let _ = shutdown.await;
        })
        .await
        .expect("isolated Core");
    let gui_config = config
        .clone()
        .with_client_name(alcomd_platform::PRODUCT_CLIENT_NAMES[0]);
    let mut gui = AlcomdClient::connect(gui_config.clone())
        .await
        .expect("connect");
    let sessions = gui
        .unity_sessions_current(UnitySessionsCurrentParams {})
        .await
        .expect("session observation");
    assert_eq!(sessions.editor_count, 0, "only run the offline scenario");
    assert!(sessions.current_session.is_none());
    install(&mut gui, &archive, DISCORD, 1, ExtensionRunMode::OnDemand).await;
    let installed = gui
        .extension_get(DISCORD.into())
        .await
        .expect("record")
        .extension;
    assert_eq!(installed.runtime_state, ExtensionRuntimeState::Stopped);
    async fn save(gui: &mut AlcomdClient, mode: ExtensionRunMode, key: &str) {
        let page = gui
            .extension_pages_open(ExtensionPagesOpenParams {
                extension_id: DISCORD.into(),
                page_id: "presence".into(),
                locale: "zh-CN".into(),
            })
            .await
            .expect("settings");
        let request = ExtensionPagesDispatchParams {
            extension_id: DISCORD.into(),
            page_id: page.page_id.clone(),
            session_id: page.session_id.clone(),
            expected_revision: page.revision,
            action: "save".into(),
            idempotency_key: key.into(),
            values: BTreeMap::from([
                ("show".into(), json!(mode != ExtensionRunMode::OnDemand)),
                ("project".into(), json!(false)),
                ("version".into(), json!(false)),
                ("count".into(), json!(false)),
                ("custom".into(), json!("")),
            ]),
        };
        gui.extension_pages_dispatch(request)
            .await
            .expect("change lifetime");
        assert!(
            gui.extension_pages_close(ExtensionPagesCloseParams {
                extension_id: DISCORD.into(),
                page_id: page.page_id,
                session_id: page.session_id,
            })
            .await
            .expect("close")
            .closed
        );
    }
    async fn wait_state(client: &mut AlcomdClient, expected: ExtensionRuntimeState) {
        tokio::time::timeout(Duration::from_secs(8), async {
            loop {
                if client
                    .extension_get(DISCORD.into())
                    .await
                    .expect("read runtime state")
                    .extension
                    .runtime_state
                    == expected
                {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        })
        .await
        .expect("state transition");
    }
    async fn background(client: &mut AlcomdClient, enabled: bool) {
        let settings = client.settings_get().await.expect("settings");
        assert_ne!(settings.settings.window.run_in_background, enabled);
        client
            .settings_update(SettingsUpdateParams {
                idempotency_key: format!("background-{enabled}"),
                expected_revision: settings.revision,
                update: SettingsUpdate {
                    window: Some(WindowSettingsUpdate {
                        run_in_background: Some(enabled),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
            })
            .await
            .expect("background setting");
    }
    save(&mut gui, ExtensionRunMode::FollowCore, "display-on").await;
    let mut cli = AlcomdClient::connect(
        config
            .clone()
            .with_client_name(alcomd_platform::PRODUCT_CLIENT_NAMES[1]),
    )
    .await
    .expect("connect CLI");
    assert_eq!(
        cli.extension_get(DISCORD.into())
            .await
            .expect("read activity mode")
            .extension
            .run_mode,
        ExtensionRunMode::FollowCore
    );
    let other = AlcomdClient::connect(gui_config.clone())
        .await
        .expect("connect second GUI");
    drop(gui);
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(
        cli.extension_get(DISCORD.into())
            .await
            .expect("check second GUI")
            .extension
            .runtime_state,
        ExtensionRuntimeState::Running
    );
    drop(other);
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(
        cli.extension_get(DISCORD.into())
            .await
            .expect("last GUI disconnected")
            .extension
            .runtime_state,
        ExtensionRuntimeState::Running
    );
    let mut gui = AlcomdClient::connect(gui_config)
        .await
        .expect("reconnect GUI");
    wait_state(&mut cli, ExtensionRuntimeState::Running).await;
    save(&mut gui, ExtensionRunMode::OnDemand, "display-off").await;
    assert_eq!(
        cli.extension_get(DISCORD.into())
            .await
            .expect("read on-demand mode")
            .extension
            .run_mode,
        ExtensionRunMode::OnDemand
    );
    tokio::time::sleep(Duration::from_secs(31)).await;
    wait_state(&mut cli, ExtensionRuntimeState::Stopped).await;
    save(&mut gui, ExtensionRunMode::FollowCore, "follow-core").await;
    background(&mut cli, true).await;
    drop(gui);
    drop(cli);
    tokio::time::sleep(Duration::from_secs(32)).await;
    let mut cli = AlcomdClient::connect(config)
        .await
        .expect("background Core");
    let live = cli
        .extension_get(DISCORD.into())
        .await
        .expect("read running extension")
        .extension;
    assert_eq!(live.runtime_state, ExtensionRuntimeState::Running);
    assert_eq!(live.run_mode, ExtensionRunMode::FollowCore);
    cli.extension_disable(ExtensionLifecycleParams {
        extension_id: DISCORD.into(),
        expected_revision: live.revision,
        idempotency_key: "disable-follow".into(),
    })
    .await
    .expect("disable extension");
    wait_state(&mut cli, ExtensionRuntimeState::Stopped).await;
    let disabled = cli
        .extension_get(DISCORD.into())
        .await
        .expect("read disabled record")
        .extension;
    cli.extension_enable(ExtensionEnableParams {
        recover: false,
        onboarding: false,
        extension_id: DISCORD.into(),
        expected_revision: disabled.revision,
        idempotency_key: "resume-follow".into(),
    })
    .await
    .expect("enable extension");
    wait_state(&mut cli, ExtensionRuntimeState::Running).await;
    background(&mut cli, false).await;
    drop(cli);
    tokio::time::timeout(Duration::from_secs(10), daemon)
        .await
        .expect("extension must not pin Core")
        .expect("daemon task")
        .expect("normal shutdown");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn extension_operation_survives_disconnect_until_terminal_state() {
    let fixture = Fixture::new();
    let archive = fixture.path.join("task.alcomdextension");
    fixture_package::package(&archive, false);
    let (ipc, config) = isolated_ipc(&fixture.path);
    let data = fixture.path.join("data");
    fs::create_dir(&data).expect("create data directory");
    let daemon = alcomd_core::test_support::start_with_data_until(
        ipc,
        DataConfig::isolated(data),
        std::future::pending(),
    )
    .await
    .expect("start isolated Core");
    let mut cli = AlcomdClient::connect(config.clone())
        .await
        .expect("connect CLI");
    install(
        &mut cli,
        &archive,
        fixture_package::ID,
        0,
        ExtensionRunMode::OnDemand,
    )
    .await;
    let call = cli
        .extension_cli_commands_invoke(ExtensionCliCommandsInvokeParams {
            extension_id: fixture_package::ID.into(),
            name: "echo".into(),
            catalog_fingerprint: None,
            arguments: json!({"text":"deferred-task"}),
        })
        .await
        .expect("start deferred task");
    let operation = call.data["operationId"]
        .as_str()
        .expect("registered operation")
        .to_owned();
    drop(cli);
    tokio::time::sleep(Duration::from_secs(2)).await;
    let mut observer = AlcomdClient::connect(config)
        .await
        .expect("task kept Core alive");
    let running = observer
        .operation_get(operation.clone())
        .await
        .expect("read running operation");
    assert_eq!(running.state, OperationState::Running);
    let summary = running.progress.expect("weighted summary");
    assert_eq!(summary.overall_percent, Some(55));
    assert_eq!(summary.unit, Some(alcomd_protocol::ProgressUnit::Tasks));
    assert_eq!((summary.completed, summary.total), (Some(1), Some(2)));
    assert!(summary.children.is_empty());
    let progress = observer
        .operation_get_with_items(operation.clone())
        .await
        .expect("read child progress")
        .progress
        .expect("detailed progress");
    assert_eq!(progress.revision, summary.revision);
    assert_eq!(progress.children.len(), 2);
    assert_eq!(progress.children[0].title, "Read");
    assert_eq!(progress.children[0].percent, Some(40));
    assert_eq!(progress.children[1].percent, Some(100));
    tokio::time::timeout(Duration::from_secs(6), async {
        loop {
            let state = observer
                .operation_get(operation.clone())
                .await
                .expect("read task progress")
                .state;
            if state != OperationState::Running {
                assert_eq!(state, OperationState::Succeeded);
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .expect("task finished");
    drop(observer);
    tokio::time::timeout(Duration::from_secs(10), daemon)
        .await
        .expect("idle shutdown")
        .expect("daemon task")
        .expect("normal shutdown");
}
