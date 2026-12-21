use alcomd_client::{AlcomdClient, ClientConfig, ClientError};
use alcomd_platform::{DataConfig, IpcConfig};
use alcomd_protocol::{
    RepositoryListEntryStatus, RepositoryListSource, RepositoryMoveParams, RepositorySource,
};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn repository_list_rpc_reads_previews_and_creates_without_overwrite_or_hidden_registration() {
    let fixture = Fixture::new();
    let data = fixture.0.join("data");
    let runtime = fixture.0.join("runtime");
    fs::create_dir(&data).expect("data");
    fs::create_dir(&runtime).expect("runtime");
    #[cfg(unix)]
    let (ipc, config) = (
        IpcConfig::isolated(runtime.clone()),
        ClientConfig::default()
            .without_daemon_start()
            .with_runtime_directory(runtime),
    );
    #[cfg(windows)]
    let (ipc, config) = (
        IpcConfig::default(),
        ClientConfig::default().without_daemon_start(),
    );
    let (stop, shutdown) = tokio::sync::oneshot::channel();
    let daemon = alcomd_core::test_support::start_with_data_until(
        ipc.clone(),
        DataConfig::isolated(data.clone()),
        async {
            let _ = shutdown.await;
        },
    )
    .await
    .expect("owned test daemon");
    let mut client = AlcomdClient::connect(config.clone()).await.expect("client");
    let mut actor = AlcomdClient::connect(config.clone().with_mcp_local())
        .await
        .expect("connect authenticated MCP client");
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("loopback");
    let address = listener.local_addr().expect("address");
    let url = format!("http://{address}/repository.json?z=2&a=1&a=3");
    let server = tokio::spawn(async move {
        for _ in 0..2 {
            let (mut stream, _) = listener.accept().await.expect("request");
            let mut bytes = [0_u8; 4096];
            let read = stream.read(&mut bytes).await.expect("read");
            assert!(
                String::from_utf8_lossy(&bytes[..read])
                    .starts_with("GET /repository.json?z=2&a=1&a=3 HTTP/1.1")
            );
            let body = r#"{"id":"list-rpc-remote","name":"List RPC","packages":{}}"#;
            stream
                .write_all(
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    )
                    .as_bytes(),
                )
                .await
                .expect("response");
        }
    });
    let input = fixture.0.join("input.txt");
    let input_bytes = format!(
        "# v3 export\r\n{url}\r\n{url}\r\nfile:///local\r\nvcc://vpm/addRepo?url=https%3A%2F%2Fexample.test&headers%5B%5D=X-Token%3Aprivate-preview-token\r\ninvalid\r\n"
    );
    fs::write(&input, &input_bytes).expect("input");
    let inspected = client
        .repository_list_import_inspect(input.to_str().expect("path").into())
        .await
        .expect("inspect list");
    let alcom_list = fixture.0.join("input.alcomrepositories");
    fs::write(&alcom_list, &input_bytes).expect("ALCOM exchange file");
    let alcom_inspection = client
        .repository_list_import_inspect(alcom_list.to_str().expect("ALCOM path").into())
        .await
        .expect("inspect ALCOM repository list");
    assert_eq!(alcom_inspection.fingerprint, inspected.fingerprint);
    assert_eq!(
        inspected
            .entries
            .iter()
            .map(|entry| entry.status)
            .collect::<Vec<_>>(),
        [
            RepositoryListEntryStatus::Candidate,
            RepositoryListEntryStatus::Duplicate,
            RepositoryListEntryStatus::Unsupported,
            RepositoryListEntryStatus::Candidate,
            RepositoryListEntryStatus::Invalid
        ]
    );
    let authenticated = &inspected.entries[3];
    assert!(authenticated.credentials_configured);
    assert!(matches!(
        &authenticated.source,
        Some(RepositoryListSource::Remote { url }) if url == "https://example.test/"
    ));
    let preview_json = serde_json::to_string(&inspected).expect("public preview");
    assert!(!preview_json.contains("X-Token"));
    assert!(!preview_json.contains("private-preview-token"));
    assert!(
        client
            .repositories_list(None, None)
            .await
            .expect("no registration")
            .repositories
            .is_empty()
    );
    assert_eq!(
        fs::read(&input).expect("unchanged input"),
        input_bytes.as_bytes()
    );
    let source = RepositorySource::Remote { url: url.clone() };
    let remote = client
        .repository_inspect(source)
        .await
        .expect("read source");
    let remote_id = remote.preview_id.expect("original ID");
    client
        .repository_register(remote_id.clone(), "list-add-remote".into())
        .await
        .expect("registration revalidates the remote observation");
    server.await.expect("server");
    assert!(
        client
            .repository_register(remote_id.clone(), "list-add-remote".into())
            .await
            .expect("registration receipt remains available after the HTTP server stops")
            .replayed
    );
    let old_preview = client
        .repository_configuration_preview_export(Default::default())
        .await
        .expect("preview");
    assert_eq!(old_preview.exportable_count, 1);
    let local = fixture.0.join("repository.json");
    fs::write(&local, r#"{"id":"list-rpc-local","packages":{}}"#).expect("local repository");
    let local_source = RepositorySource::Local {
        path: local.to_str().expect("path").into(),
    };
    let local_preview = actor
        .repository_inspect(local_source.clone())
        .await
        .expect("local preview");
    let local_id = local_preview
        .preview_id
        .expect("local registration preview");
    assert_code(
        client
            .repository_register(local_id.clone(), "reject-foreign-preview".into())
            .await
            .expect_err("cannot register from a foreign preview"),
        "revision_conflict",
    );
    fs::write(&local, r#"{"id":"changed","packages":{}}"#)
        .expect("change contents after inspection");
    assert_code(
        actor
            .repository_register(local_id.clone(), "local-stale".into())
            .await
            .expect_err("changed preview"),
        "revision_conflict",
    );
    fs::write(&local, r#"{"id":"list-rpc-local","packages":{}}"#)
        .expect("restore reviewed content");
    let registered = actor
        .repository_register(local_id.clone(), "list-add-local".into())
        .await
        .expect("MCP registers a shared local repository");
    assert!(!registered.replayed);
    assert_eq!(
        registered.repository.declared_id,
        local_preview.repository.declared_id
    );
    let offline = fixture.0.join("offline-repository.json");
    fs::rename(&local, &offline).expect("take owned source offline");
    assert_code(
        actor
            .repository_register(remote_id, "list-add-local".into())
            .await
            .expect_err("another source cannot replay the accepted key"),
        "idempotency_conflict",
    );
    assert!(
        actor
            .repository_register(local_id.clone(), "list-add-local".into())
            .await
            .expect("MCP replays its registration while the source file is offline")
            .replayed
    );
    fs::rename(offline, &local).expect("restore owned source");
    let owner_preview = client
        .repository_inspect(local_source)
        .await
        .expect("owner inspection")
        .preview_id
        .expect("owner preview ID");
    assert_code(
        client
            .repository_register(owner_preview, "list-add-local".into())
            .await
            .expect_err("local owner has an independent receipt"),
        "repository_already_registered",
    );
    let id = registered
        .repository
        .repository_id
        .clone()
        .expect("registered ID");
    let selection = Some(vec![id.clone()]);
    let selected = client
        .repository_configuration_preview_export(alcomd_protocol::RepositoryListPreviewParams {
            include_intrinsic: false,
            repository_ids: selection.clone(),
        })
        .await
        .expect("preview one repository");
    assert_eq!(selected.exportable_count, 1);
    let subset = fixture.0.join("selected.alcomdrepositories");
    assert_code(
        client
            .repository_configuration_export_file(alcomd_protocol::RepositoryListExportParams {
                destination_file: subset.to_str().expect("path").into(),
                expected_fingerprint: selected.fingerprint.clone(),
                include_intrinsic: false,
                repository_ids: None,
                idempotency_key: "export-wrong-scope".into(),
                confirm: true,
            })
            .await
            .expect_err("selection changed"),
        "repository_list_changed",
    );
    assert!(!subset.exists());
    client
        .repository_configuration_export_file(alcomd_protocol::RepositoryListExportParams {
            destination_file: subset.to_str().expect("path").into(),
            expected_fingerprint: selected.fingerprint,
            include_intrinsic: false,
            repository_ids: selection,
            idempotency_key: "export-selected".into(),
            confirm: true,
        })
        .await
        .expect("export one repository");
    let content = fs::read_to_string(subset).expect("read selected file");
    assert!(content.contains("repository.json"));
    assert!(!content.contains(&url));
    for ids in [vec![], vec![id.clone(), id]] {
        assert_code(
            client
                .repository_configuration_preview_export(
                    alcomd_protocol::RepositoryListPreviewParams {
                        include_intrinsic: false,
                        repository_ids: Some(ids),
                    },
                )
                .await
                .expect_err("invalid scope"),
            "repository_list_invalid",
        );
    }
    let output = fixture.0.join("export.alcomdrepositories");
    assert_code(
        client
            .repository_configuration_export_file(alcomd_protocol::RepositoryListExportParams {
                destination_file: output.to_str().expect("path").into(),
                expected_fingerprint: old_preview.fingerprint,
                include_intrinsic: false,
                repository_ids: None,
                idempotency_key: "export-fixture-1".into(),
                confirm: true,
            })
            .await
            .expect_err("stale preview"),
        "repository_list_changed",
    );
    assert!(!output.exists());
    let preview = client
        .repository_configuration_preview_export(Default::default())
        .await
        .expect("fresh preview");
    assert_eq!(preview.exportable_count, 2);
    assert_code(
        client
            .repository_configuration_export_file(alcomd_protocol::RepositoryListExportParams {
                destination_file: output.to_str().expect("path").into(),
                expected_fingerprint: preview.fingerprint.clone(),
                include_intrinsic: false,
                repository_ids: None,
                idempotency_key: "export-fixture-2".into(),
                confirm: false,
            })
            .await
            .expect_err("export without confirmation"),
        "confirmation_required",
    );
    assert!(!output.exists());
    let exported = client
        .repository_configuration_export_file(alcomd_protocol::RepositoryListExportParams {
            destination_file: output.to_str().expect("path").into(),
            expected_fingerprint: preview.fingerprint.clone(),
            include_intrinsic: false,
            repository_ids: None,
            idempotency_key: "export-fixture-2".into(),
            confirm: true,
        })
        .await
        .expect("export");
    let replay = client
        .repository_configuration_export_file(alcomd_protocol::RepositoryListExportParams {
            destination_file: output.to_str().expect("path").into(),
            expected_fingerprint: preview.fingerprint.clone(),
            include_intrinsic: false,
            repository_ids: None,
            idempotency_key: "export-fixture-2".into(),
            confirm: true,
        })
        .await
        .expect("replay successful publication even though the file now exists");
    assert_eq!(replay.exported_count, 2);
    assert_eq!(exported.exported_count, 2);
    let written = fs::read(&output).expect("complete output");
    let first_file: serde_json::Value = serde_json::from_slice(&written).expect("native format");
    assert_eq!(first_file["repositories"][0]["source"]["url"], url);
    assert_code(
        client
            .repository_configuration_export_file(alcomd_protocol::RepositoryListExportParams {
                destination_file: output.to_str().expect("path").into(),
                expected_fingerprint: preview.fingerprint.clone(),
                include_intrinsic: false,
                repository_ids: None,
                idempotency_key: "export-fixture-3".into(),
                confirm: true,
            })
            .await
            .expect_err("no overwrite"),
        "repository_list_target_exists",
    );
    assert_eq!(fs::read(&output).expect("preserved"), written);
    assert_code(
        client
            .repository_configuration_export_file(alcomd_protocol::RepositoryListExportParams {
                destination_file: data
                    .join("blocked.alcomdrepositories")
                    .to_str()
                    .expect("path")
                    .into(),
                expected_fingerprint: preview.fingerprint,
                include_intrinsic: false,
                repository_ids: None,
                idempotency_key: "export-fixture-4".into(),
                confirm: true,
            })
            .await
            .expect_err("protected data"),
        "repository_list_target_invalid",
    );
    let after = client
        .repository_list_import_inspect(output.to_str().expect("path").into())
        .await
        .expect("round trip");
    assert_eq!(
        after.entries[0].status,
        RepositoryListEntryStatus::Duplicate
    );
    assert_eq!(
        client
            .repositories_list(None, None)
            .await
            .expect("preserved registry")
            .repositories
            .len(),
        2
    );
    assert!(!fs::read_dir(&fixture.0).expect("files").any(|entry| {
        entry
            .expect("entry")
            .file_name()
            .to_string_lossy()
            .ends_with(".partial")
    }));
    let page = client
        .repositories_list(None, Some(1))
        .await
        .expect("first page");
    let remote_id = page.repositories[0]
        .repository_id
        .clone()
        .expect("remote ID");
    let last_page = client
        .repositories_list(page.next_cursor.clone(), Some(1))
        .await
        .expect("second page");
    let local_id = last_page.repositories[0]
        .repository_id
        .clone()
        .expect("local ID");
    assert_eq!(page.order_fingerprint, last_page.order_fingerprint);
    let movement = RepositoryMoveParams {
        repository_id: local_id.clone(),
        before_repository_id: Some(remote_id.clone()),
        expected_order_fingerprint: page.order_fingerprint.clone(),
        idempotency_key: "move-local-first".into(),
    };
    let applied = client
        .repository_move(movement.clone())
        .await
        .expect("move");
    assert!(applied.changed && !applied.replayed);
    let replayed = client
        .repository_move(movement.clone())
        .await
        .expect("idempotent replay");
    assert!(replayed.changed && replayed.replayed);
    assert_code(
        client
            .repository_move(RepositoryMoveParams {
                idempotency_key: "competing-move".into(),
                ..movement
            })
            .await
            .expect_err("stale order"),
        "revision_conflict",
    );
    assert_code(
        client
            .repositories_list(page.next_cursor, Some(1))
            .await
            .expect_err("stale cursor"),
        "revision_conflict",
    );
    let moved = client
        .repositories_list(None, None)
        .await
        .expect("new order");
    assert_ne!(moved.order_fingerprint, page.order_fingerprint);
    assert_eq!(
        moved.repositories[0].repository_id.as_deref(),
        Some(local_id.as_str())
    );
    assert_eq!(
        moved.repositories[1].repository_id.as_deref(),
        Some(remote_id.as_str())
    );
    let no_op = client
        .repository_move(RepositoryMoveParams {
            repository_id: local_id.clone(),
            before_repository_id: Some(remote_id.clone()),
            expected_order_fingerprint: moved.order_fingerprint.clone(),
            idempotency_key: "confirm-same-position".into(),
        })
        .await
        .expect("no change");
    assert!(!no_op.changed && !no_op.replayed);
    let native = alcomd_protocol::RepositoryListFormat::Native;
    let preview = actor
        .repository_configuration_preview_export(Default::default())
        .await
        .expect("native RPC preview");
    assert_eq!(preview.exportable_count, 2, "native includes local sources");
    let native_path = fixture.0.join("repositories.alcomdrepositories");
    let path = native_path.to_string_lossy().into_owned();
    client
        .repository_configuration_export_file(alcomd_protocol::RepositoryListExportParams {
            destination_file: path.clone(),
            expected_fingerprint: preview.fingerprint,
            include_intrinsic: false,
            repository_ids: None,
            idempotency_key: "native-export".into(),
            confirm: true,
        })
        .await
        .expect("native RPC export");
    let mut document: serde_json::Value =
        serde_json::from_slice(&fs::read(&native_path).expect("native file")).expect("native JSON");
    document["repositories"][0]["configuration"]["displayName"] =
        serde_json::json!("Restored by native RPC");
    document["repositories"][0]["configuration"]["enabled"] = serde_json::json!(false);
    document["repositories"][0]["configuration"]["disabledPackageIds"] =
        serde_json::json!(["com.example.future"]);
    fs::write(
        &native_path,
        serde_json::to_vec(&document).expect("document"),
    )
    .expect("owned edited file");
    let inspection = client
        .repository_list_import_inspect(path.clone())
        .await
        .expect("native inspection");
    assert_eq!(inspection.format, native);
    assert_eq!(
        inspection.entries[0]
            .configuration
            .as_ref()
            .expect("configuration")
            .display_name
            .as_deref(),
        Some("Restored by native RPC")
    );
    let import_key = "native-rpc-apply";
    let prepared = actor
        .repository_list_import_preview(alcomd_protocol::RepositoryListImportPreviewParams {
            path,
            expected_fingerprint: inspection.fingerprint,
            idempotency_key: "native-rpc-preview".into(),
            overwrite_existing: None,
            previous_preview_id: None,
        })
        .await
        .expect("prepare without applying");
    assert!(
        prepared
            .items
            .iter()
            .any(|item| item.status == alcomd_protocol::RepositoryListImportPreviewStatus::Update)
    );
    assert!(
        client
            .settings_get()
            .await
            .expect("settings before confirmation")
            .settings
            .packages
            .hidden_repository_ids
            .is_empty()
    );
    let cancel = alcomd_protocol::RepositoryListCancelParams {
        idempotency_key: import_key.into(),
    };
    assert!(
        client
            .repository_list_import_cancel(cancel.clone())
            .await
            .expect("the local owner can request an early stop for its own import")
            .stopped
    );
    let application = alcomd_protocol::RepositoryListImportParams {
        preview_id: prepared.preview_id,
        idempotency_key: import_key.into(),
    };
    let imported = actor
        .repository_list_import_apply(application.clone())
        .await
        .expect("default native overwrite");
    assert!(
        imported
            .items
            .contains(&alcomd_protocol::RepositoryListImportItem::Updated { line: 1 })
    );
    assert_eq!(
        actor
            .repository_list_import_apply(application)
            .await
            .expect("same-key receipt")
            .items,
        imported.items
    );
    assert!(
        !actor
            .repository_list_import_cancel(cancel.clone())
            .await
            .expect("completed MCP import")
            .stopped
    );
    assert!(
        client
            .repository_list_import_cancel(cancel)
            .await
            .expect("the owner's early cancellation remains independent")
            .stopped
    );
    let settings = client
        .settings_get()
        .await
        .expect("restored settings over RPC");
    assert_eq!(settings.settings.packages.hidden_repository_ids.len(), 1);
    assert_eq!(
        settings.settings.packages.hidden_repository_packages[0].package_ids,
        ["com.example.future"]
    );
    let remote = actor
        .repository_get(remote_id.clone())
        .await
        .expect("MCP reads local registration")
        .repository;
    let name = alcomd_protocol::RepositorySetDisplayNameParams {
        repository_id: remote_id.clone(),
        expected_revision: remote.revision.expect("revision"),
        display_name: Some("MCP-managed repository".into()),
        idempotency_key: "cross-client-rename".into(),
    };
    let renamed = actor
        .repository_set_display_name(name.clone())
        .await
        .expect("rename shared repository");
    assert!(
        actor
            .repository_set_display_name(name.clone())
            .await
            .expect("MCP replays rename")
            .replayed
    );
    assert_code(
        client
            .repository_set_display_name(name)
            .await
            .expect_err("separate owner receipt"),
        "revision_conflict",
    );
    assert_eq!(
        client
            .repository_get(remote_id.clone())
            .await
            .expect("owner reads updated name")
            .repository
            .display_name,
        renamed.repository.display_name
    );
    let clear = alcomd_protocol::RepositorySetCredentialsParams {
        repository_id: remote_id.clone(),
        expected_revision: renamed.repository.revision.expect("renamed revision"),
        idempotency_key: "clear-shared-credentials".into(),
        credentials: None,
    };
    actor
        .repository_set_credentials(clear.clone())
        .await
        .expect("clear shared credential reference");
    assert!(
        actor
            .repository_set_credentials(clear)
            .await
            .expect("credential replay")
            .replayed
    );
    let local_revision = client
        .repository_get(local_id.clone())
        .await
        .expect("local repository")
        .repository
        .revision
        .expect("local revision");
    let refreshed = actor
        .repository_refresh(local_id.clone(), local_revision, "mcp-refresh".into())
        .await
        .expect("refresh local repository");
    assert!(
        actor
            .repository_refresh(local_id.clone(), local_revision, "mcp-refresh".into())
            .await
            .expect("MCP replays refresh")
            .replayed
    );
    assert_eq!(
        client
            .repository_get(local_id.clone())
            .await
            .expect("read refreshed shared record")
            .repository
            .revision,
        refreshed.repository.revision
    );
    let all = actor
        .repositories_refresh_all(alcomd_protocol::RepositoryRefreshAllParams {
            idempotency_key: "mcp-refresh-all".into(),
        })
        .await
        .expect("MCP refreshes shared repositories");
    assert!(
        all.items
            .contains(&alcomd_protocol::RepositoryRefreshAllItem::Refreshed {
                repository_id: local_id.clone()
            })
    );
    assert_delayed_import_package_page(&mut client, &fixture.0).await;
    let tasks = actor
        .operations_list(None, Some(100), false)
        .await
        .expect("actor's tasks");
    for kind in [
        "repositories.listImport.preview",
        "repositories.listImport.apply",
        "repositories.refreshAll",
    ] {
        let mut matching = tasks.operations.iter().filter(|task| task.kind == kind);
        let task = matching.next().expect("one task per admitted batch");
        assert!(
            matching.next().is_none(),
            "replays cannot add tasks for {kind}"
        );
        assert_eq!(task.state, alcomd_protocol::OperationState::Succeeded);
        let progress = task.progress.as_ref().expect("measured rows");
        assert_eq!(progress.overall_percent, Some(100));
        assert_eq!(progress.unit, Some(alcomd_protocol::ProgressUnit::Steps));
        assert_eq!(progress.completed, progress.total);
        assert!(progress.total.is_some_and(|count| count > 0));
        assert!(
            task.result.is_none(),
            "no private import details in the task"
        );
        assert!(
            client
                .operation_get(task.operation_id.clone())
                .await
                .is_err(),
            "a different principal cannot read {kind}"
        );
    }
    drop(actor);
    drop(client);
    stop.send(()).expect("stop");
    daemon.await.expect("join").expect("daemon result");
    let (stop, shutdown) = tokio::sync::oneshot::channel();
    let daemon =
        alcomd_core::test_support::start_with_data_until(ipc, DataConfig::isolated(data), async {
            let _ = shutdown.await;
        })
        .await
        .expect("reopen fixture");
    let mut client = AlcomdClient::connect(config.clone())
        .await
        .expect("reconnect");
    let reopened = client
        .repositories_list(None, None)
        .await
        .expect("persisted order");
    assert_eq!(
        reopened.repositories[0].repository_id.as_deref(),
        Some(local_id.as_str())
    );
    assert_eq!(
        reopened.repositories[1].repository_id.as_deref(),
        Some(remote_id.as_str())
    );
    assert_eq!(reopened.order_fingerprint, moved.order_fingerprint);
    let mut actor = AlcomdClient::connect(config.with_mcp_local())
        .await
        .expect("connect remover");
    let revision = reopened.repositories[0].revision.expect("revision");
    let removed = actor
        .repository_unregister(local_id.clone(), revision, "mcp-unregister".into())
        .await
        .expect("remove shared repository");
    assert!(!removed.replayed);
    assert!(
        actor
            .repository_unregister(local_id.clone(), revision, "mcp-unregister".into())
            .await
            .expect("replay removal")
            .replayed
    );
    assert_code(
        client
            .repository_get(local_id)
            .await
            .expect_err("removed from shared catalog"),
        "repository_not_registered",
    );
    drop(actor);
    drop(client);
    stop.send(()).expect("stop reopened fixture");
    daemon.await.expect("join").expect("daemon result");
}

async fn assert_delayed_import_package_page(client: &mut AlcomdClient, fixture: &Path) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("slow repository listener");
    let address = listener.local_addr().expect("slow repository address");
    let server = tokio::spawn(async move {
        for delay in [Duration::ZERO, Duration::from_secs(11)] {
            let (mut stream, _) = listener.accept().await.expect("repository read");
            let mut request = [0; 4096];
            assert_ne!(
                stream.read(&mut request).await.expect("read HTTP request"),
                0
            );
            tokio::time::sleep(delay).await;
            let body = r#"{"id":"slow-page","name":"Slow page","packages":{"com.example.slow":{"versions":{"1.0.0":{"name":"com.example.slow","version":"1.0.0","url":"https://example.invalid/pkg.zip"}}}}}"#;
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream
                .write_all(response.as_bytes())
                .await
                .expect("response");
        }
    });
    let list = fixture.join("slow-import.txt");
    fs::write(&list, format!("http://{address}/repository.json\n")).expect("import file");
    let path = list.to_str().expect("UTF-8 path").to_owned();
    let inspection = client
        .repository_list_import_inspect(path.clone())
        .await
        .expect("inspect slow repository list");
    let preview = client
        .repository_list_import_preview(alcomd_protocol::RepositoryListImportPreviewParams {
            path,
            expected_fingerprint: inspection.fingerprint,
            idempotency_key: "slow-import-preview".to_owned(),
            overwrite_existing: None,
            previous_preview_id: None,
        })
        .await
        .expect("prepare preview from the first response");
    let page = client
        .repository_list_import_list_packages(alcomd_protocol::RepositoryListImportPackagesParams {
            preview_id: preview.preview_id,
            line: 1,
            offset: 0,
        })
        .await
        .expect("read a package page after the second response takes eleven seconds");
    assert_eq!(page.packages, ["com.example.slow"]);
    server.await.expect("repository server");
}

#[tokio::test]
async fn accepted_authenticated_repository_writes_replay_without_network_or_staged_credentials() {
    use alcomd_application::{
        AccessContext, IdempotencyKey, M3Application, M3RegistryStore, RepositoryCredentials,
        RepositoryObservation, RepositorySource as Source,
    };

    let fixture = Fixture::new();
    let store = alcomd_store::StateStoreHandle::open(fixture.0.join("receipts.db")).expect("store");
    let access = AccessContext::local_owner();
    let owner = access.principal();
    let key = |text: &str| IdempotencyKey::parse(text.to_owned()).expect("key");
    let endpoint = std::net::TcpListener::bind("127.0.0.1:0").expect("reserve fixture endpoint");
    let source = Source::Remote {
        url: format!(
            "https://{}/repository.json",
            endpoint.local_addr().expect("address")
        ),
    };
    drop(endpoint);
    let preview_id = alcomd_application::OperationId::new();
    let record = store
        .register_repository_authenticated(
            owner.clone(),
            alcomd_application::RepositoryRegistration {
                preview_id: Some(preview_id),
                requested_source: source.clone(),
                observation: RepositoryObservation {
                    source: source.clone(),
                    source_identity_key: vec![7],
                    declared_id: Some("fixture".into()),
                    name: None,
                    description: None,
                    localizations: Default::default(),
                    declared_url: None,
                    issues: vec![],
                    packages: vec![],
                    validators: Default::default(),
                    refreshed_at_ms: 1,
                },
            },
            uuid::Uuid::new_v4().to_string(),
            key("register"),
            1,
        )
        .await
        .expect("accepted registration")
        .value;
    let changed = store
        .set_repository_credential_reference(
            owner.clone(),
            record.repository_id,
            record.revision,
            Some(uuid::Uuid::new_v4().to_string()),
            key("replace"),
            2,
        )
        .await
        .expect("accepted credential replacement");
    let app = M3Application::new(store, alcomd_vpm::VpmReader::new().expect("reader"));
    let credentials = RepositoryCredentials {
        headers: [("X-Fixture".to_owned(), "temporary-value".to_owned())].into(),
    };
    let registered = app
        .register_repository_preview(&access, preview_id, key("register"))
        .await
        .expect("registration receipt with neither a live source nor a keyring record");
    let replaced = app
        .set_repository_credentials(
            &access,
            record.repository_id,
            record.revision,
            Some(credentials),
            key("replace"),
        )
        .await
        .expect("credential receipt without opening the source");
    assert!(registered.replayed && replaced.replayed);
    assert_eq!(registered.value, record);
    assert_eq!(replaced.value, changed.value);
}

fn assert_code(error: ClientError, expected: &str) {
    match error {
        ClientError::Remote(error) => assert_eq!(error.code, expected),
        other => panic!("unexpected client error: {other:?}"),
    }
}
struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        #[cfg(target_os = "macos")]
        let base = PathBuf::from("/private/tmp");
        #[cfg(not(target_os = "macos"))]
        let base = std::env::temp_dir();
        let root = base.join(format!("alcomd-list-rpc-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&root).expect("fixture");
        Self(root)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
