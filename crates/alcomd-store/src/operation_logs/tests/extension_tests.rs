use super::*;
use alcomd_application::{
    ExtensionActivityReport, ExtensionInstance, ExtensionLogContext, ExtensionProgress, LogFilter,
    Revision, ToolError, WorkCount, with_extension_log_caller,
};

const EXTENSION: &str = "dev.example.import";

async fn install(store: &StateStoreHandle) -> (ExtensionLogContext, ExtensionLogContext) {
    store.request_worker(|db| {
        let key = || OperationId::new().to_string();
        let version = key();
        let data = key();
        let instance = ExtensionInstance {
            extension_id: EXTENSION.into(),
            instance_id: key(),
            daemon_epoch: key(),
            lifecycle_generation: Revision::INITIAL,
            package_digest: [7u8; 32],
        };
        let evidence = serde_json::json!({
            "extensionId": EXTENSION, "version":"1.0.0",
            "presentation": {"displayName":"Asset import", "localizations":{"zh-CN":{"displayName":"导入素材"}}}
        });
        db.execute("INSERT INTO extension_versions VALUES (?1,?2,'1.0.0',?3,?3,'test',?4,1)",
            params![version,EXTENSION,instance.package_digest,evidence.to_string()]).map_err(failure)?;
        db.execute("INSERT INTO extension_data_directories VALUES (?1,?2,NULL,1,1)",
            params![data,EXTENSION]).map_err(failure)?;
        db.execute("INSERT INTO extensions VALUES (NULL,?1,?2,?3,?4,?5,'enabled','clear',1,1,1,1)",
            params![EXTENSION,version,instance.package_digest,data,PrincipalId::LOCAL_OWNER]).map_err(failure)?;
        db.execute("INSERT INTO extension_instances VALUES (?1,?2,1,?3,?4,'running',1,1)",
            params![EXTENSION,instance.instance_id,instance.package_digest,instance.daemon_epoch]).map_err(failure)?;
        let call = |owner: PrincipalId, actor:&str, kind:&str| {
            let execution_id = key();
            db.execute(
                "INSERT INTO extension_entry_calls (call_id, execution_id, principal_id, entry_kind, entry_name,
                 idempotency_key, request_fingerprint, extension_id, package_digest, version, instance_id, state,
                 created_at_ms, updated_at_ms) VALUES (?1,?2,?3,?4,'import',?1,?5,?6,?7,'1.0.0',?8,'running',1,1)",
                params![key(),execution_id,owner.as_str(),kind,"a".repeat(64),EXTENSION,instance.package_digest,instance.instance_id],
            ).map_err(failure)?;
            Ok::<_,StoreError>(ExtensionLogContext {
                instance: instance.clone(), owner, actor: actor.to_owned(), execution_id, parent_execution_id: None,
            })
        };
        Ok((call(PrincipalId::local_owner(),"GUI","page")?,
            call(PrincipalId::parse("mcp:local").expect("MCP owner"),"MCP · private client","mcp")?))
    },crate::sqlite::unavailable).await.expect("install and dispatch")
}

fn report(event: &str) -> ExtensionActivityReport {
    ExtensionActivityReport {
        event_id: event.into(),
        action: "parse".into(),
        step: "read_assets".into(),
        outcome: LogOutcome::Succeeded,
        details: Some("Parsed 126 items".into()),
        execution_id: None,
    }
}

#[tokio::test]
async fn extension_counts_allow_late_totals_without_inventing_percentages() {
    use alcomd_application::WorkUnit;
    let directory = crate::events_tests::Directory::new();
    let store = StateStoreHandle::open(directory.database()).expect("store");
    let (mut context, _) = install(&store).await;
    context.execution_id = OperationId::new().to_string();
    let task = store
        .extension_task_start(context.clone(), "scan".into(), 2)
        .await
        .expect("registered");
    let id = OperationId::parse(&task).expect("id");
    let report = |completed, total| {
        store.extension_task_update(
            context.instance.clone(),
            "scan".into(),
            LogOutcome::Started,
            Some(ExtensionProgress::Direct(WorkCount {
                completed,
                total,
                unit: WorkUnit::Files,
            })),
            3,
        )
    };
    for count in [0, 120] {
        report(count, None).await.expect("count");
        let running = store
            .get_operation(context.owner.clone(), id)
            .await
            .expect("task");
        assert_eq!(running.overall_percent(), None);
        let sample = running.measurement.expect("measurement");
        assert_eq!((sample.completed, sample.total), (count, None));
        let result: serde_json::Value =
            serde_json::from_str(&running.result_json.expect("result")).expect("json");
        assert!(result.get("progress").is_none());
    }
    assert_eq!(report(119, None).await, Err(ToolError::RevisionConflict));
    assert_eq!(report(120, Some(100)).await, Err(ToolError::InvalidInput));
    report(120, Some(300)).await.expect("late total");
    assert_eq!(report(121, None).await, Err(ToolError::RevisionConflict));
    assert_eq!(
        store
            .get_operation(context.owner, id)
            .await
            .expect("task")
            .overall_percent(),
        Some(40)
    );
}

#[tokio::test]
async fn extension_task_child_updates_are_atomic_bounded_and_visible_on_demand() {
    use alcomd_application::WorkUnit;
    let directory = crate::events_tests::Directory::new();
    let store = StateStoreHandle::open(directory.database()).expect("store");
    let (mut context, _) = install(&store).await;
    context.execution_id = OperationId::new().to_string();
    let task = store
        .extension_task_start(context.clone(), "group".into(), 2)
        .await
        .expect("registered");
    let id = OperationId::parse(&task).expect("id");
    let send = |p| {
        store.extension_task_update(
            context.instance.clone(),
            "group".into(),
            LogOutcome::Started,
            Some(p),
            3,
        )
    };
    let register = |id, weight| ExtensionProgress::Register {
        id,
        title: format!("child {id}"),
        weight,
    };
    let report = |id, completed| ExtensionProgress::Report {
        id,
        work: WorkCount {
            completed,
            total: Some(1000),
            unit: WorkUnit::Files,
        },
    };
    assert_eq!(send(register(1, 0)).await, Err(ToolError::InvalidInput));
    assert_eq!(send(register(65, 1)).await, Err(ToolError::InvalidInput));
    for title in [
        "   ",
        "stage\n2",
        "path/to/input",
        "Bearer example",
        &"a".repeat(129),
    ] {
        assert_eq!(
            send(ExtensionProgress::Register {
                id: 1,
                title: title.to_owned(),
                weight: 1
            })
            .await,
            Err(ToolError::InvalidInput)
        );
    }
    assert_eq!(send(report(1, 1)).await, Err(ToolError::InvalidInput));
    assert_eq!(send(register(1, 3)).await, Ok(false));
    assert_eq!(send(register(2, 1)).await, Ok(false));
    assert_eq!(send(register(2, 1)).await, Ok(false));
    assert_eq!(
        send(ExtensionProgress::Direct(WorkCount::percent(20))).await,
        Err(ToolError::RevisionConflict)
    );
    let updates = tokio::join!(send(report(1, 500)), send(report(2, 1000)));
    assert_eq!(updates, (Ok(false), Ok(false)));
    assert_eq!(send(report(1, 501)).await, Ok(false));
    assert_eq!(send(report(1, 500)).await, Err(ToolError::RevisionConflict));
    assert_eq!(send(report(1, 1001)).await, Err(ToolError::InvalidInput));
    for (total, unit, error) in [
        (999, WorkUnit::Files, ToolError::RevisionConflict),
        (1000, WorkUnit::Steps, ToolError::RevisionConflict),
        (1 << 53, WorkUnit::Files, ToolError::InvalidInput),
        (0, WorkUnit::Files, ToolError::InvalidInput),
    ] {
        assert_eq!(
            send(ExtensionProgress::Report {
                id: 1,
                work: WorkCount {
                    completed: 501,
                    total: Some(total),
                    unit
                }
            })
            .await,
            Err(error)
        );
    }
    assert_eq!(send(register(3, 9)).await, Err(ToolError::RevisionConflict));
    let summary = store
        .get_operation(context.owner.clone(), id)
        .await
        .expect("summary");
    assert_eq!(summary.overall_percent(), Some(62));
    assert_eq!(summary.progress_revision, 5);
    assert!(summary.measurement.expect("counts").children.is_empty());
    let details = store
        .get_operation_with_items(context.owner.clone(), id)
        .await
        .expect("children");
    let measurement = details.measurement.expect("sample");
    assert_eq!((measurement.completed, measurement.total), (1, Some(2)));
    assert_eq!(measurement.children[0].work.expect("count").completed, 501);
    store
        .extension_tasks_interrupt(context.instance, 6)
        .await
        .expect("stop");
    let lost = store
        .get_operation_with_items(context.owner, id)
        .await
        .expect("unknown");
    assert_eq!(lost.overall_percent(), None);
    assert!(lost.measurement.is_none());
}

#[tokio::test]
async fn extension_task_owns_its_receipt_and_completion_after_cancel_is_a_report() {
    use alcomd_application::{IdempotencyKey, OperationState};
    let directory = crate::events_tests::Directory::new();
    let store = StateStoreHandle::open(directory.database()).expect("isolated store");
    let (gui, mcp) = install(&store).await;
    let task = store
        .extension_task_start(mcp.clone(), "parse".into(), 2)
        .await
        .expect("track");
    assert_eq!(
        store
            .extension_task_start(mcp.clone(), "parse".into(), 3)
            .await,
        Ok(task.clone())
    );
    assert_eq!(
        store
            .extension_task_start(gui.clone(), "parse".into(), 3)
            .await,
        Err(ToolError::IdempotencyConflict)
    );
    let id = OperationId::parse(&task).expect("operation id");
    assert!(store.get_operation(gui.owner, id).await.is_err());
    assert!(store.has_unfinished_operations().await.expect("running"));
    assert!(
        !store
            .has_unfinished_non_extension_tasks()
            .await
            .expect("maintenance may notify backend")
    );
    let parent = mcp.execution_id.clone();
    let recorded=store.request_worker(move|db|{
        db.execute("UPDATE extension_entry_calls SET state='finished' WHERE execution_id=?1",[&parent]).map_err(failure)?;
        db.query_row("SELECT s.operation_id FROM extension_entry_steps s JOIN extension_entry_calls c
             ON c.call_id=s.call_id WHERE c.execution_id=?1 AND s.principal_id=c.principal_id",[parent],
             |row|row.get::<_,String>(0)).map_err(failure)
    },crate::sqlite::unavailable).await.expect("atomic child receipt");
    assert_eq!(recorded, task);
    let mut foreign = mcp.instance.clone();
    foreign.daemon_epoch = OperationId::new().to_string();
    assert_eq!(
        store
            .extension_task_update(foreign, "parse".into(), LogOutcome::Succeeded, None, 4)
            .await,
        Err(ToolError::ProviderUnavailable)
    );
    let update = |outcome, percent: Option<u8>, now| {
        store.extension_task_update(
            mcp.instance.clone(),
            "parse".into(),
            outcome,
            percent.map(|p| ExtensionProgress::Direct(WorkCount::percent(p))),
            now,
        )
    };
    assert_eq!(
        update(LogOutcome::Started, Some(101), 4).await,
        Err(ToolError::InvalidInput)
    );
    assert_eq!(update(LogOutcome::Started, Some(40), 5).await, Ok(false));
    assert_eq!(
        update(LogOutcome::Started, Some(20), 6).await,
        Err(ToolError::RevisionConflict)
    );
    let running = store
        .get_operation(mcp.owner.clone(), id)
        .await
        .expect("task");
    assert_eq!(running.kind, "extensions.invoke");
    assert_eq!(running.progress_revision, 1);
    assert_eq!(running.overall_percent(), Some(40));
    let progress: serde_json::Value =
        serde_json::from_str(&running.result_json.expect("progress")).expect("bounded report");
    assert_eq!(progress["progress"], 40);
    assert_eq!(progress["source"], "extension_report");
    let (pending, _) = store
        .cancel_operation(
            mcp.owner.clone(),
            id,
            running.revision,
            IdempotencyKey::parse("stop-task").expect("key"),
            7,
        )
        .await
        .expect("cancel");
    assert_eq!(pending.state, OperationState::Cancelling);
    assert_eq!(
        store.extension_tasks(mcp.instance.clone()).await,
        Ok(vec![("parse".into(), true)])
    );
    assert_eq!(update(LogOutcome::Succeeded, Some(100), 8).await, Ok(true));
    assert_eq!(update(LogOutcome::Succeeded, Some(100), 9).await, Ok(true));
    assert_eq!(
        update(LogOutcome::Cancelled, None, 10).await,
        Err(ToolError::RevisionConflict)
    );
    let complete = store
        .get_operation(mcp.owner.clone(), id)
        .await
        .expect("task");
    assert_eq!(complete.state, OperationState::Succeeded);
    assert_eq!(complete.overall_percent(), Some(100));
    assert_eq!(complete.completed_at_ms, Some(8));
    assert!(!store.has_unfinished_operations().await.expect("no blocker"));
    let page = logs(
        &store,
        &mcp.owner,
        LogFilter {
            related_execution_id: Some(mcp.execution_id),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(page.entries.len(), 3);
    assert!(
        page.entries
            .iter()
            .any(|row| row.step == "request_cancel" && row.source == LogSource::CoreExecution)
    );
    assert!(page.entries.iter().any(
        |row| row.outcome == LogOutcome::Succeeded && row.source == LogSource::ExtensionReport
    ));
}

#[tokio::test]
async fn extension_task_receipt_limit_is_shared_with_core_steps_and_retries() {
    let directory = crate::events_tests::Directory::new();
    let store = StateStoreHandle::open(directory.database()).expect("isolated store");
    let (gui, _) = install(&store).await;
    let execution = gui.execution_id.clone();
    let call_id: String = store
        .request_worker(
            move |db| {
                db.query_row(
                    "SELECT call_id FROM extension_entry_calls WHERE execution_id=?1",
                    [execution],
                    |row| row.get(0),
                )
                .map_err(failure)
            },
            crate::sqlite::unavailable,
        )
        .await
        .expect("active dispatch");
    let step = |index| crate::EntryStep {
        call_id: call_id.clone(),
        instance_id: gui.instance.instance_id.clone(),
        principal: gui.owner.clone(),
        step_id: format!("step-{index}"),
        method: "state.check".into(),
        request_fingerprint: "a".repeat(64),
    };
    for index in 1..=255 {
        store.entry_step(step(index)).await.expect("reserved");
    }
    let start = |name: &str| store.extension_task_start(gui.clone(), name.into(), 2);
    let task = start("last").await.expect("slot 256");
    assert_eq!(start("last").await, Ok(task));
    store.entry_step(step(1)).await.expect("step replay");
    assert_eq!(
        store.entry_step(step(256)).await,
        Err(ToolError::ResourceLimit)
    );
    assert_eq!(start("overflow").await, Err(ToolError::ResourceLimit));
    assert_eq!(
        store.extension_tasks(gui.instance).await,
        Ok(vec![("last".into(), false)])
    );
    assert_eq!(
        logs(&store, &gui.owner, LogFilter::default())
            .await
            .entries
            .len(),
        1
    );
}

#[tokio::test]
async fn extension_task_retry_matches_only_its_running_origin() {
    use alcomd_application::OperationState;
    let directory = crate::events_tests::Directory::new();
    let store = StateStoreHandle::open(directory.database()).expect("isolated store");
    let (gui, _) = install(&store).await;
    for (name, outcome, state, code) in [
        (
            "failed",
            LogOutcome::Failed,
            OperationState::Failed,
            Some("extension_task_failed"),
        ),
        (
            "stopped",
            LogOutcome::Cancelled,
            OperationState::Cancelled,
            None,
        ),
    ] {
        let mut background = gui.clone();
        background.execution_id = OperationId::new().to_string();
        let task = store
            .extension_task_start(background.clone(), name.into(), 2)
            .await
            .expect("autonomous task");
        background.execution_id = OperationId::new().to_string();
        assert_eq!(
            store
                .extension_task_start(background.clone(), name.into(), 3)
                .await,
            Ok(task.clone())
        );
        assert_eq!(
            store
                .extension_task_start(gui.clone(), name.into(), 3)
                .await,
            Err(ToolError::IdempotencyConflict)
        );
        assert_eq!(
            store
                .extension_task_update(gui.instance.clone(), name.into(), outcome, None, 4)
                .await,
            Ok(false)
        );
        let op = store
            .get_operation(gui.owner.clone(), OperationId::parse(&task).expect("id"))
            .await
            .expect("terminal");
        assert_eq!(op.state, state);
        assert_eq!(op.error_code.as_deref(), code);
        assert_eq!(
            store.extension_task_start(background, name.into(), 5).await,
            Err(ToolError::IdempotencyConflict)
        );
    }
}

#[tokio::test]
async fn extension_task_exit_and_restart_preserve_unknown_outcome_without_replay() {
    use alcomd_application::{IdempotencyKey, OperationState};
    for restart in [false, true] {
        let directory = crate::events_tests::Directory::new();
        let mut store = StateStoreHandle::open(directory.database()).expect("isolated store");
        let (mut context, _) = install(&store).await;
        context.execution_id = OperationId::new().to_string();
        let task = store
            .extension_task_start(context.clone(), "background".into(), 2)
            .await
            .expect("autonomous");
        let id = OperationId::parse(&task).expect("operation id");
        store
            .extension_task_update(
                context.instance.clone(),
                "background".into(),
                LogOutcome::Started,
                Some(ExtensionProgress::Direct(WorkCount::percent(100))),
                3,
            )
            .await
            .expect("backend reports full work before confirming its outcome");
        let running = store
            .get_operation(context.owner.clone(), id)
            .await
            .expect("running");
        assert_eq!(running.overall_percent(), Some(99));
        if restart {
            drop(store);
            store = StateStoreHandle::open(directory.database()).expect("reopen");
            assert!(store.recover(10).await.expect("startup").is_empty());
        } else {
            store
                .extension_tasks_interrupt(context.instance.clone(), 10)
                .await
                .expect("backend exit");
        }
        store
            .extension_tasks_interrupt(context.instance.clone(), 11)
            .await
            .expect("idempotent exit");
        let op = store
            .get_operation(context.owner.clone(), id)
            .await
            .expect("receipt");
        assert_eq!(op.state, OperationState::Failed);
        assert_eq!(op.error_code.as_deref(), Some("write_outcome_unknown"));
        assert_eq!(op.overall_percent(), None);
        assert!(op.measurement.is_none());
        assert_eq!(op.completed_at_ms, Some(10));
        assert!(
            store
                .extension_tasks(context.instance)
                .await
                .expect("empty")
                .is_empty()
        );
        let history = logs(
            &store,
            &context.owner,
            LogFilter {
                related_execution_id: Some(context.execution_id),
                ..Default::default()
            },
        )
        .await;
        assert_eq!(history.entries.len(), 2);
        assert!(history.entries.iter().any(|e|e.source==LogSource::CoreObservation&&e.outcome==LogOutcome::Unknown));
        store
            .create_state_check(
                context.owner,
                IdempotencyKey::parse("unrelated").expect("key"),
                12,
            )
            .await
            .expect("other operation");
        assert!(
            store
                .has_unfinished_non_extension_tasks()
                .await
                .expect("maintenance blocker")
        );
    }
}

async fn logs(
    store: &StateStoreHandle,
    owner: &PrincipalId,
    filter: LogFilter,
) -> OperationLogPage {
    store
        .read_operation_logs(
            owner.clone(),
            OperationLogQuery {
                limit: 200,
                filter,
                ..Default::default()
            },
        )
        .await
        .expect("read verified projection")
}

#[tokio::test]
async fn a_burst_limits_only_new_reports_and_completed_calls_cannot_append() {
    use super::super::extension::report_on;
    let directory = crate::events_tests::Directory::new();
    let store = StateStoreHandle::open(directory.database()).expect("isolated store");
    let (gui, mcp) = install(&store).await;
    let expired = gui.clone();
    store
        .request_worker(
            move |db| {
                for n in 0..60 {
                    assert_eq!(
                        report_on(db, &gui, &report(&format!("event-{n}")), 1000),
                        Ok((true, gui.execution_id.clone()))
                    );
                }
                assert_eq!(
                    report_on(db, &gui, &report("event-0"), 1999),
                    Ok((false, gui.execution_id.clone()))
                );
                assert_eq!(
                    report_on(db, &mcp, &report("other-client"), 1999),
                    Err(ToolError::ResourceLimit)
                );
                assert_eq!(
                    report_on(db, &mcp, &report("other-client"), 2000),
                    Ok((true, mcp.execution_id.clone()))
                );
                db.execute(
                    "UPDATE extension_entry_calls SET state='finished' WHERE execution_id=?1",
                    [gui.execution_id],
                )
                .map_err(failure)?;
                Ok(())
            },
            crate::sqlite::unavailable,
        )
        .await
        .expect("log burst with a controlled clock");
    assert_eq!(
        store
            .record_extension_activity(expired.clone(), report("late"))
            .await,
        Err(ToolError::PermissionDenied)
    );
    store
        .record_extension_observation(expired, "completed".into(), LogOutcome::Succeeded)
        .await
        .expect("Core can still document the actual outcome");
}

#[tokio::test]
async fn autonomous_start_replay_returns_the_saved_execution_and_can_finish_it() {
    let directory = crate::events_tests::Directory::new();
    let store = StateStoreHandle::open(directory.database()).expect("isolated store");
    let (mut background, _) = install(&store).await;
    let original = OperationId::new().to_string();
    background.execution_id.clone_from(&original);
    let start = ExtensionActivityReport {
        outcome: LogOutcome::Started,
        details: None,
        ..report("started")
    };
    assert_eq!(
        store
            .record_extension_activity(background.clone(), start.clone())
            .await,
        Ok((true, original.clone()))
    );
    background.execution_id = OperationId::new().to_string();
    let (accepted, execution_id) = store
        .record_extension_activity(background.clone(), start)
        .await
        .expect("retry after a lost response");
    assert!(!accepted);
    assert_eq!(execution_id, original);
    assert_ne!(execution_id, background.execution_id);
    background.execution_id.clone_from(&execution_id);
    let finish = ExtensionActivityReport {
        execution_id: Some(execution_id),
        ..report("finished")
    };
    assert_eq!(
        store
            .record_extension_activity(background.clone(), finish.clone())
            .await,
        Ok((true, original.clone()))
    );
    assert_eq!(
        store
            .autonomous_activity_receipt(background.clone(), finish.clone())
            .await,
        Ok(Some(original.clone()))
    );
    let mut changed = finish.clone();
    changed.outcome = LogOutcome::Failed;
    assert_eq!(
        store
            .autonomous_activity_receipt(background.clone(), changed)
            .await,
        Err(ToolError::IdempotencyConflict)
    );
    let mut fresh = finish;
    fresh.event_id = "new_event".into();
    assert_eq!(
        store
            .autonomous_activity_receipt(background.clone(), fresh)
            .await,
        Ok(None)
    );
    let page = logs(&store, &background.owner, LogFilter::default()).await;
    assert_eq!(page.entries.len(), 2);
    assert!(page.entries.iter().all(|e| e.execution_id == original));
}

#[tokio::test]
async fn simultaneous_reports_verify_instance_and_never_imply_business_success() {
    let directory = crate::events_tests::Directory::new();
    let store = StateStoreHandle::open(directory.database()).expect("isolated store");
    let (gui, mcp) = install(&store).await;
    let (first, second) = tokio::join!(
        store.record_extension_activity(gui.clone(), report("gui")),
        store.record_extension_activity(mcp.clone(), report("mcp")),
    );
    assert_eq!(first, Ok((true, gui.execution_id.clone())));
    assert_eq!(second, Ok((true, mcp.execution_id.clone())));
    assert_eq!(
        store
            .record_extension_activity(gui.clone(), report("gui"))
            .await,
        Ok((false, gui.execution_id.clone()))
    );
    assert_eq!(
        store
            .record_extension_activity(mcp.clone(), report("gui"))
            .await,
        Err(ToolError::IdempotencyConflict)
    );
    let mut changed = report("gui");
    changed.outcome = LogOutcome::Failed;
    assert_eq!(
        store.record_extension_activity(gui.clone(), changed).await,
        Err(ToolError::IdempotencyConflict)
    );
    let mut forged = serde_json::to_value(report("x")).expect("encode");
    forged["source"] = "core_execution".into();
    assert!(serde_json::from_value::<ExtensionActivityReport>(forged).is_err());
    for invalid in [
        ExtensionActivityReport {
            action: "projects.register".into(),
            ..report("invalid")
        },
        ExtensionActivityReport {
            details: Some("Authorization: Bearer private".into()),
            ..report("invalid")
        },
        ExtensionActivityReport {
            details: Some("x".repeat(513)),
            ..report("invalid")
        },
        ExtensionActivityReport {
            execution_id: Some(gui.execution_id.clone()),
            ..report("invalid")
        },
    ] {
        assert_eq!(
            store.record_extension_activity(mcp.clone(), invalid).await,
            Err(ToolError::InvalidInput)
        );
    }
    let mut impostor = gui.clone();
    impostor.execution_id.clone_from(&mcp.execution_id);
    assert_eq!(
        store
            .record_extension_activity(impostor, report("forged"))
            .await,
        Err(ToolError::PermissionDenied)
    );
    let mut background = gui.clone();
    background.execution_id = OperationId::new().to_string();
    assert_eq!(
        store
            .record_extension_activity(background.clone(), report("background"))
            .await,
        Ok((true, background.execution_id.clone()))
    );
    let page = logs(&store, &mcp.owner, LogFilter::default()).await;
    assert_eq!(page.entries.len(), 1);
    assert_eq!(page.entries[0].execution_id, mcp.execution_id);
    assert_eq!(page.entries[0].source, LogSource::ExtensionReport);
    assert_eq!(page.entries[0].actor, mcp.actor);
    assert_eq!(page.entries[0].details.as_deref(), Some("Parsed 126 items"));
    store
        .request_worker(
            |db| {
                db.execute("DELETE FROM extensions WHERE extension_id=?1", [EXTENSION])
                    .map_err(failure)?;
                Ok(())
            },
            crate::sqlite::unavailable,
        )
        .await
        .expect("uninstall");
    assert_eq!(
        store
            .record_extension_activity(gui.clone(), report("lost"))
            .await,
        Err(ToolError::ProviderUnavailable)
    );
    store
        .record_extension_observation(gui.clone(), "interrupted".into(), LogOutcome::Unknown)
        .await
        .expect("late observation");
    let page = logs(
        &store,
        &gui.owner,
        LogFilter {
            source: Some(LogSource::CoreObservation),
            outcome: Some(LogOutcome::Unknown),
            search: Some("导入素材".into()),
            extension_id: Some(EXTENSION.into()),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(page.entries.len(), 1);
    assert_eq!(page.entries[0].execution_id, gui.execution_id);
    assert_eq!(
        page.entries[0]
            .extension
            .as_ref()
            .expect("snapshot")
            .display_name,
        "Asset import"
    );
    assert!(
        logs(
            &store,
            &mcp.owner,
            LogFilter {
                related_execution_id: Some(gui.execution_id),
                ..Default::default()
            }
        )
        .await
        .entries
        .is_empty()
    );
}

#[tokio::test]
async fn related_history_pages_only_verified_public_mcp_facts_and_hides_restricted_search_terms() {
    let directory = crate::events_tests::Directory::new();
    let store = StateStoreHandle::open(directory.database()).expect("isolated store");
    let (gui, mcp) = install(&store).await;
    let access = AccessContext::new(mcp.owner.clone(), [Permission::OperationsRead])
        .with_actor(mcp.actor.clone());
    store
        .record_extension_observation(mcp.clone(), "dispatched".into(), LogOutcome::Started)
        .await
        .expect("started");
    store
        .record_extension_activity(mcp.clone(), report("from-mcp"))
        .await
        .expect("reported");
    let hidden = || fact("private actor", Some("private payload".into()));
    store
        .append_operation_logs(mcp.owner.clone(), vec![hidden()])
        .await
        .expect("unrelated");
    let mut entries = vec![hidden()];
    entries.extend((0..530).map(|_| OperationLogEntry {
        step: "completed".into(),
        outcome: LogOutcome::Succeeded,
        operation_id: Some(OperationId::new().to_string()),
        ..hidden()
    }));
    let child = entries[17].execution_id.clone();
    with_extension_log_caller(
        store.clone(),
        &access,
        &mcp,
        store.append_operation_logs(mcp.owner.clone(), entries),
    )
    .await
    .expect("verified child steps");
    store
        .record_extension_observation(gui.clone(), "returned".into(), LogOutcome::Succeeded)
        .await
        .expect("other call");
    for restricted in [
        "private",
        "inspect_project",
        "Parsed 126",
        "read_assets",
        "manifest.json",
    ] {
        let denied = logs(
            &store,
            &gui.owner,
            LogFilter {
                search: Some(restricted.into()),
                ..Default::default()
            },
        )
        .await;
        assert!(denied.entries.is_empty());
        assert_eq!(denied.actors, ["GUI", "MCP"]);
    }
    let hits = logs(
        &store,
        &gui.owner,
        LogFilter {
            search: Some(child.clone()),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(hits.entries.len(), 1);
    let mut cursor = None;
    let mut count = 0;
    loop {
        let page = store
            .read_operation_logs(
                gui.owner.clone(),
                OperationLogQuery {
                    filter: LogFilter {
                        related_execution_id: Some(child.clone()),
                        ..Default::default()
                    },
                    before_sequence: cursor,
                    limit: 100,
                    ..Default::default()
                },
            )
            .await
            .expect("related page");
        assert_eq!(page.actors, ["MCP"]);
        for item in page.entries {
            assert_eq!(item.principal_id, "mcp:local");
            assert!(item.operation_id.is_none() && item.target.is_none() && item.details.is_none());
            if item.source == LogSource::CoreExecution {
                assert_eq!(
                    item.parent_execution_id.as_deref(),
                    Some(mcp.execution_id.as_str())
                );
            } else {
                assert_eq!(item.execution_id, mcp.execution_id);
            }
            count += 1;
        }
        if !page.has_more {
            break;
        }
        cursor = page.next_sequence;
    }
    assert_eq!(count, 532);
}

#[tokio::test]
async fn cancelled_admission_interrupts_only_the_new_reservation() {
    use crate::{EntryRequest, EntryStart};
    use alcomd_application::{ExtensionEntryKind, IdempotencyKey};
    let directory = crate::events_tests::Directory::new();
    let store = StateStoreHandle::open(directory.database()).expect("isolated store");
    let (gui, _) = install(&store).await;
    let request = EntryRequest {
        principal: gui.owner.clone(),
        extension_id: EXTENSION.into(),
        kind: ExtensionEntryKind::Cli,
        name: "import".into(),
        key: IdempotencyKey::parse("two-steps").expect("key"),
        fingerprint: "f".repeat(64),
        package_digest: gui.instance.package_digest,
        generation: gui.instance.lifecycle_generation.get(),
    };

    // Let the worker commit but never poll the response. The same cancellation
    // on a replay must leave the actual dispatch owner's reservation intact.
    for replay in [false, true] {
        let mut request = request.clone();
        if replay {
            request.key = IdempotencyKey::parse("original").expect("key");
            assert!(matches!(
                store.entry_begin(request.clone(), 2).await,
                Ok(EntryStart::Dispatch { .. })
            ));
        }
        {
            let (release, resume) = std::sync::mpsc::channel();
            let blocker = store.request_worker(
                move |_| resume.recv().map_err(|_| ToolError::Unavailable),
                || ToolError::Unavailable,
            );
            let mut blocker = std::pin::pin!(blocker);
            let mut admission = std::pin::pin!(store.entry_begin(request.clone(), 3));
            std::future::poll_fn(|cx| {
                assert!(blocker.as_mut().poll(cx).is_pending());
                assert!(admission.as_mut().poll(cx).is_pending());
                std::task::Poll::Ready(())
            })
            .await;
            release.send(()).expect("release writer");
            blocker.await.expect("writer released");
            store
                .request_worker(|_| Ok(()), || ToolError::Unavailable)
                .await
                .expect("writer barrier");
        }
        tokio::task::yield_now().await;
        let EntryStart::Receipt(result) = store.entry_begin(request, 4).await.expect("retry")
        else {
            panic!("duplicate dispatch");
        };
        assert_eq!(
            result.error,
            Some(if replay {
                ToolError::InProgress
            } else {
                ToolError::WriteOutcomeUnknown
            })
        );
    }
}

#[tokio::test]
async fn interrupted_entry_recovers_only_accepted_children_in_dispatch_order() {
    use crate::{EntryRequest, EntryStart, EntryStep};
    use alcomd_application::{ExtensionEntryKind, IdempotencyKey};
    for accepted in [1, 2] {
        let directory = crate::events_tests::Directory::new();
        let store = StateStoreHandle::open(directory.database()).expect("isolated store");
        let (gui, _) = install(&store).await;
        let request = EntryRequest {
            principal: gui.owner.clone(),
            extension_id: EXTENSION.into(),
            kind: ExtensionEntryKind::Cli,
            name: "import".into(),
            key: IdempotencyKey::parse("two-steps").expect("key"),
            fingerprint: "f".repeat(64),
            package_digest: gui.instance.package_digest,
            generation: gui.instance.lifecycle_generation.get(),
        };
        let EntryStart::Dispatch {
            call_id,
            execution_id,
        } = store.entry_begin(request.clone(), 2).await.expect("new")
        else {
            panic!("unexpected receipt")
        };
        store
            .entry_bind(call_id.clone(), gui.instance.clone())
            .await
            .expect("bind");
        let mut receipts = Vec::new();
        for index in 0..2 {
            let key = store
                .entry_step(EntryStep {
                    call_id: call_id.clone(),
                    instance_id: gui.instance.instance_id.clone(),
                    principal: gui.owner.clone(),
                    step_id: format!("check-{index}"),
                    method: "state.check".into(),
                    request_fingerprint: "a".repeat(64),
                })
                .await
                .expect("reserve step");
            if index < accepted {
                let op = store
                    .create_state_check(
                        gui.owner.clone(),
                        IdempotencyKey::parse(key).expect("delegated key"),
                        3,
                    )
                    .await
                    .expect("accept");
                receipts.push(op.operation_id.to_string());
            }
        }
        // Lose the backend before entry_finish, without discarding either
        // State1 transaction. The recovery path has no running provider.
        store
            .tool_recover_startup()
            .await
            .expect("startup recovery");
        for _ in 0..2 {
            let EntryStart::Receipt(receipt) =
                store.entry_begin(request.clone(), 4).await.expect("saved")
            else {
                panic!("recovery must not dispatch")
            };
            assert_eq!(receipt.execution_id, execution_id);
            assert!(receipt.replayed);
            assert_eq!(receipt.error, Some(ToolError::WriteOutcomeUnknown));
            assert_eq!(receipt.operation_ids, receipts);
        }
        let stale = store
            .entry_step(EntryStep {
                call_id,
                instance_id: gui.instance.instance_id,
                principal: gui.owner,
                step_id: "late".into(),
                method: "state.check".into(),
                request_fingerprint: "a".repeat(64),
            })
            .await;
        assert_eq!(stale, Err(ToolError::RevisionConflict));
    }
}
