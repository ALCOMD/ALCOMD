//! Core-owned progress. Workers only report measurements; clients never assign weights.
use crate::{ChildProgress, OperationId, OperationRecord, OperationState, StoreError};
use serde::{Deserialize, Serialize};
use std::future::Future;
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkUnit {
    Bytes,
    Files,
    Packages,
    Percent,
    Steps,
    Tasks,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkStage {
    Pending,
    Downloading,
    Verifying,
    Extracting,
    Ready,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ItemProgress {
    pub package_id: String,
    pub stage: WorkStage,
    pub percent: u8,
    pub completed: u64,
    pub total: Option<u64>,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct WorkActivity {
    pub downloading: u32,
    pub verifying: u32,
    pub extracting: u32,
}

impl WorkActivity {
    fn from_items(items: &[ItemProgress]) -> Option<Self> {
        if items.is_empty() {
            return None;
        }
        let mut counts = Self::default();
        for item in items {
            match item.stage {
                WorkStage::Downloading => counts.downloading += 1,
                WorkStage::Verifying => counts.verifying += 1,
                WorkStage::Extracting => counts.extracting += 1,
                WorkStage::Pending | WorkStage::Ready => {}
            }
        }
        Some(counts)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkWait {
    ResourceLock,
    FileInventory,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Measurement {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub waiting: Option<WorkWait>,
    pub percent: u8,
    pub unit: WorkUnit,
    pub completed: u64,
    pub total: Option<u64>,
    pub activity: Option<WorkActivity>,
    /// Only the explicit detail query loads these. The serialized summary also
    /// serves bounded cancellation receipts, which must never embed the items.
    #[serde(skip)]
    pub items: Vec<ItemProgress>,
    #[serde(skip)]
    pub children: Vec<ChildProgress>,
}

pub trait ProgressStore: Send + Sync {
    fn set_lock_wait(
        &self,
        id: OperationId,
        waiting: bool,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    /// A weighted checkpoint has no countable steps or byte inventory.
    fn report_checkpoint(&self, id: OperationId, percent: u8) -> impl Future<Output = ()> + Send {
        async move {
            let work = Work::new(percent, percent);
            let _ = self
                .record_progress(id, work.snapshot(WorkUnit::Percent))
                .await;
        }
    }

    fn record_progress(
        &self,
        id: OperationId,
        measurement: Measurement,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;
}

/// Keep the same queued acquisition alive while publishing a slow lock wait.
pub async fn await_resource<T>(
    store: &impl ProgressStore,
    id: OperationId,
    acquire: impl Future<Output = T>,
) -> T {
    tokio::pin!(acquire);
    if let Ok(value) = tokio::time::timeout(Duration::from_millis(150), &mut acquire).await {
        return value;
    }
    let _ = store.set_lock_wait(id, true).await;
    let value = acquire.await;
    let _ = store.set_lock_wait(id, false).await;
    value
}

#[derive(Debug)]
struct Node {
    package_id: String,
    weight: u64,
    start: u8,
    end: u8,
    stage: WorkStage,
    completed: u64,
    total: Option<u64>,
    entries: Option<(u64, u64)>,
    children: Vec<Work>,
    archive: ArchiveWork,
    package_scale: Option<PackageScale>,
}

#[derive(Debug, Default)]
struct PackageScale {
    previous: f64,
    displayed: f64,
}

impl PackageScale {
    // A larger inventory can lower the raw fraction. Redistribute the remaining
    // visible range so subsequent bytes still make progress immediately.
    fn advance(&mut self, fraction: f64) -> f64 {
        if fraction > self.previous {
            self.displayed = if self.displayed == self.previous {
                fraction
            } else {
                self.displayed
                    + (1.0 - self.displayed) * (fraction - self.previous) / (1.0 - self.previous)
            };
        }
        self.previous = fraction;
        self.displayed
    }
}

/// Retain byte inventories across phase changes. A cache hit has no transfer.
#[derive(Debug, Default)]
struct ArchiveWork {
    downloaded: Option<u64>,
    verified: Option<u64>,
    extracted: Option<u64>,
}

#[derive(Default)]
struct PackageTotals {
    known: usize,
    compressed: f64,
    unknown: usize,
    received_unknown: f64,
    network: f64,
    received: f64,
    checked: f64,
    // Use the observed expansion ratio until each ZIP directory is available.
    indexed_compressed: f64,
    expanded: f64,
    written: f64,
}

impl PackageTotals {
    fn add(&mut self, item: &Node) {
        let archive = &item.archive;
        let size = archive.verified.or(archive.downloaded).or(item.total);
        let Some(size) = size.filter(|&size| size > 0) else {
            self.unknown += 1;
            self.received_unknown += item.completed as f64;
            return;
        };
        self.known += 1;
        self.compressed += size as f64;
        if item.stage == WorkStage::Downloading || archive.downloaded.is_some() {
            self.network += size as f64;
            self.received += archive.downloaded.unwrap_or(item.completed).min(size) as f64;
        }
        if let Some(bytes) = archive.verified {
            self.checked += bytes as f64;
        } else if item.stage == WorkStage::Verifying {
            self.checked += item.completed.min(size) as f64;
        }
        let extracting = (item.stage == WorkStage::Extracting)
            .then_some(item.total)
            .flatten();
        if let Some(bytes) = archive.extracted.or(extracting) {
            self.indexed_compressed += size as f64;
            self.expanded += bytes as f64;
            self.written += archive.extracted.unwrap_or(item.completed).min(bytes) as f64;
        }
    }

    fn fraction(&self) -> f64 {
        if self.known == 0 {
            return 0.0;
        }
        // Reserve one mean archive of remaining work per unresolved source.
        let estimate =
            self.compressed / self.known as f64 * self.unknown as f64 + self.received_unknown;
        let compressed = self.compressed + estimate;
        let network = self.network + estimate;
        let download = if network > 0.0 {
            (self.received + self.received_unknown) / network
        } else {
            0.0
        };
        let extraction = if self.expanded > 0.0 {
            self.written / self.expanded * (self.indexed_compressed / compressed)
        } else {
            0.0
        };
        let transfer_weight = if network > 0.0 { 60.0 } else { 0.0 };
        (transfer_weight * download + 5.0 * self.checked / compressed + 20.0 * extraction)
            / (transfer_weight + 5.0 + 20.0)
    }
}

impl Node {
    fn package_fraction(children: &[Work], items: &mut Vec<ItemProgress>) -> f64 {
        let mut totals = PackageTotals::default();
        for child in children {
            let child = child.lock();
            totals.add(&child);
            let mut single = PackageTotals::default();
            single.add(&child);
            let percent = if child.stage == WorkStage::Ready {
                100
            } else {
                (single.fraction() * 100.0).min(99.0) as u8
            };
            items.push(ItemProgress {
                package_id: child.package_id.clone(),
                stage: child.stage,
                percent,
                completed: child.completed,
                total: child.total,
            });
        }
        if items.iter().all(|item| item.stage == WorkStage::Ready) {
            return 1.0;
        }
        totals.fraction().min(0.9999)
    }

    // Fixed point basis points preserve fractional work in nested groups.
    fn basis_points(&self, mut details: Option<&mut Vec<ItemProgress>>) -> u64 {
        let fraction = if self.children.is_empty() {
            // One nominal 4 KiB block per file or directory approximates the
            // fixed open/create/metadata cost without changing reported bytes.
            const ENTRY_COST: u128 = 4096;
            let (entries, count) = self.entries.unwrap_or_default();
            let bytes = self.total.unwrap_or(0);
            let total = u128::from(bytes) + ENTRY_COST * u128::from(count);
            let done = u128::from(self.completed.min(bytes)) + ENTRY_COST * u128::from(entries);
            (done * 10_000).checked_div(total).unwrap_or_default()
        } else {
            let mut sum = 0_u128;
            let mut weights = 0_u128;
            for child in &self.children {
                let child = child.lock();
                let points = child.basis_points(None);
                if let Some(items) = details.as_mut() {
                    items.push(ItemProgress {
                        package_id: child.package_id.clone(),
                        stage: child.stage,
                        percent: (points / 100) as u8,
                        completed: child.completed,
                        total: child.total,
                    });
                }
                weights += u128::from(child.weight);
                sum += u128::from(child.weight) * u128::from(points);
            }
            sum / weights
        };
        u64::from(self.start) * 100 + u64::from(self.end - self.start) * fraction as u64 / 100
    }
}

/// A phase occupies a fixed range in its parent. Siblings can advance concurrently.
#[derive(Clone, Debug)]
pub struct Work(Arc<Mutex<Node>>);

impl Work {
    pub fn new(start: u8, end: u8) -> Self {
        assert!(start <= end && end <= 100);
        Self(Arc::new(Mutex::new(Node {
            package_id: String::new(),
            weight: 1,
            start,
            end,
            stage: WorkStage::Pending,
            completed: 0,
            total: None,
            entries: None,
            children: vec![],
            archive: ArchiveWork::default(),
            package_scale: None,
        })))
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Node> {
        self.0.lock().unwrap_or_else(|err| err.into_inner())
    }

    /// Register the whole group before scheduling any worker.
    pub fn group(&self, weights: impl IntoIterator<Item = u64>) -> Vec<Self> {
        let children: Vec<_> = weights
            .into_iter()
            .map(|weight| {
                let child = Self::new(0, 100);
                child.lock().weight = weight.max(1);
                child
            })
            .collect();
        let mut node = self.lock();
        node.package_scale = None;
        node.children.clone_from(&children);
        children
    }

    /// Publish all source identities atomically before any package can start.
    pub fn packages(&self, ids: impl IntoIterator<Item = impl Into<String>>) -> Vec<Self> {
        let children: Vec<_> = ids
            .into_iter()
            .map(|id| {
                let child = Self::new(0, 100);
                child.lock().package_id = id.into();
                child
            })
            .collect();
        let mut node = self.lock();
        node.package_scale = Some(PackageScale::default());
        node.children.clone_from(&children);
        children
    }

    pub fn package_stage(&self, stage: WorkStage) {
        let mut node = self.lock();
        match node.stage {
            WorkStage::Downloading => node.archive.downloaded = Some(node.completed),
            WorkStage::Extracting => node.archive.extracted = Some(node.completed),
            _ => {}
        }
        node.stage = stage;
        node.completed = 0;
        node.total = None;
    }

    pub fn archive_verified(&self) {
        let mut node = self.lock();
        node.archive.verified = node.archive.downloaded.or(node.total);
        node.completed = 0;
        node.total = None;
    }

    /// The caller can subdivide its assigned interval without assuming how
    /// much of the surrounding operation is reserved for later work.
    pub fn bounds(&self) -> (u8, u8) {
        let node = self.lock();
        (node.start, node.end)
    }

    pub fn stage(&self, stage: WorkStage, start: u8, end: u8) {
        assert!(start <= end && end <= 100);
        let mut node = self.lock();
        node.stage = stage;
        node.start = start;
        node.end = end;
        node.completed = 0;
        node.total = None;
        node.entries = None;
    }

    pub fn inventory(&self, bytes: u64, entries: u64) {
        let mut node = self.lock();
        node.completed = 0;
        node.total = Some(bytes);
        node.entries = Some((0, entries));
    }

    pub fn finish_entry(&self) {
        if let Some((done, total)) = &mut self.lock().entries {
            *done = done.saturating_add(1).min(*total);
        }
    }

    pub fn report(&self, completed: u64, total: Option<u64>) {
        let mut node = self.lock();
        node.completed = completed;
        node.total = total;
    }

    pub(crate) fn is_complete(&self) -> bool {
        let node = self.lock();
        node.total.is_some_and(|total| node.completed >= total)
    }

    pub async fn flush(&self, store: &impl ProgressStore, id: OperationId, unit: WorkUnit) {
        let _ = store.record_progress(id, self.snapshot(unit)).await;
    }

    pub fn advance(&self, amount: u64) {
        let mut node = self.lock();
        node.completed = node.completed.saturating_add(amount);
    }

    fn snapshot(&self, unit: WorkUnit) -> Measurement {
        let mut root = self.lock();
        // Capture the parent and its details from the same child observations.
        let mut items = Vec::with_capacity(root.children.len());
        let Node {
            children,
            package_scale,
            ..
        } = &mut *root;
        let percent = if let Some(scale) = package_scale
            && !children.is_empty()
        {
            let raw = Node::package_fraction(children, &mut items);
            let fraction = scale.advance(raw);
            if raw >= 1.0 {
                root.end.min(99)
            } else {
                (root.start + (fraction * f64::from(root.end - root.start)) as u8).min(99)
            }
        } else {
            (root.basis_points(Some(&mut items)) / 100).min(99) as u8
        };
        let (unit, completed, total) = if let Some((done, entries)) = root.entries
            && root.total == Some(0)
        {
            (WorkUnit::Files, done, Some(entries))
        } else if items.is_empty() {
            (unit, root.completed, root.total)
        } else {
            (
                unit,
                items
                    .iter()
                    .filter(|item| item.stage == WorkStage::Ready)
                    .count() as u64,
                Some(items.len() as u64),
            )
        };
        Measurement {
            waiting: None,
            percent,
            unit,
            completed,
            total,
            activity: WorkActivity::from_items(&items),
            items,
            children: vec![],
        }
    }

    /// Coalesce byte updates and join the final flush before the next durable phase.
    /// An observation failure cannot turn an already performed write into a retry.
    pub async fn track<T>(
        &self,
        store: &impl ProgressStore,
        id: OperationId,
        unit: WorkUnit,
        job: impl Future<Output = T>,
    ) -> T {
        self.track_phase(store, id, unit, None, job).await
    }

    pub async fn track_inventory<T>(
        &self,
        store: &impl ProgressStore,
        id: OperationId,
        job: impl Future<Output = T>,
    ) -> T {
        self.track_phase(
            store,
            id,
            WorkUnit::Files,
            Some(WorkWait::FileInventory),
            job,
        )
        .await
    }

    async fn track_phase<T>(
        &self,
        store: &impl ProgressStore,
        id: OperationId,
        unit: WorkUnit,
        waiting: Option<WorkWait>,
        job: impl Future<Output = T>,
    ) -> T {
        tokio::pin!(job);
        let mut timer = tokio::time::interval(Duration::from_millis(150));
        timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut last = None;
        loop {
            let result = tokio::select! {
                result = &mut job => Some(result),
                _ = timer.tick() => None,
            };
            let mut sample = self.snapshot(unit);
            if result.is_none() {
                sample.waiting = waiting;
            }
            // A worker may find nothing to do. Do not replace an earlier
            // measured phase with an uninitialized counter while it scans.
            if (waiting.is_some() || sample.total.is_some() || sample.completed != 0)
                && last.as_ref() != Some(&sample)
                && store.record_progress(id, sample.clone()).await.is_ok()
            {
                last = Some(sample);
            }
            if let Some(value) = result {
                return value;
            }
        }
    }
}

impl OperationRecord {
    /// A durable checkpoint can advance the high-water mark even without a byte counter.
    pub fn overall_percent(&self) -> Option<u8> {
        if self.state == OperationState::Succeeded {
            return Some(100);
        }
        let measured = self
            .measurement
            .as_ref()
            .filter(|value| value.percent > 0 || value.total.is_some())
            .map(|value| value.percent.min(99));
        let phase = self
            .worker_phase
            .as_deref()
            .or_else(|| self.progress_phase.map(|phase| phase.as_str()));
        let checkpoint = match (self.kind.as_str(), phase) {
            (
                "state.check"
                | "repositories.refreshAll"
                | "repositories.listImport.preview"
                | "repositories.listImport.apply"
                | "projects.refreshAll"
                | "projects.discover",
                None,
            ) => 0,
            (_, Some("accepted"))
                if self
                    .measurement
                    .as_ref()
                    .is_some_and(|m| m.waiting == Some(WorkWait::FileInventory)) =>
            {
                return measured;
            }
            (_, Some("accepted")) => 0,
            (_, Some("preflight_complete")) => 5,
            (_, Some("inventory_ready" | "archive_verified")) => 10,
            (_, Some("archiving" | "extracting" | "staging")) => 10,
            (
                "packages.apply",
                Some("archive_ready" | "extracted" | "prepared" | "packages_replaced"),
            ) if self
                .measurement
                .as_ref()
                .is_some_and(|m| m.unit == WorkUnit::Files) =>
            {
                5
            }
            ("packages.apply", Some("archive_ready" | "extracted" | "prepared")) => 90,
            ("packages.apply", Some("filesystem_committed")) => 97,
            ("extensions.uninstall", Some("data_delete_intent")) => 42,
            ("extensions.uninstall", Some("state_commit_intent")) => 45,
            ("extensions.uninstall", Some("state_committed")) => 50,
            ("extensions.install" | "extensions.update", Some("state_committed")) => 96,
            (_, Some("archive_ready" | "staging_complete" | "extracted")) => 85,
            ("projects.create", Some("prepared")) => 20,
            ("projectTemplates.export", Some("publish_intent")) => 5,
            (_, Some("prepared" | "publish_intent")) => 88,
            (_, Some("packages_replaced" | "archive_published" | "target_published")) => 92,
            (_, Some("vpm_manifest_committed" | "project_registry_commit_intent")) => 96,
            ("projects.delete-directory", Some("state_committed")) => 65,
            (_, Some("filesystem_committed" | "state_committed" | "cleanup_complete")) => 99,
            (_, Some("quarantine_intent")) => 15,
            (_, Some("root_quarantined")) => 35,
            (_, Some("registry_commit_intent")) => 55,
            (_, Some("deleting")) => 70,
            (_, Some("preparation_intent")) => 10,
            (_, Some("preparation_complete")) => 45,
            (_, Some("launch_intent")) => 50,
            (_, Some("unity_started")) => 55,
            (_, Some("unity_exited")) => 85,
            (_, Some("project_reobserved")) => 95,
            (_, Some("source_verified" | "entries_withdrawn")) => 5,
            (_, Some("draining")) => 15,
            (_, Some("backend_stopped")) => 25,
            (_, Some("package_backup_intent")) => 30,
            (_, Some("package_moved_to_backup")) => 40,
            (_, Some("package_published" | "data_delete_intent")) => 90,
            (_, Some("data_deleted" | "state_commit_intent")) => 95,
            _ => return measured,
        };
        Some(checkpoint.max(measured.unwrap_or(0)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fetched(item: &Work, bytes: u64) {
        item.package_stage(WorkStage::Downloading);
        item.report(bytes, Some(bytes));
        item.package_stage(WorkStage::Verifying);
        item.archive_verified();
    }

    #[test]
    fn a_small_ready_package_does_not_outweigh_a_large_download() {
        let root = Work::new(5, 90);
        let jobs = root.packages(["small", "large"]);
        let small = 10 * 1024;
        let large = 500 * 1024 * 1024;
        fetched(&jobs[0], small);
        jobs[0].package_stage(WorkStage::Extracting);
        jobs[0].report(small * 2, Some(small * 2));
        jobs[0].package_stage(WorkStage::Ready);
        jobs[1].package_stage(WorkStage::Downloading);
        jobs[1].report(large / 10, Some(large));
        let sample = root.snapshot(WorkUnit::Packages);
        assert_eq!((sample.percent, sample.completed), (11, 1));
        assert_eq!(sample.items[0].percent, 100);
        assert_eq!(sample.items[1].completed, large / 10);
        fetched(&jobs[1], large);
        jobs[1].package_stage(WorkStage::Extracting);
        jobs[1].report(large, Some(2 * large));
        assert_eq!(root.snapshot(WorkUnit::Packages).percent, 80);
        jobs[1].report(large * 2, Some(large * 2));
        jobs[1].package_stage(WorkStage::Ready);
        assert_eq!(root.snapshot(WorkUnit::Packages).percent, 90);
    }

    #[test]
    fn late_size_discovery_redistributes_the_remaining_range() {
        let root = Work::new(5, 90);
        let jobs = root.packages(["small", "large"]);
        fetched(&jobs[0], 100);
        jobs[1].package_stage(WorkStage::Downloading);
        let initial = root.snapshot(WorkUnit::Packages).percent;
        jobs[1].report(0, Some(10_000));
        assert_eq!(root.snapshot(WorkUnit::Packages).percent, initial);
        jobs[1].report(1_000, Some(10_000));
        let next = root.snapshot(WorkUnit::Packages).percent;
        assert!(next > initial && next < 90);
    }

    #[test]
    fn cached_archives_weight_verification_and_extraction_by_their_own_inventories() {
        let root = Work::new(5, 90);
        let jobs = root.packages(["a", "b"]);
        for job in &jobs {
            job.package_stage(WorkStage::Verifying);
            job.report(50, Some(100));
        }
        assert_eq!(root.snapshot(WorkUnit::Packages).percent, 13);
        for job in &jobs {
            job.report(100, Some(100));
            job.archive_verified();
            job.package_stage(WorkStage::Extracting);
        }
        jobs[0].report(100, Some(100));
        jobs[0].package_stage(WorkStage::Ready);
        jobs[1].report(0, Some(900));
        assert_eq!(root.snapshot(WorkUnit::Packages).percent, 28);
    }

    #[test]
    fn unknown_lengths_keep_counts_and_use_the_actual_size_at_eof() {
        let root = Work::new(5, 90);
        let jobs = root.packages(["a", "b"]);
        jobs[0].package_stage(WorkStage::Downloading);
        jobs[0].report(100, None);
        let sample = root.snapshot(WorkUnit::Packages);
        assert_eq!((sample.percent, sample.items[0].completed), (5, 100));
        jobs[1].package_stage(WorkStage::Downloading);
        jobs[1].report(0, Some(100));
        assert_eq!(root.snapshot(WorkUnit::Packages).percent, 25);
        jobs[0].package_stage(WorkStage::Verifying);
        assert_eq!(root.snapshot(WorkUnit::Packages).percent, 35);
    }

    #[test]
    fn file_inventory_counts_empty_entries_and_preserves_physical_bytes() {
        let work = Work::new(10, 85);
        work.inventory(4096, 3);
        work.advance(4096);
        let sample = work.snapshot(WorkUnit::Bytes);
        assert_eq!(
            (sample.percent, sample.completed, sample.total),
            (28, 4096, Some(4096))
        );
        for _ in 0..3 {
            work.finish_entry();
        }
        assert_eq!(work.snapshot(WorkUnit::Bytes).percent, 85);
        work.inventory(0, 2);
        work.finish_entry();
        let sample = work.snapshot(WorkUnit::Bytes);
        assert_eq!(
            (sample.percent, sample.unit, sample.completed, sample.total),
            (47, WorkUnit::Files, 1, Some(2))
        );
    }

    #[test]
    fn parallel_weights_unknown_lengths_and_nested_work() {
        let root = Work::new(10, 90);
        let jobs = root.group([1, 3]);
        jobs[0].stage(WorkStage::Ready, 100, 100);
        jobs[1].stage(WorkStage::Downloading, 0, 80);
        jobs[1].report(100, None);
        let sample = root.snapshot(WorkUnit::Packages);
        assert_eq!(
            (sample.percent, sample.completed, sample.total),
            (30, 1, Some(2))
        );
        let nested = jobs[1].group([1, 1]);
        nested[0].report(5, Some(5));
        assert_eq!(root.snapshot(WorkUnit::Packages).percent, 54);
        nested[1].report(u64::MAX, Some(u64::MAX));
        assert_eq!(root.snapshot(WorkUnit::Packages).percent, 78);
        jobs[1].stage(WorkStage::Ready, 100, 100);
        assert_eq!(root.snapshot(WorkUnit::Packages).percent, 90);
    }
}
