use std::collections::BTreeSet;

use alcomd_application::{
    IdempotencyKey, LogTarget, Permission, PrincipalId, ProjectCreateError, ProjectCreateErrorCode,
    ProjectTemplateDeclaration, ProjectTemplatePage, ProjectTemplateRecord, ProjectTemplateRef,
    ResourceOrigin, ResourceProvider,
};
use rusqlite::{Connection, OptionalExtension, Row, Transaction, params};
use uuid::Uuid;

use super::operation_logs::{self, CommittedStep};
use super::project_create::{begin, db_error, integer, internal};

const MAX_DECLARATION_BYTES: usize = 24 * 1024;
const VISIBLE: &str = "(extension_id IS NULL OR EXISTS (
    SELECT 1 FROM extensions active WHERE active.extension_id=project_templates.extension_id
    AND active.desired_state='enabled' AND active.quarantine_state='clear'))";

pub(super) fn archive_references(
    connection: &Connection,
) -> Result<BTreeSet<String>, ProjectCreateError> {
    let mut statement = connection
        .prepare("SELECT DISTINCT json_extract(declaration_json,'$.archiveSha256') FROM project_templates")
        .map_err(db_error)?;
    let mut referenced = statement
        .query_map([], |row| row.get::<_, String>(0))
        .map_err(db_error)?
        .collect::<Result<BTreeSet<_>, _>>()
        .map_err(db_error)?;
    super::project_create::add_archive_references(connection, &mut referenced)?;
    super::project_template_jobs::add_archive_references(connection, &mut referenced)?;
    Ok(referenced)
}

pub(super) fn list(
    connection: &Connection,
    owner: &PrincipalId,
    limit: usize,
    cursor: Option<String>,
) -> Result<ProjectTemplatePage, ProjectCreateError> {
    if limit == 0 || limit > 100 {
        return Err(ProjectCreateError::new(
            ProjectCreateErrorCode::InvalidInput,
        ));
    }
    let (group, sequence, content_id, record_id) = match cursor.as_deref() {
        None => (-1, 0, "", ""),
        Some(cursor) => {
            let invalid = || ProjectCreateError::new(ProjectCreateErrorCode::InvalidInput);
            let mut parts = cursor.splitn(4, ':');
            let group = parts
                .next()
                .and_then(|part| part.parse::<i64>().ok())
                .ok_or_else(invalid)?;
            let sequence = parts
                .next()
                .and_then(|part| part.parse::<i64>().ok())
                .ok_or_else(invalid)?;
            let content_id = parts.next().ok_or_else(invalid)?;
            let record_id = parts.next().ok_or_else(invalid)?;
            if !matches!((group, sequence), (0 | 2, 0) | (1, 1..=9007199254740991))
                || !alcomd_application::valid_project_template_id(content_id)
                || !Uuid::parse_str(record_id).is_ok_and(|id| id.to_string() == record_id)
            {
                return Err(invalid());
            }
            (group, sequence, content_id, record_id)
        }
    };
    let sql_limit = i64::try_from(limit + 1).map_err(|_| internal())?;
    let mut statement = connection
        .prepare(&format!(
            "SELECT declaration_json, revision, locked, aggregate_id, extension_id,
                    CASE WHEN extension_id IS NOT NULL THEN 1 WHEN locked=1 THEN 0 ELSE 2 END AS sort_group,
                    COALESCE(registration_sequence, 0) AS sort_sequence
             FROM project_templates
             WHERE owner_principal_id=?1 AND (sort_group, sort_sequence, template_id, aggregate_id)>(?2, ?3, ?4, ?5) AND {VISIBLE}
             ORDER BY sort_group, sort_sequence, template_id, aggregate_id LIMIT ?6",
        ))
        .map_err(db_error)?;
    let mut templates = statement
        .query_map(
            params![
                owner.as_str(),
                group,
                sequence,
                content_id,
                record_id,
                sql_limit
            ],
            |row| Ok((decode(row)?.0, row.get::<_, i64>(5)?, row.get::<_, i64>(6)?)),
        )
        .map_err(db_error)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(db_error)?;
    let next_cursor = if templates.len() > limit {
        templates.truncate(limit);
        templates.last().map(|(record, group, sequence)| {
            format!(
                "{group}:{sequence}:{}:{}",
                record.declaration.id, record.record_id
            )
        })
    } else {
        None
    };
    Ok(ProjectTemplatePage {
        templates: templates.into_iter().map(|(record, _, _)| record).collect(),
        next_cursor,
    })
}

pub(super) fn frozen(
    connection: &Connection,
    owner: &PrincipalId,
    reference: &ProjectTemplateRef,
) -> Result<ProjectTemplateDeclaration, ProjectCreateError> {
    match get(connection, owner, &reference.record_id)? {
        Some((record, _)) if record.revision == reference.revision => Ok(record.declaration),
        _ => Err(stale()),
    }
}

#[cfg(test)]
pub(super) fn save(
    connection: &mut Connection,
    owner: &PrincipalId,
    declaration: ProjectTemplateDeclaration,
    target: Option<&ProjectTemplateRef>,
    now_ms: u64,
) -> Result<ProjectTemplateRecord, ProjectCreateError> {
    let transaction = begin(connection)?;
    let saved = save_in_transaction(&transaction, owner, declaration, target, now_ms)?;
    transaction.commit().map_err(db_error)?;
    Ok(saved)
}

pub(super) fn save_in_transaction(
    transaction: &Transaction<'_>,
    owner: &PrincipalId,
    declaration: ProjectTemplateDeclaration,
    target: Option<&ProjectTemplateRef>,
    now_ms: u64,
) -> Result<ProjectTemplateRecord, ProjectCreateError> {
    let aggregate_id = if let Some(reference) = target {
        let (current, aggregate_id) = editable(
            get(transaction, owner, &reference.record_id)?,
            reference.revision,
        )?;
        if current.declaration.id != declaration.id {
            return Err(ProjectCreateError::new(
                ProjectCreateErrorCode::TemplateConflict,
            ));
        }
        if current.declaration == declaration {
            return Ok(current);
        }
        aggregate_id
    } else {
        if let Some((current, _)) = get_local_content(transaction, owner, &declaration.id, false)? {
            if current.declaration == declaration {
                return Ok(current);
            }
            return Err(ProjectCreateError::new(
                ProjectCreateErrorCode::TemplateConflict,
            ));
        }
        if get_local_content(transaction, owner, &declaration.id, true)?.is_some() {
            return Err(ProjectCreateError::new(
                ProjectCreateErrorCode::TemplateLocked,
            ));
        }
        Uuid::new_v4().to_string()
    };
    let revision = allocate_revision(transaction)?;
    if target.is_some() {
        let encoded = encode(&declaration)?;
        transaction
            .execute(
                "UPDATE project_templates SET declaration_json=?1, revision=?2
                 WHERE owner_principal_id=?3 AND aggregate_id=?4",
                params![encoded, integer(revision)?, owner.as_str(), aggregate_id],
            )
            .map_err(db_error)?;
    } else {
        insert(
            transaction,
            owner,
            &declaration,
            &aggregate_id,
            revision,
            false,
            None,
        )?;
    }
    changed(
        transaction,
        owner,
        &aggregate_id,
        revision,
        &declaration.id,
        now_ms,
    )?;
    log_change(
        transaction,
        owner,
        &declaration,
        "projectTemplates.save",
        "saved",
        now_ms,
    )?;
    Ok(ProjectTemplateRecord {
        record_id: aggregate_id,
        origin: ResourceOrigin::UserAdded,
        declaration,
        revision,
        locked: false,
    })
}

#[cfg(test)]
pub(super) fn remove(
    connection: &mut Connection,
    owner: &PrincipalId,
    id: &str,
    expected_revision: u64,
    now_ms: u64,
) -> Result<u64, ProjectCreateError> {
    let transaction = begin(connection)?;
    let revision = remove_in_transaction(&transaction, owner, id, expected_revision, now_ms)?;
    transaction.commit().map_err(db_error)?;
    Ok(revision)
}

pub(super) fn remove_idempotent(
    connection: &mut Connection,
    caller: &PrincipalId,
    id: &str,
    expected_revision: u64,
    key: &IdempotencyKey,
    now_ms: u64,
) -> Result<u64, ProjectCreateError> {
    const METHOD: &str = "projectTemplates.remove";
    let transaction = begin(connection)?;
    super::m8_workflows::require(&transaction, caller, &[Permission::ProjectsManage])
        .map_err(|_| ProjectCreateError::new(ProjectCreateErrorCode::PermissionDenied))?;
    let fingerprint =
        serde_json::json!({"recordId": id, "expectedRevision": expected_revision}).to_string();
    let prior = transaction
        .query_row(
            "SELECT request_fingerprint,response_json FROM idempotency_records
             WHERE principal_id=?1 AND method=?2 AND idempotency_key=?3",
            params![caller.as_str(), METHOD, key.as_str()],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
        )
        .optional()
        .map_err(db_error)?;
    if let Some((stored, response)) = prior {
        if stored != fingerprint {
            return Err(ProjectCreateError::new(
                ProjectCreateErrorCode::IdempotencyConflict,
            ));
        }
        return serde_json::from_str(&response).map_err(|_| internal());
    }
    let owner = alcomd_application::workflow_resource_owner(caller);
    let revision = remove_in_transaction(&transaction, &owner, id, expected_revision, now_ms)?;
    transaction
        .execute(
            "INSERT INTO idempotency_records
             (principal_id,method,idempotency_key,request_fingerprint,state,response_json,created_at_ms)
             VALUES (?1,?2,?3,?4,'completed',?5,?6)",
            params![caller.as_str(), METHOD, key.as_str(), fingerprint, revision.to_string(), integer(now_ms)?],
        )
        .map_err(db_error)?;
    transaction.commit().map_err(db_error)?;
    Ok(revision)
}

fn remove_in_transaction(
    transaction: &Transaction<'_>,
    owner: &PrincipalId,
    id: &str,
    expected_revision: u64,
    now_ms: u64,
) -> Result<u64, ProjectCreateError> {
    let (record, aggregate_id) = editable(get(transaction, owner, id)?, expected_revision)?;
    let revision = allocate_revision(transaction)?;
    transaction
        .execute(
            "DELETE FROM project_templates WHERE owner_principal_id=?1 AND aggregate_id=?2",
            params![owner.as_str(), aggregate_id],
        )
        .map_err(db_error)?;
    changed(
        transaction,
        owner,
        &aggregate_id,
        revision,
        &record.declaration.id,
        now_ms,
    )?;
    log_change(
        transaction,
        owner,
        &record.declaration,
        "projectTemplates.remove",
        "removed",
        now_ms,
    )?;
    Ok(revision)
}

pub(super) fn seed(
    connection: &mut Connection,
    owner: &PrincipalId,
    declarations: Vec<ProjectTemplateDeclaration>,
) -> Result<(), ProjectCreateError> {
    let transaction = begin(connection)?;
    let mut retired = {
        let mut statement = transaction
            .prepare("SELECT template_id FROM project_templates WHERE owner_principal_id=?1 AND locked=1 AND extension_id IS NULL")
            .map_err(db_error)?;
        statement
            .query_map([owner.as_str()], |row| row.get::<_, String>(0))
            .map_err(db_error)?
            .collect::<Result<BTreeSet<_>, _>>()
            .map_err(db_error)?
    };
    let mut desired = BTreeSet::new();
    for declaration in declarations {
        if !desired.insert(declaration.id.clone()) {
            return Err(internal());
        }
        retired.remove(&declaration.id);
        if let Some((existing, aggregate_id)) =
            get_local_content(&transaction, owner, &declaration.id, true)?
        {
            if existing.declaration == declaration {
                continue;
            }
            let encoded = encode(&declaration)?;
            let revision = allocate_revision(&transaction)?;
            transaction
                .execute(
                    "UPDATE project_templates SET declaration_json=?1, revision=?2
                     WHERE owner_principal_id=?3 AND aggregate_id=?4",
                    params![encoded, integer(revision)?, owner.as_str(), aggregate_id],
                )
                .map_err(db_error)?;
            continue;
        }
        let revision = allocate_revision(&transaction)?;
        insert(
            &transaction,
            owner,
            &declaration,
            &Uuid::new_v4().to_string(),
            revision,
            true,
            None,
        )?;
    }
    for id in retired {
        transaction
            .execute(
                "DELETE FROM project_templates WHERE owner_principal_id=?1 AND template_id=?2 AND locked=1 AND extension_id IS NULL",
                params![owner.as_str(), id],
            )
            .map_err(db_error)?;
    }
    transaction.commit().map_err(db_error)
}

pub(super) fn get(
    connection: &Connection,
    owner: &PrincipalId,
    id: &str,
) -> Result<Option<(ProjectTemplateRecord, String)>, ProjectCreateError> {
    connection
        .query_row(
            &format!(
                "SELECT declaration_json, revision, locked, aggregate_id, extension_id
             FROM project_templates WHERE owner_principal_id=?1 AND aggregate_id=?2 AND {VISIBLE}"
            ),
            params![owner.as_str(), id],
            decode,
        )
        .optional()
        .map_err(db_error)
}

fn get_local_content(
    connection: &Connection,
    owner: &PrincipalId,
    content_id: &str,
    locked: bool,
) -> Result<Option<(ProjectTemplateRecord, String)>, ProjectCreateError> {
    connection.query_row(
        "SELECT declaration_json, revision, locked, aggregate_id, extension_id FROM project_templates
         WHERE owner_principal_id=?1 AND template_id=?2 AND locked=?3 AND extension_id IS NULL",
        params![owner.as_str(), content_id, locked],
        decode,
    ).optional().map_err(db_error)
}

pub(super) fn publish_extension_templates(
    transaction: &Transaction<'_>,
    owner: &PrincipalId,
    extension_id: &str,
    declarations: &[(String, ProjectTemplateDeclaration)],
    now_ms: u64,
) -> Result<(), ProjectCreateError> {
    let mut keys = BTreeSet::new();
    for (key, declaration) in declarations {
        if !keys.insert(key.as_str()) {
            return Err(ProjectCreateError::new(
                ProjectCreateErrorCode::InvalidInput,
            ));
        }
        let existing = transaction.query_row(
            "SELECT declaration_json, revision, locked, aggregate_id, extension_id FROM project_templates
             WHERE owner_principal_id=?1 AND extension_id=?2 AND declaration_key=?3",
            params![owner.as_str(), extension_id, key],
            decode,
        ).optional().map_err(db_error)?;
        if existing
            .as_ref()
            .is_some_and(|(record, _)| &record.declaration == declaration)
        {
            continue;
        }
        let revision = allocate_revision(transaction)?;
        let encoded = encode(declaration)?;
        let record_id =
            if let Some((_, record_id)) = existing {
                transaction.execute(
                "UPDATE project_templates SET template_id=?1, declaration_json=?2, revision=?3
                 WHERE aggregate_id=?4",
                params![declaration.id, encoded, integer(revision)?, record_id],
            ).map_err(db_error)?;
                record_id
            } else {
                let record_id = Uuid::new_v4().to_string();
                insert(
                    transaction,
                    owner,
                    declaration,
                    &record_id,
                    revision,
                    true,
                    Some((extension_id, key)),
                )?;
                record_id
            };
        changed(
            transaction,
            owner,
            &record_id,
            revision,
            &declaration.id,
            now_ms,
        )?;
    }
    Ok(())
}

/// Keep a declaration's identity and registration position when only its
/// content changes. Retired keys and repurposed template IDs leave the catalog.
pub(super) fn retire_extension_templates(
    transaction: &Transaction<'_>,
    owner: &PrincipalId,
    extension_id: &str,
    declarations: &[(String, ProjectTemplateDeclaration)],
    now_ms: u64,
) -> Result<(), ProjectCreateError> {
    let existing = transaction
        .prepare(
            "SELECT declaration_key, aggregate_id, template_id FROM project_templates
             WHERE owner_principal_id=?1 AND extension_id=?2 ORDER BY registration_sequence",
        )
        .map_err(db_error)?
        .query_map(params![owner.as_str(), extension_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })
        .map_err(db_error)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(db_error)?;
    for (key, record_id, content_id) in existing {
        if declarations
            .iter()
            .any(|(k, d)| k == &key && d.id == content_id)
        {
            continue;
        }
        transaction
            .execute(
                "DELETE FROM project_templates WHERE aggregate_id=?1",
                [&record_id],
            )
            .map_err(db_error)?;
        let revision = allocate_revision(transaction)?;
        changed(
            transaction,
            owner,
            &record_id,
            revision,
            &content_id,
            now_ms,
        )?;
    }
    Ok(())
}

pub(super) fn notify_extension_templates(
    transaction: &Transaction<'_>,
    owner: &PrincipalId,
    extension_id: &str,
    now_ms: u64,
) -> Result<(), ProjectCreateError> {
    let records = transaction
        .prepare(
            "SELECT aggregate_id, template_id FROM project_templates
         WHERE owner_principal_id=?1 AND extension_id=?2 ORDER BY revision",
        )
        .map_err(db_error)?
        .query_map(params![owner.as_str(), extension_id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(db_error)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(db_error)?;
    for (record_id, content_id) in records {
        let revision = allocate_revision(transaction)?;
        transaction
            .execute(
                "UPDATE project_templates SET revision=?1 WHERE aggregate_id=?2",
                params![integer(revision)?, record_id],
            )
            .map_err(db_error)?;
        changed(
            transaction,
            owner,
            &record_id,
            revision,
            &content_id,
            now_ms,
        )?;
    }
    Ok(())
}

pub(super) fn purge_extension_templates(
    transaction: &Transaction<'_>,
    owner: &PrincipalId,
    extension_id: &str,
) -> Result<(), ProjectCreateError> {
    transaction
        .execute(
            "DELETE FROM project_templates WHERE owner_principal_id=?1 AND extension_id=?2",
            params![owner.as_str(), extension_id],
        )
        .map_err(db_error)?;
    Ok(())
}

pub(super) fn find_content(
    connection: &Connection,
    owner: &PrincipalId,
    content_id: &str,
) -> Result<Option<(ProjectTemplateRecord, String)>, ProjectCreateError> {
    connection.query_row(
        &format!("SELECT declaration_json, revision, locked, aggregate_id, extension_id FROM project_templates
         WHERE owner_principal_id=?1 AND template_id=?2 AND {VISIBLE}
         ORDER BY locked, aggregate_id LIMIT 1"),
        params![owner.as_str(), content_id],
        decode,
    ).optional().map_err(db_error)
}

fn decode(row: &Row<'_>) -> rusqlite::Result<(ProjectTemplateRecord, String)> {
    let value: String = row.get(0)?;
    let declaration = serde_json::from_str(&value).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(error))
    })?;
    let revision =
        u64::try_from(row.get::<_, i64>(1)?).map_err(|_| rusqlite::Error::InvalidQuery)?;
    let locked: bool = row.get(2)?;
    let record_id: String = row.get(3)?;
    let extension_id: Option<String> = row.get(4)?;
    let origin = match (locked, extension_id) {
        (false, None) => ResourceOrigin::UserAdded,
        (true, None) => ResourceOrigin::Intrinsic {
            provider: ResourceProvider::Core,
        },
        (true, Some(extension_id)) => ResourceOrigin::Intrinsic {
            provider: ResourceProvider::Extension { extension_id },
        },
        (false, Some(_)) => return Err(rusqlite::Error::InvalidQuery),
    };
    Ok((
        ProjectTemplateRecord {
            record_id: record_id.clone(),
            origin,
            declaration,
            revision,
            locked,
        },
        record_id,
    ))
}

fn editable(
    existing: Option<(ProjectTemplateRecord, String)>,
    expected_revision: u64,
) -> Result<(ProjectTemplateRecord, String), ProjectCreateError> {
    let (record, aggregate_id) = existing.ok_or_else(stale)?;
    if record.revision != expected_revision {
        return Err(stale());
    }
    if record.locked {
        return Err(ProjectCreateError::new(
            ProjectCreateErrorCode::TemplateLocked,
        ));
    }
    Ok((record, aggregate_id))
}

fn stale() -> ProjectCreateError {
    ProjectCreateError::new(ProjectCreateErrorCode::TemplateStale)
}

fn encode(declaration: &ProjectTemplateDeclaration) -> Result<String, ProjectCreateError> {
    let encoded =
        serde_json::to_string(declaration).map_err(|error| internal().with_source(error))?;
    if encoded.len() > MAX_DECLARATION_BYTES {
        return Err(ProjectCreateError::new(
            ProjectCreateErrorCode::InvalidInput,
        ));
    }
    Ok(encoded)
}

fn allocate_revision(transaction: &Transaction<'_>) -> Result<u64, ProjectCreateError> {
    let revision = transaction
        .query_row(
            "UPDATE project_template_revision SET last_revision=last_revision+1
             WHERE singleton=1 RETURNING last_revision",
            [],
            |row| row.get::<_, i64>(0),
        )
        .map_err(db_error)?;
    u64::try_from(revision).map_err(|_| internal())
}

fn insert(
    transaction: &Transaction<'_>,
    owner: &PrincipalId,
    declaration: &ProjectTemplateDeclaration,
    aggregate_id: &str,
    revision: u64,
    locked: bool,
    extension: Option<(&str, &str)>,
) -> Result<(), ProjectCreateError> {
    let encoded = encode(declaration)?;
    let (extension_id, declaration_key) =
        extension.map_or((None, None), |(id, key)| (Some(id), Some(key)));
    transaction
        .execute(
            "INSERT INTO project_templates (
                owner_principal_id, template_id, aggregate_id, declaration_json, revision, locked,
                extension_id, declaration_key, registration_sequence
             ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,CASE WHEN ?7 IS NOT NULL THEN ?5 END)",
            params![
                owner.as_str(),
                declaration.id,
                aggregate_id,
                encoded,
                integer(revision)?,
                locked,
                extension_id,
                declaration_key,
            ],
        )
        .map_err(db_error)?;
    Ok(())
}

fn changed(
    transaction: &Transaction<'_>,
    owner: &PrincipalId,
    aggregate_id: &str,
    revision: u64,
    id: &str,
    now_ms: u64,
) -> Result<(), ProjectCreateError> {
    transaction
        .execute(
            "INSERT INTO events (
                event_id, kind, aggregate_kind, aggregate_id, aggregate_revision,
                principal_id, occurred_at_ms, payload_json
             ) VALUES (?1,'project-template.changed','project-template',?2,?3,?4,?5,?6)",
            params![
                Uuid::new_v4().to_string(),
                aggregate_id,
                integer(revision)?,
                owner.as_str(),
                integer(now_ms)?,
                serde_json::json!({ "id": id }).to_string()
            ],
        )
        .map_err(db_error)?;
    Ok(())
}

fn log_change(
    transaction: &Transaction<'_>,
    owner: &PrincipalId,
    declaration: &ProjectTemplateDeclaration,
    action: &str,
    step: &str,
    now_ms: u64,
) -> Result<(), ProjectCreateError> {
    let target = LogTarget {
        kind: "project-template".to_owned(),
        id: Some(declaration.id.clone()),
        name: Some(declaration.name.clone()),
        path: None,
    };
    operation_logs::committed(
        transaction,
        owner,
        now_ms,
        CommittedStep::succeeded(action, step, Some(target)),
    )
    .map_err(db_error)
}
