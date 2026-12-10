//! Bounded, side-effect-free candidate query orchestration.
use crate::m7_candidate_bulk::{CandidateBulkActions, bulk_actions};
use crate::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex};

pub const MAX_CANDIDATE_RECORDS: usize = 100_000;
pub const MAX_CANDIDATE_SOURCES: usize = 4_096;
const MAX_CANDIDATE_PAGE_BYTES: usize = 1024 * 1024;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProjectCandidateRequest {
    pub project_id: String,
    pub expected_content_revision: u64,
    pub view: CandidateView,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected_snapshot: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cursor: Option<CandidateCursor>,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum CandidateView {
    Summary {
        #[serde(rename = "packageIds", skip_serializing_if = "Option::is_none")]
        package_ids: Option<Vec<String>>,
        #[serde(skip_serializing_if = "Option::is_none")]
        sources: Option<Vec<CandidateSourceOverride>>,
        #[serde(skip_serializing_if = "Option::is_none")]
        filter: Option<CandidateFilter>,
        #[serde(rename = "bulkPackageIds", skip_serializing_if = "Option::is_none")]
        bulk_package_ids: Option<Vec<String>>,
    },
    Versions {
        #[serde(rename = "packageId")]
        package_id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        source: Option<PackageSourceSelector>,
    },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CandidateFilter {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub search: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<CandidateFilterStatus>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<CandidateFilterSource>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CandidateFilterStatus {
    Installed,
    Available,
    Missing,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CandidateFilterSource {
    Local,
    Remote,
    UserPackage,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CandidateCursor {
    pub snapshot_fingerprint: String,
    pub query_fingerprint: String,
    pub offset: usize,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CandidateSnapshot {
    pub fingerprint: String,
    pub content_revision: u64,
    pub config_revision: u64,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "view", rename_all = "snake_case")]
pub enum CandidatePageItems {
    Summary {
        items: Vec<CandidateSummary>,
    },
    Versions {
        #[serde(rename = "packageId")]
        package_id: String,
        items: Vec<CandidateEvidence>,
    },
}

impl CandidatePageItems {
    fn len(&self) -> usize {
        match self {
            Self::Summary { items } => items.len(),
            Self::Versions { items, .. } => items.len(),
        }
    }

    fn truncate(&mut self, length: usize) {
        match self {
            Self::Summary { items } => items.truncate(length),
            Self::Versions { items, .. } => items.truncate(length),
        }
    }
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectCandidatePage {
    pub presentation_complete: bool,
    pub project_id: String,
    pub snapshot: CandidateSnapshot,
    pub show_prerelease: bool,
    pub catalog_complete: bool,
    #[serde(flatten)]
    pub page: CandidatePageItems,
    pub next_cursor: Option<CandidateCursor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bulk: Option<CandidateBulkActions>,
}

impl ProjectCandidatePage {
    fn fit(
        &mut self,
        offset: usize,
        total: usize,
        query_fingerprint: &str,
        encoded_size: impl Fn(&Self) -> Option<usize>,
    ) -> Result<(), CandidateQueryError> {
        loop {
            let count = self.page.len();
            let next_offset = offset + count;
            self.next_cursor = (count > 0 && next_offset < total).then(|| CandidateCursor {
                snapshot_fingerprint: self.snapshot.fingerprint.clone(),
                query_fingerprint: query_fingerprint.to_owned(),
                offset: next_offset,
            });
            let size = encoded_size(self).ok_or(CandidateQueryError::LimitExceeded)?;
            if size <= MAX_CANDIDATE_PAGE_BYTES {
                return Ok(());
            }
            if count <= 1 {
                return Err(CandidateQueryError::LimitExceeded);
            }
            self.page.truncate(count / 2);
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CandidateQueryError {
    InvalidInput,
    PermissionDenied,
    ProjectNotRegistered,
    ProjectManifestInvalid,
    RevisionConflict,
    EvidenceStale,
    LimitExceeded,
    Unavailable,
}

pub struct CandidateStoreSnapshot {
    pub project: ProjectRecord,
    pub entries: Vec<CandidateCatalogEntry>,
    pub fingerprint_records: Vec<String>,
    pub catalog_complete: bool,
    pub source_metadata: HashMap<String, CandidateSourceMetadata>,
}

#[derive(Clone, Debug)]
pub struct CandidateSourceMetadata {
    pub display_name: Option<String>,
    pub name: Option<String>,
    pub origin: ResourceOrigin,
    pub display_order: u32,
    pub kind: CandidateFilterSource,
    pub search_name: String,
}

pub struct CandidateStoreAuthority {
    pub project: ProjectObservation,
    pub project_revision: Revision,
    pub fingerprint_records: Vec<String>,
    pub catalog_complete: bool,
}

pub trait CandidateStore: Clone + Send + Sync + 'static {
    fn candidate_authority(
        &self,
        owner: PrincipalId,
        project: ProjectId,
        _settings: crate::ConfigPackageSettings,
    ) -> impl std::future::Future<Output = Result<CandidateStoreAuthority, CandidateQueryError>> + Send;

    fn candidate_snapshot(
        &self,
        owner: PrincipalId,
        project: ProjectId,
        package_ids: Option<Vec<String>>,
        _settings: crate::ConfigPackageSettings,
    ) -> impl std::future::Future<Output = Result<CandidateStoreSnapshot, CandidateQueryError>> + Send;
}
#[derive(Clone)]
pub struct CandidateProjectRead {
    pub project: ProjectObservation,
    pub presentations: ProjectPackagePresentations,
}

pub trait CandidateProjectReader: Clone + Send + Sync + 'static {
    fn read_candidate_project(
        &self,
        registered: &ProjectObservation,
    ) -> impl std::future::Future<Output = Result<CandidateProjectRead, CandidateQueryError>> + Send;
}

#[derive(Clone)]
struct CachedProjectRead {
    owner: PrincipalId,
    project_id: ProjectId,
    revision: Revision,
    read: Arc<CandidateProjectRead>,
}

pub trait CandidateEvidenceEngine: Clone + Send + Sync + 'static {
    fn summarize(
        &self,
        input: &CandidateEvidenceInput,
        package_ids: Option<&[String]>,
        sources: &[CandidateSourceOverride],
    ) -> Vec<CandidateSummary>;
    fn versions(
        &self,
        input: &CandidateEvidenceInput,
        package_id: &str,
        source: Option<&PackageSourceSelector>,
    ) -> Vec<CandidateEvidence>;
    fn fingerprint(&self, records: &[String]) -> String;
    fn encoded_request_size(&self, request: &ProjectCandidateRequest) -> Option<usize>;
    fn encoded_page_size(&self, page: &ProjectCandidatePage) -> Option<usize>;
}

#[derive(Clone)]
pub struct ProjectCandidateApplication<S, E, R> {
    store: S,
    engine: E,
    reader: R,
    locks: Arc<ResourceLockCoordinator>,
    project_read: Arc<Mutex<Option<CachedProjectRead>>>,
    config: M7OfficialApplication,
    summary: Arc<Mutex<Option<CachedSummary>>>,
}

#[derive(Clone)]
struct CachedSummary {
    owner: PrincipalId,
    query_fingerprint: String,
    snapshot_fingerprint: String,
    data: Arc<PreparedSummary>,
}

struct PreparedSummary {
    items: Vec<CandidateSummary>,
    source_metadata: HashMap<String, CandidateSourceMetadata>,
    presentation_complete: bool,
}

enum PreparedCandidates {
    Summary(Arc<PreparedSummary>),
    Versions {
        package_id: String,
        items: Vec<CandidateEvidence>,
        presentation_complete: bool,
    },
}

impl<S: CandidateStore, E: CandidateEvidenceEngine, R: CandidateProjectReader>
    ProjectCandidateApplication<S, E, R>
{
    pub fn new(store: S, engine: E, reader: R, config: M7OfficialApplication) -> Self {
        Self {
            store,
            engine,
            reader,
            locks: Arc::new(ResourceLockCoordinator::default()),
            project_read: Arc::new(Mutex::new(None)),
            config,
            summary: Arc::new(Mutex::new(None)),
        }
    }
    pub fn with_locks(mut self, locks: Arc<ResourceLockCoordinator>) -> Self {
        self.locks = locks;
        self
    }

    pub async fn query(
        &self,
        access: &AccessContext,
        request: ProjectCandidateRequest,
    ) -> Result<ProjectCandidatePage, CandidateQueryError> {
        for permission in [
            Permission::ProjectsRead,
            Permission::RepositoriesRead,
            Permission::PackagesRead,
            Permission::SettingsRead,
        ] {
            access
                .require(permission)
                .map_err(|_| CandidateQueryError::PermissionDenied)?;
        }
        let project_id =
            ProjectId::parse(&request.project_id).map_err(|_| CandidateQueryError::InvalidInput)?;
        if self
            .engine
            .encoded_request_size(&request)
            .is_none_or(|n| n > 64 * 1024)
        {
            return Err(CandidateQueryError::LimitExceeded);
        }
        let mut query_records = validate_request(&request)?;
        let base_query_fingerprint = self.engine.fingerprint(&query_records);
        let filter = match &request.view {
            CandidateView::Summary { filter, .. } => filter.as_ref(),
            CandidateView::Versions { .. } => None,
        };
        let bulk_request = match &request.view {
            CandidateView::Summary {
                bulk_package_ids: Some(ids),
                sources,
                ..
            } => Some((ids.as_slice(), sources.as_deref().unwrap_or_default())),
            _ => None,
        };
        let query_fingerprint = if let Some(filter) = filter {
            query_records.push("filter".to_owned());
            query_records.push(
                serde_json::to_string(filter).map_err(|_| CandidateQueryError::InvalidInput)?,
            );
            self.engine.fingerprint(&query_records)
        } else {
            base_query_fingerprint.clone()
        };
        if request
            .cursor
            .as_ref()
            .is_some_and(|c| c.query_fingerprint != query_fingerprint)
        {
            return Err(CandidateQueryError::InvalidInput);
        }
        // Share the project fence with Core package writers while combining registered
        // authority, repository snapshot and the normal filesystem read.
        let _project_guard = self
            .locks
            .acquire(vec![ResourceKey::Project(project_id)])
            .await;
        let config = self
            .config
            .candidate_settings()
            .await
            .map_err(|_| CandidateQueryError::Unavailable)?;
        let owner = access.principal();
        let cacheable_view = matches!(
            &request.view,
            CandidateView::Summary {
                package_ids: None,
                ..
            }
        );
        let cached = if cacheable_view {
            self.summary
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .as_ref()
                .filter(|cached| {
                    &cached.owner == owner && cached.query_fingerprint == base_query_fingerprint
                })
                .cloned()
        } else {
            None
        };
        let mut project_read = None;
        let reused = if let Some(cached) = cached {
            let authority = self
                .store
                .candidate_authority(owner.clone(), project_id, config.settings.packages.clone())
                .await?;
            let read = self
                .read_project(
                    &request,
                    owner,
                    project_id,
                    authority.project_revision,
                    &authority.project,
                )
                .await?;
            project_read = Some(read.clone());
            let mut records = authority.fingerprint_records;
            records.push(self.project_fingerprint(&read)?);
            let fingerprint = self.validated_fingerprint(
                &request,
                owner,
                &config,
                authority.project_revision,
                records,
            )?;
            (cached.snapshot_fingerprint == fingerprint).then_some((
                fingerprint,
                authority.catalog_complete,
                PreparedCandidates::Summary(cached.data),
            ))
        } else {
            None
        };
        let mut cache_update = None;
        let (fingerprint, catalog_complete, items) = if let Some(prepared) = reused {
            prepared
        } else {
            let ids = match &request.view {
                CandidateView::Summary { package_ids, .. } => package_ids.clone(),
                CandidateView::Versions { package_id, .. } => Some(vec![package_id.clone()]),
            };
            let snapshot = self
                .store
                .candidate_snapshot(
                    owner.clone(),
                    project_id,
                    ids,
                    config.settings.packages.clone(),
                )
                .await?;
            if snapshot.project.content_revision.get() != request.expected_content_revision {
                return Err(
                    if request.cursor.is_some() || request.expected_snapshot.is_some() {
                        CandidateQueryError::EvidenceStale
                    } else {
                        CandidateQueryError::RevisionConflict
                    },
                );
            }
            let read = match project_read {
                Some(read) => read,
                None => {
                    self.read_project(
                        &request,
                        owner,
                        project_id,
                        snapshot.project.content_revision,
                        &snapshot.project.observation,
                    )
                    .await?
                }
            };
            let mut records = snapshot.fingerprint_records;
            records.push(self.project_fingerprint(&read)?);
            let fingerprint = self.validated_fingerprint(
                &request,
                owner,
                &config,
                snapshot.project.content_revision,
                records,
            )?;
            let input = CandidateEvidenceInput {
                installed_presentations: read.presentations.clone(),
                source_metadata: snapshot.source_metadata.clone(),
                project: read.project.clone(),
                entries: snapshot.entries,
                settings: config.settings.packages.clone(),
            };
            let items = match &request.view {
                CandidateView::Summary {
                    package_ids,
                    sources,
                    ..
                } => {
                    let items = self.engine.summarize(
                        &input,
                        package_ids.as_deref(),
                        sources.as_deref().unwrap_or_default(),
                    );
                    // Raw M3 identities may be wider than the public candidate DTO.
                    if items.iter().any(|item| {
                        item.package_id.len() > 128
                            || item.requested_range.as_ref().is_some_and(|range| range.len() > 256)
                            || matches!(&item.installed, CandidateInstalled::Locked { version } if version.len() > 256)
                    }) {
                        return Err(CandidateQueryError::LimitExceeded);
                    }
                    if package_ids.is_none() {
                        let observed = items
                            .iter()
                            .map(|item| item.package_id.as_str())
                            .collect::<BTreeSet<_>>();
                        if observed.len() != items.len()
                            || input
                                .project
                                .locked_dependencies
                                .iter()
                                .any(|locked| !observed.contains(locked.package_id.as_str()))
                        {
                            return Err(CandidateQueryError::EvidenceStale);
                        }
                    }
                    let presentation_complete = input.installed_presentations.state
                        == PresentationState::Complete
                        && items
                            .iter()
                            .all(|item| item.presentation_state == PresentationState::Complete);
                    let data = Arc::new(PreparedSummary {
                        presentation_complete,
                        items,
                        source_metadata: snapshot.source_metadata,
                    });
                    // Retain one summary and cap both rows and their variable provider lists.
                    // Larger catalogues can still use the original bounded read path.
                    if cacheable_view
                        && data.items.len() <= 8_192
                        && data
                            .items
                            .iter()
                            .map(|item| item.providers.len())
                            .sum::<usize>()
                            <= 32_768
                    {
                        cache_update = Some(CachedSummary {
                            owner: owner.clone(),
                            query_fingerprint: base_query_fingerprint,
                            snapshot_fingerprint: fingerprint.clone(),
                            data: Arc::clone(&data),
                        });
                    }
                    PreparedCandidates::Summary(data)
                }
                CandidateView::Versions { package_id, source } => PreparedCandidates::Versions {
                    presentation_complete: input.installed_presentations.state
                        == PresentationState::Complete,
                    package_id: package_id.clone(),
                    items: self.engine.versions(&input, package_id, source.as_ref()),
                },
            };
            (fingerprint, snapshot.catalog_complete, items)
        };
        let presentation_complete = match &items {
            PreparedCandidates::Summary(data) => data.presentation_complete,
            PreparedCandidates::Versions {
                presentation_complete,
                ..
            } => *presentation_complete,
        };
        let offset = request.cursor.as_ref().map_or(0, |c| c.offset);
        let limit = request.limit.unwrap_or(64) as usize;
        let mut bulk = None;
        let (page, total) = match (items, filter) {
            (PreparedCandidates::Summary(data), _) if bulk_request.is_some() => {
                if let Some((ids, sources)) = bulk_request {
                    bulk = Some(bulk_actions(&data.items, ids, sources, catalog_complete));
                }
                (CandidatePageItems::Summary { items: Vec::new() }, 0)
            }
            (PreparedCandidates::Summary(data), None) => (
                CandidatePageItems::Summary {
                    items: data
                        .items
                        .iter()
                        .skip(offset)
                        .take(limit)
                        .cloned()
                        .collect(),
                },
                data.items.len(),
            ),
            (PreparedCandidates::Summary(data), Some(filter)) => {
                let search = filter.search.as_ref().map(|search| search.to_lowercase());
                let mut total = 0;
                let mut items = Vec::new();
                for item in &data.items {
                    if !matches_filter(item, &data.source_metadata, filter, search.as_deref()) {
                        continue;
                    }
                    if (offset..offset + limit).contains(&total) {
                        items.push(item.clone());
                    }
                    total += 1;
                }
                (CandidatePageItems::Summary { items }, total)
            }
            (
                PreparedCandidates::Versions {
                    package_id, items, ..
                },
                _,
            ) => {
                let total = items.len();
                (
                    CandidatePageItems::Versions {
                        package_id,
                        items: items.into_iter().skip(offset).take(limit).collect(),
                    },
                    total,
                )
            }
        };
        if total > MAX_CANDIDATE_RECORDS {
            return Err(CandidateQueryError::LimitExceeded);
        }
        if offset > total || (offset == total && offset != 0) {
            return Err(CandidateQueryError::InvalidInput);
        }
        if self
            .config
            .candidate_settings()
            .await
            .map_err(|_| CandidateQueryError::Unavailable)?
            != config
        {
            return Err(CandidateQueryError::EvidenceStale);
        }
        let mut page = ProjectCandidatePage {
            presentation_complete,
            project_id: request.project_id,
            snapshot: CandidateSnapshot {
                fingerprint,
                content_revision: request.expected_content_revision,
                config_revision: config.revision,
            },
            show_prerelease: config.settings.packages.show_prerelease,
            catalog_complete,
            page,
            next_cursor: None,
            bulk,
        };
        page.fit(offset, total, &query_fingerprint, |page| {
            self.engine.encoded_page_size(page)
        })?;
        if let Some(update) = cache_update {
            *self
                .summary
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(update);
        }
        Ok(page)
    }

    async fn read_project(
        &self,
        request: &ProjectCandidateRequest,
        owner: &PrincipalId,
        project_id: ProjectId,
        revision: Revision,
        registered: &ProjectObservation,
    ) -> Result<Arc<CandidateProjectRead>, CandidateQueryError> {
        if revision.get() != request.expected_content_revision {
            return Err(
                if request.cursor.is_some() || request.expected_snapshot.is_some() {
                    CandidateQueryError::EvidenceStale
                } else {
                    CandidateQueryError::RevisionConflict
                },
            );
        }
        if request.cursor.is_some() || request.expected_snapshot.is_some() {
            let cached = self
                .project_read
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .clone();
            if let Some(cached) = cached.filter(|cached| {
                &cached.owner == owner
                    && cached.project_id == project_id
                    && cached.revision == revision
            }) {
                return Ok(cached.read);
            }
        }
        let read = Arc::new(self.reader.read_candidate_project(registered).await?);
        *self
            .project_read
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(CachedProjectRead {
            owner: owner.clone(),
            project_id,
            revision,
            read: read.clone(),
        });
        Ok(read)
    }

    fn project_fingerprint(
        &self,
        read: &CandidateProjectRead,
    ) -> Result<String, CandidateQueryError> {
        let project =
            serde_json::to_string(&read.project).map_err(|_| CandidateQueryError::Unavailable)?;
        Ok(self
            .engine
            .fingerprint(&[project, read.presentations.fingerprint.clone()]))
    }

    fn validated_fingerprint(
        &self,
        request: &ProjectCandidateRequest,
        owner: &PrincipalId,
        config: &ConfigSnapshot,
        revision: Revision,
        mut records: Vec<String>,
    ) -> Result<String, CandidateQueryError> {
        if revision.get() != request.expected_content_revision {
            return Err(
                if request.cursor.is_some() || request.expected_snapshot.is_some() {
                    CandidateQueryError::EvidenceStale
                } else {
                    CandidateQueryError::RevisionConflict
                },
            );
        }
        records.extend([
            owner.as_str().to_owned(),
            config.revision.to_string(),
            config.settings.packages.show_prerelease.to_string(),
            config.settings.packages.prefer_prerelease.to_string(),
            config
                .settings
                .packages
                .hide_local_user_packages
                .to_string(),
        ]);
        let mut hidden = config.settings.packages.hidden_repository_ids.clone();
        records.push(
            serde_json::to_string(&config.settings.packages.hidden_repository_packages)
                .map_err(|_| CandidateQueryError::Unavailable)?,
        );
        hidden.sort();
        records.extend(hidden);
        let fingerprint = self.engine.fingerprint(&records);
        if request
            .expected_snapshot
            .as_ref()
            .is_some_and(|v| v != &fingerprint)
            || request
                .cursor
                .as_ref()
                .is_some_and(|c| c.snapshot_fingerprint != fingerprint)
        {
            return Err(CandidateQueryError::EvidenceStale);
        }
        Ok(fingerprint)
    }
}

fn source_key(source: &PackageSourceSelector) -> Result<String, CandidateQueryError> {
    Ok(match source {
        PackageSourceSelector::Repository { repository_id } => {
            RepositoryId::parse(repository_id).map_err(|_| CandidateQueryError::InvalidInput)?;
            format!("repository:{repository_id}")
        }
        PackageSourceSelector::UserPackage { user_package_id } => {
            format!("user_package:{user_package_id}")
        }
    })
}
fn package_valid(id: &str) -> bool {
    id.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
        && id.len() <= 128
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
}
fn digest_valid(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn matches_filter(
    item: &CandidateSummary,
    sources: &HashMap<String, CandidateSourceMetadata>,
    filter: &CandidateFilter,
    search: Option<&str>,
) -> bool {
    let installed = !matches!(item.installed, CandidateInstalled::Absent);
    let status_matches = match filter.status {
        None => true,
        Some(CandidateFilterStatus::Installed) => installed,
        Some(CandidateFilterStatus::Available) => !installed && !item.providers.is_empty(),
        Some(CandidateFilterStatus::Missing) => {
            !installed
                && item.providers.is_empty()
                && matches!(item.latest, CandidateChoice::None { .. })
        }
    };
    if !status_matches {
        return false;
    }
    let provider_metadata = || {
        item.providers
            .iter()
            .filter_map(|provider| sources.get(&source_key(&provider.source).ok()?))
    };
    filter
        .source
        .is_none_or(|kind| provider_metadata().any(|source| source.kind == kind))
        && search.is_none_or(|search| {
            item.package_id.to_lowercase().contains(search)
                || item
                    .display_name
                    .as_ref()
                    .is_some_and(|name| name.to_lowercase().contains(search))
                || item
                    .search_terms
                    .iter()
                    .any(|term| term.to_lowercase().contains(search))
                || provider_metadata().any(|source| source.search_name.contains(search))
        })
}

fn validate_request(request: &ProjectCandidateRequest) -> Result<Vec<String>, CandidateQueryError> {
    let invalid = CandidateQueryError::InvalidInput;
    if request.expected_content_revision == 0
        || request.expected_content_revision > i64::MAX as u64
        || request.limit.is_some_and(|v| !(1..=128).contains(&v))
        || request
            .expected_snapshot
            .as_deref()
            .is_some_and(|v| !digest_valid(v))
    {
        return Err(invalid);
    }
    if let Some(cursor) = &request.cursor
        && (cursor.offset > MAX_CANDIDATE_RECORDS
            || !digest_valid(&cursor.snapshot_fingerprint)
            || !digest_valid(&cursor.query_fingerprint)
            || request
                .expected_snapshot
                .as_ref()
                .is_some_and(|v| v != &cursor.snapshot_fingerprint))
    {
        return Err(invalid);
    }
    let mut records = vec![
        "project-candidates-query-v1".to_owned(),
        request.project_id.clone(),
    ];
    match &request.view {
        CandidateView::Summary {
            package_ids,
            sources,
            filter,
            bulk_package_ids,
        } => {
            if let Some(ids) = bulk_package_ids
                && (filter.is_some()
                    || package_ids.is_some()
                    || request.cursor.is_some()
                    || ids.len() > 4096
                    || ids.iter().any(|id| !package_valid(id))
                    || ids.iter().collect::<BTreeSet<_>>().len() != ids.len())
            {
                return Err(invalid);
            }
            if filter
                .as_ref()
                .and_then(|filter| filter.search.as_ref())
                .is_some_and(|search| {
                    search.chars().count() > 256 || search.chars().any(char::is_control)
                })
            {
                return Err(invalid);
            }
            records.push("summary".to_owned());
            if let Some(ids) = package_ids {
                if ids.is_empty() || ids.len() > 256 || ids.iter().any(|id| !package_valid(id)) {
                    return Err(invalid);
                }
                let ids_sorted = ids.iter().collect::<BTreeSet<_>>();
                if ids_sorted.len() != ids.len() {
                    return Err(invalid);
                }
                records.push("explicit".to_owned());
                records.extend(ids_sorted.into_iter().cloned());
            } else {
                records.push("all".to_owned());
            }
            records.push("sources".to_owned());
            let mut overrides = BTreeSet::new();
            let mut override_ids = BTreeSet::new();
            if let Some(sources) = sources {
                if sources.len() > 256 {
                    return Err(invalid);
                }
                for item in sources {
                    if !package_valid(&item.package_id)
                        || !override_ids.insert(&item.package_id)
                        || package_ids
                            .as_ref()
                            .is_some_and(|ids| !ids.contains(&item.package_id))
                    {
                        return Err(invalid);
                    }
                    overrides.insert((item.package_id.clone(), source_key(&item.source)?));
                }
            }
            for (id, source) in overrides {
                records.extend([id, source]);
            }
        }
        CandidateView::Versions { package_id, source } => {
            if !package_valid(package_id) {
                return Err(invalid);
            }
            records.extend([
                "versions".to_owned(),
                package_id.clone(),
                source
                    .as_ref()
                    .map(source_key)
                    .transpose()?
                    .unwrap_or_default(),
            ]);
        }
    }
    Ok(records)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ConfigSnapshot, ConfigStore, ConfigStoreError};
    use std::sync::Arc;

    #[test]
    fn oversized_candidate_pages_keep_every_row_reachable_through_the_cursor() {
        let items: Vec<_> = (1..=5)
            .map(|major| CandidateEvidence {
                version: format!("{major}.0.0"),
                source: PackageSourceSelector::Repository {
                    repository_id: "repository-a".to_owned(),
                },
                source_revision: 1,
                classification: CandidateClassification::Stable,
                relation: CandidateRelation::NotInstalled,
                unity: CandidateUnity::NotRequired,
                eligibility: CandidateEligibility::Eligible,
                reasons: vec![],
                manual_unity_override_allowed: false,
            })
            .collect();
        let mut page = ProjectCandidatePage {
            presentation_complete: true,
            project_id: "project".into(),
            snapshot: CandidateSnapshot {
                fingerprint: "a".repeat(64),
                content_revision: 1,
                config_revision: 1,
            },
            show_prerelease: false,
            catalog_complete: true,
            page: CandidatePageItems::Versions {
                package_id: "com.example.test".to_owned(),
                items: items.clone(),
            },
            next_cursor: None,
            bulk: None,
        };
        let encoded_size = |page: &ProjectCandidatePage| {
            Some((1 + page.page.len()) * MAX_CANDIDATE_PAGE_BYTES / 3)
        };
        let mut offset = 0;
        let mut read = Vec::new();
        loop {
            page.fit(offset, items.len(), "test-query", encoded_size)
                .expect("page fits by reducing its row count");
            let CandidatePageItems::Versions { items: batch, .. } = &mut page.page else {
                unreachable!()
            };
            read.extend(std::mem::take(batch));
            let Some(cursor) = &page.next_cursor else {
                break;
            };
            assert_eq!(cursor.offset, read.len());
            assert_eq!(cursor.query_fingerprint, "test-query");
            assert_eq!(cursor.snapshot_fingerprint, page.snapshot.fingerprint);
            offset = cursor.offset;
            batch.extend_from_slice(&items[offset..]);
        }
        assert_eq!(read, items);
        page.page = CandidatePageItems::Versions {
            package_id: "com.example.test".to_owned(),
            items: vec![items[0].clone()],
        };
        assert_eq!(
            page.fit(0, 1, "test-query", |_| Some(MAX_CANDIDATE_PAGE_BYTES + 1)),
            Err(CandidateQueryError::LimitExceeded)
        );
    }

    fn request() -> ProjectCandidateRequest {
        ProjectCandidateRequest {
            project_id: "11111111-1111-4111-8111-111111111111".into(),
            expected_content_revision: 1,
            view: CandidateView::Summary {
                package_ids: Some(vec!["com.example.b".into(), "com.example.a".into()]),
                sources: None,
                bulk_package_ids: None,
                filter: None,
            },
            limit: None,
            expected_snapshot: None,
            cursor: None,
        }
    }
    #[test]
    fn canonical_query_ignores_order_and_page_size_but_binds_view_and_sources() {
        let a = request();
        let mut b = a.clone();
        b.limit = Some(128);
        if let CandidateView::Summary {
            package_ids: Some(ids),
            ..
        } = &mut b.view
        {
            ids.reverse();
        }
        assert_eq!(
            validate_request(&a).expect("candidate fixture or query must succeed"),
            validate_request(&b).expect("candidate fixture or query must succeed")
        );
        b.view = CandidateView::Versions {
            package_id: "com.example.a".into(),
            source: None,
        };
        assert_ne!(
            validate_request(&a).expect("candidate fixture or query must succeed"),
            validate_request(&b).expect("candidate fixture or query must succeed")
        );
    }
    #[test]
    fn rejects_duplicate_out_of_subset_and_cursor_mismatches() {
        let mut r = request();
        r.view = CandidateView::Summary {
            package_ids: Some(vec!["com.example.a".into(); 2]),
            sources: None,
            bulk_package_ids: None,
            filter: None,
        };
        assert_eq!(validate_request(&r), Err(CandidateQueryError::InvalidInput));
        r = request();
        if let CandidateView::Summary { sources, .. } = &mut r.view {
            *sources = Some(vec![CandidateSourceOverride {
                package_id: "com.example.other".into(),
                source: PackageSourceSelector::Repository {
                    repository_id: "22222222-2222-4222-8222-222222222222".into(),
                },
            }]);
        }
        assert_eq!(validate_request(&r), Err(CandidateQueryError::InvalidInput));
        r = request();
        r.expected_snapshot = Some("a".repeat(64));
        r.cursor = Some(CandidateCursor {
            snapshot_fingerprint: "b".repeat(64),
            query_fingerprint: "c".repeat(64),
            offset: 1,
        });
        assert_eq!(validate_request(&r), Err(CandidateQueryError::InvalidInput));
        r = request();
        r.limit = Some(129);
        assert_eq!(validate_request(&r), Err(CandidateQueryError::InvalidInput));
        r = request();
        r.view = CandidateView::Summary {
            package_ids: Some((0..257).map(|i| format!("com.example.{i}")).collect()),
            sources: None,
            bulk_package_ids: None,
            filter: None,
        };
        assert_eq!(validate_request(&r), Err(CandidateQueryError::InvalidInput));
    }
    #[derive(Clone)]
    struct NeverRead;
    impl CandidateStore for NeverRead {
        async fn candidate_authority(
            &self,
            _: PrincipalId,
            _: ProjectId,
            _settings: crate::ConfigPackageSettings,
        ) -> Result<CandidateStoreAuthority, CandidateQueryError> {
            panic!("unauthorized query reached store")
        }

        async fn candidate_snapshot(
            &self,
            _: PrincipalId,
            _: ProjectId,
            _: Option<Vec<String>>,
            _settings: crate::ConfigPackageSettings,
        ) -> Result<CandidateStoreSnapshot, CandidateQueryError> {
            panic!("unauthorized query reached store")
        }
    }
    impl CandidateProjectReader for NeverRead {
        async fn read_candidate_project(
            &self,
            _: &ProjectObservation,
        ) -> Result<CandidateProjectRead, CandidateQueryError> {
            panic!("must not read project files before authorization and input validation")
        }
    }
    impl CandidateEvidenceEngine for NeverRead {
        fn summarize(
            &self,
            _: &CandidateEvidenceInput,
            _: Option<&[String]>,
            _: &[CandidateSourceOverride],
        ) -> Vec<CandidateSummary> {
            panic!()
        }
        fn versions(
            &self,
            _: &CandidateEvidenceInput,
            _: &str,
            _: Option<&PackageSourceSelector>,
        ) -> Vec<CandidateEvidence> {
            panic!()
        }
        fn fingerprint(&self, _: &[String]) -> String {
            panic!()
        }
        fn encoded_request_size(&self, _: &ProjectCandidateRequest) -> Option<usize> {
            panic!()
        }
        fn encoded_page_size(&self, _: &ProjectCandidatePage) -> Option<usize> {
            panic!()
        }
    }
    impl crate::UnityHubLauncher for NeverRead {
        fn launch(&self, _: &str) -> Result<(), crate::UnityHubOpenError> {
            panic!("candidate reads must not launch Hub")
        }
    }
    impl crate::StorageDirectoryPlatform for NeverRead {
        fn default_directories(
            &self,
        ) -> Result<crate::StorageDirectories, crate::OfficialGuiError> {
            panic!("candidate reads must not resolve directory defaults")
        }
        fn normalize_directory(&self, _: &str) -> Result<String, crate::OfficialGuiError> {
            panic!("candidate reads must not validate directories")
        }
    }
    impl crate::UnityHubPlatform for NeverRead {
        fn normalize_path(&self, _: &str) -> Result<String, crate::OfficialGuiError> {
            panic!("candidate reads must not validate Hub")
        }
        fn inspect(&self, _: Option<&str>) -> crate::UnityHubLocation {
            panic!("candidate reads must not inspect Hub")
        }
    }
    impl ConfigStore for NeverRead {
        fn initialize(&self) -> Result<ConfigSnapshot, ConfigStoreError> {
            panic!("must not initialize config")
        }
        fn load(&self) -> Result<ConfigSnapshot, ConfigStoreError> {
            panic!("must not load config")
        }
        fn publish(&self, _: &ConfigSnapshot) -> Result<(), ConfigStoreError> {
            panic!("must not publish config")
        }
    }
    #[tokio::test]
    async fn all_four_capabilities_and_valid_target_are_required_before_reads() {
        let application = ProjectCandidateApplication::new(
            NeverRead,
            NeverRead,
            NeverRead,
            M7OfficialApplication::new(
                Arc::new(NeverRead),
                Arc::new(NeverRead),
                Arc::new(NeverRead),
                Arc::new(NeverRead),
            ),
        );
        let permissions = [
            Permission::ProjectsRead,
            Permission::RepositoriesRead,
            Permission::PackagesRead,
            Permission::SettingsRead,
        ];
        for omitted in permissions {
            let access = AccessContext::new(
                PrincipalId::local_owner(),
                permissions.into_iter().filter(|p| *p != omitted),
            );
            assert_eq!(
                application
                    .query(&access, request())
                    .await
                    .expect_err("query must be denied"),
                CandidateQueryError::PermissionDenied
            );
        }
        let access = AccessContext::new(PrincipalId::local_owner(), permissions);
        let mut invalid_target = request();
        invalid_target.project_id = "invalid-target".into();
        assert_eq!(
            application
                .query(&access, invalid_target)
                .await
                .expect_err("target identity is still validated"),
            CandidateQueryError::InvalidInput
        );
    }

    #[derive(Clone)]
    struct QueryIdentityEngine {
        original_records: Vec<String>,
    }

    impl CandidateEvidenceEngine for QueryIdentityEngine {
        fn summarize(
            &self,
            _: &CandidateEvidenceInput,
            _: Option<&[String]>,
            _: &[CandidateSourceOverride],
        ) -> Vec<CandidateSummary> {
            panic!("changed query must be rejected before candidate computation")
        }
        fn versions(
            &self,
            _: &CandidateEvidenceInput,
            _: &str,
            _: Option<&PackageSourceSelector>,
        ) -> Vec<CandidateEvidence> {
            panic!("changed query must be rejected before candidate computation")
        }
        fn fingerprint(&self, records: &[String]) -> String {
            if records == self.original_records {
                "a".repeat(64)
            } else {
                "b".repeat(64)
            }
        }
        fn encoded_request_size(&self, _: &ProjectCandidateRequest) -> Option<usize> {
            Some(1024)
        }
        fn encoded_page_size(&self, _: &ProjectCandidatePage) -> Option<usize> {
            panic!("changed query cannot produce a page")
        }
    }

    #[tokio::test]
    async fn changed_cursor_ids_source_and_view_are_rejected_before_snapshot_reads() {
        let baseline = request();
        let engine = QueryIdentityEngine {
            original_records: validate_request(&baseline).expect("valid baseline query"),
        };
        let application = ProjectCandidateApplication::new(
            NeverRead,
            engine,
            NeverRead,
            M7OfficialApplication::new(
                Arc::new(NeverRead),
                Arc::new(NeverRead),
                Arc::new(NeverRead),
                Arc::new(NeverRead),
            ),
        );
        let mut continued = baseline.clone();
        continued.cursor = Some(CandidateCursor {
            snapshot_fingerprint: "c".repeat(64),
            query_fingerprint: "a".repeat(64),
            offset: 1,
        });
        let mut changed_ids = continued.clone();
        changed_ids.view = CandidateView::Summary {
            package_ids: Some(vec!["com.example.c".into()]),
            sources: None,
            bulk_package_ids: None,
            filter: None,
        };
        let mut changed_source = continued.clone();
        if let CandidateView::Summary { sources, .. } = &mut changed_source.view {
            *sources = Some(vec![CandidateSourceOverride {
                package_id: "com.example.a".into(),
                source: PackageSourceSelector::Repository {
                    repository_id: "22222222-2222-4222-8222-222222222222".into(),
                },
            }]);
        }
        let mut changed_view = continued;
        changed_view.view = CandidateView::Versions {
            package_id: "com.example.a".into(),
            source: None,
        };
        for changed in [changed_ids, changed_source, changed_view] {
            assert_eq!(
                application
                    .query(&AccessContext::local_owner(), changed)
                    .await
                    .expect_err("cursor cannot continue a different query"),
                CandidateQueryError::InvalidInput
            );
        }
    }
}

#[cfg(test)]
mod presentation_filter_tests {
    use super::*;
    #[test]
    fn aliases_and_keywords_are_searchable_but_not_serialized() {
        let empty = CandidateChoice::None {
            reasons: vec![CandidateReason::NoVisibleCandidate],
        };
        let row = CandidateSummary {
            requested_range: None,
            description: None,
            localizations: Default::default(),
            installed_yanked: None,
            presentation_state: PresentationState::Unobserved,
            search_terms: vec!["HiddenAlias".into()],
            package_id: "com.example.package".into(),
            display_name: None,
            links: None,
            providers: vec![],
            direct: false,
            installed: CandidateInstalled::Absent,
            latest: empty.clone(),
            latest_stable: empty.clone(),
            recommended: empty.clone(),
            project_latest: empty.clone(),
            project_latest_stable: empty,
            update: CandidateUpdate::NoUpdate {
                reason: CandidateNoUpdateReason::NotInstalled,
            },
            stable_update: CandidateUpdate::NoUpdate {
                reason: CandidateNoUpdateReason::NotInstalled,
            },
        };
        assert!(matches_filter(
            &row,
            &HashMap::new(),
            &CandidateFilter {
                search: Some("hiddenalias".into()),
                status: None,
                source: None
            },
            Some("hiddenalias")
        ));
        let encoded = serde_json::to_string(&row).expect("presentation fixture or query succeeds");
        assert!(!encoded.contains("HiddenAlias"));
        assert!(!encoded.contains("searchTerms"));
    }
}
