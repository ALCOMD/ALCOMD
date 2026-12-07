use super::*;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn transport_host_reads_only_current_granted_groups_and_revokes_old_ui_lease() {
    verify_observer_grants(
        include_bytes!("../../../../crates/alcomd-testing/fixtures/m8/mcp-transport-v1.wasm"),
        "alcomd:mcp-transport/observations@1.0.0",
        "mcp.subscription-streams.read",
        "transport_error=permission_denied",
        "connections=false requests=false streams=true coverageIncomplete=true",
    )
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn runtime_host_reads_only_current_granted_groups_and_revokes_old_ui_lease() {
    verify_observer_grants(
        include_bytes!("../../../../crates/alcomd-testing/fixtures/m8/mcp-runtime-v1.wasm"),
        "alcomd:mcp-runtime/observations@1.0.0",
        "mcp.connections.read",
        "runtime_error=permission_denied",
        "runtime connections=true requests=false connectionsTracked=0 requestsTracked=0",
    )
    .await;
}

async fn verify_observer_grants(
    component: &[u8],
    interface: &str,
    permission: &str,
    denied_text: &str,
    authorized_text: &str,
) {
    let _serial = RPC_TEST_LOCK.lock().await;
    let fixture = TestDirectory::new();
    let runtime = fixture.path().join("runtime");
    let data = fixture.path().join("data");
    fs::create_dir(&runtime).expect("runtime");
    fs::create_dir(&data).expect("fresh data");
    let package = fixture.path().join("observation.alcomdextension");
    create_package_with_interfaces(
        &package,
        component,
        "Read-only observation fixture",
        portable_ui_profile(&[], &[permission]),
        &[interface],
        "AGPL-3.0-only",
    );
    let (ipc, config) = isolated_ipc(runtime);
    let shutdown = Arc::new(AtomicBool::new(false));
    let daemon = alcomd_daemon::test_support::start_with_data_until(
        ipc,
        DataConfig::isolated(data),
        wait_for_shutdown(Arc::clone(&shutdown)),
    )
    .await
    .expect("isolated Core");
    let mut owner = connect_with_retry(config).await;
    let plan = owner
        .extension_plan_install(ExtensionPlanInstallParams {
            source_kind: ExtensionSourceKind::LocalOwnerSelected,
            package_path: package.to_string_lossy().into_owned(),
            expected_revision: 0,
        })
        .await
        .expect("real installation plan")
        .plan;
    let installed = owner
        .extension_apply_install(alcomd_protocol::ExtensionInstallApplyParams {
            consent: alcomd_protocol::ExtensionInstallConsent {
                plan_fingerprint: plan.plan_fingerprint.clone(),
                installation_terms_accepted: false,
                required_permissions_accepted: false,
            },
            plan_id: plan.plan_id,
            idempotency_key: "observer-install".into(),
        })
        .await
        .expect("explicit install");
    assert_eq!(
        wait_for_terminal(&mut owner, &installed.operation_id).await,
        OperationState::Succeeded
    );
    let extension = owner
        .extension_get("dev.alcomd.fixture".into())
        .await
        .expect("installed")
        .extension;
    let permissions = owner
        .extension_permissions_list(alcomd_protocol::ExtensionPermissionsListParams {
            extension_id: extension.extension_id.clone(),
            cursor: None,
            limit: Some(64),
        })
        .await
        .expect("current catalog");
    assert_eq!(
        permissions.available_permissions,
        alcomd_application::EXTENSION_PERMISSIONS
    );
    assert!(
        permissions
            .available_permissions
            .iter()
            .any(|p| p == permission)
    );
    assert!(permissions.grants.is_empty());
    owner
        .extension_enable(ExtensionLifecycleParams {
            extension_id: extension.extension_id.clone(),
            expected_revision: extension.revision,
            idempotency_key: "observer-enable".into(),
        })
        .await
        .expect("optional permissions do not block startup");
    let opened = owner
        .extension_ui_open(ExtensionUiOpenParams {
            extension_id: extension.extension_id.clone(),
            locale: "en-US".into(),
        })
        .await
        .expect("real new-WIT Host render");
    assert!(
        serde_json::to_string(&opened.snapshot.document)
            .expect("document")
            .contains(denied_text)
    );
    let grant = owner
        .extension_set_grant(ExtensionGrantParams {
            extension_id: extension.extension_id.clone(),
            permission: permission.into(),
            resource_kind: "Global".into(),
            resource_id: "*".into(),
            expected_grant_revision: permissions.grant_revision,
            idempotency_key: "observer-grant-read".into(),
        })
        .await
        .expect("exact independent stream permission");
    assert!(
        owner
            .extension_ui_refresh(ExtensionUiRefreshParams {
                session_id: opened.session.session_id,
                expected_snapshot_revision: opened.snapshot.snapshot_revision
            })
            .await
            .is_err(),
        "grant revision invalidates old UI authority"
    );
    let page = owner
        .extension_ui_open(ExtensionUiOpenParams {
            extension_id: extension.extension_id.clone(),
            locale: "en-US".into(),
        })
        .await
        .expect("new lease");
    assert!(
        serde_json::to_string(&page.snapshot.document)
            .expect("document")
            .contains(authorized_text)
    );
    owner
        .extension_revoke_grant(ExtensionGrantParams {
            extension_id: extension.extension_id.clone(),
            permission: permission.into(),
            resource_kind: "Global".into(),
            resource_id: "*".into(),
            expected_grant_revision: grant.grant_revision,
            idempotency_key: "observer-revoke-read".into(),
        })
        .await
        .expect("revoke");
    assert!(
        owner
            .extension_ui_refresh(ExtensionUiRefreshParams {
                session_id: page.session.session_id,
                expected_snapshot_revision: page.snapshot.snapshot_revision
            })
            .await
            .is_err(),
        "revoked lease cannot read"
    );
    let page = owner
        .extension_ui_open(ExtensionUiOpenParams {
            extension_id: extension.extension_id,
            locale: "en-US".into(),
        })
        .await
        .expect("revoked optional page stays usable");
    assert!(
        serde_json::to_string(&page.snapshot.document)
            .expect("document")
            .contains(denied_text)
    );
    drop(owner);
    shutdown.store(true, Ordering::Release);
    tokio::time::timeout(Duration::from_secs(5), daemon)
        .await
        .expect("stop deadline")
        .expect("Core join")
        .expect("Core stop");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn runtime_snapshot_rpc_tracks_live_calls_disconnect_and_restart() {
    let _serial = RPC_TEST_LOCK.lock().await;
    let fixture = TestDirectory::new();
    let runtime = fixture.path().join("runtime");
    let data = fixture.path().join("data");
    fs::create_dir(&runtime).expect("runtime directory");
    fs::create_dir(&data).expect("isolated data directory");
    let (ipc, config) = isolated_ipc(runtime);
    let shutdown = Arc::new(AtomicBool::new(false));
    let daemon = alcomd_daemon::test_support::start_with_data_until(
        ipc.clone(),
        DataConfig::isolated(data.clone()),
        wait_for_shutdown(Arc::clone(&shutdown)),
    )
    .await
    .expect("isolated Core");
    let mut owner = connect_with_retry(config.clone()).await;
    let initial = owner
        .mcp_runtime_snapshot(Default::default())
        .await
        .expect("negotiated real capability");
    assert_eq!(
        initial
            .connections
            .expect("owner connections")
            .total_tracked,
        0
    );
    let mut connections = Vec::new();
    for _ in 0..2 {
        connections.push(connect_with_retry(config.clone().with_mcp_local()).await);
    }
    let current = wait_runtime_connections(&mut owner, 2).await;
    let rows = current.connections.expect("live connections");
    assert_ne!(rows.items[0].connection_id, rows.items[1].connection_id);
    assert_eq!(current.requests.expect("requests").total_tracked, 0);
    let limited = owner
        .mcp_runtime_snapshot(alcomd_protocol::McpRuntimeSnapshotParams { limit: Some(1) })
        .await
        .expect("bounded group");
    let rows = limited.connections.expect("limited connections");
    assert_eq!(rows.total_tracked, 2);
    assert_eq!(rows.items.len(), 1);
    assert!(rows.truncated);
    assert!(
        matches!(owner.mcp_runtime_snapshot(alcomd_protocol::McpRuntimeSnapshotParams {limit:Some(0)}).await,Err(ClientError::Remote(error)) if error.code=="invalid_request")
    );
    let observed = connections[0]
        .mcp_runtime_snapshot(Default::default())
        .await
        .expect("MCP connection sees the same read-only runtime");
    assert_eq!(
        observed
            .connections
            .expect("connection group")
            .total_tracked,
        2
    );
    let gate = daemon.hold_next_runtime_project_list().await;
    let mut active = connections.pop().expect("active client");
    let read = tokio::spawn(async move {
        active
            .projects_list(None, None)
            .await
            .expect("real MCP project read");
        active
    });
    tokio::time::timeout(Duration::from_secs(5), gate.entered())
        .await
        .expect("wait for active call");
    let activity = owner
        .mcp_runtime_snapshot(Default::default())
        .await
        .expect("snapshot during call")
        .requests
        .expect("requests");
    assert_eq!(activity.total_tracked, 1);
    assert_eq!(
        serde_json::to_value(&activity.items[0]).expect("typed observation")["method"],
        "projects.list"
    );
    gate.release();
    let active = read.await.expect("complete project read");
    drop(active);
    wait_runtime_connections(&mut owner, 1).await;
    drop(connections);
    wait_runtime_connections(&mut owner, 0).await;
    drop(owner);
    shutdown.store(true, Ordering::Release);
    daemon.await.expect("daemon task").expect("shutdown");
    let restart = Arc::new(AtomicBool::new(false));
    let daemon = alcomd_daemon::test_support::start_with_data_until(
        ipc,
        DataConfig::isolated(data),
        wait_for_shutdown(Arc::clone(&restart)),
    )
    .await
    .expect("same isolated data restart");
    let mut owner = connect_with_retry(config).await;
    let fresh = owner
        .mcp_runtime_snapshot(Default::default())
        .await
        .expect("fresh observations");
    assert_ne!(initial.instance_id, fresh.instance_id);
    assert_eq!(
        fresh.connections.expect("fresh connections").total_tracked,
        0
    );
    assert_eq!(fresh.requests.expect("fresh calls").total_tracked, 0);
    restart.store(true, Ordering::Release);
    daemon
        .await
        .expect("restarted task")
        .expect("restart shutdown");
}

async fn wait_runtime_connections(
    owner: &mut AlcomdClient,
    expected: u32,
) -> alcomd_protocol::McpRuntimeSnapshotResult {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        let snapshot = owner
            .mcp_runtime_snapshot(Default::default())
            .await
            .expect("real snapshot");
        if snapshot
            .connections
            .as_ref()
            .expect("owner connection group")
            .total_tracked
            == expected
        {
            return snapshot;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "physical connection cleanup did not converge"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}
