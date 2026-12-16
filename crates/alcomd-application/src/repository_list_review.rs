use super::*;
use crate::{OperationId, RepositoryId, RepositoryObservation};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::io;

const REVIEW_LIFETIME: Duration = Duration::from_secs(600);
const REVIEW_LIMIT: usize = 8;
const PACKAGES_PER_PAGE: usize = 8;
const INITIAL_PACKAGE_BUDGET: usize = 512;
const CHANGED: RepositoryListError = RepositoryListError("repository_list_changed");
const EXPIRED: RepositoryListError = RepositoryListError("repository_list_preview_expired");

pub struct ImportReviewRequest {
    pub path: String,
    pub fingerprint: String,
    pub key: IdempotencyKey,
    pub overwrite_existing: bool,
    pub previous: Option<OperationId>,
}

#[derive(Clone, Copy, Eq, PartialEq, Debug)]
pub enum ImportReviewStatus {
    Ready,
    Update,
    Existing,
    Failed,
    Unprocessed,
}

#[derive(Clone)]
pub struct ImportReviewItem {
    pub line: u32,
    pub status: ImportReviewStatus,
    pub name: Option<String>,
    pub package_count: Option<u32>,
    pub packages: Option<Vec<String>>,
    pub code: Option<M3ErrorCode>,
}

pub struct ImportReviewResult {
    pub id: OperationId,
    pub items: Vec<ImportReviewItem>,
}

#[derive(Clone, Copy)]
pub(super) enum ReviewedRepository {
    New([u8; 32]),
    Update {
        id: RepositoryId,
        revision: u64,
        downloaded: Option<[u8; 32]>,
    },
}

#[derive(Clone)]
struct ReviewedRow {
    item: ImportReviewItem,
    evidence: Option<ReviewedRepository>,
}

#[derive(Clone, Eq, PartialEq)]
struct ReviewOwner(PrincipalId, Option<String>);

impl ReviewOwner {
    fn current(access: &AccessContext) -> Self {
        Self(
            access.principal().clone(),
            crate::workflow_authentication().map(|auth| auth.binding()),
        )
    }
}

struct Review {
    id: OperationId,
    owner: ReviewOwner,
    expires: Instant,
    path: String,
    fingerprint: String,
    format: RepositoryListFormat,
    overwrite: bool,
    rows: BTreeMap<u32, ReviewedRow>,
    configuration: Option<[u8; 32]>,
    applying: tokio::sync::Mutex<()>,
}

struct PreviewReceipt {
    owner: ReviewOwner,
    key: IdempotencyKey,
    fingerprint: [u8; 32],
    preview: OperationId,
    expires: Instant,
}

type ApplyResult = Result<Vec<(u32, RepositoryBatchItem)>, RepositoryListError>;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct RepositoryImportReceipt {
    pub native: bool,
    groups: Option<Vec<(RepositoryBatchItem, Vec<u32>)>>,
}

impl RepositoryImportReceipt {
    #[must_use]
    pub const fn pending(native: bool) -> Self {
        Self {
            native,
            groups: None,
        }
    }

    fn completed(native: bool, items: &[(u32, RepositoryBatchItem)]) -> Self {
        // Group outcome codes once so a full 4096-line receipt fits the existing row limit.
        let mut groups: Vec<(RepositoryBatchItem, Vec<u32>)> = Vec::new();
        for &(line, outcome) in items {
            if let Some((_, lines)) = groups.iter_mut().find(|(value, _)| *value == outcome) {
                lines.push(line);
            } else {
                groups.push((outcome, vec![line]));
            }
        }
        Self {
            native,
            groups: Some(groups),
        }
    }

    #[must_use]
    pub const fn is_complete(&self) -> bool {
        self.groups.is_some()
    }

    fn items(self) -> Option<Vec<(u32, RepositoryBatchItem)>> {
        self.groups.map(|groups| {
            let mut items: Vec<_> = groups
                .into_iter()
                .flat_map(|(outcome, lines)| lines.into_iter().map(move |line| (line, outcome)))
                .collect();
            items.sort_by_key(|(line, _)| *line);
            items
        })
    }
}

pub trait RepositoryImportReceipts: Send + Sync {
    fn repository_import_receipt(
        &self,
        caller: PrincipalId,
        key: IdempotencyKey,
        fingerprint: String,
    ) -> impl Future<Output = Result<Option<RepositoryImportReceipt>, M3Error>> + Send;
    fn save_repository_import_receipt(
        &self,
        caller: PrincipalId,
        key: IdempotencyKey,
        fingerprint: String,
        receipt: RepositoryImportReceipt,
        now_ms: u64,
    ) -> impl Future<Output = Result<(), M3Error>> + Send;
}

#[derive(Default)]
pub(super) struct ImportReviews {
    previews: VecDeque<Arc<Review>>,
    receipts: VecDeque<PreviewReceipt>,
}

impl<S: RepositoryListStore + M3RegistryStore, F: RepositoryListFiles>
    RepositoryListApplication<S, F>
{
    pub async fn preview_import<R: M3ReadAdapter>(
        &self,
        access: &AccessContext,
        registry: &M3Application<S, R>,
        request: ImportReviewRequest,
    ) -> Result<ImportReviewResult, RepositoryListError> {
        require(access, true)?;
        require_import_manage(access)?;
        let owner = ReviewOwner::current(access);
        let (control, stop) =
            ImportGuard::start(&self.imports, (owner.0.clone(), request.key.clone()))?;
        let fingerprint = Sha256::digest(
            serde_json::to_vec(&(
                &request.path,
                &request.fingerprint,
                request.overwrite_existing,
                request.previous,
            ))
            .map_err(|_| RepositoryListError("internal_error"))?,
        )
        .into();
        let replay = {
            let state = self
                .reviews
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            state
                .receipts
                .iter()
                .find(|receipt| receipt.owner == owner && receipt.key == request.key)
                .map(|receipt| (receipt.fingerprint, receipt.preview))
        };
        if let Some((recorded_fingerprint, preview)) = replay {
            if recorded_fingerprint != fingerprint {
                return Err(RepositoryListError("idempotency_conflict"));
            }
            let review = self.review(&owner, preview)?;
            self.require_import_format(access, review.format)?;
            return Ok(ImportReviewResult {
                id: preview,
                items: review.rows.values().map(|row| row.item.clone()).collect(),
            });
        }
        let prior = request
            .previous
            .map(|id| self.review(&owner, id))
            .transpose()?;
        let _revision = match &prior {
            Some(review) => Some(
                review
                    .applying
                    .try_lock()
                    .map_err(|_| RepositoryListError("idempotency_conflict"))?,
            ),
            _ => None,
        };
        if let Some(previous) = request.previous {
            self.review(&owner, previous)?;
        }
        if prior.as_ref().is_some_and(|prior| {
            prior.path != request.path
                || prior.fingerprint != request.fingerprint
                || prior.overwrite != request.overwrite_existing
        }) {
            return Err(CHANGED);
        }
        let inspection = self
            .read_import(&request.path, &request.fingerprint)
            .await?;
        self.require_import_format(access, inspection.format)?;
        let mut records = self.snapshot(access).await?.repositories;
        let configuration = if inspection.format == RepositoryListFormat::Native {
            records = self.attach_configuration(access, records).await?;
            Some(configuration_digest(&records)?)
        } else {
            None
        };
        if prior
            .as_ref()
            .is_some_and(|prior| prior.configuration != configuration)
        {
            return Err(CHANGED);
        }
        let mut batch = crate::Batch::new(crate::BatchKind::ReviewRepositories, Some(&request.key));
        batch.stop = control.stop.clone();
        batch.work.report(0, Some(inspection.entries.len() as u64));
        batch
            .run(&self.store, access.principal(), async {
                let mut rows = prior
                    .as_ref()
                    .map_or_else(BTreeMap::new, |review| review.rows.clone());
                let mut jobs = tokio::task::JoinSet::new();
                let records: Arc<[_]> = records.into();
                for entry in inspection.entries {
                    let line = entry.line;
                    if rows.get(&line).is_some_and(|row| {
                        !matches!(
                            row.item.status,
                            ImportReviewStatus::Failed | ImportReviewStatus::Unprocessed
                        )
                    }) {
                        batch.work.advance(1);
                        continue;
                    }
                    if entry.source.is_none()
                        || (inspection.format == RepositoryListFormat::Legacy
                            && entry.status != RepositoryListEntryStatus::Candidate)
                    {
                        batch.work.advance(1);
                        continue;
                    }
                    let existing = records
                        .iter()
                        .find(|record| Some(&record.source) == entry.source.as_ref());
                    if existing.is_some()
                        && (inspection.format == RepositoryListFormat::Legacy
                            || !request.overwrite_existing)
                    {
                        rows.insert(line, empty_row(line, ImportReviewStatus::Existing, None));
                        batch.work.advance(1);
                        continue;
                    }
                    if *stop.borrow() {
                        rows.insert(line, empty_row(line, ImportReviewStatus::Unprocessed, None));
                        continue;
                    }
                    let (registry, access, records) =
                        (registry.clone(), access.clone(), Arc::clone(&records));
                    jobs.spawn(crate::m8_workflows::carry_workflow_authentication(
                        async move {
                            match read_review_row(&access, &registry, entry, &records).await {
                                Ok((observation, evidence)) => {
                                    ready_row(line, observation, evidence)
                                }
                                Err(error) => {
                                    empty_row(line, ImportReviewStatus::Failed, Some(error.code()))
                                }
                            }
                        },
                    ));
                    if jobs.len() == DOWNLOAD_CONCURRENCY {
                        collect_review_row(&mut jobs, &mut rows).await?;
                        batch.work.advance(1);
                    }
                }
                while !jobs.is_empty() {
                    collect_review_row(&mut jobs, &mut rows).await?;
                    batch.work.advance(1);
                }
                let mut budget = INITIAL_PACKAGE_BUDGET;
                for row in rows.values_mut() {
                    if let Some(packages) = &mut row.item.packages {
                        packages.truncate(budget);
                        budget -= packages.len();
                    }
                }
                let id = OperationId::new();
                let expires = Instant::now() + REVIEW_LIFETIME;
                let items = rows.values().map(|row| row.item.clone()).collect();
                let review = Review {
                    id,
                    owner: owner.clone(),
                    expires,
                    path: request.path,
                    fingerprint: request.fingerprint,
                    format: inspection.format,
                    overwrite: request.overwrite_existing,
                    rows,
                    configuration,
                    applying: tokio::sync::Mutex::new(()),
                };
                let mut state = self
                    .reviews
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                state.previews.retain(|value| {
                    value.expires > Instant::now() && Some(value.id) != request.previous
                });
                if state.previews.len() >= REVIEW_LIMIT {
                    state.previews.pop_front();
                }
                state.previews.push_back(Arc::new(review));
                state
                    .receipts
                    .retain(|receipt| receipt.expires > Instant::now());
                if state.receipts.len() >= REVIEW_LIMIT * 4 {
                    state.receipts.pop_front();
                }
                state.receipts.push_back(PreviewReceipt {
                    owner,
                    key: request.key,
                    fingerprint,
                    preview: id,
                    expires: expires + REVIEW_LIFETIME,
                });
                Ok(ImportReviewResult { id, items })
            })
            .await
    }

    pub async fn list_import_packages<R: M3ReadAdapter>(
        &self,
        access: &AccessContext,
        registry: &M3Application<S, R>,
        id: OperationId,
        line: u32,
        offset: u32,
    ) -> Result<Vec<String>, RepositoryListError> {
        require(access, true)?;
        require_import_manage(access)?;
        let owner = ReviewOwner::current(access);
        let review = self.review(&owner, id)?;
        self.require_import_format(access, review.format)?;
        let row = review.rows.get(&line).ok_or(CHANGED)?;
        let entry = self
            .read_import(&review.path, &review.fingerprint)
            .await?
            .entries
            .into_iter()
            .find(|entry| entry.line == line)
            .ok_or(CHANGED)?;
        let mut records = self.snapshot(access).await?.repositories;
        if let Some(observed) = review.configuration {
            records = self.attach_configuration(access, records).await?;
            if configuration_digest(&records)? != observed {
                return Err(CHANGED);
            }
        }
        let (observation, evidence) = read_review_row(access, registry, entry, &records)
            .await
            .map_err(|_| CHANGED)?;
        if !matches!((row.evidence, evidence), (Some(a), b) if reviewed_matches(a, b)) {
            return Err(CHANGED);
        }
        self.review(&owner, id)?;
        Ok(package_names(&observation)
            .into_iter()
            .skip(offset as usize)
            .take(PACKAGES_PER_PAGE)
            .map(bounded_text)
            .collect())
    }

    pub async fn apply_import<R: M3ReadAdapter>(
        &self,
        access: &AccessContext,
        registry: &M3Application<S, R>,
        id: OperationId,
        key: IdempotencyKey,
    ) -> ApplyResult
    where
        S: RepositoryImportReceipts,
    {
        require(access, true)?;
        require_import_manage(access)?;
        let owner = ReviewOwner::current(access);
        let (control, stop) = ImportGuard::start(&self.imports, (owner.0.clone(), key.clone()))?;
        let fingerprint =
            serde_json::json!({"previewId": id, "credentialBinding": owner.1}).to_string();
        if let Some(receipt) = self
            .store
            .repository_import_receipt(owner.0.clone(), key.clone(), fingerprint.clone())
            .await
            .map_err(receipt_error)?
        {
            if receipt.native {
                self.require_import_format(access, RepositoryListFormat::Native)?;
            }
            return receipt
                .items()
                .ok_or(RepositoryListError("repository_list_import_incomplete"));
        }
        let review = self.review(&owner, id)?;
        let _claim = review
            .applying
            .try_lock()
            .map_err(|_| RepositoryListError("idempotency_conflict"))?;
        self.review(&owner, id)?;
        self.require_import_format(access, review.format)?;
        let mut inspection = self.read_import(&review.path, &review.fingerprint).await?;
        let evidence: BTreeMap<_, _> = review
            .rows
            .iter()
            .filter_map(|(&line, row)| row.evidence.map(|value| (line, value)))
            .collect();
        inspection
            .entries
            .retain(|entry| evidence.contains_key(&entry.line));
        let native = inspection.format == RepositoryListFormat::Native;
        if let Some(acceptance) = crate::ExternalAcceptance::current()
            && !acceptance.claim().await
        {
            return Err(RepositoryListError("store_unavailable"));
        }
        let mut batch = crate::Batch::new(crate::BatchKind::ImportRepositories, Some(&key));
        batch.stop = control.stop.clone();
        batch.work.report(0, Some(inspection.entries.len() as u64));
        batch
            .run(&self.store, access.principal(), async {
                self.store
                    .save_repository_import_receipt(
                        owner.0.clone(),
                        key.clone(),
                        fingerprint.clone(),
                        RepositoryImportReceipt::pending(native),
                        crate::m3_time_ms().map_err(receipt_error)?,
                    )
                    .await
                    .map_err(receipt_error)?;
                self.reviews
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .previews
                    .retain(|value| value.id != id);
                let result = if inspection.entries.is_empty() {
                    Ok(Vec::new())
                } else if native {
                    self.import_configuration(
                        access,
                        registry,
                        inspection,
                        key.clone(),
                        stop,
                        review.overwrite,
                        &evidence,
                        review.configuration.ok_or(CHANGED)?,
                        &batch.work,
                    )
                    .await
                } else {
                    let lines: Vec<_> = inspection.entries.iter().map(|entry| entry.line).collect();
                    let urls = inspection
                        .entries
                        .into_iter()
                        .filter_map(|entry| {
                            let (
                                Some(RepositorySource::Remote { url }),
                                ReviewedRepository::New(digest),
                            ) = (entry.source, evidence[&entry.line])
                            else {
                                return None;
                            };
                            Some((url, entry.credentials, Some(digest)))
                        })
                        .collect();
                    registry
                        .register_reviewed_repository_list(
                            access,
                            urls,
                            key.clone(),
                            Some(stop),
                            Some(&batch.work),
                        )
                        .await
                        .map(|items| lines.into_iter().zip(items).collect())
                        .map_err(|error| {
                            RepositoryListError(match error.code() {
                                M3ErrorCode::PermissionDenied => "permission_denied",
                                M3ErrorCode::RepositorySourceInvalid => "repository_list_invalid",
                                M3ErrorCode::StoreUnavailable => "store_unavailable",
                                _ => "internal_error",
                            })
                        })
                }
                .map(|mut applied| {
                    applied.extend(
                        review
                            .rows
                            .values()
                            .filter(|row| row.item.status == ImportReviewStatus::Existing)
                            .map(|row| (row.item.line, RepositoryBatchItem::Existing)),
                    );
                    applied.sort_by_key(|(line, _)| *line);
                    applied
                });
                let items = result?;
                self.store
                    .save_repository_import_receipt(
                        owner.0,
                        key,
                        fingerprint,
                        RepositoryImportReceipt::completed(native, &items),
                        crate::m3_time_ms().map_err(receipt_error)?,
                    )
                    .await
                    .map_err(receipt_error)?;
                Ok(items)
            })
            .await
    }

    fn review(
        &self,
        owner: &ReviewOwner,
        id: OperationId,
    ) -> Result<Arc<Review>, RepositoryListError> {
        self.reviews
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .previews
            .iter()
            .find(|review| {
                review.id == id && &review.owner == owner && review.expires > Instant::now()
            })
            .cloned()
            .ok_or(EXPIRED)
    }

    async fn read_import(
        &self,
        path: &str,
        fingerprint: &str,
    ) -> Result<RepositoryListInspection, RepositoryListError> {
        let inspection = self
            .files
            .inspect(path.to_owned(), RepositoryListSnapshot::default())
            .await?;
        if inspection.fingerprint != fingerprint {
            return Err(CHANGED);
        }
        Ok(inspection)
    }

    fn require_import_format(
        &self,
        access: &AccessContext,
        format: RepositoryListFormat,
    ) -> Result<(), RepositoryListError> {
        if format == RepositoryListFormat::Native {
            for permission in [Permission::SettingsRead, Permission::SettingsManage] {
                access
                    .require(permission)
                    .map_err(|_| RepositoryListError("permission_denied"))?;
            }
        }
        Ok(())
    }
}

fn receipt_error(error: M3Error) -> RepositoryListError {
    RepositoryListError(match error.code() {
        M3ErrorCode::IdempotencyConflict => "idempotency_conflict",
        M3ErrorCode::PermissionDenied => "permission_denied",
        _ => "store_unavailable",
    })
}

async fn collect_review_row(
    jobs: &mut tokio::task::JoinSet<ReviewedRow>,
    rows: &mut BTreeMap<u32, ReviewedRow>,
) -> Result<(), RepositoryListError> {
    let row = jobs
        .join_next()
        .await
        .ok_or(RepositoryListError("internal_error"))?
        .map_err(|_| RepositoryListError("internal_error"))?;
    rows.insert(row.item.line, row);
    Ok(())
}

async fn read_review_row<S: M3RegistryStore, R: M3ReadAdapter>(
    access: &AccessContext,
    registry: &M3Application<S, R>,
    entry: RepositoryListEntry,
    records: &[RepositoryListRecord],
) -> Result<(RepositoryObservation, ReviewedRepository), M3Error> {
    let source = entry
        .source
        .ok_or_else(|| M3Error::new(M3ErrorCode::RepositorySourceInvalid))?;
    if let Some(existing) = records
        .iter()
        .find(|record| !record.origin.is_intrinsic() && record.source == source)
    {
        let id = RepositoryId::parse(&existing.repository_id)
            .map_err(|_| M3Error::new(M3ErrorCode::Internal))?;
        let current = registry.get_repository(access, id).await?;
        if current.revision.get() != existing.revision {
            return Err(M3Error::new(M3ErrorCode::RevisionConflict));
        }
        let credentials = match &existing.credential_reference {
            Some(reference) => Some(
                registry
                    .reader
                    .load_repository_credentials(reference.clone())
                    .await?,
            ),
            None => None,
        };
        let (observation, downloaded) = if credentials == entry.credentials {
            (current.observation, None)
        } else {
            let observation = registry
                .read_repository_preview(source, entry.credentials)
                .await?;
            let digest = repository_evidence_digest(&observation)?;
            (observation, Some(digest))
        };
        Ok((
            observation,
            ReviewedRepository::Update {
                id,
                revision: existing.revision,
                downloaded,
            },
        ))
    } else {
        let observation = registry
            .read_repository_preview(source, entry.credentials)
            .await?;
        let digest = repository_evidence_digest(&observation)?;
        Ok((observation, ReviewedRepository::New(digest)))
    }
}

fn reviewed_matches(left: ReviewedRepository, right: ReviewedRepository) -> bool {
    match (left, right) {
        (ReviewedRepository::New(left), ReviewedRepository::New(right)) => left == right,
        (
            ReviewedRepository::Update {
                id,
                revision,
                downloaded,
            },
            ReviewedRepository::Update {
                id: actual_id,
                revision: actual_revision,
                downloaded: actual_digest,
            },
        ) => id == actual_id && revision == actual_revision && downloaded == actual_digest,
        _ => false,
    }
}

pub(crate) fn repository_evidence_digest(
    observation: &RepositoryObservation,
) -> Result<[u8; 32], M3Error> {
    let evidence = (
        &observation.source,
        &observation.source_identity_key,
        &observation.declared_id,
        &observation.name,
        &observation.declared_url,
        &observation.issues,
        &observation.packages,
    );
    serialized_digest(&evidence)
        .map_err(|error| M3Error::new(M3ErrorCode::Internal).with_source(error))
}

pub(super) fn configuration_digest(
    records: &[RepositoryListRecord],
) -> Result<[u8; 32], RepositoryListError> {
    let evidence: Vec<_> = records
        .iter()
        .map(|record| {
            (
                &record.repository_id,
                record.order_key,
                &record.configuration,
                &record.credential_reference,
            )
        })
        .collect();
    serialized_digest(&evidence).map_err(|_| RepositoryListError("internal_error"))
}

fn serialized_digest(value: &impl serde::Serialize) -> Result<[u8; 32], serde_json::Error> {
    let mut digest = DigestWriter(Sha256::new());
    serde_json::to_writer(&mut digest, value)?;
    Ok(digest.0.finalize().into())
}

struct DigestWriter(Sha256);

impl io::Write for DigestWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.update(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn package_names(observation: &RepositoryObservation) -> BTreeSet<&str> {
    observation
        .packages
        .iter()
        .map(|package| package.package_id.as_str())
        .collect()
}

fn bounded_text(text: &str) -> String {
    text[..text.floor_char_boundary(128)].to_owned()
}

fn empty_row(line: u32, status: ImportReviewStatus, code: Option<M3ErrorCode>) -> ReviewedRow {
    ReviewedRow {
        item: ImportReviewItem {
            line,
            status,
            name: None,
            package_count: None,
            packages: None,
            code,
        },
        evidence: None,
    }
}

fn ready_row(
    line: u32,
    observation: RepositoryObservation,
    evidence: ReviewedRepository,
) -> ReviewedRow {
    let names = package_names(&observation);
    let package_count = names.len() as u32;
    let packages = names
        .into_iter()
        .take(PACKAGES_PER_PAGE)
        .map(bounded_text)
        .collect();
    let status = match evidence {
        ReviewedRepository::New(_) => ImportReviewStatus::Ready,
        ReviewedRepository::Update { .. } => ImportReviewStatus::Update,
    };
    ReviewedRow {
        item: ImportReviewItem {
            line,
            status,
            name: observation.name.as_deref().map(bounded_text),
            package_count: Some(package_count),
            packages: Some(packages),
            code: None,
        },
        evidence: Some(evidence),
    }
}
