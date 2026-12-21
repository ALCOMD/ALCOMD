use alcomd_application::{
    IdempotencyKey, Permission, PrincipalId, Revision, UserPackageCursor, UserPackageError,
    UserPackageErrorCode, UserPackageId, UserPackagePage, UserPackageRecord, UserPackageSnapshot,
    UserPackageUnregisterResult, UserPackageWriteResult, workflow_resource_owner,
};
use rusqlite::{Connection, OptionalExtension, Row, Transaction, TransactionBehavior, params};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use uuid::Uuid;

const ENROLL: &str = "packages.userPackages.register";
const REFRESH: &str = "packages.userPackages.refresh";
const REMOVE: &str = "packages.userPackages.unregister";

fn require(
    connection: &Connection,
    caller: &PrincipalId,
    permission: Permission,
) -> Result<(), UserPackageError> {
    super::m8_workflows::require(connection, caller, &[permission])
        .map_err(|_| error(UserPackageErrorCode::PermissionDenied))
}

fn authorized_read<T>(
    connection: &Connection,
    caller: &PrincipalId,
    permission: Permission,
    read: impl FnOnce(&Transaction<'_>) -> Result<T, UserPackageError>,
) -> Result<T, UserPackageError> {
    let transaction = connection.unchecked_transaction().map_err(sql_failure)?;
    require(&transaction, caller, permission)?;
    let result = read(&transaction)?;
    transaction.commit().map_err(sql_failure)?;
    Ok(result)
}

pub(super) fn replay_enroll(
    connection: &Connection,
    caller: &PrincipalId,
    source_path: &str,
    key: &IdempotencyKey,
) -> Result<Option<UserPackageWriteResult>, UserPackageError> {
    let mut response: Option<UserPackageWriteResult> =
        authorized_read(connection, caller, Permission::PackagesManage, |tx| {
            replay(tx, caller, ENROLL, key, &enroll_fingerprint(source_path)?)
        })?;
    if let Some(response) = &mut response {
        response.replayed = true;
    }
    Ok(response)
}

pub(super) fn replay_refresh(
    connection: &Connection,
    caller: &PrincipalId,
    id: UserPackageId,
    expected: Revision,
    key: &IdempotencyKey,
) -> Result<Option<UserPackageWriteResult>, UserPackageError> {
    let mut response: Option<UserPackageWriteResult> =
        authorized_read(connection, caller, Permission::PackagesManage, |tx| {
            replay(
                tx,
                caller,
                REFRESH,
                key,
                &mutation_fingerprint(id, expected)?,
            )
        })?;
    if let Some(response) = &mut response {
        response.replayed = true;
    }
    Ok(response)
}

pub(super) fn list(
    connection: &Connection,
    caller: &PrincipalId,
    cursor: Option<UserPackageCursor>,
    limit: u32,
) -> Result<UserPackagePage, UserPackageError> {
    authorized_read(
        connection,
        caller,
        Permission::PackagesRead,
        |transaction| list_page(transaction, &workflow_resource_owner(caller), cursor, limit),
    )
}

fn list_page(
    connection: &Connection,
    owner: &PrincipalId,
    cursor: Option<UserPackageCursor>,
    limit: u32,
) -> Result<UserPackagePage, UserPackageError> {
    let mut statement = connection
        .prepare(
            "SELECT user_package_id,owner_principal_id,source_root_path,source_identity_key,
                    package_id,version,manifest_json,manifest_fingerprint,content_fingerprint,
                    archive_sha256,revision,created_at_ms,updated_at_ms
             FROM user_package_sources
             WHERE owner_principal_id=?1 AND
               (?2 IS NULL OR updated_at_ms < ?2 OR
                (updated_at_ms = ?2 AND user_package_id < ?3))
             ORDER BY updated_at_ms DESC,user_package_id DESC LIMIT ?4",
        )
        .map_err(sql_failure)?;
    let updated_at_ms = cursor
        .as_ref()
        .map(|value| integer(value.updated_at_ms))
        .transpose()?;
    let cursor_id = cursor.map(|value| value.user_package_id.to_string());
    let rows = statement
        .query_map(
            params![
                owner.as_str(),
                updated_at_ms,
                cursor_id,
                i64::from(limit) + 1
            ],
            load_row,
        )
        .map_err(sql_failure)?;
    let mut records = rows
        .map(|row| row.map_err(|_| internal()).and_then(record_from_row))
        .collect::<Result<Vec<_>, _>>()?;
    let has_more = records.len() > limit as usize;
    if has_more {
        records.pop();
    }
    let next_cursor = has_more.then(|| {
        let record = records
            .last()
            .expect("non-empty paginated User Package page");
        UserPackageCursor {
            updated_at_ms: record.updated_at_ms,
            user_package_id: record.user_package_id,
        }
    });
    Ok(UserPackagePage {
        user_packages: records,
        next_cursor,
    })
}

pub(super) fn get(
    connection: &Connection,
    caller: &PrincipalId,
    id: UserPackageId,
) -> Result<UserPackageRecord, UserPackageError> {
    authorized_read(
        connection,
        caller,
        Permission::PackagesRead,
        |transaction| load(transaction, &workflow_resource_owner(caller), id),
    )
}

fn load(
    connection: &Connection,
    owner: &PrincipalId,
    id: UserPackageId,
) -> Result<UserPackageRecord, UserPackageError> {
    connection
        .query_row(
            "SELECT user_package_id,owner_principal_id,source_root_path,source_identity_key,
                    package_id,version,manifest_json,manifest_fingerprint,content_fingerprint,
                    archive_sha256,revision,created_at_ms,updated_at_ms
             FROM user_package_sources WHERE owner_principal_id=?1 AND user_package_id=?2",
            params![owner.as_str(), id.to_string()],
            load_row,
        )
        .optional()
        .map_err(sql_failure)?
        .ok_or_else(|| error(UserPackageErrorCode::NotFound))
        .and_then(record_from_row)
}

pub(super) fn enroll(
    connection: &mut Connection,
    caller: &PrincipalId,
    source_path: &str,
    snapshot: UserPackageSnapshot,
    key: &IdempotencyKey,
    now_ms: u64,
) -> Result<UserPackageWriteResult, UserPackageError> {
    // Replay matches the original request, even if the directory is gone. Only the
    // catalog uses the resolved root and filesystem identity from the snapshot.
    let fingerprint = enroll_fingerprint(source_path)?;
    let transaction = begin(connection)?;
    require(&transaction, caller, Permission::PackagesManage)?;
    let owner = workflow_resource_owner(caller);
    if let Some(mut response) = existing_response::<UserPackageWriteResult>(
        &transaction,
        caller,
        ENROLL,
        key,
        &fingerprint,
    )? {
        response.replayed = true;
        transaction.commit().map_err(sql_failure)?;
        return Ok(response);
    }
    // A package ID may collide across independent source folders. A recorded
    // folder whose filesystem identity or manifest package ID changed is stale.
    let duplicate = transaction
        .query_row(
            "SELECT CASE WHEN (source_root_path=?2 OR source_identity_key=?3)
                                AND (source_identity_key<>?3 OR package_id<>?4)
                         THEN 1 ELSE 0 END AS changed
             FROM user_package_sources WHERE owner_principal_id=?1
               AND (source_root_path=?2 OR source_identity_key=?3 OR package_id=?4)
             ORDER BY changed DESC LIMIT 1",
            params![
                owner.as_str(),
                snapshot.source_root_path,
                snapshot.source_identity_key,
                snapshot.package_id
            ],
            |row| row.get::<_, bool>(0),
        )
        .optional()
        .map_err(sql_failure)?;
    if let Some(source_changed) = duplicate {
        return Err(error(if source_changed {
            UserPackageErrorCode::SourceChanged
        } else {
            UserPackageErrorCode::AlreadyRegistered
        }));
    }
    let id = UserPackageId::new();
    insert_snapshot(
        &transaction,
        &owner,
        id,
        Revision::INITIAL,
        now_ms,
        now_ms,
        &snapshot,
    )?;
    let record = load(&transaction, &owner, id)?;
    let response = UserPackageWriteResult {
        user_package: record,
        replayed: false,
    };
    insert_event(
        &transaction,
        &owner,
        id,
        Revision::INITIAL,
        "user_package.registered",
        now_ms,
    )?;
    log_package(
        &transaction,
        caller,
        &response.user_package,
        ENROLL,
        "registered",
        now_ms,
    )?;
    save_response(
        &transaction,
        caller,
        ENROLL,
        key,
        &fingerprint,
        &response,
        now_ms,
    )?;
    transaction.commit().map_err(sql_failure)?;
    Ok(response)
}

pub(super) fn refresh(
    connection: &mut Connection,
    caller: &PrincipalId,
    id: UserPackageId,
    expected: Revision,
    snapshot: UserPackageSnapshot,
    key: &IdempotencyKey,
    now_ms: u64,
) -> Result<UserPackageWriteResult, UserPackageError> {
    let fingerprint = mutation_fingerprint(id, expected)?;
    let transaction = begin(connection)?;
    require(&transaction, caller, Permission::PackagesManage)?;
    let owner = workflow_resource_owner(caller);
    if let Some(mut response) = existing_response::<UserPackageWriteResult>(
        &transaction,
        caller,
        REFRESH,
        key,
        &fingerprint,
    )? {
        response.replayed = true;
        transaction.commit().map_err(sql_failure)?;
        return Ok(response);
    }
    let current = load(&transaction, &owner, id)?;
    if current.revision != expected {
        return Err(error(UserPackageErrorCode::RevisionConflict));
    }
    if current.source_identity_key != snapshot.source_identity_key
        || current.package_id != snapshot.package_id
    {
        return Err(error(UserPackageErrorCode::SourceChanged));
    }
    let changed = current.content_fingerprint != snapshot.content_fingerprint
        || current.manifest_fingerprint != snapshot.manifest_fingerprint
        || current.archive_sha256 != snapshot.archive_sha256;
    let record = if changed {
        let next = current.revision.checked_next().ok_or_else(internal)?;
        transaction
            .execute(
                "UPDATE user_package_sources SET source_root_path=?1,version=?2,
                    manifest_json=?3,manifest_fingerprint=?4,content_fingerprint=?5,
                    archive_sha256=?6,revision=?7,updated_at_ms=?8
                 WHERE owner_principal_id=?9 AND user_package_id=?10 AND revision=?11",
                params![
                    snapshot.source_root_path,
                    snapshot.version,
                    snapshot.manifest_json,
                    snapshot.manifest_fingerprint.as_slice(),
                    snapshot.content_fingerprint.as_slice(),
                    hex(&snapshot.archive_sha256),
                    integer(next.get())?,
                    integer(now_ms)?,
                    owner.as_str(),
                    id.to_string(),
                    integer(expected.get())?,
                ],
            )
            .map_err(sql_failure)?;
        insert_event(
            &transaction,
            &owner,
            id,
            next,
            "user_package.refreshed",
            now_ms,
        )?;
        load(&transaction, &owner, id)?
    } else {
        current
    };
    let response = UserPackageWriteResult {
        user_package: record,
        replayed: false,
    };
    log_package(
        &transaction,
        caller,
        &response.user_package,
        REFRESH,
        "refreshed",
        now_ms,
    )?;
    save_response(
        &transaction,
        caller,
        REFRESH,
        key,
        &fingerprint,
        &response,
        now_ms,
    )?;
    transaction.commit().map_err(sql_failure)?;
    Ok(response)
}

pub(super) fn remove(
    connection: &mut Connection,
    caller: &PrincipalId,
    id: UserPackageId,
    expected: Revision,
    key: &IdempotencyKey,
    now_ms: u64,
) -> Result<UserPackageUnregisterResult, UserPackageError> {
    let fingerprint = mutation_fingerprint(id, expected)?;
    let transaction = begin(connection)?;
    require(&transaction, caller, Permission::PackagesManage)?;
    let owner = workflow_resource_owner(caller);
    if let Some(mut response) = existing_response::<UserPackageUnregisterResult>(
        &transaction,
        caller,
        REMOVE,
        key,
        &fingerprint,
    )? {
        response.replayed = true;
        transaction.commit().map_err(sql_failure)?;
        return Ok(response);
    }
    let current = load(&transaction, &owner, id)?;
    if current.revision != expected {
        return Err(error(UserPackageErrorCode::RevisionConflict));
    }
    let next = current.revision.checked_next().ok_or_else(internal)?;
    transaction
        .execute(
            "DELETE FROM user_package_sources WHERE owner_principal_id=?1 AND
             user_package_id=?2 AND revision=?3",
            params![owner.as_str(), id.to_string(), integer(expected.get())?],
        )
        .map_err(sql_failure)?;
    let response = UserPackageUnregisterResult {
        user_package_id: id,
        revision: next,
        unregistered: true,
        replayed: false,
    };
    insert_event(
        &transaction,
        &owner,
        id,
        next,
        "user_package.unregistered",
        now_ms,
    )?;
    log_package(
        &transaction,
        caller,
        &current,
        REMOVE,
        "unregistered",
        now_ms,
    )?;
    save_response(
        &transaction,
        caller,
        REMOVE,
        key,
        &fingerprint,
        &response,
        now_ms,
    )?;
    transaction.commit().map_err(sql_failure)?;
    Ok(response)
}

fn insert_snapshot(
    transaction: &Transaction<'_>,
    owner: &PrincipalId,
    id: UserPackageId,
    revision: Revision,
    created_at_ms: u64,
    updated_at_ms: u64,
    snapshot: &UserPackageSnapshot,
) -> Result<(), UserPackageError> {
    transaction
        .execute(
            "INSERT INTO user_package_sources (
                user_package_id,owner_principal_id,source_root_path,source_identity_key,
                package_id,version,manifest_json,manifest_fingerprint,content_fingerprint,
                archive_sha256,revision,created_at_ms,updated_at_ms
             ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)",
            params![
                id.to_string(),
                owner.as_str(),
                snapshot.source_root_path,
                snapshot.source_identity_key,
                snapshot.package_id,
                snapshot.version,
                snapshot.manifest_json,
                snapshot.manifest_fingerprint.as_slice(),
                snapshot.content_fingerprint.as_slice(),
                hex(&snapshot.archive_sha256),
                integer(revision.get())?,
                integer(created_at_ms)?,
                integer(updated_at_ms)?,
            ],
        )
        .map_err(sql_failure)?;
    Ok(())
}

type RawRow = (
    String,
    String,
    String,
    Vec<u8>,
    String,
    String,
    String,
    Vec<u8>,
    Vec<u8>,
    String,
    i64,
    i64,
    i64,
);

fn load_row(row: &Row<'_>) -> rusqlite::Result<RawRow> {
    Ok((
        row.get(0)?,
        row.get(1)?,
        row.get(2)?,
        row.get(3)?,
        row.get(4)?,
        row.get(5)?,
        row.get(6)?,
        row.get(7)?,
        row.get(8)?,
        row.get(9)?,
        row.get(10)?,
        row.get(11)?,
        row.get(12)?,
    ))
}

fn record_from_row(row: RawRow) -> Result<UserPackageRecord, UserPackageError> {
    let manifest: Value = serde_json::from_str(&row.6).map_err(|_| internal())?;
    let display_name = manifest
        .get("displayName")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let dependencies_json = serde_json::to_string(
        manifest
            .get("vpmDependencies")
            .unwrap_or(&Value::Object(Default::default())),
    )
    .map_err(|_| internal())?;
    Ok(UserPackageRecord {
        user_package_id: UserPackageId::parse(&row.0).map_err(|_| internal())?,
        owner: PrincipalId::parse(row.1).map_err(|_| internal())?,
        source_root_path: row.2,
        source_identity_key: row.3,
        package_id: row.4,
        version: row.5,
        display_name,
        manifest_json: row.6,
        dependencies_json,
        manifest_fingerprint: array32(row.7)?,
        content_fingerprint: array32(row.8)?,
        archive_sha256: parse_hex(&row.9)?,
        revision: revision(row.10)?,
        created_at_ms: unsigned(row.11)?,
        updated_at_ms: unsigned(row.12)?,
    })
}

fn replay<T: DeserializeOwned>(
    connection: &Connection,
    owner: &PrincipalId,
    method: &str,
    key: &IdempotencyKey,
    fingerprint: &str,
) -> Result<Option<T>, UserPackageError> {
    let row = connection
        .query_row(
            "SELECT request_fingerprint,response_json FROM idempotency_records
             WHERE principal_id=?1 AND method=?2 AND idempotency_key=?3",
            params![owner.as_str(), method, key.as_str()],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
        )
        .optional()
        .map_err(sql_failure)?;
    match row {
        Some((stored, _)) if stored != fingerprint => {
            Err(error(UserPackageErrorCode::IdempotencyConflict))
        }
        Some((_, response)) => serde_json::from_str(&response)
            .map(Some)
            .map_err(|_| internal()),
        None => Ok(None),
    }
}

fn existing_response<T: DeserializeOwned>(
    transaction: &Transaction<'_>,
    owner: &PrincipalId,
    method: &str,
    key: &IdempotencyKey,
    fingerprint: &str,
) -> Result<Option<T>, UserPackageError> {
    replay(transaction, owner, method, key, fingerprint)
}

fn save_response<T: Serialize>(
    transaction: &Transaction<'_>,
    owner: &PrincipalId,
    method: &str,
    key: &IdempotencyKey,
    fingerprint: &str,
    response: &T,
    now_ms: u64,
) -> Result<(), UserPackageError> {
    transaction
        .execute(
            "INSERT INTO idempotency_records (
                principal_id,method,idempotency_key,request_fingerprint,state,
                operation_id,response_json,created_at_ms
             ) VALUES (?1,?2,?3,?4,'completed',NULL,?5,?6)",
            params![
                owner.as_str(),
                method,
                key.as_str(),
                fingerprint,
                serde_json::to_string(response).map_err(|_| internal())?,
                integer(now_ms)?,
            ],
        )
        .map_err(sql_failure)?;
    Ok(())
}

fn insert_event(
    transaction: &Transaction<'_>,
    owner: &PrincipalId,
    id: UserPackageId,
    revision: Revision,
    kind: &str,
    now_ms: u64,
) -> Result<(), UserPackageError> {
    transaction
        .execute(
            "INSERT INTO events (
                event_id,kind,aggregate_kind,aggregate_id,aggregate_revision,
                principal_id,occurred_at_ms,payload_json
             ) VALUES (?1,?2,'user-package',?3,?4,?5,?6,'{}')",
            params![
                Uuid::new_v4().to_string(),
                kind,
                id.to_string(),
                integer(revision.get())?,
                owner.as_str(),
                integer(now_ms)?,
            ],
        )
        .map_err(sql_failure)?;
    Ok(())
}

fn log_package(
    connection: &Connection,
    owner: &PrincipalId,
    record: &UserPackageRecord,
    action: &str,
    step: &str,
    now_ms: u64,
) -> Result<(), UserPackageError> {
    let mut target = alcomd_application::log_path("package", record.source_root_path.clone());
    target.name = Some(record.package_id.clone());
    super::operation_logs::committed(
        connection,
        owner,
        now_ms,
        super::operation_logs::CommittedStep::succeeded(action, step, Some(target)),
    )
    .map_err(|cause| unavailable().with_source(cause))
}

fn enroll_fingerprint(source_path: &str) -> Result<String, UserPackageError> {
    serde_json::to_string(&serde_json::json!({"sourcePath": source_path, "version": 1}))
        .map_err(|_| internal())
}

fn mutation_fingerprint(id: UserPackageId, expected: Revision) -> Result<String, UserPackageError> {
    serde_json::to_string(&serde_json::json!({
        "expectedRevision": expected.get(), "userPackageId": id.to_string(), "version": 1
    }))
    .map_err(|_| internal())
}

fn begin(connection: &mut Connection) -> Result<Transaction<'_>, UserPackageError> {
    connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(sql_failure)
}

fn integer(value: u64) -> Result<i64, UserPackageError> {
    i64::try_from(value).map_err(|_| internal())
}

fn unsigned(value: i64) -> Result<u64, UserPackageError> {
    u64::try_from(value).map_err(|_| internal())
}

fn revision(value: i64) -> Result<Revision, UserPackageError> {
    unsigned(value)
        .ok()
        .and_then(Revision::new)
        .ok_or_else(internal)
}

fn array32(value: Vec<u8>) -> Result<[u8; 32], UserPackageError> {
    value.try_into().map_err(|_| internal())
}

fn hex(value: &[u8; 32]) -> String {
    value.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn parse_hex(value: &str) -> Result<[u8; 32], UserPackageError> {
    if value.len() != 64 {
        return Err(internal());
    }
    let mut result = [0_u8; 32];
    for (index, target) in result.iter_mut().enumerate() {
        *target =
            u8::from_str_radix(&value[index * 2..index * 2 + 2], 16).map_err(|_| internal())?;
    }
    Ok(result)
}

fn error(code: UserPackageErrorCode) -> UserPackageError {
    UserPackageError::new(code)
}

fn unavailable() -> UserPackageError {
    error(UserPackageErrorCode::StoreUnavailable)
}

fn sql_failure(source: impl std::error::Error + Send + Sync + 'static) -> UserPackageError {
    unavailable().with_source(source)
}

fn internal() -> UserPackageError {
    error(UserPackageErrorCode::Internal)
}
