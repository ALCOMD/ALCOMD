use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
#[cfg(unix)]
use std::time::{SystemTime, UNIX_EPOCH};

use alcomd_client::{AlcomdClient, ClientConfig};
use alcomd_platform::IpcConfig;
static RPC_TEST_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn cli_settings_applies_only_the_requested_fields_at_the_given_revision() {
    let _serial = RPC_TEST_LOCK.lock().await;
    let (ipc, config, runtime) = isolated_configuration();
    let shutdown = Arc::new(AtomicBool::new(false));
    let daemon =
        alcomd_daemon::test_support::start_until(ipc, wait_for_shutdown(Arc::clone(&shutdown)))
            .await
            .expect("start owned daemon");
    let read = || {
        let response = run_group_cli(runtime.clone(), &["settings", "get"]);
        assert!(
            response.status.success(),
            "{}",
            String::from_utf8_lossy(&response.stderr)
        );
        serde_json::from_slice::<serde_json::Value>(&response.stdout).expect("settings result")["result"].clone()
    };
    let initial = read();
    let revision = initial["revision"]
        .as_u64()
        .expect("settings revision")
        .to_string();
    let args = [
        "settings",
        "update",
        "--expected-revision",
        &revision,
        "--update",
        r#"{"packages":{"showPrerelease":false}}"#,
        "--idempotency-key",
        "cli-settings-update",
    ];
    let preview = run_group_cli(
        runtime.clone(),
        &[&["--dry-run", "--yes"][..], &args].concat(),
    );
    assert!(!preview.status.success());
    assert_eq!(read(), initial);
    let response = run_group_cli(runtime.clone(), &args);
    assert!(
        response.status.success(),
        "{}",
        String::from_utf8_lossy(&response.stderr)
    );
    let saved = read();
    assert_eq!(saved["settings"]["packages"]["showPrerelease"], false);
    assert_eq!(saved["settings"]["packages"]["preferPrerelease"], false);
    let mut expected = initial["settings"].clone();
    expected["packages"]["showPrerelease"] = false.into();
    assert_eq!(saved["settings"], expected);
    let replay = run_group_cli(runtime.clone(), &args);
    assert!(replay.status.success());
    assert_eq!(replay.stdout, response.stdout);
    let mut new_request = args;
    *new_request.last_mut().expect("request key") = "cli-settings-new-request";
    let conflicting = run_group_cli(runtime.clone(), &new_request);
    assert!(!conflicting.status.success());
    assert_eq!(read(), saved);
    let mut sdk = AlcomdClient::connect(config)
        .await
        .expect("connect native client");
    let authoritative = sdk.settings_get().await.expect("read back from Core");
    assert_eq!(
        serde_json::to_value(authoritative).expect("serialize settings returned by Core"),
        saved
    );
    drop(sdk);
    shutdown.store(true, Ordering::SeqCst);
    daemon
        .await
        .expect("join owned daemon")
        .expect("stop owned daemon");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn cli_reports_human_and_json_status_over_real_ipc() {
    let _serial = RPC_TEST_LOCK.lock().await;
    let (ipc, client, runtime) = isolated_configuration();
    let shutdown = Arc::new(AtomicBool::new(false));
    let server_shutdown = Arc::clone(&shutdown);
    let daemon = alcomd_daemon::test_support::start_until(ipc, wait_for_shutdown(server_shutdown))
        .await
        .expect("start owned test daemon");
    wait_until_ready(client).await;
    let desktop = daemon.observe_desktop();
    for _ in 0..2 {
        let result = run_group_cli(
            runtime.clone(),
            &[
                "desktop",
                "open-unity-hub-download",
                "--idempotency-key",
                "cli-download",
            ],
        );
        assert!(result.status.success());
        let document: serde_json::Value =
            serde_json::from_slice(&result.stdout).expect("CLI desktop receipt");
        assert_eq!(document["result"]["outcome"], "requested");
    }
    assert_eq!(
        desktop
            .calls
            .lock()
            .expect("CLI desktop receipt")
            .as_slice(),
        [("download".to_owned(), None)]
    );

    let human_runtime = runtime.clone();
    let human = tokio::task::spawn_blocking(move || run_cli(false, human_runtime))
        .await
        .expect("join human CLI");
    assert!(human.status.success());
    assert!(human.stderr.is_empty());
    assert!(
        String::from_utf8(human.stdout)
            .expect("human stdout UTF-8")
            .contains("ALCOMD daemon")
    );

    let json_runtime = runtime.clone();
    let json = tokio::task::spawn_blocking(move || run_cli(true, json_runtime))
        .await
        .expect("join JSON CLI");
    assert!(json.status.success());
    assert!(json.stderr.is_empty());
    let value: serde_json::Value = serde_json::from_slice(&json.stdout).expect("JSON stdout");
    assert_eq!(value["type"], "result");
    assert_eq!(value["command"], "system status");
    assert_eq!(value["result"]["state"], "ready");
    assert_eq!(value["result"]["rpcVersion"], 1);

    let ndjson_runtime = runtime.clone();
    let ndjson =
        tokio::task::spawn_blocking(move || run_ndjson_cli(ndjson_runtime, &["system", "status"]))
            .await
            .expect("join NDJSON CLI");
    assert!(ndjson.status.success());
    assert!(ndjson.stderr.is_empty());
    let record: serde_json::Value = serde_json::from_slice(&ndjson.stdout).expect("NDJSON stdout");
    assert_eq!(record["type"], "result");
    assert_eq!(record["command"], "system status");

    for (arguments, expected_command) in [
        (&["client", "list"][..], "client list"),
        (&["operation", "list"][..], "operation list"),
        (&["project", "list"][..], "project list"),
        (&["repository", "list"][..], "repository list"),
        (&["unity", "list"][..], "unity list"),
    ] {
        let output = run_group_cli(runtime.clone(), arguments);
        assert!(output.status.success(), "{expected_command}");
        assert!(output.stderr.is_empty(), "{expected_command}");
        let document: serde_json::Value =
            serde_json::from_slice(&output.stdout).expect("group JSON stdout");
        assert_eq!(document["command"], expected_command);
    }

    let project_parent =
        std::env::temp_dir().join(format!("alcomd-cli-create-{}", std::process::id()));
    std::fs::create_dir(&project_parent).expect("owned project fixture directory");
    // Unix temporary directories can have symlinked ancestors (e.g. /var on macOS).
    #[cfg(unix)]
    let project_parent = project_parent
        .canonicalize()
        .expect("resolve fixture directory");
    let target_parent = project_parent.to_str().expect("UTF-8 fixture path");
    let creation = run_group_cli(
        runtime.clone(),
        &[
            "project",
            "create",
            target_parent,
            "CLI Project",
            "--unity-version",
            "2022.3.22f1",
            "--idempotency-key",
            "cli-create-contract",
        ],
    );
    assert!(
        creation.status.success(),
        "{}",
        String::from_utf8_lossy(&creation.stderr)
    );
    let created: serde_json::Value =
        serde_json::from_slice(&creation.stdout).expect("project create JSON stdout");
    assert_eq!(created["command"], "project create");
    assert_eq!(created["result"]["state"], "succeeded");
    assert!(created["result"]["result"]["projectId"].as_str().is_some());
    assert!(
        project_parent
            .join("CLI Project/ProjectSettings/ProjectVersion.txt")
            .is_file()
    );
    let archive = project_parent.join("CLI archive.zip");
    let archive = archive.to_str().expect("UTF-8 archive path");
    let created_id = created["result"]["result"]["projectId"]
        .as_str()
        .expect("new project ID");
    let refused = run_group_cli(
        runtime.clone(),
        &[
            "backup",
            "create",
            created_id,
            "--expected-revision",
            "1",
            "--destination-file",
            archive,
            "--idempotency-key",
            "must-not-write",
            "--dry-run",
            "--yes",
        ],
    );
    assert!(!refused.status.success());
    assert!(!std::path::Path::new(archive).exists());
    let error: serde_json::Value =
        serde_json::from_slice(&refused.stderr).expect("structured usage error");
    assert_eq!(error["error"]["code"], "invalid_arguments");

    let copy_target = project_parent.join("Reviewed copy");
    let preview = run_group_cli(
        runtime.clone(),
        &[
            "project",
            "copy",
            created_id,
            target_parent,
            "Reviewed copy",
            "--expected-revision",
            "1",
            "--plan-idempotency-key",
            "copy-review",
            "--dry-run",
            "--yes",
        ],
    );
    assert!(
        preview.status.success(),
        "{}",
        String::from_utf8_lossy(&preview.stderr)
    );
    assert!(!copy_target.exists());
    let document: serde_json::Value =
        serde_json::from_slice(&preview.stdout).expect("copy preview JSON");
    let plan_id = document["result"]["plan"]["planId"]
        .as_str()
        .expect("frozen copy plan ID");
    let apply = [
        "project",
        "apply-copy",
        plan_id,
        "--idempotency-key",
        "copy-apply",
        "--no-wait",
        "--yes",
    ];
    let mut accepted = None;
    for _ in 0..2 {
        let response = run_group_cli(runtime.clone(), &apply);
        assert!(
            response.status.success(),
            "{}",
            String::from_utf8_lossy(&response.stderr)
        );
        let document: serde_json::Value =
            serde_json::from_slice(&response.stdout).expect("copy result JSON");
        let operation = document["result"]["operationId"]
            .as_str()
            .expect("accepted operation ID")
            .to_owned();
        if let Some(previous) = &accepted {
            assert_eq!(previous, &operation);
            assert_eq!(document["result"]["replayed"], true);
        }
        accepted = Some(operation);
    }
    let copy_id = accepted.expect("accepted copy operation");
    let copy_result = run_group_cli(runtime.clone(), &["operation", "follow", &copy_id]);
    assert!(
        copy_result.status.success(),
        "{}",
        String::from_utf8_lossy(&copy_result.stderr)
    );
    let receipt: serde_json::Value =
        serde_json::from_slice(&copy_result.stdout).expect("copy receipt");
    let progress = &receipt["result"]["progress"];
    assert_eq!(progress["overallPercent"], 100);
    assert_eq!(progress["unit"], "bytes");
    assert!(progress["total"].as_u64().is_some_and(|bytes| bytes > 0));
    assert_eq!(progress["completed"], progress["total"]);
    let follow = run_ndjson_cli(runtime.clone(), &["operation", "follow", &copy_id]);
    assert!(follow.status.success());
    assert!(follow.stderr.is_empty());
    let records: Vec<serde_json::Value> = std::str::from_utf8(&follow.stdout)
        .expect("UTF-8")
        .lines()
        .map(|line| serde_json::from_str(line).expect("NDJSON record"))
        .collect();
    let updates: Vec<_> = records
        .iter()
        .filter(|record| record["type"] == "progress")
        .collect();
    assert_eq!(updates.len(), 1, "one terminal snapshot on reattachment");
    assert_eq!(updates[0]["operationId"], copy_id);
    assert_eq!(&updates[0]["progress"], progress);
    let detail = run_group_cli(
        runtime.clone(),
        &["operation", "get", &copy_id, "--include-progress-items"],
    );
    assert!(detail.status.success());
    let detail: serde_json::Value = serde_json::from_slice(&detail.stdout).expect("get operation");
    assert_eq!(&detail["result"]["progress"], progress);
    assert!(
        copy_target
            .join("ProjectSettings/ProjectVersion.txt")
            .is_file()
    );
    let page = run_group_cli(runtime.clone(), &["project", "list", "--limit", "1"]);
    assert!(page.status.success());
    let page: serde_json::Value = serde_json::from_slice(&page.stdout).expect("first project page");
    let cursor = &page["result"]["nextCursor"];
    assert!(cursor.is_object());
    let next = run_group_cli(
        runtime.clone(),
        &[
            "project",
            "list",
            "--limit",
            "1",
            "--cursor",
            &cursor.to_string(),
        ],
    );
    assert!(
        next.status.success(),
        "{}",
        String::from_utf8_lossy(&next.stderr)
    );
    let next: serde_json::Value =
        serde_json::from_slice(&next.stdout).expect("second project page");
    let first_item = &page["result"]["projects"][0]["projectId"];
    let next_item = &next["result"]["projects"][0]["projectId"];
    assert!(first_item.is_string() && next_item.is_string());
    assert_ne!(first_item, next_item);

    let backup = run_group_cli(
        runtime.clone(),
        &[
            "backup",
            "create",
            created_id,
            "--expected-revision",
            "1",
            "--destination-file",
            archive,
            "--idempotency-key",
            "cli-backup-file",
        ],
    );
    assert!(
        backup.status.success(),
        "{}",
        String::from_utf8_lossy(&backup.stderr)
    );
    let saved: serde_json::Value =
        serde_json::from_slice(&backup.stdout).expect("backup create JSON");
    assert_eq!(saved["command"], "backup create");
    assert_eq!(saved["result"]["state"], "succeeded");
    assert_eq!(saved["result"]["result"]["archiveName"], "CLI archive.zip");

    let restored = project_parent.join("CLI Restored");
    let restore = run_group_cli(
        runtime.clone(),
        &[
            "backup",
            "restore",
            archive,
            "--destination-directory",
            restored.to_str().expect("UTF-8 project path"),
            "--idempotency-key",
            "cli-restore-file",
            "--yes",
        ],
    );
    assert!(
        restore.status.success(),
        "{}",
        String::from_utf8_lossy(&restore.stderr)
    );
    let restore: serde_json::Value =
        serde_json::from_slice(&restore.stdout).expect("backup restore JSON");
    assert_eq!(restore["command"], "backup restore");
    assert_eq!(restore["result"]["state"], "succeeded");
    let operations = run_group_cli(runtime.clone(), &["operation", "list", "--limit", "1"]);
    assert!(operations.status.success());
    let first: serde_json::Value =
        serde_json::from_slice(&operations.stdout).expect("parse first task page");
    let cursor = &first["result"]["nextCursor"];
    assert!(cursor["createdAtMs"].is_u64() && cursor["operationId"].is_string());
    let next = run_group_cli(
        runtime.clone(),
        &[
            "operation",
            "list",
            "--limit",
            "1",
            "--cursor",
            &cursor.to_string(),
        ],
    );
    assert!(next.status.success());
    let next: serde_json::Value =
        serde_json::from_slice(&next.stdout).expect("parse continued task page");
    assert_ne!(
        first["result"]["operations"][0]["operationId"],
        next["result"]["operations"][0]["operationId"]
    );
    let incomplete = run_group_cli(
        runtime.clone(),
        &["operation", "list", "--cursor", r#"{"createdAtMs":0}"#],
    );
    assert_eq!(incomplete.status.code(), Some(2));
    assert!(
        restored
            .join("ProjectSettings/ProjectVersion.txt")
            .is_file()
    );
    project_catalog_parity(&runtime, &project_parent, created_id);
    std::fs::remove_dir_all(&project_parent).expect("remove owned project fixture directory");

    let confirmation_runtime = runtime.clone();
    let confirmation =
        tokio::task::spawn_blocking(move || run_confirmation_required_cli(confirmation_runtime))
            .await
            .expect("join confirmation CLI");
    assert_eq!(confirmation.status.code(), Some(1));
    assert!(confirmation.stdout.is_empty());
    let confirmation_error: serde_json::Value =
        serde_json::from_slice(&confirmation.stderr).expect("confirmation JSON stderr");
    assert_eq!(confirmation_error["type"], "error");
    assert_eq!(confirmation_error["error"]["code"], "confirmation_required");

    shutdown.store(true, Ordering::Release);
    let daemon_result = tokio::time::timeout(Duration::from_secs(2), daemon)
        .await
        .expect("daemon stops before timeout")
        .expect("join daemon");
    assert!(
        daemon_result.is_ok(),
        "daemon stopped with error: {daemon_result:?}"
    );

    let absent_runtime = runtime.clone();
    let absent = tokio::task::spawn_blocking(move || run_cli(false, absent_runtime))
        .await
        .expect("join absent-daemon CLI");
    assert!(!absent.status.success());
    assert!(absent.stdout.is_empty());
    assert!(!absent.stderr.is_empty());

    let usage = Command::new(env!("CARGO_BIN_EXE_alcomd-cli"))
        .arg("not-a-command")
        .output()
        .expect("run invalid CLI");
    assert_eq!(usage.status.code(), Some(2));
    assert!(usage.stdout.is_empty());

    let completion = Command::new(env!("CARGO_BIN_EXE_alcomd-cli"))
        .args(["--no-start-daemon", "completion", "powershell"])
        .output()
        .expect("run static completion");
    assert!(completion.status.success());
    assert!(completion.stderr.is_empty());
    assert!(
        String::from_utf8(completion.stdout)
            .expect("completion UTF-8")
            .contains("Register-ArgumentCompleter")
    );

    if let Some(runtime) = runtime {
        let _ = std::fs::remove_dir_all(runtime);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn cli_refresh_all_projects_returns_and_replays_the_batch_receipt() {
    let _serial = RPC_TEST_LOCK.lock().await;
    let (ipc, client, runtime) = isolated_configuration();
    let (shutdown, stopped) = tokio::sync::oneshot::channel();
    let daemon = alcomd_daemon::test_support::start_until(ipc, async {
        let _ = stopped.await;
    })
    .await
    .expect("start isolated Core");
    wait_until_ready(client).await;

    for replayed in [false, true] {
        let output = run_group_cli(
            runtime.clone(),
            &["project", "refresh-all", "--idempotency-key", "cli-refresh"],
        );
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let output: serde_json::Value =
            serde_json::from_slice(&output.stdout).expect("refresh receipt JSON");
        assert_eq!(output["command"], "project refresh-all");
        assert_eq!(output["result"]["updated"], 0);
        assert_eq!(output["result"]["failed"], 0);
        assert_eq!(output["result"]["registered"], 0);
        assert_eq!(output["result"]["replayed"], replayed);
    }
    shutdown.send(()).expect("stop isolated Core");
    assert!(daemon.await.expect("join isolated Core").is_ok());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn cli_streams_batch_progress_before_receiving_the_typed_preview_result() {
    use std::io::{BufRead, BufReader};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let _serial = RPC_TEST_LOCK.lock().await;
    let (ipc, config, runtime) = isolated_configuration();
    let (shutdown, stopped) = tokio::sync::oneshot::channel();
    let daemon = alcomd_daemon::test_support::start_until(ipc, async {
        let _ = stopped.await;
    })
    .await
    .expect("start isolated Core");
    wait_until_ready(config.clone()).await;
    let mut reader = AlcomdClient::connect(config)
        .await
        .expect("independent reader");
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("fixture");
    let address = listener.local_addr().expect("address");
    let path = std::env::temp_dir().join(format!(
        "alcomd-cli-preview-{}-{}.txt",
        std::process::id(),
        address.port()
    ));
    std::fs::write(
        &path,
        format!("http://{address}/one\nhttp://{address}/two\n"),
    )
    .expect("list");
    let inspected = reader
        .repository_list_import_inspect(path.to_str().expect("path").into())
        .await
        .expect("inspection");
    let mut command = Command::new(env!("CARGO_BIN_EXE_alcomd-cli"));
    command.args(["--no-start-daemon", "--ndjson"]);
    if let Some(runtime) = runtime {
        command.arg("--runtime-dir").arg(runtime);
    }
    let mut cli = command
        .args(["repository", "preview-list-import"])
        .arg(&path)
        .args([
            "--expected-fingerprint",
            &inspected.fingerprint,
            "--idempotency-key",
            "preview-cli",
        ])
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("start CLI");
    let stdout = cli.stdout.take().expect("piped output");
    let (sent, mut live) = tokio::sync::mpsc::unbounded_channel();
    let output = tokio::task::spawn_blocking(move || {
        let mut records = Vec::new();
        for line in BufReader::new(stdout).lines() {
            let record: serde_json::Value =
                serde_json::from_str(&line.expect("read")).expect("NDJSON");
            if record["type"] == "progress" && record["progress"]["completed"] == 1 {
                sent.send(record.clone()).expect("deliver progress");
            }
            records.push(record);
        }
        (cli.wait().expect("CLI exit"), records)
    });
    // Release the second response only once the first result is visible on stdout.
    let serve = async {
        for i in 1..=2 {
            let (mut stream, _) = listener.accept().await.expect("review request");
            let mut request = [0_u8; 4096];
            assert!(stream.read(&mut request).await.expect("HTTP") > 0);
            if i == 2 {
                let record = live.recv().await.expect("live counter");
                assert_eq!(record["progress"]["total"], 2);
                assert_eq!(record["progress"]["overallPercent"], 47);
                let snapshot = reader
                    .operation_get(record["operationId"].as_str().expect("identifier").into())
                    .await
                    .expect("other reader");
                assert_eq!(snapshot.kind, "repositories.listImport.preview");
                assert_eq!(
                    snapshot.progress.expect("summary").overall_percent,
                    Some(47)
                );
            }
            let body = format!(r#"{{"name":"Test {i}","id":"example.{i}","packages":{{}}}}"#);
            stream
                .write_all(
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    )
                    .as_bytes(),
                )
                .await
                .expect("respond");
        }
    };
    tokio::time::timeout(Duration::from_secs(12), serve)
        .await
        .expect("progress before completion");
    let (status, records) = output.await.expect("join");
    assert!(status.success());
    let result = &records.last().expect("typed result")["result"];
    assert_eq!(result["items"].as_array().expect("preview rows").len(), 2);
    assert!(result["previewId"].is_string());
    std::fs::remove_file(path).expect("release list");
    drop(reader);
    shutdown.send(()).expect("stop");
    daemon.await.expect("join Core").expect("exit Core");
}

fn project_catalog_parity(runtime: &Option<PathBuf>, root: &std::path::Path, project_id: &str) {
    let run = |args: &[&str]| -> serde_json::Value {
        let result = run_group_cli(runtime.clone(), args);
        assert!(
            result.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&result.stderr)
        );
        serde_json::from_slice::<serde_json::Value>(&result.stdout).expect("CLI JSON")["result"]
            .clone()
    };
    let initial = run(&["project", "get", project_id]);
    let initial_revision = initial["project"]["revision"]
        .as_u64()
        .expect("registry revision");
    let content_revision = initial["project"]["contentRevision"]
        .as_u64()
        .expect("project content revision");
    let favorite = run(&[
        "project",
        "set-favorite",
        project_id,
        "true",
        "--expected-revision",
        &initial_revision.to_string(),
        "--idempotency-key",
        "catalog-favorite",
    ]);
    assert_eq!(favorite["project"]["favorite"], true);
    assert_eq!(favorite["project"]["revision"], initial_revision + 1);
    assert_eq!(favorite["project"]["contentRevision"], content_revision);
    let view = r#"{"search":"CLI Project","sort":"name","descending":false}"#;
    let page = run(&["project", "list", "--view", view, "--limit", "1"]);
    assert_eq!(page["projects"][0]["projectId"], project_id);
    assert!(page["viewSequence"].is_u64());
    let source = root.join("Source");
    std::fs::create_dir(&source).expect("owned local package");
    std::fs::write(
        source.join("package.json"),
        r#"{"name":"com.example.parity","version":"1.0.0"}"#,
    )
    .expect("write local package manifest");
    let enroll = run(&[
        "package",
        "user-package",
        "register",
        source.to_str().expect("fixture path"),
        "--idempotency-key",
        "catalog-enroll",
    ]);
    let user = &enroll["userPackage"];
    let id = user["userPackageId"]
        .as_str()
        .expect("registered package ID");
    assert_eq!(
        run(&["package", "user-package", "get", id])["userPackage"],
        *user
    );
    assert_eq!(
        run(&["package", "user-package", "list"])["userPackages"][0],
        *user
    );
    let page = run(&[
        "package",
        "candidates",
        project_id,
        "--expected-content-revision",
        &content_revision.to_string(),
        "--view",
        r#"{"kind":"summary","packageIds":["com.example.parity"]}"#,
    ]);
    assert_eq!(
        page["items"][0]["recommended"]["candidate"]["version"], "1.0.0",
        "{page}"
    );
    let intent = r#"{"kind":"install","packageId":"com.example.parity"}"#;
    let plan = run(&[
        "package",
        "bulk",
        project_id,
        "--expected-content-revision",
        &content_revision.to_string(),
        "--intent",
        intent,
        "--dry-run",
        "--yes",
    ]);
    let plan_id = plan["planId"].as_str().expect("reviewed plan");
    assert_eq!(plan["contentRevision"], content_revision);
    let logs = run(&["logs", "read"]);
    let logged_plan = logs["entries"]
        .as_array()
        .expect("operation log entries")
        .iter()
        .filter(|entry| entry["step"] == "planned")
        .filter_map(|entry| {
            serde_json::from_str::<serde_json::Value>(entry["details"].as_str()?).ok()
        })
        .find(|details| details["planId"] == plan_id)
        .expect("reviewed plan details in the operation log");
    assert_eq!(logged_plan["action"], plan["action"]);
    assert_eq!(logged_plan["projectId"], project_id);
    assert_eq!(logged_plan["contentRevision"], content_revision);
    assert_eq!(
        logged_plan["mutations"][0]["packageId"],
        "com.example.parity"
    );
    assert_eq!(logged_plan["mutations"][0]["toVersion"], "1.0.0");
    let applied = run(&[
        "package",
        "apply-plan",
        plan_id,
        "--idempotency-key",
        "catalog-apply",
        "--yes",
    ]);
    assert_eq!(applied["state"], "succeeded", "{applied}");
    let settled = run(&["project", "get", project_id]);
    assert_eq!(settled["project"]["favorite"], true);
    let next_content_revision = settled["project"]["contentRevision"]
        .as_u64()
        .expect("committed project content revision");
    assert!(next_content_revision > content_revision);
    let reinstall = run(&[
        "package",
        "reinstall",
        project_id,
        "--expected-content-revision",
        &next_content_revision.to_string(),
        "--package-id",
        "com.example.parity",
        "--dry-run",
    ]);
    assert_eq!(reinstall["action"], "reinstall");
    let refreshed = run(&[
        "package",
        "user-package",
        "refresh",
        id,
        "--expected-revision",
        &user["revision"].to_string(),
        "--idempotency-key",
        "catalog-refresh",
    ]);
    let removed = run(&[
        "package",
        "user-package",
        "unregister",
        id,
        "--expected-revision",
        &refreshed["userPackage"]["revision"].to_string(),
        "--idempotency-key",
        "catalog-remove",
        "--yes",
    ]);
    assert_eq!(removed["unregistered"], true);
    assert!(source.is_dir());
}

fn run_confirmation_required_cli(runtime: Option<PathBuf>) -> std::process::Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_alcomd-cli"));
    command.arg("--no-start-daemon").arg("--json");
    if let Some(runtime) = runtime {
        command.arg("--runtime-dir").arg(runtime);
    }
    command.args([
        "package",
        "apply-plan",
        "00000000-0000-4000-8000-000000000001",
        "--idempotency-key",
        "confirmation-contract",
    ]);
    command.output().expect("run confirmation CLI")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn cli_lists_clients_with_grouped_connections_and_keeps_offline_clients() {
    let _serial = RPC_TEST_LOCK.lock().await;
    let (ipc, config, runtime) = isolated_configuration();
    let shutdown = Arc::new(AtomicBool::new(false));
    let daemon =
        alcomd_daemon::test_support::start_until(ipc, wait_for_shutdown(Arc::clone(&shutdown)))
            .await
            .expect("owned isolated Core");
    wait_until_ready(config.clone()).await;
    let config = config.with_client_name("CLI connection visibility fixture");
    let client = AlcomdClient::connect(config.clone())
        .await
        .expect("native client");
    let second_client = AlcomdClient::connect(config)
        .await
        .expect("second connection from the same client");

    let catalog = || {
        let output = run_group_cli(runtime.clone(), &["client", "list", "--kind", "native"]);
        assert!(output.status.success(), "{output:?}");
        let document: serde_json::Value =
            serde_json::from_slice(&output.stdout).expect("client catalog");
        document["result"]["items"]
            .as_array()
            .expect("native rows")
            .clone()
    };
    let rows = || {
        catalog()
            .into_iter()
            .filter(|row| row["clientName"] == "CLI connection visibility fixture")
            .collect::<Vec<_>>()
    };
    let active = rows();
    assert_eq!(active.len(), 1);
    assert_eq!(active[0]["kind"], "native");
    assert_eq!(active[0]["status"], "connected");
    assert_eq!(active[0]["connectionCount"], 2);
    assert_eq!(active[0]["transports"], serde_json::json!(["ipc"]));
    assert!(active[0].get("connectionId").is_none());
    drop(client);
    drop(second_client);
    let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
    loop {
        let entries = rows();
        assert_eq!(
            entries.len(),
            1,
            "disconnected client remains in the catalog"
        );
        if entries[0]["status"] == "offline" {
            assert_eq!(entries[0]["connectionCount"], 0);
            assert_eq!(entries[0]["transports"], serde_json::json!(["ipc"]));
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "disconnected client did not transition to offline"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }

    let installed_name = "CLI installer declaration fixture";
    for (argument, registered) in [("true", true), ("false", false)] {
        let output = run_group_cli(
            runtime.clone(),
            &[
                "client",
                "declare",
                "--name",
                installed_name,
                "--installed",
                argument,
            ],
        );
        assert!(output.status.success(), "{output:?}");
        let document: serde_json::Value =
            serde_json::from_slice(&output.stdout).expect("client declaration");
        assert_eq!(document["command"], "client declare");
        assert_eq!(document["result"]["registered"], registered);
        assert_eq!(
            catalog()
                .iter()
                .any(|row| row["clientName"] == installed_name),
            registered
        );
    }

    let transport = run_group_cli(runtime.clone(), &["mcp", "transport"]);
    assert!(transport.status.success(), "{transport:?}");
    let observed: serde_json::Value =
        serde_json::from_slice(&transport.stdout).expect("MCP observations");
    assert!(
        observed["result"]["observers"]
            .as_array()
            .expect("observers")
            .is_empty()
    );

    shutdown.store(true, Ordering::Release);
    assert!(daemon.await.expect("stop isolated Core").is_ok());
}

#[path = "../../../crates/alcomd-testing/fixtures/m8/mcp_package.rs"]
mod native_entries;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn installed_extension_commands_run_through_the_native_cli() {
    use alcomd_protocol::OperationState;
    fn successful(output: std::process::Output) -> serde_json::Value {
        assert!(output.status.success(), "{output:?}");
        serde_json::from_slice::<serde_json::Value>(&output.stdout).expect("CLI response")["result"]
            .clone()
    }
    let _serial = RPC_TEST_LOCK.lock().await;
    let (ipc, config, runtime) = isolated_configuration();
    let shutdown = Arc::new(AtomicBool::new(false));
    let root = std::env::temp_dir().join(format!(
        "alcomd-cli-entry-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("test clock after Unix epoch")
            .as_nanos()
    ));
    let data = root.join("data");
    std::fs::create_dir_all(&data).expect("isolated data directory");
    let daemon = alcomd_daemon::test_support::start_with_data_until(
        ipc,
        alcomd_platform::DataConfig::isolated(data),
        wait_for_shutdown(Arc::clone(&shutdown)),
    )
    .await
    .expect("owned Core");
    wait_until_ready(config.clone()).await;
    let mut owner = AlcomdClient::connect(config).await.expect("native owner");
    let archive = root.join("test.alcomdextension");
    native_entries::package(&archive, false);
    let direct = [
        "extension",
        "install",
        archive.to_str().expect("fixture path"),
        "--idempotency-key",
        "cli-install-entry",
    ];
    let result = successful(run_group_cli(runtime.clone(), &direct));
    let replay = successful(run_group_cli(runtime.clone(), &direct));
    assert_eq!(result["operationId"], replay["operationId"]);
    assert_eq!(replay["replayed"], true);
    let operation = result["operationId"]
        .as_str()
        .expect("install operation")
        .to_owned();
    tokio::time::timeout(Duration::from_secs(30), async {
        loop {
            let state = owner
                .operation_get(operation.clone())
                .await
                .expect("install status")
                .state;
            match state {
                OperationState::Succeeded => break,
                OperationState::Failed | OperationState::Cancelled => panic!("install {state:?}"),
                _ => tokio::time::sleep(Duration::from_millis(20)).await,
            }
        }
    })
    .await
    .expect("install deadline");
    let id = native_entries::ID;
    let update_args = [
        "extension",
        "update",
        id,
        archive.to_str().expect("fixture path"),
        "--data-choice",
        "reuse",
    ];
    let update = successful(run_group_cli(runtime.clone(), &update_args));
    let updated = update["operationId"].as_str().expect("direct update");
    tokio::time::timeout(Duration::from_secs(30), async {
        loop {
            match owner
                .operation_get(updated.into())
                .await
                .expect("update status")
                .state
            {
                OperationState::Succeeded => break,
                OperationState::Failed | OperationState::Cancelled => panic!("update failed"),
                _ => tokio::time::sleep(Duration::from_millis(20)).await,
            }
        }
    })
    .await
    .expect("update deadline");
    std::fs::remove_file(&archive).expect("remove disposable input after update");
    let recovered = successful(run_group_cli(runtime.clone(), &direct));
    assert_eq!(result["operationId"], recovered["operationId"]);
    assert_eq!(recovered["replayed"], true);
    let mut changed = direct.to_vec();
    changed.push("--enable");
    let conflict = run_group_cli(runtime.clone(), &changed);
    assert!(!conflict.status.success());
    let failure: serde_json::Value = serde_json::from_slice(&conflict.stderr).expect("conflict");
    assert_eq!(failure["error"]["code"], "idempotency_conflict");
    let record = owner
        .extension_get(id.into())
        .await
        .expect("installed")
        .extension;
    let listed = successful(run_group_cli(runtime.clone(), &["extension", "list"]));
    let row = listed["extensions"]
        .as_array()
        .expect("installed extensions")
        .iter()
        .find(|item| item["extensionId"] == id)
        .expect("installed extension row");
    let inspected = successful(run_group_cli(runtime.clone(), &["extension", "get", id]));
    for projection in [row, &inspected["extension"]] {
        assert_eq!(projection["displayName"], "Disposable tool provider");
        assert_eq!(projection["description"], "Tools for isolated tests.");
        assert_eq!(
            projection["localizations"]["zh-Hant-TW"]["description"],
            "測試用工具。"
        );
    }
    let enabled = successful(run_group_cli(
        runtime.clone(),
        &[
            "extension",
            "enable",
            id,
            "--expected-revision",
            &record.revision.to_string(),
            "--idempotency-key",
            "cli-enable-entry",
            "--yes",
        ],
    ));
    assert_eq!(enabled["extension"]["localizations"], row["localizations"]);
    let output = run_group_cli(
        runtime.clone(),
        &["extension", "commands", "--extension-id", id],
    );
    assert!(output.status.success(), "{output:?}");
    let page: serde_json::Value = serde_json::from_slice(&output.stdout).expect("commands");
    assert!(
        page["result"]["commands"]
            .as_array()
            .expect("commands")
            .iter()
            .any(|item| item["name"] == "projects")
    );
    let echo = [
        "extension",
        "run",
        id,
        "echo",
        "--arguments",
        r#"{"text":"cli"}"#,
        "--idempotency-key",
        "cli-echo-1",
        "--catalog-fingerprint",
        page["result"]["catalogFingerprint"]
            .as_str()
            .expect("snapshot"),
    ];
    let mut outdated = echo;
    *outdated.last_mut().expect("fingerprint") =
        "0000000000000000000000000000000000000000000000000000000000000000";
    assert!(!run_group_cli(runtime.clone(), &outdated).status.success());
    let output = run_group_cli(runtime.clone(), &echo);
    assert!(output.status.success(), "{output:?}");
    let response: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("command reply");
    assert_eq!(response["result"]["data"], serde_json::json!({"cli":"cli"}));
    let replay = successful(run_group_cli(runtime.clone(), &echo));
    assert_eq!(replay["replayed"], true);
    assert_eq!(replay["executionId"], response["result"]["executionId"]);
    let query = serde_json::json!({"source":"extension_report","extensionId":id,"relatedExecutionId":replay["executionId"]});
    let history = successful(run_group_cli(
        runtime.clone(),
        &["logs", "read", "--filter", &query.to_string()],
    ));
    assert_eq!(history["entries"].as_array().expect("activity").len(), 1);
    assert_eq!(history["entries"][0]["details"], "Test message processed");
    let mut dry = vec!["--dry-run", "--yes"];
    dry.extend(echo);
    assert!(!run_group_cli(runtime.clone(), &dry).status.success());
    let disabled = successful(run_group_cli(
        runtime.clone(),
        &[
            "extension",
            "disable",
            id,
            "--expected-revision",
            &enabled["extension"]["revision"].to_string(),
            "--idempotency-key",
            "cli-disable-entry",
            "--yes",
        ],
    ));
    let removed = successful(run_group_cli(
        runtime.clone(),
        &["extension", "commands", "--extension-id", id],
    ));
    assert_eq!(removed["commands"], serde_json::json!([]));
    let mut fresh = echo;
    fresh[7] = "cli-echo-new";
    let check_receipt = || {
        for args in [&echo[..], &echo[..8]] {
            let receipt = successful(run_group_cli(runtime.clone(), args));
            assert_eq!(receipt["replayed"], true);
            assert_eq!(receipt["executionId"], response["result"]["executionId"]);
            assert_eq!(receipt["data"], response["result"]["data"]);
        }
        let denied = run_group_cli(runtime.clone(), &fresh[..8]);
        assert!(!denied.status.success());
        let failure: serde_json::Value =
            serde_json::from_slice(&denied.stderr).expect("missing provider");
        assert_eq!(failure["error"]["code"], "mcp_tool_provider_unavailable");
        let mut conflicting = echo;
        conflicting[5] = r#"{"text":"changed"}"#;
        let conflict = run_group_cli(runtime.clone(), &conflicting);
        assert!(!conflict.status.success());
        let failure: serde_json::Value =
            serde_json::from_slice(&conflict.stderr).expect("key conflict");
        assert_eq!(failure["error"]["code"], "idempotency_conflict");
    };
    check_receipt();
    let uninstall = successful(run_group_cli(
        runtime.clone(),
        &[
            "extension",
            "plan-uninstall",
            id,
            "--expected-revision",
            &disabled["extension"]["revision"].to_string(),
        ],
    ));
    let accepted = successful(run_group_cli(
        runtime.clone(),
        &[
            "extension",
            "apply-uninstall",
            uninstall["plan"]["planId"].as_str().expect("removal plan"),
            "--idempotency-key",
            "cli-uninstall-entry",
            "--yes",
        ],
    ));
    for _ in 0..500 {
        let status = owner
            .operation_get(
                accepted["operationId"]
                    .as_str()
                    .expect("removal task")
                    .into(),
            )
            .await
            .expect("removal status");
        if status.state == OperationState::Succeeded {
            break;
        }
        assert!(!matches!(
            status.state,
            OperationState::Failed | OperationState::Cancelled
        ));
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(owner.extension_get(id.into()).await.is_err());
    check_receipt();
    drop(owner);
    shutdown.store(true, Ordering::Release);
    assert!(daemon.await.expect("stop isolated Core").is_ok());
    std::fs::remove_dir_all(root).expect("release fixture");
}

async fn wait_for_shutdown(shutdown: Arc<AtomicBool>) {
    while !shutdown.load(Ordering::Acquire) {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

fn run_cli(json: bool, runtime: Option<PathBuf>) -> std::process::Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_alcomd-cli"));
    command.arg("--no-start-daemon");
    if json {
        command.arg("--json");
    }
    if let Some(runtime) = runtime {
        command.arg("--runtime-dir").arg(runtime);
    }
    command.args(["system", "status"]);
    command.output().expect("run CLI")
}

fn run_ndjson_cli(runtime: Option<PathBuf>, arguments: &[&str]) -> std::process::Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_alcomd-cli"));
    command.arg("--no-start-daemon").arg("--ndjson");
    if let Some(runtime) = runtime {
        command.arg("--runtime-dir").arg(runtime);
    }
    command.args(arguments);
    command.output().expect("run NDJSON CLI")
}

#[test]
fn offline_cleanup_requires_confirmation_and_rejects_profile_overrides() {
    for (flags, code) in [
        (&[][..], "confirmation_required"),
        (&["--dry-run"][..], "invalid_arguments"),
        (&["--data-dir", "isolated"][..], "invalid_arguments"),
        (&["--runtime-dir", "isolated"][..], "invalid_arguments"),
    ] {
        let output = run_group_cli(None, &[flags, &["system", "clear-local-data"]].concat());
        assert!(!output.status.success());
        let response: serde_json::Value = serde_json::from_slice(if output.stdout.is_empty() {
            &output.stderr
        } else {
            &output.stdout
        })
        .expect("structured failure");
        assert_eq!(response["error"]["code"], code);
    }
}

fn run_group_cli(runtime: Option<PathBuf>, arguments: &[&str]) -> std::process::Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_alcomd-cli"));
    command.arg("--no-start-daemon").arg("--json");
    if let Some(runtime) = runtime {
        command.arg("--runtime-dir").arg(runtime);
    }
    command.args(arguments);
    command.output().expect("run command group CLI")
}

async fn wait_until_ready(config: ClientConfig) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
    loop {
        match AlcomdClient::connect(config.clone()).await {
            Ok(_) => return,
            Err(_) if tokio::time::Instant::now() < deadline => {
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
            Err(error) => panic!("daemon did not become ready: {error}"),
        }
    }
}

#[cfg(unix)]
fn isolated_configuration() -> (IpcConfig, ClientConfig, Option<PathBuf>) {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock after epoch")
        .as_nanos();
    #[cfg(target_os = "macos")]
    let base = PathBuf::from("/private/tmp");
    #[cfg(not(target_os = "macos"))]
    let base = std::env::temp_dir();
    let path = base.join(format!("acm1-cli-{}-{nonce}", std::process::id()));
    (
        IpcConfig::isolated(path.clone()),
        ClientConfig::default()
            .without_daemon_start()
            .with_runtime_directory(path.clone()),
        Some(path),
    )
}

#[cfg(windows)]
fn isolated_configuration() -> (IpcConfig, ClientConfig, Option<PathBuf>) {
    (
        IpcConfig::default(),
        ClientConfig::default().without_daemon_start(),
        None,
    )
}

#[test]
fn repository_export_help_identifies_the_destination_and_confirmation() {
    let output = Command::new(env!("CARGO_BIN_EXE_alcomd-cli"))
        .args(["repository", "export-list-file", "--help"])
        .output()
        .expect("read export help");
    assert!(output.status.success());
    let help = String::from_utf8(output.stdout).expect("UTF-8 help");
    assert!(help.contains("<DESTINATION_FILE>"), "{help}");
    assert!(help.contains("--yes"), "{help}");
    assert!(help.contains("may contain credentials"), "{help}");
}
