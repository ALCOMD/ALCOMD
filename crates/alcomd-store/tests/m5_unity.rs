use std::fs;
use std::path::PathBuf;

use alcomd_application::{
    IdempotencyKey, M3RegistryStore, M5UnityErrorCode, M5UnityStore, ManifestState, PrincipalId,
    ProjectObservation, ProjectType, Revision, StateStore, UnityArchitecture,
    UnityInstallationObservation, UnityLaunchState, UnitySourceKind,
};
use alcomd_store::StateStoreHandle;
use uuid::Uuid;

#[tokio::test]
async fn shared_unity_resources_keep_mcp_receipts_and_require_the_workflow_context() {
    use alcomd_application::{
        AccessContext, ToolAuthentication, with_log_caller, with_workflow_authentication,
    };

    let directory = TestDirectory::new();
    let path = directory.0.join("state.db");
    let store = StateStoreHandle::open(path.clone()).expect("open store");
    let owner = AccessContext::local_owner();
    let access = AccessContext::local_mcp();
    let caller = access.principal().clone();
    let project = store
        .register_project(owner.principal().clone(), project(), key("project"), 3)
        .await
        .expect("register shared project")
        .value;
    let observations = vec![installation_observation()];
    let (page, replayed) = with_workflow_authentication(
        ToolAuthentication::LocalMcp,
        with_log_caller(
            store.clone(),
            &access,
            store.synchronize_installations(
                caller.clone(),
                observations.clone(),
                key("discover"),
                4,
            ),
        ),
    )
    .await
    .expect("discover shared Editor");
    assert!(!replayed);
    let editor = &page.installations[0];
    assert_eq!(
        store
            .get_installation(owner.principal().clone(), editor.installation_id)
            .await
            .expect("local owner sees discovered Editor"),
        *editor
    );
    let config = store
        .get_project_launch_config(owner.principal().clone(), project.project_id)
        .await
        .expect("default configuration");
    let launch = with_workflow_authentication(
        ToolAuthentication::LocalMcp,
        with_log_caller(
            store.clone(),
            &access,
            store.accept_launch(
                caller.clone(),
                project.clone(),
                config.clone(),
                editor.installation_id,
                key("launch"),
                5,
            ),
        ),
    )
    .await
    .expect("accept MCP launch")
    .0;
    assert!(
        store
            .replay_launch(
                owner.principal().clone(),
                project.clone(),
                config.clone(),
                editor.installation_id,
                key("launch")
            )
            .await
            .expect("check local launch receipt")
            .is_none()
    );
    let events = store
        .list_events(owner.principal().clone(), 0, 100)
        .await
        .expect("shared resource events");
    for kind in ["unity.installation.discovered", "project.activity-recorded"] {
        assert!(events.events.iter().any(|event| event.kind == kind));
    }
    {
        let db = rusqlite::Connection::open_with_flags(
            &path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .expect("read isolated audit records");
        for action in ["unity.installations.refresh", "unity.launch"] {
            let actor: String = db
                .query_row(
                    "SELECT owner FROM operation_log_entries WHERE action=?1",
                    [action],
                    |row| row.get(0),
                )
                .expect("recorded operation log");
            assert_eq!(actor, caller.as_str());
        }
        let version: i64 = db.query_row(
            "SELECT json_extract(request_fingerprint,'$.version') FROM idempotency_records WHERE method='unity.launch' AND principal_id=?1",
            [caller.as_str()], |row| row.get(0),
        ).expect("caller's accepted launch");
        assert_eq!(version, 1);
    }

    let denied = M5UnityErrorCode::PermissionDenied;
    assert_eq!(
        store
            .list_installations(caller.clone(), None, 10)
            .await
            .expect_err("list")
            .code(),
        denied
    );
    assert_eq!(
        store
            .synchronize_installations(caller.clone(), observations, key("discover"), 7)
            .await
            .expect_err("discovery replay")
            .code(),
        denied
    );
    assert_eq!(
        store
            .remove_installation(
                caller.clone(),
                editor.installation_id,
                editor.revision,
                key("remove"),
                7
            )
            .await
            .expect_err("remove")
            .code(),
        denied
    );
    assert_eq!(
        store
            .set_project_launch_config(
                caller.clone(),
                project.project_id,
                vec![],
                None,
                key("config"),
                7
            )
            .await
            .expect_err("set config")
            .code(),
        denied
    );
    assert_eq!(
        store
            .replay_launch(
                caller.clone(),
                project.clone(),
                config,
                editor.installation_id,
                key("launch")
            )
            .await
            .expect_err("launch replay")
            .code(),
        denied
    );
    // Accepted launches finish under their actual caller without an open connection.
    assert!(
        store
            .set_launch_state(caller, launch.launch_id, UnityLaunchState::Opening, true)
            .await
            .expect("complete accepted launch")
            .spawn_accepted
    );
    assert_eq!(
        store
            .get_installation(owner.principal().clone(), editor.installation_id)
            .await
            .expect("unauthorized write did not remove Editor"),
        *editor
    );
}

#[tokio::test]
async fn unity_registry_launch_config_and_launch_are_revisioned_evented_and_idempotent() {
    let directory = TestDirectory::new();
    let store = StateStoreHandle::open(directory.0.join("state.db")).expect("open store");
    let owner = PrincipalId::local_owner();
    let project = store
        .register_project(owner.clone(), project(), key("project"), 1)
        .await
        .expect("register project")
        .value;
    let (installation_record, replayed) = store
        .register_installation(
            owner.clone(),
            installation_observation(),
            key("installation"),
            2,
        )
        .await
        .expect("register installation");
    assert!(!replayed);
    let replay = store
        .register_installation(
            owner.clone(),
            installation_observation(),
            key("installation"),
            3,
        )
        .await
        .expect("replay installation");
    assert!(replay.1);
    assert_eq!(
        replay.0.installation_id,
        installation_record.installation_id
    );

    let arguments = vec!["-logFile".to_owned(), "Project.log".to_owned()];
    let (config, changed, replayed) = store
        .set_project_launch_config(
            owner.clone(),
            project.project_id,
            arguments.clone(),
            None,
            key("launch-config"),
            4,
        )
        .await
        .expect("set launch config");
    assert!(changed);
    assert!(!replayed);
    assert_eq!(config.revision, Some(Revision::INITIAL));
    assert_eq!(config.arguments, arguments);
    let conflict = store
        .set_project_launch_config(
            owner.clone(),
            project.project_id,
            Vec::new(),
            Some(Revision::INITIAL),
            key("launch-config"),
            5,
        )
        .await
        .expect_err("idempotency fingerprint includes arguments");
    assert_eq!(conflict.code(), M5UnityErrorCode::IdempotencyConflict);

    let (launch, replayed) = store
        .accept_launch(
            owner.clone(),
            project.clone(),
            config.clone(),
            installation_record.installation_id,
            key("launch"),
            6,
        )
        .await
        .expect("accept launch");
    assert!(!replayed);
    let idempotent_launch = store
        .replay_launch(
            owner.clone(),
            project,
            config,
            installation_record.installation_id,
            key("launch"),
        )
        .await
        .expect("replay one-shot launch")
        .expect("stored launch");
    assert_eq!(idempotent_launch, launch);

    let events = store.list_events(owner, 0, 100).await.expect("events");
    assert!(
        events
            .events
            .iter()
            .any(|event| event.kind == "unity.installation.registered")
    );
    assert!(
        events
            .events
            .iter()
            .any(|event| event.kind == "unity.project_launch_config_changed")
    );
}

#[tokio::test]
async fn project_modified_time_tracks_first_launch_acceptance_without_changing_content_revision() {
    let directory = TestDirectory::new();
    let store = StateStoreHandle::open(directory.0.join("state.db")).expect("open store");
    let owner = PrincipalId::local_owner();
    let registered = store
        .register_project(owner.clone(), project(), key("modified-project"), 100)
        .await
        .expect("register project")
        .value;
    let (installation, _) = store
        .register_installation(
            owner.clone(),
            installation_observation(),
            key("modified-editor"),
            110,
        )
        .await
        .expect("register installation");
    let (configured, _, _) = store
        .set_project_launch_config(
            owner.clone(),
            registered.project_id,
            vec!["-logFile".to_owned()],
            None,
            key("modified-config"),
            200,
        )
        .await
        .expect("configure launch arguments");
    let (cleared, _, _) = store
        .clear_project_launch_config(
            owner.clone(),
            registered.project_id,
            configured.revision,
            key("modified-config-clear"),
            230,
        )
        .await
        .expect("clear launch arguments");
    assert_eq!(
        store
            .get_project(owner.clone(), registered.project_id)
            .await
            .expect("read configured project"),
        registered,
        "launch settings do not modify the project time or snapshot"
    );

    let (launch, replayed) = store
        .accept_launch(
            owner.clone(),
            registered.clone(),
            cleared.clone(),
            installation.installation_id,
            key("modified-launch"),
            300,
        )
        .await
        .expect("accept launch before any platform spawn");
    assert!(!replayed);
    assert!(!launch.spawn_accepted);
    let accepted = store
        .get_project(owner.clone(), registered.project_id)
        .await
        .expect("read accepted launch time");
    assert_eq!(accepted.last_modified_at_ms, Some(300));
    assert_eq!(accepted.revision, registered.revision);
    assert_eq!(accepted.observation, registered.observation);
    assert_eq!(accepted.registered_at_ms, 100);
    let failed = store
        .set_launch_state(
            owner.clone(),
            launch.launch_id,
            UnityLaunchState::Failed,
            false,
        )
        .await
        .expect("record subsequent spawn failure");
    assert_eq!(failed.launch_id, launch.launch_id);
    assert_eq!(failed.state, UnityLaunchState::Failed);
    assert!(!failed.spawn_accepted);
    let (replayed_launch, replayed) = store
        .accept_launch(
            owner.clone(),
            accepted.clone(),
            cleared.clone(),
            installation.installation_id,
            key("modified-launch"),
            1_000,
        )
        .await
        .expect("retry the same durable launch after failure");
    assert!(replayed);
    assert_eq!(replayed_launch.launch_id, launch.launch_id);
    assert_eq!(replayed_launch.state, UnityLaunchState::Failed);
    assert_eq!(
        store
            .get_project(owner.clone(), registered.project_id)
            .await
            .expect("read after replay"),
        accepted
    );
    store
        .accept_launch(
            owner.clone(),
            accepted.clone(),
            cleared.clone(),
            installation.installation_id,
            key("modified-backward-clock"),
            250,
        )
        .await
        .expect("new launch with a clock earlier than the recorded project time");
    assert_eq!(
        store
            .get_project(owner.clone(), registered.project_id)
            .await
            .expect("read monotonic project time"),
        accepted
    );
    store
        .accept_launch(
            owner.clone(),
            accepted,
            cleared.clone(),
            installation.installation_id,
            key("modified-forward-clock"),
            500,
        )
        .await
        .expect("accept a later distinct launch");
    let later = store
        .get_project(owner.clone(), registered.project_id)
        .await
        .expect("read later launch time");
    assert_eq!(later.last_modified_at_ms, Some(500));
    assert_eq!(later.revision, registered.revision);
    let failed = store
        .accept_launch(
            owner.clone(),
            later.clone(),
            cleared.clone(),
            installation.installation_id,
            key("modified-invalid-clock"),
            u64::MAX,
        )
        .await
        .expect_err("out-of-range time must not partially accept the launch");
    assert_eq!(failed.code(), M5UnityErrorCode::Internal);
    assert_eq!(
        store
            .get_project(owner.clone(), registered.project_id)
            .await
            .expect("read after failed transaction"),
        later
    );
    let (_, replayed) = store
        .accept_launch(
            owner.clone(),
            later,
            cleared,
            installation.installation_id,
            key("modified-invalid-clock"),
            600,
        )
        .await
        .expect("failed transaction did not consume the durable key");
    assert!(!replayed);
    assert_eq!(
        store
            .get_project(owner, registered.project_id)
            .await
            .expect("read recovered request time")
            .last_modified_at_ms,
        Some(600)
    );
}

#[tokio::test]
async fn missing_set_same_value_clear_and_one_shot_installation_are_explicit() {
    let directory = TestDirectory::new();
    let store = StateStoreHandle::open(directory.0.join("state.db")).expect("open store");
    let owner = PrincipalId::local_owner();
    let project = store
        .register_project(owner.clone(), project(), key("selection-project"), 1)
        .await
        .expect("register project")
        .value;
    let (first, _) = store
        .register_installation(
            owner.clone(),
            installation_observation(),
            key("selection-installation"),
            2,
        )
        .await
        .expect("register installation");

    let missing = store
        .get_project_launch_config(owner.clone(), project.project_id)
        .await
        .expect("missing launch config sentinel");
    assert!(missing.arguments.is_empty());
    assert!(missing.revision.is_none());
    assert_eq!(missing.updated_at_ms, 0);

    let (missing_clear, changed, replayed) = store
        .clear_project_launch_config(
            owner.clone(),
            project.project_id,
            None,
            key("selection-clear-missing"),
            3,
        )
        .await
        .expect("clear missing config");
    assert!(!changed);
    assert!(!replayed);
    assert!(missing_clear.revision.is_none());
    let (_, changed, replayed) = store
        .clear_project_launch_config(
            owner.clone(),
            project.project_id,
            None,
            key("selection-clear-missing"),
            4,
        )
        .await
        .expect("replay missing clear");
    assert!(!changed);
    assert!(replayed);

    let arguments = vec!["-logFile".to_owned(), "-".to_owned()];
    let (configured, changed, replayed) = store
        .set_project_launch_config(
            owner.clone(),
            project.project_id,
            arguments.clone(),
            None,
            key("launch-config-set"),
            5,
        )
        .await
        .expect("set launch config");
    assert!(changed);
    assert!(!replayed);
    assert_eq!(configured.arguments, arguments);
    assert_eq!(configured.revision, Some(Revision::INITIAL));

    let (same, changed, replayed) = store
        .set_project_launch_config(
            owner.clone(),
            project.project_id,
            arguments.clone(),
            Some(Revision::INITIAL),
            key("launch-config-same"),
            6,
        )
        .await
        .expect("same-value set");
    assert!(!changed);
    assert!(!replayed);
    assert_eq!(same, configured);

    let (first_launch, replayed) = store
        .accept_launch(
            owner.clone(),
            project.clone(),
            configured.clone(),
            first.installation_id,
            key("one-shot-launch"),
            7,
        )
        .await
        .expect("accept explicit one-shot launch authority");
    assert!(!replayed);
    let mut second_observation = installation_observation();
    second_observation.executable_path = "C:/fixture/UnityB.exe".to_owned();
    second_observation.filesystem_identity = vec![3; 24];
    let (second, _) = store
        .register_installation(
            owner.clone(),
            second_observation,
            key("second-installation"),
            8,
        )
        .await
        .expect("register unrelated second installation");
    let replay_after_registry_change = store
        .replay_launch(
            owner.clone(),
            project.clone(),
            configured.clone(),
            first.installation_id,
            key("one-shot-launch"),
        )
        .await
        .expect("replay launch after registry change")
        .expect("stored launch");
    assert_eq!(replay_after_registry_change, first_launch);
    let idempotency_conflict = store
        .replay_launch(
            owner.clone(),
            project.clone(),
            configured.clone(),
            second.installation_id,
            key("one-shot-launch"),
        )
        .await
        .expect_err("same key cannot select another installation");
    assert_eq!(
        idempotency_conflict.code(),
        M5UnityErrorCode::IdempotencyConflict
    );

    let stale = store
        .clear_project_launch_config(
            owner.clone(),
            project.project_id,
            None,
            key("launch-config-clear-stale"),
            9,
        )
        .await
        .expect_err("stored config rejects revision-zero clear");
    assert_eq!(stale.code(), M5UnityErrorCode::RevisionConflict);

    let (cleared, changed, replayed) = store
        .clear_project_launch_config(
            owner.clone(),
            project.project_id,
            Some(Revision::INITIAL),
            key("launch-config-clear"),
            10,
        )
        .await
        .expect("clear launch config");
    assert!(changed);
    assert!(!replayed);
    assert!(cleared.arguments.is_empty());
    assert_eq!(cleared.revision.expect("clear revision").get(), 2);

    let removed = store
        .remove_installation(
            owner.clone(),
            first.installation_id,
            first.revision,
            key("remove-after-one-shot-launch"),
            11,
        )
        .await
        .expect("one-shot selection is not a persisted preference");
    assert!(removed.0);
    assert!(!removed.1);
    let events = store.list_events(owner, 0, 100).await.expect("events");
    assert_eq!(
        events
            .events
            .iter()
            .filter(|event| event.kind == "unity.project_launch_config_changed")
            .count(),
        2
    );
}

fn key(value: &str) -> IdempotencyKey {
    IdempotencyKey::parse(value).expect("valid key")
}

#[tokio::test]
async fn unity_version_options_cover_the_registry_and_group_migration_installations() {
    use alcomd_application::{AccessContext, M5UnityApplication, Permission};
    use std::sync::{Arc, Mutex};

    let directory = TestDirectory::new();
    let store = StateStoreHandle::open(directory.0.join("version-options.db")).expect("store");
    let owner = PrincipalId::local_owner();
    let access = AccessContext::new(
        owner.clone(),
        [
            Permission::ProjectsRead,
            Permission::UnityRead,
            Permission::UnityLaunch,
        ],
    );
    let project = store
        .register_project(owner.clone(), project(), key("options-project"), 1)
        .await
        .expect("project")
        .value;
    let app = M5UnityApplication::new(
        store.clone(),
        CapturingUnityPlatform::default(),
        Arc::new(TestLaunchDefaults(Mutex::new(None))),
    );
    let mut ids = Vec::new();
    for (name, version, source_kind) in [
        ("EditorA", "2022.3.22f1", UnitySourceKind::Manual),
        ("EditorB", "2022.3.22f1", UnitySourceKind::HubConfig),
        ("EditorC", "2019.4.31f1", UnitySourceKind::Manual),
        ("EditorD", "2022.3.6f1", UnitySourceKind::HubConfig),
        ("EditorE", "2022.3.6f1", UnitySourceKind::Manual),
    ] {
        let index = u8::try_from(ids.len() + 1).expect("fixture index");
        let row = UnityInstallationObservation {
            executable_path: format!("C:/fixture/{name}/Unity.exe"),
            filesystem_identity: vec![index; 24],
            unity_version: version.to_owned(),
            source_kind,
            ..installation_observation()
        };
        let (row, _) = store
            .register_installation(owner.clone(), row, key(name), u64::from(index))
            .await
            .expect("register Editor");
        ids.push(row.installation_id);
        if ids.len() == 2 {
            let (page, versions) = app
                .list_installations(&access, None, 1, true)
                .await
                .expect("read versions across pages");
            assert!(page.next_cursor.is_some());
            let versions = versions.expect("version options");
            assert_eq!(versions.versions, ["2022.3.22f1"]);
            assert_eq!(versions.default_version.as_deref(), Some("2022.3.22f1"));
        }
    }
    let (_, versions) = app
        .list_installations(&access, None, 1, true)
        .await
        .expect("read multiple versions");
    let versions = versions.expect("version options");
    assert_eq!(
        versions.versions,
        ["2019.4.31f1", "2022.3.22f1", "2022.3.6f1"]
    );
    assert!(versions.default_version.is_none());

    let launch = app
        .launch_options(&access, project.project_id, project.revision, true)
        .await
        .expect("project version options");
    assert_eq!(launch.exact_matching_installations.len(), 2);
    let migration = launch
        .migration_version_options
        .expect("migration versions");
    assert_eq!(migration.len(), 2);
    assert_eq!(migration[0].unity_version, "2019.4.31f1");
    assert_eq!(migration[0].default_installation_id, Some(ids[2]));
    assert_eq!(migration[1].unity_version, "2022.3.6f1");
    assert!(migration[1].default_installation_id.is_none());
    assert_eq!(
        migration[1]
            .installations
            .iter()
            .map(|row| row.installation_id)
            .collect::<Vec<_>>(),
        [ids[4], ids[3]]
    );
}

#[tokio::test]
async fn default_arguments_are_inherited_overridden_and_bound_to_launch_retries() {
    use alcomd_application::{AccessContext, M5UnityApplication, Permission};
    use std::sync::{Arc, Mutex};

    let directory = TestDirectory::new();
    let store = StateStoreHandle::open(directory.0.join("defaults.db")).expect("store");
    let owner = PrincipalId::local_owner();
    let access = AccessContext::new(
        owner.clone(),
        [
            Permission::ProjectsRead,
            Permission::UnityRead,
            Permission::UnityManage,
            Permission::UnityLaunch,
        ],
    );
    let project = store
        .register_project(owner.clone(), project(), key("defaults-project"), 1)
        .await
        .expect("project")
        .value;
    let mut editor = installation_observation();
    editor.unity_version = project.observation.unity_version.clone();
    let (editor, _) = store
        .register_installation(owner.clone(), editor, key("defaults-editor"), 2)
        .await
        .expect("editor");
    let literal = vec![
        "-logFile".to_owned(),
        r#" C:\logs with spaces\"quoted"\ "#.to_owned(),
        String::new(),
        "尾部空格 ".to_owned(),
        "x".repeat(4_096),
    ];
    let defaults = Arc::new(TestLaunchDefaults(Mutex::new(Some(literal.clone()))));
    let platform = CapturingUnityPlatform::default();
    let app = M5UnityApplication::new(store.clone(), platform.clone(), defaults.clone());
    let view = app
        .get_project_launch_config(&access, project.project_id)
        .await
        .expect("inherited view");
    assert!(view.config.revision.is_none());
    assert!(view.config.arguments.is_empty());
    assert_eq!(view.default_arguments, literal);
    assert_eq!(view.effective_arguments, literal);
    let (launch, replayed) = app
        .launch(
            &access,
            project.project_id,
            editor.installation_id,
            project.revision,
            key("defaults-launch"),
        )
        .await
        .expect("launch inherited argv");
    assert!(!replayed);
    assert_eq!(
        *platform.launches.lock().expect("captures"),
        vec![literal.clone()]
    );
    let (replay, replayed) = app
        .launch(
            &access,
            project.project_id,
            editor.installation_id,
            project.revision,
            key("defaults-launch"),
        )
        .await
        .expect("same effective argv replay");
    assert!(replayed);
    assert_eq!(launch.launch_id, replay.launch_id);
    *defaults.0.lock().expect("defaults") = Some(vec!["-batchmode".to_owned()]);
    assert_eq!(
        app.launch(
            &access,
            project.project_id,
            editor.installation_id,
            project.revision,
            key("defaults-launch")
        )
        .await
        .expect_err("changed defaults cannot respawn same key")
        .code(),
        M5UnityErrorCode::IdempotencyConflict
    );
    assert_eq!(platform.launches.lock().expect("captures").len(), 1);

    let (empty, changed, _) = app
        .set_project_launch_config(
            &access,
            project.project_id,
            Vec::new(),
            None,
            key("defaults-empty"),
        )
        .await
        .expect("explicit empty override");
    assert!(changed);
    assert_eq!(empty.revision, Some(Revision::INITIAL));
    let view = app
        .get_project_launch_config(&access, project.project_id)
        .await
        .expect("override view");
    assert_eq!(view.default_arguments, ["-batchmode"]);
    assert!(view.effective_arguments.is_empty());
    *defaults.0.lock().expect("defaults") = None;
    app.launch(
        &access,
        project.project_id,
        editor.installation_id,
        project.revision,
        key("defaults-empty-launch"),
    )
    .await
    .expect("explicit override does not need global settings");
    assert_eq!(
        platform.launches.lock().expect("captures").last(),
        Some(&Vec::<String>::new())
    );
    app.clear_project_launch_config(
        &access,
        project.project_id,
        empty.revision,
        key("defaults-clear"),
    )
    .await
    .expect("clear override");
    assert_eq!(
        app.launch(
            &access,
            project.project_id,
            editor.installation_id,
            project.revision,
            key("defaults-unavailable")
        )
        .await
        .expect_err("unavailable inherited defaults fail closed")
        .code(),
        M5UnityErrorCode::Internal
    );
    *defaults.0.lock().expect("defaults") = Some(literal.clone());
    let view = app
        .get_project_launch_config(&access, project.project_id)
        .await
        .expect("inherit after clear");
    assert!(view.config.revision.is_none());
    assert_eq!(view.effective_arguments, literal);
    let denied = AccessContext::new(owner, [Permission::ProjectsRead]);
    assert_eq!(
        app.get_project_launch_config(&denied, project.project_id)
            .await
            .expect_err("UnityRead required")
            .code(),
        M5UnityErrorCode::PermissionDenied
    );
}

#[tokio::test]
async fn launch_blocks_only_a_writer_linked_to_the_requested_project() {
    use alcomd_application::{
        AccessContext, M5UnityApplication, Permission, UnityProcessObservation,
        UnityWriterStateKind,
    };
    use std::sync::{Arc, Mutex};

    let candidate = |identity, arguments| UnityProcessObservation {
        pid: 7,
        start_time: 8,
        name: "Unity.exe".to_owned(),
        executable_identity: identity,
        verified_non_editor: false,
        arguments,
    };
    let argv = |path: &str| {
        Some(vec![
            "Unity.exe".to_owned(),
            "-projectPath".to_owned(),
            path.to_owned(),
        ])
    };
    let cases = [
        (
            "other-registered",
            Some(candidate(Some(vec![2; 24]), argv("other-project"))),
            false,
            UnityWriterStateKind::NotObserved,
            None,
        ),
        (
            "other-unregistered",
            Some(candidate(Some(vec![3; 24]), argv("other-project"))),
            false,
            UnityWriterStateKind::NotObserved,
            None,
        ),
        (
            "unattributed",
            Some(candidate(None, None)),
            false,
            UnityWriterStateKind::Unknown,
            None,
        ),
        (
            "inspection-failed",
            None,
            true,
            UnityWriterStateKind::Unknown,
            None,
        ),
        (
            "unreadable-path",
            Some(candidate(Some(vec![2; 24]), argv("unreadable-project"))),
            false,
            UnityWriterStateKind::Unknown,
            None,
        ),
        (
            "same-registered",
            Some(candidate(Some(vec![2; 24]), argv("fixture-project"))),
            false,
            UnityWriterStateKind::RunningConfirmed,
            Some(M5UnityErrorCode::ProjectRunning),
        ),
        (
            "same-unregistered",
            Some(candidate(Some(vec![3; 24]), argv("fixture-project"))),
            false,
            UnityWriterStateKind::RunningSuspected,
            Some(M5UnityErrorCode::LaunchStateUncertain),
        ),
    ];
    for (name, process, inspection_failed, expected_state, expected_error) in cases {
        let directory = TestDirectory::new();
        let store = StateStoreHandle::open(directory.0.join("writer.db")).expect("store");
        let owner = PrincipalId::local_owner();
        let access = AccessContext::new(
            owner.clone(),
            [
                Permission::ProjectsRead,
                Permission::UnityRead,
                Permission::UnityLaunch,
            ],
        );
        let project = store
            .register_project(owner.clone(), project(), key("writer-project"), 1)
            .await
            .expect("project")
            .value;
        let mut editor = installation_observation();
        editor.unity_version = project.observation.unity_version.clone();
        let (editor, _) = store
            .register_installation(owner, editor, key("writer-editor"), 2)
            .await
            .expect("editor");
        let platform = CapturingUnityPlatform::default();
        *platform.processes.lock().expect("process fixture") = process.into_iter().collect();
        platform
            .inspection_fails
            .store(inspection_failed, std::sync::atomic::Ordering::Relaxed);
        let app = M5UnityApplication::new(
            store,
            platform.clone(),
            Arc::new(TestLaunchDefaults(Mutex::new(Some(Vec::new())))),
        );
        assert_eq!(
            app.writer_state(&access, project.project_id)
                .await
                .expect(name)
                .state,
            expected_state,
            "{name}"
        );
        let result = app
            .launch(
                &access,
                project.project_id,
                editor.installation_id,
                project.revision,
                key("writer-launch"),
            )
            .await;
        if let Some(code) = expected_error {
            assert_eq!(result.expect_err(name).code(), code, "{name}");
            assert!(
                platform.launches.lock().expect("captures").is_empty(),
                "{name}: no duplicate spawn"
            );
        } else {
            let (launch, replayed) = result.expect(name);
            assert!(!replayed);
            assert!(launch.spawn_accepted, "{name}");
            assert_eq!(
                platform.launches.lock().expect("captures").len(),
                1,
                "{name}"
            );
        }
    }
}

struct TestLaunchDefaults(std::sync::Mutex<Option<Vec<String>>>);

impl alcomd_application::UnityLaunchDefaultsSource for TestLaunchDefaults {
    fn arguments(
        &self,
    ) -> std::pin::Pin<
        Box<
            dyn std::future::Future<Output = Result<Vec<String>, alcomd_application::M5UnityError>>
                + Send
                + '_,
        >,
    > {
        Box::pin(async {
            self.0
                .lock()
                .expect("defaults")
                .clone()
                .ok_or_else(|| alcomd_application::M5UnityError::new(M5UnityErrorCode::Internal))
        })
    }
}

#[derive(Clone, Default)]
struct CapturingUnityPlatform {
    hold_discovery: bool,
    launches: std::sync::Arc<std::sync::Mutex<Vec<Vec<String>>>>,
    processes: std::sync::Arc<std::sync::Mutex<Vec<alcomd_application::UnityProcessObservation>>>,
    inspection_fails: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl alcomd_application::M5UnityPlatform for CapturingUnityPlatform {
    async fn validate_installation(
        &self,
        _: String,
        _: UnitySourceKind,
    ) -> Result<UnityInstallationObservation, alcomd_application::M5UnityError> {
        unreachable!("not used")
    }
    async fn discover_installations(
        &self,
        work: alcomd_application::Work,
        mut stop: tokio::sync::watch::Receiver<bool>,
    ) -> Result<Vec<UnityInstallationObservation>, alcomd_application::M5UnityError> {
        work.report(1, Some(4));
        if self.hold_discovery {
            drop(stop.wait_for(|value| *value).await.expect("cancellation"));
        } else {
            work.report(4, Some(4));
        }
        Ok(Vec::new())
    }
    async fn observe_processes(
        &self,
    ) -> Result<Vec<alcomd_application::UnityProcessObservation>, alcomd_application::M5UnityError>
    {
        if self
            .inspection_fails
            .load(std::sync::atomic::Ordering::Relaxed)
        {
            Err(alcomd_application::M5UnityError::new(
                M5UnityErrorCode::Internal,
            ))
        } else {
            Ok(self.processes.lock().expect("process fixture").clone())
        }
    }
    async fn path_identity(
        &self,
        path: String,
    ) -> Result<Vec<u8>, alcomd_application::M5UnityError> {
        match path.as_str() {
            "other-project" => Ok(vec![9; 24]),
            "unreadable-project" => Err(alcomd_application::M5UnityError::new(
                M5UnityErrorCode::Internal,
            )),
            _ => Ok(vec![1; 24]),
        }
    }
    async fn launch(
        &self,
        _: String,
        _: String,
        arguments: Vec<String>,
    ) -> Result<(), alcomd_application::M5UnityError> {
        self.launches.lock().expect("captures").push(arguments);
        Ok(())
    }
}

#[tokio::test]
async fn cancelling_editor_discovery_preserves_real_work_and_releases_the_active_task() {
    use alcomd_application::{AccessContext, M5UnityApplication, OperationState};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    let directory = TestDirectory::new();
    let store = StateStoreHandle::open(directory.0.join("discovery.db")).expect("store");
    let owner = PrincipalId::local_owner();
    let app = M5UnityApplication::new(
        store.clone(),
        CapturingUnityPlatform {
            hold_discovery: true,
            ..Default::default()
        },
        Arc::new(TestLaunchDefaults(Mutex::new(None))),
    );
    let task = tokio::spawn(async move {
        app.refresh_installations(&AccessContext::local_owner(), key("editor-scan"))
            .await
    });
    let running = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let mut page = store
                .list_operations(owner.clone(), None, 10, true)
                .await
                .expect("active tasks");
            if let Some(task) = page.operations.pop()
                && task.overall_percent() == Some(23)
            {
                assert_eq!(page.active_count, 1);
                break task;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("observed in-progress discovery");
    assert_eq!(running.kind, "unity.installations.refresh");
    let id = running.operation_id;
    store
        .cancel_operation(
            owner.clone(),
            id,
            running.revision,
            key("cancel-scan"),
            running.updated_at_ms + 1,
        )
        .await
        .expect("request stop");
    let error = tokio::time::timeout(Duration::from_secs(5), task)
        .await
        .expect("stop delivered")
        .expect("join")
        .expect_err("discovery stopped");
    assert_eq!(error.code(), M5UnityErrorCode::OperationCancelled);
    let stopped = store
        .get_operation(owner.clone(), id)
        .await
        .expect("terminal snapshot");
    assert_eq!(stopped.state, OperationState::Cancelled);
    assert_eq!(stopped.overall_percent(), Some(23));
    assert_eq!(
        store
            .list_operations(owner, None, 10, true)
            .await
            .expect("tasks")
            .active_count,
        0
    );
}

fn project() -> ProjectObservation {
    ProjectObservation {
        root_path: "C:/fixture/project".to_owned(),
        path_identity_key: vec![1; 24],
        project_type: ProjectType::Unknown,
        unity_version: "2022.3.22f1".to_owned(),
        unity_revision: None,
        vpm_manifest: ManifestState::Valid,
        upm_manifest: ManifestState::Missing,
        direct_dependencies: Vec::new(),
        locked_dependencies: Vec::new(),
        issues: Vec::new(),
    }
}

fn installation_observation() -> UnityInstallationObservation {
    UnityInstallationObservation {
        executable_path: "C:/fixture/Unity.exe".to_owned(),
        filesystem_identity: vec![2; 24],
        unity_version: "2022.3.40f1".to_owned(),
        architecture: UnityArchitecture::Unknown,
        source_kind: UnitySourceKind::Manual,
        observed_at_ms: 2,
    }
}

struct TestDirectory(PathBuf);

impl TestDirectory {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("alcomd-m5-store-{}", Uuid::new_v4()));
        fs::create_dir(&path).expect("create directory");
        Self(path)
    }
}

impl Drop for TestDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
