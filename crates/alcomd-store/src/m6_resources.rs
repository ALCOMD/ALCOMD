use std::cell::RefCell;
use std::future::Future;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use alcomd_application::{
    ExtensionDesiredState, ExtensionInstanceLease, ExtensionInvocationKind,
    ExtensionQuarantineState, ExtensionUiInvocationAuthority, ManagementError,
    ManagementErrorCode as E, Permission, PrincipalId,
};
use rusqlite::{Connection, TransactionBehavior, params};

use super::StateStoreHandle;

#[derive(Clone)]
pub(super) struct ActionProof {
    lease: ExtensionInstanceLease,
    authority: ExtensionUiInvocationAuthority,
    permission: Permission,
}

tokio::task_local! {
    static ACTION: ActionProof;
}

thread_local! {
    static STORE_ACTION: RefCell<Option<ActionProof>> = const { RefCell::new(None) };
}

pub(super) fn current_action() -> Option<ActionProof> {
    ACTION.try_with(Clone::clone).ok()
}

pub(super) struct ContextGuard(Option<ActionProof>);

impl ContextGuard {
    pub(super) fn install(proof: Option<ActionProof>) -> Self {
        Self(STORE_ACTION.with(|slot| slot.replace(proof)))
    }
}

impl Drop for ContextGuard {
    fn drop(&mut self) {
        STORE_ACTION.with(|slot| slot.replace(self.0.take()));
    }
}

pub(super) fn require_current_write(
    db: &Connection,
    caller: &PrincipalId,
    permission: Permission,
) -> Result<(), ManagementError> {
    STORE_ACTION.with(|slot| {
        let proof = slot.borrow();
        let Some(proof) = proof.as_ref() else {
            return Ok(());
        };
        if proof.authority.client_access.principal() != caller || proof.permission != permission {
            return Err(E::PermissionDenied.into());
        }
        authorize(db, proof)
    })
}

fn authorize(db: &Connection, proof: &ActionProof) -> Result<(), ManagementError> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|duration| u64::try_from(duration.as_millis()).ok())
        .ok_or_else(|| ManagementError::from(E::Unavailable))?;
    authorize_permission(
        db,
        &proof.lease,
        &proof.authority,
        Some(proof.permission),
        true,
        now,
    )
}

fn authorize_permission(
    db: &Connection,
    lease: &ExtensionInstanceLease,
    authority: &ExtensionUiInvocationAuthority,
    permission: Option<Permission>,
    is_write: bool,
    now: u64,
) -> Result<(), ManagementError> {
    if now >= lease.expires_at_ms {
        return Err(E::LeaseExpired.into());
    }
    if !authority.is_current() || now >= authority.deadline_ms {
        return Err(E::Cancelled.into());
    }
    if !matches!(
        authority.kind,
        ExtensionInvocationKind::InteractiveUiRender | ExtensionInvocationKind::InteractiveUiAction
    ) || (is_write && authority.kind != ExtensionInvocationKind::InteractiveUiAction)
    {
        return Err(E::PermissionDenied.into());
    }
    authority
        .client_access
        .require_extension_ui_scope(&lease.extension_id)
        .map_err(|_| ManagementError::from(E::ScopeDenied))?;
    if let Some(permission) = permission {
        authority
            .client_access
            .require(permission)
            .map_err(|_| ManagementError::from(E::PermissionDenied))?;
    }
    crate::m6::validate_lease(db, lease, now)
        .map_err(|_| ManagementError::from(E::LeaseRevoked))?;
    let extension =
        crate::m6::get_extension(db, authority.client_access.principal(), &lease.extension_id)
            .map_err(|_| ManagementError::from(E::ScopeDenied))?;
    if extension.desired_state != ExtensionDesiredState::Enabled
        || extension.quarantine_state != ExtensionQuarantineState::Clear
        || extension.grant_revision != lease.grant_revision
        || extension.lifecycle_generation != lease.lifecycle_generation
    {
        return Err(E::LeaseRevoked.into());
    }
    if let Some(permission) = permission
        && !has_live_grant(db, lease, permission)?
    {
        return Err(E::PermissionDenied.into());
    }
    Ok(())
}

fn has_live_grant(
    db: &Connection,
    lease: &ExtensionInstanceLease,
    permission: Permission,
) -> Result<bool, ManagementError> {
    db.query_row("SELECT EXISTS(SELECT 1 FROM extension_grants WHERE extension_id=?1 AND permission_name=?2 AND resource_kind='Global' AND resource_id='*' AND state='granted')",params![lease.extension_id, permission.as_str()],|r|r.get(0)).map_err(|_| E::Unavailable.into())
}

/// Captures the live authority to recheck when Core accepts the normal write.
pub struct OrdinaryResourceAction {
    proof: ActionProof,
    pub package_path: PathBuf,
    pub package_digest: [u8; 32],
}

impl OrdinaryResourceAction {
    pub async fn run<T>(&self, write: impl Future<Output = T>) -> T {
        ACTION.scope(self.proof.clone(), write).await
    }
}

impl StateStoreHandle {
    pub async fn authorize_ordinary_resource_action(
        &self,
        lease: ExtensionInstanceLease,
        authority: ExtensionUiInvocationAuthority,
        permission: Permission,
    ) -> Result<OrdinaryResourceAction, ManagementError> {
        if !matches!(
            permission,
            Permission::ProjectsManage | Permission::RepositoriesManage
        ) {
            return Err(E::PermissionDenied.into());
        }
        let proof = ActionProof {
            lease,
            authority,
            permission,
        };
        let checked = proof.clone();
        let (locator, digest): (String, Vec<u8>) = self
            .request_worker(
                move |db| {
                    authorize(db, &checked)?;
                    db.query_row(
                        "SELECT live_package_locator, package_digest FROM extensions WHERE extension_id=?1",
                        [&checked.lease.extension_id],
                        |row| Ok((row.get(0)?, row.get(1)?)),
                    )
                    .map_err(|_| ManagementError::from(E::Unavailable))
                },
                || ManagementError::from(E::Unavailable),
            )
            .await?;
        let package_path = PathBuf::from(locator);
        let package_digest = digest
            .try_into()
            .map_err(|_| ManagementError::from(E::Unavailable))?;
        Ok(OrdinaryResourceAction {
            proof,
            package_path,
            package_digest,
        })
    }
}

impl alcomd_application::McpRuntimeAuthorityStore for StateStoreHandle {
    async fn mcp_runtime_access(
        &self,
        lease: ExtensionInstanceLease,
        authority: ExtensionUiInvocationAuthority,
        now_ms: u64,
    ) -> Result<alcomd_application::RuntimeReadAccess, ManagementError> {
        let queued_at = std::time::Instant::now();
        self.request_worker(
            move |db| {
                let now = now_ms.saturating_add(
                    u64::try_from(queued_at.elapsed().as_millis()).unwrap_or(u64::MAX),
                );
                let tx = db
                    .transaction_with_behavior(TransactionBehavior::Deferred)
                    .map_err(|_| ManagementError::from(E::Unavailable))?;
                authorize_permission(&tx, &lease, &authority, None, false, now)?;
                let client =
                    alcomd_application::RuntimeReadAccess::from_client(&authority.client_access);
                let access = alcomd_application::RuntimeReadAccess {
                    connections: client.connections
                        && has_live_grant(&tx, &lease, Permission::McpConnectionsRead)?,
                    requests: client.requests
                        && has_live_grant(&tx, &lease, Permission::McpRequestsRead)?,
                };
                if !access.connections && !access.requests {
                    return Err(E::PermissionDenied.into());
                }
                tx.commit()
                    .map_err(|_| ManagementError::from(E::Unavailable))?;
                Ok(access)
            },
            || E::Unavailable.into(),
        )
        .await
    }
}

impl alcomd_application::McpTransportAuthorityStore for StateStoreHandle {
    async fn mcp_transport_access(
        &self,
        lease: ExtensionInstanceLease,
        authority: ExtensionUiInvocationAuthority,
        now_ms: u64,
    ) -> Result<alcomd_application::TransportReadAccess, ManagementError> {
        let queued_at = std::time::Instant::now();
        self.request_worker(
            move |db| {
                let now = now_ms.saturating_add(
                    u64::try_from(queued_at.elapsed().as_millis()).unwrap_or(u64::MAX),
                );
                let tx = db
                    .transaction_with_behavior(TransactionBehavior::Deferred)
                    .map_err(|_| ManagementError::from(E::Unavailable))?;
                authorize_permission(&tx, &lease, &authority, None, false, now)?;
                let client =
                    alcomd_application::TransportReadAccess::from_client(&authority.client_access);
                let access = alcomd_application::TransportReadAccess {
                    connections: client.connections
                        && has_live_grant(&tx, &lease, Permission::McpConnectionsRead)?,
                    streams: client.streams
                        && has_live_grant(&tx, &lease, Permission::McpSubscriptionStreamsRead)?,
                    requests: client.requests
                        && has_live_grant(&tx, &lease, Permission::McpRequestsRead)?,
                };
                if !access.connections && !access.requests && !access.streams {
                    return Err(E::PermissionDenied.into());
                }
                tx.commit()
                    .map_err(|_| ManagementError::from(E::Unavailable))?;
                Ok(access)
            },
            || E::Unavailable.into(),
        )
        .await
    }
}
