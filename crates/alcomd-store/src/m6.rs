//! Durable installation decisions, package snapshots, and managed instance state.
use super::{StateStoreHandle, m6_resources};
use alcomd_application::DirectExtensionRequest;
use alcomd_application::{
    ExtensionApplyOutcome, ExtensionCrashDecision, ExtensionCursor, ExtensionDataChoice,
    ExtensionDataDisposition, ExtensionDesiredState, ExtensionEnableEvidence,
    ExtensionFilesystemJournalEntry, ExtensionInstallPlanDraft, ExtensionInstallationSource,
    ExtensionInstance, ExtensionJournalPhase, ExtensionPackageEvidence, ExtensionPage,
    ExtensionPlanRecord, ExtensionQuarantineState, ExtensionRecord, ExtensionResources,
    ExtensionRunMode, ExtensionRuntimeState, ExtensionRuntimeTarget, ExtensionSourceKind,
    ExtensionUninstallPlanDraft, IdempotencyKey, M6Error, M6ErrorCode, M6Store, OperationId,
    PlanId, PrincipalId, Revision,
};
use rusqlite::{Connection, OptionalExtension, Row, Transaction, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

fn shares_local_inventory(caller: &PrincipalId) -> bool {
    caller == &PrincipalId::local_owner() || caller == &PrincipalId::local_mcp()
}

fn visible_extension(
    connection: &Connection,
    caller: &PrincipalId,
    id: &str,
) -> Result<bool, M6Error> {
    connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM extensions WHERE extension_id=?1 AND
         (principal_id=?2 OR (?3 AND (principal_id=?4 OR principal_id='mcp:local'))))",
            params![
                id,
                caller.as_str(),
                shares_local_inventory(caller),
                PrincipalId::local_owner().as_str()
            ],
            |row| row.get(0),
        )
        .map_err(store_error)
}

const CURRENT: &str =
    "SELECT e.version_id, e.data_directory_id, e.desired_state, e.quarantine_state,
    COALESCE(i.runtime_state, 'stopped'), e.lifecycle_generation, e.revision, v.evidence_json, json_quote(e.mode_override)
    FROM extensions e JOIN extension_versions v ON v.version_id=e.version_id
    LEFT JOIN extension_instances i ON i.extension_id=e.extension_id";

// A receipt points to immutable package evidence. Large command schemas never
// need to fit in an idempotency response and replays survive updates/uninstall.
#[derive(Serialize, Deserialize)]
struct LifecycleReceipt {
    mode_override: Option<ExtensionRunMode>,
    version_id: String,
    data_directory_id: String,
    desired_state: ExtensionDesiredState,
    quarantine_state: ExtensionQuarantineState,
    runtime_state: ExtensionRuntimeState,
    lifecycle_generation: Revision,
    revision: Revision,
}

impl LifecycleReceipt {
    fn read(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            mode_override: json_row(row, 8)?,
            version_id: row.get(0)?,
            data_directory_id: row.get(1)?,
            desired_state: parse_desired(&row.get::<_, String>(2)?)?,
            quarantine_state: parse_quarantine(&row.get::<_, String>(3)?)?,
            runtime_state: parse_runtime(&row.get::<_, String>(4)?)?,
            lifecycle_generation: row_revision(row, 5)?,
            revision: row_revision(row, 6)?,
        })
    }

    fn with_evidence(self, evidence: ExtensionPackageEvidence) -> ExtensionRecord {
        ExtensionRecord {
            mode_override: self.mode_override,
            extension_id: evidence.extension_id.clone(),
            version: evidence.version.clone(),
            presentation: evidence.presentation.clone(),
            api_major: evidence.api_major,
            package_digest: evidence.package_digest,
            desired_state: self.desired_state,
            quarantine_state: self.quarantine_state,
            runtime_state: self.runtime_state,
            lifecycle_generation: self.lifecycle_generation,
            revision: self.revision,
            data_directory_id: self.data_directory_id,
            evidence,
        }
    }
}

fn load_extension_row(row: &Row<'_>) -> rusqlite::Result<ExtensionRecord> {
    Ok(LifecycleReceipt::read(row)?.with_evidence(json_row(row, 7)?))
}

fn list_extensions(
    connection: &Connection,
    caller: &PrincipalId,
    cursor: Option<&ExtensionCursor>,
    limit: u32,
) -> Result<ExtensionPage, M6Error> {
    let mut statement = connection
        .prepare(&format!(
            "{CURRENT} WHERE e.extension_id>?1 AND
         (e.principal_id=?3 OR (?4 AND (e.principal_id=?5 OR e.principal_id='mcp:local')))
         ORDER BY e.extension_id LIMIT ?2",
        ))
        .map_err(store_error)?;
    let rows = statement
        .query_map(
            params![
                cursor.map_or("", ExtensionCursor::last_extension_id),
                i64::from(limit) + 1,
                caller.as_str(),
                shares_local_inventory(caller),
                PrincipalId::local_owner().as_str()
            ],
            load_extension_row,
        )
        .map_err(store_error)?;
    let mut extensions = rows.collect::<Result<Vec<_>, _>>().map_err(store_error)?;
    let next_cursor = if extensions.len() > limit as usize {
        extensions.truncate(limit as usize);
        extensions
            .last()
            .map(|record| ExtensionCursor::new(record.extension_id.clone()))
            .transpose()?
    } else {
        None
    };
    Ok(ExtensionPage {
        extensions,
        next_cursor,
    })
}

pub(super) fn get_extension(
    connection: &Connection,
    caller: &PrincipalId,
    extension_id: &str,
) -> Result<ExtensionRecord, M6Error> {
    if !visible_extension(connection, caller, extension_id)? {
        return Err(error(M6ErrorCode::NotInstalled));
    }

    connection
        .query_row(
            &format!("{CURRENT} WHERE e.extension_id=?1"),
            [extension_id],
            load_extension_row,
        )
        .optional()
        .map_err(store_error)?
        .ok_or_else(|| error(M6ErrorCode::NotInstalled))
}

fn live_package_locator(
    db: &Connection,
    caller: &PrincipalId,
    id: &str,
) -> Result<String, M6Error> {
    if !visible_extension(db, caller, id)? {
        return Err(error(M6ErrorCode::NotInstalled));
    }
    db.query_row(
        "SELECT v.live_package_locator FROM extensions e JOIN extension_versions v ON v.version_id=e.version_id
         WHERE e.extension_id=?1", [id], |row| row.get(0)
    ).map_err(store_error)
}

fn follower_targets(db: &Connection) -> Result<Vec<ExtensionRuntimeTarget>, M6Error> {
    let mut statement = db
        .prepare(
            "SELECT e.extension_id, e.principal_id FROM extensions e
             WHERE e.desired_state='enabled'
             AND e.quarantine_state='clear'
             AND EXISTS(SELECT 1 FROM extension_versions v WHERE v.version_id=e.version_id
                  AND json_type(v.evidence_json,'$.backend.mode')='text'
                  AND COALESCE(e.mode_override,json_extract(v.evidence_json,'$.backend.mode'))<>'on_demand')
             ORDER BY e.extension_id",
        )
        .map_err(store_error)?;
    let extensions = statement
        .query_map([], |row| {
            Ok(ExtensionRuntimeTarget {
                extension_id: row.get(0)?,
                owner: PrincipalId::parse(row.get::<_, String>(1)?).map_err(|_| invalid_query())?,
            })
        })
        .map_err(store_error)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(store_error)?;
    Ok(extensions)
}

fn require_release_content(
    tx: &Transaction<'_>,
    evidence: &ExtensionPackageEvidence,
) -> Result<(), M6Error> {
    // Accepted, unfinished work reserves its exact bytes. Committed versions
    // provide permanent evidence even once their package files are removed.
    let conflict: bool = tx
        .query_row(
            "SELECT EXISTS(
           SELECT 1 FROM extension_versions WHERE extension_id=?1 AND version=?2
            AND (package_digest<>?3 OR archive_digest<>?4)
           UNION ALL
           SELECT 1 FROM extension_plans p JOIN operations o ON o.operation_id=p.apply_operation_id
             WHERE p.extension_id=?1 AND p.version=?2 AND p.action IN ('install','update')
              AND (p.package_digest<>?3 OR p.archive_digest<>?4)
              AND o.state NOT IN ('failed','succeeded','cancelled')
        )",
            params![
                evidence.extension_id,
                evidence.version,
                evidence.package_digest.as_slice(),
                evidence.archive_digest.as_slice()
            ],
            |row| row.get(0),
        )
        .map_err(store_error)?;
    if conflict {
        return Err(error(M6ErrorCode::IntegrityMismatch));
    }
    Ok(())
}

fn require_idle(db: &Connection, extension_id: &str) -> Result<(), M6Error> {
    let busy: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM extension_plans p JOIN operations o ON o.operation_id=p.apply_operation_id
          WHERE p.extension_id=?1 AND o.state NOT IN ('failed','succeeded','cancelled'))",
        [extension_id], |row| row.get(0)
    ).map_err(store_error)?;
    if busy {
        return Err(error(M6ErrorCode::Busy));
    }
    Ok(())
}

fn current_directory(
    db: &Connection,
    extension_id: &str,
) -> Result<Option<(String, Option<String>)>, M6Error> {
    db.query_row(
        "SELECT directory_id, source_url FROM extension_data_directories WHERE extension_id=?1 AND current=1",
        [extension_id], |row| Ok((row.get(0)?, row.get(1)?))
    ).optional().map_err(store_error)
}

fn verified_source(evidence: &ExtensionPackageEvidence) -> Option<&str> {
    if evidence.source_kind != ExtensionSourceKind::RemoteExtensionSource {
        return None;
    }
    evidence
        .remote_source
        .as_ref()
        .map(|source| source.url.as_str())
}

fn create_install_plan(
    db: &mut Connection,
    owner: &PrincipalId,
    draft: ExtensionInstallPlanDraft,
    now_ms: u64,
) -> Result<ExtensionPlanRecord, M6Error> {
    let tx = transaction(db)?;
    let plan = prepare_install_on(&tx, owner, draft, now_ms, true)?;
    tx.commit().map_err(store_error)?;
    Ok(plan)
}

fn prepare_install_on(
    tx: &Transaction<'_>,
    owner: &PrincipalId,
    draft: ExtensionInstallPlanDraft,
    now_ms: u64,
    preview: bool,
) -> Result<ExtensionPlanRecord, M6Error> {
    let p = &draft.evidence;
    if p.installation_terms
        .as_ref()
        .is_some_and(|terms| !terms.valid())
    {
        return Err(error(M6ErrorCode::ManifestInvalid));
    }
    if p.api_major != 1 || p.profile_version != 1 {
        return Err(error(M6ErrorCode::ApiUnsupported));
    }
    if draft.onboarding
        && (!p.eligible_for_onboarding()
            || draft.expected_revision.is_some()
            || owner != &PrincipalId::local_owner()
            || draft.data_choice.is_some())
    {
        return Err(error(M6ErrorCode::InvalidInput));
    }
    let (action, enable, previous_package_digest, previous_evidence) =
        if let Some(expected) = draft.expected_revision {
            let current = get_extension(tx, owner, &p.extension_id)?;
            if current.revision != expected
                || current.desired_state == ExtensionDesiredState::Uninstalling
            {
                return Err(error(M6ErrorCode::RevisionConflict));
            }
            (
                "update",
                current.desired_state == ExtensionDesiredState::Enabled,
                Some(current.package_digest),
                Some(Box::new(current.evidence)),
            )
        } else {
            let installed: bool = tx
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM extensions WHERE extension_id=?1)",
                    [&p.extension_id],
                    |row| row.get(0),
                )
                .map_err(store_error)?;
            if installed {
                return Err(error(M6ErrorCode::AlreadyInstalled));
            }
            ("install", draft.enable, None, None)
        };
    reject_tool_namespace_collision(tx, p)?;
    require_release_content(tx, p)?;
    require_idle(tx, &p.extension_id)?;
    let previous = current_directory(tx, &p.extension_id)?;
    let data_directory_id = match (&previous, draft.data_choice) {
        (Some((id, _)), Some(ExtensionDataChoice::Reuse)) => id.clone(),
        (Some((id, Some(url))), None) if verified_source(p) == Some(url.as_str()) => id.clone(),
        (Some(_), None) => return Err(error(M6ErrorCode::DataChoiceRequired)),
        (None, Some(ExtensionDataChoice::Reuse)) => return Err(error(M6ErrorCode::InvalidInput)),
        _ => Uuid::new_v4().to_string(),
    };
    let plan = ExtensionPlanRecord {
        plan_id: PlanId::new(),
        owner: owner.clone(),
        action: action.into(),
        state: "unapplied".into(),
        evidence: draft.evidence,
        expected_revision: draft.expected_revision,
        data_disposition: None,
        plan_fingerprint: draft.plan_fingerprint,
        apply_operation_id: None,
        enable,
        data_choice: draft.data_choice,
        onboarding: draft.onboarding,
        data_directory_id,
        previous_package_digest,
        previous_evidence,
        created_at_ms: now_ms,
    };
    insert_plan(
        tx,
        &plan,
        previous.as_ref().map(|(id, _)| id.as_str()),
        preview,
    )?;
    Ok(plan)
}

fn create_uninstall_plan(
    db: &mut Connection,
    owner: &PrincipalId,
    draft: ExtensionUninstallPlanDraft,
    now_ms: u64,
) -> Result<ExtensionPlanRecord, M6Error> {
    let tx = transaction(db)?;
    let current = get_extension(&tx, owner, &draft.extension.extension_id)?;
    if current.revision != draft.extension.revision
        || current.package_digest != draft.extension.package_digest
    {
        return Err(error(M6ErrorCode::RevisionConflict));
    }
    require_idle(&tx, &current.extension_id)?;
    let plan = ExtensionPlanRecord {
        plan_id: PlanId::new(),
        owner: owner.clone(),
        action: "uninstall".into(),
        state: "unapplied".into(),
        evidence: current.evidence,
        expected_revision: Some(current.revision),
        data_disposition: Some(draft.data_disposition),
        plan_fingerprint: draft.plan_fingerprint,
        apply_operation_id: None,
        enable: false,
        data_choice: None,
        onboarding: false,
        data_directory_id: current.data_directory_id,
        previous_package_digest: Some(current.package_digest),
        previous_evidence: None,
        created_at_ms: now_ms,
    };
    insert_plan(&tx, &plan, Some(&plan.data_directory_id), true)?;
    tx.commit().map_err(store_error)?;
    Ok(plan)
}

fn insert_plan(
    tx: &Transaction<'_>,
    plan: &ExtensionPlanRecord,
    previous_directory: Option<&str>,
    preview: bool,
) -> Result<(), M6Error> {
    let p = &plan.evidence;
    let now = sqlite_integer(plan.created_at_ms)?;
    tx.execute(
        "INSERT INTO extension_plans(plan_id, owner_principal_id, action, state, extension_id, version,
          expected_revision, previous_package_digest, package_digest, archive_digest, evidence_json,
          data_disposition, data_choice, data_directory_id, previous_directory_id, enable, onboarding,
          plan_fingerprint, created_at_ms, previous_version_id)
         VALUES (?1,?2,?3,'unapplied',?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,
            (SELECT version_id FROM extensions WHERE extension_id=?4))",
        params![plan.plan_id.to_string(),plan.owner.as_str(),plan.action,p.extension_id,p.version,
            plan.expected_revision.map(sqlite_revision),plan.previous_package_digest.as_ref().map(|v| v.as_slice()),
            p.package_digest.as_slice(),p.archive_digest.as_slice(),serde_json::to_string(p).map_err(|_| internal())?,
            plan.data_disposition.map(data_disposition),plan.data_choice.map(|v| match v {
                ExtensionDataChoice::Reuse => "reuse", ExtensionDataChoice::Fresh => "fresh",
            }),plan.data_directory_id,previous_directory,plan.enable,plan.onboarding,plan.plan_fingerprint.as_slice(), now],
    ).map_err(store_error)?;
    if !preview {
        return Ok(());
    }
    super::operation_logs::plan(tx, &plan.owner, plan.plan_id, &format!("extensions.{}", plan.action),
        Some(log_extension_target(&p.extension_id)), plan.created_at_ms,
        serde_json::json!({"planId":plan.plan_id,"extensionId":p.extension_id,"version":p.version,
           "expectedRevision": plan.expected_revision.map(|r| r.get()), "dataDisposition":plan.data_disposition,
           "dataChoice":plan.data_choice,"enable":plan.enable}),
    ).map_err(|cause| unavailable().with_source(cause))
}

fn get_plan_on(db: &Connection, plan_id: PlanId) -> Result<ExtensionPlanRecord, M6Error> {
    db.query_row(
        "SELECT p.owner_principal_id, p.action, p.state, p.evidence_json, p.expected_revision,
                p.data_disposition, p.plan_fingerprint, p.apply_operation_id, p.enable, p.data_choice,
                p.onboarding, p.data_directory_id, p.previous_package_digest, p.created_at_ms,
                v.evidence_json
           FROM extension_plans p
           LEFT JOIN extension_versions v ON p.action='update' AND v.version_id=p.previous_version_id
          WHERE p.plan_id=?1", [plan_id.to_string()], |row| {
            Ok(ExtensionPlanRecord {
                plan_id, owner: PrincipalId::parse(row.get::<_, String>(0)?).map_err(|_| invalid_query())?,
                action:row.get(1)?, state:row.get(2)?, evidence:json_row(row,3)?,
                expected_revision:optional_revision(row.get(4)?)?,
                data_disposition:match row.get::<_,Option<String>>(5)?.as_deref() {
                    Some("retain_data") => Some(ExtensionDataDisposition::RetainData),
                    Some("delete_data") => Some(ExtensionDataDisposition::DeleteData),
                    None => None, _ => return Err(invalid_query()),
                },
                plan_fingerprint:digest(row.get(6)?)?,apply_operation_id:row.get::<_, Option<String>>(7)?
                    .map(|id| OperationId::parse(&id).map_err(|_| invalid_query())).transpose()?,
                enable:row.get(8)?,data_choice:match row.get::<_,Option<String>>(9)?.as_deref() {
                    Some("reuse") => Some(ExtensionDataChoice::Reuse),
                    Some("fresh") => Some(ExtensionDataChoice::Fresh), None => None, _ => return Err(invalid_query()),
                },
                onboarding:row.get(10)?,data_directory_id:row.get(11)?,
                previous_package_digest:row.get::<_,Option<Vec<u8>>>(12)?.map(digest).transpose()?,
                created_at_ms:nonnegative(row.get(13)?)?,
                previous_evidence:if row.get::<_,String>(1)?=="update" {Some(Box::new(json_row(row,14)?))}else{None},
            })
        }
    ).optional().map_err(store_error)?.ok_or_else(|| error(M6ErrorCode::PlanStale))
}

// Reinstalling identical bytes can reuse both the data slot and revision 1.
// Bind the plan to the specific installed version record as well.
fn check_plan_base(db: &Connection, plan: &ExtensionPlanRecord) -> Result<(), M6Error> {
    let id = &plan.evidence.extension_id;
    let current = extension_revision(db, &plan.owner, id)?;
    let matches:bool=db.query_row(
        "SELECT previous_directory_id IS (SELECT directory_id FROM extension_data_directories WHERE extension_id=?2 AND current=1)
              AND previous_version_id IS (SELECT version_id FROM extensions WHERE extension_id=?2)
              AND previous_package_digest IS (SELECT package_digest FROM extensions WHERE extension_id=?2)
         FROM extension_plans WHERE plan_id=?1", params![plan.plan_id.to_string(),id],|r|r.get(0)).map_err(store_error)?;
    if !matches || current != plan.expected_revision {
        return Err(error(M6ErrorCode::PlanStale));
    }
    Ok(())
}

pub(super) fn accept_plan(
    connection: &mut Connection,
    owner: &PrincipalId,
    plan_id: PlanId,
    key: &IdempotencyKey,
    now_ms: u64,
) -> Result<ExtensionApplyOutcome, M6Error> {
    let transaction = transaction(connection)?;
    let accepted = accept_plan_on(&transaction, owner, plan_id, key, now_ms, None)?;
    transaction.commit().map_err(store_error)?;
    Ok(accepted)
}

fn direct_method(request: &DirectExtensionRequest) -> &'static str {
    if request.update {
        "extensions.update"
    } else {
        "extensions.install"
    }
}

fn direct_receipt(
    db: &Connection,
    owner: &PrincipalId,
    request: &DirectExtensionRequest,
) -> Result<Option<ExtensionApplyOutcome>, M6Error> {
    apply_receipt(
        db,
        owner,
        direct_method(request),
        &request.key,
        &serde_json::json!(request.fingerprint).to_string(),
    )
}

fn apply_receipt(
    db: &Connection,
    owner: &PrincipalId,
    method: &str,
    key: &IdempotencyKey,
    fingerprint: &str,
) -> Result<Option<ExtensionApplyOutcome>, M6Error> {
    let Some((saved, response)) = idempotent(db, owner, method, key)? else {
        return Ok(None);
    };
    if saved != fingerprint {
        return Err(error(M6ErrorCode::IdempotencyConflict));
    }
    let mut outcome: ExtensionApplyOutcome =
        serde_json::from_str(&response).map_err(|_| internal())?;
    outcome.replayed = true;
    outcome.schedule = false;
    Ok(Some(outcome))
}

fn accept_plan_on(
    transaction: &Transaction<'_>,
    owner: &PrincipalId,
    plan_id: PlanId,
    key: &IdempotencyKey,
    now_ms: u64,
    direct: Option<&DirectExtensionRequest>,
) -> Result<ExtensionApplyOutcome, M6Error> {
    let plan = get_plan_on(transaction, plan_id)?;
    if plan.owner != *owner {
        return Err(error(M6ErrorCode::PermissionDenied));
    }

    let method = if let Some(request) = direct {
        direct_method(request)
    } else {
        match plan.action.as_str() {
            "install" => "extensions.applyInstall",
            "update" => "extensions.applyUpdate",
            "uninstall" => "extensions.applyUninstall",
            _ => return Err(internal()),
        }
    };
    let fingerprint = serde_json::json!({"planId":plan_id,"version":1}).to_string();
    let receipt_fingerprint = direct.map_or_else(
        || fingerprint.clone(),
        |request| serde_json::json!(request.fingerprint).to_string(),
    );
    // Direct calls have already checked this receipt inside the same transaction.
    if direct.is_none()
        && let Some(outcome) = apply_receipt(transaction, owner, method, key, &receipt_fingerprint)?
    {
        return Ok(outcome);
    }
    if plan.state != "unapplied" {
        return Err(error(M6ErrorCode::PlanStale));
    }
    check_plan_base(transaction, &plan)?;
    if plan.action != "uninstall" {
        require_release_content(transaction, &plan.evidence)?;
        reject_tool_namespace_collision(transaction, &plan.evidence)?;
    }
    require_idle(transaction, &plan.evidence.extension_id)?;
    if plan.onboarding
        && (plan.action != "install"
            || !plan.evidence.eligible_for_onboarding()
            || plan.owner != PrincipalId::local_owner())
    {
        return Err(error(M6ErrorCode::InvalidInput));
    }
    let operation_id = OperationId::new();
    let operation_kind = format!("extensions.{}", plan.action);
    let now = sqlite_integer(now_ms)?;
    transaction
        .execute(
            "INSERT INTO operations (operation_id, kind, state, revision, owner_principal_id,
                 request_json, created_at_ms, updated_at_ms)
             VALUES (?1, ?2, 'queued', 1, ?3, ?4, ?5, ?5)",
            params![
                operation_id.to_string(),
                operation_kind,
                owner.as_str(),
                fingerprint,
                now
            ],
        )
        .map_err(store_error)?;
    transaction
        .execute(
            "UPDATE extension_plans SET state='applied', apply_operation_id=?1
             WHERE plan_id=?2 AND state='unapplied'",
            params![operation_id.to_string(), plan_id.to_string()],
        )
        .map_err(store_error)?;
    insert_operation_event(
        transaction,
        owner,
        operation_id,
        Revision::new(1).ok_or_else(internal)?,
        "operation.created",
        now,
    )?;
    transaction
        .execute(
            "INSERT INTO operation_journal (operation_id, step, kind, state, payload_json, updated_at_ms)
             VALUES (?1, 1, ?2, 'prepared', ?3, ?4)",
            params![operation_id.to_string(), operation_kind, fingerprint, now],
        )
        .map_err(store_error)?;
    transaction
        .execute(
            "INSERT INTO extension_filesystem_journal
             (operation_id, step, plan_id, extension_id, action, phase, state, evidence_json, updated_at_ms)
             VALUES (?1, 1, ?2, ?3, ?4, 'accepted', 'completed', '{}', ?5)",
            params![
                operation_id.to_string(), plan_id.to_string(), plan.evidence.extension_id,
                plan.action, now
            ],
        )
        .map_err(store_error)?;
    let saved = ExtensionApplyOutcome {
        operation_id,
        replayed: false,
        schedule: true,
    };
    let response = serde_json::to_string(&saved).map_err(|_| internal())?;
    transaction
        .execute(
            "INSERT INTO idempotency_records
             (principal_id, method, idempotency_key, request_fingerprint, state,
              operation_id, response_json, created_at_ms)
             VALUES (?1, ?2, ?3, ?4, 'completed', ?5, ?6, ?7)",
            params![
                owner.as_str(),
                method,
                key.as_str(),
                receipt_fingerprint,
                operation_id.to_string(),
                response,
                now
            ],
        )
        .map_err(store_error)?;
    Ok(saved)
}

pub(super) fn begin_apply(
    connection: &mut Connection,
    operation_id: OperationId,
    now_ms: u64,
) -> Result<(ExtensionPlanRecord, bool), M6Error> {
    let transaction = transaction(connection)?;
    let plan = plan_for_operation(&transaction, operation_id)?;
    let now = sqlite_integer(now_ms)?;
    let changed = transaction
        .execute(
            "UPDATE operations SET state='running', revision=revision+1,
             started_at_ms=COALESCE(started_at_ms, ?1), updated_at_ms=?1
             WHERE operation_id=?2 AND kind IN ('extensions.install', 'extensions.update', 'extensions.uninstall')
             AND state IN ('queued', 'recovering')",
            params![now, operation_id.to_string()],
        )
        .map_err(store_error)?;
    if changed != 1 {
        let state: String = transaction
            .query_row(
                "SELECT state FROM operations WHERE operation_id=?1",
                [operation_id.to_string()],
                |row| row.get(0),
            )
            .optional()
            .map_err(store_error)?
            .ok_or_else(|| error(M6ErrorCode::RecoveryRequired))?;
        if state != "running" {
            return Err(error(M6ErrorCode::RecoveryRequired));
        }
    } else {
        let revision = operation_revision(&transaction, operation_id)?;
        insert_operation_event(
            &transaction,
            &plan.owner,
            operation_id,
            revision,
            "operation.state_changed",
            now,
        )?;
    }

    let mut changed = false;
    if plan.action == "uninstall"
        && !journal_has_phase(&transaction, operation_id, "entries_withdrawn")?
    {
        check_plan_base(&transaction, &plan)?;
        if transaction.execute(
            "UPDATE extensions SET desired_state='uninstalling', lifecycle_generation=lifecycle_generation+1,
              revision=revision+1, updated_at_ms=?1 WHERE extension_id=?2 AND revision=?3",
            params![now,plan.evidence.extension_id,plan.expected_revision.map(sqlite_revision)],
        ).map_err(store_error)?!=1 {
            return Err(error(M6ErrorCode::RecoveryRequired));
        }
        transaction
            .execute(
                "UPDATE extension_instances SET runtime_state='stopping',updated_at_ms=?1
             WHERE extension_id=?2 AND runtime_state IN ('starting','running')",
                params![now, plan.evidence.extension_id],
            )
            .map_err(store_error)?;
        m6_resources::withdraw(&transaction, &plan.evidence.extension_id, now_ms)?;
        changed = shares_local_inventory(&plan.owner);
        append_journal(&transaction, &plan, operation_id, "entries_withdrawn", now)?;
    }
    transaction.commit().map_err(store_error)?;
    Ok((plan, changed))
}

pub(super) fn append_filesystem_journal(
    connection: &mut Connection,
    entry: ExtensionFilesystemJournalEntry,
) -> Result<(), M6Error> {
    let evidence: serde_json::Value =
        serde_json::from_str(&entry.evidence_json).map_err(|_| error(M6ErrorCode::InvalidInput))?;
    if !evidence.is_object() || entry.evidence_json.len() > 1_048_576 {
        return Err(error(M6ErrorCode::InvalidInput));
    }
    let tx = connection.transaction().map_err(store_error)?;
    tx.execute(
        "INSERT INTO extension_filesystem_journal
             (operation_id, step, plan_id, extension_id, action, phase, state,
              evidence_json, updated_at_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![
            entry.operation_id.to_string(),
            sqlite_integer(entry.step)?,
            entry.plan_id.to_string(),
            entry.extension_id,
            entry.action,
            entry.phase.as_str(),
            entry.state.as_str(),
            entry.evidence_json,
            sqlite_integer(entry.updated_at_ms)?
        ],
    )
    .map_err(store_error)?;
    let owner: String = tx
        .query_row(
            "UPDATE operations SET progress_revision=progress_revision+1
        WHERE operation_id=?1 RETURNING owner_principal_id",
            [entry.operation_id.to_string()],
            |row| row.get(0),
        )
        .map_err(store_error)?;
    let owner = PrincipalId::parse(owner).map_err(|_| internal())?;
    insert_operation_event(
        &tx,
        &owner,
        entry.operation_id,
        operation_revision(&tx, entry.operation_id)?,
        "operation.progress",
        sqlite_integer(entry.updated_at_ms)?,
    )?;
    tx.commit().map_err(store_error)?;
    Ok(())
}

pub(super) fn next_filesystem_journal_step(
    connection: &Connection,
    operation_id: OperationId,
) -> Result<u64, M6Error> {
    let step: i64 = connection
        .query_row(
            "SELECT COALESCE(MAX(step), 0)+1 FROM extension_filesystem_journal
             WHERE operation_id=?1",
            [operation_id.to_string()],
            |row| row.get(0),
        )
        .map_err(store_error)?;
    nonnegative(step).map_err(|_| internal())
}

pub(super) fn filesystem_journal_has_phase(
    connection: &Connection,
    operation_id: OperationId,
    phase: alcomd_application::ExtensionJournalPhase,
) -> Result<bool, M6Error> {
    journal_has_phase(connection, operation_id, phase.as_str())
}

pub(super) fn recover_operations(
    connection: &mut Connection,
    now_ms: u64,
) -> Result<Vec<OperationId>, M6Error> {
    let transaction = transaction(connection)?;
    let now = sqlite_integer(now_ms)?;
    let mut statement = transaction
        .prepare(
            "SELECT operation_id,state,revision,owner_principal_id FROM operations
             WHERE kind IN ('extensions.install', 'extensions.update', 'extensions.uninstall')
             AND state IN ('queued','running','cancelling','interrupted','recovering')
             ORDER BY created_at_ms, operation_id",
        )
        .map_err(store_error)?;
    let operations = statement
        .query_map([], |row| {
            Ok((
                OperationId::parse(&row.get::<_, String>(0)?).map_err(|_| invalid_query())?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, String>(3)?,
            ))
        })
        .map_err(store_error)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(store_error)?;
    drop(statement);
    let mut recovered = Vec::with_capacity(operations.len());
    for (id, state, current_revision, owner) in operations {
        if state != "queued" && state != "recovering" {
            let next = current_revision.checked_add(1).ok_or_else(internal)?;
            let revision =
                Revision::new(u64::try_from(next).map_err(|_| internal())?).ok_or_else(internal)?;
            transaction.execute(
                "UPDATE operations SET state='recovering',revision=?1,updated_at_ms=?2 WHERE operation_id=?3",
                params![next, now, id.to_string()],
            ).map_err(store_error)?;
            insert_operation_event(
                &transaction,
                &PrincipalId::parse(owner).map_err(|_| internal())?,
                id,
                revision,
                "operation.recovered",
                now,
            )?;
        }
        recovered.push(id);
    }
    transaction.commit().map_err(store_error)?;
    Ok(recovered)
}

fn require_backend_stopped(tx: &Transaction<'_>, extension_id: &str) -> Result<(), M6Error> {
    let busy: bool = tx
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM extension_instances
        WHERE extension_id=?1 AND runtime_state IN ('running','starting','stopping'))",
            [extension_id],
            |row| row.get(0),
        )
        .map_err(store_error)?;
    if busy {
        return Err(error(M6ErrorCode::Busy));
    }
    Ok(())
}

fn finish_install(
    db: &mut Connection,
    operation_id: OperationId,
    live_locator: &str,
    resources: ExtensionResources,
    now_ms: u64,
) -> Result<((), bool), M6Error> {
    let tx = transaction(db)?;
    let plan = plan_for_operation(&tx, operation_id)?;
    if !matches!(plan.action.as_str(), "install" | "update") {
        return Err(internal());
    }
    if journal_has_phase(&tx, operation_id, "state_committed")? {
        return Ok(((), false));
    }
    check_plan_base(&tx, &plan)?;
    let p = &plan.evidence;
    require_backend_stopped(&tx, &p.extension_id)?;
    require_release_content(&tx, p)?;
    reject_tool_namespace_collision(&tx, p)?;
    if plan.onboarding && !p.eligible_for_onboarding() {
        return Err(error(M6ErrorCode::InvalidInput));
    }
    let now = sqlite_integer(now_ms)?;
    let version_id = plan.plan_id.to_string();
    // Each activation selects exactly one immutable, complete snapshot.
    tx.execute(
        "INSERT INTO extension_versions (version_id,extension_id,version,package_digest,archive_digest,live_package_locator,evidence_json,installed_at_ms)
          SELECT plan_id,extension_id,version,package_digest,archive_digest,?1,evidence_json,?2 FROM extension_plans
          WHERE plan_id=?3", params![live_locator,now,version_id],
    ).map_err(store_error)?;
    tx.execute(
        "UPDATE extension_data_directories SET current=0 WHERE extension_id=?1 AND current=1 AND directory_id<>?2",
        params![p.extension_id,plan.data_directory_id],
    ).map_err(store_error)?;
    let changed=tx.execute(
        "INSERT INTO extension_data_directories (directory_id,extension_id,source_url,current,created_at_ms)
         VALUES (?1,?2,?3,1,?4) ON CONFLICT(directory_id) DO UPDATE SET
            source_url=excluded.source_url WHERE extension_id=excluded.extension_id AND current=1",
        params![plan.data_directory_id,p.extension_id,verified_source(p),now],
    ).map_err(store_error)?;
    if changed != 1 {
        return Err(error(M6ErrorCode::PlanStale));
    }
    if plan.action == "install" {
        tx.execute("INSERT INTO extensions(extension_id,version_id,package_digest,data_directory_id,principal_id,desired_state,
                quarantine_state,lifecycle_generation,revision,installed_at_ms,updated_at_ms)
              VALUES (?1,?2,?3,?4,?5,?6,'clear',1,1,?7,?7)",
            params![p.extension_id,version_id,p.package_digest.as_slice(),plan.data_directory_id,plan.owner.as_str(),
                    if plan.enable {"enabled"} else {"installed_disabled"},now]).map_err(store_error)?;
    } else {
        // Updating is not a disable/enable sequence. Existing intrinsic rows
        // reference this stable parent, including repository preference keys.
        let changed = tx
            .execute(
                "UPDATE extensions SET version_id=?1,package_digest=?2,data_directory_id=?3,
             revision=revision+1,lifecycle_generation=lifecycle_generation+1,updated_at_ms=?4
             WHERE extension_id=?5 AND revision=?6",
                params![
                    version_id,
                    p.package_digest.as_slice(),
                    plan.data_directory_id,
                    now,
                    p.extension_id,
                    plan.expected_revision.map(sqlite_revision)
                ],
            )
            .map_err(store_error)?;
        if changed != 1 {
            return Err(error(M6ErrorCode::RevisionConflict));
        }
        tx.execute(
            "DELETE FROM extension_instances WHERE extension_id=?1",
            [&p.extension_id],
        )
        .map_err(store_error)?;
        tx.execute(
            "DELETE FROM extension_crashes WHERE extension_id=?1",
            [&p.extension_id],
        )
        .map_err(store_error)?;
    }
    let current = get_extension(&tx, &plan.owner, &p.extension_id)?;
    if current.desired_state == ExtensionDesiredState::Enabled
        && current.quarantine_state == ExtensionQuarantineState::Clear
    {
        m6_resources::publish(&tx, p, &resources, now_ms)?;
    }
    append_journal(&tx, &plan, operation_id, "state_committed", now)?;
    tx.commit().map_err(store_error)?;
    Ok(((), shares_local_inventory(&plan.owner)))
}

fn finish_uninstall(
    db: &mut Connection,
    operation_id: OperationId,
    now_ms: u64,
) -> Result<((), bool), M6Error> {
    let tx = transaction(db)?;
    let plan = plan_for_operation(&tx, operation_id)?;
    if plan.action != "uninstall" {
        return Err(internal());
    }
    if journal_has_phase(&tx, operation_id, "state_committed")? {
        return Ok(((), false));
    }
    let id = &plan.evidence.extension_id;
    require_backend_stopped(&tx, id)?;
    let removed = tx
        .execute(
            "DELETE FROM extensions WHERE extension_id=?1 AND data_directory_id=?2
       AND desired_state='uninstalling' AND package_digest=?3",
            params![
                id,
                plan.data_directory_id,
                plan.evidence.package_digest.as_slice()
            ],
        )
        .map_err(store_error)?;
    if removed != 1 {
        return Err(error(M6ErrorCode::RecoveryRequired));
    }
    let now = sqlite_integer(now_ms)?;
    if plan.data_disposition == Some(ExtensionDataDisposition::DeleteData) {
        let affected=tx.execute("DELETE FROM extension_data_directories WHERE extension_id=?1 AND directory_id=?2 AND current=1",
            params![id,plan.data_directory_id]).map_err(store_error)?;
        if affected != 1 {
            return Err(error(M6ErrorCode::RecoveryRequired));
        }
        append_journal(&tx, &plan, operation_id, "data_deleted", now)?;
    }
    append_journal(&tx, &plan, operation_id, "state_committed", now)?;
    tx.commit().map_err(store_error)?;
    Ok(((), shares_local_inventory(&plan.owner)))
}

pub(super) fn complete_operation(
    connection: &mut Connection,
    operation_id: OperationId,
    now_ms: u64,
) -> Result<(), M6Error> {
    let transaction = transaction(connection)?;
    let completion = finish_operation(
        &transaction,
        operation_id,
        "succeeded",
        None,
        None,
        sqlite_integer(now_ms)?,
    )?;
    if let Some((ref owner, revision, _)) = completion {
        insert_operation_event(
            &transaction,
            owner,
            operation_id,
            revision,
            "operation.completed",
            sqlite_integer(now_ms)?,
        )?;
    }
    transaction.commit().map_err(store_error)?;
    Ok(())
}

pub(super) fn fail_operation(
    connection: &mut Connection,
    operation_id: OperationId,
    code: M6ErrorCode,
    diagnostic_id: String,
    now_ms: u64,
) -> Result<(), M6Error> {
    if uuid::Uuid::parse_str(&diagnostic_id).is_err() {
        return Err(error(M6ErrorCode::InvalidInput));
    }
    let transaction = transaction(connection)?;
    if let Some((owner, revision, _)) = finish_operation(
        &transaction,
        operation_id,
        "failed",
        Some(error_code(code)),
        Some(&diagnostic_id),
        sqlite_integer(now_ms)?,
    )? {
        insert_operation_event(
            &transaction,
            &owner,
            operation_id,
            revision,
            "operation.completed",
            sqlite_integer(now_ms)?,
        )?;
    }
    transaction.commit().map_err(store_error)
}

pub(super) fn set_desired(
    db: &mut Connection,
    owner: &PrincipalId,
    extension_id: &str,
    expected: Revision,
    key: &IdempotencyKey,
    now_ms: u64,
    enable: Option<ExtensionEnableEvidence>,
) -> Result<(ExtensionRecord, bool), M6Error> {
    let tx = transaction(db)?;
    let method = if enable.is_some() {
        "extensions.enable"
    } else {
        "extensions.disable"
    };
    let fingerprint = serde_json::json!({
        "version":1,"extensionId":extension_id,"revision":expected.get(),
        "digest":enable.as_ref().map(|v|v.package_digest),
        "onboarding":enable.as_ref().is_some_and(|v|v.onboarding),
        "recover":enable.as_ref().is_some_and(|v|v.recover),
    })
    .to_string();
    if let Some((saved, response)) = idempotent(&tx, owner, method, key)? {
        if saved != fingerprint {
            return Err(error(M6ErrorCode::IdempotencyConflict));
        }
        let state: LifecycleReceipt = serde_json::from_str(&response).map_err(|_| internal())?;
        let evidence = tx
            .query_row(
                "SELECT evidence_json FROM extension_versions WHERE version_id=?1",
                [&state.version_id],
                |r| json_row(r, 0),
            )
            .map_err(store_error)?;
        return Ok((state.with_evidence(evidence), false));
    }
    let current = get_extension(&tx, owner, extension_id)?;
    if current.revision != expected {
        return Err(error(M6ErrorCode::RevisionConflict));
    }
    if current.desired_state == ExtensionDesiredState::Uninstalling {
        return Err(error(M6ErrorCode::Busy));
    }
    require_idle(&tx, extension_id)?;
    let now = sqlite_integer(now_ms)?;
    if let Some(activation) = &enable {
        if current.package_digest != activation.package_digest {
            return Err(error(M6ErrorCode::RevisionConflict));
        }
        if activation.onboarding
            && (owner != &PrincipalId::local_owner()
                || !current.evidence.eligible_for_onboarding()
                || activation.recover)
        {
            return Err(error(M6ErrorCode::InvalidInput));
        }
        if current.quarantine_state == ExtensionQuarantineState::Quarantined && !activation.recover
        {
            return Err(error(M6ErrorCode::Quarantined));
        }
        if activation.recover {
            tx.execute(
                "DELETE FROM extension_crashes WHERE extension_id=?1",
                [extension_id],
            )
            .map_err(store_error)?;
        }
        m6_resources::publish(&tx, &current.evidence, &activation.resources, now_ms)?;
    } else {
        m6_resources::withdraw(&tx, extension_id, now_ms)?;
        tx.execute(
            "UPDATE extension_instances SET runtime_state='stopping',updated_at_ms=?1
           WHERE extension_id=?2 AND runtime_state IN ('starting','running')",
            params![now, extension_id],
        )
        .map_err(store_error)?;
    }
    let target = if enable.is_some() {
        "enabled"
    } else {
        "installed_disabled"
    };
    let changed=tx.execute(
        "UPDATE extensions SET desired_state=?1,
            quarantine_state=CASE WHEN ?1='enabled' THEN 'clear' ELSE quarantine_state END,
            lifecycle_generation=lifecycle_generation+1,revision=revision+1,updated_at_ms=?2
            WHERE extension_id=?3 AND (desired_state<>?1 OR (?1='enabled' AND quarantine_state='quarantined'))",
        params![target,now,extension_id],
    ).map_err(store_error)?!=0;
    let state = tx
        .query_row(
            &format!("{CURRENT} WHERE e.extension_id=?1"),
            [extension_id],
            LifecycleReceipt::read,
        )
        .map_err(store_error)?;
    if changed {
        super::operation_logs::committed(
            &tx,
            owner,
            now_ms,
            super::operation_logs::CommittedStep::succeeded(
                method,
                if enable.is_some() {
                    "enable_requested"
                } else {
                    "disable_requested"
                },
                Some(log_extension_target(extension_id)),
            ),
        )
        .map_err(|cause| unavailable().with_source(cause))?;
    }
    save_idempotent(&tx, owner, method, key, &fingerprint, &state, now)?;
    tx.commit().map_err(store_error)?;
    Ok((
        state.with_evidence(current.evidence),
        changed && shares_local_inventory(owner),
    ))
}

fn prepare_instance(
    db: &mut Connection,
    owner: &PrincipalId,
    extension_id: &str,
    daemon_epoch: &str,
    now_ms: u64,
) -> Result<(ExtensionInstance, bool), M6Error> {
    let tx = transaction(db)?;
    let current = get_extension(&tx, owner, extension_id)?;
    if current.quarantine_state != ExtensionQuarantineState::Clear {
        return Err(error(M6ErrorCode::Quarantined));
    }
    if current.desired_state != ExtensionDesiredState::Enabled || current.evidence.backend.is_none()
    {
        return Err(error(M6ErrorCode::InstanceStale));
    }
    if Uuid::parse_str(daemon_epoch).is_err() {
        return Err(error(M6ErrorCode::InvalidInput));
    }
    let instance = ExtensionInstance {
        extension_id: extension_id.into(),
        instance_id: Uuid::new_v4().to_string(),
        lifecycle_generation: current.lifecycle_generation,
        package_digest: current.package_digest,
        daemon_epoch: daemon_epoch.into(),
    };
    let changed=tx.execute("INSERT INTO extension_instances(extension_id,instance_id,lifecycle_generation,package_digest,daemon_epoch,runtime_state,updated_at_ms)
        VALUES (?1,?2,?3,?4,?5,'starting',?6)
        ON CONFLICT(extension_id) DO UPDATE SET
          instance_id=excluded.instance_id,lifecycle_generation=excluded.lifecycle_generation,
          package_digest=excluded.package_digest,daemon_epoch=excluded.daemon_epoch,runtime_state='starting',
          started_at_ms=NULL,updated_at_ms=excluded.updated_at_ms
        WHERE runtime_state IN ('stopped','crashed')",
        params![extension_id,instance.instance_id,sqlite_revision(instance.lifecycle_generation),instance.package_digest.as_slice(),
            daemon_epoch,sqlite_integer(now_ms)?]).map_err(store_error)?;
    if changed != 1 {
        return Err(error(M6ErrorCode::Busy));
    }
    tx.commit().map_err(store_error)?;
    Ok((instance, shares_local_inventory(owner)))
}

fn transition_instance(
    db: &Connection,
    instance: &ExtensionInstance,
    target: &str,
    now_ms: u64,
) -> Result<(), M6Error> {
    let changed = db.execute("UPDATE extension_instances SET runtime_state=?1,
        started_at_ms=CASE WHEN ?1='running' THEN ?2 ELSE started_at_ms END, updated_at_ms=?2
        WHERE extension_id=?3 AND instance_id=?4 AND lifecycle_generation=?5 AND package_digest=?6
          AND daemon_epoch=?7 AND (runtime_state='starting' OR (runtime_state='running' AND ?1='crashed'))
          AND EXISTS(SELECT 1 FROM extensions WHERE extension_id=?3 AND lifecycle_generation=?5
             AND package_digest=?6 AND desired_state='enabled' AND quarantine_state='clear')",
        params![target,sqlite_integer(now_ms)?,instance.extension_id,instance.instance_id,
            sqlite_revision(instance.lifecycle_generation),instance.package_digest.as_slice(),instance.daemon_epoch]).map_err(store_error)?;
    if changed != 1 {
        return Err(error(M6ErrorCode::InstanceStale));
    }
    Ok(())
}

pub(super) fn mark_instance_stopped(
    connection: &mut Connection,
    extension_id: &str,
) -> Result<((), bool), M6Error> {
    let local = is_local_extension(connection, extension_id)?;
    let deleted = connection
        .execute(
            "DELETE FROM extension_instances WHERE extension_id=?1",
            [extension_id],
        )
        .map_err(store_error)?;
    Ok(((), local && deleted != 0))
}

fn is_local_extension(connection: &Connection, extension_id: &str) -> Result<bool, M6Error> {
    visible_extension(connection, &PrincipalId::local_owner(), extension_id)
}

fn record_instance_crash(
    connection: &mut Connection,
    instance: &ExtensionInstance,
    reason: &str,
    now_ms: u64,
) -> Result<(ExtensionCrashDecision, bool), M6Error> {
    if reason.is_empty()
        || reason.len() > 64
        || !reason
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte == b'_')
    {
        return Err(error(M6ErrorCode::InvalidInput));
    }
    let local = is_local_extension(connection, &instance.extension_id)?;
    let transaction = transaction(connection)?;
    transition_instance(&transaction, instance, "crashed", now_ms)?;
    let mut evidence = {
        let mut statement = transaction
            .prepare(
                "SELECT occurred_at_ms, reason_code FROM extension_crashes
                 WHERE extension_id=?1 ORDER BY sequence",
            )
            .map_err(store_error)?;
        statement
            .query_map([&instance.extension_id], |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
            })
            .map_err(store_error)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(store_error)?
    };
    evidence.push((sqlite_integer(now_ms)?, reason.to_owned()));
    if evidence.len() > 16 {
        evidence.remove(0);
    }
    transaction
        .execute(
            "DELETE FROM extension_crashes WHERE extension_id=?1",
            [&instance.extension_id],
        )
        .map_err(store_error)?;
    for (index, (occurred_at_ms, reason_code)) in evidence.iter().enumerate() {
        transaction
            .execute(
                "INSERT INTO extension_crashes
                 (extension_id, sequence, occurred_at_ms, reason_code)
                 VALUES (?1, ?2, ?3, ?4)",
                params![
                    instance.extension_id,
                    i64::try_from(index + 1).map_err(|_| internal())?,
                    occurred_at_ms,
                    reason_code
                ],
            )
            .map_err(store_error)?;
    }
    let window_start = now_ms.saturating_sub(300_000);
    let crash_count = evidence
        .iter()
        .filter(|(occurred_at_ms, _)| {
            u64::try_from(*occurred_at_ms).is_ok_and(|value| value >= window_start)
        })
        .count();
    let (desired_state, quarantine_state, owner): (String, String, String) = transaction
        .query_row(
            "SELECT desired_state, quarantine_state, principal_id FROM extensions WHERE extension_id=?1",
            [&instance.extension_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .map_err(store_error)?;
    let owner = PrincipalId::parse(owner).map_err(|_| internal())?;
    let should_quarantine = crash_count >= 3 && quarantine_state == "clear";
    if should_quarantine {
        transaction
            .execute(
                "UPDATE extensions SET quarantine_state='quarantined',
                 lifecycle_generation=lifecycle_generation+1, revision=revision+1,
                 updated_at_ms=?1 WHERE extension_id=?2 AND quarantine_state='clear'",
                params![sqlite_integer(now_ms)?, instance.extension_id],
            )
            .map_err(store_error)?;
        transaction
            .execute(
                "DELETE FROM extension_instances WHERE extension_id=?1",
                [&instance.extension_id],
            )
            .map_err(store_error)?;
        m6_resources::withdraw(&transaction, &instance.extension_id, now_ms)?;
    }
    let follows = get_extension(&transaction, &owner, &instance.extension_id)?
        .effective_mode()
        .is_some_and(|mode| mode != ExtensionRunMode::OnDemand);
    transaction.commit().map_err(store_error)?;
    let restart_delay_ms = if !follows
        || desired_state != "enabled"
        || quarantine_state != "clear"
        || should_quarantine
    {
        None
    } else if crash_count == 1 {
        Some(1_000)
    } else {
        Some(5_000)
    };
    Ok((
        ExtensionCrashDecision {
            target: ExtensionRuntimeTarget {
                owner,
                extension_id: instance.extension_id.clone(),
            },
            restart_delay_ms,
            quarantined: should_quarantine || quarantine_state == "quarantined",
        },
        local,
    ))
}

pub(super) fn recover_instances(
    connection: &mut Connection,
    daemon_epoch: &str,
    now_ms: u64,
) -> Result<(Vec<ExtensionRuntimeTarget>, bool), M6Error> {
    let transaction = transaction(connection)?;
    let local_changed = transaction
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM extension_instances i JOIN extensions e
         ON e.extension_id=i.extension_id WHERE (e.principal_id=?1 OR e.principal_id='mcp:local') AND i.daemon_epoch<>?2
         AND i.runtime_state IN ('starting', 'running', 'stopping'))",
            params![PrincipalId::LOCAL_OWNER, daemon_epoch],
            |row| row.get::<_, bool>(0),
        )
        .map_err(store_error)?;
    transaction
        .execute(
            "UPDATE extension_instances SET runtime_state='crashed',
             updated_at_ms=?1 WHERE daemon_epoch<>?2
             AND runtime_state IN ('starting', 'running', 'stopping')",
            params![sqlite_integer(now_ms)?, daemon_epoch],
        )
        .map_err(store_error)?;
    let extensions = follower_targets(&transaction)?;
    transaction.commit().map_err(store_error)?;
    Ok((extensions, local_changed))
}

fn extension_revision(
    connection: &Connection,
    caller: &PrincipalId,
    extension_id: &str,
) -> Result<Option<Revision>, M6Error> {
    if !visible_extension(connection, caller, extension_id)? {
        return Ok(None);
    }
    connection
        .query_row(
            "SELECT revision FROM extensions WHERE extension_id=?1",
            [extension_id],
            |row| row_revision(row, 0),
        )
        .optional()
        .map_err(store_error)
}

fn plan_for_operation(
    connection: &Connection,
    operation_id: OperationId,
) -> Result<ExtensionPlanRecord, M6Error> {
    let plan_id = connection
        .query_row(
            "SELECT plan_id FROM extension_plans WHERE apply_operation_id=?1",
            [operation_id.to_string()],
            |row| row.get::<_, String>(0),
        )
        .optional()
        .map_err(store_error)?
        .ok_or_else(|| error(M6ErrorCode::RecoveryRequired))?;
    get_plan_on(connection, PlanId::parse(&plan_id).map_err(|_| internal())?)
}

fn append_journal(
    transaction: &Transaction<'_>,
    plan: &ExtensionPlanRecord,
    operation_id: OperationId,
    phase: &str,
    now: i64,
) -> Result<(), M6Error> {
    transaction
        .execute(
            "INSERT INTO extension_filesystem_journal
             (operation_id, step, plan_id, extension_id, action, phase, state, evidence_json, updated_at_ms)
             SELECT ?1, COALESCE(MAX(step), 0)+1, ?2, ?3, ?4, ?5, 'completed', '{}', ?6
             FROM extension_filesystem_journal WHERE operation_id=?1",
            params![operation_id.to_string(), plan.plan_id.to_string(), plan.evidence.extension_id,
                    plan.action, phase, now],
        )
        .map_err(store_error)?;
    Ok(())
}

fn journal_has_phase(
    connection: &Connection,
    operation_id: OperationId,
    phase: &str,
) -> Result<bool, M6Error> {
    connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM extension_filesystem_journal
             WHERE operation_id=?1 AND phase=?2 AND state='completed')",
            params![operation_id.to_string(), phase],
            |row| row.get::<_, bool>(0),
        )
        .map_err(store_error)
}

fn finish_operation(
    transaction: &Transaction<'_>,
    operation_id: OperationId,
    state: &str,
    operation_error: Option<&str>,
    diagnostic_id: Option<&str>,
    now: i64,
) -> Result<Option<(PrincipalId, Revision, String)>, M6Error> {
    let (current_state, owner, kind): (String, String, String) = transaction
        .query_row(
            "SELECT state, owner_principal_id, kind FROM operations WHERE operation_id=?1
             AND kind IN ('extensions.install', 'extensions.update', 'extensions.uninstall')",
            [operation_id.to_string()],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()
        .map_err(store_error)?
        .ok_or_else(|| error(M6ErrorCode::RecoveryRequired))?;
    if matches!(current_state.as_str(), "succeeded" | "failed" | "cancelled") {
        return if current_state == state {
            Ok(None)
        } else {
            Err(error(M6ErrorCode::RecoveryRequired))
        };
    }
    let changed = transaction
        .execute(
            "UPDATE operations SET state=?1, revision=revision+1, error_code=?2,
             result_json=CASE WHEN ?1='succeeded' THEN '{}' ELSE NULL END,
             completed_at_ms=?3, updated_at_ms=?3, diagnostic_id=?5 WHERE operation_id=?4",
            params![
                state,
                operation_error,
                now,
                operation_id.to_string(),
                diagnostic_id
            ],
        )
        .map_err(store_error)?;
    if changed != 1 {
        return Err(error(M6ErrorCode::RecoveryRequired));
    }
    Ok(Some((
        PrincipalId::parse(owner).map_err(|_| internal())?,
        operation_revision(transaction, operation_id)?,
        kind,
    )))
}

fn operation_revision(
    connection: &Connection,
    operation_id: OperationId,
) -> Result<Revision, M6Error> {
    let revision: i64 = connection
        .query_row(
            "SELECT revision FROM operations WHERE operation_id=?1",
            [operation_id.to_string()],
            |row| row.get(0),
        )
        .map_err(store_error)?;
    Revision::new(nonnegative(revision).map_err(|_| internal())?).ok_or_else(internal)
}

fn insert_operation_event(
    transaction: &Transaction<'_>,
    owner: &PrincipalId,
    operation_id: OperationId,
    revision: Revision,
    kind: &str,
    now: i64,
) -> Result<(), M6Error> {
    transaction
        .execute(
            "INSERT INTO events
             (event_id, kind, aggregate_kind, aggregate_id, aggregate_revision,
              principal_id, occurred_at_ms, payload_json)
             VALUES (?1, ?2, 'operation', ?3, ?4, ?5, ?6, '{}')",
            params![
                OperationId::new().to_string(),
                kind,
                operation_id.to_string(),
                sqlite_revision(revision),
                owner.as_str(),
                now
            ],
        )
        .map_err(store_error)?;
    super::operation_logs::operation_edge(transaction, owner, operation_id, kind, "{}", now)
        .map_err(|error| unavailable().with_source(error))?;
    Ok(())
}

fn idempotent(
    transaction: &Connection,
    owner: &PrincipalId,
    method: &str,
    key: &IdempotencyKey,
) -> Result<Option<(String, String)>, M6Error> {
    transaction
        .query_row(
            "SELECT request_fingerprint, response_json FROM idempotency_records
             WHERE principal_id=?1 AND method=?2 AND idempotency_key=?3",
            params![owner.as_str(), method, key.as_str()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(store_error)
}

fn save_idempotent<T: Serialize>(
    transaction: &Transaction<'_>,
    owner: &PrincipalId,
    method: &str,
    key: &IdempotencyKey,
    fingerprint: &str,
    response: &T,
    now: i64,
) -> Result<(), M6Error> {
    transaction
        .execute(
            "INSERT INTO idempotency_records
             (principal_id, method, idempotency_key, request_fingerprint, state,
              response_json, created_at_ms)
             VALUES (?1, ?2, ?3, ?4, 'completed', ?5, ?6)",
            params![
                owner.as_str(),
                method,
                key.as_str(),
                fingerprint,
                serde_json::to_string(response).map_err(|_| internal())?,
                now
            ],
        )
        .map_err(store_error)?;
    Ok(())
}

fn transaction(connection: &mut Connection) -> Result<Transaction<'_>, M6Error> {
    connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(store_error)
}

fn json_row<T: for<'de> Deserialize<'de>>(row: &Row<'_>, index: usize) -> rusqlite::Result<T> {
    serde_json::from_str(&row.get::<_, String>(index)?).map_err(|_| invalid_query())
}

fn digest(value: Vec<u8>) -> rusqlite::Result<[u8; 32]> {
    value.try_into().map_err(|_| invalid_query())
}

fn row_revision(row: &Row<'_>, index: usize) -> rusqlite::Result<Revision> {
    Revision::new(nonnegative(row.get(index)?)?).ok_or_else(invalid_query)
}

fn optional_revision(value: Option<i64>) -> rusqlite::Result<Option<Revision>> {
    value
        .map(|value| Revision::new(nonnegative(value)?).ok_or_else(invalid_query))
        .transpose()
}

fn nonnegative(value: i64) -> rusqlite::Result<u64> {
    u64::try_from(value).map_err(|_| invalid_query())
}

fn sqlite_integer(value: u64) -> Result<i64, M6Error> {
    i64::try_from(value).map_err(|_| error(M6ErrorCode::InvalidInput))
}

fn sqlite_revision(value: Revision) -> i64 {
    i64::try_from(value.get()).expect("revision is bounded by i64")
}

fn data_disposition(value: ExtensionDataDisposition) -> &'static str {
    match value {
        ExtensionDataDisposition::RetainData => "retain_data",
        ExtensionDataDisposition::DeleteData => "delete_data",
    }
}

fn parse_desired(value: &str) -> rusqlite::Result<ExtensionDesiredState> {
    match value {
        "installed_disabled" => Ok(ExtensionDesiredState::InstalledDisabled),
        "enabled" => Ok(ExtensionDesiredState::Enabled),
        "uninstalling" => Ok(ExtensionDesiredState::Uninstalling),
        _ => Err(invalid_query()),
    }
}

fn parse_quarantine(value: &str) -> rusqlite::Result<ExtensionQuarantineState> {
    match value {
        "clear" => Ok(ExtensionQuarantineState::Clear),
        "quarantined" => Ok(ExtensionQuarantineState::Quarantined),
        _ => Err(invalid_query()),
    }
}

fn parse_runtime(value: &str) -> rusqlite::Result<ExtensionRuntimeState> {
    match value {
        "stopped" => Ok(ExtensionRuntimeState::Stopped),
        "starting" => Ok(ExtensionRuntimeState::Starting),
        "running" => Ok(ExtensionRuntimeState::Running),
        "stopping" => Ok(ExtensionRuntimeState::Stopping),
        "crashed" => Ok(ExtensionRuntimeState::Crashed),
        _ => Err(invalid_query()),
    }
}

fn error(code: M6ErrorCode) -> M6Error {
    M6Error::new(code)
}

fn internal() -> M6Error {
    error(M6ErrorCode::Internal)
}

fn store_error(source: rusqlite::Error) -> M6Error {
    error(M6ErrorCode::StoreUnavailable).with_source(source)
}

fn log_extension_target(id: &str) -> alcomd_application::LogTarget {
    alcomd_application::LogTarget {
        kind: "extension".to_owned(),
        id: Some(id.to_owned()),
        name: Some(id.to_owned()),
        path: None,
    }
}

pub(super) fn unavailable() -> M6Error {
    error(M6ErrorCode::StoreUnavailable)
}

fn invalid_query() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}

fn error_code(code: M6ErrorCode) -> &'static str {
    match code {
        M6ErrorCode::InvalidInput => "invalid_request",
        M6ErrorCode::PermissionDenied => "permission_denied",
        M6ErrorCode::ManifestInvalid => "extension_manifest_invalid",
        M6ErrorCode::PackageInvalid => "extension_package_invalid",
        M6ErrorCode::PackageUntrusted => "extension_package_untrusted",
        M6ErrorCode::AlreadyInstalled => "extension_already_installed",
        M6ErrorCode::NotInstalled => "extension_not_installed",
        M6ErrorCode::ProjectNotFound => "project_not_found",
        M6ErrorCode::Busy => "extension_busy",
        M6ErrorCode::DataChoiceRequired => "extension_data_choice_required",
        M6ErrorCode::TimedOut => "extension_timed_out",
        M6ErrorCode::Cancelled => "cancelled",
        M6ErrorCode::ApiUnsupported => "extension_api_unsupported",
        M6ErrorCode::SourceInvalid => "extension_source_invalid",
        M6ErrorCode::SourceUnavailable => "extension_source_unavailable",
        M6ErrorCode::IntegrityMismatch => "package_integrity_mismatch",
        M6ErrorCode::DownloadTooLarge => "package_download_too_large",
        M6ErrorCode::InstanceStale => "extension_instance_stale",
        M6ErrorCode::ResourceLimit => "extension_resource_limit",
        M6ErrorCode::Crashed => "extension_crashed",
        M6ErrorCode::Quarantined => "extension_quarantined",
        M6ErrorCode::PlanStale => "extension_plan_stale",
        M6ErrorCode::RecoveryRequired => "extension_recovery_required",
        M6ErrorCode::RevisionConflict => "revision_conflict",
        M6ErrorCode::IdempotencyConflict => "idempotency_conflict",
        M6ErrorCode::StoreUnavailable => "store_unavailable",
        M6ErrorCode::Internal => "internal_error",
    }
}

fn reject_tool_namespace_collision(
    db: &Connection,
    evidence: &ExtensionPackageEvidence,
) -> Result<(), M6Error> {
    if evidence.mcp_tools.is_empty() {
        return Ok(());
    }
    let prefix = alcomd_application::tool_public_name(&evidence.extension_id, "");
    let mut query = db
        .prepare("SELECT extension_id FROM extensions WHERE extension_id<>?1 ORDER BY extension_id")
        .map_err(store_error)?;
    let ids = query
        .query_map([&evidence.extension_id], |r| r.get::<_, String>(0))
        .map_err(store_error)?;
    for id in ids {
        if alcomd_application::tool_public_name(&id.map_err(store_error)?, "") == prefix {
            return Err(error(M6ErrorCode::PackageInvalid));
        }
    }
    Ok(())
}

fn installation_source(
    db: &Connection,
    owner: &PrincipalId,
    expected: &ExtensionRecord,
) -> Result<Option<ExtensionInstallationSource>, M6Error> {
    let current = get_extension(db, owner, &expected.extension_id)?;
    if current.package_digest != expected.package_digest || current.revision != expected.revision {
        return Err(error(M6ErrorCode::RevisionConflict));
    }
    Ok(current.evidence.remote_source.map(|v| v.summary()))
}

#[cfg(test)]
pub(super) fn seed_resource_provider(db: &Connection, id: &str, state: &str) {
    let version = Uuid::new_v4().to_string();
    let directory = Uuid::new_v4().to_string();
    db.execute("INSERT INTO extension_versions(version_id,extension_id,version,package_digest,archive_digest,live_package_locator,evidence_json,installed_at_ms)
        VALUES (?1,?2,'1.0.0',zeroblob(32),zeroblob(32),'fixture',json_object('extensionId',?2,'version','1.0.0'),1)",
        params![version,id]).expect("provider snapshot");
    db.execute("INSERT INTO extension_data_directories (directory_id,extension_id,current,created_at_ms) VALUES (?1,?2,1,1)",
        params![directory,id]).expect("provider data directory");
    db.execute("INSERT INTO extensions (extension_id,version_id,package_digest,data_directory_id,principal_id,desired_state,
            quarantine_state,lifecycle_generation,revision,installed_at_ms,updated_at_ms)
            VALUES (?1,?2,zeroblob(32),?3,'builtin:local-owner',?4,'clear',1,1,1,1)",
        params![id,version,directory,state]).expect("provider fixture");
}

impl M6Store for StateStoreHandle {
    async fn list_extensions(
        &self,
        owner: PrincipalId,
        cursor: Option<ExtensionCursor>,
        limit: u32,
    ) -> Result<ExtensionPage, M6Error> {
        self.request_worker(
            move |db| list_extensions(db, &owner, cursor.as_ref(), limit),
            unavailable,
        )
        .await
    }

    async fn get_extension(
        &self,
        owner: PrincipalId,
        extension_id: String,
    ) -> Result<ExtensionRecord, M6Error> {
        self.request_worker(
            move |db| get_extension(db, &owner, &extension_id),
            unavailable,
        )
        .await
    }

    async fn live_package_locator(
        &self,
        owner: PrincipalId,
        extension_id: String,
    ) -> Result<String, M6Error> {
        self.request_worker(
            move |db| live_package_locator(db, &owner, &extension_id),
            unavailable,
        )
        .await
    }

    async fn get_evidence(
        &self,
        owner: PrincipalId,
        extension_id: String,
    ) -> Result<ExtensionPackageEvidence, M6Error> {
        self.request_worker(
            move |db| get_extension(db, &owner, &extension_id).map(|e| e.evidence),
            unavailable,
        )
        .await
    }

    async fn follower_targets(&self) -> Result<Vec<ExtensionRuntimeTarget>, M6Error> {
        self.request_worker(|db| follower_targets(db), unavailable)
            .await
    }
    async fn set_run_mode(
        &self,
        instance: ExtensionInstance,
        mode: ExtensionRunMode,
    ) -> Result<(), M6Error> {
        self.request_worker(move |db| {
            let mode = serde_json::to_string(&mode).map_err(|_| error(M6ErrorCode::InvalidInput))?;
            let changed = db.execute("UPDATE extensions SET mode_override=json_extract(?1,'$')
                WHERE extension_id=?2 AND lifecycle_generation=?3 AND package_digest=?4
                AND desired_state='enabled' AND quarantine_state='clear'
                AND EXISTS(SELECT 1 FROM extension_instances WHERE extension_id=?2 AND instance_id=?5
                AND lifecycle_generation=?3 AND package_digest=?4 AND daemon_epoch=?6 AND runtime_state='running')",
                params![mode,instance.extension_id,sqlite_revision(instance.lifecycle_generation),
                    instance.package_digest.as_slice(),instance.instance_id,instance.daemon_epoch]).map_err(store_error)?;
            if changed != 1 {return Err(error(M6ErrorCode::InstanceStale));}
            Ok(())
        }, unavailable).await
    }

    async fn direct_receipt(
        &self,
        owner: PrincipalId,
        request: DirectExtensionRequest,
    ) -> Result<Option<ExtensionApplyOutcome>, M6Error> {
        self.request_worker(move |db| direct_receipt(db, &owner, &request), unavailable)
            .await
    }

    async fn accept_direct(
        &self,
        owner: PrincipalId,
        request: DirectExtensionRequest,
        draft: ExtensionInstallPlanDraft,
        now_ms: u64,
    ) -> Result<ExtensionApplyOutcome, M6Error> {
        self.request_worker(
            move |db| {
                let tx = transaction(db)?;
                if let Some(result) = direct_receipt(&tx, &owner, &request)? {
                    return Ok(result);
                }
                if draft.onboarding || draft.expected_revision.is_some() != request.update {
                    return Err(error(M6ErrorCode::InvalidInput));
                }
                // Persist recovery evidence only with the accepted task, never a pending preview.
                let plan = prepare_install_on(&tx, &owner, draft, now_ms, false)?;
                let result = accept_plan_on(
                    &tx,
                    &owner,
                    plan.plan_id,
                    &request.key,
                    now_ms,
                    Some(&request),
                )?;
                tx.commit().map_err(store_error)?;
                Ok(result)
            },
            unavailable,
        )
        .await
    }

    async fn create_install_plan(
        &self,
        owner: PrincipalId,
        draft: ExtensionInstallPlanDraft,
        now_ms: u64,
    ) -> Result<ExtensionPlanRecord, M6Error> {
        self.request_worker(
            move |db| create_install_plan(db, &owner, draft, now_ms),
            unavailable,
        )
        .await
    }

    async fn create_uninstall_plan(
        &self,
        owner: PrincipalId,
        draft: ExtensionUninstallPlanDraft,
        now_ms: u64,
    ) -> Result<ExtensionPlanRecord, M6Error> {
        self.request_worker(
            move |db| create_uninstall_plan(db, &owner, draft, now_ms),
            unavailable,
        )
        .await
    }

    async fn accept_plan(
        &self,
        owner: PrincipalId,
        plan_id: PlanId,
        key: IdempotencyKey,
        now_ms: u64,
    ) -> Result<ExtensionApplyOutcome, M6Error> {
        self.request_worker(
            move |db| accept_plan(db, &owner, plan_id, &key, now_ms),
            unavailable,
        )
        .await
    }

    async fn installation_source(
        &self,
        owner: PrincipalId,
        expected: ExtensionRecord,
    ) -> Result<Option<ExtensionInstallationSource>, M6Error> {
        self.request_worker(
            move |db| installation_source(db, &owner, &expected),
            unavailable,
        )
        .await
    }

    async fn get_plan(&self, plan_id: PlanId) -> Result<ExtensionPlanRecord, M6Error> {
        self.request_worker(move |db| get_plan_on(db, plan_id), unavailable)
            .await
    }

    async fn begin_apply(
        &self,
        operation_id: OperationId,
        now_ms: u64,
    ) -> Result<ExtensionPlanRecord, M6Error> {
        self.request_extension_write(move |db| begin_apply(db, operation_id, now_ms))
            .await
    }

    async fn append_filesystem_journal(
        &self,
        entry: ExtensionFilesystemJournalEntry,
    ) -> Result<(), M6Error> {
        self.request_worker(move |db| append_filesystem_journal(db, entry), unavailable)
            .await
    }

    async fn next_filesystem_journal_step(
        &self,
        operation_id: OperationId,
    ) -> Result<u64, M6Error> {
        self.request_worker(
            move |db| next_filesystem_journal_step(db, operation_id),
            unavailable,
        )
        .await
    }

    async fn filesystem_journal_has_phase(
        &self,
        operation_id: OperationId,
        phase: ExtensionJournalPhase,
    ) -> Result<bool, M6Error> {
        self.request_worker(
            move |db| filesystem_journal_has_phase(db, operation_id, phase),
            unavailable,
        )
        .await
    }

    async fn recover_operations(&self, now_ms: u64) -> Result<Vec<OperationId>, M6Error> {
        self.request_worker(move |db| recover_operations(db, now_ms), unavailable)
            .await
    }

    async fn finish_install(
        &self,
        operation_id: OperationId,
        live_locator: String,
        resources: ExtensionResources,
        now_ms: u64,
    ) -> Result<(), M6Error> {
        self.request_extension_write(move |db| {
            finish_install(db, operation_id, &live_locator, resources, now_ms)
        })
        .await
    }

    async fn finish_uninstall(
        &self,
        operation_id: OperationId,
        now_ms: u64,
    ) -> Result<(), M6Error> {
        self.request_extension_write(move |db| finish_uninstall(db, operation_id, now_ms))
            .await
    }

    async fn complete_operation(
        &self,
        operation_id: OperationId,
        now_ms: u64,
    ) -> Result<(), M6Error> {
        self.request_worker(
            move |db| complete_operation(db, operation_id, now_ms),
            unavailable,
        )
        .await
    }

    async fn fail_operation(
        &self,
        operation_id: OperationId,
        code: M6ErrorCode,
        diagnostic_id: String,
        now_ms: u64,
    ) -> Result<(), M6Error> {
        self.request_worker(
            move |db| fail_operation(db, operation_id, code, diagnostic_id, now_ms),
            unavailable,
        )
        .await
    }

    async fn set_desired(
        &self,
        owner: PrincipalId,
        extension_id: String,
        expected: Revision,
        key: IdempotencyKey,
        now_ms: u64,
        enable: Option<ExtensionEnableEvidence>,
    ) -> Result<ExtensionRecord, M6Error> {
        self.request_extension_write(move |db| {
            set_desired(db, &owner, &extension_id, expected, &key, now_ms, enable)
        })
        .await
    }

    async fn prepare_instance(
        &self,
        owner: PrincipalId,
        extension_id: String,
        daemon_epoch: String,
        now_ms: u64,
    ) -> Result<ExtensionInstance, M6Error> {
        self.request_extension_write(move |db| {
            prepare_instance(db, &owner, &extension_id, &daemon_epoch, now_ms)
        })
        .await
    }

    async fn mark_instance_running(
        &self,
        instance: ExtensionInstance,
        now_ms: u64,
    ) -> Result<(), M6Error> {
        self.request_extension_write(move |db| {
            let local = is_local_extension(db, &instance.extension_id)?;
            transition_instance(db, &instance, "running", now_ms)?;
            Ok(((), local))
        })
        .await
    }

    async fn mark_instance_stopped(
        &self,
        extension_id: String,
        _now_ms: u64,
    ) -> Result<(), M6Error> {
        self.request_extension_write(move |db| mark_instance_stopped(db, &extension_id))
            .await
    }

    async fn record_instance_crash(
        &self,
        instance: ExtensionInstance,
        reason: String,
        now_ms: u64,
    ) -> Result<ExtensionCrashDecision, M6Error> {
        self.request_extension_write(move |db| {
            record_instance_crash(db, &instance, &reason, now_ms)
        })
        .await
    }

    async fn recover_instances(
        &self,
        daemon_epoch: String,
        now_ms: u64,
    ) -> Result<Vec<ExtensionRuntimeTarget>, M6Error> {
        self.request_extension_write(move |db| recover_instances(db, &daemon_epoch, now_ms))
            .await
    }
}
