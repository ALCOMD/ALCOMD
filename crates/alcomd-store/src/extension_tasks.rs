//! An extension task is a durable, caller-owned Operation. The executable may
//! report its own outcome, but cannot change a Core operation or another task.
use super::{StateStoreHandle, operation_logs, sqlite};
use alcomd_application::{
    ExtensionInstance, ExtensionLogContext, ExtensionProgress, LogOutcome, OperationId,
    OperationRecord, PrincipalId, Revision, StoreError, ToolError as E, encode_hex,
    tool_request_fingerprint,
};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde_json::{Value, json};

const MAX_ACTIVE: usize = 64;
const KIND: &str = "extensions.invoke";

fn unavailable<T>(_: T) -> E {
    E::Unavailable
}

fn number(value: u64) -> Result<i64, E> {
    i64::try_from(value).map_err(|_| E::InvalidInput)
}

fn binding(instance: &ExtensionInstance) -> Value {
    json!({
        "extensionId":instance.extension_id,
        "packageDigest":encode_hex(&instance.package_digest),
        "generation":instance.lifecycle_generation.get(),
        "daemonEpoch":instance.daemon_epoch
    })
}

fn validate_task_id(task: &str) -> Result<(), E> {
    if !(1..=64).contains(&task.len())
        || !task
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    {
        return Err(E::InvalidInput);
    }
    Ok(())
}

fn operation(row: &rusqlite::Row<'_>) -> rusqlite::Result<(OperationId, PrincipalId)> {
    let id =
        OperationId::parse(&row.get::<_, String>(0)?).map_err(|_| rusqlite::Error::InvalidQuery)?;
    let owner =
        PrincipalId::parse(row.get::<_, String>(1)?).map_err(|_| rusqlite::Error::InvalidQuery)?;
    Ok((id, owner))
}

fn active_tasks(db: &Connection, instance: &ExtensionInstance) -> Result<Vec<(String, bool)>, E> {
    let mut statement = db
        .prepare(
            "SELECT json_extract(request_json,'$.taskId'),cancel_requested FROM operations
         WHERE kind='extensions.invoke' AND json_extract(request_json,'$.instanceId')=?1
         AND json_extract(request_json,'$.binding')=?2 AND state IN ('running','cancelling')
         ORDER BY created_at_ms,operation_id",
        )
        .map_err(unavailable)?;
    statement
        .query_map(
            params![instance.instance_id, binding(instance).to_string()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(unavailable)?
        .collect::<Result<_, _>>()
        .map_err(unavailable)
}

fn start(
    db: &mut Connection,
    context: &ExtensionLogContext,
    task: &str,
    now: u64,
) -> Result<String, E> {
    validate_task_id(task)?;
    let tx = db.transaction().map_err(unavailable)?;
    let instance = &context.instance;
    let owner = &context.owner;
    let request = json!({
        "instanceId":instance.instance_id, "binding":binding(instance),
        "taskId":task, "executionId":context.execution_id
    });
    let encoded_request = request.to_string();
    let existing = tx
        .query_row(
            "SELECT o.operation_id, a.verified_call_id,
                 o.owner_principal_id=?3 AND json_extract(o.request_json,'$.binding')=?4
                 AND o.state IN ('running','cancelling')
             FROM operations o JOIN operation_log_entries a
                 ON a.operation_id=o.operation_id AND a.owner=o.owner_principal_id AND a.step='accepted'
             WHERE o.kind='extensions.invoke' AND json_extract(o.request_json,'$.instanceId')=?1
                 AND json_extract(o.request_json,'$.taskId')=?2",
            params![instance.instance_id, task, owner.as_str(), binding(instance).to_string()],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, Option<String>>(1)?,
                    r.get::<_, bool>(2)?,
                ))
            },
        )
        .optional()
        .map_err(unavailable)?;
    if let Some((id, call_id, reusable)) = existing {
        // An autonomous retry has a fresh provisional execution ID. Match the
        // durable origin instead, and never revive a completed task.
        if !reusable || call_id != operation_logs::task_call_id(&tx, context)? {
            return Err(E::IdempotencyConflict);
        }
        return Ok(id);
    }
    if active_tasks(&tx, instance)?.len() >= MAX_ACTIVE {
        return Err(E::ResourceLimit);
    }
    let id = OperationId::new();
    let timestamp = number(now)?;
    tx.execute(
        "INSERT INTO operations(operation_id,kind,state,revision,owner_principal_id,
         request_json,created_at_ms,updated_at_ms,started_at_ms)
         VALUES (?1,'extensions.invoke','running',1,?2,?3,?4,?4,?4)",
        params![id.to_string(), owner.as_str(), encoded_request, timestamp],
    )
    .map_err(unavailable)?;
    if let Some(call_id) = operation_logs::task_accepted(&tx, context, id, now)? {
        // Reserve a distinct namespace from the backend's ordinary step IDs.
        tx.execute(
            "INSERT INTO extension_entry_steps(call_id,step_id,principal_id,method,
                idempotency_key,request_fingerprint,operation_id,receipt_json)
             VALUES (?1,?2,?3,'extensions.invoke',?4,?5,?4,?6)",
            params![
                call_id,
                format!("task:{task}"),
                owner.as_str(),
                id.to_string(),
                tool_request_fingerprint(KIND, &request)?,
                json!({"operationId":id.to_string()}).to_string()
            ],
        )
        .map_err(unavailable)?;
        super::m8_tools::check_step_limit(&tx, &call_id)?;
    }
    sqlite::insert_event(
        &tx,
        owner,
        id,
        Revision::INITIAL,
        "operation.created",
        r#"{"state":"running","kind":"extensions.invoke"}"#,
        timestamp,
    )
    .map_err(unavailable)?;
    tx.commit().map_err(unavailable)?;
    Ok(id.to_string())
}

fn transition(
    tx: &Transaction<'_>,
    op: &OperationRecord,
    outcome: LogOutcome,
    progress: Option<ExtensionProgress>,
    now: u64,
) -> Result<(), E> {
    let (state, error, event) = match outcome {
        LogOutcome::Started if progress.is_some() => (
            if op.cancel_requested {
                "cancelling"
            } else {
                "running"
            },
            None,
            "operation.progress",
        ),
        LogOutcome::Succeeded => ("succeeded", None, "operation.completed"),
        LogOutcome::Cancelled => ("cancelled", None, "operation.completed"),
        LogOutcome::Failed => (
            "failed",
            Some("extension_task_failed"),
            "operation.completed",
        ),
        LogOutcome::Unknown => ("failed", Some("write_outcome_unknown"), "operation.failed"),
        _ => return Err(E::InvalidInput),
    };
    let interrupted = outcome == LogOutcome::Unknown;
    let source = if interrupted {
        "core_observation"
    } else {
        "extension_report"
    };
    let mut result = json!({"source":source,"outcome":outcome});
    let sample = progress
        .map(|p| p.measure(op.measurement.as_ref()))
        .transpose()?;
    if let Some(sample) = &sample
        && sample.total.is_some()
    {
        result["progress"] = json!(sample.percent);
    }
    let encoded = result.to_string();
    if op.result_json.as_deref() == Some(encoded.as_str())
        && (sample.is_none() || sample == op.measurement)
    {
        return Ok(());
    }
    if op.state.is_terminal() {
        return Err(E::RevisionConflict);
    }
    let timestamp = number(now)?;
    let id = op.operation_id;
    let mut revision = if outcome == LogOutcome::Started {
        op.revision
    } else {
        op.revision.checked_next().ok_or(E::Unavailable)?
    };
    if let Some(sample) = sample {
        let children = (!sample.children.is_empty())
            .then(|| serde_json::to_string(&sample.children))
            .transpose()
            .map_err(unavailable)?;
        tx.execute("UPDATE operations SET progress_revision=progress_revision+1,progress_json=?1,progress_items_json=?3 WHERE operation_id=?2",
            params![serde_json::to_string(&sample).map_err(unavailable)?, id.to_string(), children]).map_err(unavailable)?;
    }
    if interrupted {
        // Interrupted is a nonterminal recovery state. An external task cannot
        // be restarted automatically; release the idle blocker in the same tx.
        tx.execute(
            "UPDATE operations SET state='interrupted',revision=?1,updated_at_ms=?2,progress_json=NULL,progress_items_json=NULL WHERE operation_id=?3",
            params![number(revision.get())?,timestamp,id.to_string()],
        ).map_err(unavailable)?;
        sqlite::insert_event(
            tx,
            &op.owner,
            id,
            revision,
            "operation.interrupted",
            r#"{"state":"interrupted","source":"core_observation","outcome":"unknown"}"#,
            timestamp,
        )
        .map_err(unavailable)?;
        revision = revision.checked_next().ok_or(E::Unavailable)?;
    }
    let completed = (outcome != LogOutcome::Started).then_some(timestamp);
    tx.execute(
        "UPDATE operations SET state=?1,revision=?2,result_json=?3,error_code=?4,
         updated_at_ms=?5,completed_at_ms=?6 WHERE operation_id=?7",
        params![
            state,
            number(revision.get())?,
            encoded,
            error,
            timestamp,
            completed,
            id.to_string()
        ],
    )
    .map_err(unavailable)?;
    result["state"] = json!(state);
    sqlite::insert_event(
        tx,
        &op.owner,
        id,
        revision,
        event,
        &result.to_string(),
        timestamp,
    )
    .map_err(unavailable)?;
    if completed.is_some() {
        operation_logs::task_finished(tx, &op.owner, id, outcome, now)?;
    }
    Ok(())
}

fn update(
    db: &mut Connection,
    instance: &ExtensionInstance,
    task: &str,
    outcome: LogOutcome,
    progress: Option<ExtensionProgress>,
    now: u64,
) -> Result<bool, E> {
    validate_task_id(task)?;
    if matches!(outcome, LogOutcome::Waiting | LogOutcome::Unknown) {
        return Err(E::InvalidInput);
    }
    let tx = db.transaction().map_err(unavailable)?;
    // The invocation may already have returned. The exact process, generation,
    // package and task must still match; no caller can submit an operation ID.
    let (id,owner)=tx.query_row(
        "SELECT operation_id,owner_principal_id FROM operations
         WHERE kind='extensions.invoke' AND json_extract(request_json,'$.instanceId')=?1
           AND json_extract(request_json,'$.taskId')=?2 AND json_extract(request_json,'$.binding')=?3
           AND EXISTS (SELECT 1 FROM extension_instances WHERE instance_id=?1
               AND extension_id=?4 AND package_digest=?5 AND daemon_epoch=?6 AND lifecycle_generation=?7)",
        params![instance.instance_id,task,binding(instance).to_string(),instance.extension_id,
            instance.package_digest,instance.daemon_epoch,number(instance.lifecycle_generation.get())?],
        operation
    ).optional().map_err(unavailable)?.ok_or(E::ProviderUnavailable)?;
    let op = sqlite::read_task_details(&tx, &owner, id).map_err(unavailable)?;
    transition(&tx, &op, outcome, progress, now)?;
    tx.commit().map_err(unavailable)?;
    Ok(op.cancel_requested)
}

fn interrupt(db: &mut Connection, instance: Option<&ExtensionInstance>, now: u64) -> Result<(), E> {
    let tx = db.transaction().map_err(unavailable)?;
    let interrupted = {
        let mut query=tx.prepare(
            "SELECT operation_id,owner_principal_id FROM operations WHERE kind='extensions.invoke'
             AND state NOT IN ('succeeded','failed','cancelled')
             AND (?1 IS NULL OR (json_extract(request_json,'$.instanceId')=?1
                  AND json_extract(request_json,'$.binding')=?2))
             ORDER BY created_at_ms,operation_id"
        ).map_err(unavailable)?;
        query
            .query_map(
                params![
                    instance.map(|i| i.instance_id.as_str()),
                    instance.map(|i| binding(i).to_string())
                ],
                operation,
            )
            .map_err(unavailable)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(unavailable)?
    };
    for (id, owner) in interrupted {
        let op = sqlite::load_owned_operation(&tx, &owner, id).map_err(unavailable)?;
        transition(&tx, &op, LogOutcome::Unknown, None, now)?;
    }
    tx.commit().map_err(unavailable)
}

pub(super) fn recover(db: &mut Connection, now: u64) -> Result<(), StoreError> {
    interrupt(db, None, now).map_err(|_| sqlite::unavailable())
}

impl StateStoreHandle {
    pub async fn extension_task_start(
        &self,
        context: ExtensionLogContext,
        task_id: String,
        now_ms: u64,
    ) -> Result<String, E> {
        self.request_worker(
            move |db| start(db, &context, &task_id, now_ms),
            || E::Unavailable,
        )
        .await
    }
    pub async fn extension_task_update(
        &self,
        instance: ExtensionInstance,
        task_id: String,
        outcome: LogOutcome,
        progress: Option<ExtensionProgress>,
        now_ms: u64,
    ) -> Result<bool, E> {
        self.request_worker(
            move |db| update(db, &instance, &task_id, outcome, progress, now_ms),
            || E::Unavailable,
        )
        .await
    }
    pub async fn extension_tasks(
        &self,
        instance: ExtensionInstance,
    ) -> Result<Vec<(String, bool)>, E> {
        self.request_worker(move |db| active_tasks(db, &instance), || E::Unavailable)
            .await
    }
    pub async fn extension_tasks_interrupt(
        &self,
        instance: ExtensionInstance,
        now_ms: u64,
    ) -> Result<(), E> {
        self.request_worker(
            move |db| interrupt(db, Some(&instance), now_ms),
            || E::Unavailable,
        )
        .await
    }
    pub async fn has_unfinished_non_extension_tasks(&self) -> Result<bool, E> {
        self.request_worker(
            |db| {
                db.query_row(
                    "SELECT EXISTS(SELECT 1 FROM operations WHERE kind<>'extensions.invoke'
             AND state NOT IN ('succeeded','failed','cancelled'))",
                    [],
                    |r| r.get(0),
                )
                .map_err(unavailable)
            },
            || E::Unavailable,
        )
        .await
    }
}
