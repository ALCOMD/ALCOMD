use std::cell::RefCell;
use std::future::Future;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use alcomd_application::{
    ExtensionInstanceLease, ExtensionUiInvocationAuthority, ManagementError,
    ManagementErrorCode as E, Permission, PrincipalId,
};
use rusqlite::Connection;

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
    super::m8_management::authorize_permission(
        db,
        &proof.lease,
        &proof.authority,
        Some(proof.permission),
        true,
        now,
    )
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
