use alcomd_application::{
    ExtensionApplyOutcome, ExtensionCrashDecision, ExtensionCursor, ExtensionDataDisposition,
    ExtensionDataValue, ExtensionDataWriteResult, ExtensionDesiredState,
    ExtensionFilesystemJournalEntry, ExtensionGrantRecord, ExtensionInstallPlanDraft,
    ExtensionInstanceLease, ExtensionPackageEvidence, ExtensionPage, ExtensionPermissionGrant,
    ExtensionPermissionsCursor, ExtensionPermissionsPage, ExtensionPlanRecord,
    ExtensionProjectSummary, ExtensionQuarantineState, ExtensionRecord, ExtensionRuntimeState,
    ExtensionRuntimeTarget, ExtensionSourceKind, ExtensionStartContext, ExtensionUiProtocol,
    ExtensionUninstallPlanDraft, IdempotencyKey, M6Error, M6ErrorCode, OperationId, PlanId,
    PrincipalId, Revision,
};
use rusqlite::{Connection, OptionalExtension, Row, Transaction, TransactionBehavior, params};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PermissionEvidence {
    required: Vec<String>,
    optional: Vec<String>,
}

#[derive(Serialize, Deserialize)]
struct InterfaceEvidence {
    mcp_tools: Vec<alcomd_application::ExtensionEntryPreview>,
    cli_commands: Vec<alcomd_application::ExtensionEntryPreview>,
    resources: alcomd_application::ExtensionResourcePreview,
    required: Vec<String>,
    optional: Vec<String>,
}

// Registration binds delegated MCP principals to the same installation inventory
// as the local owner. Revocation terminates access while retaining ownership
// history so the owner can still manage packages installed by that client.
fn shares_local_inventory(connection: &Connection, caller: &PrincipalId) -> Result<bool, M6Error> {
    if caller == &PrincipalId::local_owner() {
        return Ok(true);
    }
    connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM mcp_clients WHERE principal_id=?1 AND revoked_at_ms IS NULL)",
        [caller.as_str()], |row| row.get(0)
    ).map_err(store_error)
}

fn visible_extension(
    connection: &Connection,
    caller: &PrincipalId,
    id: &str,
) -> Result<bool, M6Error> {
    connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM extensions WHERE extension_id=?1 AND
         (principal_id=?2 OR (?3 AND (principal_id=?4 OR principal_id IN (SELECT principal_id FROM mcp_clients)))))",
        params![id, caller.as_str(), shares_local_inventory(connection,caller)?, PrincipalId::local_owner().as_str()], |row| row.get(0)
    ).map_err(store_error)
}

pub(super) fn list_extensions(
    connection: &Connection,
    caller: &PrincipalId,
    cursor: Option<&ExtensionCursor>,
    limit: u32,
) -> Result<ExtensionPage, M6Error> {
    let mut statement = connection
        .prepare(
            "SELECT e.extension_id, e.version, e.api_major, e.package_digest,
                    e.publisher_fingerprint, e.desired_state,
                    e.quarantine_state, COALESCE(i.runtime_state, 'stopped'),
                    e.grant_revision, e.lifecycle_generation, e.revision, e.ui_protocol
             FROM extensions e
             LEFT JOIN extension_instances i ON i.extension_id=e.extension_id
             WHERE e.extension_id>?1 AND (e.principal_id=?3 OR (?4 AND (e.principal_id=?5 OR e.principal_id IN (SELECT principal_id FROM mcp_clients))))
             ORDER BY e.extension_id LIMIT ?2",
        )
        .map_err(store_error)?;
    let rows = statement
        .query_map(
            params![
                cursor.map_or("", ExtensionCursor::last_extension_id),
                i64::from(limit) + 1,
                caller.as_str(),
                shares_local_inventory(connection, caller)?,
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
            "SELECT e.extension_id, e.version, e.api_major, e.package_digest,
                    e.publisher_fingerprint, e.desired_state,
                    e.quarantine_state, COALESCE(i.runtime_state, 'stopped'),
                    e.grant_revision, e.lifecycle_generation, e.revision, e.ui_protocol
             FROM extensions e
             LEFT JOIN extension_instances i ON i.extension_id=e.extension_id
             WHERE e.extension_id=?1",
            [extension_id],
            load_extension_row,
        )
        .optional()
        .map_err(store_error)?
        .ok_or_else(|| error(M6ErrorCode::NotInstalled))
}

pub(super) fn list_permissions(
    connection: &mut Connection,
    owner: &PrincipalId,
    extension_id: &str,
    cursor: Option<&ExtensionPermissionsCursor>,
    limit: u32,
) -> Result<ExtensionPermissionsPage, M6Error> {
    if let Some(value) = cursor {
        value.validate()?;
    }
    if !(1..=1_000).contains(&limit)
        || cursor.is_some_and(|value| {
            value.extension_id != extension_id
                || !valid_scope(
                    extension_id,
                    &value.after.permission,
                    &value.after.resource_kind,
                    &value.after.resource_id,
                )
        })
    {
        return Err(error(M6ErrorCode::InvalidInput));
    }
    // A deferred read transaction pins the record, frozen install evidence and
    // active grants to one SQLite snapshot without creating query state.
    let transaction = connection
        .transaction_with_behavior(TransactionBehavior::Deferred)
        .map_err(store_error)?;
    let record = get_extension(&transaction, owner, extension_id)?;
    let (manifest_digest, component_digest, installed_at_ms) = transaction
        .query_row(
            "SELECT manifest_digest, component_digest, installed_at_ms FROM extensions
         WHERE extension_id=?1",
            [extension_id],
            |row| {
                Ok((
                    digest(row.get(0)?)?,
                    digest(row.get(1)?)?,
                    nonnegative(row.get(2)?)?,
                ))
            },
        )
        .map_err(store_error)?;
    if cursor.is_some_and(|value| {
        value.grant_revision != record.grant_revision
            || value.record_revision != record.revision
            || value.package_digest != record.package_digest
            || value.manifest_digest != manifest_digest
            || value.component_digest != component_digest
            || value.installed_at_ms != installed_at_ms
    }) {
        return Err(error(M6ErrorCode::RevisionConflict));
    }
    let (install_plan_id, declarations) =
        installed_permission_evidence(&transaction, owner, extension_id)?;
    if cursor.is_some_and(|value| value.install_plan_id != install_plan_id) {
        return Err(error(M6ErrorCode::RevisionConflict));
    }
    let mut grants = {
        let mut statement = transaction
            .prepare(
                "SELECT permission_name, resource_kind, resource_id FROM extension_grants
             WHERE extension_id=?1 AND state='granted'
               AND (permission_name, resource_kind, resource_id)>(?2, ?3, ?4)
             ORDER BY permission_name, resource_kind, resource_id LIMIT ?5",
            )
            .map_err(store_error)?;
        let rows = statement
            .query_map(
                params![
                    extension_id,
                    cursor.map_or("", |value| value.after.permission.as_str()),
                    cursor.map_or("", |value| value.after.resource_kind.as_str()),
                    cursor.map_or("", |value| value.after.resource_id.as_str()),
                    i64::from(limit) + 1,
                ],
                |row| {
                    Ok(ExtensionPermissionGrant {
                        permission: row.get(0)?,
                        resource_kind: row.get(1)?,
                        resource_id: row.get(2)?,
                    })
                },
            )
            .map_err(store_error)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(store_error)?
    };
    if grants.iter().any(|grant| {
        !valid_scope(
            extension_id,
            &grant.permission,
            &grant.resource_kind,
            &grant.resource_id,
        )
    }) {
        return Err(internal());
    }
    let next_cursor = if grants.len() > limit as usize {
        grants.truncate(limit as usize);
        grants
            .last()
            .cloned()
            .map(|after| ExtensionPermissionsCursor {
                extension_id: extension_id.to_owned(),
                grant_revision: record.grant_revision,
                record_revision: record.revision,
                package_digest: record.package_digest,
                manifest_digest,
                component_digest,
                installed_at_ms,
                install_plan_id,
                after,
            })
    } else {
        None
    };
    let page = ExtensionPermissionsPage {
        extension_id: extension_id.to_owned(),
        grant_revision: record.grant_revision,
        required_permissions: declarations.required,
        optional_permissions: declarations.optional,
        grants,
        next_cursor,
    };
    transaction.commit().map_err(store_error)?;
    Ok(page)
}

fn installed_permission_evidence(
    connection: &Connection,
    caller: &PrincipalId,
    extension_id: &str,
) -> Result<(PlanId, PermissionEvidence), M6Error> {
    if !visible_extension(connection, caller, extension_id)? {
        return Err(error(M6ErrorCode::NotInstalled));
    }
    let frozen = connection
        .query_row(
            "SELECT p.plan_id, p.requested_permissions_json
         FROM extensions e JOIN extension_plans p
           ON p.extension_id=e.extension_id AND p.owner_principal_id=e.principal_id
          AND p.action='install' AND p.state='applied'
          AND p.package_digest=e.package_digest AND p.manifest_digest=e.manifest_digest
          AND p.component_digest=e.component_digest AND p.version=e.version
          AND p.api_major=e.api_major AND p.publisher_fingerprint=e.publisher_fingerprint
          AND p.ui_protocol IS e.ui_protocol
         JOIN extension_filesystem_journal j ON j.operation_id=p.apply_operation_id
          AND j.phase='state_committed' AND j.state='completed'
         WHERE e.extension_id=?1 AND j.updated_at_ms>=e.installed_at_ms
         ORDER BY j.updated_at_ms DESC, j.step DESC, p.plan_id DESC LIMIT 1",
            [extension_id],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    json_row::<PermissionEvidence>(row, 1)?,
                ))
            },
        )
        .optional()
        .map_err(store_error)?
        .ok_or_else(|| error(M6ErrorCode::RecoveryRequired))?;
    let install_plan_id = PlanId::parse(&frozen.0).map_err(|_| internal())?;
    let declarations = frozen.1;
    if !valid_permission_declarations(&declarations.required)
        || !valid_permission_declarations(&declarations.optional)
    {
        return Err(internal());
    }
    Ok((install_plan_id, declarations))
}

fn require_extension_grants(
    connection: &Connection,
    owner: &PrincipalId,
    extension_id: &str,
) -> Result<(), M6Error> {
    let (_, declarations) = installed_permission_evidence(connection, owner, extension_id)?;
    for permission in declarations.required {
        let granted: bool = connection
            .query_row(
                "SELECT EXISTS(
                SELECT 1 FROM extension_grants g
                WHERE g.extension_id=?1 AND g.permission_name=?2 AND g.state='granted'
                  AND ((?2='background.run' AND g.resource_kind='Extension' AND g.resource_id=?1)
                    OR (?2<>'background.run' AND g.resource_kind='Global' AND g.resource_id='*'))
             )",
                params![extension_id, permission],
                |row| row.get(0),
            )
            .map_err(store_error)?;
        if !granted {
            return Err(error(M6ErrorCode::PermissionDenied));
        }
    }
    Ok(())
}

fn valid_permission_declarations(permissions: &[String]) -> bool {
    permissions.len() <= 64
        && permissions.iter().all(|permission| {
            !permission.is_empty()
                && permission.len() <= 128
                && permission.bytes().all(|byte| {
                    byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"._-".contains(&byte)
                })
        })
}

pub(super) fn live_package_locator(
    connection: &Connection,
    caller: &PrincipalId,
    extension_id: &str,
) -> Result<String, M6Error> {
    if !visible_extension(connection, caller, extension_id)? {
        return Err(error(M6ErrorCode::NotInstalled));
    }
    connection
        .query_row(
            "SELECT live_package_locator FROM extensions
             WHERE extension_id=?1",
            [extension_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(store_error)?
        .ok_or_else(|| error(M6ErrorCode::NotInstalled))
}

pub(super) fn has_background_authority(
    connection: &Connection,
    caller: &PrincipalId,
    extension_id: &str,
) -> Result<bool, M6Error> {
    if !visible_extension(connection, caller, extension_id)? {
        return Ok(false);
    }
    connection
        .query_row(
            "SELECT EXISTS(
                SELECT 1 FROM extensions e
                JOIN extension_grants g ON g.extension_id=e.extension_id
                WHERE e.extension_id=?1
                  AND e.desired_state='enabled' AND e.quarantine_state='clear'
                  AND g.permission_name='background.run'
                  AND g.resource_kind='Extension'
                  AND g.resource_id=e.extension_id
                  AND g.state='granted'
            )",
            [extension_id],
            |row| row.get(0),
        )
        .map_err(store_error)
}

pub(super) fn has_scoped_background_work(
    connection: &Connection,
    daemon_epoch: &str,
    now_ms: u64,
) -> Result<bool, M6Error> {
    connection
        .query_row(
            "SELECT EXISTS(
                SELECT 1 FROM extensions e JOIN extension_instances i USING (extension_id)
                WHERE i.daemon_epoch=?1
                  AND e.desired_state='enabled' AND e.quarantine_state='clear'
                  AND i.lifecycle_generation=e.lifecycle_generation
                  AND i.bound_grant_revision=e.grant_revision
                  AND i.lease_expires_at_ms>?2
                  AND (i.runtime_state='crashed' OR (i.runtime_state IN ('starting','running')
                       AND i.lease_cancelled=0))
                  AND EXISTS(SELECT 1 FROM extension_grants g WHERE g.extension_id=e.extension_id
                       AND g.permission_name='background.run' AND g.resource_kind='Extension'
                       AND g.resource_id=e.extension_id AND g.state='granted')
                  AND EXISTS(SELECT 1 FROM extension_grants g WHERE g.extension_id=e.extension_id
                       AND g.permission_name='local-ipc.connect' AND g.resource_kind='LocalIpcTarget'
                       AND g.state='granted')
                  AND EXISTS(SELECT 1 FROM extension_grants g WHERE g.extension_id=e.extension_id
                       AND g.permission_name='unity.sessions.read' AND g.resource_kind='Global'
                       AND g.resource_id='*' AND g.state='granted')
                  AND EXISTS(SELECT 1 FROM extension_grants g WHERE g.extension_id=e.extension_id
                       AND g.permission_name='projects.read' AND g.resource_kind='Global'
                       AND g.resource_id='*' AND g.state='granted')
            )",
            params![daemon_epoch, sqlite_integer(now_ms)?],
            |row| row.get(0),
        )
        .map_err(store_error)
}

pub(super) fn create_install_plan(
    connection: &mut Connection,
    owner: &PrincipalId,
    draft: ExtensionInstallPlanDraft,
    now_ms: u64,
) -> Result<ExtensionPlanRecord, M6Error> {
    let transaction = transaction(connection)?;
    let plan = create_install_plan_on(&transaction, owner, draft, now_ms)?;
    transaction.commit().map_err(store_error)?;
    Ok(plan)
}

fn create_install_plan_on(
    transaction: &Transaction<'_>,
    owner: &PrincipalId,
    draft: ExtensionInstallPlanDraft,
    now_ms: u64,
) -> Result<ExtensionPlanRecord, M6Error> {
    let permissions = serde_json::to_string(&PermissionEvidence {
        required: draft.evidence.required_permissions.clone(),
        optional: draft.evidence.optional_permissions.clone(),
    })
    .map_err(|_| internal())?;
    let interfaces = serde_json::to_string(&InterfaceEvidence {
        mcp_tools: draft.evidence.mcp_tools.clone(),
        cli_commands: draft.evidence.cli_commands.clone(),
        resources: draft.evidence.resources.clone(),
        required: draft.evidence.required_interfaces.clone(),
        optional: draft.evidence.optional_interfaces.clone(),
    })
    .map_err(|_| internal())?;
    if draft
        .evidence
        .installation_terms
        .as_ref()
        .is_some_and(|terms| !terms.valid())
    {
        return Err(error(M6ErrorCode::ManifestInvalid));
    }
    let unsupported: Vec<_> = draft
        .evidence
        .required_permissions
        .iter()
        .filter(|p| {
            p.as_str() == alcomd_application::LOCAL_IPC_PERMISSION
                || !alcomd_application::EXTENSION_PERMISSIONS.contains(&p.as_str())
        })
        .collect();
    if !unsupported.is_empty() {
        return Err(
            error(M6ErrorCode::ApiUnsupported).with_source(std::io::Error::other(format!(
                "unsupported required extension permissions: {unsupported:?}"
            ))),
        );
    }
    if (draft.evidence.source_kind == ExtensionSourceKind::RemoteExtensionSource)
        != draft.evidence.remote_source.is_some()
    {
        return Err(error(M6ErrorCode::InvalidInput));
    }
    let remote = draft
        .evidence
        .remote_source
        .as_ref()
        .map(serde_json::to_string)
        .transpose()
        .map_err(|_| internal())?;
    let terms = draft
        .evidence
        .installation_terms
        .as_ref()
        .map(serde_json::to_string)
        .transpose()
        .map_err(|_| internal())?;
    reject_tool_namespace_collision(transaction, &draft.evidence)?;
    let current = extension_revision(transaction, owner, &draft.evidence.extension_id)?;
    if transaction
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM extensions WHERE extension_id=?1)",
            [&draft.evidence.extension_id],
            |row| row.get::<_, bool>(0),
        )
        .map_err(store_error)?
    {
        return Err(error(M6ErrorCode::AlreadyInstalled));
    }
    if current != draft.expected_revision {
        return Err(error(M6ErrorCode::RevisionConflict));
    }
    let plan_id = PlanId::new();
    transaction
        .execute(
            "INSERT INTO extension_plans (
                plan_id, owner_principal_id, action, state, extension_id, version,
                api_major, profile_version, expected_revision,
                source_kind, source_locator, source_identity, package_digest, manifest_digest,
                component_digest, publisher_fingerprint,
                requested_permissions_json, requested_interfaces_json, data_disposition,
                plan_fingerprint, created_at_ms, ui_protocol, installation_terms_json, remote_source_json
             ) VALUES (?1, ?2, 'install', 'unapplied', ?3, ?4, ?5, ?6, ?7, ?8, ?9,
                       ?10, ?11, ?12, ?13, ?14, ?15, ?16, 'not_applicable', ?17, ?18, ?19, ?20, ?21)",
            params![
                plan_id.to_string(),
                owner.as_str(),
                draft.evidence.extension_id,
                draft.evidence.version,
                i64::from(draft.evidence.api_major),
                i64::from(draft.evidence.profile_version),
                draft.expected_revision.map(sqlite_revision),
                source_kind(draft.evidence.source_kind),
                draft.evidence.source_locator,
                draft.evidence.source_identity,
                draft.evidence.package_digest.as_slice(),
                draft.evidence.manifest_digest.as_slice(),
                draft.evidence.component_digest.as_slice(),
                draft.evidence.publisher_fingerprint,
                permissions,
                interfaces,
                draft.plan_fingerprint.as_slice(),
                sqlite_integer(now_ms)?,
                draft.evidence.ui_protocol.map(ExtensionUiProtocol::as_str),
                terms,
                remote
            ],
        )
        .map_err(store_error)?;
    let record = get_plan_on(transaction, plan_id)?;
    let path = std::path::Path::new(&draft.evidence.source_locator)
        .is_absolute()
        .then(|| draft.evidence.source_locator.clone());
    let target = alcomd_application::LogTarget {
        kind: "extension".to_owned(),
        id: Some(draft.evidence.extension_id.clone()),
        name: Some(draft.evidence.extension_id.clone()),
        path,
    };
    super::operation_logs::plan(
        transaction,
        owner,
        plan_id,
        "extensions.install",
        Some(target),
        now_ms,
        serde_json::json!({
            "planId": plan_id,
            "extensionId": record.evidence.extension_id,
            "version": record.evidence.version,
            "expectedRevision": record.expected_revision.map(|revision| revision.get()),
            "requiredPermissions": record.evidence.required_permissions,
            "optionalPermissions": record.evidence.optional_permissions,
            "requiredInterfaces": record.evidence.required_interfaces,
            "optionalInterfaces": record.evidence.optional_interfaces,
        }),
    )
    .map_err(|error| unavailable().with_source(error))?;
    Ok(record)
}

pub(super) fn create_uninstall_plan(
    connection: &mut Connection,
    owner: &PrincipalId,
    draft: ExtensionUninstallPlanDraft,
    now_ms: u64,
) -> Result<ExtensionPlanRecord, M6Error> {
    let transaction = transaction(connection)?;
    let current = get_extension(&transaction, owner, &draft.extension.extension_id)?;
    if current.revision != draft.extension.revision {
        return Err(error(M6ErrorCode::RevisionConflict));
    }
    let plan_id = PlanId::new();
    transaction
        .execute(
            "INSERT INTO extension_plans (
                plan_id, owner_principal_id, action, state, extension_id, version,
                api_major, profile_version, expected_revision,
                source_kind, package_digest, manifest_digest, component_digest,
                publisher_fingerprint, requested_permissions_json,
                requested_interfaces_json, data_disposition, plan_fingerprint, created_at_ms,
                ui_protocol
             ) SELECT ?1, ?2, 'uninstall', 'unapplied', e.extension_id, e.version,
                      e.api_major, 1, e.revision,
                      'not_applicable', e.package_digest, e.manifest_digest, e.component_digest,
                      e.publisher_fingerprint,
                      installed.requested_permissions_json,
                      installed.requested_interfaces_json,
                      ?3, ?4, ?5, e.ui_protocol
               FROM extensions e JOIN extension_plans installed
                 ON installed.plan_id=(
                    SELECT p.plan_id FROM extension_plans p
                    WHERE p.extension_id=e.extension_id AND p.action='install'
                      AND p.state='applied' AND p.package_digest=e.package_digest
                    ORDER BY p.created_at_ms DESC, p.plan_id DESC LIMIT 1
                 )
               WHERE e.extension_id=?6",
            params![
                plan_id.to_string(),
                owner.as_str(),
                data_disposition(draft.data_disposition),
                draft.plan_fingerprint.as_slice(),
                sqlite_integer(now_ms)?,
                current.extension_id
            ],
        )
        .map_err(store_error)?;
    let record = get_plan_on(&transaction, plan_id)?;
    let target = alcomd_application::LogTarget {
        kind: "extension".to_owned(),
        id: Some(current.extension_id.clone()),
        name: Some(current.extension_id),
        path: None,
    };
    super::operation_logs::plan(
        &transaction,
        owner,
        plan_id,
        "extensions.uninstall",
        Some(target),
        now_ms,
        serde_json::json!({
            "planId": plan_id,
            "extensionId": record.evidence.extension_id,
            "version": record.evidence.version,
            "expectedRevision": record.expected_revision.map(|revision| revision.get()),
            "dataDisposition": record.data_disposition,
        }),
    )
    .map_err(|error| unavailable().with_source(error))?;
    transaction.commit().map_err(store_error)?;
    Ok(record)
}

pub(super) fn get_plan(
    connection: &Connection,
    plan_id: PlanId,
) -> Result<ExtensionPlanRecord, M6Error> {
    get_plan_on(connection, plan_id)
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
             WHERE operation_id=?2 AND kind IN ('extensions.install', 'extensions.uninstall')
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
    let mut extension_changed = false;
    if plan.action == "uninstall"
        && !journal_has_phase(&transaction, operation_id, "grants_revoked")?
        && extension_revision(&transaction, &plan.owner, &plan.evidence.extension_id)?.is_some()
    {
        let changed = transaction
            .execute(
                "UPDATE extensions SET desired_state='uninstalling',
                 grant_revision=grant_revision+1, lifecycle_generation=lifecycle_generation+1,
                 revision=revision+1, updated_at_ms=?1
                 WHERE extension_id=?2 AND revision=?3",
                params![
                    now,
                    plan.evidence.extension_id,
                    plan.expected_revision.map(sqlite_revision)
                ],
            )
            .map_err(store_error)?;
        if changed != 1 {
            return Err(error(M6ErrorCode::RecoveryRequired));
        }
        notify_resource_change(&transaction, &plan.evidence.extension_id, now_ms)?;
        extension_changed = shares_local_inventory(&transaction, &plan.owner)?;
        transaction
            .execute(
                "DELETE FROM extension_grants WHERE extension_id=?1",
                [&plan.evidence.extension_id],
            )
            .map_err(store_error)?;
        append_journal(&transaction, &plan, operation_id, "grants_revoked", now)?;
        transaction
            .execute(
                "UPDATE extension_instances SET lease_cancelled=1,
                 runtime_state='stopping', updated_at_ms=?1 WHERE extension_id=?2",
                params![now, plan.evidence.extension_id],
            )
            .map_err(store_error)?;
        append_journal(&transaction, &plan, operation_id, "lease_revoked", now)?;
    }
    transaction.commit().map_err(store_error)?;
    Ok((plan, extension_changed))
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
    connection
        .execute(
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
             WHERE kind IN ('extensions.install', 'extensions.uninstall')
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

fn install_plan_fingerprint(plan: &ExtensionPlanRecord) -> String {
    plan.plan_fingerprint
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn validate_install_consent(
    plan: &ExtensionPlanRecord,
    consent: &alcomd_application::ExtensionInstallConsent,
) -> Result<(), M6Error> {
    if consent.plan_fingerprint != install_plan_fingerprint(plan) {
        return Err(error(M6ErrorCode::PlanStale));
    }
    if (plan.evidence.installation_terms.is_some() && !consent.installation_terms_accepted)
        || (!plan.evidence.required_permissions.is_empty()
            && !consent.required_permissions_accepted)
    {
        return Err(error(M6ErrorCode::PermissionDenied));
    }
    if plan.evidence.required_permissions.iter().any(|p| {
        p == alcomd_application::LOCAL_IPC_PERMISSION
            || !alcomd_application::EXTENSION_PERMISSIONS.contains(&p.as_str())
    }) {
        return Err(error(M6ErrorCode::ApiUnsupported));
    }
    Ok(())
}

pub(super) fn accept_plan(
    connection: &mut Connection,
    owner: &PrincipalId,
    plan_id: PlanId,
    consent: Option<alcomd_application::ExtensionInstallConsent>,
    key: &IdempotencyKey,
    now_ms: u64,
) -> Result<ExtensionApplyOutcome, M6Error> {
    let transaction = transaction(connection)?;
    let accepted = accept_plan_on(&transaction, owner, plan_id, consent, key, now_ms)?;
    transaction.commit().map_err(store_error)?;
    Ok(accepted)
}

fn accept_plan_on(
    transaction: &Transaction<'_>,
    owner: &PrincipalId,
    plan_id: PlanId,
    consent: Option<alcomd_application::ExtensionInstallConsent>,
    key: &IdempotencyKey,
    now_ms: u64,
) -> Result<ExtensionApplyOutcome, M6Error> {
    let plan = get_plan_on(transaction, plan_id)?;
    if plan.owner != *owner {
        return Err(error(M6ErrorCode::PermissionDenied));
    }
    let method = if plan.action == "install" {
        "extensions.applyInstall"
    } else {
        "extensions.applyUninstall"
    };
    let fingerprint = if plan.action == "install" {
        let consent = consent
            .as_ref()
            .ok_or_else(|| error(M6ErrorCode::InvalidInput))?;
        validate_install_consent(&plan, consent)?;
        serde_json::to_string(
            &serde_json::json!({"planId": plan_id.to_string(), "version": 1, "consent": consent}),
        )
        .map_err(|_| internal())?
    } else {
        if consent.is_some() {
            return Err(error(M6ErrorCode::InvalidInput));
        }
        format!("{{\"planId\":\"{plan_id}\",\"version\":1}}")
    };
    if let Some((saved, response)) = transaction
        .query_row(
            "SELECT request_fingerprint, response_json FROM idempotency_records
             WHERE principal_id=?1 AND method=?2 AND idempotency_key=?3",
            params![owner.as_str(), method, key.as_str()],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
        )
        .optional()
        .map_err(store_error)?
    {
        if saved != fingerprint {
            return Err(error(M6ErrorCode::IdempotencyConflict));
        }
        let mut outcome: ExtensionApplyOutcome =
            serde_json::from_str(&response).map_err(|_| internal())?;
        outcome.replayed = true;
        outcome.schedule = false;
        return Ok(outcome);
    }
    if plan.state != "unapplied" {
        return Err(error(M6ErrorCode::PlanStale));
    }
    let current = extension_revision(transaction, owner, &plan.evidence.extension_id)?;
    if current != plan.expected_revision {
        return Err(error(M6ErrorCode::PlanStale));
    }
    let operation_id = OperationId::new();
    let operation_kind = if plan.action == "install" {
        "extensions.install"
    } else {
        "extensions.uninstall"
    };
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
                fingerprint,
                operation_id.to_string(),
                response,
                now
            ],
        )
        .map_err(store_error)?;
    Ok(saved)
}

pub(super) fn finish_install(
    connection: &mut Connection,
    operation_id: OperationId,
    live_locator: &str,
    now_ms: u64,
) -> Result<(), M6Error> {
    let transaction = transaction(connection)?;
    let plan = plan_for_operation(&transaction, operation_id)?;
    if plan.action != "install" {
        return Err(internal());
    }
    let p = &plan.evidence;
    reject_tool_namespace_collision(&transaction, p)?;
    let now = sqlite_integer(now_ms)?;
    let existing = transaction
        .query_row(
            "SELECT version, api_major, package_digest, manifest_digest, component_digest,
                    publisher_fingerprint, principal_id, live_package_locator,
                    ui_protocol
             FROM extensions WHERE extension_id=?1",
            [&p.extension_id],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, Vec<u8>>(2)?,
                    row.get::<_, Vec<u8>>(3)?,
                    row.get::<_, Vec<u8>>(4)?,
                    row.get::<_, String>(5)?,
                    row.get::<_, String>(6)?,
                    row.get::<_, String>(7)?,
                    row.get::<_, Option<String>>(8)?,
                ))
            },
        )
        .optional()
        .map_err(store_error)?;
    if let Some(existing) = existing {
        if existing.0 != p.version
            || existing.1 != i64::from(p.api_major)
            || existing.2 != p.package_digest
            || existing.3 != p.manifest_digest
            || existing.4 != p.component_digest
            || existing.5 != p.publisher_fingerprint
            || existing.6 != plan.owner.as_str()
            || existing.7 != live_locator
            || existing.8.as_deref() != p.ui_protocol.map(ExtensionUiProtocol::as_str)
        {
            return Err(error(M6ErrorCode::RecoveryRequired));
        }
    } else {
        transaction
            .execute(
                "INSERT INTO extensions (
                extension_id, version, api_major, package_digest, manifest_digest,
                component_digest, publisher_fingerprint, principal_id,
                live_package_locator, desired_state, quarantine_state, grant_revision,
                lifecycle_generation, revision, ui_protocol, installed_at_ms, updated_at_ms
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9,
                       ?10, 'clear', 1, 1, 1, ?11, ?12, ?12)",
                params![
                    p.extension_id,
                    p.version,
                    i64::from(p.api_major),
                    p.package_digest.as_slice(),
                    p.manifest_digest.as_slice(),
                    p.component_digest.as_slice(),
                    p.publisher_fingerprint,
                    plan.owner.as_str(),
                    live_locator,
                    "installed_disabled",
                    p.ui_protocol.map(ExtensionUiProtocol::as_str),
                    now
                ],
            )
            .map_err(store_error)?;
    }
    // The install's initial grants are committed with its registry row. A replay
    // after state_committed must never restore grants the user has since revoked.
    let committed: bool = transaction.query_row("SELECT EXISTS(SELECT 1 FROM extension_filesystem_journal WHERE operation_id=?1 AND phase='state_committed' AND state='completed')", [operation_id.to_string()], |row| row.get(0)).map_err(store_error)?;
    if !committed {
        let request: String = transaction
            .query_row(
                "SELECT request_json FROM operations WHERE operation_id=?1",
                [operation_id.to_string()],
                |row| row.get(0),
            )
            .map_err(store_error)?;
        let request: serde_json::Value = serde_json::from_str(&request).map_err(|_| internal())?;
        let consent: alcomd_application::ExtensionInstallConsent =
            serde_json::from_value(request.get("consent").ok_or_else(internal)?.clone())
                .map_err(|_| internal())?;
        validate_install_consent(&plan, &consent)?;
        for permission in &p.required_permissions {
            let (kind, resource) = if permission == "background.run" {
                ("Extension", p.extension_id.as_str())
            } else {
                ("Global", "*")
            };
            transaction.execute("INSERT INTO extension_grants (extension_id, permission_name, resource_kind, resource_id, state, grant_revision, updated_at_ms) VALUES (?1,?2,?3,?4,'granted',1,?5)", params![p.extension_id, permission, kind, resource, now]).map_err(store_error)?;
        }
    }
    transaction
        .execute(
            "INSERT INTO extension_data_namespaces
             (extension_id, publisher_fingerprint, revision, key_count, total_value_bytes, updated_at_ms)
             VALUES (?1, ?2, 1, 0, 0, ?3) ON CONFLICT DO NOTHING",
            params![p.extension_id, p.publisher_fingerprint, now],
        )
        .map_err(store_error)?;
    append_journal(&transaction, &plan, operation_id, "state_committed", now)?;
    transaction.commit().map_err(store_error)
}

pub(super) fn finish_uninstall(
    connection: &mut Connection,
    operation_id: OperationId,
    now_ms: u64,
) -> Result<(), M6Error> {
    let transaction = transaction(connection)?;
    let plan = plan_for_operation(&transaction, operation_id)?;
    if plan.action != "uninstall" {
        return Err(internal());
    }
    let now = sqlite_integer(now_ms)?;
    transaction
        .execute(
            "DELETE FROM extension_grants WHERE extension_id=?1",
            [&plan.evidence.extension_id],
        )
        .map_err(store_error)?;
    transaction
        .execute(
            "DELETE FROM extension_instances WHERE extension_id=?1",
            [&plan.evidence.extension_id],
        )
        .map_err(store_error)?;
    if plan.data_disposition == Some(ExtensionDataDisposition::DeleteData) {
        transaction
            .execute(
                "DELETE FROM extension_data_namespaces
                 WHERE extension_id=?1 AND publisher_fingerprint=?2",
                params![
                    plan.evidence.extension_id,
                    plan.evidence.publisher_fingerprint
                ],
            )
            .map_err(store_error)?;
        append_journal(&transaction, &plan, operation_id, "data_deleted", now)?;
    }
    let resource_owner = PrincipalId::local_owner();
    crate::m3::remove_extension_repositories(
        &transaction,
        &resource_owner,
        &plan.evidence.extension_id,
    )
    .map_err(|cause| unavailable().with_source(cause))?;
    crate::project_templates::purge_extension_templates(
        &transaction,
        &resource_owner,
        &plan.evidence.extension_id,
    )
    .map_err(|cause| unavailable().with_source(cause))?;
    transaction
        .execute(
            "DELETE FROM extensions WHERE extension_id=?1",
            [&plan.evidence.extension_id],
        )
        .map_err(store_error)?;
    append_journal(&transaction, &plan, operation_id, "state_committed", now)?;
    transaction.commit().map_err(store_error)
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

#[allow(clippy::too_many_arguments)]
pub(super) fn set_grant(
    connection: &mut Connection,
    owner: &PrincipalId,
    extension_id: &str,
    permission: &str,
    resource_kind: &str,
    resource_id: &str,
    expected: Revision,
    key: &IdempotencyKey,
    grant: bool,
    now_ms: u64,
) -> Result<(ExtensionGrantRecord, bool), M6Error> {
    if !valid_scope(extension_id, permission, resource_kind, resource_id) {
        return Err(error(M6ErrorCode::ScopeDenied));
    }
    let transaction = transaction(connection)?;
    let method = if grant {
        "extensions.setGrant"
    } else {
        "extensions.revokeGrant"
    };
    let fingerprint = format!(
        "{{\"extensionId\":\"{extension_id}\",\"permission\":\"{permission}\",\"resourceId\":\"{resource_id}\",\"resourceKind\":\"{resource_kind}\",\"version\":1}}"
    );
    if let Some((saved, response)) = idempotent(&transaction, owner, method, key)? {
        if saved != fingerprint {
            return Err(error(M6ErrorCode::IdempotencyConflict));
        }
        let mut result: ExtensionGrantRecord =
            serde_json::from_str(&response).map_err(|_| internal())?;
        result.replayed = true;
        transaction.commit().map_err(store_error)?;
        return Ok((result, false));
    }
    let extension = get_extension(&transaction, owner, extension_id)?;
    let _ = installed_permission_evidence(&transaction, owner, extension_id)?;
    if extension.grant_revision != expected {
        return Err(error(M6ErrorCode::RevisionConflict));
    }
    let next = expected.checked_next().ok_or_else(internal)?;
    let interrupts_activation = !grant && matches!(permission, "background.run" | "projects.read"
        | alcomd_application::UNITY_SESSION_PERMISSION | alcomd_application::LOCAL_IPC_PERMISSION)
        && transaction.query_row(
            "SELECT EXISTS(SELECT 1 FROM extension_grants WHERE extension_id=?1 AND permission_name='local-ipc.connect' AND state='granted')",
            [extension_id], |row| row.get::<_, bool>(0),
        ).map_err(store_error)?;
    let now = sqlite_integer(now_ms)?;
    transaction
        .execute(
            "INSERT INTO extension_grants
             (extension_id, permission_name, resource_kind, resource_id, state, grant_revision, updated_at_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(extension_id, permission_name, resource_kind, resource_id)
             DO UPDATE SET state=excluded.state, grant_revision=excluded.grant_revision,
                           updated_at_ms=excluded.updated_at_ms",
            params![extension_id, permission, resource_kind, resource_id,
                    if grant { "granted" } else { "revoked" }, sqlite_revision(next), now],
        )
        .map_err(store_error)?;
    transaction
        .execute(
            "UPDATE extensions SET grant_revision=?1, revision=revision+1, updated_at_ms=?2,
             desired_state=CASE WHEN ?5 AND desired_state='enabled' THEN 'installed_disabled' ELSE desired_state END
             WHERE extension_id=?3 AND grant_revision=?4",
            params![
                sqlite_revision(next),
                now,
                extension_id,
                sqlite_revision(expected),
                interrupts_activation,
            ],
        )
        .map_err(store_error)?;
    transaction
        .execute(
            "UPDATE extension_instances SET lease_cancelled=1, updated_at_ms=?1
             WHERE extension_id=?2",
            params![now, extension_id],
        )
        .map_err(store_error)?;
    let result = ExtensionGrantRecord {
        extension_id: extension_id.to_owned(),
        permission: permission.to_owned(),
        resource_kind: resource_kind.to_owned(),
        resource_id: resource_id.to_owned(),
        granted: grant,
        grant_revision: next,
        replayed: false,
    };
    let mut log = super::operation_logs::CommittedStep::succeeded(
        "extensions.permission",
        if grant { "granted" } else { "revoked" },
        Some(log_extension_target(extension_id)),
    );
    log.details = Some(permission.to_owned());
    super::operation_logs::committed(&transaction, owner, now_ms, log)
        .map_err(|cause| unavailable().with_source(cause))?;
    save_idempotent(&transaction, owner, method, key, &fingerprint, &result, now)?;
    let changed = shares_local_inventory(&transaction, owner)?;
    transaction.commit().map_err(store_error)?;
    Ok((result, changed))
}

#[allow(clippy::too_many_arguments)]
pub(super) fn set_desired(
    connection: &mut Connection,
    owner: &PrincipalId,
    extension_id: &str,
    expected: Revision,
    key: &IdempotencyKey,
    enable: bool,
    now_ms: u64,
    activation: Option<alcomd_application::VerifiedExtensionActivation>,
    resources: Option<([u8; 32], alcomd_application::ExtensionResources)>,
) -> Result<(ExtensionRecord, bool), M6Error> {
    let transaction = transaction(connection)?;
    let method = if enable {
        "extensions.enable"
    } else {
        "extensions.disable"
    };
    let fingerprint = serde_json::json!({
        "extensionId": extension_id,
        "expectedRevision": expected.get(),
        "resourcePackageDigest": resources.as_ref().map(|(digest, _)| digest),
        "activation": activation.as_ref().map(|value| serde_json::json!({
            "packageDigest": value.package_digest,
            "targetScopes": value.target_scopes,
        })),
        "version": 1,
    })
    .to_string();
    if let Some((saved, response)) = idempotent(&transaction, owner, method, key)? {
        if saved != fingerprint {
            return Err(error(M6ErrorCode::IdempotencyConflict));
        }
        let result = serde_json::from_str(&response).map_err(|_| internal())?;
        transaction.commit().map_err(store_error)?;
        return Ok((result, false));
    }
    let current = get_extension(&transaction, owner, extension_id)?;
    if current.revision != expected {
        return Err(error(M6ErrorCode::RevisionConflict));
    }
    let now = sqlite_integer(now_ms)?;
    if let Some(activation) = activation {
        if !enable || current.package_digest != activation.package_digest {
            return Err(error(M6ErrorCode::RevisionConflict));
        }
        if !(1..=8).contains(&activation.target_scopes.len())
            || activation
                .target_scopes
                .iter()
                .any(|scope| !alcomd_application::valid_local_ipc_scope_key(scope))
        {
            return Err(error(M6ErrorCode::InvalidInput));
        }
        let next = current
            .grant_revision
            .get()
            .checked_add(1)
            .and_then(Revision::new)
            .ok_or_else(internal)?;
        let grants = [
            ("background.run", "Extension", extension_id),
            ("projects.read", "Global", "*"),
            (alcomd_application::UNITY_SESSION_PERMISSION, "Global", "*"),
        ]
        .into_iter()
        .chain(activation.target_scopes.iter().map(|scope| {
            (
                alcomd_application::LOCAL_IPC_PERMISSION,
                alcomd_application::LOCAL_IPC_RESOURCE_KIND,
                scope.as_str(),
            )
        }));
        for (permission, kind, resource) in grants {
            transaction.execute(
                "INSERT INTO extension_grants VALUES (?1,?2,?3,?4,'granted',?5,?6)
                 ON CONFLICT(extension_id,permission_name,resource_kind,resource_id) DO UPDATE
                 SET state='granted',grant_revision=excluded.grant_revision,updated_at_ms=excluded.updated_at_ms",
                params![extension_id, permission, kind, resource, sqlite_revision(next), now],
            ).map_err(store_error)?;
        }
        transaction
            .execute(
                "UPDATE extensions SET grant_revision=?1 WHERE extension_id=?2",
                params![sqlite_revision(next), extension_id],
            )
            .map_err(store_error)?;
    }
    if enable {
        require_extension_grants(&transaction, owner, extension_id)?;
    }
    let resource_owner = PrincipalId::local_owner();
    if let Some((digest, resources)) = &resources {
        if !enable || current.package_digest != *digest {
            return Err(error(M6ErrorCode::RevisionConflict));
        }
        crate::m3::stage_extension_repositories(
            &transaction,
            &resource_owner,
            extension_id,
            &resources.repositories,
            now_ms,
        )
        .map_err(|cause| unavailable().with_source(cause))?;
        crate::project_templates::publish_extension_templates(
            &transaction,
            &resource_owner,
            extension_id,
            &resources.templates,
            now_ms,
        )
        .map_err(|cause| unavailable().with_source(cause))?;
    }
    transaction
        .execute(
            "UPDATE extensions SET desired_state=?1,
             quarantine_state=CASE WHEN ?1='enabled' THEN 'clear' ELSE quarantine_state END,
             lifecycle_generation=lifecycle_generation+1,
             revision=revision+1, updated_at_ms=?2 WHERE extension_id=?3",
            params![
                if enable {
                    "enabled"
                } else {
                    "installed_disabled"
                },
                now,
                extension_id
            ],
        )
        .map_err(store_error)?;
    transaction
        .execute(
            "UPDATE extension_instances SET lease_cancelled=1, runtime_state='stopping', updated_at_ms=?1
             WHERE extension_id=?2",
            params![now, extension_id],
        )
        .map_err(store_error)?;
    let result = get_extension(&transaction, owner, extension_id)?;
    notify_resource_change(&transaction, extension_id, now_ms)?;
    super::operation_logs::committed(
        &transaction,
        owner,
        now_ms,
        super::operation_logs::CommittedStep::succeeded(
            method,
            if enable {
                "enable_requested"
            } else {
                "disable_requested"
            },
            Some(log_extension_target(extension_id)),
        ),
    )
    .map_err(|cause| unavailable().with_source(cause))?;
    save_idempotent(&transaction, owner, method, key, &fingerprint, &result, now)?;
    let changed = shares_local_inventory(&transaction, owner)?;
    transaction.commit().map_err(store_error)?;
    Ok((result, changed))
}

fn notify_resource_change(
    transaction: &Transaction<'_>,
    extension_id: &str,
    now_ms: u64,
) -> Result<(), M6Error> {
    let owner = PrincipalId::local_owner();
    crate::m3::notify_extension_repositories(transaction, &owner, extension_id, now_ms)
        .map_err(|cause| unavailable().with_source(cause))?;
    crate::project_templates::notify_extension_templates(transaction, &owner, extension_id, now_ms)
        .map_err(|cause| unavailable().with_source(cause))
}

pub(super) fn data_get(
    connection: &Connection,
    lease: &ExtensionInstanceLease,
    key: &str,
    now_ms: u64,
) -> Result<Option<ExtensionDataValue>, M6Error> {
    if !valid_data_key(key) {
        return Err(error(M6ErrorCode::InvalidInput));
    }
    validate_lease(connection, lease, now_ms)?;
    ensure_data_owner(connection, lease)?;
    namespace_value(
        connection,
        (&lease.extension_id, &lease.publisher_fingerprint),
        key,
    )
}

fn namespace_value(
    connection: &Connection,
    (extension_id, publisher_fingerprint): (&str, &str),
    key: &str,
) -> Result<Option<ExtensionDataValue>, M6Error> {
    connection
        .query_row(
            "SELECT i.value, i.key_revision, n.revision
             FROM extension_data_items i JOIN extension_data_namespaces n
             ON n.extension_id=i.extension_id AND n.publisher_fingerprint=i.publisher_fingerprint
             WHERE i.extension_id=?1 AND i.publisher_fingerprint=?2 AND i.key=?3",
            params![extension_id, publisher_fingerprint, key],
            |row| {
                Ok(ExtensionDataValue {
                    value: row.get(0)?,
                    key_revision: row_revision(row, 1)?,
                    namespace_revision: row_revision(row, 2)?,
                })
            },
        )
        .optional()
        .map_err(store_error)
}

pub(super) fn data_set(
    connection: &mut Connection,
    lease: &ExtensionInstanceLease,
    key: &str,
    value: &[u8],
    expected: Option<Revision>,
    now_ms: u64,
) -> Result<ExtensionDataWriteResult, M6Error> {
    if !valid_data_key(key) || value.len() > 65_536 {
        return Err(error(M6ErrorCode::InvalidInput));
    }
    let transaction = transaction(connection)?;
    validate_lease(&transaction, lease, now_ms)?;
    ensure_data_owner(&transaction, lease)?;
    let result = write_namespace_value(
        &transaction,
        (&lease.extension_id, &lease.publisher_fingerprint),
        key,
        value,
        expected,
        now_ms,
    )?;
    transaction.commit().map_err(store_error)?;
    Ok(result)
}

/// Imports bytes into the verified package's installed namespace without creating a guest lease.
pub(super) fn initialization_extension_value(
    connection: &mut Connection,
    extension_id: &str,
    package_digest: [u8; 32],
    key: &str,
    seed: Option<(&[u8], u64)>,
) -> Result<Option<Vec<u8>>, M6Error> {
    if !valid_data_key(key) || seed.is_some_and(|(value, _)| value.len() > 65_536) {
        return Err(error(M6ErrorCode::InvalidInput));
    }
    let transaction = transaction(connection)?;
    let owner = PrincipalId::local_owner();
    let record = get_extension(&transaction, &owner, extension_id)?;
    if record.package_digest != package_digest
        || record.runtime_state != ExtensionRuntimeState::Stopped
        || seed.is_some() && record.desired_state != ExtensionDesiredState::InstalledDisabled
    {
        return Err(error(M6ErrorCode::PermissionDenied));
    }
    let has_run: bool = transaction
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM extension_instances WHERE extension_id=?1)",
            [extension_id],
            |row| row.get(0),
        )
        .map_err(store_error)?;
    if has_run {
        return Err(error(M6ErrorCode::PermissionDenied));
    }
    let namespace = (extension_id, record.publisher_fingerprint.as_str());
    let current = namespace_value(&transaction, namespace, key)?.map(|item| item.value);
    let value = match seed {
        Some((value, now_ms)) => {
            if let Some(current) = current {
                if current != value {
                    return Err(error(M6ErrorCode::RevisionConflict));
                }
            } else {
                write_namespace_value(&transaction, namespace, key, value, None, now_ms)?;
            }
            Some(value.to_vec())
        }
        None => current,
    };
    transaction.commit().map_err(store_error)?;
    Ok(value)
}

fn write_namespace_value(
    transaction: &Transaction<'_>,
    (extension_id, publisher_fingerprint): (&str, &str),
    key: &str,
    value: &[u8],
    expected: Option<Revision>,
    now_ms: u64,
) -> Result<ExtensionDataWriteResult, M6Error> {
    let existing = transaction
        .query_row(
            "SELECT key_revision, length(value) FROM extension_data_items
             WHERE extension_id=?1 AND publisher_fingerprint=?2 AND key=?3",
            params![extension_id, publisher_fingerprint, key],
            |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)),
        )
        .optional()
        .map_err(store_error)?;
    match (existing, expected) {
        (None, None) => {}
        (Some((revision, _)), Some(expected)) if revision == sqlite_revision(expected) => {}
        _ => return Err(error(M6ErrorCode::RevisionConflict)),
    }
    let (old_bytes, next_key, key_delta) = match existing {
        Some((revision, bytes)) => (bytes, revision.checked_add(1).ok_or_else(internal)?, 0),
        None => (0, 1, 1),
    };
    let delta = i64::try_from(value.len()).map_err(|_| internal())? - old_bytes;
    let (count, total, namespace_revision) = transaction
        .query_row(
            "SELECT key_count, total_value_bytes, revision FROM extension_data_namespaces
             WHERE extension_id=?1 AND publisher_fingerprint=?2",
            params![extension_id, publisher_fingerprint],
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, i64>(2)?,
                ))
            },
        )
        .map_err(store_error)?;
    if count + key_delta > 1_024 || total + delta > 4_194_304 {
        return Err(error(M6ErrorCode::DataQuotaExceeded));
    }
    let next_namespace = namespace_revision.checked_add(1).ok_or_else(internal)?;
    let now = sqlite_integer(now_ms)?;
    transaction
        .execute(
            "INSERT INTO extension_data_items
             (extension_id, publisher_fingerprint, key, value, key_revision)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(extension_id, publisher_fingerprint, key)
             DO UPDATE SET value=excluded.value, key_revision=excluded.key_revision",
            params![extension_id, publisher_fingerprint, key, value, next_key],
        )
        .map_err(store_error)?;
    transaction
        .execute(
            "UPDATE extension_data_namespaces SET key_count=key_count+?1,
             total_value_bytes=total_value_bytes+?2, revision=?3, updated_at_ms=?4
             WHERE extension_id=?5 AND publisher_fingerprint=?6",
            params![
                key_delta,
                delta,
                next_namespace,
                now,
                extension_id,
                publisher_fingerprint
            ],
        )
        .map_err(store_error)?;
    Ok(ExtensionDataWriteResult {
        key_revision: Revision::new(u64::try_from(next_key).map_err(|_| internal())?)
            .ok_or_else(internal)?,
        namespace_revision: Revision::new(u64::try_from(next_namespace).map_err(|_| internal())?)
            .ok_or_else(internal)?,
    })
}

pub(super) fn data_delete(
    connection: &mut Connection,
    lease: &ExtensionInstanceLease,
    key: &str,
    expected: Revision,
    now_ms: u64,
) -> Result<ExtensionDataWriteResult, M6Error> {
    if !valid_data_key(key) {
        return Err(error(M6ErrorCode::InvalidInput));
    }
    let transaction = transaction(connection)?;
    validate_lease(&transaction, lease, now_ms)?;
    ensure_data_owner(&transaction, lease)?;
    let bytes: i64 = transaction
        .query_row(
            "SELECT length(value) FROM extension_data_items WHERE extension_id=?1
             AND publisher_fingerprint=?2 AND key=?3 AND key_revision=?4",
            params![
                lease.extension_id,
                lease.publisher_fingerprint,
                key,
                sqlite_revision(expected)
            ],
            |row| row.get(0),
        )
        .optional()
        .map_err(store_error)?
        .ok_or_else(|| error(M6ErrorCode::RevisionConflict))?;
    transaction
        .execute(
            "DELETE FROM extension_data_items WHERE extension_id=?1
             AND publisher_fingerprint=?2 AND key=?3",
            params![lease.extension_id, lease.publisher_fingerprint, key],
        )
        .map_err(store_error)?;
    let now = sqlite_integer(now_ms)?;
    transaction
        .execute(
            "UPDATE extension_data_namespaces SET key_count=key_count-1,
             total_value_bytes=total_value_bytes-?1, revision=revision+1, updated_at_ms=?2
             WHERE extension_id=?3 AND publisher_fingerprint=?4",
            params![bytes, now, lease.extension_id, lease.publisher_fingerprint],
        )
        .map_err(store_error)?;
    let namespace_revision: i64 = transaction
        .query_row(
            "SELECT revision FROM extension_data_namespaces WHERE extension_id=?1
             AND publisher_fingerprint=?2",
            params![lease.extension_id, lease.publisher_fingerprint],
            |row| row.get(0),
        )
        .map_err(store_error)?;
    transaction.commit().map_err(store_error)?;
    Ok(ExtensionDataWriteResult {
        key_revision: expected.checked_next().ok_or_else(internal)?,
        namespace_revision: Revision::new(
            u64::try_from(namespace_revision).map_err(|_| internal())?,
        )
        .ok_or_else(internal)?,
    })
}

pub(super) fn prepare_instance(
    connection: &mut Connection,
    owner: &PrincipalId,
    extension_id: &str,
    daemon_epoch: &str,
    now_ms: u64,
) -> Result<(ExtensionStartContext, bool), M6Error> {
    let transaction = transaction(connection)?;
    if !visible_extension(&transaction, owner, extension_id)? {
        return Err(error(M6ErrorCode::NotInstalled));
    }
    let (publisher, grant_revision, lifecycle_generation, locator): (String, i64, i64, String) =
        transaction
            .query_row(
                "SELECT publisher_fingerprint, grant_revision, lifecycle_generation,
                        live_package_locator
                 FROM extensions WHERE extension_id=?1
                 AND desired_state='enabled' AND quarantine_state='clear'
                 AND EXISTS (
                    SELECT 1 FROM extension_data_namespaces n
                    WHERE n.extension_id=extensions.extension_id
                      AND n.publisher_fingerprint=extensions.publisher_fingerprint
                 )",
                [extension_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional()
            .map_err(store_error)?
            .ok_or_else(|| error(M6ErrorCode::Quarantined))?;
    require_extension_grants(&transaction, owner, extension_id)?;
    let instance_id = OperationId::new().to_string();
    let lease_id = OperationId::new().to_string();
    let principal_id =
        PrincipalId::parse(format!("extension-instance:{instance_id}")).map_err(|_| internal())?;
    let expires_at_ms = now_ms.checked_add(60_000).ok_or_else(internal)?;
    let now = sqlite_integer(now_ms)?;
    transaction
        .execute(
            "INSERT INTO extension_instances (
                extension_id, instance_id, principal_id, bound_grant_revision,
                lifecycle_generation, daemon_epoch, runtime_state, lease_expires_at_ms,
                lease_cancelled, started_at_ms, updated_at_ms
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'starting', ?7, 0, NULL, ?8)
             ON CONFLICT(extension_id) DO UPDATE SET
                instance_id=excluded.instance_id, principal_id=excluded.principal_id,
                bound_grant_revision=excluded.bound_grant_revision,
                lifecycle_generation=excluded.lifecycle_generation,
                daemon_epoch=excluded.daemon_epoch, runtime_state='starting',
                lease_expires_at_ms=excluded.lease_expires_at_ms, lease_cancelled=0,
                started_at_ms=NULL, updated_at_ms=excluded.updated_at_ms",
            params![
                extension_id,
                instance_id,
                principal_id.as_str(),
                grant_revision,
                lifecycle_generation,
                daemon_epoch,
                sqlite_integer(expires_at_ms)?,
                now
            ],
        )
        .map_err(store_error)?;
    let component_path = std::path::PathBuf::from(locator)
        .join("component")
        .join("extension.wasm")
        .to_str()
        .map(ToOwned::to_owned)
        .ok_or_else(|| error(M6ErrorCode::RecoveryRequired))?;
    let context = ExtensionStartContext {
        lease: ExtensionInstanceLease {
            lease_id,
            extension_id: extension_id.to_owned(),
            instance_id,
            principal_id,
            publisher_fingerprint: publisher,
            grant_revision: Revision::new(nonnegative(grant_revision).map_err(|_| internal())?)
                .ok_or_else(internal)?,
            lifecycle_generation: Revision::new(
                nonnegative(lifecycle_generation).map_err(|_| internal())?,
            )
            .ok_or_else(internal)?,
            daemon_epoch: daemon_epoch.to_owned(),
            expires_at_ms,
        },
        component_path,
        background_integration: Default::default(),
        activation_kind: alcomd_application::ExtensionActivationKind::Background,
    };
    let changed = shares_local_inventory(&transaction, owner)?;
    transaction.commit().map_err(store_error)?;
    Ok((context, changed))
}

pub(super) fn mark_instance_running(
    connection: &mut Connection,
    lease: &ExtensionInstanceLease,
    now_ms: u64,
) -> Result<((), bool), M6Error> {
    let local = is_local_extension(connection, &lease.extension_id)?;
    let now = sqlite_integer(now_ms)?;
    let changed = connection
        .execute(
            "UPDATE extension_instances SET runtime_state='running', started_at_ms=?1,
             updated_at_ms=?1 WHERE extension_id=?2 AND instance_id=?3
             AND principal_id=?4 AND bound_grant_revision=?5 AND lifecycle_generation=?6
             AND daemon_epoch=?7 AND lease_expires_at_ms=?8 AND lease_cancelled=0
             AND runtime_state='starting'",
            params![
                now,
                lease.extension_id,
                lease.instance_id,
                lease.principal_id.as_str(),
                sqlite_revision(lease.grant_revision),
                sqlite_revision(lease.lifecycle_generation),
                lease.daemon_epoch,
                sqlite_integer(lease.expires_at_ms)?
            ],
        )
        .map_err(store_error)?;
    if changed == 1 {
        Ok(((), local))
    } else {
        Err(error(M6ErrorCode::InstanceStale))
    }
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

pub(super) fn renew_instance(
    connection: &mut Connection,
    lease: &ExtensionInstanceLease,
    now_ms: u64,
) -> Result<ExtensionInstanceLease, M6Error> {
    let expires_at_ms = now_ms.checked_add(60_000).ok_or_else(internal)?;
    let changed = connection
        .execute(
            "UPDATE extension_instances SET lease_expires_at_ms=?1, updated_at_ms=?2
             WHERE extension_id=?3 AND instance_id=?4 AND principal_id=?5
             AND bound_grant_revision=?6 AND lifecycle_generation=?7 AND daemon_epoch=?8
             AND lease_expires_at_ms=?9 AND lease_cancelled=0 AND runtime_state='running'",
            params![
                sqlite_integer(expires_at_ms)?,
                sqlite_integer(now_ms)?,
                lease.extension_id,
                lease.instance_id,
                lease.principal_id.as_str(),
                sqlite_revision(lease.grant_revision),
                sqlite_revision(lease.lifecycle_generation),
                lease.daemon_epoch,
                sqlite_integer(lease.expires_at_ms)?
            ],
        )
        .map_err(store_error)?;
    if changed != 1 {
        return Err(error(M6ErrorCode::InstanceStale));
    }
    let mut renewed = lease.clone();
    renewed.expires_at_ms = expires_at_ms;
    Ok(renewed)
}

pub(super) fn record_instance_crash(
    connection: &mut Connection,
    lease: &ExtensionInstanceLease,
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
    let local = is_local_extension(connection, &lease.extension_id)?;
    let transaction = transaction(connection)?;
    let current: bool = transaction
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM extension_instances
             WHERE extension_id=?1 AND instance_id=?2 AND principal_id=?3
             AND bound_grant_revision=?4 AND lifecycle_generation=?5 AND daemon_epoch=?6)",
            params![
                lease.extension_id,
                lease.instance_id,
                lease.principal_id.as_str(),
                sqlite_revision(lease.grant_revision),
                sqlite_revision(lease.lifecycle_generation),
                lease.daemon_epoch
            ],
            |row| row.get(0),
        )
        .map_err(store_error)?;
    if !current {
        return Err(error(M6ErrorCode::InstanceStale));
    }
    transaction
        .execute(
            "UPDATE extension_instances SET runtime_state='crashed', lease_cancelled=1,
             updated_at_ms=?1 WHERE extension_id=?2 AND instance_id=?3",
            params![
                sqlite_integer(now_ms)?,
                lease.extension_id,
                lease.instance_id
            ],
        )
        .map_err(store_error)?;
    let mut evidence = {
        let mut statement = transaction
            .prepare(
                "SELECT occurred_at_ms, reason_code FROM extension_crashes
                 WHERE extension_id=?1 ORDER BY sequence",
            )
            .map_err(store_error)?;
        statement
            .query_map([&lease.extension_id], |row| {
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
            [&lease.extension_id],
        )
        .map_err(store_error)?;
    for (index, (occurred_at_ms, reason_code)) in evidence.iter().enumerate() {
        transaction
            .execute(
                "INSERT INTO extension_crashes
                 (extension_id, sequence, occurred_at_ms, reason_code)
                 VALUES (?1, ?2, ?3, ?4)",
                params![
                    lease.extension_id,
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
            [&lease.extension_id],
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
                params![sqlite_integer(now_ms)?, lease.extension_id],
            )
            .map_err(store_error)?;
        transaction
            .execute(
                "DELETE FROM extension_instances WHERE extension_id=?1",
                [&lease.extension_id],
            )
            .map_err(store_error)?;
        notify_resource_change(&transaction, &lease.extension_id, now_ms)?;
    }
    transaction.commit().map_err(store_error)?;
    let restart_delay_ms =
        if desired_state != "enabled" || quarantine_state != "clear" || should_quarantine {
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
                extension_id: lease.extension_id.clone(),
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
         ON e.extension_id=i.extension_id WHERE (e.principal_id=?1 OR e.principal_id IN (SELECT principal_id FROM mcp_clients)) AND i.daemon_epoch<>?2
         AND i.runtime_state IN ('starting', 'running', 'stopping'))",
            params![PrincipalId::LOCAL_OWNER, daemon_epoch],
            |row| row.get::<_, bool>(0),
        )
        .map_err(store_error)?;
    transaction
        .execute(
            "UPDATE extension_instances SET runtime_state='crashed', lease_cancelled=1,
             updated_at_ms=?1 WHERE daemon_epoch<>?2
             AND runtime_state IN ('starting', 'running', 'stopping')",
            params![sqlite_integer(now_ms)?, daemon_epoch],
        )
        .map_err(store_error)?;
    let mut statement = transaction
        .prepare(
            "SELECT e.extension_id, e.principal_id FROM extensions e
             WHERE e.desired_state='enabled'
             AND e.quarantine_state='clear'
             AND EXISTS(SELECT 1 FROM extension_grants g WHERE g.extension_id=e.extension_id
                 AND g.permission_name='background.run' AND g.resource_kind='Extension'
                 AND g.resource_id=e.extension_id AND g.state='granted')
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
    drop(statement);
    transaction.commit().map_err(store_error)?;
    Ok((extensions, local_changed))
}

pub(super) fn project_summary(
    connection: &Connection,
    lease: &ExtensionInstanceLease,
    project_id: &str,
    now_ms: u64,
) -> Result<ExtensionProjectSummary, M6Error> {
    validate_lease(connection, lease, now_ms)?;
    let granted: bool = connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM extension_grants WHERE extension_id=?1
             AND permission_name='projects.read' AND resource_kind='Global'
             AND resource_id='*' AND state='granted')",
            params![lease.extension_id],
            |row| row.get(0),
        )
        .map_err(store_error)?;
    if !granted {
        return Err(error(M6ErrorCode::ScopeDenied));
    }
    connection
        .query_row(
            "SELECT root_path, project_type, unity_version, revision FROM projects
             WHERE project_id=?1 AND owner_principal_id=?2",
            params![project_id, PrincipalId::LOCAL_OWNER],
            |row| {
                let root: String = row.get(0)?;
                let project_type: String = row.get(1)?;
                Ok(ExtensionProjectSummary {
                    project_id: project_id.to_owned(),
                    display_name: std::path::Path::new(&root)
                        .file_name()
                        .and_then(|value| value.to_str())
                        .unwrap_or("Project")
                        .chars()
                        .take(120)
                        .collect(),
                    kind: if project_type.starts_with("upm-") {
                        "upm"
                    } else if matches!(project_type.as_str(), "avatars" | "worlds" | "vpm-starter")
                    {
                        "vpm"
                    } else {
                        "unknown"
                    }
                    .to_owned(),
                    unity_version: Some(row.get(2)?),
                    revision: row_revision(row, 3)?,
                })
            },
        )
        .optional()
        .map_err(store_error)?
        .ok_or_else(|| error(M6ErrorCode::ProjectNotFound))
}

fn get_plan_on(connection: &Connection, plan_id: PlanId) -> Result<ExtensionPlanRecord, M6Error> {
    connection
        .query_row(
            "SELECT plan_id, owner_principal_id, action, state, extension_id, version,
                    api_major, profile_version, expected_revision, source_kind,
                    COALESCE(source_locator, ''),
                    COALESCE(source_identity, X''), package_digest, manifest_digest,
                    component_digest, publisher_fingerprint,
                    requested_permissions_json, requested_interfaces_json, data_disposition,
                    plan_fingerprint, apply_operation_id, created_at_ms, ui_protocol, installation_terms_json, remote_source_json
             FROM extension_plans WHERE plan_id=?1",
            [plan_id.to_string()],
            load_plan_row,
        )
        .optional()
        .map_err(store_error)?
        .ok_or_else(|| error(M6ErrorCode::PlanStale))
}

fn load_plan_row(row: &Row<'_>) -> rusqlite::Result<ExtensionPlanRecord> {
    let permissions: PermissionEvidence = json_row(row, 16)?;
    let interfaces: InterfaceEvidence = json_row(row, 17)?;
    Ok(ExtensionPlanRecord {
        plan_id: PlanId::parse(&row.get::<_, String>(0)?).map_err(|_| invalid_query())?,
        owner: PrincipalId::parse(row.get::<_, String>(1)?).map_err(|_| invalid_query())?,
        action: row.get(2)?,
        state: row.get(3)?,
        evidence: ExtensionPackageEvidence {
            extension_id: row.get(4)?,
            version: row.get(5)?,
            api_major: u32::try_from(row.get::<_, i64>(6)?).map_err(|_| invalid_query())?,
            profile_version: u32::try_from(row.get::<_, i64>(7)?).map_err(|_| invalid_query())?,
            source_kind: parse_source_kind(&row.get::<_, String>(9)?)?,
            source_locator: row.get(10)?,
            source_identity: row.get(11)?,
            package_digest: digest(row.get(12)?)?,
            manifest_digest: digest(row.get(13)?)?,
            component_digest: digest(row.get(14)?)?,
            publisher_fingerprint: row.get(15)?,
            required_permissions: permissions.required,
            optional_permissions: permissions.optional,
            mcp_tools: interfaces.mcp_tools,
            cli_commands: interfaces.cli_commands,
            resources: interfaces.resources,
            required_interfaces: interfaces.required,
            optional_interfaces: interfaces.optional,
            ui_protocol: parse_ui_protocol(row.get(22)?)?,
            remote_source: row
                .get::<_, Option<String>>(24)?
                .map(|v| serde_json::from_str(&v).map_err(|_| invalid_query()))
                .transpose()?,
            installation_terms: row
                .get::<_, Option<String>>(23)?
                .map(|value| serde_json::from_str(&value).map_err(|_| invalid_query()))
                .transpose()?,
        },
        expected_revision: optional_revision(row.get(8)?)?,
        data_disposition: parse_disposition(&row.get::<_, String>(18)?)?,
        plan_fingerprint: digest(row.get(19)?)?,
        apply_operation_id: row
            .get::<_, Option<String>>(20)?
            .map(|value| OperationId::parse(&value).map_err(|_| invalid_query()))
            .transpose()?,
        created_at_ms: nonnegative(row.get(21)?)?,
    })
}

fn load_extension_row(row: &Row<'_>) -> rusqlite::Result<ExtensionRecord> {
    Ok(ExtensionRecord {
        extension_id: row.get(0)?,
        version: row.get(1)?,
        api_major: u32::try_from(row.get::<_, i64>(2)?).map_err(|_| invalid_query())?,
        package_digest: digest(row.get(3)?)?,
        publisher_fingerprint: row.get(4)?,
        desired_state: parse_desired(&row.get::<_, String>(5)?)?,
        quarantine_state: parse_quarantine(&row.get::<_, String>(6)?)?,
        runtime_state: parse_runtime(&row.get::<_, String>(7)?)?,
        grant_revision: row_revision(row, 8)?,
        lifecycle_generation: row_revision(row, 9)?,
        revision: row_revision(row, 10)?,
        ui_protocol: parse_ui_protocol(row.get(11)?)?,
    })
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
             AND kind IN ('extensions.install', 'extensions.uninstall')",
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

pub(super) fn validate_lease(
    connection: &Connection,
    lease: &ExtensionInstanceLease,
    now_ms: u64,
) -> Result<(), M6Error> {
    let valid: i64 = connection
        .query_row(
            "SELECT count(*) FROM extension_instances i JOIN extensions e USING(extension_id)
             WHERE i.extension_id=?1 AND i.instance_id=?2 AND i.principal_id=?3
             AND e.publisher_fingerprint=?4 AND i.bound_grant_revision=?5
             AND i.lifecycle_generation=?6 AND i.daemon_epoch=?7
             AND i.lease_expires_at_ms=?8 AND i.lease_expires_at_ms>?9
             AND i.lease_cancelled=0 AND i.runtime_state='running'",
            params![
                lease.extension_id,
                lease.instance_id,
                lease.principal_id.as_str(),
                lease.publisher_fingerprint,
                sqlite_revision(lease.grant_revision),
                sqlite_revision(lease.lifecycle_generation),
                lease.daemon_epoch,
                sqlite_integer(lease.expires_at_ms)?,
                sqlite_integer(now_ms)?
            ],
            |row| row.get(0),
        )
        .map_err(store_error)?;
    if valid == 1 {
        Ok(())
    } else {
        Err(error(M6ErrorCode::InstanceStale))
    }
}

fn ensure_data_owner(
    connection: &Connection,
    lease: &ExtensionInstanceLease,
) -> Result<(), M6Error> {
    let fingerprints = connection
        .query_row(
            "SELECT count(*), SUM(CASE WHEN publisher_fingerprint=?2 THEN 1 ELSE 0 END)
             FROM extension_data_namespaces WHERE extension_id=?1",
            params![lease.extension_id, lease.publisher_fingerprint],
            |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)),
        )
        .map_err(store_error)?;
    if fingerprints.0 > 0 && fingerprints.1 == 0 {
        Err(error(M6ErrorCode::DataOwnerMismatch))
    } else {
        Ok(())
    }
}

fn idempotent(
    transaction: &Transaction<'_>,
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

fn valid_scope(extension_id: &str, permission: &str, kind: &str, id: &str) -> bool {
    (permission == "background.run" && kind == "Extension" && id == extension_id)
        || (alcomd_application::EXTENSION_GLOBAL_PERMISSIONS.contains(&permission)
            && kind == "Global"
            && id == "*")
        || (permission == alcomd_application::LOCAL_IPC_PERMISSION
            && kind == alcomd_application::LOCAL_IPC_RESOURCE_KIND
            && alcomd_application::valid_local_ipc_scope_key(id))
}

pub(super) fn require_background_integration_grant(
    connection: &Connection,
    lease: &ExtensionInstanceLease,
    target_scope: Option<&str>,
    now_ms: u64,
) -> Result<(), M6Error> {
    validate_lease(connection, lease, now_ms)?;
    let (permission, kind, resource) = match target_scope {
        Some(scope) if alcomd_application::valid_local_ipc_scope_key(scope) => (
            alcomd_application::LOCAL_IPC_PERMISSION,
            alcomd_application::LOCAL_IPC_RESOURCE_KIND,
            scope,
        ),
        Some(_) => return Err(error(M6ErrorCode::ScopeDenied)),
        None => (alcomd_application::UNITY_SESSION_PERMISSION, "Global", "*"),
    };
    let allowed: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM extension_grants
          WHERE extension_id=?1 AND permission_name='background.run' AND resource_kind='Extension'
            AND resource_id=?1 AND state='granted') AND EXISTS(SELECT 1 FROM extension_grants
          WHERE extension_id=?1 AND permission_name=?2 AND resource_kind=?3 AND resource_id=?4 AND state='granted')",
        params![lease.extension_id, permission, kind, resource], |row| row.get(0),
    ).map_err(store_error)?;
    if allowed {
        Ok(())
    } else {
        Err(error(M6ErrorCode::PermissionDenied))
    }
}

fn valid_data_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 128
        && key.is_ascii()
        && key == key.to_ascii_lowercase()
        && !key.contains("//")
        && !key
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..")
        && key.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"._-/".contains(&byte)
        })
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

fn source_kind(value: ExtensionSourceKind) -> &'static str {
    match value {
        ExtensionSourceKind::NotApplicable => "not_applicable",
        ExtensionSourceKind::LocalOwnerSelected => "local_owner_selected",
        ExtensionSourceKind::FirstPartyPackaged => "first_party_packaged",
        ExtensionSourceKind::RemoteExtensionSource => "remote_extension_source",
    }
}

fn parse_source_kind(value: &str) -> rusqlite::Result<ExtensionSourceKind> {
    match value {
        "not_applicable" => Ok(ExtensionSourceKind::NotApplicable),
        "local_owner_selected" => Ok(ExtensionSourceKind::LocalOwnerSelected),
        "first_party_packaged" => Ok(ExtensionSourceKind::FirstPartyPackaged),
        "remote_extension_source" => Ok(ExtensionSourceKind::RemoteExtensionSource),
        _ => Err(invalid_query()),
    }
}

fn parse_ui_protocol(value: Option<String>) -> rusqlite::Result<Option<ExtensionUiProtocol>> {
    match value.as_deref() {
        None => Ok(None),
        Some("portable-v1") => Ok(Some(ExtensionUiProtocol::PortableV1)),
        Some(_) => Err(invalid_query()),
    }
}

fn data_disposition(value: ExtensionDataDisposition) -> &'static str {
    match value {
        ExtensionDataDisposition::RetainData => "retain_data",
        ExtensionDataDisposition::DeleteData => "delete_data",
    }
}

fn parse_disposition(value: &str) -> rusqlite::Result<Option<ExtensionDataDisposition>> {
    match value {
        "not_applicable" => Ok(None),
        "retain_data" => Ok(Some(ExtensionDataDisposition::RetainData)),
        "delete_data" => Ok(Some(ExtensionDataDisposition::DeleteData)),
        _ => Err(invalid_query()),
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
        M6ErrorCode::SignatureInvalid => "extension_signature_invalid",
        M6ErrorCode::AlreadyInstalled => "extension_already_installed",
        M6ErrorCode::NotInstalled => "extension_not_installed",
        M6ErrorCode::ProjectNotFound => "project_not_found",
        M6ErrorCode::ScopeDenied => "extension_scope_denied",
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
        M6ErrorCode::DataQuotaExceeded => "extension_data_quota_exceeded",
        M6ErrorCode::DataOwnerMismatch => "extension_data_owner_mismatch",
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

pub(super) fn installation_source(
    connection: &mut Connection,
    owner: &PrincipalId,
    expected: &ExtensionRecord,
) -> Result<Option<alcomd_application::ExtensionInstallationSource>, M6Error> {
    let tx = transaction(connection)?;
    let current = get_extension(&tx, owner, &expected.extension_id)?;
    if current.package_digest != expected.package_digest
        || current.publisher_fingerprint != expected.publisher_fingerprint
        || current.version != expected.version
    {
        return Err(error(M6ErrorCode::RevisionConflict));
    }
    let (id, _) = installed_permission_evidence(&tx, owner, &expected.extension_id)?;
    let plan = get_plan_on(&tx, id)?;
    let result = plan.evidence.remote_source.map(|v| v.summary());
    tx.commit().map_err(store_error)?;
    Ok(result)
}
