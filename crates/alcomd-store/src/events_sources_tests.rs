use super::events_tests::{Directory, installed_extension_for};
use super::*;
use alcomd_application::{
    AccessContext, Application, EventInvalidation, ExtensionDataDisposition, ExtensionDesiredState,
    ManifestState, ProjectType, RepositorySource, UnityArchitecture,
    UnityMigrationClassificationKind, UnitySourceKind, UnityWriterState, UnityWriterStateKind,
};
use rusqlite::{Connection, params};

fn key(value: &str) -> IdempotencyKey {
    IdempotencyKey::parse(value).expect("fixture key")
}

#[tokio::test]
async fn authenticated_project_registry_shares_resources_but_keeps_receipts_and_audit_per_caller() {
    use alcomd_application as app;
    use app::ProjectRefreshStore as _;
    struct Client {
        access: AccessContext,
        credential: app::ToolAuthentication,
        record: app::McpClient,
    }
    impl Client {
        async fn issue(store: &StateStoreHandle, name: &str) -> Self {
            let identities = app::McpIdentityApplication::new(store.clone());
            let owner = AccessContext::local_owner();
            let client = identities
                .write(
                    &owner,
                    format!("create-{name}"),
                    app::McpIdentityWrite::Create { name: name.into() },
                    1,
                )
                .await
                .expect("create identity")
                .client;
            let hash = app::mcp_credential_hash(&uuid::Uuid::new_v4().to_string());
            let record = identities
                .write(
                    &owner,
                    format!("issue-{name}"),
                    app::McpIdentityWrite::Issue {
                        id: client.client_id,
                        expected: client.revision,
                        hash,
                    },
                    2,
                )
                .await
                .expect("issue identity")
                .client;
            let access = identities
                .authenticate(hash)
                .await
                .expect("authenticate identity")
                .with_actor("MCP".into());
            Self {
                access,
                credential: app::ToolAuthentication::Credential(hash),
                record,
            }
        }
        async fn call<T>(&self, store: &StateStoreHandle, work: impl Future<Output = T>) -> T {
            app::with_workflow_authentication(
                self.credential.clone(),
                app::with_log_caller(store.clone(), &self.access, work),
            )
            .await
        }
    }
    let directory = Directory::new();
    let store = StateStoreHandle::open(directory.database()).expect("isolated registry");
    let first = Client::issue(&store, "first").await;
    let second = Client::issue(&store, "second").await;
    let owner = PrincipalId::local_owner();
    let mut records = Vec::new();
    for (index, client) in [&first, &second].into_iter().enumerate() {
        let mut observation = project_observation();
        observation.root_path.push_str(&index.to_string());
        observation.path_identity_key.push(index as u8);
        let register = || {
            store.register_project(
                client.access.principal().clone(),
                observation.clone(),
                key("register"),
                3,
            )
        };
        let record = client.call(&store, register()).await.expect("register");
        assert!(!record.replayed);
        assert_eq!(
            store
                .get_project(owner.clone(), record.value.project_id)
                .await
                .expect("local registry row"),
            record.value
        );
        assert!(
            client
                .call(&store, register())
                .await
                .expect("same caller replay")
                .replayed
        );
        records.push(record.value);
    }
    let mut hidden = project_observation();
    hidden.root_path.push_str("-private");
    hidden.path_identity_key.push(5);
    let hidden = store
        .register_project(
            PrincipalId::parse("test:private").expect("private owner"),
            hidden,
            key("private"),
            4,
        )
        .await
        .expect("private project")
        .value;
    for client in [&first, &second] {
        let principal = client.access.principal().clone();
        assert_eq!(
            client
                .call(
                    &store,
                    store.get_project(principal.clone(), hidden.project_id)
                )
                .await
                .expect_err("private row hidden")
                .code(),
            app::M3ErrorCode::ProjectNotRegistered
        );
        let page = client
            .call(&store, store.list_projects(principal.clone(), None, 10))
            .await
            .expect("shared list");
        assert_eq!(page.projects.len(), 2);
        assert!(
            page.projects
                .iter()
                .all(|project| records.contains(project))
        );
    }
    for (client, record) in [(&first, &records[1]), (&second, &records[0])] {
        let principal = client.access.principal().clone();
        let id = record.project_id;
        assert_eq!(
            client
                .call(&store, store.get_project(principal.clone(), id))
                .await
                .expect("other client's resource"),
            *record
        );
        let favorite = client
            .call(
                &store,
                store.set_project_favorite(
                    principal.clone(),
                    id,
                    true,
                    record.revision,
                    key("favorite"),
                    5,
                ),
            )
            .await
            .expect("favorite");
        let mut observation = record.observation.clone();
        observation.unity_revision = Some("changed".into());
        let mut progress = client
            .call(
                &store,
                store.record_project_refresh(
                    principal.clone(),
                    key("refresh"),
                    app::ProjectRefreshProgress::default(),
                    Some(app::ProjectRefreshItem {
                        cursor: RegistryCursor {
                            registered_at_ms: record.registered_at_ms,
                            id,
                            authorization_binding: None,
                        },
                        revision: favorite.value.revision,
                        observation: Ok(observation),
                    }),
                    6,
                ),
            )
            .await
            .expect("record refreshed project");
        assert_eq!(progress.summary.updated, 1);
        progress.phase = app::ProjectRefreshPhase::Complete;
        progress.cursor = None;
        client
            .call(
                &store,
                store.record_project_refresh(principal.clone(), key("refresh"), progress, None, 6),
            )
            .await
            .expect("complete refresh");
        let refresh = client
            .call(&store, store.get_project(principal.clone(), id))
            .await
            .expect("read refreshed project");
        assert!(refresh.favorite);
        let unregister = || {
            store.unregister_project(
                principal.clone(),
                id,
                refresh.revision,
                key("unregister"),
                7,
            )
        };
        assert!(
            !client
                .call(&store, unregister())
                .await
                .expect("unregister")
                .replayed
        );
        assert!(
            client
                .call(&store, unregister())
                .await
                .expect("own replay")
                .replayed
        );
    }
    let db = Connection::open(directory.database()).expect("inspect isolated database");
    for client in [&first, &second] {
        let principal = client.access.principal().as_str();
        let receipts: i64 = db.query_row("SELECT count(*) FROM idempotency_records WHERE principal_id=?1 AND method LIKE 'projects.%'", [principal], |r| r.get(0)).expect("caller receipts");
        let logs: i64 = db.query_row("SELECT count(*) FROM operation_log_entries WHERE owner=?1 AND actor='MCP' AND action LIKE 'projects.%'", [principal], |r| r.get(0)).expect("caller audit");
        assert_eq!((receipts, logs), (4, 4));
    }
    let events: i64 = db
        .query_row(
            "SELECT count(*) FROM events WHERE principal_id=?1 AND aggregate_kind='project'",
            [owner.as_str()],
            |r| r.get(0),
        )
        .expect("shared registry events");
    assert_eq!(events, 8);
    let identities = app::McpIdentityApplication::new(store.clone());
    identities
        .write(
            &AccessContext::local_owner(),
            "revoke-first".into(),
            app::McpIdentityWrite::Revoke {
                id: first.record.client_id,
                expected: first.record.revision,
            },
            8,
        )
        .await
        .expect("revoke first");
    let principal = first.access.principal().clone();
    let registered = &records[0];
    let changed = &records[1];
    let id = changed.project_id;
    let revision = changed.revision;
    let favorite_revision = revision.checked_next().expect("favorite revision");
    let refreshed_revision = favorite_revision.checked_next().expect("refresh revision");
    let denied = app::M3ErrorCode::PermissionDenied;
    assert_eq!(
        first
            .call(&store, store.get_project(principal.clone(), id))
            .await
            .expect_err("revoked read")
            .code(),
        denied
    );
    assert_eq!(
        first
            .call(
                &store,
                store.register_project(
                    principal.clone(),
                    registered.observation.clone(),
                    key("register"),
                    9
                )
            )
            .await
            .expect_err("revoked register replay")
            .code(),
        denied
    );
    assert_eq!(
        first
            .call(
                &store,
                store.set_project_favorite(
                    principal.clone(),
                    id,
                    true,
                    revision,
                    key("favorite"),
                    9
                )
            )
            .await
            .expect_err("revoked favorite replay")
            .code(),
        denied
    );
    assert_eq!(
        first
            .call(
                &store,
                store.read_project_refresh(principal.clone(), key("refresh"))
            )
            .await
            .expect_err("revoked refresh replay")
            .code(),
        denied
    );
    assert_eq!(
        first
            .call(
                &store,
                store.unregister_project(principal, id, refreshed_revision, key("unregister"), 9)
            )
            .await
            .expect_err("revoked unregister replay")
            .code(),
        denied
    );
}

#[tokio::test]
async fn beginning_a_real_uninstall_publishes_extensions_invalidation_only_for_its_owner() {
    for owner in [
        PrincipalId::local_owner(),
        PrincipalId::parse("test:other").expect("owner"),
    ] {
        let directory = Directory::new();
        let store = StateStoreHandle::open(directory.database()).expect("isolated store");
        let extension = installed_extension_for(&store, owner.clone()).await;
        let plan = M6Store::create_uninstall_plan(
            &store,
            owner.clone(),
            ExtensionUninstallPlanDraft {
                extension: extension.clone(),
                data_disposition: ExtensionDataDisposition::RetainData,
                plan_fingerprint: [9; 32],
            },
            10,
        )
        .await
        .expect("uninstall plan");
        let accepted = M6Store::accept_plan(
            &store,
            owner.clone(),
            plan.plan_id,
            None,
            key("uninstall"),
            11,
        )
        .await
        .expect("accept uninstall");
        StateStore::list_events(&store, owner.clone(), 0, 100)
            .await
            .expect("commit fence");
        let mut commits = store.event_commits();
        assert_eq!(
            commits.borrow_and_update().resources_revision,
            0,
            "install begin has no installed resource transition"
        );
        let app = Application::new(store.clone());
        let mut subscription = app
            .subscribe_events(&AccessContext::local_owner(), None, 100, false)
            .expect("subscribe");
        M6Store::begin_apply(&store, accepted.operation_id, 12)
            .await
            .expect("uninstall transition");
        let current = M6Store::get_extension(&store, owner.clone(), extension.extension_id)
            .await
            .expect("committed extension");
        assert_eq!(current.desired_state, ExtensionDesiredState::Uninstalling);
        if owner == PrincipalId::local_owner() {
            let page = subscription.next_page().await.expect("uninstall signal");
            assert_eq!(page.invalidated_scopes, [EventInvalidation::Extensions]);
            assert_eq!(page.resources_revision, 1);
            assert_eq!(page.events.len(), 1);
            assert_eq!(page.events[0].kind, "operation.state_changed");
        } else {
            assert_eq!(
                commits.borrow().resources_revision,
                0,
                "foreign changes do not invalidate local extensions"
            );
        }
        commits.borrow_and_update();
        M6Store::begin_apply(&store, accepted.operation_id, 13)
            .await
            .expect("already running replay");
        StateStore::list_events(&store, owner, 0, 100)
            .await
            .expect("commit fence");
        assert!(!commits.has_changed().expect("repeated begin is quiet"));
    }
}

pub(super) fn project_observation() -> ProjectObservation {
    ProjectObservation {
        root_path: "<FIXTURE>/Project".to_owned(),
        path_identity_key: vec![1],
        project_type: ProjectType::Avatars,
        unity_version: "2022.3.22f1".to_owned(),
        unity_revision: None,
        vpm_manifest: ManifestState::Valid,
        upm_manifest: ManifestState::Valid,
        direct_dependencies: vec![],
        locked_dependencies: vec![],
        issues: vec![],
    }
}

fn repository_observation() -> RepositoryObservation {
    RepositoryObservation {
        source: RepositorySource::Remote {
            url: "https://example.invalid/vpm.json".to_owned(),
        },
        source_identity_key: vec![2],
        declared_id: None,
        name: Some("Fixture".to_owned()),
        description: None,
        localizations: Default::default(),
        declared_url: None,
        issues: vec![],
        packages: vec![],
        validators: RepositoryValidators::default(),
        refreshed_at_ms: 1,
    }
}

fn staged_operation(connection: &mut Connection, kind: &str) -> OperationId {
    let owner = PrincipalId::local_owner();
    let project = m3::register_project(
        connection,
        &owner,
        project_observation(),
        &key("project"),
        1,
    )
    .expect("project fixture")
    .value;
    let writer = UnityWriterState {
        project_id: project.project_id,
        state: UnityWriterStateKind::NotObserved,
        evidence: vec![],
        checked_at_ms: 1,
    };
    match kind {
        "copy" => {
            let plan = m7_copy::create_plan(
                connection,
                &owner,
                ProjectCopyPlanDraft {
                    plan_id: PlanId::new(),
                    source_project: project.clone(),
                    source_root_identity: vec![1],
                    target_parent_path: "<FIXTURE>".to_owned(),
                    target_parent_identity: vec![2],
                    target_parent_identity_sha256: [2; 32],
                    target_leaf: "Copy".to_owned(),
                    target_project_id: ProjectId::new(),
                    writer_evidence: writer,
                    profile_version: 1,
                    plan_fingerprint: [3; 32],
                    plan_json: "{}".to_owned(),
                    plan_idempotency_key: key("plan"),
                    created_at_ms: 1,
                    expires_at_ms: 900_001,
                },
                r#"{"fixture":true}"#,
            )
            .expect("copy plan")
            .plan;
            m7_copy::accept(
                connection,
                &owner,
                plan.draft.plan_id,
                project.revision,
                &key("apply"),
                2,
            )
            .expect("accept copy")
            .operation_id
        }
        "delete" => {
            let plan = m7_delete::create_plan(
                connection,
                &owner,
                ProjectDeletePlanDraft {
                    plan_id: PlanId::new(),
                    project: project.clone(),
                    root_identity: vec![1],
                    canonical_parent_path: "<FIXTURE>".to_owned(),
                    parent_identity: vec![2],
                    parent_identity_sha256: [2; 32],
                    normalized_leaf: "Project".to_owned(),
                    project_marker_sha256: [3; 32],
                    writer_evidence: writer,
                    profile_version: 1,
                    plan_fingerprint: [3; 32],
                    plan_json: "{}".to_owned(),
                    plan_idempotency_key: key("plan"),
                    created_at_ms: 1,
                    expires_at_ms: 900_001,
                },
            )
            .expect("delete plan")
            .plan;
            m7_delete::accept(
                connection,
                &owner,
                plan.draft.plan_id,
                project.revision,
                &key("apply"),
                2,
            )
            .expect("accept delete")
            .operation_id
        }
        "migration" => {
            let installation = m5::register_installation(
                connection,
                &owner,
                UnityInstallationObservation {
                    executable_path: "<FIXTURE>/Unity".to_owned(),
                    filesystem_identity: vec![3],
                    unity_version: "2022.3.23f1".to_owned(),
                    architecture: UnityArchitecture::Unknown,
                    source_kind: UnitySourceKind::Manual,
                    observed_at_ms: 1,
                },
                &key("installation"),
                1,
            )
            .expect("installation metadata")
            .0;
            let plan = PlanId::new();
            m7_unity_migration::create_plan(
                connection,
                &owner,
                UnityMigrationPlanDraft {
                    plan_id: plan,
                    project,
                    source_unity_version: "2022.3.22f1".to_owned(),
                    source_revision_metadata: None,
                    project_root_identity: vec![1],
                    project_version_marker_sha256: [1; 32],
                    target_unity_version: "2022.3.23f1".to_owned(),
                    target_revision_metadata: None,
                    target_installation: installation,
                    writer_evidence: writer,
                    classification: UnityMigrationClassificationKind::PatchOrMinorUpgrade,
                    target_sdk_version: None,
                    preparation_profile: None,
                    plan_fingerprint: "a".repeat(64),
                    request_fingerprint: "{\"version\":1}".to_owned(),
                    plan_idempotency_key: key("plan"),
                    created_at_ms: 1,
                    expires_at_ms: 1000,
                },
            )
            .expect("migration plan");
            m7_unity_migration::accept(connection, &owner, plan, &key("apply"), 2)
                .expect("accept migration")
                .operation_id
        }
        _ => unreachable!("known staged kind"),
    }
}

fn begin_staged(connection: &mut Connection, kind: &str, operation: OperationId, time: u64) {
    match kind {
        "copy" => {
            m7_copy::begin_operation(connection, operation, time).expect("copy begin");
        }
        "delete" => {
            m7_delete::begin_operation(connection, operation, time).expect("delete begin");
        }
        "migration" => {
            m7_unity_migration::begin_operation(connection, operation, time)
                .expect("migration begin");
        }
        _ => unreachable!("known staged kind"),
    }
}

fn checkpoint_staged(
    connection: &mut Connection,
    kind: &str,
    operation: OperationId,
    second: bool,
    time: u64,
) -> bool {
    match kind {
        "copy" => m7_copy::checkpoint(
            connection,
            operation,
            if second {
                ProjectCopyPhase::StagingComplete
            } else {
                ProjectCopyPhase::Staging
            },
            None,
            None,
            time,
        )
        .is_ok(),
        "delete" => m7_delete::checkpoint(
            connection,
            operation,
            if second {
                ProjectDeletePhase::QuarantineIntent
            } else {
                ProjectDeletePhase::PreflightComplete
            },
            ProjectDeleteFilesystemEvidence {
                quarantine_locator: "quarantine:fixture".to_owned(),
                quarantine_identity: Some(vec![3]),
                entry_count: Some(time),
                safe_evidence: vec![],
            },
            time,
        )
        .is_ok(),
        "migration" => m7_unity_migration::checkpoint(
            connection,
            operation,
            if second {
                UnityMigrationPhase::PreparationIntent
            } else {
                UnityMigrationPhase::PreflightComplete
            },
            UnityMigrationEvidence {
                safe_evidence: vec![time.to_string()],
                ..Default::default()
            },
            time,
            None,
        )
        .is_ok(),
        _ => unreachable!("known staged kind"),
    }
}

#[test]
fn migration_checkpoint_diagnostic_updates_task_and_event_atomically_without_duplicate_replay() {
    let directory = Directory::new();
    let mut connection =
        sqlite::initialize_connection(&directory.database()).expect("isolated database");
    let owner = PrincipalId::local_owner();
    let operation = staged_operation(&mut connection, "migration");
    begin_staged(&mut connection, "migration", operation, 3);
    m7_unity_migration::checkpoint(
        &mut connection,
        operation,
        UnityMigrationPhase::LaunchIntent,
        UnityMigrationEvidence::default(),
        4,
        None,
    )
    .expect("persist public launch intent");
    let before = sqlite::load_owned_operation(&connection, &owner, operation)
        .expect("task before real spawn error");
    let diagnostic = uuid::Uuid::new_v4().to_string();
    connection
        .execute_batch("CREATE TEMP TRIGGER reject_task_diagnostic BEFORE INSERT ON events WHEN NEW.kind='operation.progress' BEGIN SELECT RAISE(ABORT,'controlled task event failure'); END;")
        .expect("inject task event failure");
    assert!(
        m7_unity_migration::checkpoint(
            &mut connection,
            operation,
            UnityMigrationPhase::LaunchIntent,
            UnityMigrationEvidence::default(),
            5,
            Some(diagnostic.clone()),
        )
        .is_err()
    );
    assert_eq!(
        sqlite::load_owned_operation(&connection, &owner, operation)
            .expect("task rollback")
            .revision,
        before.revision
    );
    connection
        .execute_batch("DROP TRIGGER reject_task_diagnostic")
        .expect("release injected failure");
    m7_unity_migration::checkpoint(
        &mut connection,
        operation,
        UnityMigrationPhase::LaunchIntent,
        UnityMigrationEvidence::default(),
        6,
        Some(diagnostic.clone()),
    )
    .expect("commit real error association without changing launch phase");
    let task = sqlite::load_owned_operation(&connection, &owner, operation)
        .expect("committed diagnostic task");
    assert_eq!(task.revision.get(), before.revision.get() + 1);
    assert_eq!(task.diagnostic_id.as_deref(), Some(diagnostic.as_str()));
    let events_before_replay =
        sqlite::list_events(&connection, &owner, 0, 100).expect("diagnostic commit events");
    for diagnostic_id in [None, Some(diagnostic)] {
        m7_unity_migration::checkpoint(
            &mut connection,
            operation,
            UnityMigrationPhase::LaunchIntent,
            UnityMigrationEvidence::default(),
            7,
            diagnostic_id,
        )
        .expect("same phase and same diagnostic are publicly quiet");
    }
    assert_eq!(
        sqlite::load_owned_operation(&connection, &owner, operation)
            .expect("replayed task")
            .revision,
        task.revision
    );
    assert_eq!(
        sqlite::list_events(&connection, &owner, 0, 100)
            .expect("replay events")
            .events,
        events_before_replay.events
    );
}

#[test]
fn successful_task_and_event_commit_together_and_terminal_replay_is_quiet() {
    let directory = Directory::new();
    let mut connection =
        sqlite::initialize_connection(&directory.database()).expect("isolated database");
    let operation = staged_operation(&mut connection, "migration");
    let owner = PrincipalId::local_owner();
    begin_staged(&mut connection, "migration", operation, 3);
    m7_unity_migration::checkpoint(
        &mut connection,
        operation,
        UnityMigrationPhase::CleanupComplete,
        UnityMigrationEvidence::default(),
        4,
        None,
    )
    .expect("cleanup ready");
    let before = sqlite::load_owned_operation(&connection, &owner, operation).expect("before");
    let events = sqlite::list_events(&connection, &owner, 0, 100).expect("before events");
    connection.execute_batch("CREATE TEMP TRIGGER reject_success BEFORE INSERT ON events BEGIN SELECT RAISE(ABORT,'controlled commit failure'); END;").expect("inject failure");
    assert!(m7_unity_migration::finish_success(&mut connection, operation, 5).is_err());
    assert_eq!(
        sqlite::load_owned_operation(&connection, &owner, operation)
            .expect("rollback")
            .revision,
        before.revision
    );
    assert_eq!(
        sqlite::list_events(&connection, &owner, 0, 100)
            .expect("rollback events")
            .events,
        events.events
    );
    connection
        .execute_batch("DROP TRIGGER reject_success")
        .expect("release failure");
    m7_unity_migration::finish_success(&mut connection, operation, 6).expect("commit success");
    let completed =
        sqlite::load_owned_operation(&connection, &owner, operation).expect("completed");
    assert_eq!(completed.state, alcomd_domain::OperationState::Succeeded);
    let events = sqlite::list_events(&connection, &owner, 0, 100).expect("completed events");
    assert_eq!(
        events.events.last().expect("terminal event").kind,
        "operation.succeeded"
    );
    m7_unity_migration::finish_success(&mut connection, operation, 7).expect("replay");
    assert_eq!(
        sqlite::load_owned_operation(&connection, &owner, operation)
            .expect("replay")
            .revision,
        completed.revision
    );
    assert_eq!(
        sqlite::list_events(&connection, &owner, 0, 100)
            .expect("replay events")
            .events,
        events.events
    );
}

#[test]
fn public_stage_replay_is_quiet_while_internal_journals_and_rollback_remain_correct() {
    for (kind, journal) in [
        ("copy", "project_copy_filesystem_journal"),
        ("delete", "project_delete_filesystem_journal"),
        ("migration", "project_unity_migration_journal"),
    ] {
        let directory = Directory::new();
        let mut connection =
            sqlite::initialize_connection(&directory.database()).expect("isolated database");
        let owner = PrincipalId::local_owner();
        let operation = staged_operation(&mut connection, kind);
        begin_staged(&mut connection, kind, operation, 3);
        let begun = sqlite::load_owned_operation(&connection, &owner, operation).expect("begun");
        begin_staged(&mut connection, kind, operation, 4);
        assert_eq!(
            sqlite::load_owned_operation(&connection, &owner, operation)
                .expect("begin replay")
                .revision,
            begun.revision,
            "{kind}: repeated begin"
        );
        assert!(
            checkpoint_staged(&mut connection, kind, operation, false, 5),
            "{kind}: phase change"
        );
        let public =
            sqlite::load_owned_operation(&connection, &owner, operation).expect("public task");
        let event_count = sqlite::list_events(&connection, &owner, 0, 100)
            .expect("events")
            .events
            .len();
        let journal_count = |connection: &Connection| -> i64 {
            connection
                .query_row(&format!("SELECT count(*) FROM {journal}"), [], |row| {
                    row.get(0)
                })
                .expect("fixed fixture table")
        };
        let previous_journals = journal_count(&connection);
        assert!(
            checkpoint_staged(&mut connection, kind, operation, false, 6),
            "{kind}: repeated public phase"
        );
        assert_eq!(
            journal_count(&connection),
            previous_journals + 1,
            "{kind}: internal evidence retained"
        );
        let replay =
            sqlite::load_owned_operation(&connection, &owner, operation).expect("replayed stage");
        assert_eq!(replay.revision, public.revision, "{kind}");
        assert_eq!(replay.updated_at_ms, public.updated_at_ms, "{kind}");
        assert_eq!(
            sqlite::list_events(&connection, &owner, 0, 100)
                .expect("events")
                .events
                .len(),
            event_count,
            "{kind}"
        );
        connection.execute_batch("CREATE TEMP TRIGGER reject_stage BEFORE INSERT ON events BEGIN SELECT RAISE(ABORT,'controlled event failure'); END;").expect("controlled failure");
        assert!(
            !checkpoint_staged(&mut connection, kind, operation, true, 7),
            "{kind}: event failure"
        );
        assert_eq!(
            journal_count(&connection),
            previous_journals + 1,
            "{kind}: journal rolled back"
        );
        assert_eq!(
            sqlite::load_owned_operation(&connection, &owner, operation)
                .expect("rollback")
                .revision,
            public.revision,
            "{kind}"
        );
        connection
            .execute_batch("DROP TRIGGER reject_stage")
            .expect("release");
        assert!(
            checkpoint_staged(&mut connection, kind, operation, true, 8),
            "{kind}: next phase"
        );
        if kind == "delete" {
            m7_delete::commit_registry(&mut connection, operation, 9).expect("registry commit");
            let committed = sqlite::load_owned_operation(&connection, &owner, operation)
                .expect("state committed");
            let events = sqlite::list_events(&connection, &owner, 0, 100)
                .expect("commit events")
                .events
                .len();
            m7_delete::commit_registry(&mut connection, operation, 10)
                .expect("registry commit replay");
            let repeated =
                sqlite::load_owned_operation(&connection, &owner, operation).expect("same commit");
            assert_eq!(repeated.revision, committed.revision);
            assert_eq!(repeated.updated_at_ms, committed.updated_at_ms);
            assert_eq!(
                sqlite::list_events(&connection, &owner, 0, 100)
                    .expect("no invented events")
                    .events
                    .len(),
                events
            );
        }
    }
}

#[tokio::test]
async fn accepted_launch_updates_project_metadata_once_and_observation_noise_is_excluded() {
    // Isolated SQLite and Store worker requests: no network, Unity or project IO.
    let directory = Directory::new();
    let store = StateStoreHandle::open(directory.database()).expect("isolated store");
    let owner = PrincipalId::local_owner();
    let project = store
        .register_project(owner.clone(), project_observation(), key("project"), 1)
        .await
        .expect("registered fixture")
        .value;
    let repository = store
        .register_repository(
            owner.clone(),
            repository_observation(),
            key("repository"),
            1,
        )
        .await
        .expect("registered fixture")
        .value;
    store
        .list_events(owner.clone(), 0, 100)
        .await
        .expect("initial commit fence");
    let app = Application::new(store.clone());
    let mut subscription = app
        .subscribe_events(&AccessContext::local_owner(), None, 100, false)
        .expect("subscribe");
    let baseline = subscription.baseline_cursor.sequence;
    let config = ProjectUnityLaunchConfig {
        project_id: project.project_id,
        arguments: vec![],
        revision: None,
        updated_at_ms: 0,
    };
    let installation = UnityInstallationId::new();
    for (name, time) in [
        ("launch", 10),
        ("launch", 20),
        ("same-time", 10),
        ("old-time", 9),
    ] {
        store
            .accept_launch(
                owner.clone(),
                project.clone(),
                config.clone(),
                installation,
                key(name),
                time,
            )
            .await
            .expect("accepted launch metadata only");
    }
    let mut fresh = repository.observation.clone();
    fresh.refreshed_at_ms = 2;
    store
        .refresh_repository(
            owner.clone(),
            repository.repository_id,
            repository.revision,
            fresh.clone(),
            key("fresh"),
            2,
        )
        .await
        .expect("unchanged repository content, new public observation time");
    store
        .refresh_repository(
            owner.clone(),
            repository.repository_id,
            repository.revision,
            fresh,
            key("fresh"),
            3,
        )
        .await
        .expect("fresh replay");
    for (name, time) in [("304", 3), ("304", 4), ("private-validator", 3)] {
        store
            .update_repository_validators(
                owner.clone(),
                repository.repository_id,
                repository.revision,
                RepositoryValidators {
                    etag: Some(name.to_owned()),
                    last_modified: None,
                },
                key(name),
                time,
            )
            .await
            .expect("304 or private validator change");
    }
    let current = store
        .get_project(owner.clone(), project.project_id)
        .await
        .expect("current project");
    assert_eq!(current.last_modified_at_ms, Some(10));
    assert_eq!(current.revision, project.revision);
    let page = subscription
        .next_page()
        .await
        .expect("committed notifications");
    assert_eq!(
        page.events
            .iter()
            .map(|event| event.kind.as_str())
            .collect::<Vec<_>>(),
        [
            "project.activity-recorded",
            "repository.observed",
            "repository.observed"
        ]
    );
    assert!(
        page.events
            .iter()
            .all(|event| event.aggregate_revision == Revision::INITIAL)
    );
    subscription
        .advance(page.next_sequence, page.resources_revision)
        .expect("ACK");
    assert!(
        store
            .list_events(
                PrincipalId::parse("test:other").expect("owner"),
                baseline,
                100
            )
            .await
            .expect("owner-filtered events")
            .events
            .is_empty()
    );
    let mut content = repository.observation.clone();
    content.name = Some("Changed".to_owned());
    content.refreshed_at_ms = 4;
    store
        .refresh_repository(
            owner.clone(),
            repository.repository_id,
            repository.revision,
            content,
            key("content"),
            4,
        )
        .await
        .expect("semantic repository change");
    let page = subscription
        .next_page()
        .await
        .expect("content invalidation");
    assert_eq!(page.events.len(), 1);
    assert_eq!(page.events[0].kind, "repository.refreshed");
    assert_eq!(page.events[0].aggregate_revision.get(), 2);
}

#[test]
fn metadata_event_failure_rolls_back_the_public_value_and_does_not_consume_the_key() {
    let directory = Directory::new();
    let mut connection =
        sqlite::initialize_connection(&directory.database()).expect("isolated database");
    let owner = PrincipalId::local_owner();
    let project = m3::register_project(
        &mut connection,
        &owner,
        project_observation(),
        &key("project"),
        1,
    )
    .expect("project")
    .value;
    let repository = m3::register_repository(
        &mut connection,
        &m3::RepositoryAccess::new(owner.clone()).expect("local access"),
        repository_observation().into(),
        None,
        &key("repository"),
        1,
    )
    .expect("repository")
    .value;
    connection.execute_batch("CREATE TEMP TRIGGER reject_observation BEFORE INSERT ON events BEGIN SELECT RAISE(ABORT,'controlled event failure'); END;")
        .expect("controlled failure");
    let config = ProjectUnityLaunchConfig {
        project_id: project.project_id,
        arguments: vec![],
        revision: None,
        updated_at_ms: 0,
    };
    assert!(
        m5::accept_launch(
            &mut connection,
            &owner,
            project.clone(),
            config.clone(),
            UnityInstallationId::new(),
            &key("launch"),
            10
        )
        .is_err()
    );
    assert!(
        m3::update_repository_validators(
            &mut connection,
            &m3::RepositoryAccess::new(owner.clone()).expect("refresh authority"),
            repository.repository_id,
            repository.revision,
            RepositoryValidators::default(),
            &key("304"),
            2
        )
        .is_err()
    );
    assert_eq!(
        m3::get_project(&connection, &owner, project.project_id)
            .expect("project rollback")
            .last_modified_at_ms,
        Some(1)
    );
    assert_eq!(
        m3::get_repository(&connection, &owner, repository.repository_id)
            .expect("repository rollback")
            .observation
            .refreshed_at_ms,
        1
    );
    connection
        .execute_batch("DROP TRIGGER reject_observation")
        .expect("release controlled failure");
    m5::accept_launch(
        &mut connection,
        &owner,
        project,
        config,
        UnityInstallationId::new(),
        &key("launch"),
        10,
    )
    .expect("failed key was not consumed");
    m3::update_repository_validators(
        &mut connection,
        &m3::RepositoryAccess::new(owner.clone()).expect("refresh authority"),
        repository.repository_id,
        repository.revision,
        RepositoryValidators::default(),
        &key("304"),
        2,
    )
    .expect("failed key was not consumed");
}

fn recover(connection: &mut Connection, kind: &str, time: u64) -> Result<Vec<OperationId>, String> {
    match kind {
        "state.check" => sqlite::recover(connection, time).map_err(|error| format!("{error:?}")),
        "packages.apply" => {
            m4::recover_package_operations(connection, time).map_err(|error| format!("{error:?}"))
        }
        "backups.create" => m5_backup::recover_backup_operations(connection, time)
            .map_err(|error| format!("{error:?}")),
        "backups.restore" => {
            m5_backup_restore::recover(connection, time).map_err(|error| format!("{error:?}"))
        }
        "projects.create" => {
            project_create::pending(connection, time).map_err(|error| format!("{error:?}"))
        }
        "extensions.install" => {
            m6::recover_operations(connection, time).map_err(|error| format!("{error:?}"))
        }
        "projects.copy" => m7_copy::recover(connection, time).map_err(|error| format!("{error:?}")),
        "projects.delete-directory" => {
            m7_delete::recover(connection, time).map_err(|error| format!("{error:?}"))
        }
        "projects.unity-migration" => {
            m7_unity_migration::recover(connection, time).map_err(|error| format!("{error:?}"))
        }
        _ => unreachable!("known recovery kind"),
    }
}

#[test]
fn each_existing_recovery_commits_state_revision_and_event_atomically_and_repeats_quietly() {
    for kind in [
        "state.check",
        "packages.apply",
        "backups.create",
        "backups.restore",
        "projects.create",
        "extensions.install",
        "projects.copy",
        "projects.delete-directory",
        "projects.unity-migration",
    ] {
        let directory = Directory::new();
        let mut connection =
            sqlite::initialize_connection(&directory.database()).expect("isolated database");
        let owner = PrincipalId::parse("test:recovery-owner").expect("fixture owner");
        let operation = OperationId::new();
        let request = if kind == "projects.create" {
            r#"{"name":"Sample","targetParent":"/tmp","unityVersion":"2022.3.22f1"}"#
        } else {
            "{}"
        };
        connection.execute("INSERT INTO operations(operation_id,kind,state,revision,owner_principal_id,request_json,created_at_ms,updated_at_ms)
            VALUES(?1,?2,'running',1,?3,?4,1,1)", params![operation.to_string(), kind, owner.as_str(), request]).expect("public task fixture");
        if kind == "state.check" {
            connection.execute("INSERT INTO operation_journal(operation_id,step,kind,state,payload_json,updated_at_ms) VALUES(?1,1,'state.check','prepared','{}',1)", [operation.to_string()]).expect("recovery journal");
        }
        if kind == "projects.create" {
            let payload = serde_json::json!({
                "projectId": ProjectId::new().to_string(),
                "canonicalParent": "/tmp",
                "parentIdentity": [1],
                "phase": "preflight_complete"
            });
            connection.execute("INSERT INTO operation_journal(operation_id,step,kind,state,payload_json,updated_at_ms) VALUES(?1,1,'projects.create','prepared',?2,1)", params![operation.to_string(), payload.to_string()]).expect("creation journal");
        }
        if kind == "packages.apply" {
            let project = ProjectId::new();
            connection.execute("INSERT INTO projects(project_id,owner_principal_id,root_path,path_identity_key,project_type,unity_version,snapshot_json,revision,content_revision,registered_at_ms,updated_at_ms) VALUES(?1,?2,'<FIXTURE>',x'01','unknown','2022.3.22f1','{}',1,1,1,1)", params![project.to_string(),owner.as_str()]).expect("project fixture");
            connection.execute("INSERT INTO package_plans(plan_id,owner_principal_id,project_id,action,state,project_revision,project_snapshot_fingerprint,change_set_fingerprint,change_set_json,source_set_json,apply_operation_id,created_at_ms) VALUES(?1,?2,?3,'install','applied',1,zeroblob(32),zeroblob(32),'{\"formatVersion\":1,\"mutations\":[],\"dependencyEdges\":[]}','[]',?4,1)", params![PlanId::new().to_string(), owner.as_str(), project.to_string(), operation.to_string()]).expect("bound plan");
        }
        // Generic recovery must leave every kind owned by a dedicated handler intact.
        if kind != "state.check" {
            assert!(
                sqlite::recover(&mut connection, 2)
                    .expect("generic recovery")
                    .is_empty(),
                "{kind}"
            );
            assert_eq!(
                sqlite::load_owned_operation(&connection, &owner, operation)
                    .expect("not stolen")
                    .revision
                    .get(),
                1,
                "{kind}"
            );
        }
        connection.execute_batch("CREATE TEMP TRIGGER reject_recovery BEFORE INSERT ON events BEGIN SELECT RAISE(ABORT,'controlled event failure'); END;").expect("controlled failure");
        assert!(
            recover(&mut connection, kind, 10).is_err(),
            "{kind}: event failure"
        );
        let unchanged =
            sqlite::load_owned_operation(&connection, &owner, operation).expect("rollback");
        assert_eq!(unchanged.revision.get(), 1, "{kind}: revision rolled back");
        assert_eq!(
            unchanged.state,
            alcomd_domain::OperationState::Running,
            "{kind}: state rolled back"
        );
        connection
            .execute_batch("DROP TRIGGER reject_recovery")
            .expect("release");
        assert_eq!(
            recover(&mut connection, kind, 10).expect(kind),
            [operation],
            "{kind}: recovery scheduling"
        );
        let first =
            sqlite::load_owned_operation(&connection, &owner, operation).expect("recovered task");
        assert_eq!(
            first.state,
            alcomd_domain::OperationState::Recovering,
            "{kind}"
        );
        let events =
            sqlite::list_events(&connection, &owner, 0, 100).expect("committed owner events");
        assert_eq!(
            events
                .events
                .last()
                .expect("recovery event")
                .aggregate_revision,
            first.revision,
            "{kind}"
        );
        assert!(
            sqlite::list_events(&connection, &PrincipalId::local_owner(), 0, 100)
                .expect("isolated owner")
                .events
                .is_empty()
        );
        assert_eq!(
            recover(&mut connection, kind, 20).expect(kind),
            [operation],
            "{kind}: recovering is still scheduled"
        );
        let repeated =
            sqlite::load_owned_operation(&connection, &owner, operation).expect("same task");
        assert_eq!(
            repeated.revision, first.revision,
            "{kind}: no duplicate revision"
        );
        assert_eq!(
            repeated.updated_at_ms, first.updated_at_ms,
            "{kind}: no duplicate public time"
        );
        assert_eq!(
            sqlite::list_events(&connection, &owner, 0, 100)
                .expect("no extra events")
                .events
                .len(),
            events.events.len(),
            "{kind}"
        );
    }
}

#[tokio::test]
async fn extension_worker_failure_keeps_task_diagnostic_and_replay_is_quiet() {
    use alcomd_application::M6ErrorCode;
    let directory = Directory::new();
    let store =
        StateStoreHandle::open(directory.database()).expect("valid isolated activity fixture");
    let owner = PrincipalId::local_owner();
    let extension = installed_extension_for(&store, owner.clone()).await;
    let plan = M6Store::create_uninstall_plan(
        &store,
        owner.clone(),
        ExtensionUninstallPlanDraft {
            extension,
            data_disposition: ExtensionDataDisposition::RetainData,
            plan_fingerprint: [8; 32],
        },
        10,
    )
    .await
    .expect("valid isolated activity fixture");
    let accepted = M6Store::accept_plan(
        &store,
        owner.clone(),
        plan.plan_id,
        None,
        key("failed-uninstall"),
        11,
    )
    .await
    .expect("valid isolated activity fixture");
    M6Store::begin_apply(&store, accepted.operation_id, 12)
        .await
        .expect("valid isolated activity fixture");
    let diagnostic = OperationId::new().to_string();
    M6Store::fail_operation(
        &store,
        accepted.operation_id,
        M6ErrorCode::PackageInvalid,
        diagnostic.clone(),
        13,
    )
    .await
    .expect("valid isolated activity fixture");
    let task = StateStore::get_operation(&store, owner.clone(), accepted.operation_id)
        .await
        .expect("valid isolated activity fixture");
    assert_eq!(task.diagnostic_id.as_deref(), Some(diagnostic.as_str()));
    assert_eq!(task.state, alcomd_domain::OperationState::Failed);
    let revision = task.revision;
    M6Store::fail_operation(
        &store,
        accepted.operation_id,
        M6ErrorCode::PackageInvalid,
        diagnostic,
        14,
    )
    .await
    .expect("valid isolated activity fixture");
    assert_eq!(
        store
            .get_operation(owner, accepted.operation_id)
            .await
            .expect("valid isolated activity fixture")
            .revision,
        revision
    );
}
