use crate::{
    AccessContext, IdempotencyKey, M3Application, M3Error, M3ErrorCode, M3ReadAdapter,
    M3RegistryStore, M5UnityApplication, M5UnityPlatform, M5UnityStore, ManifestState, Permission,
    ProjectDiscoveryMode, ProjectId, ProjectObservation, ProjectRecord, ResourceKey, Revision,
    SyncWrite, UnityWriterStateKind, m3_time_ms, require_m3,
};

/// The adapter publishes the canonical empty VPM manifest or verifies an identical prior publication.
pub trait VpmInitializationAdapter: M3ReadAdapter {
    fn initialize_vpm_manifest(&self, project: &ProjectObservation) -> Result<(), M3Error>;
}

impl<S: M3RegistryStore + M5UnityStore, R: VpmInitializationAdapter> M3Application<S, R> {
    pub async fn initialize_vpm<P: M5UnityPlatform>(
        &self,
        access: &AccessContext,
        id: ProjectId,
        expected: Revision,
        key: IdempotencyKey,
        unity: &M5UnityApplication<S, P>,
    ) -> Result<SyncWrite<ProjectRecord>, M3Error> {
        require_m3(access, Permission::ProjectsRead)?;
        require_m3(access, Permission::ProjectsManage)?;
        require_m3(access, Permission::UnityRead)?;
        // Serialize receipt checks for the same caller key even across projects.
        let _initialization = self.vpm_initialization.lock().await;
        let _project = self.locks.acquire(vec![ResourceKey::Project(id)]).await;
        let caller = access.principal().clone();
        if let Some(response) = self
            .store
            .replay_project_vpm_initialization(caller.clone(), id, expected, key.clone())
            .await?
        {
            return Ok(response);
        }
        if self.locks.project_recovery_pending() {
            return Err(M3Error::new(M3ErrorCode::ProjectInaccessible));
        }
        let current = self.store.get_project(caller.clone(), id).await?;
        if current.revision != expected {
            return Err(M3Error::new(M3ErrorCode::RevisionConflict));
        }
        if current.observation.vpm_manifest != ManifestState::Missing {
            return Err(M3Error::new(M3ErrorCode::InvalidInput));
        }
        let observation = self
            .reader
            .inspect_project(
                current.observation.root_path,
                ProjectDiscoveryMode::ExactRoot,
            )
            .await?;
        require_same_project(&current.observation.path_identity_key, &observation)?;
        let writer = unity
            .writer_state_unchecked(access, id)
            .await
            .map_err(|cause| M3Error::new(M3ErrorCode::ProjectInaccessible).with_source(cause))?;
        match writer.state {
            UnityWriterStateKind::RunningConfirmed => {
                return Err(M3Error::new(M3ErrorCode::UnityProjectRunning));
            }
            UnityWriterStateKind::RunningSuspected => {
                return Err(M3Error::new(M3ErrorCode::UnityLaunchStateUncertain));
            }
            UnityWriterStateKind::NotObserved | UnityWriterStateKind::Unknown => {}
        }
        self.reader.initialize_vpm_manifest(&observation)?;
        let refreshed = self
            .reader
            .inspect_project(observation.root_path, ProjectDiscoveryMode::ExactRoot)
            .await?;
        require_same_project(&observation.path_identity_key, &refreshed)?;
        if refreshed.vpm_manifest != ManifestState::Valid
            || !refreshed.direct_dependencies.is_empty()
            || !refreshed.locked_dependencies.is_empty()
        {
            return Err(M3Error::new(M3ErrorCode::ProjectManifestInvalid));
        }
        self.store
            .commit_project_vpm_initialization(caller, id, expected, refreshed, key, m3_time_ms()?)
            .await
    }
}

fn require_same_project(identity: &[u8], observed: &ProjectObservation) -> Result<(), M3Error> {
    if observed.path_identity_key != identity {
        return Err(M3Error::new(M3ErrorCode::ProjectNotFound));
    }
    Ok(())
}
