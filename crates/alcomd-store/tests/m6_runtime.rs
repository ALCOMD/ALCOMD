use alcomd_application::{
    ExtensionBackend, ExtensionDataChoice, ExtensionDataDisposition, ExtensionDesiredState,
    ExtensionEnableEvidence, ExtensionInstallPlanDraft, ExtensionPackageEvidence,
    ExtensionPlanRecord, ExtensionQuarantineState, ExtensionRecord, ExtensionRemoteSourceEvidence,
    ExtensionResources, ExtensionRunMode, ExtensionRuntimeState, ExtensionSourceKind,
    ExtensionUninstallPlanDraft, IdempotencyKey, M3RegistryStore, M6ErrorCode as Code, M6Store,
    PrincipalId, ProjectCreateStore, ProjectTemplateDeclaration,
};
use alcomd_store::StateStoreHandle;
use rusqlite::Connection;
use std::path::PathBuf;
use uuid::Uuid;

struct Database(PathBuf);

impl Database {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("alcomd-native-store-{}", Uuid::new_v4()));
        std::fs::create_dir(&path).expect("isolated directory");
        Self(path)
    }
    fn open(&self) -> StateStoreHandle {
        StateStoreHandle::open(self.0.join("state.db")).expect("open State1")
    }
    fn inspect(&self) -> Connection {
        Connection::open(self.0.join("state.db")).expect("inspect isolated state")
    }
}
impl Drop for Database {
    fn drop(&mut self) {
        assert!(self.0.starts_with(std::env::temp_dir()));
        std::fs::remove_dir_all(&self.0).expect("remove test database");
    }
}

fn owner() -> PrincipalId {
    PrincipalId::local_owner()
}

fn key(id: &str) -> IdempotencyKey {
    IdempotencyKey::parse(id).expect("test idempotency key")
}

fn evidence() -> ExtensionPackageEvidence {
    ExtensionPackageEvidence {
        author: "Test author".into(),
        repository_keys: Default::default(),
        template_digests: Default::default(),
        source_kind: ExtensionSourceKind::LocalOwnerSelected,
        source_locator: "C:/fixture/extension.alcomdextension".to_owned(),
        source_identity: vec![7; 24],
        extension_id: "dev.example.fixture".to_owned(),
        version: "1.2.3-alpha.1+fixture".to_owned(),
        presentation: alcomd_application::ExtensionPresentation {
            display_name: "Fixture extension".to_owned(),
            description: Some("Extension description".to_owned()),
            localizations: [(
                "zh-CN".to_owned(),
                alcomd_application::ExtensionLocalization {
                    display_name: Some("示例扩展".to_owned()),
                    description: None,
                },
            )]
            .into(),
        },
        api_major: 1,
        profile_version: 1,
        package_digest: [1; 32],
        manifest_digest: [2; 32],
        archive_digest: [3; 32],
        installation_terms: None,
        remote_source: None,
        backend: Some(ExtensionBackend {
            mode: ExtensionRunMode::FollowCore,
            targets: [("test-platform".into(), "bin/test-platform/native".into())].into(),
        }),
        pages: vec![],
        mcp_tools: Vec::new(),
        cli_commands: Vec::new(),
        resources: Default::default(),
    }
}

fn remote(mut package: ExtensionPackageEvidence, url: &str) -> ExtensionPackageEvidence {
    package.source_kind = ExtensionSourceKind::RemoteExtensionSource;
    package.remote_source = Some(ExtensionRemoteSourceEvidence {
        url: url.into(),
        version: package.version.clone(),
        source_fingerprint: "d".repeat(64),
        artifact_url: "https://fixtures.example.invalid/package.alcomdextension".into(),
        artifact_sha256: package
            .archive_digest
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect(),
    });
    package
}

fn draft(package: ExtensionPackageEvidence) -> ExtensionInstallPlanDraft {
    ExtensionInstallPlanDraft {
        plan_fingerprint: package.package_digest,
        evidence: package,
        expected_revision: None,
        enable: false,
        data_choice: None,
        onboarding: false,
    }
}

async fn apply(
    store: &StateStoreHandle,
    plan: &ExtensionPlanRecord,
    resources: ExtensionResources,
) -> ExtensionRecord {
    let start = plan.created_at_ms;
    let op = store
        .accept_plan(
            plan.owner.clone(),
            plan.plan_id,
            key(&plan.plan_id.to_string()),
            start + 2,
        )
        .await
        .expect("accept")
        .operation_id;
    let running = store
        .begin_apply(op, start + 3)
        .await
        .expect("begin install");
    assert_eq!(running.apply_operation_id, Some(op));
    store
        .finish_install(op, format!("<ROOT>/{}", plan.plan_id), resources, start + 4)
        .await
        .expect("activate snapshot");
    store
        .complete_operation(op, start + 5)
        .await
        .expect("complete");
    let record = store
        .get_extension(plan.owner.clone(), plan.evidence.extension_id.clone())
        .await
        .expect("snapshot");
    assert_eq!(record.evidence, plan.evidence);
    record
}

async fn uninstall(
    store: &StateStoreHandle,
    installed: &ExtensionRecord,
    disposition: ExtensionDataDisposition,
    now: u64,
) {
    let plan = store
        .create_uninstall_plan(
            owner(),
            ExtensionUninstallPlanDraft {
                extension: installed.clone(),
                data_disposition: disposition,
                plan_fingerprint: [90; 32],
            },
            now,
        )
        .await
        .expect("uninstall plan");
    assert_eq!(plan.evidence, installed.evidence);
    assert_eq!(plan.data_directory_id, installed.data_directory_id);
    let op = store
        .accept_plan(
            owner(),
            plan.plan_id,
            key(&plan.plan_id.to_string()),
            now + 1,
        )
        .await
        .expect("uninstall")
        .operation_id;
    store.begin_apply(op, now + 2).await.expect("withdraw");
    let current = store
        .get_extension(owner(), installed.extension_id.clone())
        .await
        .expect("withdrawing");
    assert_eq!(current.desired_state, ExtensionDesiredState::Uninstalling);
    store
        .finish_uninstall(op, now + 3)
        .await
        .expect("uninstalled");
    store
        .complete_operation(op, now + 4)
        .await
        .expect("completed uninstall");
    assert_eq!(
        store
            .get_extension(owner(), installed.extension_id.clone())
            .await
            .expect_err("absent")
            .code(),
        Code::NotInstalled
    );
}

#[tokio::test]
async fn extension_list_uses_exclusive_extension_id_keyset_order() {
    let db = Database::new();
    let store = db.open();
    let owner = owner();
    for id in [
        "dev.example.z-last",
        "dev.example.a-first",
        "dev.example.m-middle",
    ] {
        let mut pkg = evidence();
        pkg.extension_id = id.into();
        let plan = store
            .create_install_plan(owner.clone(), draft(pkg), 1)
            .await
            .expect("plan");
        apply(&store, &plan, Default::default()).await;
    }
    let first = store
        .list_extensions(owner.clone(), None, 2)
        .await
        .expect("first page");
    assert_eq!(
        first
            .extensions
            .iter()
            .map(|record| record.extension_id.as_str())
            .collect::<Vec<_>>(),
        ["dev.example.a-first", "dev.example.m-middle"]
    );
    let second = store
        .list_extensions(owner, first.next_cursor, 2)
        .await
        .expect("second page");
    assert_eq!(
        second
            .extensions
            .iter()
            .map(|record| record.extension_id.as_str())
            .collect::<Vec<_>>(),
        ["dev.example.z-last"]
    );
    assert!(second.next_cursor.is_none());
}

#[tokio::test]
async fn mcp_installs_its_own_plan_directly_and_replay_survives_uninstall() {
    let db = Database::new();
    let store = db.open();
    let mcp = PrincipalId::local_mcp();
    let package = evidence();
    let plan = store
        .create_install_plan(mcp.clone(), draft(package.clone()), 10)
        .await
        .expect("mcp plan");
    let another = store
        .create_install_plan(mcp.clone(), draft(package.clone()), 11)
        .await
        .expect("second mcp plan");
    assert_eq!(
        store
            .accept_plan(owner(), plan.plan_id, key("submit"), 12)
            .await
            .expect_err("owner cannot take over task")
            .code(),
        Code::PermissionDenied
    );
    let first = store
        .accept_plan(mcp.clone(), plan.plan_id, key("submit"), 13)
        .await
        .expect("original mcp submission");
    assert!(first.schedule && !first.replayed);
    assert_eq!(
        store
            .accept_plan(mcp.clone(), another.plan_id, key("submit"), 15)
            .await
            .expect_err("same key different input")
            .code(),
        Code::IdempotencyConflict
    );
    assert_eq!(
        store
            .accept_plan(mcp.clone(), plan.plan_id, key("another-key"), 15)
            .await
            .expect_err("one consumption")
            .code(),
        Code::PlanStale
    );
    let op = first.operation_id;
    store.begin_apply(op, 16).await.expect("begin");
    store
        .finish_install(op, "installed".into(), Default::default(), 17)
        .await
        .expect("commit");
    drop(store);
    let store = db.open();
    assert_eq!(
        store.recover_operations(18).await.expect("recover"),
        vec![op]
    );
    store.begin_apply(op, 19).await.expect("resume");
    store
        .finish_install(op, "installed".into(), Default::default(), 20)
        .await
        .expect("idempotent commit");
    store.complete_operation(op, 21).await.expect("complete");
    let installed = store
        .get_extension(owner(), package.extension_id.clone())
        .await
        .expect("installed");
    assert_eq!(installed.evidence, package);
    assert_eq!(
        installed.desired_state,
        ExtensionDesiredState::InstalledDisabled
    );
    assert!(store.follower_targets().await.expect("disabled").is_empty());
    uninstall(&store, &installed, ExtensionDataDisposition::RetainData, 22).await;
    let replay = store
        .accept_plan(mcp.clone(), plan.plan_id, key("submit"), 1_000_000)
        .await
        .expect("restore original receipt");
    assert_eq!(replay.operation_id, op);
    assert!(!replay.schedule && replay.replayed);
}

#[tokio::test]
async fn failed_task_creation_rolls_back_plan_and_idempotency_together() {
    let db = Database::new();
    let store = db.open();
    let plan = store
        .create_install_plan(owner(), draft(evidence()), 10)
        .await
        .expect("plan");
    let inspect = db.inspect();
    inspect.execute_batch("CREATE TRIGGER reject_receipt BEFORE INSERT ON idempotency_records BEGIN SELECT RAISE(ABORT, 'receipt injection'); END;").expect("fault gate");
    let submit = || store.accept_plan(owner(), plan.plan_id, key("apply"), 13);
    assert_eq!(
        submit().await.expect_err("lost transaction").code(),
        Code::StoreUnavailable
    );
    assert_eq!(
        store
            .get_plan(plan.plan_id)
            .await
            .expect("plan")
            .apply_operation_id,
        None
    );
    assert_eq!(
        inspect
            .query_row("SELECT COUNT(*) FROM operations", [], |r| r
                .get::<_, i64>(0))
            .expect("operations"),
        0
    );
    inspect
        .execute_batch("DROP TRIGGER reject_receipt;")
        .expect("remove fault");
    assert!(
        submit()
            .await
            .expect("original plan still available")
            .schedule
    );
}

#[tokio::test]
async fn same_version_rejects_conflicting_package_or_archive_even_after_uninstall() {
    let db = Database::new();
    let store = db.open();
    let a = store
        .create_install_plan(owner(), draft(evidence()), 1)
        .await
        .expect("plan");
    let mut other = evidence();
    other.package_digest = [7; 32];
    let b = store
        .create_install_plan(owner(), draft(other.clone()), 1)
        .await
        .expect("parallel preview");
    let operation = store
        .accept_plan(owner(), a.plan_id, key("install"), 3)
        .await
        .expect("accept")
        .operation_id;
    assert_eq!(
        store
            .accept_plan(owner(), b.plan_id, key("competing"), 3)
            .await
            .expect_err("reserved")
            .code(),
        Code::IntegrityMismatch
    );
    store.begin_apply(operation, 4).await.expect("begin");
    store
        .finish_install(operation, "live".into(), Default::default(), 5)
        .await
        .expect("commit");
    store.complete_operation(operation, 6).await.expect("done");
    let current = store
        .get_extension(owner(), other.extension_id.clone())
        .await
        .expect("current");
    assert_eq!(
        store
            .create_install_plan(owner(), draft(other.clone()), 7)
            .await
            .expect_err("new install")
            .code(),
        Code::AlreadyInstalled
    );
    let mut replacement = draft(other.clone());
    replacement.expected_revision = Some(current.revision);
    assert_eq!(
        store
            .create_install_plan(owner(), replacement, 8)
            .await
            .expect_err("same version update")
            .code(),
        Code::IntegrityMismatch
    );
    uninstall(&store, &current, ExtensionDataDisposition::DeleteData, 10).await;
    let mut zip_only = evidence();
    zip_only.archive_digest = [9; 32];
    for changed in [other, zip_only] {
        assert_eq!(
            store
                .create_install_plan(owner(), draft(changed), 20)
                .await
                .expect_err("historical reservation")
                .code(),
            Code::IntegrityMismatch
        );
    }
    let same = store
        .create_install_plan(owner(), draft(evidence()), 21)
        .await
        .expect("same package");
    assert_ne!(same.data_directory_id, current.data_directory_id);
}

fn reissue_evidence(case: &serde_json::Value, phase: &str) -> ExtensionPackageEvidence {
    let digest = |field: &str| {
        let hex = case[phase][field].as_str().expect("digest");
        assert_eq!(hex.len(), 64);
        std::array::from_fn(|index| {
            u8::from_str_radix(&hex[2 * index..2 * index + 2], 16).expect("SHA-256")
        })
    };
    let mut package = evidence();
    package.extension_id = case["id"].as_str().expect("id").to_owned();
    package.version = case["version"].as_str().expect("version").to_owned();
    package.package_digest = digest("content");
    package.manifest_digest = digest("manifest");
    package.archive_digest = digest("archive");
    remote(package, case["source"].as_str().expect("source URL"))
}

#[tokio::test]
async fn reissue_digests_do_not_rewrite_installed_or_retained_history() {
    // Isolated State1 snapshots only. The historical package is never opened or executed.
    let cases: Vec<serde_json::Value> = serde_json::from_str(include_str!(
        "../../../docs/testing/native-extension-reissue.json"
    ))
    .expect("reissue record");
    assert_eq!(cases.len(), 2);
    for case in cases {
        let original = reissue_evidence(&case, "before");
        let candidate = reissue_evidence(&case, "candidate");
        let fresh = Database::new();
        let store = fresh.open();
        let prior = store
            .create_install_plan(owner(), draft(original.clone()), 1)
            .await
            .expect("initial preview");
        let next = store
            .create_install_plan(owner(), draft(candidate.clone()), 3)
            .await
            .expect("new preview");
        assert_ne!(prior.plan_fingerprint, next.plan_fingerprint);
        let installed = apply(&store, &next, Default::default()).await;
        assert_eq!(
            installed.desired_state,
            ExtensionDesiredState::InstalledDisabled
        );

        let historical = Database::new();
        let store = historical.open();
        let prior = store
            .create_install_plan(owner(), draft(original.clone()), 1)
            .await
            .expect("historical registration");
        let before = apply(&store, &prior, Default::default()).await;
        let mut change = draft(candidate.clone());
        change.expected_revision = Some(before.revision);
        assert_eq!(
            store
                .create_install_plan(owner(), change, 9)
                .await
                .expect_err("replacement requires a separate data decision")
                .code(),
            Code::IntegrityMismatch
        );
        uninstall(&store, &before, ExtensionDataDisposition::RetainData, 10).await;
        assert_eq!(
            store
                .create_install_plan(owner(), draft(candidate), 20)
                .await
                .expect_err("preserved history reserves original content")
                .code(),
            Code::IntegrityMismatch
        );
        let historical_plan = store
            .create_install_plan(owner(), draft(original), 21)
            .await
            .expect("historical source and bytes unchanged");
        assert_eq!(historical_plan.data_directory_id, before.data_directory_id);
    }
}

#[tokio::test]
async fn reinstalling_identical_bytes_invalidates_old_update_and_uninstall_plans() {
    let db = Database::new();
    let store = db.open();
    let source = "https://one.example.invalid/index.json";
    let package = remote(evidence(), source);
    let plan = store
        .create_install_plan(owner(), draft(package.clone()), 1)
        .await
        .expect("initial installation");
    let original = apply(&store, &plan, Default::default()).await;
    let mut next = evidence();
    next.version = "2.0.0".into();
    next.package_digest = [7; 32];
    next.archive_digest = [8; 32];
    let mut update = draft(remote(next, source));
    update.expected_revision = Some(original.revision);
    let update = store
        .create_install_plan(owner(), update, 10)
        .await
        .expect("plan update");
    let removal = store
        .create_uninstall_plan(
            owner(),
            ExtensionUninstallPlanDraft {
                extension: original.clone(),
                data_disposition: ExtensionDataDisposition::DeleteData,
                plan_fingerprint: [26; 32],
            },
            12,
        )
        .await
        .expect("plan deletion");
    uninstall(&store, &original, ExtensionDataDisposition::RetainData, 20).await;
    let fresh = store
        .create_install_plan(owner(), draft(package), 30)
        .await
        .expect("reinstall");
    let installed = apply(&store, &fresh, Default::default()).await;
    assert_eq!(installed.revision, original.revision);
    assert_eq!(installed.data_directory_id, original.data_directory_id);
    assert_eq!(installed.package_digest, original.package_digest);
    for plan in [update, removal] {
        assert_eq!(
            store
                .accept_plan(owner(), plan.plan_id, key(&plan.plan_id.to_string()), 40)
                .await
                .expect_err("previous installation's plan")
                .code(),
            Code::PlanStale
        );
    }
    let current = store
        .get_extension(owner(), installed.extension_id.clone())
        .await
        .expect("reinstalled version still present");
    assert_eq!(current, installed);
}

#[tokio::test]
async fn verified_source_controls_reuse_and_user_selected_fresh_data_preserves_prior_slot() {
    let db = Database::new();
    let store = db.open();
    let a = remote(evidence(), "https://one.example.invalid/index.json");
    let b = remote(evidence(), "https://two.example.invalid/index.json");
    let plan = store
        .create_install_plan(owner(), draft(a.clone()), 1)
        .await
        .expect("new data");
    let original = apply(&store, &plan, Default::default()).await;
    uninstall(&store, &original, ExtensionDataDisposition::RetainData, 10).await;
    let same = store
        .create_install_plan(owner(), draft(a), 20)
        .await
        .expect("same verified source");
    assert_eq!(same.data_directory_id, original.data_directory_id);
    for other in [evidence(), b.clone()] {
        assert_eq!(
            store
                .create_install_plan(owner(), draft(other), 21)
                .await
                .expect_err("needs data choice")
                .code(),
            Code::DataChoiceRequired
        );
    }
    let mut changed = draft(b);
    changed.data_choice = Some(ExtensionDataChoice::Reuse);
    let reuse = store
        .create_install_plan(owner(), changed.clone(), 22)
        .await
        .expect("explicit reuse");
    assert_eq!(reuse.data_directory_id, original.data_directory_id);
    changed.data_choice = Some(ExtensionDataChoice::Fresh);
    let fresh = store
        .create_install_plan(owner(), changed, 23)
        .await
        .expect("explicit fresh");
    let replacement = apply(&store, &fresh, Default::default()).await;
    assert_ne!(replacement.data_directory_id, original.data_directory_id);
    uninstall(
        &store,
        &replacement,
        ExtensionDataDisposition::DeleteData,
        30,
    )
    .await;
    assert_eq!(
        store
            .accept_plan(owner(), reuse.plan_id, key("stale"), 35)
            .await
            .expect_err("directory changed")
            .code(),
        Code::PlanStale
    );
    let inspect = db.inspect();
    let kept: String = inspect
        .query_row(
            "SELECT directory_id FROM extension_data_directories WHERE current=0",
            [],
            |r| r.get(0),
        )
        .expect("original retained");
    assert_eq!(kept, original.data_directory_id);
    assert_eq!(
        inspect
            .query_row("SELECT COUNT(*) FROM extension_data_directories", [], |r| r
                .get::<_, i64>(0))
            .expect("no other slot"),
        1
    );
}

fn template(id: &str, name: &str) -> ProjectTemplateDeclaration {
    ProjectTemplateDeclaration {
        id: id.into(),
        name: name.into(),
        editor_version: Some("2022.3.22f1".into()),
        archive_sha256: "a".repeat(64),
        dependencies: vec![],
        locked_versions: Default::default(),
    }
}

fn resources(stage: u8) -> ExtensionResources {
    let mut repositories = vec![("shared".into(), "https://example.test/shared".into())];
    let mut templates = vec![(
        "a".repeat(64),
        template(
            "dev.example.shared",
            if stage == 1 { "Updated" } else { "Shared" },
        ),
    )];
    if stage <= 1 {
        repositories.extend([
            (
                "replaced".into(),
                format!("https://example.test/replace-{stage}"),
            ),
            ("anchor".into(), "https://example.test/anchor".into()),
        ]);
        templates.extend([
            (
                "replaced".into(),
                template(&format!("dev.example.replace-{stage}"), "Replaced"),
            ),
            ("anchor".into(), template("dev.example.anchor", "Anchor")),
        ]);
        if stage == 0 {
            repositories.push(("removed".into(), "https://example.test/removed".into()));
            templates.push(("removed".into(), template("dev.example.removed", "Removed")));
        } else {
            repositories.push(("new".into(), "https://example.test/new".into()));
            templates.push(("new".into(), template("aaa.example.new", "New")));
        }
    }
    ExtensionResources {
        repositories,
        templates,
        ..Default::default()
    }
}

fn with_resources(
    mut package: ExtensionPackageEvidence,
    resources: &ExtensionResources,
) -> ExtensionPackageEvidence {
    package.resources.repositories = resources
        .repositories
        .iter()
        .map(|(_, url)| url.clone())
        .collect();
    package.resources.templates = resources
        .templates
        .iter()
        .map(|(key, _)| key.clone())
        .collect();
    package
}

fn enable(
    installed: &ExtensionRecord,
    resources: ExtensionResources,
) -> Option<ExtensionEnableEvidence> {
    Some(ExtensionEnableEvidence {
        package_digest: installed.package_digest,
        onboarding: false,
        recover: false,
        resources,
    })
}

#[tokio::test]
async fn resources_appear_only_while_enabled_and_reactivate_at_end_in_declaration_order() {
    let db = Database::new();
    let store = db.open();
    let templates = || store.project_templates_list(owner(), 20, None);
    let repos = || store.list_repositories(owner(), None, 20);
    let mut providers = vec![];
    for (index, id) in ["dev.example.first", "dev.example.second"]
        .iter()
        .enumerate()
    {
        let mut package = with_resources(evidence(), &resources(2));
        package.extension_id = (*id).into();
        package.backend = None;
        let plan = store
            .create_install_plan(owner(), draft(package), 1)
            .await
            .expect("provider");
        let installed = apply(&store, &plan, Default::default()).await;
        assert_eq!(templates().await.expect("templates").templates.len(), index);
        assert_eq!(repos().await.expect("repos").repositories.len(), index);
        let enabled = store
            .set_desired(
                owner(),
                (*id).into(),
                installed.revision,
                key(id),
                8,
                enable(&installed, resources(2)),
            )
            .await
            .expect("publish");
        assert_eq!(
            store
                .prepare_instance(owner(), (*id).into(), Uuid::new_v4().to_string(), 9)
                .await
                .expect_err("no backend")
                .code(),
            Code::InstanceStale
        );
        providers.push(enabled);
    }
    assert!(
        store
            .follower_targets()
            .await
            .expect("resource-only")
            .is_empty()
    );
    let [first, second] = providers.as_slice() else {
        panic!("two providers")
    };
    let both = templates().await.expect("templates").templates;
    let ids = repos()
        .await
        .expect("repos")
        .repositories
        .iter()
        .map(|r| r.repository_id.to_string())
        .collect::<Vec<_>>();
    assert_eq!(both.len(), 2);
    assert_eq!(ids.len(), 2);
    assert_ne!(both[0].record_id, both[1].record_id);
    assert_ne!(ids[0], ids[1]);
    assert!(
        store
            .missing_repository_ids(ids.clone())
            .await
            .expect("preferences")
            .is_empty()
    );
    let disabled = store
        .set_desired(
            owner(),
            first.extension_id.clone(),
            first.revision,
            key("disable-first"),
            10,
            None,
        )
        .await
        .expect("disabled");
    assert_eq!(
        templates().await.expect("surviving template").templates,
        [both[1].clone()]
    );
    assert_eq!(
        repos().await.expect("surviving repository").repositories[0]
            .repository_id
            .to_string(),
        ids[1]
    );
    let missing = store
        .missing_repository_ids(ids.clone())
        .await
        .expect("retired");
    assert_eq!(missing.len(), 1);
    assert!(missing.contains(&ids[0]));
    let reen = store
        .set_desired(
            owner(),
            first.extension_id.clone(),
            disabled.revision,
            key("reenable-first"),
            11,
            enable(&disabled, resources(2)),
        )
        .await
        .expect("reactivate");
    let page = store
        .project_templates_list(owner(), 1, None)
        .await
        .expect("survives");
    assert_eq!(page.templates[0].record_id, both[1].record_id);
    let last = store
        .project_templates_list(owner(), 1, page.next_cursor)
        .await
        .expect("appended");
    assert_ne!(last.templates[0].record_id, both[0].record_id);
    assert_eq!(last.templates[0].origin, both[0].origin);
    assert!(last.next_cursor.is_none());
    let restored = repos().await.expect("repos").repositories;
    assert_eq!(restored[0].repository_id.to_string(), ids[1]);
    assert_ne!(restored[1].repository_id.to_string(), ids[0]);
    store
        .set_desired(
            owner(),
            first.extension_id.clone(),
            reen.revision,
            key("disable-first-again"),
            12,
            None,
        )
        .await
        .expect("disabled");
    uninstall(&store, second, ExtensionDataDisposition::RetainData, 13).await;
    assert!(templates().await.expect("withdrawn").templates.is_empty());
    assert!(repos().await.expect("withdrawn").repositories.is_empty());
}

#[tokio::test]
async fn update_is_atomic_and_preserves_only_unchanged_resource_identities_and_positions() {
    let db = Database::new();
    let store = db.open();
    let url = "https://one.example.invalid/index.json";
    let initial = remote(with_resources(evidence(), &resources(0)), url);
    let mut install = draft(initial.clone());
    install.enable = true;
    let plan = store
        .create_install_plan(owner(), install, 1)
        .await
        .expect("plan");
    let installed = apply(&store, &plan, resources(0)).await;
    let before = store
        .project_templates_list(owner(), 20, None)
        .await
        .expect("catalog")
        .templates;
    let repositories = store
        .list_repositories(owner(), None, 20)
        .await
        .expect("repos")
        .repositories;
    let mut package = with_resources(initial, &resources(1));
    package.version = "2.0.0".into();
    package.package_digest = [11; 32];
    package.archive_digest = [12; 32];
    let mut update = draft(remote(package, url));
    update.expected_revision = Some(installed.revision);
    let next = store
        .create_install_plan(owner(), update, 10)
        .await
        .expect("update plan");
    assert_eq!(next.action, "update");
    assert_eq!(next.previous_package_digest, Some(installed.package_digest));
    assert_eq!(next.previous_evidence.as_deref(), Some(&installed.evidence));
    assert!(next.enable);
    assert_eq!(next.data_directory_id, installed.data_directory_id);
    let op = store
        .accept_plan(owner(), next.plan_id, key("update"), 12)
        .await
        .expect("update")
        .operation_id;
    store.begin_apply(op, 13).await.expect("drain");
    assert_eq!(
        store
            .finish_install(op, "new".into(), resources(0), 14)
            .await
            .expect_err("wrong declarations")
            .code(),
        Code::IntegrityMismatch
    );
    assert_eq!(
        store
            .get_extension(owner(), installed.extension_id.clone())
            .await
            .expect("old version"),
        installed
    );
    assert_eq!(
        store
            .project_templates_list(owner(), 20, None)
            .await
            .expect("old catalog")
            .templates,
        before
    );
    drop(store);
    let store = db.open();
    assert_eq!(
        store.recover_operations(15).await.expect("resume update"),
        [op]
    );
    store.begin_apply(op, 16).await.expect("resume");
    store
        .finish_install(op, "new".into(), resources(1), 17)
        .await
        .expect("activate new snapshot");
    drop(store);
    let store = db.open();
    store.recover_operations(18).await.expect("resume cleanup");
    store.begin_apply(op, 19).await.expect("resume cleanup");
    store
        .finish_install(op, "new".into(), resources(1), 20)
        .await
        .expect("idempotent switch");
    store.complete_operation(op, 21).await.expect("done");
    let updated = store
        .get_extension(owner(), installed.extension_id)
        .await
        .expect("current");
    assert_eq!(updated.evidence, next.evidence);
    assert_eq!(updated.desired_state, ExtensionDesiredState::Enabled);
    assert_eq!(updated.revision.get(), installed.revision.get() + 1);
    let after = store
        .project_templates_list(owner(), 20, None)
        .await
        .expect("new catalog")
        .templates;
    assert_eq!(after.len(), 4);
    assert_eq!(after[0].record_id, before[0].record_id);
    assert!(after[0].revision > before[0].revision);
    assert_eq!(after[0].declaration.name, "Updated");
    assert_eq!(after[1], before[2]);
    assert_ne!(after[2].record_id, before[1].record_id);
    assert_eq!(after[3].declaration.name, "New");
    let current = store
        .list_repositories(owner(), None, 20)
        .await
        .expect("new sources")
        .repositories;
    assert_eq!(current.len(), 4);
    assert_eq!(current[0].repository_id, repositories[0].repository_id);
    assert_eq!(current[1].repository_id, repositories[2].repository_id);
    assert_ne!(current[2].repository_id, repositories[1].repository_id);
    let missing = store
        .missing_repository_ids(
            repositories
                .iter()
                .map(|r| r.repository_id.to_string())
                .collect(),
        )
        .await
        .expect("retired only");
    assert_eq!(missing.len(), 2);
    assert!(missing.contains(&repositories[1].repository_id.to_string()));
    assert!(missing.contains(&repositories[3].repository_id.to_string()));
}

#[tokio::test]
async fn onboarding_accepts_only_verified_stable_official_resource_snapshots() {
    use alcomd_application::{
        ExtensionInstallationTerms, VRCHAT_RESOURCES_ID, VRCHAT_RESOURCES_SOURCE,
    };
    let db = Database::new();
    let store = db.open();
    let mut package = with_resources(evidence(), &resources(2));
    package.version = "0.1.0".into();
    package.extension_id = VRCHAT_RESOURCES_ID.into();
    package.backend = None;
    let mut install = draft(remote(package, VRCHAT_RESOURCES_SOURCE));
    install.onboarding = true;
    install.enable = true;
    let mut candidates = Vec::new();
    let mut executable = install.clone();
    executable.evidence.backend = evidence().backend;
    candidates.push(executable);
    let mut terms = install.clone();
    terms.evidence.installation_terms = Some(ExtensionInstallationTerms {
        title: "Notice".into(),
        text: "Review details".into(),
    });
    candidates.push(terms);
    let mut foreign = install.clone();
    foreign.evidence = remote(
        foreign.evidence,
        "https://another.example.invalid/index.json",
    );
    candidates.push(foreign);
    let mut beta = install.clone();
    beta.evidence.version = "1.0.1-beta.1".into();
    beta.evidence = remote(beta.evidence, VRCHAT_RESOURCES_SOURCE);
    candidates.push(beta);
    for candidate in candidates {
        assert_eq!(
            store
                .create_install_plan(owner(), candidate, 1)
                .await
                .expect_err("manual review")
                .code(),
            Code::InvalidInput
        );
    }
    assert_eq!(
        store
            .create_install_plan(PrincipalId::local_mcp(), install.clone(), 1)
            .await
            .expect_err("not a GUI onboarding")
            .code(),
        Code::InvalidInput
    );
    let plan = store
        .create_install_plan(owner(), install, 2)
        .await
        .expect("eligible");
    let current = apply(&store, &plan, resources(2)).await;
    assert_eq!(current.desired_state, ExtensionDesiredState::Enabled);
    assert!(
        store
            .follower_targets()
            .await
            .expect("resource package")
            .is_empty()
    );
    let mut other = evidence();
    other.extension_id = "dev.example.not-for-onboarding".into();
    let other = store
        .create_install_plan(owner(), draft(other), 8)
        .await
        .expect("other package");
    let untrusted = apply(&store, &other, Default::default()).await;
    let activation = ExtensionEnableEvidence {
        package_digest: untrusted.package_digest,
        onboarding: true,
        recover: false,
        resources: Default::default(),
    };
    assert_eq!(
        store
            .set_desired(
                owner(),
                untrusted.extension_id,
                untrusted.revision,
                key("onboard"),
                14,
                Some(activation)
            )
            .await
            .expect_err("cannot enable external backend")
            .code(),
        Code::InvalidInput
    );
}

#[tokio::test]
async fn follower_crash_window_and_quarantine_survive_reopen_without_replaying_work() {
    let db = Database::new();
    let store = db.open();
    let mut install = draft(with_resources(evidence(), &resources(2)));
    install.enable = true;
    let plan = store
        .create_install_plan(owner(), install, 1)
        .await
        .expect("follow Core");
    let current = apply(&store, &plan, resources(2)).await;
    let id = current.extension_id.clone();
    assert!(!store.follower_targets().await.expect("enabled").is_empty());
    let epoch = Uuid::new_v4().to_string();
    let mut previous: Option<alcomd_application::ExtensionInstance> = None;
    for (index, (now, delay)) in [
        (10, Some(1000)),
        (310_000, Some(1000)),
        (311_000, Some(5000)),
        (316_000, None),
    ]
    .into_iter()
    .enumerate()
    {
        let instance = store
            .prepare_instance(owner(), id.clone(), epoch.clone(), now)
            .await
            .expect("start");
        assert_eq!(
            store
                .prepare_instance(owner(), id.clone(), epoch.clone(), now)
                .await
                .expect_err("duplicate")
                .code(),
            Code::Busy
        );
        if let Some(old) = previous {
            assert_eq!(
                store
                    .set_run_mode(old.clone(), ExtensionRunMode::OnDemand)
                    .await
                    .expect_err("stale mode change")
                    .code(),
                Code::InstanceStale
            );
            assert_eq!(
                store
                    .mark_instance_running(old, now)
                    .await
                    .expect_err("late response")
                    .code(),
                Code::InstanceStale
            );
        }
        store
            .mark_instance_running(instance.clone(), now + 1)
            .await
            .expect("running");
        store
            .set_run_mode(instance.clone(), ExtensionRunMode::OnDemand)
            .await
            .expect("clear autostart");
        assert!(
            store
                .follower_targets()
                .await
                .expect("on demand")
                .is_empty()
        );
        store
            .set_run_mode(instance.clone(), ExtensionRunMode::FollowCore)
            .await
            .expect("persist condition");
        assert_eq!(
            store
                .get_extension(owner(), id.clone())
                .await
                .expect("record")
                .effective_mode(),
            Some(ExtensionRunMode::FollowCore)
        );
        let decision = store
            .record_instance_crash(instance.clone(), "backend_exited".into(), now + 2)
            .await
            .expect("record crash");
        assert_eq!(decision.restart_delay_ms, delay);
        assert_eq!(decision.quarantined, index == 3);
        assert_eq!(
            store
                .record_instance_crash(instance.clone(), "backend_exited".into(), now + 3)
                .await
                .expect_err("duplicate crash")
                .code(),
            Code::InstanceStale
        );
        previous = Some(instance);
    }
    drop(store);
    let store = db.open();
    let recovered = store
        .recover_instances(Uuid::new_v4().to_string(), 320_000)
        .await
        .expect("startup");
    assert!(recovered.is_empty());
    assert!(
        store
            .follower_targets()
            .await
            .expect("quarantine allows idle shutdown")
            .is_empty()
    );
    let failed = store
        .get_extension(owner(), id.clone())
        .await
        .expect("quarantined");
    assert_eq!(failed.desired_state, ExtensionDesiredState::Enabled);
    assert_eq!(
        failed.quarantine_state,
        ExtensionQuarantineState::Quarantined
    );
    assert!(
        store
            .project_templates_list(owner(), 20, None)
            .await
            .expect("withdrawn")
            .templates
            .is_empty()
    );
    assert!(
        store
            .list_repositories(owner(), None, 20)
            .await
            .expect("withdrawn")
            .repositories
            .is_empty()
    );
    assert_eq!(
        store
            .prepare_instance(owner(), id.clone(), epoch.clone(), 320_001)
            .await
            .expect_err("no start")
            .code(),
        Code::Quarantined
    );
    assert_eq!(
        store
            .set_desired(
                owner(),
                id.clone(),
                failed.revision,
                key("retry"),
                320_002,
                enable(&failed, resources(2))
            )
            .await
            .expect_err("requires manual recovery")
            .code(),
        Code::Quarantined
    );
    let mut restore = enable(&failed, resources(2)).expect("activation");
    restore.recover = true;
    let recovered = store
        .set_desired(
            owner(),
            id.clone(),
            failed.revision,
            key("retry"),
            320_003,
            Some(restore),
        )
        .await
        .expect("manual recovery");
    assert_eq!(recovered.quarantine_state, ExtensionQuarantineState::Clear);
    assert_eq!(
        store
            .list_repositories(owner(), None, 20)
            .await
            .expect("republished")
            .repositories
            .len(),
        1
    );
    let instance = store
        .prepare_instance(owner(), id.clone(), epoch.clone(), 320_004)
        .await
        .expect("restarted");
    let decision = store
        .record_instance_crash(instance, "backend_exited".into(), 320_005)
        .await
        .expect("new window");
    assert_eq!(decision.restart_delay_ms, Some(1_000));
    assert!(!decision.quarantined);
}

#[tokio::test]
async fn on_demand_start_and_disable_fence_stale_instance_and_restart() {
    let db = Database::new();
    let store = db.open();
    let mut package = evidence();
    package.backend.as_mut().expect("backend").mode = ExtensionRunMode::OnDemand;
    let mut install = draft(package);
    install.enable = true;
    let plan = store
        .create_install_plan(owner(), install, 1)
        .await
        .expect("on demand");
    let current = apply(&store, &plan, Default::default()).await;
    let id = current.extension_id.clone();
    let epoch = Uuid::new_v4().to_string();
    assert!(store.follower_targets().await.expect("idle").is_empty());
    let previous = store
        .prepare_instance(owner(), id.clone(), epoch, 10)
        .await
        .expect("start");
    store
        .mark_instance_running(previous.clone(), 11)
        .await
        .expect("running");
    let next_epoch = Uuid::new_v4().to_string();
    assert!(
        store
            .recover_instances(next_epoch.clone(), 12)
            .await
            .expect("no autostart")
            .is_empty()
    );
    let next = store
        .prepare_instance(owner(), id.clone(), next_epoch, 13)
        .await
        .expect("another instance");
    assert_eq!(
        store
            .record_instance_crash(previous, "stale".into(), 14)
            .await
            .expect_err("old instance")
            .code(),
        Code::InstanceStale
    );
    let disabled = store
        .set_desired(
            owner(),
            id.clone(),
            current.revision,
            key("disable"),
            15,
            None,
        )
        .await
        .expect("withdraw");
    assert_eq!(disabled.runtime_state, ExtensionRuntimeState::Stopping);
    assert_eq!(
        store
            .mark_instance_running(next, 16)
            .await
            .expect_err("late running after disable")
            .code(),
        Code::InstanceStale
    );
    store
        .mark_instance_stopped(id.clone(), 17)
        .await
        .expect("confirmed exit");
    assert_eq!(
        store
            .get_extension(owner(), id.clone())
            .await
            .expect("current")
            .runtime_state,
        ExtensionRuntimeState::Stopped
    );
    assert_eq!(
        store
            .set_desired(owner(), id, current.revision, key("disable"), 99, None)
            .await
            .expect("original receipt"),
        disabled
    );
}

#[tokio::test]
async fn invalid_install_terms_are_rejected_before_creating_a_plan() {
    let db = Database::new();
    let store = db.open();
    let mut package = evidence();
    package.installation_terms = Some(alcomd_application::ExtensionInstallationTerms {
        title: "".into(),
        text: "Terms".into(),
    });
    assert_eq!(
        store
            .create_install_plan(owner(), draft(package), 1)
            .await
            .expect_err("malformed terms")
            .code(),
        Code::ManifestInvalid
    );
}
