//! Persistent receipts for calls into independently running extension programs.
use super::StateStoreHandle;
use alcomd_application::{
    ExtensionEntryKind, ExtensionInstance, IdempotencyKey, PrincipalId, ToolCallResult,
    ToolError as E, digest,
};
use rusqlite::{Connection, OptionalExtension, params};
use uuid::Uuid;

#[derive(Clone, Debug)]
pub struct EntryRequest {
    pub principal: PrincipalId,
    pub extension_id: String,
    pub kind: ExtensionEntryKind,
    pub name: String,
    pub key: IdempotencyKey,
    pub fingerprint: String,
    pub package_digest: [u8; 32],
    pub generation: u64,
}

pub enum EntryStart {
    Dispatch {
        call_id: String,
        execution_id: String,
    },
    Receipt(ToolCallResult),
}

pub struct EntryStep {
    pub call_id: String,
    pub instance_id: String,
    pub step_id: String,
    pub principal: PrincipalId,
    pub method: String,
    pub request_fingerprint: String,
}

fn integer(value: u64) -> Result<i64, E> {
    i64::try_from(value).map_err(|_| E::InvalidInput)
}
fn unavailable<T>(_: T) -> E {
    E::Unavailable
}

/// Reserve room for every accepted operation in the bounded invocation
/// receipt. Run after inserting the step so same-step retries consume no slot.
pub(super) fn check_step_limit(tx: &rusqlite::Transaction<'_>, call_id: &str) -> Result<(), E> {
    let overflow: bool = tx
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM extension_entry_steps WHERE call_id=?1 LIMIT 1 OFFSET 256)",
            [call_id],
            |row| row.get(0),
        )
        .map_err(unavailable)?;
    if overflow {
        return Err(E::ResourceLimit);
    }
    Ok(())
}

fn operations(db: &Connection, id: &str) -> Result<Vec<String>, E> {
    let mut stmt=db.prepare("SELECT operation_id FROM extension_entry_steps WHERE call_id=?1 AND operation_id IS NOT NULL ORDER BY rowid").map_err(unavailable)?;
    stmt.query_map([id], |row| row.get(0))
        .map_err(unavailable)?
        .collect::<Result<_, _>>()
        .map_err(unavailable)
}

fn receipt(
    db: &Connection,
    principal: &PrincipalId,
    kind: ExtensionEntryKind,
    extension: Option<&str>,
    name: &str,
    key: &IdempotencyKey,
    expected: &str,
) -> Result<Option<ToolCallResult>, E> {
    let row=db.query_row(
        "SELECT call_id,execution_id,request_fingerprint,state,result_json FROM extension_entry_calls
         WHERE principal_id=?1 AND (?2 IS NULL OR extension_id=?2) AND entry_kind=?3 AND entry_name=?4 AND idempotency_key=?5",
        params![principal.as_str(),extension,kind.as_str(),name,key.as_str()],
        |r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?,r.get::<_,String>(3)?,r.get::<_,Option<String>>(4)?))
    ).optional().map_err(unavailable)?;
    if let Some((id, execution_id, fingerprint, state, receipt)) = row {
        if fingerprint != expected {
            return Err(E::IdempotencyConflict);
        }
        let mut result = match receipt {
            Some(json) => serde_json::from_str::<ToolCallResult>(&json).map_err(unavailable)?,
            None => ToolCallResult {
                execution_id,
                replayed: true,
                operation_ids: Vec::new(),
                data: serde_json::Value::Null,
                error: Some(if state == "running" {
                    E::InProgress
                } else {
                    E::WriteOutcomeUnknown
                }),
            },
        };
        result.operation_ids = operations(db, &id)?;
        result.replayed = true;
        return Ok(Some(result));
    }
    Ok(None)
}

// Cancellation can drop the reply while the single writer still commits the
// reservation. Queue cleanup behind it, scoped to this attempt (never a replay).
struct PendingAdmission {
    store: StateStoreHandle,
    call_id: Option<String>,
}
impl Drop for PendingAdmission {
    fn drop(&mut self) {
        let Some(id) = self.call_id.take() else {
            return;
        };
        let store = self.store.clone();
        tokio::spawn(async move {
            let _ = store.request_worker(move |db| {
                db.execute(
                    "UPDATE extension_entry_calls SET state='interrupted' WHERE call_id=?1 AND state='running' AND instance_id IS NULL",
                    [id],
                ).map_err(unavailable)?;
                Ok(())
            }, || E::Unavailable).await;
        });
    }
}

fn begin(
    db: &mut Connection,
    request: &EntryRequest,
    now: u64,
    call_id: String,
) -> Result<EntryStart, E> {
    let tx = db.transaction().map_err(unavailable)?;
    if let Some(result) = receipt(
        &tx,
        &request.principal,
        request.kind,
        Some(&request.extension_id),
        &request.name,
        &request.key,
        &request.fingerprint,
    )? {
        return Ok(EntryStart::Receipt(result));
    }
    let execution_id = Uuid::new_v4().to_string();
    let inserted=tx.execute(
        "INSERT INTO extension_entry_calls(call_id,execution_id,principal_id,entry_kind,entry_name,idempotency_key,request_fingerprint,extension_id,package_digest,version,state,created_at_ms,updated_at_ms)
        SELECT ?1,?2,?3,?4,?5,?6,?7,e.extension_id,e.package_digest,v.version,'running',?8,?8
          FROM extensions e JOIN extension_versions v ON v.version_id=e.version_id
          WHERE e.extension_id=?9 AND e.package_digest=?10 AND e.lifecycle_generation=?11
            AND e.desired_state='enabled' AND e.quarantine_state='clear'",
        params![call_id,execution_id,request.principal.as_str(),request.kind.as_str(),request.name,request.key.as_str(),request.fingerprint,integer(now)?,request.extension_id,request.package_digest,integer(request.generation)?]
    ).map_err(unavailable)?;
    if inserted != 1 {
        return Err(E::RevisionConflict);
    }
    tx.commit().map_err(unavailable)?;
    Ok(EntryStart::Dispatch {
        call_id,
        execution_id,
    })
}

impl StateStoreHandle {
    /// A receipt survives catalog withdrawal. MCP uses the fully qualified public
    /// name (including the provider digest). CLI and page actions use the explicit provider ID.
    pub async fn entry_receipt(
        &self,
        principal: PrincipalId,
        kind: ExtensionEntryKind,
        extension: Option<String>,
        name: String,
        key: IdempotencyKey,
        fingerprint: String,
    ) -> Result<Option<ToolCallResult>, E> {
        if !matches!(
            (kind, extension.as_ref()),
            (ExtensionEntryKind::Cli | ExtensionEntryKind::Page, Some(_))
                | (ExtensionEntryKind::Mcp, None)
        ) {
            return Err(E::InvalidInput);
        }
        self.request_worker(
            move |db| {
                receipt(
                    db,
                    &principal,
                    kind,
                    extension.as_deref(),
                    &name,
                    &key,
                    &fingerprint,
                )
            },
            || E::Unavailable,
        )
        .await
    }

    pub async fn entry_begin(&self, request: EntryRequest, now: u64) -> Result<EntryStart, E> {
        let call_id = Uuid::new_v4().to_string();
        let mut pending = PendingAdmission {
            store: self.clone(),
            call_id: Some(call_id.clone()),
        };
        let result = self
            .request_worker(
                move |db| begin(db, &request, now, call_id),
                || E::Unavailable,
            )
            .await;
        pending.call_id = None;
        result
    }

    pub async fn entry_bind(&self, id: String, instance: ExtensionInstance) -> Result<(), E> {
        self.request_worker(move|db|{
            let n=db.execute(
                "UPDATE extension_entry_calls SET instance_id=?1 WHERE call_id=?2 AND instance_id IS NULL AND state='running'
                 AND extension_id=?3 AND package_digest=?4 AND EXISTS(
                     SELECT 1 FROM extension_instances i JOIN extensions e USING(extension_id)
                      WHERE i.instance_id=?1 AND i.daemon_epoch=?5 AND i.lifecycle_generation=?6
                      AND i.package_digest=?4 AND i.extension_id=?3 AND e.package_digest=i.package_digest
                      AND e.lifecycle_generation=i.lifecycle_generation AND e.desired_state='enabled'
                      AND e.quarantine_state='clear' AND i.runtime_state='running')",
                params![instance.instance_id,id,instance.extension_id,instance.package_digest,instance.daemon_epoch,integer(instance.lifecycle_generation.get())?]
            ).map_err(unavailable)?;
            if n==1 {Ok(())}else{Err(E::RevisionConflict)}
        },||E::Unavailable).await
    }

    /// Return the same delegated key for a retried step. The caller's business principal
    /// is supplied by the authenticated connection, never by the parent extension.
    pub async fn entry_step(&self, step: EntryStep) -> Result<String, E> {
        self.request_worker(move|db|{
            let tx=db.transaction().map_err(unavailable)?;
            let current:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM extension_entry_calls c
                JOIN extension_instances i ON i.instance_id=c.instance_id
                JOIN extensions e ON e.extension_id=c.extension_id
                WHERE c.call_id=?1 AND c.instance_id=?2 AND c.state='running'
                  AND i.runtime_state='running' AND c.package_digest=i.package_digest
                  AND e.package_digest=i.package_digest AND e.lifecycle_generation=i.lifecycle_generation
                  AND e.desired_state='enabled' AND e.quarantine_state='clear')",
                params![step.call_id,step.instance_id],|r|r.get(0)).map_err(unavailable)?;
            if !current {return Err(E::RevisionConflict)}
            let key=digest(format!("{}:{}",step.call_id,step.step_id).as_bytes());
            tx.execute("INSERT INTO extension_entry_steps(call_id,step_id,principal_id,method,idempotency_key,request_fingerprint)
                VALUES (?1,?2,?3,?4,?5,?6) ON CONFLICT(call_id,step_id) DO NOTHING",
                params![step.call_id,step.step_id,step.principal.as_str(),step.method,key,step.request_fingerprint]).map_err(unavailable)?;
            let same:bool=tx.query_row("SELECT principal_id=?3 AND method=?4 AND request_fingerprint=?5 FROM extension_entry_steps WHERE call_id=?1 AND step_id=?2",
                params![step.call_id,step.step_id,step.principal.as_str(),step.method,step.request_fingerprint],|row|row.get(0)).map_err(unavailable)?;
            if !same {return Err(E::IdempotencyConflict)}
            check_step_limit(&tx, &step.call_id)?;
            tx.commit().map_err(unavailable)?;
            Ok(key)
        },||E::Unavailable).await
    }

    pub async fn entry_finish(
        &self,
        call_id: String,
        mut result: ToolCallResult,
        now: u64,
    ) -> Result<ToolCallResult, E> {
        self.request_worker(move|db|{
            let tx=db.transaction().map_err(unavailable)?;
            result.operation_ids=operations(&tx,&call_id)?;
            let json=serde_json::to_string(&result).map_err(unavailable)?;
            let updated=tx.execute("UPDATE extension_entry_calls SET state='finished',result_json=?1,updated_at_ms=max(updated_at_ms,?2)
                WHERE state='running' AND call_id=?3 AND execution_id=?4",params![json,integer(now)?,call_id,result.execution_id]).map_err(unavailable)?;
            if updated!=1{return Err(E::RevisionConflict)}
            tx.commit().map_err(unavailable)?;
            Ok(result)
        },||E::Unavailable).await
    }
    pub async fn tool_recover_startup(&self) -> Result<(), E> {
        self.request_worker(
            |db| {
                db.execute(
                    "UPDATE extension_entry_calls SET state='interrupted' WHERE state='running'",
                    [],
                )
                .map_err(unavailable)?;
                Ok(())
            },
            || E::Unavailable,
        )
        .await
    }
}
