//! Track a batch alongside the use case's own (potentially large) result and
//! replay receipt. Only the counts and task lifecycle are public here.
use crate::{
    IdempotencyKey, M3Error, M3ErrorCode, M5UnityError, M5UnityErrorCode, OperationId, Permission,
    PrincipalId, RepositoryListError, StateStore, StoreError, StoreErrorKind, Work, WorkUnit,
};
use sha2::{Digest, Sha256};
use std::{future::Future, time::Duration};
use tokio::sync::watch;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BatchKind {
    RefreshRepositories,
    ReviewRepositories,
    ImportRepositories,
    RefreshProjects,
    DiscoverProjects,
    DiscoverEditors,
}

impl BatchKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::RefreshRepositories => "repositories.refreshAll",
            Self::ReviewRepositories => "repositories.listImport.preview",
            Self::ImportRepositories => "repositories.listImport.apply",
            Self::RefreshProjects => "projects.refreshAll",
            Self::DiscoverProjects => "projects.discover",
            Self::DiscoverEditors => "unity.installations.refresh",
        }
    }

    pub fn permissions(self) -> &'static [Permission] {
        match self {
            Self::RefreshRepositories | Self::ReviewRepositories | Self::ImportRepositories => {
                &[Permission::RepositoriesRead, Permission::RepositoriesManage]
            }
            Self::RefreshProjects | Self::DiscoverProjects => {
                &[Permission::ProjectsRead, Permission::ProjectsManage]
            }
            Self::DiscoverEditors => &[Permission::UnityManage],
        }
    }

    pub fn matches(name: &str) -> bool {
        [
            Self::RefreshRepositories,
            Self::ReviewRepositories,
            Self::ImportRepositories,
            Self::RefreshProjects,
            Self::DiscoverProjects,
            Self::DiscoverEditors,
        ]
        .iter()
        .any(|kind| kind.name() == name)
    }
}

pub enum BatchOutcome {
    Completed,
    Cancelled,
    Failed,
    Interrupted,
}

pub trait BatchStore: StateStore {
    fn start_batch(
        &self,
        id: OperationId,
        owner: PrincipalId,
        kind: BatchKind,
        tag: Option<String>,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;
    fn finish_batch(
        &self,
        id: OperationId,
        outcome: BatchOutcome,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;
}

pub(crate) struct Batch {
    pub work: Work,
    kind: BatchKind,
    tag: Option<String>,
    pub stop: watch::Sender<bool>,
}

impl Batch {
    pub fn new(kind: BatchKind, key: Option<&IdempotencyKey>) -> Self {
        let tag = key.map(|key| {
            let mut sha = Sha256::new();
            sha.update(kind.name());
            sha.update(b"\n");
            sha.update(key.as_str());
            crate::encode_hex(&sha.finalize())
        });
        Self {
            work: Work::new(0, 95),
            kind,
            tag,
            stop: watch::channel(false).0,
        }
    }

    pub fn stopped(&self) -> bool {
        *self.stop.borrow()
    }

    pub fn run<S: BatchStore, T, E: BatchError>(
        &self,
        store: &S,
        owner: &PrincipalId,
        job: impl Future<Output = Result<T, E>>,
    ) -> impl Future<Output = Result<T, E>> {
        // Bound the size of the enclosing RPC and cancellation futures. A
        // batch can embed a complete import or a second project discovery.
        let job = Box::pin(job);
        async move {
            // The store worker may commit after its caller drops the reply.
            // Install the guard before queueing admission on that same worker.
            let id = OperationId::new();
            let mut guard = BatchGuard(store.clone(), Some(id));
            if let Err(error) = store
                .start_batch(id, owner.clone(), self.kind, self.tag.clone())
                .await
            {
                guard.1 = None;
                return Err(E::store(error));
            }
            let monitor = async {
                let mut timer = tokio::time::interval(Duration::from_millis(150));
                timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
                loop {
                    timer.tick().await;
                    if self.stopped() || store.cancellation_requested(id).await.unwrap_or(false) {
                        self.stop.send_replace(true);
                        std::future::pending::<()>().await;
                    }
                }
            };
            let result = tokio::select! {
                result = self.work.track(store,id,WorkUnit::Steps,job) => result,
                () = monitor => unreachable!(),
            };
            let outcome = match &result {
                Err(error) if error.cancelled() => BatchOutcome::Cancelled,
                Err(_) => BatchOutcome::Failed,
                Ok(_) if self.stopped() && !self.work.is_complete() => BatchOutcome::Cancelled,
                Ok(_) => BatchOutcome::Completed,
            };
            store.finish_batch(id, outcome).await.map_err(E::store)?;
            guard.1 = None;
            result
        }
    }
}

// A dropped caller must not leave the daemon permanently blocked or replay
// a partially applied import. Restart recovery covers loss of the runtime.
struct BatchGuard<S: BatchStore>(S, Option<OperationId>);
impl<S: BatchStore> Drop for BatchGuard<S> {
    fn drop(&mut self) {
        if let Some(id) = self.1
            && let Ok(runtime) = tokio::runtime::Handle::try_current()
        {
            let store = self.0.clone();
            runtime.spawn(async move {
                let _ = store.finish_batch(id, BatchOutcome::Interrupted).await;
            });
        }
    }
}

pub(crate) trait BatchError {
    fn store(error: StoreError) -> Self;
    fn cancelled(&self) -> bool {
        false
    }
}

impl BatchError for M3Error {
    fn store(error: StoreError) -> Self {
        M3Error::new(match error.kind() {
            StoreErrorKind::PermissionDenied => M3ErrorCode::PermissionDenied,
            StoreErrorKind::IdempotencyConflict => M3ErrorCode::IdempotencyConflict,
            _ => M3ErrorCode::StoreUnavailable,
        })
        .with_source(error)
    }
    fn cancelled(&self) -> bool {
        self.code() == M3ErrorCode::OperationCancelled
    }
}
impl BatchError for M5UnityError {
    fn store(error: StoreError) -> Self {
        M5UnityError::new(match error.kind() {
            StoreErrorKind::PermissionDenied => M5UnityErrorCode::PermissionDenied,
            StoreErrorKind::IdempotencyConflict => M5UnityErrorCode::IdempotencyConflict,
            _ => M5UnityErrorCode::StoreUnavailable,
        })
        .with_source(error)
    }
    fn cancelled(&self) -> bool {
        self.code() == M5UnityErrorCode::OperationCancelled
    }
}
impl BatchError for RepositoryListError {
    fn store(error: StoreError) -> Self {
        RepositoryListError(match error.kind() {
            StoreErrorKind::PermissionDenied => "permission_denied",
            StoreErrorKind::IdempotencyConflict => "idempotency_conflict",
            _ => "store_unavailable",
        })
    }
}
