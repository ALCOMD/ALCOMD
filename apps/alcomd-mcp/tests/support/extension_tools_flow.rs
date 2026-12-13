//! Real native backend -> frozen SDK -> STDIO/HTTP -> real Core transactions.
use super::*;
#[path = "../../../../crates/alcomd-testing/fixtures/m8/mcp_package.rs"]
mod native_entries;
pub(super) use native_entries::package;
use native_entries::{ID, declarations};

real_core_test! {
async fn mcp_installs_directly_and_recovers_its_original_receipt() {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/mcp-direct-install")
        .join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(&root).expect("isolated workspace");
    let root = root.canonicalize().expect("fixture directory");
    let path = root.join("package.alcomdextension");
    package(&path, true);
    let core = CoreConfiguration::new();
    let (signal, stopped) = tokio::sync::oneshot::channel();
    let daemon = alcomd_daemon::test_support::start_with_data_until(
        core.ipc.clone(),
        DataConfig::isolated(root.join("data")),
        async {
            let _ = stopped.await;
        },
    )
    .await
    .expect("isolated Core");
    let mut owner = AlcomdClient::connect(core.client.clone())
        .await
        .expect("native client");
    let client = sdk(None, &core).await;
    let mut trace = vec![];
    let tools = client.list_all_tools().await.expect("management catalogue");
    assert!(
        tools
            .iter()
            .any(|tool| tool.name == "alcomd_apply_extension_install")
    );
    assert!(tools.iter().any(|tool|tool.name=="alcomd_install_extension"));
    assert!(tools.iter().any(|tool|tool.name=="alcomd_update_extension"));
    let submit = json!({"package_path":path,"idempotency_key":"direct-install"});
    let accepted = data(
        call(
            &client,
            &mut trace,
            "install_extension",
            submit.clone(),
        )
        .await
        .expect("install package"),
    );
    let replay = data(
        call(&client, &mut trace, "install_extension", submit)
            .await
            .expect("recover original task"),
    );
    assert_eq!(replay["operation_id"], accepted["operation_id"]);
    assert_eq!(replay["replayed"], true);
    let mut principal = AlcomdClient::connect(core.client.clone().with_mcp_local())
        .await
        .expect("MCP principal");
    wait(
        &mut principal,
        accepted["operation_id"].as_str().expect("operation"),
    )
    .await;
    assert_eq!(
        owner
            .extension_get(ID.into())
            .await
            .expect("installed")
            .extension
            .desired_state,
        ExtensionDesiredState::InstalledDisabled
    );
    let update = json!({"extension_id":ID,"package_path":path,"data_choice":"reuse","idempotency_key":"direct-update"});
    let updated = data(call(&client,&mut trace,"update_extension",update.clone()).await.expect("direct update"));
    wait(&mut principal,updated["operation_id"].as_str().expect("update operation")).await;
    let replay = data(call(&client,&mut trace,"update_extension",update).await.expect("retry update"));
    assert_eq!(updated["operation_id"],replay["operation_id"]);
    assert_eq!(replay["replayed"],true);
    stop(client).await;
    drop((owner, principal));
    signal.send(()).expect("shutdown");
    daemon.await.expect("join").expect("shutdown Core");
}
}
fn public(local: &str) -> String {
    alcomd_application::tool_public_name(ID, local)
}
pub(super) async fn ext(client: &Sdk, name: &str, args: Value) -> CallToolResult {
    match tokio::time::timeout(
        Duration::from_secs(30),
        client.call_tool_once(
            CallToolRequestParams::new(public(name)).with_arguments(
                args.as_object()
                    .expect("valid isolated Provider fixture")
                    .clone(),
            ),
        ),
    )
    .await
    .expect("provider deadline")
    .unwrap_or_else(|e| panic!("Provider {name} protocol failure: {e}"))
    {
        CallToolResponse::Complete(result) => result,
        _ => panic!("no session/tasks/MRTR"),
    }
}
async fn wait(owner: &mut AlcomdClient, id: &str) {
    for _ in 0..500 {
        let op = owner
            .operation_get(id.into())
            .await
            .expect("valid isolated Provider fixture");
        match op.state {
            OperationState::Succeeded => return,
            OperationState::Failed | OperationState::Cancelled => {
                panic!("real Operation failed: {:?}", op.error_code)
            }
            _ => tokio::time::sleep(Duration::from_millis(20)).await,
        }
    }
    panic!("operation deadline")
}
async fn wait_for_crash(owner: &mut AlcomdClient, quarantined: bool) {
    tokio::time::timeout(Duration::from_secs(12), async {
        loop {
            let record = owner
                .extension_get(ID.into())
                .await
                .expect("runtime state")
                .extension;
            if (quarantined && record.quarantine_state == ExtensionQuarantineState::Quarantined)
                || (!quarantined && record.runtime_state != ExtensionRuntimeState::Running)
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("record process exit");
}

real_core_test! {
async fn frozen_sdk_extension_tools_real_native_backend_and_core_receipts() {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/m8-extension-provider-tests")
        .join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(&root).expect("valid isolated Provider fixture");
    let root = root
        .canonicalize()
        .expect("valid isolated Provider fixture");
    let data_root = root.join("data");
    std::fs::create_dir(&data_root).expect("valid isolated Provider fixture");
    let core = CoreConfiguration::new();
    let daemon = alcomd_daemon::test_support::start_with_data_until(
        core.ipc.clone(),
        DataConfig::isolated(data_root.clone()),
        std::future::pending(),
    )
    .await
    .expect("exclusive isolated Core");
    let mut owner = AlcomdClient::connect(core.client.clone())
        .await
        .expect("valid isolated Provider fixture");
    let path = root.join("provider.alcomdextension");
    package(&path, false);
    let request = ExtensionPlanInstallParams {
        source_kind: ExtensionSourceKind::LocalOwnerSelected,
        package_path: path.to_string_lossy().into_owned(),
        expected_revision: 0,
        enable: false,
        data_choice: None,
    };
    let plan = owner
        .extension_plan_install(request)
        .await
        .expect("native plan")
        .plan;
    let count = declarations()["tools"]
        .as_array()
        .expect("declarations")
        .len();
    assert_eq!(plan.mcp_tools.len(), count);
    assert_eq!(plan.cli_commands.len(), count);
    let install = owner
        .extension_apply_install(alcomd_protocol::ExtensionInstallApplyParams {
            plan_id: plan.plan_id,
            idempotency_key: "install-provider".into(),
        })
        .await
        .expect("valid isolated Provider fixture");
    wait(&mut owner, &install.operation_id).await;
    let record = owner
        .extension_get(ID.into())
        .await
        .expect("valid isolated Provider fixture")
        .extension;
    let sa = sdk(None, &core).await;
    let sb = sdk(None, &core).await;
    let mut management_trace = Vec::new();
    let shared = call(
        &sa,
        &mut management_trace,
        "get_extension",
        json!({"extension_id": ID}),
    )
    .await
    .expect("authenticated operator can inspect the shared installation")
    .structured_content
    .expect("complete reply");
    assert_eq!(shared["data"]["extension"]["extension_id"], ID);
    assert_eq!(shared["data"]["extension"]["revision"], record.revision);
    let account_b = core.client.clone().with_mcp_local();
    let mut operator_b = AlcomdClient::connect(account_b)
        .await
        .expect("authenticated second operator");
    let removal = operator_b
        .extension_plan_uninstall(alcomd_protocol::ExtensionPlanUninstallParams {
            extension_id: ID.into(),
            expected_revision: record.revision,
            data_disposition: alcomd_protocol::ExtensionDataDisposition::RetainData,
        })
        .await
        .expect("shared installation removable by second operator")
        .plan;
    assert!(
        owner
            .extension_apply_uninstall(alcomd_protocol::ExtensionApplyParams {
                plan_id: removal.plan_id.clone(),
                idempotency_key: "foreign-uninstall-plan".into(),
            })
            .await
            .is_err(),
        "plan belongs to its actual caller"
    );
    let initial = sa.list_all_tools().await.expect("built-in directory");
    assert!(initial.iter().any(|tool| tool.name == "alcomd_get_project"));
    assert!(initial.iter().all(|tool| tool.name != public("echo")));
    let mut subscription = sa
        .listen(
            rmcp::model::SubscriptionFilter::builder()
                .tools_list_changed()
                .build(),
        )
        .await
        .expect("catalogue subscription before publication");
    let enabled = operator_b
        .extension_enable(ExtensionEnableParams {
            recover: false,
            onboarding: false,
            extension_id: ID.into(),
            expected_revision: record.revision,
            idempotency_key: "enable-no-background".into(),
        })
        .await
        .expect("valid isolated Provider fixture")
        .extension;
    let stale = operator_b
        .extension_apply_uninstall(alcomd_protocol::ExtensionApplyParams {
            plan_id: removal.plan_id,
            idempotency_key: "stale-shared-removal".into(),
        })
        .await;
    assert!(
        matches!(stale, Err(alcomd_client::ClientError::Remote(error)) if error.code=="extension_plan_stale" || error.code=="revision_conflict")
    );
    assert_eq!(enabled.desired_state, ExtensionDesiredState::Enabled);
    assert_eq!(enabled.runtime_state, ExtensionRuntimeState::Stopped);

    assert!(matches!(
        tokio::time::timeout(Duration::from_secs(4), subscription.next())
            .await
            .expect("provider publication notice")
            .expect("SSE event"),
        Some(rmcp::model::ServerNotification::ToolListChangedNotification(_))
    ));
    subscription
        .cancel()
        .await
        .expect("close only the subscription");
    let stale = ext(&sa, "echo", json!({"text":"before rediscovery"})).await;
    error(stale, "revision_conflict");
    let visible = sa
        .list_all_tools()
        .await
        .expect("valid isolated Provider fixture");
    let echo_schema = &visible
        .iter()
        .find(|t| t.name == public("echo"))
        .expect("echo registered")
        .input_schema;
    let catalog = echo_schema["properties"]["catalog_fingerprint"]["const"]
        .as_str()
        .expect("catalogue snapshot");
    assert_eq!(catalog.len(), 64);
    assert!(visible.iter().any(|t| t.name == public("projects")));
    let projects = ext(&sa, "projects", json!({})).await;
    assert_ne!(projects.is_error, Some(true));
    let cli_commands = owner
        .extension_cli_commands_list(alcomd_protocol::ExtensionCliCommandsListParams {
            extension_id: Some(ID.into()),
            ..Default::default()
        })
        .await
        .expect("discover native CLI commands");
    assert!(
        cli_commands
            .commands
            .iter()
            .any(|entry| entry.name == "projects")
    );
    let call_cli =
        |name: &str, arguments: Value| alcomd_protocol::ExtensionCliCommandsInvokeParams {
            extension_id: ID.into(),
            catalog_fingerprint: Some(cli_commands.catalog_fingerprint.clone()),
            name: name.into(),
            arguments,
        };
    let command = owner
        .extension_cli_commands_invoke(call_cli("echo", json!({"text":"actual native code"})))
        .await
        .expect("CLI dispatch");
    assert_eq!(command.data, json!({"cli":"actual native code"}));
    let job = owner.extension_cli_commands_invoke(call_cli("job",json!({"idempotency_key":"independent-job"})))
        .await.expect("independent native job");
    assert_eq!(job.error,None);
    assert_eq!(job.operation_ids.len(),1);
    assert_eq!(job.data["operationId"],job.operation_ids[0]);
    let operation = owner.operation_get(job.operation_ids[0].clone()).await.expect("task receipt");
    assert_eq!(operation.kind,"extensions.invoke");
    assert_eq!(operation.state,alcomd_protocol::OperationState::Succeeded);
    assert_eq!(operation.result.expect("reported by backend")["source"],"extension_report");
    let echo = ext(&sa, "echo", json!({"text":"actual native code"})).await;
    assert_ne!(echo.is_error, Some(true));
    let echo = echo
        .structured_content
        .expect("valid isolated Provider fixture");
    assert_eq!(echo["data"]["text"], "actual native code");
    assert!(
        echo["operationIds"]
            .as_array()
            .expect("operation IDs")
            .is_empty()
    );
    let execution_id = echo["executionId"].as_str().expect("execution ID");
    let summary = owner
        .logs_read(LogsReadParams {
            filter: Some(LogFilter {
                related_execution_id: Some(execution_id.to_owned()),
                ..Default::default()
            }),
            ..Default::default()
        })
        .await
        .expect("associated history");
    assert_eq!(summary.entries.len(), 3);
    assert_eq!(summary.entries[1].source, LogSource::ExtensionReport);
    assert!(
        summary
            .entries
            .iter()
            .all(|e| e.details.is_none() && e.principal_id == "mcp:local")
    );
    let invalid = ext(&sa, "echo", json!({"text":42})).await;
    assert_eq!(invalid.is_error, Some(true));
    assert!(
        owner
            .extension_cli_commands_invoke(call_cli("projects", json!({})))
            .await
            .expect("native CLI command")
            .error
            .is_none()
    );
    let all = sa
        .list_tools(None)
        .await
        .expect("valid isolated Provider fixture");
    assert_eq!(all.tools.len(), 16);
    let next = all
        .next_cursor
        .clone()
        .expect("combined directory paginated");
    let remainder = sa
        .list_tools(Some(
            rmcp::model::PaginatedRequestParams::default().with_cursor(Some(next.clone())),
        ))
        .await
        .expect("valid isolated Provider fixture");
    let published = sa.list_all_tools().await.expect("complete catalogue");
    assert_eq!(
        published.len(),
        initial.len()
            + declarations()["tools"]
                .as_array()
                .expect("declared tools")
                .len()
    );
    assert!(!remainder.tools.is_empty());
    for name in [
        "alcomd_list_package_sources",
        "alcomd_search_packages",
        "alcomd_get_package",
        "alcomd_plan_package_install",
        "alcomd_plan_package_reinstall",
        "alcomd_plan_package_changes",
        "alcomd_list_operations",
        "alcomd_list_repositories",
        "alcomd_inspect_repository",
    ] {
        assert!(
            published.iter().any(|tool| tool.name == name),
            "missing {name}"
        );
    }
    assert_eq!(
        remainder.next_cursor.is_some(),
        all.tools.len() + remainder.tools.len() < published.len()
    );
    assert!(
        sb.list_tools(Some(
            rmcp::model::PaginatedRequestParams::default().with_cursor(Some(next.clone()))
        ))
        .await
        .is_ok(),
        "another MCP connection uses the same caller"
    );
    let denied = ext(
        &sa,
        "project",
        json!({"project_id":uuid::Uuid::new_v4().to_string()}),
    )
    .await;
    assert_eq!(denied.is_error, Some(true));
    let http = HttpFixture::start(&core).await;
    let http_sdk = sdk(Some(&http.url), &core).await;
    let stale = ext(
        &http_sdk,
        "echo",
        json!({"text":"stale","catalog_fingerprint":"f".repeat(64)}),
    )
    .await;
    error(stale, "revision_conflict");
    let http_echo = ext(
        &http_sdk,
        "echo",
        json!({"text":"HTTP provider","catalog_fingerprint":catalog}),
    )
    .await;
    assert_ne!(http_echo.is_error, Some(true));
    let mut operations = Vec::new();
    let mut recovery_args = None;
    operations
        .push(super::direct_https_tools::extension_provider_https(&mut owner, &root, &core).await);
    for fault in [false, true] {
        use rmcp::model::{ClientRequest, Request, ServerResult};
        use rmcp::service::PeerRequestOptions;
        let p = root.join(format!("Fault-{fault}"));
        project(&p, false);
        let registered = owner
            .project_register(alcomd_protocol::ProjectRegisterParams {
                source: alcomd_protocol::ProjectSource::Absolute {
                    path: p.to_string_lossy().into_owned(),
                },
                idempotency_key: format!("fault-project-{fault}"),
            })
            .await
            .expect("valid isolated Provider fixture")
            .project;
        let project_id = registered.project_id.expect("registered project ID");
        let favorited = owner
            .project_set_favorite(ProjectSetFavoriteParams {
                project_id: project_id.clone(),
                favorite: true,
                expected_revision: registered.revision.expect("registered revision"),
                idempotency_key: format!("fault-favorite-{fault}"),
            })
            .await
            .expect("favorite the isolated project")
            .project;
        let details = ext(&sa, "project", json!({"project_id":project_id}))
            .await
            .structured_content
            .expect("authorized host-operations project detail");
        let details = &details["data"]["project"];
        assert_eq!(details["revision"], json!(favorited.revision));
        assert_eq!(
            details["contentRevision"],
            json!(registered.content_revision)
        );
        assert!(details.get("rootPath").is_none());
        let planned=ext(&sa,"plan_remove",json!({"project_id":project_id,"expected_revision":details["contentRevision"],"package_id":"com.example.fixture","idempotency_key":format!("fault-plan-{fault}")})).await.structured_content.expect("valid isolated Provider fixture");
        let plan = &planned["data"];
        let args = json!({"plan_id":plan["planId"],"expected_revision":plan["contentRevision"],"idempotency_key":format!("fault-apply-{fault}"),"confirm":true});
        let risk_sdk = sdk(None, &core).await;
        let gate = daemon.hold_next_mcp_apply_response(fault).await;
        let mut pending = risk_sdk
            .send_cancellable_request(
                ClientRequest::CallToolRequest(Request::new(
                    CallToolRequestParams::new(public("apply")).with_arguments(
                        args.as_object()
                            .expect("valid isolated Provider fixture")
                            .clone(),
                    ),
                )),
                PeerRequestOptions::no_options(),
            )
            .await
            .expect("valid isolated Provider fixture");
        let accepted = tokio::time::timeout(Duration::from_secs(15), gate.accepted())
            .await
            .expect("real provider Apply acceptance before fault");
        assert!(!accepted.replayed);
        if !fault {
            let (_, replacement) = tokio::sync::oneshot::channel();
            let response = std::mem::replace(&mut pending.rx, replacement);
            pending
                .cancel(Some("isolated provider request cancellation".into()))
                .await
                .expect("valid isolated Provider fixture");
            assert!(matches!(
                response.await.expect("valid isolated Provider fixture"),
                Err(ServiceError::Cancelled { .. })
            ));
            gate.release();
        } else {
            gate.release();
            let result = tokio::time::timeout(Duration::from_secs(10), pending.await_response())
                .await
                .expect("valid isolated Provider fixture")
                .expect("valid isolated Provider fixture");
            let ServerResult::CallToolResult(result) = result else {
                panic!("unknown write tool response")
            };
            error(result, "write_outcome_unknown");
        }
        let recovery = sdk(None, &core).await;
        let restored = ext(&recovery, "apply", args).await;
        assert_ne!(restored.is_error, Some(true));
        let restored = restored
            .structured_content
            .expect("valid isolated Provider fixture");
        assert_eq!(restored["operationIds"][0], accepted.operation_id);
        assert_eq!(restored["replayed"], true);
        let mut trace = vec![];
        assert_eq!(
            terminal(&recovery, &mut trace, &accepted.operation_id).await["state"],
            "succeeded"
        );
        assert!(!p.join("Packages/com.example.fixture").exists());
        operations.push(accepted.operation_id);
        stop(recovery).await;
        stop(risk_sdk).await;
    }

    for (index, apply) in [
        "apply",
        "apply_twice",
        "bad_after_apply",
        "apply_pair",
        "crash_after_apply",
    ]
    .into_iter()
    .enumerate()
    {
        let p = root.join(format!("Project-{index}"));
        project(&p, false);
        let record = owner
            .project_register(alcomd_protocol::ProjectRegisterParams {
                source: alcomd_protocol::ProjectSource::Absolute {
                    path: p.to_string_lossy().into_owned(),
                },
                idempotency_key: format!("register-{index}"),
            })
            .await
            .expect("valid isolated Provider fixture")
            .project;
        let args = json!({"project_id":record.project_id,"expected_revision":record.content_revision,"package_id":"com.example.fixture","idempotency_key":format!("plan-{index}")});
        let planned = ext(&sa, "plan_remove", args.clone()).await;
        assert_ne!(
            planned.is_error,
            Some(true),
            "Provider plan fixture {index} failed: {}",
            planned
                .structured_content
                .as_ref()
                .and_then(|result| result.pointer("/error/code"))
                .and_then(Value::as_str)
                .unwrap_or("missing stable error code")
        );
        let planned = planned
            .structured_content
            .expect("valid isolated Provider fixture");
        let effect = &planned["data"];
        assert_eq!(effect["action"], "remove");
        assert!(planned["executionId"].is_string());
        if index == 0 {
            let mut same_caller = AlcomdClient::connect(core.client.clone().with_mcp_local())
                .await
                .expect("same authenticated caller through native command RPC");
            let mut input = call_cli("plan_remove", args.clone());
            input.catalog_fingerprint = None;
            let original = same_caller
                .extension_cli_commands_invoke(input.clone())
                .await
                .expect("independent CLI plan");
            let independent = original.data;
            assert_ne!(independent["planId"], effect["planId"]);
            let restored = same_caller
                .extension_cli_commands_invoke(input)
                .await
                .expect("CLI replay");
            assert!(restored.replayed);
            assert_eq!(restored.data, independent);
        }
        let plan_replay = ext(&sa, "plan_remove", args)
            .await
            .structured_content
            .expect("valid isolated Provider fixture");
        assert_eq!(plan_replay["data"]["planId"], effect["planId"]);
        assert_eq!(plan_replay["replayed"], true);
        let mut args = json!({"plan_id":effect["planId"],"expected_revision":effect["contentRevision"],"idempotency_key":format!("apply-{index}"),"confirm":true});
        let paired = root.join("Second-child");
        if apply == "apply_pair" {
            project(&paired, false);
            let second = owner
                .project_register(ProjectRegisterParams {
                    source: ProjectSource::Absolute {
                        path: paired.to_string_lossy().into_owned(),
                    },
                    idempotency_key: "pair-project".into(),
                })
                .await
                .expect("second child project")
                .project;
            let plan = ext(
                &sa,
                "plan_remove",
                json!({"project_id":second.project_id,"expected_revision":second.content_revision,
                "package_id":"com.example.fixture","idempotency_key":"pair-plan"}),
            )
            .await
            .structured_content
            .expect("second plan");
            args["second_plan_id"] = plan["data"]["planId"].clone();
        }
        recovery_args = Some(args.clone());
        let transport = match index {
            0 => &http_sdk,
            1 => &sb,
            _ => &sa,
        };
        let applied = ext(transport, apply, args.clone()).await;
        assert_eq!(applied.is_error == Some(true), matches!(index, 2 | 4));
        let applied = applied
            .structured_content
            .expect("valid isolated Provider fixture");
        assert_eq!(
            applied["operationIds"]
                .as_array()
                .expect("accepted operations")
                .len(),
            if index == 3 { 2 } else { 1 }
        );
        if index == 3 {
            let second = applied["operationIds"][1]
                .as_str()
                .expect("second operation");
            let mut trace = vec![];
            assert_eq!(
                terminal(&sa, &mut trace, second).await["state"],
                "succeeded"
            );
            assert!(!paired.join("Packages/com.example.fixture").exists());
            operations.push(second.to_string());
        }
        let operation = applied["operationIds"][0]
            .as_str()
            .expect("authoritative accepted operation")
            .to_owned();
        if index != 4 {
            let replay = ext(&sb, apply, args.clone())
                .await
                .structured_content
                .expect("valid isolated Provider fixture");
            assert_eq!(replay["operationIds"], applied["operationIds"]);
            assert_eq!(replay["executionId"], applied["executionId"]);
            assert_eq!(replay["replayed"], true);
        }
        let mut trace = vec![];
        let result = terminal(&sa, &mut trace, &operation).await;
        assert_eq!(result["state"], "succeeded");
        assert!(!p.join("Packages/com.example.fixture").exists());
        if index == 4 {
            wait_for_crash(&mut owner, false).await;
            let restored = ext(&sb, apply, args.clone())
                .await
                .structured_content
                .expect("recover crash");
            assert_eq!(restored["operationIds"], applied["operationIds"]);
            assert_eq!(restored["replayed"], true);
            for last in [false, true] {
                let failed = ext(&sb, "crash", json!({})).await;
                assert_eq!(failed.is_error, Some(true));
                wait_for_crash(&mut owner, last).await;
            }
            assert_eq!(
                owner
                    .extension_get(ID.into())
                    .await
                    .expect("valid isolated Provider fixture")
                    .extension
                    .quarantine_state,
                ExtensionQuarantineState::Quarantined,
                "three genuine provider faults use existing isolation"
            );
            assert!(
                sb.call_tool_once(
                    CallToolRequestParams::new(public("operation")).with_arguments(
                        json!({"operation_id":operation})
                            .as_object()
                            .expect("valid isolated Provider fixture")
                            .clone()
                    )
                )
                .await
                .is_err(),
                "quarantined provider accepts no new call"
            );
        } else {
            let shared = ext(&sb, "operation", json!({"operation_id":operation})).await;
            assert_ne!(shared.is_error, Some(true));
        }
        operations.push(operation);
    }
    let removed = sa
        .list_all_tools()
        .await
        .expect("valid isolated Provider fixture");
    assert!(removed.iter().all(|t| !t.name.starts_with("alcomd_ext_")));
    assert_eq!(removed.len(), initial.len());
    let db = rusqlite::Connection::open_with_flags(
        data_root.join("state.db"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .expect("valid isolated Provider fixture");
    let count: i64 = db
        .query_row(
            "SELECT count(*) FROM operations WHERE owner_principal_id=?1 AND kind='packages.apply'",
            ["mcp:local"],
            |r| r.get(0),
        )
        .expect("valid isolated Provider fixture");
    assert_eq!(count, 9, "no repeated Core Apply");
    let owners: i64 = db
        .query_row(
            "SELECT count(*) FROM projects WHERE owner_principal_id<>'builtin:local-owner'",
            [],
            |r| r.get(0),
        )
        .expect("valid isolated Provider fixture");
    assert_eq!(owners, 0, "resource ownership was not rewritten");
    drop(db);
    let original = owner
        .extension_get(ID.into())
        .await
        .expect("valid isolated Provider fixture")
        .extension;
    owner
        .extension_disable(ExtensionLifecycleParams {
            extension_id: ID.into(),
            expected_revision: original.revision,
            idempotency_key: "disable-provider".into(),
        })
        .await
        .expect("valid isolated Provider fixture");
    let stale_args = recovery_args.expect("previously accepted call");
    let mut authenticated = AlcomdClient::connect(core.client.clone().with_mcp_local())
        .await
        .expect("connect as the original caller");
    let replay = authenticated
        .extension_mcp_tools_call(alcomd_protocol::ExtensionMcpToolsCallParams {
            name: public("crash_after_apply"),
            catalog_fingerprint: Some(catalog.to_owned()),
            arguments: stale_args.clone(),
        })
        .await
        .expect("receipt persists after quarantine and disablement");
    assert!(replay.replayed);
    assert_eq!(
        replay.operation_ids.as_slice(),
        &operations[operations.len() - 1..]
    );
    drop(authenticated);
    // The first connection has already refreshed its directory, the second
    // still holds the previous one and HTTP carries no session state.
    for client in [&sa, &sb, &http_sdk] {
        let mut requested = stale_args.clone();
        requested["catalog_fingerprint"] = json!(catalog);
        let restored = ext(client, "crash_after_apply", requested.clone())
            .await
            .structured_content
            .expect("disabled tool returns original receipt");
        assert_eq!(restored["replayed"], true);
        assert_eq!(restored["executionId"], replay.execution_id);
        assert_eq!(restored["operationIds"], json!(replay.operation_ids));
        requested["plan_id"] = json!(uuid::Uuid::new_v4().to_string());
        error(
            ext(client, "crash_after_apply", requested).await,
            "idempotency_conflict",
        );
    }
    let mut new_call = stale_args.clone();
    new_call["idempotency_key"] = json!("after-disable");
    error(
        ext(&http_sdk, "crash_after_apply", new_call.clone()).await,
        "mcp_tool_provider_unavailable",
    );
    new_call["catalog_fingerprint"] = json!(catalog);
    error(
        ext(&sa, "crash_after_apply", new_call).await,
        "revision_conflict",
    );
    let receipt = ext(&sa, "crash_after_apply", stale_args)
        .await
        .structured_content
        .expect("same key");
    assert_eq!(receipt["executionId"], replay.execution_id);
    assert_eq!(receipt["replayed"], true);
    std::fs::write(root.join("summary.json"),serde_json::to_vec_pretty(&json!({"operations":operations,"nativeBackend":ID,"caller":"mcp:local","stdio":true,"http":true})).expect("valid isolated Provider fixture")).expect("valid isolated Provider fixture");
    stop(http_sdk).await;
    http.finish().await;
    stop(sa).await;
    stop(sb).await;
    drop(owner);
    daemon.abort();
    let _ = daemon.await;
}
}
