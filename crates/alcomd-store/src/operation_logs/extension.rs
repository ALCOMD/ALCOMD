//! Only a validated dispatch links a Core fact to an extension invocation.
//! Historical facts have no foreign key to the replaceable installation.
use super::{failure, insert};
use crate::StateStoreHandle;
use alcomd_application::{
    ExtensionActivityReport, ExtensionLogContext, ExtensionPresentation, LogExtension, LogOutcome,
    LogSource, OperationId, OperationLogEntry, PrincipalId, StoreError, ToolError, encode_hex,
    tool_request_fingerprint,
};
use rusqlite::{Connection, OptionalExtension, params};

pub(super) struct Association {
    pub parent: Option<String>,
    pub root: String,
    pub snapshot: LogExtension,
    pub call_id: Option<String>,
}

fn snapshot(
    id: &str,
    version: String,
    digest: &[u8],
    presentation: String,
) -> Result<LogExtension, StoreError> {
    let presentation: ExtensionPresentation =
        serde_json::from_str(&presentation).map_err(failure)?;
    Ok(LogExtension {
        extension_id: id.to_owned(),
        version,
        package_digest: encode_hex(digest),
        display_name: presentation.display_name,
        localized_names: presentation
            .localizations
            .into_iter()
            .filter_map(|(language, item)| Some((language, item.display_name?)))
            .collect(),
    })
}

fn dispatch(
    db: &Connection,
    context: &ExtensionLogContext,
    require_running: bool,
) -> Result<Option<Association>, StoreError> {
    let instance = &context.instance;
    let row = db.query_row(
        "SELECT c.call_id,c.version,json_extract(v.evidence_json,'$.presentation')
         FROM extension_entry_calls c JOIN extension_versions v
         ON v.extension_id=c.extension_id AND v.package_digest=c.package_digest AND v.version=c.version
         WHERE c.execution_id=?1 AND c.principal_id=?2 AND c.extension_id=?3
         AND c.package_digest=?4 AND c.instance_id=?5 AND (NOT ?6 OR c.state='running') LIMIT 1",
        params![context.execution_id, context.owner.as_str(), instance.extension_id,
            instance.package_digest, instance.instance_id, require_running],
        |row| Ok((row.get::<_,String>(0)?, row.get::<_, String>(1)?, row.get::<_, String>(2)?)),
    ).optional().map_err(failure)?;
    let Some((call_id, version, presentation)) = row else {
        return Ok(None);
    };
    Ok(Some(Association {
        parent: context.parent_execution_id.clone(),
        root: context
            .parent_execution_id
            .clone()
            .unwrap_or_else(|| context.execution_id.clone()),
        snapshot: snapshot(
            &instance.extension_id,
            version,
            &instance.package_digest,
            presentation,
        )?,
        call_id: Some(call_id),
    }))
}

pub(super) fn for_core_fact(
    db: &Connection,
    owner: &PrincipalId,
    entry: &OperationLogEntry,
    context: Option<&ExtensionLogContext>,
) -> Result<Option<Association>, StoreError> {
    // The original acceptance is authoritative, including during recovery or
    // cancellation by a different client. Never rebind an operation in progress.
    if let Some(operation) = &entry.operation_id {
        let accepted = db
            .query_row(
                "SELECT parent_execution_id,root_execution_id,extension_json,verified_call_id
             FROM operation_log_entries WHERE owner=?1 AND operation_id=?2 AND step='accepted'
             ORDER BY sequence LIMIT 1",
                params![owner.as_str(), operation],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get::<_, Option<String>>(2)?,
                        row.get(3)?,
                    ))
                },
            )
            .optional()
            .map_err(failure)?;
        if let Some((parent, root, encoded, call_id)) = accepted {
            return encoded
                .map(|json| {
                    Ok(Association {
                        parent,
                        root,
                        call_id,
                        snapshot: serde_json::from_str(&json).map_err(failure)?,
                    })
                })
                .transpose();
        }
    }
    if let Some(context) = context
        && let Some(mut linked) = dispatch(db, context, false)?
    {
        if entry.execution_id != context.execution_id {
            linked.parent = Some(context.execution_id.clone());
        }
        return Ok(Some(linked));
    }
    // Plan facts must describe the selected candidate, even before installation.
    if !entry.action.starts_with("extensions.") {
        return Ok(None);
    }
    let target = entry
        .target
        .as_ref()
        .and_then(|target| target.id.as_deref());
    let row = db.query_row(
        "SELECT extension_id, version, package_digest, json_extract(evidence_json,'$.presentation')
         FROM extension_plans WHERE plan_id=?1 AND owner_principal_id=?2
         UNION ALL
         SELECT e.extension_id,v.version,e.package_digest,json_extract(v.evidence_json,'$.presentation')
         FROM extensions e JOIN extension_versions v ON e.version_id=v.version_id
         WHERE e.extension_id=?3 LIMIT 1",
        params![entry.execution_id, owner.as_str(), target],
        |row| Ok((row.get::<_,String>(0)?, row.get(1)?, row.get::<_,Vec<u8>>(2)?, row.get(3)?)),
    ).optional().map_err(failure)?;
    row.map(|(id, version, digest, presentation)| {
        Ok(Association {
            parent: None,
            root: entry.execution_id.clone(),
            snapshot: snapshot(&id, version, &digest, presentation)?,
            call_id: None,
        })
    })
    .transpose()
}

fn active(db: &Connection, context: &ExtensionLogContext) -> Result<Association, ToolError> {
    let instance = &context.instance;
    let (version, presentation): (String, String) = db.query_row(
        "SELECT v.version, json_extract(v.evidence_json,'$.presentation')
         FROM extension_instances i JOIN extensions e ON i.extension_id=e.extension_id
         JOIN extension_versions v ON e.version_id=v.version_id
         WHERE i.extension_id=?1 AND i.instance_id=?2 AND i.daemon_epoch=?3
         AND i.package_digest=?4 AND e.package_digest=i.package_digest
         AND i.lifecycle_generation=?5 AND e.lifecycle_generation=i.lifecycle_generation
         AND i.runtime_state='running' AND e.desired_state='enabled' AND e.quarantine_state='clear'",
        params![instance.extension_id,instance.instance_id,instance.daemon_epoch,
            instance.package_digest,i64::try_from(instance.lifecycle_generation.get()).map_err(|_| ToolError::InvalidInput)?],
        |row| Ok((row.get(0)?,row.get(1)?)),
    ).optional().map_err(|_| ToolError::Unavailable)?.ok_or(ToolError::ProviderUnavailable)?;
    if let Some(association) = dispatch(db, context, true).map_err(|_| ToolError::Unavailable)? {
        return Ok(association);
    }
    // No dispatch is needed for autonomous activity. It cannot claim another
    // execution, even if the backend knows an ID from a previous invocation.
    let reserved: bool = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM extension_entry_calls WHERE execution_id=?1)",
            [&context.execution_id],
            |r| r.get(0),
        )
        .map_err(|_| ToolError::Unavailable)?;
    if reserved
        || context.parent_execution_id.is_some()
        || context.owner != PrincipalId::local_owner()
    {
        return Err(ToolError::PermissionDenied);
    }
    Ok(Association {
        parent: None,
        root: context.execution_id.clone(),
        snapshot: snapshot(
            &instance.extension_id,
            version,
            &instance.package_digest,
            presentation,
        )
        .map_err(|_| ToolError::Unavailable)?,
        call_id: None,
    })
}

pub(crate) fn task_call_id(
    db: &Connection,
    context: &ExtensionLogContext,
) -> Result<Option<String>, ToolError> {
    Ok(active(db, context)?.call_id)
}

pub(crate) fn task_accepted(
    db: &Connection,
    context: &ExtensionLogContext,
    operation: OperationId,
    now: u64,
) -> Result<Option<String>, ToolError> {
    let mut linked = active(db, context)?;
    let mut fact = entry(
        context,
        now,
        LogSource::CoreExecution,
        "extensions.invoke".into(),
        "accepted".into(),
        LogOutcome::Started,
        None,
    )?;
    linked.parent = Some(context.execution_id.clone());
    fact.execution_id = operation.to_string();
    fact.operation_id = Some(operation.to_string());
    insert(db, &context.owner, &fact, Some(&linked), None).map_err(|_| ToolError::Unavailable)?;
    Ok(linked.call_id)
}

pub(crate) fn task_finished(
    db: &Connection,
    owner: &PrincipalId,
    operation: OperationId,
    outcome: LogOutcome,
    now: u64,
) -> Result<(), ToolError> {
    // A detached task may complete after its parent returned or its instance
    // disappeared. Its original accepted row is the durable identity binding.
    let operation_id = operation.to_string();
    let actor = db.query_row(
        "SELECT actor FROM operation_log_entries WHERE owner=?1 AND operation_id=?2 AND step='accepted'",
        params![owner.as_str(), operation_id], |r| r.get(0),
    ).map_err(|_| ToolError::Unavailable)?;
    let (source, step) = match outcome {
        LogOutcome::Unknown => (LogSource::CoreObservation, "interrupted"),
        LogOutcome::Succeeded => (LogSource::ExtensionReport, "completed"),
        LogOutcome::Failed => (LogSource::ExtensionReport, "failed"),
        LogOutcome::Cancelled => (LogSource::ExtensionReport, "cancelled"),
        _ => return Err(ToolError::InvalidInput),
    };
    let fact = OperationLogEntry {
        sequence: 0,
        entry_id: OperationId::new().to_string(),
        execution_id: operation_id.clone(),
        parent_execution_id: None,
        principal_id: owner.as_str().to_owned(),
        source,
        actor,
        occurred_at_ms: now,
        action: "extensions.invoke".into(),
        step: step.into(),
        outcome,
        operation_id: Some(operation_id.clone()),
        target: None,
        extension: None,
        details: None,
    };
    let linked = for_core_fact(db, owner, &fact, None)
        .map_err(|_| ToolError::Unavailable)?
        .ok_or(ToolError::Unavailable)?;
    // ':' is outside the event IDs accepted from activity.report.
    let event = format!("task:{operation_id}");
    let fingerprint = tool_request_fingerprint(
        "extensions.invoke",
        &serde_json::json!({
            "operationId": operation_id, "outcome": outcome
        }),
    )?;
    let report =
        (source == LogSource::ExtensionReport).then_some((event.as_str(), fingerprint.as_str()));
    insert(db, owner, &fact, Some(&linked), report).map_err(|_| ToolError::Unavailable)
}

fn now_ms() -> Result<u64, ToolError> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| ToolError::Unavailable)?;
    u64::try_from(now.as_millis()).map_err(|_| ToolError::Unavailable)
}

fn entry(
    context: &ExtensionLogContext,
    occurred_at_ms: u64,
    source: LogSource,
    action: String,
    step: String,
    outcome: LogOutcome,
    details: Option<String>,
) -> Result<OperationLogEntry, ToolError> {
    if OperationId::parse(&context.execution_id).is_err()
        || context
            .parent_execution_id
            .as_deref()
            .is_some_and(|id| OperationId::parse(id).is_err())
    {
        return Err(ToolError::InvalidInput);
    }
    Ok(OperationLogEntry {
        sequence: 0,
        entry_id: OperationId::new().to_string(),
        execution_id: context.execution_id.clone(),
        parent_execution_id: context.parent_execution_id.clone(),
        principal_id: context.owner.as_str().to_owned(),
        actor: context.actor.clone(),
        occurred_at_ms,
        source,
        action,
        step,
        outcome,
        details,
        operation_id: None,
        target: None,
        extension: None,
    })
}

fn report_receipt(
    db: &Connection,
    context: &ExtensionLogContext,
    report: &ExtensionActivityReport,
    linked: &Association,
) -> Result<(String, Option<String>), ToolError> {
    let fingerprint = tool_request_fingerprint(
        "activity.report",
        &serde_json::json!({
            "owner": context.owner.as_str(), "callId": linked.call_id, "report": report
        }),
    )?;
    let saved: Option<(String, String)> = db
        .query_row(
            "SELECT report_fingerprint, execution_id FROM operation_log_entries WHERE extension_id=?1
         AND json_extract(extension_json,'$.packageDigest')=?2 AND report_event_id=?3",
            params![
                linked.snapshot.extension_id,
                linked.snapshot.package_digest,
                report.event_id
            ],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(|_| ToolError::Unavailable)?;
    if let Some((saved, execution_id)) = saved {
        return if saved == fingerprint {
            Ok((fingerprint, Some(execution_id)))
        } else {
            Err(ToolError::IdempotencyConflict)
        };
    }
    Ok((fingerprint, None))
}

pub(super) fn report_on(
    db: &mut Connection,
    context: &ExtensionLogContext,
    report: &ExtensionActivityReport,
    occurred_at_ms: u64,
) -> Result<(bool, String), ToolError> {
    if !report.valid(context) {
        return Err(ToolError::InvalidInput);
    }
    let tx = db.transaction().map_err(|_| ToolError::Unavailable)?;
    let linked = active(&tx, context)?;
    let (fingerprint, saved) = report_receipt(&tx, context, report, &linked)?;
    if let Some(execution_id) = saved {
        return Ok((false, execution_id));
    }
    let fact = entry(
        context,
        occurred_at_ms,
        LogSource::ExtensionReport,
        format!("extension.{}", report.action),
        report.step.clone(),
        report.outcome,
        report.details.clone(),
    )?;
    let saturated: bool = tx
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM operation_log_entries WHERE extension_id=?1
         AND source='extension_report' AND occurred_at_ms>?2 LIMIT 1 OFFSET 59)",
            params![
                linked.snapshot.extension_id,
                i64::try_from(fact.occurred_at_ms.saturating_sub(1000))
                    .map_err(|_| ToolError::Unavailable)?
            ],
            |row| row.get(0),
        )
        .map_err(|_| ToolError::Unavailable)?;
    if saturated {
        return Err(ToolError::ResourceLimit);
    }
    insert(
        &tx,
        &context.owner,
        &fact,
        Some(&linked),
        Some((&report.event_id, &fingerprint)),
    )
    .map_err(|_| ToolError::Unavailable)?;
    tx.commit().map_err(|_| ToolError::Unavailable)?;
    Ok((true, fact.execution_id))
}

impl StateStoreHandle {
    /// A terminal autonomous report can lose its acknowledgement. Only look
    /// up the original event here, never append to an inactive execution.
    pub async fn autonomous_activity_receipt(
        &self,
        context: ExtensionLogContext,
        report: ExtensionActivityReport,
    ) -> Result<Option<String>, ToolError> {
        if !report.valid(&context) || report.execution_id.is_none() {
            return Err(ToolError::InvalidInput);
        }
        self.request_worker(
            move |db| {
                let linked = active(db, &context)?;
                if linked.call_id.is_some() {
                    return Err(ToolError::PermissionDenied);
                }
                let (_, saved) = report_receipt(db, &context, &report, &linked)?;
                Ok(saved)
            },
            || ToolError::Unavailable,
        )
        .await
    }

    /// Returns whether a new row was written and its durable execution ID.
    /// Autonomous retries may arrive with a different provisional ID.
    pub async fn record_extension_activity(
        &self,
        context: ExtensionLogContext,
        report: ExtensionActivityReport,
    ) -> Result<(bool, String), ToolError> {
        self.request_worker(
            move |db| report_on(db, &context, &report, now_ms()?),
            || ToolError::Unavailable,
        )
        .await
    }

    /// The durable invocation remains verifiable after its process has exited.
    pub async fn record_extension_observation(
        &self,
        context: ExtensionLogContext,
        step: String,
        outcome: LogOutcome,
    ) -> Result<(), ToolError> {
        self.request_worker(
            move |db| {
                let tx = db.transaction().map_err(|_| ToolError::Unavailable)?;
                let linked = dispatch(&tx, &context, false)
                    .map_err(|_| ToolError::Unavailable)?
                    .ok_or(ToolError::PermissionDenied)?;
                let fact = entry(
                    &context,
                    now_ms()?,
                    LogSource::CoreObservation,
                    "extensions.invoke".to_owned(),
                    step,
                    outcome,
                    None,
                )?;
                insert(&tx, &context.owner, &fact, Some(&linked), None)
                    .map_err(|_| ToolError::Unavailable)?;
                tx.commit().map_err(|_| ToolError::Unavailable)
            },
            || ToolError::Unavailable,
        )
        .await
    }
}
