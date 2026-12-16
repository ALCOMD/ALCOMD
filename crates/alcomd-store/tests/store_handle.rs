use std::fs;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use alcomd_application::{StateCheckResult, StateStore, StoreErrorKind};
use alcomd_domain::{IdempotencyKey, OperationId, OperationState, PrincipalId, Revision};
use alcomd_store::{CURRENT_DATA_SCHEMA, StateStoreHandle, StoreOpenError};
use rusqlite::Connection;
use uuid::Uuid;

struct TestDirectory(PathBuf);

impl TestDirectory {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("alcomd-store-test-{}", Uuid::new_v4()));
        fs::create_dir(&path).expect("create test directory");
        Self(path)
    }

    fn database(&self) -> PathBuf {
        self.0.join("state.db")
    }
}

impl Drop for TestDirectory {
    fn drop(&mut self) {
        for _ in 0..20 {
            match fs::remove_dir_all(&self.0) {
                Ok(()) => return,
                Err(_) => thread::sleep(Duration::from_millis(10)),
            }
        }
        panic!("failed to remove isolated store directory");
    }
}

fn key(value: &str) -> IdempotencyKey {
    IdempotencyKey::parse(value).expect("valid idempotency key")
}

#[test]
fn initialized_store_schema_matches_the_version_used_by_daemon_handshakes() {
    let directory = TestDirectory::new();
    let store = StateStoreHandle::open(directory.database()).expect("initialize isolated store");
    let connection = Connection::open_with_flags(
        directory.database(),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .expect("inspect initialized store without changing it");
    let actual: u32 = connection
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .expect("read initialized schema version");
    assert_eq!(actual, CURRENT_DATA_SCHEMA);
    drop(connection);
    drop(store);
}

#[tokio::test]
async fn state_check_is_persistent_idempotent_and_evented() {
    let directory = TestDirectory::new();
    let store = StateStoreHandle::open(directory.database()).expect("open store");
    let owner = PrincipalId::local_owner();
    let accepted = store
        .create_state_check(owner.clone(), key("check-1"), 10)
        .await
        .expect("create state check");
    assert!(!accepted.replayed);
    assert!(accepted.schedule);
    let replay = store
        .create_state_check(owner.clone(), key("check-1"), 20)
        .await
        .expect("replay state check");
    assert_eq!(replay.operation_id, accepted.operation_id);
    assert!(replay.replayed);
    assert!(!replay.schedule);

    let running = store
        .begin_state_check(accepted.operation_id, 30)
        .await
        .expect("begin state check");
    assert_eq!(running.state, OperationState::Running);
    let result = StateCheckResult {
        integrity: store.check_integrity().await.expect("integrity check"),
        foreign_keys: store.check_foreign_keys().await.expect("foreign key check"),
    };
    let completed = store
        .finish_state_check(accepted.operation_id, result, 40)
        .await
        .expect("finish state check");
    assert_eq!(completed.state, OperationState::Succeeded);
    assert_eq!(completed.revision.get(), 3);

    let events = store
        .list_events(owner.clone(), 0, 100)
        .await
        .expect("list events");
    assert_eq!(events.events.len(), 3);
    assert_eq!(events.next_sequence, events.events[2].sequence);
    let empty = store
        .list_events(owner.clone(), events.next_sequence, 100)
        .await
        .expect("empty event page");
    assert!(empty.events.is_empty());
    assert_eq!(empty.next_sequence, events.next_sequence);

    let operations = store
        .list_operations(owner, None, 100, false)
        .await
        .expect("list operations");
    assert_eq!(operations.operations, [completed]);
}

#[tokio::test]
async fn queued_cancel_requires_revision_and_replays_saved_result() {
    let directory = TestDirectory::new();
    let store = StateStoreHandle::open(directory.database()).expect("open store");
    let owner = PrincipalId::local_owner();
    let accepted = store
        .create_state_check(owner.clone(), key("check-2"), 10)
        .await
        .expect("create state check");
    let (cancelled, replayed) = store
        .cancel_operation(
            owner.clone(),
            accepted.operation_id,
            Revision::INITIAL,
            key("cancel-1"),
            20,
        )
        .await
        .expect("cancel operation");
    assert_eq!(cancelled.state, OperationState::Cancelled);
    assert!(!replayed);
    let (saved, replayed) = store
        .cancel_operation(
            owner,
            accepted.operation_id,
            Revision::INITIAL,
            key("cancel-1"),
            30,
        )
        .await
        .expect("replay cancellation");
    assert_eq!(saved, cancelled);
    assert!(replayed);
    let conflict = store
        .cancel_operation(
            PrincipalId::local_owner(),
            accepted.operation_id,
            Revision::new(2).expect("revision two"),
            key("cancel-1"),
            40,
        )
        .await
        .expect_err("different fingerprint must conflict");
    assert_eq!(conflict.kind(), StoreErrorKind::IdempotencyConflict);
}

#[tokio::test]
async fn stale_revision_and_cancel_completion_races_have_stable_outcomes() {
    let directory = TestDirectory::new();
    let store = StateStoreHandle::open(directory.database()).expect("open store");
    let owner = PrincipalId::local_owner();
    let accepted = store
        .create_state_check(owner.clone(), key("race-check-1"), 10)
        .await
        .expect("create first operation");
    let stale = store
        .cancel_operation(
            owner.clone(),
            accepted.operation_id,
            Revision::new(2).expect("revision two"),
            key("stale-cancel"),
            20,
        )
        .await
        .expect_err("stale revision");
    assert_eq!(stale.kind(), StoreErrorKind::RevisionConflict);

    let _running = store
        .begin_state_check(accepted.operation_id, 30)
        .await
        .expect("begin first operation");
    let (cancelling, _) = store
        .cancel_operation(
            owner.clone(),
            accepted.operation_id,
            Revision::new(2).expect("running revision"),
            key("race-cancel-1"),
            40,
        )
        .await
        .expect("request first cancellation");
    assert_eq!(cancelling.state, OperationState::Cancelling);
    let succeeded = store
        .finish_state_check(
            accepted.operation_id,
            StateCheckResult {
                integrity: alcomd_application::CheckClassification::Ok,
                foreign_keys: alcomd_application::CheckClassification::Ok,
            },
            50,
        )
        .await
        .expect("completion wins race");
    assert_eq!(succeeded.state, OperationState::Succeeded);

    let second = store
        .create_state_check(owner.clone(), key("race-check-2"), 60)
        .await
        .expect("create second operation");
    let _ = store
        .begin_state_check(second.operation_id, 70)
        .await
        .expect("begin second operation");
    let _ = store
        .cancel_operation(
            owner,
            second.operation_id,
            Revision::new(2).expect("running revision"),
            key("race-cancel-2"),
            80,
        )
        .await
        .expect("request second cancellation");
    let cancelled = store
        .finish_cancelled(second.operation_id, 90)
        .await
        .expect("cancellation wins race");
    assert_eq!(cancelled.state, OperationState::Cancelled);
}

#[tokio::test]
async fn batch_restart_closes_unfinished_work_and_preserves_the_last_observation() {
    use alcomd_application::{BatchKind, BatchStore, Work, WorkUnit};
    let directory = TestDirectory::new();
    let database = directory.database();
    let owner = PrincipalId::local_owner();
    let (id, timestamp) = {
        let store = StateStoreHandle::open(database.clone()).expect("open store");
        let id = OperationId::new();
        store
            .start_batch(
                id,
                owner.clone(),
                BatchKind::ImportRepositories,
                Some("9".repeat(64)),
            )
            .await
            .expect("accept");
        let duplicate = store
            .start_batch(
                OperationId::new(),
                owner.clone(),
                BatchKind::ImportRepositories,
                Some("9".repeat(64)),
            )
            .await
            .expect_err("same active batch");
        assert_eq!(duplicate.kind(), StoreErrorKind::IdempotencyConflict);
        let actor = alcomd_application::AccessContext::local_mcp();
        let denied = store
            .start_batch(
                OperationId::new(),
                actor.principal().clone(),
                BatchKind::DiscoverEditors,
                None,
            )
            .await
            .expect_err("a principal alone is insufficient for a workflow");
        assert_eq!(denied.kind(), StoreErrorKind::PermissionDenied);
        let work = Work::new(0, 95);
        work.report(2, Some(4));
        work.flush(&store, id, WorkUnit::Steps).await;
        let task = store
            .get_operation(owner.clone(), id)
            .await
            .expect("read batch");
        assert_eq!(task.overall_percent(), Some(47));
        let events = store
            .list_events(owner.clone(), 0, 10)
            .await
            .expect("events");
        let created = events
            .events
            .iter()
            .find(|event| event.kind == "operation.created")
            .expect("acceptance");
        assert_eq!(created.aggregate_id, id.to_string());
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&created.payload_json).expect("payload"),
            serde_json::json!({"kind":"repositories.listImport.apply","state":"running","batchTag":"9".repeat(64)})
        );
        (id, task.updated_at_ms)
    };
    wait_until_unlocked(&database);
    let store = StateStoreHandle::open(database).expect("reopen");
    assert!(
        store
            .recover(timestamp + 1000)
            .await
            .expect("recover")
            .is_empty()
    );
    let task = store
        .get_operation(owner.clone(), id)
        .await
        .expect("read after recovery");
    assert_eq!(task.state, OperationState::Failed);
    assert_eq!(task.error_code.as_deref(), Some("batch_interrupted"));
    assert_eq!(task.overall_percent(), Some(47));
    assert_eq!(
        store
            .list_operations(owner, None, 5, true)
            .await
            .expect("tasks")
            .active_count,
        0
    );
}

#[tokio::test]
async fn running_operation_recovers_through_interrupted_and_recovering() {
    let directory = TestDirectory::new();
    let database = directory.database();
    let owner = PrincipalId::local_owner();
    let operation_id = {
        let store = StateStoreHandle::open(database.clone()).expect("open store");
        let accepted = store
            .create_state_check(owner.clone(), key("check-recover"), 10)
            .await
            .expect("create state check");
        let running = store
            .begin_state_check(accepted.operation_id, 20)
            .await
            .expect("begin state check");
        assert_eq!(running.revision.get(), 2);
        accepted.operation_id
    };
    wait_until_unlocked(&database);
    let store = StateStoreHandle::open(database.clone()).expect("reopen store");
    let scheduled = store.recover(30).await.expect("recover store");
    assert_eq!(scheduled, [operation_id]);
    let recovered = store
        .get_operation(owner, operation_id)
        .await
        .expect("recovered operation");
    assert_eq!(recovered.state, OperationState::Recovering);
    assert_eq!(recovered.revision.get(), 4);
    drop(store);
    wait_until_unlocked(&database);
    let store = StateStoreHandle::open(database).expect("reopen recovering store");
    assert_eq!(
        store.recover(40).await.expect("recover again"),
        [operation_id]
    );
    let recovered_again = store
        .get_operation(PrincipalId::local_owner(), operation_id)
        .await
        .expect("twice recovered operation");
    assert_eq!(recovered_again.state, OperationState::Recovering);
    assert_eq!(recovered_again.revision, recovered.revision);
    assert_eq!(recovered_again.updated_at_ms, recovered.updated_at_ms);
    let events = store
        .list_events(PrincipalId::local_owner(), 0, 100)
        .await
        .expect("recovery events");
    assert_eq!(
        events.events.len(),
        4,
        "four task changes, reopening remains quiet"
    );
}

#[tokio::test]
async fn queued_and_cancelling_recovery_follow_the_frozen_table() {
    let directory = TestDirectory::new();
    let database = directory.database();
    let owner = PrincipalId::local_owner();
    let (queued_id, cancelling_id) = {
        let store = StateStoreHandle::open(database.clone()).expect("open store");
        let queued = store
            .create_state_check(owner.clone(), key("queued-recovery"), 10)
            .await
            .expect("create queued operation");
        let cancelling = store
            .create_state_check(owner.clone(), key("cancelling-recovery"), 20)
            .await
            .expect("create cancelling operation");
        let _ = store
            .begin_state_check(cancelling.operation_id, 30)
            .await
            .expect("begin cancelling operation");
        let (cancelling_record, _) = store
            .cancel_operation(
                owner.clone(),
                cancelling.operation_id,
                Revision::new(2).expect("running revision"),
                key("recovery-cancel"),
                40,
            )
            .await
            .expect("request cancellation");
        assert_eq!(cancelling_record.state, OperationState::Cancelling);
        (queued.operation_id, cancelling.operation_id)
    };
    wait_until_unlocked(&database);

    let store = StateStoreHandle::open(database).expect("reopen store");
    let scheduled = store.recover(50).await.expect("recover operations");
    assert_eq!(scheduled, [queued_id, cancelling_id]);
    let queued = store
        .get_operation(owner.clone(), queued_id)
        .await
        .expect("queued operation");
    assert_eq!(queued.state, OperationState::Queued);
    assert_eq!(queued.revision, Revision::INITIAL);
    let cancelling = store
        .get_operation(owner, cancelling_id)
        .await
        .expect("cancelling operation");
    assert_eq!(cancelling.state, OperationState::Recovering);
    assert_eq!(cancelling.revision.get(), 5);
    assert!(cancelling.cancel_requested);
}

#[tokio::test]
async fn missing_recovery_journal_fails_operation_safely() {
    let directory = TestDirectory::new();
    let database = directory.database();
    let owner = PrincipalId::local_owner();
    let operation_id = {
        let store = StateStoreHandle::open(database.clone()).expect("open store");
        store
            .create_state_check(owner.clone(), key("check-corrupt-journal"), 10)
            .await
            .expect("create state check")
            .operation_id
    };
    wait_until_unlocked(&database);
    let connection = Connection::open(&database).expect("open database for fault injection");
    connection
        .execute(
            "DELETE FROM operation_journal WHERE operation_id=?1",
            [operation_id.to_string()],
        )
        .expect("remove recovery journal");
    drop(connection);

    let store = StateStoreHandle::open(database.clone()).expect("reopen store");
    let scheduled = store
        .recover(20)
        .await
        .expect("scan recoverable operations");
    assert!(scheduled.is_empty());
    let failed = store
        .get_operation(owner, operation_id)
        .await
        .expect("load safely failed operation");
    assert_eq!(failed.state, OperationState::Failed);
    assert_eq!(failed.revision.get(), 2);
    assert_eq!(failed.error_code.as_deref(), Some("internal_error"));
    assert!(failed.diagnostic_id.is_some());
}

#[tokio::test]
async fn generic_state_check_recovery_does_not_claim_backup_create() {
    let directory = TestDirectory::new();
    let database = directory.database();
    {
        let store = StateStoreHandle::open(database.clone()).expect("initialize v6 store");
        drop(store);
    }
    wait_until_unlocked(&database);
    let operation_id = "00000000-0000-4000-8000-000000000731";
    let connection = Connection::open(&database).expect("open database for Backup fixture");
    connection
        .execute(
            "INSERT INTO operations (
                operation_id, kind, state, revision, owner_principal_id, request_json,
                cancel_requested, created_at_ms, updated_at_ms
             ) VALUES (?1, 'backups.create', 'queued', 1, 'builtin:local-owner',
                       '{}', 0, 1, 1)",
            [operation_id],
        )
        .expect("insert Backup Create operation");
    drop(connection);

    let store = StateStoreHandle::open(database).expect("reopen store");
    assert!(
        store
            .recover(20)
            .await
            .expect("run generic recovery")
            .is_empty()
    );
    let operation = store
        .get_operation(
            PrincipalId::local_owner(),
            OperationId::parse(operation_id).expect("operation ID"),
        )
        .await
        .expect("load untouched Backup operation");
    assert_eq!(operation.state, OperationState::Queued);
    assert_eq!(operation.revision, Revision::INITIAL);
}

#[tokio::test]
async fn principal_scopes_operations_events_and_idempotency() {
    let directory = TestDirectory::new();
    let store = StateStoreHandle::open(directory.database()).expect("open store");
    let owner_a = PrincipalId::parse("synthetic:a").expect("Principal A");
    let owner_b = PrincipalId::parse("synthetic:b").expect("Principal B");
    let first = store
        .create_state_check(owner_a.clone(), key("shared-key"), 10)
        .await
        .expect("create for A");
    let second = store
        .create_state_check(owner_b.clone(), key("shared-key"), 20)
        .await
        .expect("create for B");
    assert_ne!(first.operation_id, second.operation_id);
    assert!(
        store
            .get_operation(owner_b.clone(), first.operation_id)
            .await
            .is_err()
    );
    let events = store
        .list_events(owner_b, 0, 100)
        .await
        .expect("events for B");
    assert_eq!(events.events.len(), 1);
    assert_eq!(
        events.events[0].aggregate_id,
        second.operation_id.to_string()
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn one_hundred_concurrent_commands_commit_without_duplicates() {
    let directory = TestDirectory::new();
    let store = StateStoreHandle::open(directory.database()).expect("open store");
    let mut tasks = tokio::task::JoinSet::new();
    for index in 0..100_u64 {
        let store = store.clone();
        tasks.spawn(async move {
            store
                .create_state_check(
                    PrincipalId::local_owner(),
                    IdempotencyKey::parse(format!("concurrent-{index}")).expect("key"),
                    1_000 + index,
                )
                .await
                .expect("create concurrent operation")
                .operation_id
        });
    }
    let mut identifiers = std::collections::HashSet::new();
    while let Some(result) = tasks.join_next().await {
        assert!(identifiers.insert(result.expect("join command")));
    }
    assert_eq!(identifiers.len(), 100);
    let page = store
        .list_operations(PrincipalId::local_owner(), None, 100, false)
        .await
        .expect("list concurrent operations");
    assert_eq!(page.operations.len(), 100);
}

#[test]
fn newer_schema_is_rejected_before_migration_or_pragma_changes() {
    let directory = TestDirectory::new();
    let database = directory.database();
    let future_schema = alcomd_store::CURRENT_DATA_SCHEMA + 1;
    let connection = Connection::open(&database).expect("create newer database");
    connection
        .execute_batch("CREATE TABLE sentinel(value TEXT);")
        .expect("create future schema");
    connection
        .pragma_update(None, "user_version", future_schema)
        .expect("set future schema version");
    drop(connection);
    let error = StateStoreHandle::open(database.clone()).expect_err("reject future schema");
    assert!(matches!(
        error,
        StoreOpenError::UnsupportedDataSchema {
            found,
            supported
        } if found == future_schema && supported == alcomd_store::CURRENT_DATA_SCHEMA
    ));
    let connection = Connection::open(database).expect("reopen future database");
    let version: i64 = connection
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .expect("read version");
    let sentinel: i64 = connection
        .query_row(
            "SELECT count(*) FROM sqlite_schema WHERE type='table' AND name='sentinel'",
            [],
            |row| row.get(0),
        )
        .expect("read sentinel");
    assert_eq!(version, i64::from(future_schema));
    assert_eq!(sentinel, 1);
}

#[test]
fn malformed_database_fails_closed_without_exposing_sqlite_details() {
    let directory = TestDirectory::new();
    fs::write(directory.database(), b"not a sqlite database").expect("write malformed database");
    let error = StateStoreHandle::open(directory.database()).expect_err("reject malformed store");
    assert!(matches!(error, StoreOpenError::Unavailable));
    assert_eq!(error.to_string(), "state store initialization failed");
}

fn wait_until_unlocked(database: &Path) {
    for _ in 0..50 {
        if Connection::open(database)
            .and_then(|connection| connection.execute_batch("PRAGMA journal_mode=WAL;"))
            .is_ok()
        {
            return;
        }
        thread::sleep(Duration::from_millis(10));
    }
    panic!("store worker did not release database");
}

#[tokio::test]
async fn waits_preserve_progress_and_inventory_reports_counts_before_a_total() {
    use alcomd_application::{FilesystemPhase, Work, WorkUnit, WorkWait, await_resource};
    let directory = TestDirectory::new();
    let owner = PrincipalId::local_owner();
    let store = StateStoreHandle::open(directory.database()).expect("store");
    let id = store
        .create_state_check(owner.clone(), key("wait"), 1)
        .await
        .expect("create")
        .operation_id;
    let running = store.begin_state_check(id, 2).await.expect("running");
    assert_eq!(running.overall_percent(), Some(0));
    let scan = Work::new(0, 0);
    scan.advance(123);
    let observe = |reason| {
        let store = store.clone();
        let owner = owner.clone();
        async move {
            tokio::time::timeout(std::time::Duration::from_secs(5), async {
                loop {
                    let read = store.get_operation(owner.clone(), id).await.expect("read");
                    if read
                        .measurement
                        .as_ref()
                        .is_some_and(|m| m.waiting == Some(reason))
                    {
                        return read;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
                }
            })
            .await
            .expect("wait state")
        }
    };
    let mut counting = scan
        .track_inventory(&store, id, observe(WorkWait::FileInventory))
        .await;
    counting.kind = "projects.copy".into();
    counting.progress_phase = Some(FilesystemPhase::Accepted);
    assert_eq!(counting.overall_percent(), None);
    let sample = counting.measurement.expect("count");
    assert_eq!(
        (sample.unit, sample.completed, sample.total),
        (WorkUnit::Files, 123, None)
    );
    let work = Work::new(0, 100);
    work.report(42, Some(100));
    work.flush(&store, id, WorkUnit::Bytes).await;
    let waiting = await_resource(&store, id, observe(WorkWait::ResourceLock)).await;
    assert_eq!(waiting.overall_percent(), Some(42));
    let resumed = store.get_operation(owner, id).await.expect("resumed");
    assert_eq!(resumed.overall_percent(), Some(42));
    assert_eq!(resumed.revision, running.revision);
    assert!(resumed.progress_revision > waiting.progress_revision);
    assert_eq!(resumed.measurement.expect("sample").waiting, None);
}

#[tokio::test]
async fn measurements_are_durable_evented_and_do_not_invalidate_cancel() {
    use alcomd_application::{Measurement, ProgressStore, WorkUnit};
    let directory = TestDirectory::new();
    let owner = PrincipalId::local_owner();
    let store = StateStoreHandle::open(directory.database()).expect("store");
    let id = store
        .create_state_check(owner.clone(), key("measured"), 1)
        .await
        .expect("create")
        .operation_id;
    let running = store.begin_state_check(id, 2).await.expect("running");
    let sample = Measurement {
        waiting: None,
        percent: 42,
        unit: WorkUnit::Bytes,
        completed: 42,
        total: Some(100),
        activity: None,
        items: Vec::new(),
        children: Vec::new(),
    };
    for _ in 0..2 {
        store
            .record_progress(id, sample.clone())
            .await
            .expect("sample");
    }
    let events = store
        .list_events(owner.clone(), 0, 100)
        .await
        .expect("events")
        .events;
    assert_eq!(
        events
            .iter()
            .filter(|event| event.kind == "operation.progress")
            .count(),
        1
    );
    assert_eq!(
        events.last().expect("progress event").aggregate_revision,
        running.revision
    );
    drop(store);
    let store = StateStoreHandle::open(directory.database()).expect("reopen");
    let read = store.get_operation(owner.clone(), id).await.expect("get");
    assert_eq!(read.progress_revision, 1);
    assert_eq!(read.measurement, Some(sample.clone()));
    assert_eq!(read.overall_percent(), Some(42));
    assert_eq!(read.revision, running.revision);
    store
        .cancel_operation(
            owner.clone(),
            id,
            running.revision,
            key("cancel-measured"),
            3,
        )
        .await
        .expect("cancel using original revision");
    store.finish_cancelled(id, 4).await.expect("cancelled");
    store
        .record_progress(
            id,
            Measurement {
                percent: 88,
                ..sample
            },
        )
        .await
        .expect("late update");
    let terminal = store
        .get_operation(owner, id)
        .await
        .expect("query terminal");
    assert_eq!(terminal.state, OperationState::Cancelled);
    assert_eq!(terminal.overall_percent(), Some(42));
    assert_eq!(terminal.progress_revision, 1);
}

#[tokio::test]
async fn large_item_snapshots_are_private_and_do_not_overflow_cancellation_receipts() {
    use alcomd_application::{Work, WorkStage, WorkUnit};
    let directory = TestDirectory::new();
    let owner = PrincipalId::local_owner();
    let store = StateStoreHandle::open(directory.database()).expect("store");
    let id = store
        .create_state_check(owner.clone(), key("large-progress"), 1)
        .await
        .expect("create")
        .operation_id;
    let running = store.begin_state_check(id, 2).await.expect("running");

    let root = Work::new(5, 90);
    let jobs = root.packages((0..1024).map(|index| format!("com.example.package-{index}")));
    jobs[0].package_stage(WorkStage::Downloading);
    jobs[0].report(1, Some(1000));
    root.track(&store, id, WorkUnit::Packages, async {}).await;
    let summary = store
        .get_operation(owner.clone(), id)
        .await
        .expect("summary");
    let counts = summary.measurement.as_ref().expect("counts");
    assert!(counts.items.is_empty());
    assert_eq!(counts.activity.expect("activity").downloading, 1);
    assert_eq!(counts.total, Some(1024));
    jobs[0].advance(1);
    root.track(&store, id, WorkUnit::Packages, async {}).await;
    let detailed = store
        .get_operation_with_items(owner.clone(), id)
        .await
        .expect("details");
    assert_eq!(detailed.overall_percent(), summary.overall_percent());
    assert_eq!(
        detailed.progress_revision,
        summary.progress_revision + 1,
        "a byte change below one percent is still observable"
    );
    let items = detailed.measurement.expect("items").items;
    assert_eq!(items.len(), 1024);
    assert_eq!(items[0].completed, 2);
    assert!(serde_json::to_vec(&items).expect("serialize items").len() > 65_536);
    let other = PrincipalId::parse("synthetic:other").expect("other caller");
    assert!(store.get_operation_with_items(other, id).await.is_err());
    let (cancel, replayed) = store
        .cancel_operation(owner.clone(), id, running.revision, key("cancel-large"), 3)
        .await
        .expect("bounded cancel");
    assert!(!replayed);
    assert!(
        cancel
            .measurement
            .as_ref()
            .expect("cancel summary")
            .items
            .is_empty()
    );
    store.finish_cancelled(id, 4).await.expect("finish");
    let (saved, replayed) = store
        .cancel_operation(owner.clone(), id, running.revision, key("cancel-large"), 5)
        .await
        .expect("replay");
    assert!(replayed);
    assert_eq!(saved, cancel);
    assert_eq!(
        store
            .get_operation_with_items(owner, id)
            .await
            .expect("terminal details")
            .measurement
            .expect("measurement")
            .items,
        items
    );
}
