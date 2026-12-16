use std::future::Future;

use serde::{Deserialize, Serialize};

use crate::{
    AccessContext, IdempotencyKey, M3Application, M3Error, M3ErrorCode, M3ReadAdapter,
    M3RegistryStore, Permission, PrincipalId, ProjectDiscoveryApplication,
    ProjectDiscoveryPlatform, ProjectId, ProjectObservation, RegistryCursor, ResourceKey, Revision,
    log_execution_step, log_path, m3_time_ms, require_m3,
};

pub const PROJECT_REFRESH_ALL_ACTION: &str = "projects.refreshAll";
pub const MAX_PROJECT_REFRESH_FAILURES: usize = 512;

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct ProjectRefreshSummary {
    pub updated: u32,
    pub unchanged: u32,
    pub failed: u32,
    pub failures: Vec<(ProjectId, M3ErrorCode)>,
    pub registered: u32,
    pub discovery_incomplete: bool,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub enum ProjectRefreshPhase {
    #[default]
    RegisteredProjects,
    Discovery,
    Complete,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct ProjectRefreshProgress {
    pub phase: ProjectRefreshPhase,
    pub cursor: Option<RegistryCursor<ProjectId>>,
    pub summary: ProjectRefreshSummary,
}

pub struct ProjectRefreshItem {
    pub cursor: RegistryCursor<ProjectId>,
    pub revision: Revision,
    pub observation: Result<ProjectObservation, M3ErrorCode>,
}

pub trait ProjectRefreshStore: M3RegistryStore {
    fn project_count(
        &self,
        caller: PrincipalId,
    ) -> impl Future<Output = Result<u64, M3Error>> + Send;

    fn read_project_refresh(
        &self,
        caller: PrincipalId,
        key: IdempotencyKey,
    ) -> impl Future<Output = Result<Option<ProjectRefreshProgress>, M3Error>> + Send;

    fn record_project_refresh(
        &self,
        caller: PrincipalId,
        key: IdempotencyKey,
        progress: ProjectRefreshProgress,
        item: Option<ProjectRefreshItem>,
        now_ms: u64,
    ) -> impl Future<Output = Result<ProjectRefreshProgress, M3Error>> + Send;

    fn register_project_from_refresh(
        &self,
        caller: PrincipalId,
        key: IdempotencyKey,
        observation: ProjectObservation,
        now_ms: u64,
    ) -> impl Future<Output = Result<(), M3Error>> + Send;
}

impl<S: ProjectRefreshStore, R: M3ReadAdapter> M3Application<S, R> {
    pub async fn refresh_all_projects<P: ProjectDiscoveryPlatform>(
        &self,
        access: &AccessContext,
        key: IdempotencyKey,
        discovery: &ProjectDiscoveryApplication<S, R, P>,
    ) -> Result<(ProjectRefreshSummary, bool), M3Error> {
        let _refresh = self.project_refresh.lock().await;
        require_m3(access, Permission::ProjectsRead)?;
        require_m3(access, Permission::ProjectsManage)?;
        if let Some(saved) = self
            .store
            .read_project_refresh(access.principal().clone(), key.clone())
            .await?
            && matches!(saved.phase, ProjectRefreshPhase::Complete)
        {
            return Ok((saved.summary, true));
        }
        let caller = access.principal();
        let batch = crate::Batch::new(crate::BatchKind::RefreshProjects, Some(&key));
        batch
            .run(&self.store, caller, async {
                let mut progress = self.refresh_registered(access, &key, &batch, 70).await?;
                if crate::workflow_resource_owner(caller) == PrincipalId::local_owner() {
                    let discovery_result = discovery.scan_for_refresh(caller, &key, &batch).await;
                    if batch.stopped() {
                        return Err(M3Error::new(M3ErrorCode::OperationCancelled));
                    }
                    // Discoveries update the same receipt in the transaction that registers each project.
                    progress = self
                        .store
                        .read_project_refresh(caller.clone(), key.clone())
                        .await?
                        .ok_or_else(|| M3Error::new(M3ErrorCode::Internal))?;
                    progress.summary.discovery_incomplete =
                        discovery_result.map_or(true, |report| {
                            report.reached_limit
                                || report.configuration_changed
                                || report.startup_recovery_pending
                        });
                }
                progress.phase = ProjectRefreshPhase::Complete;
                let progress = self
                    .store
                    .record_project_refresh(caller.clone(), key, progress, None, m3_time_ms()?)
                    .await?;
                Ok((progress.summary, false))
            })
            .await
    }

    /// Refreshes registered projects before optional discovery. Each committed observation and its
    /// continuation cursor share a transaction so the same key can resume after an interruption.
    pub async fn refresh_registered_projects(
        &self,
        access: &AccessContext,
        key: &IdempotencyKey,
    ) -> Result<ProjectRefreshProgress, M3Error> {
        require_m3(access, Permission::ProjectsRead)?;
        require_m3(access, Permission::ProjectsManage)?;
        let batch = crate::Batch::new(crate::BatchKind::RefreshProjects, Some(key));
        batch
            .run(
                &self.store,
                access.principal(),
                self.refresh_registered(access, key, &batch, 95),
            )
            .await
    }

    async fn refresh_registered(
        &self,
        access: &AccessContext,
        key: &IdempotencyKey,
        batch: &crate::Batch,
        end: u8,
    ) -> Result<ProjectRefreshProgress, M3Error> {
        let caller = access.principal();
        let mut progress = self
            .store
            .read_project_refresh(caller.clone(), key.clone())
            .await?
            .unwrap_or_default();
        let total = self.store.project_count(caller.clone()).await?;
        let done = u64::from(progress.summary.updated)
            + u64::from(progress.summary.unchanged)
            + u64::from(progress.summary.failed);
        batch.work.stage(crate::WorkStage::Pending, 0, end);
        batch.work.report(done, Some(total.max(done)));
        while matches!(progress.phase, ProjectRefreshPhase::RegisteredProjects) {
            let page = self
                .store
                .list_projects(caller.clone(), progress.cursor.clone(), 32)
                .await?;
            for project in page.projects {
                if batch.stopped() {
                    return Err(M3Error::new(M3ErrorCode::OperationCancelled));
                }
                let id = project.project_id;
                let _project = self.locks.acquire(vec![ResourceKey::Project(id)]).await;
                if batch.stopped() {
                    return Err(M3Error::new(M3ErrorCode::OperationCancelled));
                }
                let path = project.observation.root_path;
                let observation = match self.reader.inspect_project(path.clone()).await {
                    Ok(observation) => Ok(observation),
                    Err(error) => log_execution_step(
                        PROJECT_REFRESH_ALL_ACTION,
                        "inspect_project",
                        Some(log_path("project", path)),
                        std::future::ready(Err(error)),
                        |error| error.technical_path().map(str::to_owned),
                    )
                    .await
                    .map_err(|error| error.code()),
                };
                let item = ProjectRefreshItem {
                    cursor: RegistryCursor {
                        registered_at_ms: project.registered_at_ms,
                        id,
                    },
                    revision: project.revision,
                    observation,
                };
                progress = self
                    .store
                    .record_project_refresh(
                        caller.clone(),
                        key.clone(),
                        progress,
                        Some(item),
                        m3_time_ms()?,
                    )
                    .await?;
                batch.work.advance(1);
            }
            if page.next_cursor.is_none() {
                progress.phase = ProjectRefreshPhase::Discovery;
                progress.cursor = None;
                progress = self
                    .store
                    .record_project_refresh(
                        caller.clone(),
                        key.clone(),
                        progress,
                        None,
                        m3_time_ms()?,
                    )
                    .await?;
            }
        }
        Ok(progress)
    }
}
