use super::direct_https::{CERT, HttpsFixture};
use super::*;

real_core_test! {
async fn https_repository_registry_confirmation_and_replay() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/m8-repository-parity-tests")
        .join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(&root).expect("disposable evidence root");
    let root = root.canonicalize().expect("isolated fixture path");
    let source = super::extension_sources_flow::HttpsSource::protected_vpm(
        b"unused archive fixture".to_vec(),
    )
    .await;
    let configuration = CoreConfiguration::new();
    let daemon = alcomd_daemon::test_support::start_with_package_source_until(
        configuration.ipc.clone(),
        DataConfig::isolated(root.join("data")),
        CERT,
        std::future::pending(),
    )
    .await
    .expect("isolated Core");
    let mut owner = AlcomdClient::connect(configuration.client.clone())
        .await
        .expect("local test owner");
    let local_index = root.join("local-fixture.json");
    std::fs::write(
        &local_index,
        r#"{"id":"local.fixture","name":"Local fixture","packages":{}}"#,
    )
    .expect("disposable local repository");
    let preview_id = owner
        .repository_inspect(RepositorySource::Local {
            path: local_index.to_string_lossy().into_owned(),
        })
        .await
        .expect("inspect repository")
        .preview_id
        .expect("registration preview");
    let local = owner
        .repository_register(preview_id, "local-repository-fixture".into())
        .await
        .expect("same native registry")
        .repository;
    let https = HttpsFixture::start(&root, &configuration).await;
    let reader = https.sdk().await;
    let writer = https.sdk().await;
    let tools = writer
        .list_all_tools()
        .await
        .expect("repository descriptors");
    let register_tool = tools
        .iter()
        .find(|tool| tool.name == "alcomd_register_repository")
        .expect("register tool");
    let annotations = register_tool
        .annotations
        .as_ref()
        .expect("register annotations");
    assert_eq!(annotations.read_only_hint, Some(false));
    assert_eq!(annotations.destructive_hint, Some(false));
    assert_eq!(annotations.idempotent_hint, Some(true));
    assert_eq!(annotations.open_world_hint, Some(true));
    let mut trace = Vec::new();
    let args =
        json!({"source":{"kind":"remote","url":format!("{}{}",source.base,source.index_path)}});
    let read_preview = data(
        call(&reader, &mut trace, "inspect_repository", args.clone())
            .await
            .expect("inspect from a separate MCP connection"),
    );
    assert!(read_preview["preview_id"].as_str().is_some());
    let preview = data(
        call(&writer, &mut trace, "inspect_repository", args.clone())
            .await
            .expect("inspect for registration"),
    );
    assert_eq!(preview["repository"]["name"], "M8 VPM fixture");
    assert_eq!(preview["repository"]["source"], args["source"]);
    let register = json!({"preview_id":preview["preview_id"],"confirm":true,"idempotency_key":"register-inspected"});
    assert_ne!(read_preview["preview_id"], preview["preview_id"]);
    let mut unconfirmed = register.clone();
    unconfirmed["confirm"] = json!(false);
    assert!(
        call(&writer, &mut trace, "register_repository", unconfirmed)
            .await
            .is_err()
    );
    assert!(matches!(
        owner.repository_register(
            preview["preview_id"].as_str().expect("preview").to_owned(),
            "foreign-preview".into()
        ).await,
        Err(alcomd_client::ClientError::Remote(error)) if error.code == "revision_conflict"
    ));
    source.set_changed(true);
    error(
        call(&writer, &mut trace, "register_repository", register)
            .await
            .expect("stale preview"),
        "revision_conflict",
    );
    let preview = data(
        call(&writer, &mut trace, "inspect_repository", args)
            .await
            .expect("fresh preview"),
    );
    let register = json!({"preview_id":preview["preview_id"],"confirm":true,"idempotency_key":"register-inspected"});
    let registered = data(
        call(&reader, &mut trace, "register_repository", register.clone())
            .await
            .expect("confirm registration from another MCP connection"),
    );
    let id = registered["repository"]["repository_id"]
        .as_str()
        .expect("registered repository");
    assert_eq!(registered["repository"]["name"], "Updated M8 VPM fixture");
    assert_eq!(registered["repository"]["actions"]["can_remove"], true);
    assert!(
        registered["repository"]["source"]["url"]
            .as_str()
            .expect("repository source URL")
            .starts_with(&source.base)
    );
    let native = owner
        .repository_get(id.to_owned())
        .await
        .expect("same registry for native clients");
    assert_eq!(native.repository.repository_id.as_deref(), Some(id));
    assert_eq!(
        data(
            call(&writer, &mut trace, "register_repository", register.clone())
                .await
                .expect("same-key recovery")
        )["replayed"],
        true
    );
    let first = data(
        call(&reader, &mut trace, "list_repositories", json!({"limit":1}))
            .await
            .expect("read pagination"),
    );
    let second = data(
        call(
            &reader,
            &mut trace,
            "list_repositories",
            json!({"limit":1,"cursor":first["next_cursor"]}),
        )
        .await
        .expect("next page"),
    );
    assert_ne!(
        first["repositories"][0]["repository_id"],
        second["repositories"][0]["repository_id"]
    );
    let page = data(
        call(&reader, &mut trace, "list_repositories", json!({}))
            .await
            .expect("shared registry list"),
    );
    let repositories = page["repositories"].as_array().expect("repositories");
    assert!(repositories.iter().any(|item| item["repository_id"] == id));
    assert!(repositories.iter().any(|item| item["repository_id"]
        == local.repository_id.as_deref().expect("local ID")
        && item["source"]["kind"] == "local"));
    assert!(page.to_string().contains("local-fixture.json"));
    let mut actor_a = AlcomdClient::connect(configuration.client.clone().with_mcp_local())
        .await
        .expect("shared MCP caller through the typed Core client");
    let mut actor_b = AlcomdClient::connect(configuration.client.clone().with_mcp_local())
        .await
        .expect("independent Core connection for the shared caller");
    let initial = owner
        .repositories_list(None, None)
        .await
        .expect("owner order");
    assert_eq!(
        actor_a
            .repositories_list(None, None)
            .await
            .expect("A order"),
        initial
    );
    assert_eq!(
        actor_b
            .repositories_list(None, None)
            .await
            .expect("B order"),
        initial
    );
    assert_eq!(
        first["next_cursor"]["order_fingerprint"],
        initial.order_fingerprint
    );
    let ids: Vec<_> = initial
        .repositories
        .iter()
        .map(|repo| repo.repository_id.as_deref().expect("registered ID"))
        .collect();
    assert_eq!(ids.len(), 2);
    assert!(ids.contains(&id) && ids.contains(&local.repository_id.as_deref().expect("local ID")));

    let move_a = RepositoryMoveParams {
        repository_id: ids[1].into(),
        before_repository_id: Some(ids[0].into()),
        expected_order_fingerprint: initial.order_fingerprint.clone(),
        idempotency_key: "move-shared-key".into(),
    };
    let moved_a = actor_a
        .repository_move(move_a.clone())
        .await
        .expect("A moves the shared repository");
    assert!(moved_a.changed && !moved_a.replayed);
    let moved = actor_b
        .repositories_list(None, None)
        .await
        .expect("B sees A's move");
    assert_ne!(moved.order_fingerprint, initial.order_fingerprint);
    assert_eq!(moved.repositories[0].repository_id.as_deref(), Some(ids[1]));
    assert_eq!(
        moved,
        owner
            .repositories_list(None, None)
            .await
            .expect("owner sees A's move")
    );
    let reordered_page = data(
        call(&reader, &mut trace, "list_repositories", json!({"limit":1}))
            .await
            .expect("MCP tool sees A's move"),
    );
    assert_eq!(reordered_page["repositories"][0]["repository_id"], ids[1]);
    assert_eq!(
        reordered_page["next_cursor"]["order_fingerprint"],
        moved.order_fingerprint
    );
    let shared_replay = actor_b
        .repository_move(move_a.clone())
        .await
        .expect("shared replay");
    assert!(shared_replay.changed && shared_replay.replayed);
    let move_b = RepositoryMoveParams {
        repository_id: ids[0].into(),
        before_repository_id: Some(ids[1].into()),
        expected_order_fingerprint: moved.order_fingerprint,
        idempotency_key: "restore-repository-order".into(),
    };
    let moved_b = actor_b
        .repository_move(move_b.clone())
        .await
        .expect("restore order with a separate key");
    assert!(moved_b.changed && !moved_b.replayed);
    let restored = owner
        .repositories_list(None, None)
        .await
        .expect("restored shared order");
    assert_eq!(restored.order_fingerprint, initial.order_fingerprint);
    for (before, after) in initial.repositories.iter().zip(&restored.repositories) {
        assert_eq!(after.repository_id, before.repository_id);
        assert_eq!(
            after.revision.expect("current revision"),
            before.revision.expect("original revision") + 2
        );
    }
    let refresh_revision = restored
        .repositories
        .iter()
        .find(|repo| repo.repository_id.as_deref() == Some(id))
        .and_then(|repo| repo.revision)
        .expect("revision after the two moves");
    for (actor, params) in [(&mut actor_a, &move_a), (&mut actor_b, &move_b)] {
        let replay = actor
            .repository_move(params.clone())
            .await
            .expect("original caller's receipt");
        assert!(replay.changed && replay.replayed);
        assert_eq!(
            owner
                .repositories_list(None, None)
                .await
                .expect("order after each replay"),
            restored
        );
    }
    let unknown_id = alcomd_application::RepositoryId::new();
    error(call(&writer,&mut trace,"unregister_repository",json!({"repository_id":unknown_id.to_string(),"expected_revision":1,"idempotency_key":"unknown-remove","confirm":true})).await.expect("unknown repository ID"),"repository_not_registered");
    let refresh = json!({"repository_id":id,"expected_revision":refresh_revision,"idempotency_key":"refresh-registered","confirm":true});
    source.set_changed(false);
    let requests_before_refresh = source.requests.lock().await.len();
    let refreshed = data(
        call(&writer, &mut trace, "refresh_repository", refresh.clone())
            .await
            .expect("refresh existing source"),
    );
    assert_eq!(
        source.requests.lock().await.len(),
        requests_before_refresh + 1
    );
    assert_eq!(refreshed["repository"]["name"], "M8 VPM fixture");
    assert_eq!(
        data(
            call(&writer, &mut trace, "refresh_repository", refresh.clone())
                .await
                .expect("refresh recovery")
        )["replayed"],
        true
    );
    let remove = json!({"repository_id":id,"expected_revision":refreshed["repository"]["revision"],"idempotency_key":"remove-registered","confirm":true});
    let removed = data(
        call(&writer, &mut trace, "unregister_repository", remove.clone())
            .await
            .expect("remove original registry row"),
    );
    assert_eq!(removed["repository_id"], id);
    assert!(removed.get("repository").is_none());
    assert_eq!(
        data(
            call(&writer, &mut trace, "unregister_repository", remove)
                .await
                .expect("remove recovery")
        )["replayed"],
        true
    );
    assert!(owner.repository_get(id.to_owned()).await.is_err());
    let mut expected_replay = refreshed;
    expected_replay["replayed"] = Value::Bool(true);
    assert_eq!(
        data(
            call(&writer, &mut trace, "refresh_repository", refresh)
                .await
                .expect("replay after removal")
        ),
        expected_replay
    );
    assert_eq!(
        source.requests.lock().await.len(),
        requests_before_refresh + 1
    );

    let list_path = root.join("repository-import.txt");
    std::fs::write(
        &list_path,
        format!("{}{}\n", source.base, source.index_path),
    )
    .expect("isolated repository exchange file");
    let before_import = owner
        .repositories_list(None, None)
        .await
        .expect("registry before import");
    let inspected = data(
        call(
            &writer,
            &mut trace,
            "inspect_repository_import",
            json!({"path":list_path}),
        )
        .await
        .expect("parse the repository exchange file"),
    );
    let prepared = data(
        call(
            &writer,
            &mut trace,
            "preview_repository_import",
            json!({"path":list_path,"expected_fingerprint":inspected["fingerprint"],"idempotency_key":"prepare-review"}),
        )
        .await
        .expect("preview downloaded repository and packages"),
    );
    assert_eq!(prepared["items"][0]["name"], "M8 VPM fixture");
    assert_eq!(prepared["items"][0]["status"], "ready");
    assert_eq!(prepared["items"][0]["package_count"], 1);
    let package_page = data(
        call(
            &writer,
            &mut trace,
            "list_repository_import_packages",
            json!({"preview_id":prepared["preview_id"],"line":1,"offset":0}),
        )
        .await
        .expect("read packages from the reviewed repository"),
    );
    assert_eq!(package_page["packages"], json!(["com.example.m8.https"]));
    let mut apply =
        json!({"preview_id":prepared["preview_id"],"idempotency_key":"apply-reviewed-file"});
    assert!(
        call(&writer, &mut trace, "apply_repository_import", apply.clone())
            .await
            .is_err()
    );
    assert_eq!(
        owner
            .repositories_list(None, None)
            .await
            .expect("registry after unconfirmed import"),
        before_import
    );
    apply["confirm"] = json!(true);
    let applied = data(
        call(&writer, &mut trace, "apply_repository_import", apply.clone())
            .await
            .expect("apply the confirmed repository file preview"),
    );
    assert_eq!(applied["items"], json!([{"line":1,"status":"added"}]));
    assert_eq!(
        data(
            call(&writer, &mut trace, "apply_repository_import", apply)
                .await
                .expect("read back the original import receipt")
        ),
        applied
    );
    assert_eq!(
        owner
            .repositories_list(None, None)
            .await
            .expect("registry after confirmation")
            .repositories
            .len(),
        before_import.repositories.len() + 1
    );
    {
        let db = rusqlite::Connection::open_with_flags(
            root.join("data/state.db"),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .expect("inspect only the disposable idempotency database");
        let mut move_receipts = db.prepare(
            "SELECT principal_id FROM idempotency_records WHERE method='repositories.move' AND idempotency_key IN ('move-shared-key', 'restore-repository-order') ORDER BY principal_id"
        ).expect("read the accepted moves");
        let principals = move_receipts
            .query_map([], |row| row.get::<_, String>(0))
            .expect("move principals")
            .collect::<Result<Vec<_>, _>>()
            .expect("valid principals");
        assert_eq!(principals, ["mcp:local", "mcp:local"]);

        let mut rows = db.prepare("SELECT principal_id, request_fingerprint, response_json, method FROM idempotency_records WHERE idempotency_key IN ('register-inspected', 'refresh-registered', 'remove-registered') AND method IN ('repositories.register', 'repositories.refresh', 'repositories.unregister')").expect("registry receipts");
        let snapshots = rows
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                ))
            })
            .expect("receipt rows")
            .collect::<Result<Vec<_>, _>>()
            .expect("complete receipt evidence");
        assert_eq!(snapshots.len(), 3);
        for (principal, input, result, method) in snapshots {
            assert_eq!(principal, "mcp:local");
            assert!(!input.contains(&source.base));
            if method == "repositories.refresh" {
                assert!(result.contains(&source.base));
                for private in [
                    "packages",
                    "manifest_fingerprint",
                    "validators",
                    "source_identity_key",
                ] {
                    assert!(!result.contains(private), "{private}");
                }
            } else if method == "repositories.register" {
                assert!(result.contains(&source.base));
            } else {
                assert!(!result.contains(&source.base));
            }
            assert!(!result.contains("credentialReference") && !result.contains("downloadHeaders"));
        }
    }
    reader.cancel().await.expect("close reader");
    writer.cancel().await.expect("close writer");
    https.finish().await;
    drop(owner);
    drop(daemon);
}
}

real_core_test! {
async fn https_tool_installs_from_an_anonymous_repository() {
    package_catalog_and_https_download(false).await;
}
}

real_core_test! {
async fn https_tool_installs_from_a_repository_with_download_headers() {
    package_catalog_and_https_download(true).await;
}
}

async fn package_catalog_and_https_download(protected: bool) {
    use std::io::{Cursor, Write};
    const PACKAGE: &str = "com.example.m8.https";

    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/m8-direct-package-tests")
        .join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(&root).expect("owned package evidence root");
    let root = root.canonicalize().expect("isolated fixture path");
    let mut archive = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    archive
        .start_file("package.json", options)
        .expect("manifest entry");
    archive
        .write_all(
            json!({"name":PACKAGE,"version":"1.0.0"})
                .to_string()
                .as_bytes(),
        )
        .expect("manifest");
    archive
        .start_file("fixture.txt", options)
        .expect("package payload entry");
    archive
        .write_all(b"verified anonymous HTTPS fixture")
        .expect("package payload");
    let archive = archive
        .finish()
        .expect("valid package archive")
        .into_inner();
    let source = if protected {
        super::extension_sources_flow::HttpsSource::protected_vpm(archive).await
    } else {
        super::extension_sources_flow::HttpsSource::anonymous_vpm(archive).await
    };
    let configuration = CoreConfiguration::new();
    let daemon = alcomd_daemon::test_support::start_with_package_source_until(
        configuration.ipc.clone(),
        DataConfig::isolated(root.join("data")),
        CERT,
        std::future::pending(),
    )
    .await
    .expect("isolated Core with explicit TLS fixture trust");
    let mut owner = AlcomdClient::connect(configuration.client.clone())
        .await
        .expect("isolated owner");
    let preview_id = owner
        .repository_inspect(RepositorySource::Remote {
            url: format!("{}{}", source.base, source.index_path),
        })
        .await
        .expect("inspect repository")
        .preview_id
        .expect("registration preview");
    let registered = owner
        .repository_register(preview_id, "register-anonymous-https".into())
        .await
        .expect("verified HTTPS repository registration")
        .repository;
    let repository_id = registered.repository_id.expect("registered repository ID");
    let project_root = root.join("Project");
    project(&project_root, false);
    let project = owner
        .project_register(alcomd_protocol::ProjectRegisterParams {
            source: alcomd_protocol::ProjectSource::Absolute {
                path: project_root.to_string_lossy().into_owned(),
            },
            idempotency_key: "register-https-package-project".into(),
        })
        .await
        .expect("register isolated project")
        .project;
    let project_id = project.project_id.expect("project ID");
    let revision = project.content_revision.expect("project content revision");
    let installed = project_root.join("Packages").join(PACKAGE);
    let owner_plan = owner
        .package_plan_install(PackagePlanInstallParams {
            project_id: project_id.clone(),
            expected_content_revision: revision,
            package_id: PACKAGE.into(),
            version_range: None,
            repository_id: None,
            source: Some(PackageSourceSelector::Repository {
                repository_id: repository_id.clone(),
            }),
            include_prerelease: Some(false),
            allow_unity_incompatible: false,
        })
        .await
        .expect("same package through the local owner's Core planning API");

    let https = HttpsFixture::start(&root, &configuration).await;
    let reader = https.sdk().await;
    let mut trace = Vec::new();
    let summaries = data(
        call(
            &reader,
            &mut trace,
            "search_packages",
            json!({"repository_id":repository_id}),
        )
        .await
        .expect("query authorized anonymous source"),
    );
    assert_eq!(summaries["items"][0]["package_id"], PACKAGE);
    let visible = reader
        .list_all_tools()
        .await
        .expect("complete authorized directory");
    assert!(
        visible
            .iter()
            .any(|tool| tool.name == "alcomd_plan_package_install")
    );
    assert!(
        visible
            .iter()
            .any(|tool| tool.name == "alcomd_apply_package_changes")
    );
    let arguments = json!({"project_id":project_id,"expected_content_revision":revision,"package_id":PACKAGE,
        "version_selector":{"kind":"latest_compatible"},"source":{"kind":"repository","repository_id":repository_id}});
    let plan = data(
        call(&reader, &mut trace, "plan_package_install", arguments)
            .await
            .expect("real latest-compatible plan"),
    );
    assert_eq!(
        plan["plan"]["change_set"]["mutations"][0]["to_version"],
        "1.0.0"
    );
    assert_eq!(plan["sources"][0]["source"]["repository_id"], repository_id);
    assert_eq!(
        plan["plan"]["change_set_fingerprint"],
        owner_plan.change_set_fingerprint
    );
    assert!(
        !plan.to_string().contains(&source.base),
        "public plan excludes the artifact and repository locator"
    );
    assert!(!plan.to_string().contains("isolated-vpm-package-fixture"));
    assert!(!installed.exists(), "planning does not publish files");
    let apply = json!({"plan_id":plan["plan"]["plan_id"],"idempotency_key":"https-package-apply","confirm":true});
    let mut unconfirmed = apply.clone();
    unconfirmed["confirm"] = json!(false);
    assert!(
        call(&reader, &mut trace, "apply_package_changes", unconfirmed)
            .await
            .is_err()
    );
    assert!(
        !installed.exists(),
        "unconfirmed apply leaves no package files"
    );
    let accepted = data(
        call(&reader, &mut trace, "apply_package_changes", apply.clone())
            .await
            .expect("use original Plan"),
    );
    let operation = accepted["operation_id"]
        .as_str()
        .expect("actual operation ID");
    let result = terminal(&reader, &mut trace, operation).await;
    assert_eq!(result["state"], "succeeded", "{result}");
    error(
        call(&reader, &mut trace, "cancel_operation", json!({
            "operation_id":operation,"expected_revision":result["revision"],"idempotency_key":"cancel-after-completion",
        }))
        .await
        .expect("terminal task still reaches the shared Core cancellation rule"),
        "operation_not_cancellable",
    );
    assert_eq!(
        std::fs::read(installed.join("fixture.txt")).expect("installed archive payload"),
        b"verified anonymous HTTPS fixture"
    );
    let requests = source.requests.lock().await;
    assert!(requests.iter().any(|request| request == source.index_path));
    assert_eq!(
        requests
            .iter()
            .filter(|request| request.as_str() == source.archive_path)
            .count(),
        1,
        "one verified archive fetch"
    );
    assert!(
        source
            .headers_clean
            .load(std::sync::atomic::Ordering::SeqCst),
        "the endpoint receives only its declared repository authorization, with no unrelated headers or referrer"
    );
    drop(requests);
    let replay = data(
        call(&reader, &mut trace, "apply_package_changes", apply)
            .await
            .expect("existing idempotent result"),
    );
    assert_eq!(replay["operation_id"], operation);
    assert_eq!(replay["replayed"], true);
    std::fs::write(
        root.join("package-flow.json"),
        serde_json::to_vec_pretty(&trace).expect("redacted tool trace"),
    )
    .expect("record package evidence");
    reader.cancel().await.expect("close read client");
    https.finish().await;
    drop(owner);
    drop(daemon);
}

pub(super) async fn extension_provider_https(
    owner: &mut AlcomdClient,
    root: &Path,
    core: &CoreConfiguration,
) -> String {
    let https = HttpsFixture::start(root, core).await;
    let sa = https.sdk().await;
    let sb = https.sdk().await;
    let page = sa
        .list_tools(None)
        .await
        .expect("valid isolated HTTPS provider fixture");
    let cursor = page.next_cursor.expect("provider pagination");
    assert!(
        sb.list_tools(Some(
            rmcp::model::PaginatedRequestParams::default().with_cursor(Some(cursor))
        ))
        .await
        .is_ok(),
        "independent connections can reuse a cursor for the shared MCP caller"
    );
    let pure = alcomd_application::tool_public_name("dev.alcomd.tools-fixture", "echo");
    let result = sb
        .call_tool_once(
            CallToolRequestParams::new(pure).with_arguments(
                json!({"text":"direct HTTPS connection"})
                    .as_object()
                    .expect("valid isolated HTTPS provider fixture")
                    .clone(),
            ),
        )
        .await
        .expect("valid isolated HTTPS provider fixture");
    let CallToolResponse::Complete(result) = result else {
        panic!("normal result")
    };
    assert_ne!(result.is_error, Some(true));
    let directory = root.join("HTTPS-provider-project");
    project(&directory, false);
    let registered = owner
        .project_register(alcomd_protocol::ProjectRegisterParams {
            source: alcomd_protocol::ProjectSource::Absolute {
                path: directory.to_string_lossy().into_owned(),
            },
            idempotency_key: "provider-https-project".into(),
        })
        .await
        .expect("valid isolated HTTPS provider fixture")
        .project;
    let plan=super::extension_tools_flow::ext(&sa,"plan_remove",json!({"project_id":registered.project_id,"expected_revision":registered.content_revision,"package_id":"com.example.fixture","idempotency_key":"https-provider-plan"})).await.structured_content.expect("valid isolated HTTPS provider fixture");
    let plan = &plan["coreEffect"];
    let applied=super::extension_tools_flow::ext(&sa,"apply",json!({"plan_id":plan["planId"],"expected_revision":plan["projectRevision"],"idempotency_key":"https-provider-apply","confirm":true})).await;
    assert_ne!(applied.is_error, Some(true));
    let operation = applied
        .structured_content
        .expect("valid isolated HTTPS provider fixture")["coreEffect"]["operationId"]
        .as_str()
        .expect("valid isolated HTTPS provider fixture")
        .to_owned();
    let mut trace = vec![];
    assert_eq!(
        terminal(&sa, &mut trace, &operation).await["state"],
        "succeeded"
    );
    assert!(!directory.join("Packages/com.example.fixture").exists());
    stop(sa).await;
    stop(sb).await;
    https.finish().await;
    operation
}
