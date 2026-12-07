use std::path::PathBuf;
use std::sync::Arc;

use alcomd_application::package_archive_limits::MAX_ARCHIVE_BYTES;
use alcomd_application::{
    ExtensionFilesystemJournalEntry, ExtensionJournalPhase, ExtensionJournalState,
    ExtensionPackageEvidence, ExtensionPlanRecord, ExtensionPresentation, ExtensionSourceKind,
    ExtensionUiProtocol, M6Error, M6ErrorCode, M6PackageAdapter, M6Store, OperationId,
};

use crate::package::ResourceArchiveReader;
use crate::{
    PackageError, PackageErrorCode, VerifiedExtensionPackage, extract_extension_package,
    inspect_extension_directory, inspect_extension_package,
};

#[derive(Clone)]
pub struct ExtensionEngine<S: M6Store> {
    store: S,
    root: PathBuf,
    tools_validator: Option<PathBuf>,
    source_fetcher: Option<std::sync::Arc<dyn alcomd_application::ExtensionSourceFetcher>>,
    template_importer: Option<TemplateImporter>,
}

type PrepareTemplate = dyn Fn(
        &[u8],
    ) -> Result<
        alcomd_application::ProjectTemplateDeclaration,
        alcomd_application::ProjectCreateError,
    > + Send
    + Sync;

#[derive(Clone)]
struct TemplateImporter {
    lock: Arc<tokio::sync::Mutex<()>>,
    prepare: Arc<PrepareTemplate>,
}

impl<S: M6Store> ExtensionEngine<S> {
    pub fn new(store: S, root: PathBuf) -> Result<Self, M6Error> {
        if !root.is_absolute() {
            return Err(error(M6ErrorCode::InvalidInput));
        }
        std::fs::create_dir_all(root.join("packages"))
            .and_then(|()| std::fs::create_dir_all(root.join("staging")))
            .and_then(|()| std::fs::create_dir_all(root.join("backups")))
            .map_err(|cause| error(M6ErrorCode::RecoveryRequired).with_source(cause))?;
        let root = std::fs::canonicalize(root)
            .map_err(|cause| error(M6ErrorCode::RecoveryRequired).with_source(cause))?;
        Ok(Self {
            store,
            root,
            tools_validator: None,
            source_fetcher: None,
            template_importer: None,
        })
    }

    pub fn with_template_importer(
        mut self,
        lock: Arc<tokio::sync::Mutex<()>>,
        prepare: impl Fn(
            &[u8],
        ) -> Result<
            alcomd_application::ProjectTemplateDeclaration,
            alcomd_application::ProjectCreateError,
        > + Send
        + Sync
        + 'static,
    ) -> Self {
        self.template_importer = Some(TemplateImporter {
            lock,
            prepare: Arc::new(prepare),
        });
        self
    }

    async fn prepare_resources(
        &self,
        verified: &VerifiedExtensionPackage,
        open_resources: impl FnOnce() -> Result<ResourceArchiveReader, PackageError> + Send + 'static,
    ) -> Result<alcomd_application::ExtensionResources, M6Error> {
        let repositories = verified
            .resources
            .repositories
            .iter()
            .map(|item| (item.key.clone(), item.url.clone()))
            .collect();
        if verified.resources.templates.is_empty() {
            return Ok(alcomd_application::ExtensionResources {
                repositories,
                ..Default::default()
            });
        }
        let importer = self
            .template_importer
            .clone()
            .ok_or_else(|| error(M6ErrorCode::ApiUnsupported))?;
        let archive_guard = importer.lock.lock_owned().await;
        let inputs = verified
            .resources
            .templates
            .iter()
            .map(|item| {
                let digest = *verified
                    .resource_archive_digests
                    .get(&item.archive)
                    .ok_or_else(|| error(M6ErrorCode::PackageInvalid))?;
                Ok((item.key.clone(), item.archive.clone(), digest))
            })
            .collect::<Result<Vec<_>, M6Error>>()?;
        let templates = tokio::task::spawn_blocking(move || {
            let mut archives = open_resources().map_err(map_package_error)?;
            inputs
                .into_iter()
                .map(|(key, archive, digest)| {
                    let bytes = archives
                        .read_verified(&archive, &digest)
                        .map_err(map_package_error)?;
                    (importer.prepare)(&bytes)
                        .map(|template| (key, template))
                        .map_err(|cause| error(M6ErrorCode::PackageInvalid).with_source(cause))
                })
                .collect::<Result<Vec<_>, _>>()
        })
        .await
        .map_err(|cause| error(M6ErrorCode::Internal).with_source(cause))??;
        Ok(alcomd_application::ExtensionResources {
            repositories,
            templates,
            archive_guard: Some(archive_guard),
        })
    }

    async fn inspect_installed(
        &self,
        record: alcomd_application::ExtensionRecord,
        live_locator: String,
    ) -> Result<VerifiedExtensionPackage, M6Error> {
        let path = PathBuf::from(live_locator);
        let verified = tokio::task::spawn_blocking(move || inspect_extension_directory(&path))
            .await
            .map_err(|cause| error(M6ErrorCode::Internal).with_source(cause))?
            .map_err(map_package_error)?;
        self.validate_tools(&verified).await?;
        if record.extension_id != verified.manifest.id
            || record.version != verified.manifest.version
            || record.api_major != verified.manifest.api
            || record.package_digest != verified.package_digest
            || record.ui_protocol != manifest_ui_protocol(&verified)
            || !required_interfaces_supported(&verified.manifest.interfaces.required)
        {
            return Err(error(M6ErrorCode::PackageInvalid));
        }
        Ok(verified)
    }

    pub fn with_source_fetcher(
        mut self,
        fetcher: std::sync::Arc<dyn alcomd_application::ExtensionSourceFetcher>,
    ) -> Self {
        self.source_fetcher = Some(fetcher);
        self
    }

    /// A trusted sibling Host validates schemas and the provider ABI without guest execution.
    pub fn with_tools_validator(mut self, host: PathBuf) -> Self {
        self.tools_validator = Some(host);
        self
    }

    async fn validate_tools(&self, verified: &VerifiedExtensionPackage) -> Result<(), M6Error> {
        let host = self
            .tools_validator
            .clone()
            .ok_or_else(|| error(M6ErrorCode::ApiUnsupported))?;
        let root = self.root.join("staging");
        let bytes = verified.component_bytes.clone();
        let declarations = serde_json::to_vec(&crate::EntryPreflight {
            ui: verified.manifest.ui.is_some(),
            background: verified.manifest.background_integration().enabled,
            host_resources: verified.manifest.host_resources(),
            tools: verified.mcp_tools.clone(),
            commands: verified.cli_commands.clone(),
        })
        .map_err(|_| error(M6ErrorCode::PackageInvalid))?;
        let id = verified.manifest.id.clone();
        tokio::task::spawn_blocking(move || {
            use std::io::Write;
            use std::process::{Command, Stdio};
            #[cfg(feature = "test-kill-gates")]
            let trace = |stage: &str, elapsed: Option<std::time::Duration>, exit: Option<i32>| {
                if std::env::var_os("ALCOMD_TEST_TRACE_EXTENSION_PREFLIGHT").is_some() {
                    eprintln!(
                        "extension preflight stage={stage} elapsed_ms={:?} exit={exit:?}",
                        elapsed.map(|value| value.as_millis())
                    );
                }
            };
            let directory = root.join(format!("validate-{}", OperationId::new()));
            std::fs::create_dir(&directory)
                .map_err(|e| error(M6ErrorCode::PackageInvalid).with_source(e))?;
            struct TemporaryDirectory(PathBuf);
            impl Drop for TemporaryDirectory {
                fn drop(&mut self) {
                    let _ = std::fs::remove_file(self.0.join("extension.wasm"));
                    let _ = std::fs::remove_dir(&self.0);
                }
            }
            let _directory = TemporaryDirectory(directory.clone());
            let path = directory.join("extension.wasm");
            let mut file = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
                .map_err(|e| error(M6ErrorCode::PackageInvalid).with_source(e))?;
            file.write_all(&bytes)
                .map_err(|e| error(M6ErrorCode::PackageInvalid).with_source(e))?;
            drop(file);
            #[cfg(feature = "test-kill-gates")]
            trace("launch", None, None);
            let mut child = Command::new(host)
                .args(["--extension", &id, "--component"])
                .arg(&path)
                .arg("--check-entries")
                .env_clear()
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|e| error(M6ErrorCode::PackageInvalid).with_source(e))?;
            let write = child
                .stdin
                .take()
                .ok_or_else(|| error(M6ErrorCode::PackageInvalid))
                .and_then(|mut input| {
                    input
                        .write_all(&declarations)
                        .map_err(|e| error(M6ErrorCode::PackageInvalid).with_source(e))
                });
            let started = std::time::Instant::now();
            let deadline = started + std::time::Duration::from_secs(5);
            loop {
                match child.try_wait() {
                    Ok(Some(status)) => {
                        #[cfg(feature = "test-kill-gates")]
                        trace(
                            if write.is_ok() { "exit" } else { "stdin" },
                            Some(started.elapsed()),
                            status.code(),
                        );
                        return if status.success() && write.is_ok() {
                            Ok(())
                        } else {
                            Err(error(M6ErrorCode::PackageInvalid))
                        };
                    }
                    Ok(None) if std::time::Instant::now() < deadline => {
                        std::thread::sleep(std::time::Duration::from_millis(10))
                    }
                    _ => {
                        #[cfg(feature = "test-kill-gates")]
                        trace("wait_failed_or_expired", Some(started.elapsed()), None);
                        let _ = child.kill();
                        let _ = child.wait();
                        return Err(error(M6ErrorCode::PackageInvalid));
                    }
                }
            }
        })
        .await
        .map_err(|_| error(M6ErrorCode::Internal))?
    }

    fn package_path(&self, plan: &ExtensionPlanRecord) -> PathBuf {
        self.root
            .join("packages")
            .join(&plan.evidence.extension_id)
            .join(hex(&plan.evidence.package_digest))
    }

    fn staging_path(&self, operation_id: OperationId) -> PathBuf {
        self.root.join("staging").join(operation_id.to_string())
    }

    fn backup_path(&self, operation_id: OperationId) -> PathBuf {
        self.root.join("backups").join(operation_id.to_string())
    }

    async fn journal(
        &self,
        operation_id: OperationId,
        plan: &ExtensionPlanRecord,
        phase: ExtensionJournalPhase,
        state: ExtensionJournalState,
    ) -> Result<(), M6Error> {
        let step = self
            .store
            .next_filesystem_journal_step(operation_id)
            .await?;
        self.store
            .append_filesystem_journal(ExtensionFilesystemJournalEntry {
                operation_id,
                step,
                plan_id: plan.plan_id,
                extension_id: plan.evidence.extension_id.clone(),
                action: plan.action.clone(),
                phase,
                state,
                evidence_json: format!(
                    "{{\"packageDigest\":\"{}\",\"version\":1}}",
                    hex(&plan.evidence.package_digest)
                ),
                updated_at_ms: time_ms()?,
            })
            .await
    }
}

impl<S: M6Store> M6PackageAdapter for ExtensionEngine<S> {
    async fn inspect_source(
        &self,
        url: String,
    ) -> Result<alcomd_application::ExtensionSourcePreview, M6Error> {
        let fetcher = self
            .source_fetcher
            .as_ref()
            .ok_or_else(|| error(M6ErrorCode::ApiUnsupported))?;
        Ok(crate::remote::read(fetcher.as_ref(), &url).await?.preview)
    }
    async fn prepare_source(
        &self,
        url: String,
        version: String,
        fingerprint: String,
    ) -> Result<alcomd_application::ExtensionPreparedSource, M6Error> {
        let fetcher = self
            .source_fetcher
            .as_ref()
            .ok_or_else(|| error(M6ErrorCode::ApiUnsupported))?;
        crate::remote::decode_digest(&fingerprint)?;
        semver::Version::parse(&version).map_err(|_| error(M6ErrorCode::SourceInvalid))?;
        let source = crate::remote::read(fetcher.as_ref(), &url).await?;
        if source.preview.source_fingerprint != fingerprint {
            return Err(error(M6ErrorCode::RevisionConflict));
        }
        let selected = source.selected(&version)?;
        if selected.api_major != 1 {
            return Err(error(M6ErrorCode::ApiUnsupported));
        }
        let archive = fetcher
            .archive(
                &selected.url,
                crate::remote::decode_digest(&selected.zip_sha256)?,
            )
            .await?;
        let mut evidence = self
            .inspect(
                ExtensionSourceKind::RemoteExtensionSource,
                archive
                    .to_str()
                    .ok_or_else(|| error(M6ErrorCode::PackageInvalid))?
                    .to_owned(),
            )
            .await?;
        if evidence.extension_id != source.preview.extension_id || evidence.version != version {
            return Err(error(M6ErrorCode::SourceInvalid));
        }
        let remote = alcomd_application::ExtensionRemoteSourceEvidence {
            url: source.preview.url.clone(),
            version,
            source_fingerprint: fingerprint,
            artifact_url: selected.url.clone(),
            artifact_sha256: selected.zip_sha256.clone(),
        };
        let plan_fingerprint = crate::remote::plan_fingerprint(&evidence.package_digest, &remote)?;
        evidence.remote_source = Some(remote);
        Ok(alcomd_application::ExtensionPreparedSource {
            evidence,
            plan_fingerprint,
        })
    }

    async fn inspect(
        &self,
        source_kind: ExtensionSourceKind,
        path: String,
    ) -> Result<ExtensionPackageEvidence, M6Error> {
        if source_kind == ExtensionSourceKind::NotApplicable {
            return Err(error(M6ErrorCode::InvalidInput));
        }
        let source = PathBuf::from(path);
        let (canonical, identity) = tokio::task::spawn_blocking(move || {
            let metadata = std::fs::symlink_metadata(&source)
                .map_err(|cause| error(M6ErrorCode::PackageInvalid).with_source(cause))?;
            if !metadata.is_file() || metadata.file_type().is_symlink() {
                return Err(error(M6ErrorCode::PackageInvalid));
            }
            let canonical = std::fs::canonicalize(&source)
                .map_err(|cause| error(M6ErrorCode::PackageInvalid).with_source(cause))?;
            let identity = alcomd_platform::file_identity_key(&canonical)
                .map_err(|cause| error(M6ErrorCode::PackageInvalid).with_source(cause))?;
            Ok((canonical, identity))
        })
        .await
        .map_err(|cause| error(M6ErrorCode::Internal).with_source(cause))??;
        let inspect_path = canonical.clone();
        let verified =
            tokio::task::spawn_blocking(move || inspect_extension_package(&inspect_path))
                .await
                .map_err(|cause| error(M6ErrorCode::Internal).with_source(cause))?
                .map_err(map_package_error)?;
        self.validate_tools(&verified).await?;
        let resources_source = canonical.clone();
        let _resources = self
            .prepare_resources(&verified, move || {
                ResourceArchiveReader::from_archive(&resources_source)
            })
            .await?;
        package_evidence(source_kind, canonical, identity, verified)
    }

    async fn verify_installed(
        &self,
        record: alcomd_application::ExtensionRecord,
        live_locator: String,
    ) -> Result<alcomd_application::ExtensionBackgroundIntegration, M6Error> {
        let verified = self.inspect_installed(record, live_locator).await?;
        Ok(verified.manifest.background_integration())
    }

    async fn verify_activation(
        &self,
        record: alcomd_application::ExtensionRecord,
        live_locator: String,
    ) -> Result<
        (
            alcomd_application::ExtensionBackgroundIntegration,
            alcomd_application::ExtensionResources,
        ),
        M6Error,
    > {
        let resources_source = PathBuf::from(&live_locator);
        let verified = self.inspect_installed(record, live_locator).await?;
        let resources = self
            .prepare_resources(&verified, move || {
                Ok(ResourceArchiveReader::from_directory(resources_source))
            })
            .await?;
        Ok((verified.manifest.background_integration(), resources))
    }

    async fn install(
        &self,
        operation_id: OperationId,
        plan: ExtensionPlanRecord,
    ) -> Result<String, M6Error> {
        let target = self.package_path(&plan);
        if self
            .store
            .filesystem_journal_has_phase(operation_id, ExtensionJournalPhase::PackagePublished)
            .await?
        {
            let recovery_target = target.clone();
            let expected = plan.clone();
            tokio::task::spawn_blocking(move || {
                let package =
                    inspect_extension_directory(&recovery_target).map_err(map_package_error)?;
                verify_plan(&expected, &package)
            })
            .await
            .map_err(|cause| error(M6ErrorCode::Internal).with_source(cause))??;
            self.journal(
                operation_id,
                &plan,
                ExtensionJournalPhase::StateCommitIntent,
                ExtensionJournalState::Intent,
            )
            .await?;
            return target
                .to_str()
                .map(ToOwned::to_owned)
                .ok_or_else(|| error(M6ErrorCode::RecoveryRequired));
        }
        let source = PathBuf::from(&plan.evidence.source_locator);
        let expected_identity = plan.evidence.source_identity.clone();
        let check_source = source.clone();
        let identity = tokio::task::spawn_blocking(move || {
            alcomd_platform::file_identity_key(&check_source)
                .map_err(|cause| error(M6ErrorCode::PlanStale).with_source(cause))
        })
        .await
        .map_err(|cause| error(M6ErrorCode::Internal).with_source(cause))??;
        if identity != expected_identity {
            return Err(error(M6ErrorCode::PlanStale));
        }
        self.journal(
            operation_id,
            &plan,
            ExtensionJournalPhase::SourceVerified,
            ExtensionJournalState::Completed,
        )
        .await?;
        if let Some(remote) = &plan.evidence.remote_source {
            let pinned = crate::remote::decode_digest(&remote.artifact_sha256)?;
            let archive = source.clone();
            tokio::task::spawn_blocking(move || {
                use sha2::{Digest, Sha256};
                use std::io::Read;
                let mut file = std::fs::File::open(&archive)
                    .map_err(|e| error(M6ErrorCode::PlanStale).with_source(e))?;
                let mut hash = Sha256::new();
                let mut buffer = [0u8; 65536];
                let mut total = 0u64;
                loop {
                    let n = file
                        .read(&mut buffer)
                        .map_err(|e| error(M6ErrorCode::PlanStale).with_source(e))?;
                    if n == 0 {
                        break;
                    }
                    total += n as u64;
                    if total > MAX_ARCHIVE_BYTES {
                        return Err(error(M6ErrorCode::DownloadTooLarge));
                    }
                    hash.update(&buffer[..n]);
                }
                let actual: [u8; 32] = hash.finalize().into();
                if actual != pinned {
                    return Err(error(M6ErrorCode::IntegrityMismatch));
                }
                Ok(())
            })
            .await
            .map_err(|_| error(M6ErrorCode::Internal))??;
        }
        let inspect_source = source.clone();
        let verified =
            tokio::task::spawn_blocking(move || inspect_extension_package(&inspect_source))
                .await
                .map_err(|cause| error(M6ErrorCode::Internal).with_source(cause))?
                .map_err(map_package_error)?;
        verify_plan(&plan, &verified)?;
        drop(verified);
        self.journal(
            operation_id,
            &plan,
            ExtensionJournalPhase::ArchiveVerified,
            ExtensionJournalState::Completed,
        )
        .await?;
        test_kill_gate("archive_verified")?;

        let staging = self.staging_path(operation_id);
        let extract_source = source;
        let extract_staging = staging.clone();
        let expected = plan.clone();
        tokio::task::spawn_blocking(move || {
            if extract_staging.exists() {
                std::fs::remove_dir_all(&extract_staging)
                    .map_err(|cause| error(M6ErrorCode::RecoveryRequired).with_source(cause))?;
            }
            let extracted = extract_extension_package(&extract_source, &extract_staging)
                .map_err(map_package_error)?;
            verify_plan(&expected, &extracted)
        })
        .await
        .map_err(|cause| error(M6ErrorCode::Internal).with_source(cause))??;
        self.journal(
            operation_id,
            &plan,
            ExtensionJournalPhase::StagingComplete,
            ExtensionJournalState::Completed,
        )
        .await?;
        test_kill_gate("staging_complete")?;
        self.journal(
            operation_id,
            &plan,
            ExtensionJournalPhase::PublishIntent,
            ExtensionJournalState::Intent,
        )
        .await?;
        let publish_staging = staging.clone();
        let publish_target = target.clone();
        let expected = plan.clone();
        tokio::task::spawn_blocking(move || {
            if publish_target.exists() {
                let existing =
                    inspect_extension_directory(&publish_target).map_err(map_package_error)?;
                verify_plan(&expected, &existing)?;
                if publish_staging.exists() {
                    std::fs::remove_dir_all(&publish_staging)
                        .map_err(|cause| error(M6ErrorCode::RecoveryRequired).with_source(cause))?;
                }
                return Ok(());
            }
            let parent = publish_target
                .parent()
                .ok_or_else(|| error(M6ErrorCode::Internal))?;
            std::fs::create_dir_all(parent)
                .map_err(|cause| error(M6ErrorCode::RecoveryRequired).with_source(cause))?;
            std::fs::rename(&publish_staging, &publish_target)
                .map_err(|cause| error(M6ErrorCode::RecoveryRequired).with_source(cause))?;
            alcomd_platform::sync_directory(parent)
                .map_err(|cause| error(M6ErrorCode::RecoveryRequired).with_source(cause))
        })
        .await
        .map_err(|cause| error(M6ErrorCode::Internal).with_source(cause))??;
        self.journal(
            operation_id,
            &plan,
            ExtensionJournalPhase::PackagePublished,
            ExtensionJournalState::Completed,
        )
        .await?;
        test_kill_gate("package_published")?;
        self.journal(
            operation_id,
            &plan,
            ExtensionJournalPhase::StateCommitIntent,
            ExtensionJournalState::Intent,
        )
        .await?;
        target
            .to_str()
            .map(ToOwned::to_owned)
            .ok_or_else(|| error(M6ErrorCode::RecoveryRequired))
    }

    async fn uninstall(
        &self,
        operation_id: OperationId,
        plan: ExtensionPlanRecord,
    ) -> Result<(), M6Error> {
        self.journal(
            operation_id,
            &plan,
            ExtensionJournalPhase::HostStopped,
            ExtensionJournalState::Completed,
        )
        .await?;
        self.journal(
            operation_id,
            &plan,
            ExtensionJournalPhase::PackageBackupIntent,
            ExtensionJournalState::Intent,
        )
        .await?;
        let target = self.package_path(&plan);
        let backup = self.backup_path(operation_id);
        let expected = plan.clone();
        tokio::task::spawn_blocking(move || {
            if backup.exists() {
                let existing = inspect_extension_directory(&backup).map_err(map_package_error)?;
                return verify_plan(&expected, &existing);
            }
            let existing = inspect_extension_directory(&target).map_err(map_package_error)?;
            verify_plan(&expected, &existing)?;
            std::fs::rename(&target, &backup)
                .map_err(|cause| error(M6ErrorCode::RecoveryRequired).with_source(cause))?;
            let parent = target
                .parent()
                .ok_or_else(|| error(M6ErrorCode::Internal))?;
            alcomd_platform::sync_directory(parent)
                .map_err(|cause| error(M6ErrorCode::RecoveryRequired).with_source(cause))
        })
        .await
        .map_err(|cause| error(M6ErrorCode::Internal).with_source(cause))??;
        self.journal(
            operation_id,
            &plan,
            ExtensionJournalPhase::PackageMovedToBackup,
            ExtensionJournalState::Completed,
        )
        .await?;
        test_kill_gate("package_moved_to_backup")?;
        if plan.data_disposition == Some(alcomd_application::ExtensionDataDisposition::DeleteData) {
            self.journal(
                operation_id,
                &plan,
                ExtensionJournalPhase::DataDeleteIntent,
                ExtensionJournalState::Intent,
            )
            .await?;
        }
        self.journal(
            operation_id,
            &plan,
            ExtensionJournalPhase::StateCommitIntent,
            ExtensionJournalState::Intent,
        )
        .await
    }

    async fn cleanup(
        &self,
        operation_id: OperationId,
        plan: ExtensionPlanRecord,
    ) -> Result<(), M6Error> {
        let staging = self.staging_path(operation_id);
        let backup = self.backup_path(operation_id);
        tokio::task::spawn_blocking(move || {
            for path in [staging, backup] {
                if path.exists() {
                    std::fs::remove_dir_all(path)
                        .map_err(|cause| error(M6ErrorCode::RecoveryRequired).with_source(cause))?;
                }
            }
            Ok(())
        })
        .await
        .map_err(|cause| error(M6ErrorCode::Internal).with_source(cause))??;
        self.journal(
            operation_id,
            &plan,
            ExtensionJournalPhase::CleanupComplete,
            ExtensionJournalState::Completed,
        )
        .await
    }
}

fn package_evidence(
    source_kind: ExtensionSourceKind,
    source: PathBuf,
    source_identity: Vec<u8>,
    package: VerifiedExtensionPackage,
) -> Result<ExtensionPackageEvidence, M6Error> {
    if !required_interfaces_supported(&package.manifest.interfaces.required) {
        return Err(error(M6ErrorCode::ApiUnsupported));
    }
    let source_locator = source
        .to_str()
        .map(ToOwned::to_owned)
        .ok_or_else(|| error(M6ErrorCode::PackageInvalid))?;
    let ui_protocol = manifest_ui_protocol(&package);
    let mcp_tools = alcomd_application::ExtensionEntryPreview::from_declarations(
        Some(&package.manifest.id),
        &package.mcp_tools,
    )?;
    let cli_commands =
        alcomd_application::ExtensionEntryPreview::from_declarations(None, &package.cli_commands)?;
    let presentation = installed_presentation(&package);
    Ok(ExtensionPackageEvidence {
        source_kind,
        source_locator,
        source_identity,
        extension_id: package.manifest.id,
        version: package.manifest.version,
        presentation,
        api_major: package.manifest.api,
        profile_version: 1,
        package_digest: package.package_digest,
        manifest_digest: package.manifest_digest,
        component_digest: package.component_digest,
        installation_terms: package.manifest.installation_terms,
        remote_source: None,
        required_permissions: package.manifest.permissions.required,
        optional_permissions: package.manifest.permissions.optional,
        mcp_tools,
        cli_commands,
        resources: alcomd_application::ExtensionResourcePreview {
            repositories: package
                .resources
                .repositories
                .into_iter()
                .map(|r| r.url)
                .collect(),
            templates: package
                .resources
                .templates
                .into_iter()
                .map(|t| t.key)
                .collect(),
        },
        required_interfaces: package.manifest.interfaces.required,
        optional_interfaces: package.manifest.interfaces.optional,
        ui_protocol,
    })
}

fn required_interfaces_supported(interfaces: &[String]) -> bool {
    interfaces.iter().all(|interface| {
        alcomd_application::BACKGROUND_INTEGRATION_INTERFACES.contains(&interface.as_str())
            || matches!(
                interface.as_str(),
                "alcomd:extension/host-data@1.0.0"
                    | "alcomd:extension/host-projects@1.0.0"
                    | "alcomd:mcp-runtime/observations@1.0.0"
                    | "alcomd:mcp-transport/observations@1.0.0"
                    | "alcomd:mcp-management/clients@1.0.0"
                    | "alcomd:extension/host-operations@1.0.0"
                    | "alcomd:extension/host-resources@1.0.0"
            )
    })
}

fn verify_plan(
    plan: &ExtensionPlanRecord,
    package: &VerifiedExtensionPackage,
) -> Result<(), M6Error> {
    let evidence = &plan.evidence;
    if evidence.extension_id != package.manifest.id
        || evidence.version != package.manifest.version
        || evidence.api_major != package.manifest.api
        || evidence.profile_version != 1
        || evidence.package_digest != package.package_digest
        || evidence.manifest_digest != package.manifest_digest
        || evidence.component_digest != package.component_digest
        || evidence.presentation != installed_presentation(package)
        || evidence.installation_terms != package.manifest.installation_terms
        || evidence.required_permissions != package.manifest.permissions.required
        || evidence.optional_permissions != package.manifest.permissions.optional
        || evidence.required_interfaces != package.manifest.interfaces.required
        || evidence.optional_interfaces != package.manifest.interfaces.optional
        || evidence.ui_protocol != manifest_ui_protocol(package)
    {
        return Err(error(M6ErrorCode::PlanStale));
    }
    Ok(())
}

fn manifest_ui_protocol(package: &VerifiedExtensionPackage) -> Option<ExtensionUiProtocol> {
    package
        .manifest
        .ui
        .as_ref()
        .map(|_| ExtensionUiProtocol::PortableV1)
}

fn installed_presentation(package: &VerifiedExtensionPackage) -> ExtensionPresentation {
    ExtensionPresentation::from_verified_manifest(
        &package.manifest.name,
        package.manifest.description.as_deref(),
        &package.manifest.localizations,
    )
}

fn map_package_error(error: PackageError) -> M6Error {
    (match error.code() {
        PackageErrorCode::ManifestInvalid => M6Error::new(M6ErrorCode::ManifestInvalid),
        PackageErrorCode::Io => M6Error::new(M6ErrorCode::RecoveryRequired),
        _ => M6Error::new(M6ErrorCode::PackageInvalid),
    })
    .with_source(error)
}

fn error(code: M6ErrorCode) -> M6Error {
    M6Error::new(code)
}

fn time_ms() -> Result<u64, M6Error> {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|cause| error(M6ErrorCode::Internal).with_source(cause))
        .and_then(|duration| {
            u64::try_from(duration.as_millis())
                .map_err(|cause| error(M6ErrorCode::Internal).with_source(cause))
        })
}

fn hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        output.push(char::from(HEX[(byte >> 4) as usize]));
        output.push(char::from(HEX[(byte & 0x0f) as usize]));
    }
    output
}

#[cfg(feature = "test-kill-gates")]
fn test_kill_gate(checkpoint: &str) -> Result<(), M6Error> {
    if std::env::var("ALCOMD_TEST_M6_KILL_GATE").as_deref() != Ok(checkpoint) {
        return Ok(());
    }
    let signal = std::env::var_os("ALCOMD_TEST_M6_KILL_SIGNAL")
        .ok_or_else(|| error(M6ErrorCode::Internal))?;
    std::fs::write(signal, checkpoint)
        .map_err(|cause| error(M6ErrorCode::RecoveryRequired).with_source(cause))?;
    loop {
        std::thread::sleep(std::time::Duration::from_secs(60));
    }
}

#[cfg(not(feature = "test-kill-gates"))]
fn test_kill_gate(_checkpoint: &str) -> Result<(), M6Error> {
    Ok(())
}

#[cfg(test)]
mod management_interface_tests {
    use super::required_interfaces_supported;

    #[test]
    fn additive_management_import_keeps_unknown_and_future_versions_rejected() {
        assert!(required_interfaces_supported(&[]));
        assert!(required_interfaces_supported(&[
            "alcomd:extension/host-data@1.0.0".into(),
            "alcomd:mcp-management/clients@1.0.0".into(),
        ]));
        for unsupported in [
            "alcomd:mcp-management/issue-credential@1.0.0",
            "wasi:filesystem/types@0.2.0",
        ] {
            assert!(!required_interfaces_supported(&[unsupported.into()]));
        }
    }
}
