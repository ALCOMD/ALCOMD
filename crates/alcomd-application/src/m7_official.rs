use std::collections::HashSet;
use std::future::Future;
use std::sync::{Arc, OnceLock};

use tokio::sync::{Mutex, Notify, OwnedMutexGuard};

#[cfg(test)]
use crate::PrincipalId;
use crate::{AccessContext, Permission};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ConfigAppearanceMode {
    System,
    Light,
    Dark,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ConfigAppearanceScheme {
    TonalSpot,
    Fidelity,
    Monochrome,
    Neutral,
    Vibrant,
    Expressive,
    Content,
    Rainbow,
    FruitSalad,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ConfigAppearanceMotion {
    System,
    Full,
    Reduced,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ConfigLocale {
    System,
    EnUs,
    ZhCn,
    JaJp,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ConfigAppearance {
    pub mode: ConfigAppearanceMode,
    pub source_color: Option<String>,
    pub scheme: ConfigAppearanceScheme,
    pub motion: ConfigAppearanceMotion,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ConfigSettings {
    pub appearance: ConfigAppearance,
    pub locale: ConfigLocale,
    pub packages: ConfigPackageSettings,
    pub unity: ConfigUnitySettings,
    pub paths: ConfigPathSettings,
    pub window: ConfigWindowSettings,
    pub integrations: ConfigIntegrationSettings,
    pub network_proxy: ConfigProxy,
    pub update_source: ConfigUpdateSource,
    pub projects: ConfigProjectSettings,
    pub backups: ConfigBackupSettings,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ConfigUpdateSource {
    #[default]
    OfficialOnly,
    PreferOfficial,
    PreferMirror,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub enum ConfigProxy {
    #[default]
    System,
    Direct,
    Custom {
        url: String,
    },
}

impl ConfigProxy {
    pub fn custom(value: &str) -> Result<Self, OfficialGuiError> {
        let Some((scheme, authority)) = value.split_once("://") else {
            return Err(OfficialGuiError::InvalidInput);
        };
        let authority = authority.strip_suffix('/').unwrap_or(authority);
        if value.len() > 2048
            || authority.is_empty()
            || authority.contains(['/', '@', '\\', '?', '#'])
            || value
                .chars()
                .any(|character| character.is_whitespace() || character.is_control())
            || !(scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"))
        {
            return Err(OfficialGuiError::InvalidInput);
        }
        let url = url::Url::parse(value).map_err(|_| OfficialGuiError::InvalidInput)?;
        if !url.has_host() || url.path() != "/" || url.query().is_some() || url.fragment().is_some()
        {
            return Err(OfficialGuiError::InvalidInput);
        }
        let url = url.to_string();
        if url.len() > 2048 {
            return Err(OfficialGuiError::InvalidInput);
        }
        Ok(Self::Custom { url })
    }
}

#[cfg(test)]
#[test]
fn global_proxy_accepts_only_uncredentialed_http_authorities() {
    assert_eq!(
        ConfigProxy::custom("HTTPS://Proxy.Example:8443"),
        Ok(ConfigProxy::Custom {
            url: "https://proxy.example:8443/".into()
        }),
    );
    for address in [
        "proxy.example:8080",
        "socks5://proxy.example",
        "https://",
        "http://@proxy.example",
        "http://user:password@proxy.example",
        "http://proxy.example/path",
        "http://proxy.example?q=secret",
        "http://proxy.example/#token",
        "http://proxy.example:65536",
        "http://proxy.example\n",
        "http://proxy.example\\",
    ] {
        assert_eq!(
            ConfigProxy::custom(address),
            Err(OfficialGuiError::InvalidInput)
        );
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ConfigIntegrationSettings {
    pub handle_vcc_links: bool,
    pub handle_alcomd_links: bool,
    pub handle_alcom_links: bool,
    pub handle_repository_lists: bool,
    pub handle_templates: bool,
    pub handle_extension_packages: bool,
    pub handle_alcom_repository_lists: bool,
    pub handle_alcom_templates: bool,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ConfigIntegrationUpdate {
    pub handle_vcc_links: Option<bool>,
    pub handle_alcomd_links: Option<bool>,
    pub handle_alcom_links: Option<bool>,
    pub handle_repository_lists: Option<bool>,
    pub handle_templates: Option<bool>,
    pub handle_extension_packages: Option<bool>,
    pub handle_alcom_repository_lists: Option<bool>,
    pub handle_alcom_templates: Option<bool>,
}

impl Default for ConfigIntegrationSettings {
    fn default() -> Self {
        Self {
            handle_vcc_links: true,
            handle_alcomd_links: true,
            handle_alcom_links: true,
            handle_repository_lists: true,
            handle_templates: true,
            handle_extension_packages: true,
            handle_alcom_repository_lists: true,
            handle_alcom_templates: true,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ConfigProjectSettings {
    pub auto_discover: bool,
}

impl Default for ConfigProjectSettings {
    fn default() -> Self {
        Self {
            auto_discover: true,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ConfigProjectUpdate {
    pub auto_discover: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ConfigBackupSettings {
    pub compression_mode: crate::BackupCompression,
    pub include_vpm_packages: bool,
    pub include_library: bool,
}

impl Default for ConfigBackupSettings {
    fn default() -> Self {
        Self {
            compression_mode: crate::BackupCompression::Level5,
            include_vpm_packages: true,
            include_library: false,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ConfigBackupUpdate {
    pub compression_mode: Option<crate::BackupCompression>,
    pub include_vpm_packages: Option<bool>,
    pub include_library: Option<bool>,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ConfigWindowSettings {
    pub remember_state: bool,
    pub run_in_background: bool,
    pub fullscreen: bool,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ConfigWindowUpdate {
    pub remember_state: Option<bool>,
    pub run_in_background: Option<bool>,
    pub fullscreen: Option<bool>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ConfigPathSettings {
    pub project_directory: Option<String>,
    pub backup_directory: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ConfigPathUpdate {
    pub project_directory: ConfigNullableUpdate<String>,
    pub backup_directory: ConfigNullableUpdate<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StorageDirectories {
    pub project_directory: String,
    pub backup_directory: String,
}

/// Read-only OS defaults and explicit directory validation. Never creates directories.
pub trait StorageDirectoryPlatform: Send + Sync + 'static {
    fn default_directories(&self) -> Result<StorageDirectories, OfficialGuiError>;
    fn normalize_directory(&self, path: &str) -> Result<String, OfficialGuiError>;
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ConfigUnitySettings {
    pub hub_path: Option<String>,
    pub default_launch_arguments: Option<Vec<String>>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ConfigUnityUpdate {
    pub hub_path: ConfigNullableUpdate<String>,
    pub default_launch_arguments: ConfigNullableUpdate<Vec<String>>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UnityHubStatus {
    Available,
    NotFound,
    Unavailable,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UnityHubSource {
    Configured,
    Discovered,
    None,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UnityHubConfiguredPathStatus {
    Unset,
    Available,
    Invalid,
    Unavailable,
}

/// Derived location and activation evidence. It is never persisted as configuration authority.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UnityHubLocation {
    pub status: UnityHubStatus,
    pub source: UnityHubSource,
    pub path: Option<String>,
    pub registered_target: Option<String>,
    pub configured_path_status: UnityHubConfiguredPathStatus,
}

impl UnityHubLocation {
    fn launch_target(&self) -> Option<&str> {
        self.registered_target.as_deref().or(self.path.as_deref())
    }

    #[must_use]
    pub fn target_token(&self) -> Option<String> {
        (self.status == UnityHubStatus::Available)
            .then(|| self.launch_target())
            .flatten()
            .map(hub_target_token)
    }
    #[must_use]
    pub fn unavailable(configured: bool) -> Self {
        Self {
            status: UnityHubStatus::Unavailable,
            source: UnityHubSource::None,
            path: None,
            registered_target: None,
            configured_path_status: if configured {
                UnityHubConfiguredPathStatus::Unavailable
            } else {
                UnityHubConfiguredPathStatus::Unset
            },
        }
    }
}

/// Blocking system inspection port. Implementations must not execute Hub or change registrations.
pub trait UnityHubPlatform: Send + Sync + 'static {
    fn normalize_path(&self, path: &str) -> Result<String, OfficialGuiError>;
    fn inspect(&self, configured_path: Option<&str>) -> UnityHubLocation;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UnityHubOpenOutcome {
    /// The operating system accepted activation or process creation.
    LaunchRequested,
    /// No configured or discovered target exists. No activation was attempted.
    DownloadRequired,
}

#[path = "m7_official_error.rs"]
mod errors;
pub use errors::*;

/// Command port separate from read-only location inspection. Implementations revalidate
/// the Core-resolved target and retain ownership of any child they start.
pub trait UnityHubLauncher: Send + Sync + 'static {
    fn launch(&self, target: &str) -> Result<(), UnityHubOpenError>;
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ConfigPackageSettings {
    pub show_prerelease: bool,
    pub prefer_prerelease: bool,
    pub hidden_repository_ids: Vec<String>,
    pub hidden_repository_packages: Vec<ConfigRepositoryPackages>,
    pub hide_local_user_packages: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConfigRepositoryPackages {
    pub repository_id: String,
    pub package_ids: Vec<String>,
}

impl ConfigPackageSettings {
    #[must_use]
    pub fn repository_package_hidden(&self, repository_id: &str, package_id: &str) -> bool {
        self.hidden_repository_ids
            .iter()
            .any(|id| id == repository_id)
            || self.hidden_repository_packages.iter().any(|group| {
                group.repository_id == repository_id
                    && group.package_ids.iter().any(|id| id == package_id)
            })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ConfigSnapshot {
    pub revision: u64,
    pub settings: ConfigSettings,
}

/// Synchronous typed configuration port. The caller serializes access and offloads blocking work.
/// Implementations own decoding, storage migration and recoverable publication, never user CAS.
pub trait ConfigStore: Send + Sync + 'static {
    fn initialize(&self) -> Result<ConfigSnapshot, ConfigStoreError>;
    fn load(&self) -> Result<ConfigSnapshot, ConfigStoreError>;
    /// Failure may follow publication; callers must invalidate any previously cached authority.
    fn publish(&self, snapshot: &ConfigSnapshot) -> Result<(), ConfigStoreError>;
}

impl From<ConfigStoreError> for OfficialGuiError {
    fn from(error: ConfigStoreError) -> Self {
        let value = match error.kind() {
            ConfigStoreErrorKind::Unavailable => Self::Unavailable,
            ConfigStoreErrorKind::Corrupt => Self::Corrupt,
            ConfigStoreErrorKind::TooLarge => Self::InvalidInput,
        };
        let id = error.diagnostic_id().map(str::to_owned);
        let path = error.path().map(str::to_owned);
        let value = value.with_source(error).with_diagnostic_id(id);
        match path {
            Some(path) => value.with_path(path),
            None => value,
        }
    }
}

impl Default for ConfigSnapshot {
    fn default() -> Self {
        default_snapshot()
    }
}

impl ConfigSettings {
    /// Validates normalized settings independently of their transport or storage representation.
    pub fn validate(&self) -> Result<(), OfficialGuiError> {
        if let ConfigProxy::Custom { url } = &self.network_proxy
            && ConfigProxy::custom(url)? != self.network_proxy
        {
            return Err(OfficialGuiError::InvalidInput);
        }
        if let Some(arguments) = &self.unity.default_launch_arguments {
            crate::m5::validate_arguments(arguments).map_err(|_| OfficialGuiError::InvalidInput)?;
        }
        if self
            .appearance
            .source_color
            .as_ref()
            .is_some_and(|value| !valid_source_color(value))
            || (self.packages.prefer_prerelease && !self.packages.show_prerelease)
            || validate_hidden_repository_ids(self.packages.hidden_repository_ids.clone())?
                != self.packages.hidden_repository_ids
            || validate_hidden_repository_packages(
                self.packages.hidden_repository_packages.clone(),
            )? != self.packages.hidden_repository_packages
            || self
                .unity
                .hub_path
                .as_ref()
                .is_some_and(|path| !valid_hub_path_text(path))
            || [&self.paths.project_directory, &self.paths.backup_directory]
                .into_iter()
                .flatten()
                .any(|path| !valid_hub_path_text(path))
        {
            return Err(OfficialGuiError::InvalidInput);
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ConfigNullableUpdate<T> {
    Unchanged,
    Clear,
    Set(T),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ConfigAppearanceUpdate {
    pub mode: Option<ConfigAppearanceMode>,
    pub source_color: ConfigNullableUpdate<String>,
    pub scheme: Option<ConfigAppearanceScheme>,
    pub motion: Option<ConfigAppearanceMotion>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ConfigUpdate {
    pub appearance: Option<ConfigAppearanceUpdate>,
    pub locale: Option<ConfigLocale>,
    pub packages: Option<ConfigPackageSettingsUpdate>,
    pub unity: Option<ConfigUnityUpdate>,
    pub paths: Option<ConfigPathUpdate>,
    pub window: Option<ConfigWindowUpdate>,
    pub integrations: Option<ConfigIntegrationUpdate>,
    pub network_proxy: Option<ConfigProxy>,
    pub update_source: Option<ConfigUpdateSource>,
    pub projects: Option<ConfigProjectUpdate>,
    pub backups: Option<ConfigBackupUpdate>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ConfigPackageSettingsUpdate {
    pub show_prerelease: Option<bool>,
    pub prefer_prerelease: Option<bool>,
    pub hidden_repository_ids: Option<Vec<String>>,
    pub hidden_repository_packages: Option<Vec<ConfigRepositoryPackages>>,
    pub hide_local_user_packages: Option<bool>,
}

#[derive(Clone)]
pub struct M7OfficialApplication {
    config: Arc<dyn ConfigStore>,
    hub_platform: Arc<dyn UnityHubPlatform>,
    hub_launcher: Arc<dyn UnityHubLauncher>,
    directory_platform: Arc<dyn StorageDirectoryPlatform>,
    directory_defaults: Arc<OnceLock<StorageDirectories>>,
    settings_lock: Arc<Mutex<Option<ConfigSnapshot>>>,
    project_discovery_notify: Arc<Notify>,
}

struct McpSettingsCaller {
    principal: crate::PrincipalId,
    credential: crate::ToolAuthentication,
}

impl McpSettingsCaller {
    fn require(&self, permissions: &[Permission]) -> Result<(), crate::ToolError> {
        let current = self.credential.access();
        if current.principal() != &self.principal
            || permissions
                .iter()
                .any(|permission| current.require(*permission).is_err())
        {
            return Err(crate::ToolError::PermissionDenied);
        }
        Ok(())
    }
}

/// Retained only through a single registry acceptance, never through filesystem reads.
pub struct ProjectDiscoveryFence {
    _guard: OwnedMutexGuard<Option<ConfigSnapshot>>,
}

struct ProjectDiscoveryNotify(Arc<Notify>);

impl Drop for ProjectDiscoveryNotify {
    fn drop(&mut self) {
        self.0.notify_one();
    }
}

impl M7OfficialApplication {
    #[must_use]
    pub fn new(
        config: Arc<dyn ConfigStore>,
        hub_platform: Arc<dyn UnityHubPlatform>,
        hub_launcher: Arc<dyn UnityHubLauncher>,
        directory_platform: Arc<dyn StorageDirectoryPlatform>,
    ) -> Self {
        Self {
            config,
            hub_platform,
            hub_launcher,
            directory_platform,
            directory_defaults: Arc::new(OnceLock::new()),
            settings_lock: Arc::new(Mutex::new(None)),
            project_discovery_notify: Arc::new(Notify::new()),
        }
    }

    fn mcp_settings_caller(&self, access: &AccessContext) -> Result<Option<McpSettingsCaller>, ()> {
        if !access.is_mcp_client() {
            return Ok(None);
        }
        Ok(Some(McpSettingsCaller {
            principal: access.principal().clone(),
            credential: crate::workflow_authentication().ok_or(())?,
        }))
    }

    pub async fn get_settings(
        &self,
        access: &AccessContext,
    ) -> Result<ConfigSnapshot, OfficialGuiError> {
        access
            .require(Permission::SettingsRead)
            .map_err(|_| OfficialGuiError::PermissionDenied)?;
        let mut guard = Arc::clone(&self.settings_lock).lock_owned().await;
        let config = Arc::clone(&self.config);
        let platform = Arc::clone(&self.directory_platform);
        let defaults = Arc::clone(&self.directory_defaults);
        tokio::task::spawn_blocking(move || {
            *guard = None;
            let snapshot = config.load().map_err(OfficialGuiError::from)?;
            resolve_storage_directories(&snapshot.settings.paths, platform.as_ref(), &defaults)?;
            *guard = Some(snapshot.clone());
            Ok(snapshot)
        })
        .await
        .map_err(|error| {
            OfficialGuiError::Unavailable
                .with_source(error)
                .with_reason("settings read worker did not complete")
        })?
    }

    pub async fn initialize_settings(&self) -> Result<(), OfficialGuiError> {
        let mut guard = Arc::clone(&self.settings_lock).lock_owned().await;
        let config = Arc::clone(&self.config);
        let platform = Arc::clone(&self.directory_platform);
        let defaults = Arc::clone(&self.directory_defaults);
        tokio::task::spawn_blocking(move || {
            *guard = None;
            let snapshot = config.initialize().map_err(OfficialGuiError::from)?;
            resolve_storage_directories(&snapshot.settings.paths, platform.as_ref(), &defaults)?;
            *guard = Some(snapshot);
            Ok(())
        })
        .await
        .map_err(|error| {
            OfficialGuiError::Unavailable
                .with_source(error)
                .with_reason("settings initialization worker did not complete")
        })?
    }

    /// Reconcile saved package visibility with the current repository registrations.
    pub async fn prune_repository_preferences<F, Fut>(
        &self,
        missing: F,
    ) -> Result<(), OfficialGuiError>
    where
        F: FnOnce(Vec<String>) -> Fut,
        Fut: Future<Output = Result<HashSet<String>, OfficialGuiError>>,
    {
        let mut guard = Arc::clone(&self.settings_lock).lock_owned().await;
        let config = Arc::clone(&self.config);
        let read_config = Arc::clone(&config);
        let mut snapshot = tokio::task::spawn_blocking(move || read_config.load())
            .await
            .map_err(|error| OfficialGuiError::Unavailable.with_source(error))??;
        let packages = &mut snapshot.settings.packages;
        let ids: HashSet<_> = packages
            .hidden_repository_ids
            .iter()
            .cloned()
            .chain(
                packages
                    .hidden_repository_packages
                    .iter()
                    .map(|group| group.repository_id.clone()),
            )
            .collect();
        if ids.is_empty() {
            return Ok(());
        }
        let missing = missing(ids.into_iter().collect()).await?;
        if missing.is_empty() {
            return Ok(());
        }
        packages
            .hidden_repository_ids
            .retain(|id| !missing.contains(id));
        packages
            .hidden_repository_packages
            .retain(|group| !missing.contains(&group.repository_id));
        snapshot.revision = snapshot
            .revision
            .checked_add(1)
            .ok_or(OfficialGuiError::Corrupt)?;
        tokio::task::spawn_blocking(move || {
            *guard = None;
            config.publish(&snapshot)?;
            *guard = Some(snapshot);
            Ok::<_, OfficialGuiError>(())
        })
        .await
        .map_err(|error| OfficialGuiError::Unavailable.with_source(error))?
    }

    /// Immutable initialized configuration for read-only evidence; never opens a file.
    pub async fn candidate_settings(&self) -> Result<ConfigSnapshot, OfficialGuiError> {
        self.settings_lock
            .lock()
            .await
            .clone()
            .ok_or(OfficialGuiError::Unavailable)
    }

    /// Read the last confirmed proxy preference without opening the settings file.
    pub async fn network_proxy(&self) -> Result<ConfigProxy, OfficialGuiError> {
        self.settings_lock
            .lock()
            .await
            .as_ref()
            .map(|snapshot| snapshot.settings.network_proxy.clone())
            .ok_or(OfficialGuiError::Unavailable)
    }

    #[must_use]
    pub fn project_discovery_notify(&self) -> Arc<Notify> {
        Arc::clone(&self.project_discovery_notify)
    }

    /// Fences one acceptance against disabling discovery or changing its configured root.
    pub async fn project_discovery_fence(
        &self,
        expected_revision: u64,
    ) -> Result<Option<ProjectDiscoveryFence>, OfficialGuiError> {
        let guard = Arc::clone(&self.settings_lock).lock_owned().await;
        let current = guard.as_ref().ok_or(OfficialGuiError::Unavailable)?;
        if current.revision != expected_revision || !current.settings.projects.auto_discover {
            return Ok(None);
        }
        Ok(Some(ProjectDiscoveryFence { _guard: guard }))
    }

    /// Effective paths for one accepted snapshot. Defaults are resolved before publication.
    pub async fn observe_storage_directories(
        &self,
        snapshot: &ConfigSnapshot,
    ) -> Result<StorageDirectories, OfficialGuiError> {
        if let (Some(project_directory), Some(backup_directory)) = (
            &snapshot.settings.paths.project_directory,
            &snapshot.settings.paths.backup_directory,
        ) {
            return Ok(StorageDirectories {
                project_directory: project_directory.clone(),
                backup_directory: backup_directory.clone(),
            });
        }
        let paths = snapshot.settings.paths.clone();
        let platform = Arc::clone(&self.directory_platform);
        let defaults = Arc::clone(&self.directory_defaults);
        tokio::task::spawn_blocking(move || {
            resolve_storage_directories(&paths, platform.as_ref(), &defaults)
        })
        .await
        .map_err(|error| {
            OfficialGuiError::Unavailable
                .with_source(error)
                .with_reason("storage directory worker did not complete")
        })?
    }

    pub async fn effective_directories(&self) -> Result<StorageDirectories, OfficialGuiError> {
        self.observe_storage_directories(&self.candidate_settings().await?)
            .await
    }

    /// Observes the exact snapshot already returned by an authorized settings get/update.
    /// Inspection failure cannot turn a committed settings update into a failed command.
    pub async fn observe_unity_hub(&self, snapshot: &ConfigSnapshot) -> UnityHubLocation {
        let configured = snapshot.settings.unity.hub_path.clone();
        let has_configured = configured.is_some();
        let platform = Arc::clone(&self.hub_platform);
        tokio::task::spawn_blocking(move || platform.inspect(configured.as_deref()))
            .await
            .unwrap_or_else(|_| UnityHubLocation::unavailable(has_configured))
    }

    /// Opens only the current authoritative Hub target for an authenticated client.
    /// expected_target_token is a comparison guard, never an executable or argument instruction.
    pub async fn open_unity_hub(
        &self,
        access: &AccessContext,
        expected_revision: u64,
        expected_target_token: Option<String>,
    ) -> Result<UnityHubOpenOutcome, UnityHubOpenError> {
        if !access.is_interactive_client()
            || access.require(Permission::SettingsRead).is_err()
            || access.require(Permission::UnityHubOpen).is_err()
        {
            return Err(UnityHubOpenError::PermissionDenied);
        }
        if expected_revision == 0
            || expected_target_token.as_deref().is_some_and(|token| {
                token.len() != 64
                    || !token
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            })
        {
            return Err(UnityHubOpenError::InvalidInput);
        }
        let mcp_caller = self
            .mcp_settings_caller(access)
            .map_err(|()| UnityHubOpenError::PermissionDenied)?;
        let mut guard = Arc::clone(&self.settings_lock).lock_owned().await;
        let config = Arc::clone(&self.config);
        let platform = Arc::clone(&self.hub_platform);
        let launcher = Arc::clone(&self.hub_launcher);
        let acceptance = crate::ExternalAcceptance::current();
        // Cancellation must not release settings coordination between validation and
        // process-creation acknowledgement. Child lifetime belongs to the launcher.
        let disk = tokio::task::spawn_blocking(move || {
            let mut log_target = None;
            let result = (|| {
                *guard = None;
                let snapshot = config.load().map_err(|error| {
                    let diagnostic = error.diagnostic_id().map(str::to_owned);
                    let path = error.path().map(str::to_owned);
                    let value = UnityHubOpenError::Unavailable
                        .with_source(error)
                        .with_diagnostic_id(diagnostic);
                    match path {
                        Some(path) => value.with_path(path),
                        None => value,
                    }
                })?;
                *guard = Some(snapshot.clone());
                if snapshot.revision != expected_revision {
                    return Err(UnityHubOpenError::RevisionConflict);
                }
                let location = platform.inspect(snapshot.settings.unity.hub_path.as_deref());
                if location.status == UnityHubStatus::Unavailable {
                    return Err(UnityHubOpenError::Unavailable);
                }
                if location.target_token() != expected_target_token {
                    return Err(UnityHubOpenError::PathChanged);
                }
                if let Some(caller) = &mcp_caller {
                    caller
                        .require(&[Permission::SettingsRead, Permission::UnityHubOpen])
                        .map_err(|error| match error {
                            crate::ToolError::Unavailable => UnityHubOpenError::Unavailable,
                            _ => UnityHubOpenError::PermissionDenied,
                        })?;
                }
                match location.status {
                    UnityHubStatus::Available => {
                        let target = location
                            .launch_target()
                            .ok_or(UnityHubOpenError::Unavailable)?;
                        if acceptance
                            .as_ref()
                            .is_some_and(|guard| !guard.blocking_claim())
                        {
                            return Err(UnityHubOpenError::Unavailable);
                        }
                        log_target = location
                            .path
                            .as_ref()
                            .map(|path| crate::log_path("unity", path.clone()));
                        launcher.launch(target)?;
                        Ok(UnityHubOpenOutcome::LaunchRequested)
                    }
                    UnityHubStatus::NotFound if snapshot.settings.unity.hub_path.is_none() => {
                        if acceptance
                            .as_ref()
                            .is_some_and(|guard| !guard.blocking_claim())
                        {
                            return Err(UnityHubOpenError::Unavailable);
                        }
                        Ok(UnityHubOpenOutcome::DownloadRequired)
                    }
                    UnityHubStatus::NotFound => Err(UnityHubOpenError::PathInvalid),
                    UnityHubStatus::Unavailable => Err(UnityHubOpenError::Unavailable),
                }
            })();
            (result, log_target)
        });
        let dispatch = async move {
            let (result, log_target) = disk
                .await
                .map_err(|error| {
                    UnityHubOpenError::Internal
                        .with_source(error)
                        .with_reason("Unity Hub dispatch worker did not complete")
                })
                .unwrap_or_else(|error| (Err(error), None));
            let (step, outcome, details) = match &result {
                Ok(UnityHubOpenOutcome::LaunchRequested) => {
                    ("launch_requested", crate::LogOutcome::Succeeded, None)
                }
                Ok(UnityHubOpenOutcome::DownloadRequired) => {
                    ("hub_not_installed", crate::LogOutcome::Waiting, None)
                }
                Err(error) => (
                    "open_hub",
                    crate::LogOutcome::Failed,
                    Some(crate::operation_log_error(error, error.path())),
                ),
            };
            crate::log_external_fact("unity.hub.open", step, outcome, log_target, details).await;
            result
        };
        tokio::spawn(crate::carry_log_caller(dispatch))
            .await
            .map_err(|error| {
                UnityHubOpenError::Internal
                    .with_source(error)
                    .with_reason("Unity Hub dispatch worker did not complete")
            })?
    }

    pub async fn update_settings(
        &self,
        access: &AccessContext,
        expected_revision: u64,
        mut update: ConfigUpdate,
    ) -> Result<ConfigSnapshot, OfficialGuiError> {
        let mut permissions = vec![Permission::SettingsManage];
        if update.unity.as_ref().is_some_and(|value| {
            !matches!(
                value.default_launch_arguments,
                ConfigNullableUpdate::Unchanged
            )
        }) {
            permissions.push(Permission::UnityManage);
        }
        if update.projects.is_some() {
            permissions.push(Permission::ProjectsManage);
        }
        for &permission in &permissions {
            access
                .require(permission)
                .map_err(|_| OfficialGuiError::PermissionDenied)?;
        }
        if expected_revision == 0
            || update_is_empty(&update)
            || update.unity.as_ref().is_some_and(unity_update_is_empty)
            || update.paths.as_ref().is_some_and(path_update_is_empty)
            || update.backups.as_ref().is_some_and(backup_update_is_empty)
            || update.window.as_ref().is_some_and(window_update_is_empty)
        {
            return Err(OfficialGuiError::InvalidInput);
        }
        // Move the owned guard into the disk task: cancellation cannot publish a new
        // file revision while leaving the candidate snapshot at the old revision.
        let mcp_caller = self
            .mcp_settings_caller(access)
            .map_err(|()| OfficialGuiError::PermissionDenied)?;
        let mut guard = Arc::clone(&self.settings_lock).lock_owned().await;
        let config = Arc::clone(&self.config);
        let hub_platform = Arc::clone(&self.hub_platform);
        let directory_platform = Arc::clone(&self.directory_platform);
        let directory_defaults = Arc::clone(&self.directory_defaults);
        let can_manage_projects = access.require(Permission::ProjectsManage).is_ok();
        let acceptance = crate::ExternalAcceptance::current();
        let discovery_notify = Arc::clone(&self.project_discovery_notify);
        let disk = tokio::task::spawn_blocking(move || {
            let _discovery_notify = ProjectDiscoveryNotify(discovery_notify);
            // A publication failure can occur after rename. Never retain an older
            // confirmed snapshot when the resulting disk revision is uncertain.
            *guard = None;
            let current = config.load().map_err(OfficialGuiError::from)?;
            if current.revision != expected_revision {
                return Err(OfficialGuiError::RevisionConflict);
            }
            if !permissions.contains(&Permission::ProjectsManage)
                && update.paths.as_ref().is_some_and(|paths| {
                    !matches!(paths.project_directory, ConfigNullableUpdate::Unchanged)
                })
                && update
                    .projects
                    .as_ref()
                    .map_or(current.settings.projects.auto_discover, |projects| {
                        projects.auto_discover
                    })
            {
                if !can_manage_projects {
                    return Err(OfficialGuiError::PermissionDenied);
                }
                permissions.push(Permission::ProjectsManage);
            }
            let revision = current
                .revision
                .checked_add(1)
                .ok_or(OfficialGuiError::Corrupt)?;
            if let Some(ConfigUnityUpdate {
                hub_path: ConfigNullableUpdate::Set(path),
                ..
            }) = &mut update.unity
            {
                if !valid_hub_path_text(path) {
                    return Err(OfficialGuiError::InvalidInput);
                }
                *path = hub_platform.normalize_path(path)?;
            }
            if let Some(paths) = &mut update.paths {
                for value in [&mut paths.project_directory, &mut paths.backup_directory] {
                    if let ConfigNullableUpdate::Set(path) = value {
                        if !valid_hub_path_text(path) {
                            return Err(OfficialGuiError::InvalidInput);
                        }
                        *path = directory_platform.normalize_directory(path)?;
                    }
                }
            }
            let previous = current.settings.clone();
            let settings = apply_update(current.settings, update)?;
            let groups = changed_settings_groups(&previous, &settings);
            let snapshot = ConfigSnapshot { revision, settings };
            resolve_storage_directories(
                &snapshot.settings.paths,
                directory_platform.as_ref(),
                &directory_defaults,
            )?;
            if let Some(caller) = mcp_caller
                && let Err(error) = caller.require(&permissions)
            {
                // No publish was attempted. The snapshot read under this lock is still current.
                *guard = Some(ConfigSnapshot {
                    revision: expected_revision,
                    settings: previous,
                });
                return Err(match error {
                    crate::ToolError::Unavailable => OfficialGuiError::Unavailable,
                    _ => OfficialGuiError::PermissionDenied,
                });
            }
            if acceptance
                .as_ref()
                .is_some_and(|guard| !guard.blocking_claim())
            {
                return Err(OfficialGuiError::Unavailable);
            }
            config.publish(&snapshot).map_err(OfficialGuiError::from)?;
            *guard = Some(snapshot.clone());
            Ok((snapshot, groups))
        });
        let publish = async move {
            match disk
                .await
                .map_err(|error| OfficialGuiError::Unavailable.with_source(error))
                .and_then(std::convert::identity)
            {
                Ok((snapshot, groups)) => {
                    if !groups.is_empty() {
                        crate::log_external_fact(
                            "settings.update",
                            "saved",
                            crate::LogOutcome::Succeeded,
                            None,
                            Some(groups.join(", ")),
                        )
                        .await;
                    }
                    Ok(snapshot)
                }
                Err(error) => {
                    if error != OfficialGuiError::PermissionDenied {
                        crate::log_external_fact(
                            "settings.update",
                            "saved",
                            crate::LogOutcome::Failed,
                            None,
                            Some(crate::operation_log_error(&error, error.path())),
                        )
                        .await;
                    }
                    Err(error)
                }
            }
        };
        tokio::spawn(crate::carry_log_caller(publish))
            .await
            .map_err(|error| {
                OfficialGuiError::Unavailable
                    .with_source(error)
                    .with_reason("settings publication worker did not complete")
            })?
    }
}

fn changed_settings_groups(before: &ConfigSettings, after: &ConfigSettings) -> Vec<&'static str> {
    [
        ("appearance", before.appearance != after.appearance),
        ("locale", before.locale != after.locale),
        ("packages", before.packages != after.packages),
        ("unity", before.unity != after.unity),
        ("window", before.window != after.window),
        ("integrations", before.integrations != after.integrations),
        (
            "network",
            before.network_proxy != after.network_proxy
                || before.update_source != after.update_source,
        ),
        ("paths", before.paths != after.paths),
        ("projects", before.projects != after.projects),
        ("backups", before.backups != after.backups),
    ]
    .into_iter()
    .filter_map(|(name, changed)| changed.then_some(name))
    .collect()
}

fn default_snapshot() -> ConfigSnapshot {
    ConfigSnapshot {
        revision: 1,
        settings: ConfigSettings {
            appearance: ConfigAppearance {
                mode: ConfigAppearanceMode::System,
                source_color: None,
                scheme: ConfigAppearanceScheme::Vibrant,
                motion: ConfigAppearanceMotion::System,
            },
            locale: ConfigLocale::System,
            packages: ConfigPackageSettings {
                show_prerelease: true,
                prefer_prerelease: false,
                hidden_repository_ids: Vec::new(),
                hidden_repository_packages: Vec::new(),
                hide_local_user_packages: false,
            },
            unity: ConfigUnitySettings::default(),
            window: ConfigWindowSettings::default(),
            integrations: ConfigIntegrationSettings::default(),
            network_proxy: ConfigProxy::default(),
            update_source: ConfigUpdateSource::default(),
            paths: ConfigPathSettings::default(),
            projects: ConfigProjectSettings::default(),
            backups: ConfigBackupSettings::default(),
        },
    }
}

fn resolve_storage_directories(
    paths: &ConfigPathSettings,
    platform: &dyn StorageDirectoryPlatform,
    cached_defaults: &OnceLock<StorageDirectories>,
) -> Result<StorageDirectories, OfficialGuiError> {
    if let (Some(project_directory), Some(backup_directory)) =
        (&paths.project_directory, &paths.backup_directory)
    {
        return Ok(StorageDirectories {
            project_directory: project_directory.clone(),
            backup_directory: backup_directory.clone(),
        });
    }
    if cached_defaults.get().is_none() {
        let defaults = platform.default_directories()?;
        if !valid_hub_path_text(&defaults.project_directory)
            || !valid_hub_path_text(&defaults.backup_directory)
        {
            return Err(OfficialGuiError::Unavailable);
        }
        let _ = cached_defaults.set(defaults);
    }
    let defaults = cached_defaults.get().ok_or(OfficialGuiError::Unavailable)?;
    Ok(StorageDirectories {
        project_directory: paths
            .project_directory
            .clone()
            .unwrap_or_else(|| defaults.project_directory.clone()),
        backup_directory: paths
            .backup_directory
            .clone()
            .unwrap_or_else(|| defaults.backup_directory.clone()),
    })
}

fn apply_update(
    mut settings: ConfigSettings,
    update: ConfigUpdate,
) -> Result<ConfigSettings, OfficialGuiError> {
    if let Some(projects) = update.projects {
        settings.projects.auto_discover = projects.auto_discover;
    }
    if let Some(backups) = update.backups {
        if let Some(value) = backups.compression_mode {
            settings.backups.compression_mode = value;
        }
        if let Some(value) = backups.include_vpm_packages {
            settings.backups.include_vpm_packages = value;
        }
        if let Some(value) = backups.include_library {
            settings.backups.include_library = value;
        }
    }
    if let Some(integrations) = update.integrations {
        if let Some(value) = integrations.handle_vcc_links {
            settings.integrations.handle_vcc_links = value;
        }
        if let Some(value) = integrations.handle_alcomd_links {
            settings.integrations.handle_alcomd_links = value;
        }
        if let Some(value) = integrations.handle_alcom_links {
            settings.integrations.handle_alcom_links = value;
        }
        if let Some(value) = integrations.handle_repository_lists {
            settings.integrations.handle_repository_lists = value;
        }
        if let Some(value) = integrations.handle_templates {
            settings.integrations.handle_templates = value;
        }
        if let Some(value) = integrations.handle_extension_packages {
            settings.integrations.handle_extension_packages = value;
        }
        if let Some(value) = integrations.handle_alcom_repository_lists {
            settings.integrations.handle_alcom_repository_lists = value;
        }
        if let Some(value) = integrations.handle_alcom_templates {
            settings.integrations.handle_alcom_templates = value;
        }
    }
    if let Some(source) = update.update_source {
        settings.update_source = source;
    }
    if let Some(proxy) = update.network_proxy {
        settings.network_proxy = match proxy {
            ConfigProxy::Custom { url } => ConfigProxy::custom(&url)?,
            proxy => proxy,
        };
    }
    if let Some(window) = update.window {
        if let Some(value) = window.remember_state {
            settings.window.remember_state = value;
        }
        if let Some(value) = window.run_in_background {
            settings.window.run_in_background = value;
        }
        if let Some(value) = window.fullscreen {
            settings.window.fullscreen = value;
        }
    }
    if let Some(appearance) = update.appearance {
        if let Some(mode) = appearance.mode {
            settings.appearance.mode = mode;
        }
        match appearance.source_color {
            ConfigNullableUpdate::Unchanged => {}
            ConfigNullableUpdate::Clear => settings.appearance.source_color = None,
            ConfigNullableUpdate::Set(value) => {
                if !valid_source_color(&value) {
                    return Err(OfficialGuiError::InvalidInput);
                }
                settings.appearance.source_color = Some(value);
            }
        }
        if let Some(scheme) = appearance.scheme {
            settings.appearance.scheme = scheme;
        }
        if let Some(motion) = appearance.motion {
            settings.appearance.motion = motion;
        }
    }
    if let Some(locale) = update.locale {
        settings.locale = locale;
    }
    if let Some(packages) = update.packages {
        if let Some(value) = packages.show_prerelease {
            settings.packages.show_prerelease = value;
        }
        settings.packages.prefer_prerelease = settings.packages.show_prerelease
            && packages
                .prefer_prerelease
                .unwrap_or(settings.packages.prefer_prerelease);
        if let Some(value) = packages.hidden_repository_ids {
            settings.packages.hidden_repository_ids = validate_hidden_repository_ids(value)?;
        }
        if let Some(value) = packages.hidden_repository_packages {
            settings.packages.hidden_repository_packages =
                validate_hidden_repository_packages(value)?;
        }
        if let Some(value) = packages.hide_local_user_packages {
            settings.packages.hide_local_user_packages = value;
        }
    }
    if let Some(unity) = update.unity {
        match unity.hub_path {
            ConfigNullableUpdate::Unchanged => {}
            ConfigNullableUpdate::Clear => settings.unity.hub_path = None,
            ConfigNullableUpdate::Set(path) => settings.unity.hub_path = Some(path),
        }
        match unity.default_launch_arguments {
            ConfigNullableUpdate::Unchanged => {}
            ConfigNullableUpdate::Clear => settings.unity.default_launch_arguments = None,
            ConfigNullableUpdate::Set(arguments) => {
                settings.unity.default_launch_arguments = Some(arguments);
            }
        }
    }
    if let Some(paths) = update.paths {
        for (target, value) in [
            (
                &mut settings.paths.project_directory,
                paths.project_directory,
            ),
            (&mut settings.paths.backup_directory, paths.backup_directory),
        ] {
            match value {
                ConfigNullableUpdate::Unchanged => {}
                ConfigNullableUpdate::Clear => *target = None,
                ConfigNullableUpdate::Set(path) => *target = Some(path),
            }
        }
    }
    settings.validate()?;
    Ok(settings)
}

fn update_is_empty(update: &ConfigUpdate) -> bool {
    update.locale.is_none()
        && update.integrations.is_none()
        && update.network_proxy.is_none()
        && update.update_source.is_none()
        && update.window.as_ref().is_none_or(window_update_is_empty)
        && update.projects.is_none()
        && update.backups.as_ref().is_none_or(backup_update_is_empty)
        && update.paths.as_ref().is_none_or(path_update_is_empty)
        && update.unity.as_ref().is_none_or(unity_update_is_empty)
        && update.appearance.as_ref().is_none_or(|value| {
            value.mode.is_none()
                && value.scheme.is_none()
                && value.motion.is_none()
                && matches!(value.source_color, ConfigNullableUpdate::Unchanged)
        })
        && update.packages.as_ref().is_none_or(|value| {
            value.show_prerelease.is_none()
                && value.prefer_prerelease.is_none()
                && value.hidden_repository_ids.is_none()
                && value.hidden_repository_packages.is_none()
                && value.hide_local_user_packages.is_none()
        })
}

fn window_update_is_empty(value: &ConfigWindowUpdate) -> bool {
    value.run_in_background.is_none()
        && value.remember_state.is_none()
        && value.fullscreen.is_none()
}

fn backup_update_is_empty(value: &ConfigBackupUpdate) -> bool {
    value.compression_mode.is_none()
        && value.include_vpm_packages.is_none()
        && value.include_library.is_none()
}

fn unity_update_is_empty(unity: &ConfigUnityUpdate) -> bool {
    matches!(unity.hub_path, ConfigNullableUpdate::Unchanged)
        && matches!(
            unity.default_launch_arguments,
            ConfigNullableUpdate::Unchanged
        )
}

fn path_update_is_empty(paths: &ConfigPathUpdate) -> bool {
    matches!(paths.project_directory, ConfigNullableUpdate::Unchanged)
        && matches!(paths.backup_directory, ConfigNullableUpdate::Unchanged)
}

fn validate_hidden_repository_ids(
    mut values: Vec<String>,
) -> Result<Vec<String>, OfficialGuiError> {
    if values.len() > 256 || values.iter().any(|value| !canonical_uuid(value)) {
        return Err(OfficialGuiError::InvalidInput);
    }
    let mut seen = HashSet::with_capacity(values.len());
    if values.iter().any(|value| !seen.insert(value.clone())) {
        return Err(OfficialGuiError::InvalidInput);
    }
    values.sort_unstable();
    Ok(values)
}

fn validate_hidden_repository_packages(
    mut groups: Vec<ConfigRepositoryPackages>,
) -> Result<Vec<ConfigRepositoryPackages>, OfficialGuiError> {
    if groups.len() > 256
        || groups
            .iter()
            .map(|group| group.package_ids.len())
            .sum::<usize>()
            > 4096
    {
        return Err(OfficialGuiError::InvalidInput);
    }
    let mut repositories = HashSet::with_capacity(groups.len());
    for group in &mut groups {
        if !canonical_uuid(&group.repository_id)
            || !repositories.insert(group.repository_id.clone())
            || group.package_ids.is_empty()
        {
            return Err(OfficialGuiError::InvalidInput);
        }
        let mut ids = HashSet::with_capacity(group.package_ids.len());
        for id in &group.package_ids {
            if id.is_empty()
                || id.len() > 128
                || !id.as_bytes()[0].is_ascii_alphanumeric()
                || !id
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
                || !ids.insert(id.clone())
            {
                return Err(OfficialGuiError::InvalidInput);
            }
        }
        group.package_ids.sort_unstable();
    }
    groups.sort_unstable_by(|a, b| a.repository_id.cmp(&b.repository_id));
    Ok(groups)
}
fn canonical_uuid(value: &str) -> bool {
    value.len() == 36
        && value.bytes().enumerate().all(|(index, byte)| match index {
            8 | 13 | 18 | 23 => byte == b'-',
            _ => byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte),
        })
}
fn valid_source_color(value: &str) -> bool {
    value.len() == 7
        && value.starts_with('#')
        && value[1..]
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'A'..=b'F').contains(&byte))
}

fn hub_target_token(target: &str) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(target.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn valid_hub_path_text(value: &str) -> bool {
    !value.is_empty() && value.len() <= 4096 && !value.bytes().any(|byte| byte < 32 || byte == 127)
}
#[cfg(test)]
mod tests {
    #[test]
    fn package_preferences_are_bounded_distinct_and_canonical_without_folding_identity() {
        let group = |repo: &str, ids: Vec<String>| ConfigRepositoryPackages {
            repository_id: repo.into(),
            package_ids: ids,
        };
        let a = "00000000-0000-4000-8000-000000000001";
        let b = "00000000-0000-4000-8000-000000000002";
        let sorted = validate_hidden_repository_packages(vec![
            group(b, vec!["z".into(), "A".into(), "a".into()]),
            group(a, vec!["com.test".into()]),
        ])
        .expect("normalize request");
        assert_eq!(sorted[0].repository_id, a);
        assert_eq!(sorted[1].package_ids, vec!["A", "a", "z"]);
        for invalid in [
            vec![group(a, vec![])],
            vec![group(a, vec!["a".into(), "a".into()])],
            vec![group(a, vec!["a".into()]), group(a, vec!["b".into()])],
            vec![group("NOT-A-UUID", vec!["a".into()])],
        ] {
            assert_eq!(
                validate_hidden_repository_packages(invalid),
                Err(OfficialGuiError::InvalidInput)
            );
        }
        for id in [
            "".to_owned(),
            ".bad".into(),
            "has space".into(),
            "日本語".into(),
            "a/../b".into(),
            "a".repeat(129),
        ] {
            assert_eq!(
                validate_hidden_repository_packages(vec![group(a, vec![id])]),
                Err(OfficialGuiError::InvalidInput)
            );
        }
        let maximum: Vec<_> = (0..256)
            .map(|i| {
                group(
                    &format!("00000000-0000-4000-8000-{i:012x}"),
                    (0..16).map(|n| format!("com.example.{n:04}")).collect(),
                )
            })
            .collect();
        assert!(validate_hidden_repository_packages(maximum.clone()).is_ok());
        let mut over = maximum.clone();
        over[0].package_ids.push("com.extra".into());
        assert_eq!(
            validate_hidden_repository_packages(over),
            Err(OfficialGuiError::InvalidInput)
        );
        let mut over = maximum;
        over.push(group(b, vec!["another".into()]));
        assert_eq!(
            validate_hidden_repository_packages(over),
            Err(OfficialGuiError::InvalidInput)
        );
        let mut settings = ConfigSnapshot::default().settings;
        settings.packages.hidden_repository_packages = vec![group(b, vec!["z".into(), "a".into()])];
        assert_eq!(settings.validate(), Err(OfficialGuiError::InvalidInput));
    }

    #[tokio::test]
    async fn pruning_removed_repository_preferences_preserves_live_settings_and_revision() {
        let (app, config, _, _) = open_fixture(UnityHubLocation::unavailable(false));
        app.initialize_settings().await.expect("initialize");
        let removed = "00000000-0000-4000-8000-000000000001".to_owned();
        let retained = "00000000-0000-4000-8000-000000000002".to_owned();
        let ids = vec![removed.clone(), retained.clone()];
        let snapshot = app
            .update_settings(
                &AccessContext::local_owner(),
                1,
                ConfigUpdate {
                    packages: Some(ConfigPackageSettingsUpdate {
                        show_prerelease: Some(true),
                        prefer_prerelease: None,
                        hidden_repository_ids: Some(ids.clone()),
                        hidden_repository_packages: Some(
                            ids.into_iter()
                                .map(|repository_id| ConfigRepositoryPackages {
                                    repository_id,
                                    package_ids: vec!["dev.example.package".into()],
                                })
                                .collect(),
                        ),
                        hide_local_user_packages: None,
                    }),
                    ..ConfigUpdate::default()
                },
            )
            .await
            .expect("save preferences");
        app.prune_repository_preferences(|ids| async {
            assert_eq!(
                ids.into_iter().collect::<HashSet<_>>(),
                [removed.clone(), retained.clone()].into()
            );
            Ok([removed].into())
        })
        .await
        .expect("prune preferences");
        let saved = config.load().expect("saved settings");
        assert_eq!(saved.revision, snapshot.revision + 1);
        assert!(saved.settings.packages.show_prerelease);
        assert_eq!(
            saved.settings.packages.hidden_repository_ids,
            std::slice::from_ref(&retained)
        );
        assert_eq!(
            saved.settings.packages.hidden_repository_packages[0].repository_id,
            retained
        );
        assert_eq!(saved.settings.packages.hidden_repository_packages.len(), 1);
        assert_eq!(
            app.candidate_settings().await.expect("in-memory settings"),
            saved
        );
        app.prune_repository_preferences(|_| async { Ok(HashSet::new()) })
            .await
            .expect("prune after already removing stale entries");
        assert_eq!(config.load().expect("settings after second prune"), saved);
    }

    #[tokio::test]
    async fn package_switch_updates_are_atomic_cas_authority_and_omission_preserves_them() {
        let (app, config, _, _) = open_fixture(UnityHubLocation::unavailable(false));
        app.initialize_settings().await.expect("initialize");
        let access = AccessContext::local_owner();
        let patch = |groups| ConfigUpdate {
            packages: Some(ConfigPackageSettingsUpdate {
                hidden_repository_packages: Some(groups),
                hidden_repository_ids: None,
                show_prerelease: None,
                prefer_prerelease: None,
                hide_local_user_packages: None,
            }),
            ..ConfigUpdate::default()
        };
        let group = ConfigRepositoryPackages {
            repository_id: "00000000-0000-4000-8000-000000000001".into(),
            package_ids: vec!["z".into(), "a".into()],
        };
        let saved = app
            .update_settings(&access, 1, patch(vec![group.clone()]))
            .await
            .expect("save");
        assert_eq!(
            saved.settings.packages.hidden_repository_packages[0].package_ids,
            vec!["a", "z"]
        );
        assert_eq!(app.candidate_settings().await, Ok(saved.clone()));
        assert_eq!(
            app.update_settings(&access, 1, patch(vec![])).await,
            Err(OfficialGuiError::RevisionConflict)
        );
        assert_eq!(
            app.update_settings(&access, saved.revision, patch(vec![group.clone(), group]))
                .await,
            Err(OfficialGuiError::InvalidInput)
        );
        assert_eq!(config.snapshot.lock().expect("durable").clone(), saved);
        let locale = app
            .update_settings(&access, saved.revision, locale_update(ConfigLocale::JaJp))
            .await
            .expect("unrelated update");
        assert_eq!(locale.settings.packages, saved.settings.packages);
        let read_only = AccessContext::new(PrincipalId::local_owner(), [Permission::SettingsRead]);
        assert_eq!(
            app.update_settings(&read_only, locale.revision, patch(vec![]))
                .await,
            Err(OfficialGuiError::PermissionDenied)
        );
        let cleared = app
            .update_settings(&access, locale.revision, patch(vec![]))
            .await
            .expect("reenable");
        assert!(
            cleared
                .settings
                .packages
                .hidden_repository_packages
                .is_empty()
        );
    }
    struct TestDirectories;
    impl StorageDirectoryPlatform for TestDirectories {
        fn default_directories(&self) -> Result<StorageDirectories, OfficialGuiError> {
            Ok(StorageDirectories {
                project_directory: "/fixtures/projects".into(),
                backup_directory: "/fixtures/backups".into(),
            })
        }
        fn normalize_directory(&self, path: &str) -> Result<String, OfficialGuiError> {
            if path.starts_with('/') || path.as_bytes().get(1) == Some(&b':') {
                Ok(path.to_owned())
            } else {
                Err(OfficialGuiError::InvalidInput)
            }
        }
    }

    use super::*;

    #[test]
    fn official_contract_does_not_expose_removed_activity_history() {
        let contract: serde_json::Value = serde_json::from_str(include_str!(
            "../../../specs/rpc/m7-official-gui.schema.json"
        ))
        .expect("official GUI contract");
        assert!(
            contract["$defs"]
                .as_object()
                .expect("definitions")
                .keys()
                .all(|key| !key.starts_with("activity"))
        );
        assert!(
            contract["$defs"]["methodName"]["enum"]
                .as_array()
                .expect("methods")
                .iter()
                .all(|method| !method.as_str().expect("method").starts_with("activity."))
        );
    }

    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::{Condvar, Mutex as StdMutex};
    use tokio::sync::Notify;

    #[derive(Default)]
    struct RecordingHubLauncher {
        calls: StdMutex<Vec<String>>,
        failure: StdMutex<Option<UnityHubOpenError>>,
        blocked: StdMutex<bool>,
        release: Condvar,
        entered: Notify,
        panic_after_dispatch: AtomicBool,
    }

    impl UnityHubLauncher for RecordingHubLauncher {
        fn launch(&self, path: &str) -> Result<(), UnityHubOpenError> {
            self.calls
                .lock()
                .expect("launch calls")
                .push(path.to_owned());
            self.entered.notify_one();
            assert!(
                !self.panic_after_dispatch.load(Ordering::SeqCst),
                "unexpected launcher failure"
            );
            let mut blocked = self.blocked.lock().expect("launch gate");
            while *blocked {
                blocked = self.release.wait(blocked).expect("release launch");
            }
            self.failure
                .lock()
                .expect("launch error")
                .clone()
                .map_or(Ok(()), Err)
        }
    }

    struct OpenHubPlatform {
        location: UnityHubLocation,
        inspections: AtomicUsize,
    }

    impl UnityHubPlatform for OpenHubPlatform {
        fn normalize_path(&self, _: &str) -> Result<String, OfficialGuiError> {
            panic!("open must use the Core-inspected target, not normalize the caller's guard")
        }

        fn inspect(&self, _: Option<&str>) -> UnityHubLocation {
            self.inspections.fetch_add(1, Ordering::SeqCst);
            self.location.clone()
        }
    }

    fn open_fixture(
        location: UnityHubLocation,
    ) -> (
        M7OfficialApplication,
        Arc<MemoryConfig>,
        Arc<OpenHubPlatform>,
        Arc<RecordingHubLauncher>,
    ) {
        let config = Arc::new(MemoryConfig::default());
        let platform = Arc::new(OpenHubPlatform {
            location,
            inspections: AtomicUsize::new(0),
        });
        let launcher = Arc::new(RecordingHubLauncher::default());
        let app = M7OfficialApplication::new(
            config.clone(),
            platform.clone(),
            launcher.clone(),
            Arc::new(TestDirectories),
        );
        (app, config, platform, launcher)
    }

    fn no_hub() -> UnityHubLocation {
        UnityHubLocation {
            status: UnityHubStatus::NotFound,
            source: UnityHubSource::None,
            path: None,
            registered_target: None,
            configured_path_status: UnityHubConfiguredPathStatus::Unset,
        }
    }

    fn available_hub(
        source: UnityHubSource,
        configured_path_status: UnityHubConfiguredPathStatus,
    ) -> UnityHubLocation {
        UnityHubLocation {
            status: UnityHubStatus::Available,
            source,
            path: Some("/core/resolved-hub".into()),
            registered_target: None,
            configured_path_status,
        }
    }

    #[tokio::test]
    async fn hub_open_requires_an_authenticated_client_and_both_permissions_before_io() {
        let (app, config, platform, launcher) = open_fixture(no_hub());
        let owner = PrincipalId::local_owner();
        for access in [
            AccessContext::new(owner.clone(), []),
            AccessContext::new(owner.clone(), [Permission::SettingsRead]),
            AccessContext::new(owner, [Permission::UnityHubOpen]),
            AccessContext::new(
                PrincipalId::parse("external:test").expect("principal"),
                [Permission::SettingsRead, Permission::UnityHubOpen],
            ),
        ] {
            assert_eq!(
                app.open_unity_hub(&access, 1, None).await,
                Err(UnityHubOpenError::PermissionDenied)
            );
        }
        assert_eq!(config.loads.load(Ordering::SeqCst), 0);
        assert_eq!(platform.inspections.load(Ordering::SeqCst), 0);
        assert!(launcher.calls.lock().expect("calls").is_empty());
    }

    #[tokio::test]
    async fn hub_open_rejects_bad_request_and_revision_or_path_drift_without_launching() {
        let (app, config, platform, launcher) = open_fixture(available_hub(
            UnityHubSource::Discovered,
            UnityHubConfiguredPathStatus::Unset,
        ));
        let access = AccessContext::local_owner();
        assert_eq!(
            app.open_unity_hub(&access, 0, None).await,
            Err(UnityHubOpenError::InvalidInput)
        );
        for path in [String::new(), "x\nHub".into(), "界".repeat(1366)] {
            assert_eq!(
                app.open_unity_hub(&access, 1, Some(path)).await,
                Err(UnityHubOpenError::InvalidInput)
            );
        }
        assert_eq!(config.loads.load(Ordering::SeqCst), 0);
        assert_eq!(
            app.open_unity_hub(&access, 2, platform.location.target_token())
                .await,
            Err(UnityHubOpenError::RevisionConflict)
        );
        assert_eq!(platform.inspections.load(Ordering::SeqCst), 0);
        assert_eq!(
            app.open_unity_hub(&access, 1, Some(hub_target_token("/client/other-hub")))
                .await,
            Err(UnityHubOpenError::PathChanged)
        );
        assert_eq!(
            app.open_unity_hub(&access, 1, None).await,
            Err(UnityHubOpenError::PathChanged)
        );
        assert!(launcher.calls.lock().expect("calls").is_empty());
        assert_eq!(config.publishes.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn hub_open_accepts_configured_discovered_and_invalid_manual_usable_fallback_targets() {
        for (source, status, configured) in [
            (
                UnityHubSource::Configured,
                UnityHubConfiguredPathStatus::Available,
                Some("/saved/hub"),
            ),
            (
                UnityHubSource::Discovered,
                UnityHubConfiguredPathStatus::Unset,
                None,
            ),
            (
                UnityHubSource::Discovered,
                UnityHubConfiguredPathStatus::Invalid,
                Some("/saved/missing-hub"),
            ),
        ] {
            let (app, config, platform, launcher) = open_fixture(available_hub(source, status));
            config
                .snapshot
                .lock()
                .expect("config")
                .settings
                .unity
                .hub_path = configured.map(str::to_owned);
            let original = config.snapshot.lock().expect("config").clone();
            assert_eq!(
                app.open_unity_hub(
                    &AccessContext::local_owner(),
                    1,
                    platform.location.target_token()
                )
                .await,
                Ok(UnityHubOpenOutcome::LaunchRequested)
            );
            assert_eq!(
                launcher.calls.lock().expect("calls").as_slice(),
                &["/core/resolved-hub".to_owned()]
            );
            assert_eq!(*config.snapshot.lock().expect("config"), original);
            assert_eq!(app.candidate_settings().await, Ok(original));
            assert_eq!(config.publishes.load(Ordering::SeqCst), 0);
        }
    }

    #[tokio::test]
    async fn registered_hub_can_open_without_a_display_path() {
        let mut location = available_hub(
            UnityHubSource::Discovered,
            UnityHubConfiguredPathStatus::Unset,
        );
        location.path = None;
        location.registered_target = Some("system:hub".into());
        let token = location.target_token().expect("target token");
        let (app, _, _, launcher) = open_fixture(location);
        assert_eq!(
            app.open_unity_hub(&AccessContext::local_owner(), 1, Some(token))
                .await,
            Ok(UnityHubOpenOutcome::LaunchRequested)
        );
        assert_eq!(
            launcher.calls.lock().expect("calls").as_slice(),
            &["system:hub"]
        );
    }

    #[tokio::test]
    async fn hub_download_is_only_for_confirmed_automatic_absence() {
        let (app, config, _, launcher) = open_fixture(no_hub());
        assert_eq!(
            app.open_unity_hub(&AccessContext::local_owner(), 1, None)
                .await,
            Ok(UnityHubOpenOutcome::DownloadRequired)
        );
        config
            .snapshot
            .lock()
            .expect("config")
            .settings
            .unity
            .hub_path = Some("/saved/missing-hub".into());
        assert_eq!(
            app.open_unity_hub(&AccessContext::local_owner(), 1, None)
                .await,
            Err(UnityHubOpenError::PathInvalid)
        );
        assert_eq!(
            app.open_unity_hub(
                &AccessContext::local_owner(),
                1,
                Some(hub_target_token("/old/visible-hub"))
            )
            .await,
            Err(UnityHubOpenError::PathChanged)
        );
        assert!(launcher.calls.lock().expect("calls").is_empty());
        let (app, _, _, launcher) = open_fixture(UnityHubLocation::unavailable(false));
        assert_eq!(
            app.open_unity_hub(&AccessContext::local_owner(), 1, None)
                .await,
            Err(UnityHubOpenError::Unavailable)
        );
        assert!(launcher.calls.lock().expect("calls").is_empty());
    }

    #[tokio::test]
    async fn hub_launcher_errors_do_not_mutate_configuration_or_trigger_another_launch() {
        let (app, config, platform, launcher) = open_fixture(available_hub(
            UnityHubSource::Discovered,
            UnityHubConfiguredPathStatus::Unset,
        ));
        let original = config.snapshot.lock().expect("config").clone();
        for error in [
            UnityHubOpenError::Busy,
            UnityHubOpenError::OpenFailed,
            UnityHubOpenError::PathInvalid,
            UnityHubOpenError::Unavailable,
        ] {
            let previous_calls = launcher.calls.lock().expect("calls").len();
            *launcher.failure.lock().expect("failure") = Some(error.clone());
            assert_eq!(
                app.open_unity_hub(
                    &AccessContext::local_owner(),
                    1,
                    platform.location.target_token()
                )
                .await,
                Err(error)
            );
            assert_eq!(
                launcher.calls.lock().expect("calls").len(),
                previous_calls + 1,
                "no implicit retry"
            );
            assert_eq!(*config.snapshot.lock().expect("config"), original);
            assert_eq!(app.candidate_settings().await, Ok(original.clone()));
        }
        assert_eq!(config.publishes.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn unexpected_hub_dispatch_panic_is_internal_without_retry_or_configuration_change() {
        let (app, config, platform, launcher) = open_fixture(available_hub(
            UnityHubSource::Discovered,
            UnityHubConfiguredPathStatus::Unset,
        ));
        let original = config.snapshot.lock().expect("config").clone();
        launcher.panic_after_dispatch.store(true, Ordering::SeqCst);
        assert_eq!(
            app.open_unity_hub(
                &AccessContext::local_owner(),
                1,
                platform.location.target_token()
            )
            .await,
            Err(UnityHubOpenError::Internal)
        );
        assert_eq!(
            launcher.calls.lock().expect("calls").len(),
            1,
            "uncertain dispatch must not be repeated"
        );
        assert_eq!(*config.snapshot.lock().expect("config"), original);
        assert_eq!(app.candidate_settings().await, Ok(original));
        assert_eq!(config.publishes.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn cancelled_hub_open_keeps_settings_coordination_until_process_acknowledgement() {
        let (app, config, platform, launcher) = open_fixture(available_hub(
            UnityHubSource::Discovered,
            UnityHubConfiguredPathStatus::Unset,
        ));
        *launcher.blocked.lock().expect("launch gate") = true;
        let application = app.clone();
        let path = platform.location.target_token();
        let request = tokio::spawn(async move {
            application
                .open_unity_hub(&AccessContext::local_owner(), 1, path)
                .await
        });
        launcher.entered.notified().await;
        request.abort();
        assert!(request.await.expect_err("cancelled request").is_cancelled());
        let reader_app = app.clone();
        let reader = tokio::spawn(async move { reader_app.candidate_settings().await });
        tokio::task::yield_now().await;
        assert!(
            !reader.is_finished(),
            "coordination must remain owned until launch acknowledgement"
        );
        *launcher.blocked.lock().expect("launch gate") = false;
        launcher.release.notify_all();
        let confirmed = tokio::time::timeout(std::time::Duration::from_secs(2), reader)
            .await
            .expect("acknowledged")
            .expect("reader task")
            .expect("cache");
        assert_eq!(confirmed, *config.snapshot.lock().expect("config"));
        assert_eq!(launcher.calls.lock().expect("calls").len(), 1);
        assert_eq!(config.publishes.load(Ordering::SeqCst), 0);
    }

    #[derive(Default)]
    struct FakeHub {
        normalizations: AtomicUsize,
        reject: AtomicBool,
        panic_inspection: AtomicBool,
        inspected: StdMutex<Vec<Option<String>>>,
    }

    impl UnityHubPlatform for FakeHub {
        fn normalize_path(&self, path: &str) -> Result<String, OfficialGuiError> {
            self.normalizations.fetch_add(1, Ordering::SeqCst);
            if self.reject.load(Ordering::SeqCst) {
                Err(OfficialGuiError::InvalidInput)
            } else {
                Ok(format!("{path}.normalized"))
            }
        }

        fn inspect(&self, configured_path: Option<&str>) -> UnityHubLocation {
            assert!(
                !self.panic_inspection.load(Ordering::SeqCst),
                "inspection failure"
            );
            self.inspected
                .lock()
                .expect("inspections")
                .push(configured_path.map(str::to_owned));
            match configured_path {
                Some(path) => UnityHubLocation {
                    status: UnityHubStatus::Available,
                    source: UnityHubSource::Configured,
                    path: Some(path.to_owned()),
                    registered_target: None,
                    configured_path_status: UnityHubConfiguredPathStatus::Available,
                },
                None => UnityHubLocation {
                    status: UnityHubStatus::NotFound,
                    source: UnityHubSource::None,
                    path: None,
                    registered_target: None,
                    configured_path_status: UnityHubConfiguredPathStatus::Unset,
                },
            }
        }
    }

    #[derive(Default)]
    struct MemoryConfig {
        snapshot: StdMutex<ConfigSnapshot>,
        loads: AtomicUsize,
        publishes: AtomicUsize,
        fail_after_publication: AtomicBool,
        blocked: StdMutex<bool>,
        release: Condvar,
        entered: Notify,
    }

    impl ConfigStore for MemoryConfig {
        fn initialize(&self) -> Result<ConfigSnapshot, ConfigStoreError> {
            self.load()
        }
        fn load(&self) -> Result<ConfigSnapshot, ConfigStoreError> {
            self.loads.fetch_add(1, Ordering::SeqCst);
            Ok(self.snapshot.lock().expect("memory config").clone())
        }
        fn publish(&self, snapshot: &ConfigSnapshot) -> Result<(), ConfigStoreError> {
            self.publishes.fetch_add(1, Ordering::SeqCst);
            self.entered.notify_one();
            let mut blocked = self.blocked.lock().expect("publication gate");
            while *blocked {
                blocked = self.release.wait(blocked).expect("release publication");
            }
            *self.snapshot.lock().expect("memory config") = snapshot.clone();
            if self.fail_after_publication.load(Ordering::SeqCst) {
                Err(ConfigStoreError::Unavailable)
            } else {
                Ok(())
            }
        }
    }

    fn locale_update(locale: ConfigLocale) -> ConfigUpdate {
        ConfigUpdate {
            projects: None,
            backups: None,
            integrations: None,
            network_proxy: None,
            update_source: None,
            window: None,
            paths: None,
            appearance: None,
            locale: Some(locale),
            packages: None,
            unity: None,
        }
    }

    #[tokio::test]
    async fn window_preference_uses_settings_authority_cas_and_preserves_other_values() {
        let config = Arc::new(MemoryConfig::default());
        let original = config.snapshot.lock().expect("config").clone();
        assert!(!original.settings.window.remember_state);
        let app = M7OfficialApplication::new(
            config.clone(),
            Arc::new(FakeHub::default()),
            Arc::new(RecordingHubLauncher::default()),
            Arc::new(TestDirectories),
        );
        let window_update = |remember_state| ConfigUpdate {
            projects: None,
            backups: None,
            integrations: None,
            network_proxy: None,
            update_source: None,
            window: Some(ConfigWindowUpdate {
                remember_state: Some(remember_state),
                run_in_background: None,
                fullscreen: None,
            }),
            paths: None,
            unity: None,
            appearance: None,
            locale: None,
            packages: None,
        };
        assert_eq!(
            app.update_settings(
                &AccessContext::new(PrincipalId::local_owner(), [Permission::SettingsRead]),
                1,
                window_update(true),
            )
            .await,
            Err(OfficialGuiError::PermissionDenied)
        );
        assert_eq!(config.loads.load(Ordering::SeqCst), 0);
        let settings_only =
            AccessContext::new(PrincipalId::local_owner(), [Permission::SettingsManage]);
        let saved = app
            .update_settings(&settings_only, 1, window_update(true))
            .await
            .expect("settings.manage is sufficient");
        let mut expected = original;
        expected.revision += 1;
        expected.settings.window.remember_state = true;
        assert_eq!(saved, expected);
        assert_eq!(
            app.update_settings(&settings_only, 1, window_update(false))
                .await,
            Err(OfficialGuiError::RevisionConflict)
        );
        let unrelated = app
            .update_settings(
                &settings_only,
                saved.revision,
                locale_update(ConfigLocale::JaJp),
            )
            .await
            .expect("unrelated update");
        assert!(unrelated.settings.window.remember_state);
        let disabled = app
            .update_settings(&settings_only, unrelated.revision, window_update(false))
            .await
            .expect("false is a nonempty update");
        assert!(!disabled.settings.window.remember_state);
        assert_eq!(disabled.settings.locale, ConfigLocale::JaJp);
        assert_eq!(app.candidate_settings().await, Ok(disabled));
    }

    fn path_update(
        project_directory: ConfigNullableUpdate<String>,
        backup_directory: ConfigNullableUpdate<String>,
    ) -> ConfigUpdate {
        ConfigUpdate {
            projects: None,
            backups: None,
            integrations: None,
            network_proxy: None,
            update_source: None,
            window: None,
            paths: Some(ConfigPathUpdate {
                project_directory,
                backup_directory,
            }),
            appearance: None,
            locale: None,
            packages: None,
            unity: None,
        }
    }

    #[tokio::test]
    async fn config_project_discovery_permissions_and_backup_partial_updates_preserve_authority() {
        let config = Arc::new(MemoryConfig::default());
        let app = M7OfficialApplication::new(
            config.clone(),
            Arc::new(FakeHub::default()),
            Arc::new(RecordingHubLauncher::default()),
            Arc::new(TestDirectories),
        );
        app.initialize_settings()
            .await
            .expect("initialized settings");
        let original = app.candidate_settings().await.expect("defaults");
        assert!(original.settings.projects.auto_discover);
        assert_eq!(original.settings.backups, ConfigBackupSettings::default());
        let settings_only =
            AccessContext::new(PrincipalId::local_owner(), [Permission::SettingsManage]);
        let project_update = |auto_discover| {
            let mut update = locale_update(ConfigLocale::System);
            update.locale = None;
            update.projects = Some(ConfigProjectUpdate { auto_discover });
            update
        };
        assert_eq!(
            app.update_settings(&settings_only, 1, project_update(false))
                .await,
            Err(OfficialGuiError::PermissionDenied)
        );
        assert_eq!(
            app.update_settings(
                &settings_only,
                1,
                path_update(
                    ConfigNullableUpdate::Set("/changed/projects".into()),
                    ConfigNullableUpdate::Unchanged
                )
            )
            .await,
            Err(OfficialGuiError::PermissionDenied)
        );
        assert_eq!(config.publishes.load(Ordering::SeqCst), 0);
        assert_eq!(*config.snapshot.lock().expect("unchanged"), original);
        let disabled = app
            .update_settings(&AccessContext::local_owner(), 1, project_update(false))
            .await
            .expect("owner disables discovery");
        let moved = app
            .update_settings(
                &settings_only,
                disabled.revision,
                path_update(
                    ConfigNullableUpdate::Set("/changed/projects".into()),
                    ConfigNullableUpdate::Unchanged,
                ),
            )
            .await
            .expect("disabled discovery needs no project permission for path");
        let mut update = locale_update(ConfigLocale::System);
        update.locale = None;
        update.backups = Some(ConfigBackupUpdate {
            compression_mode: Some(crate::BackupCompression::Maximum),
            include_vpm_packages: None,
            include_library: Some(true),
        });
        let backups = app
            .update_settings(&settings_only, moved.revision, update)
            .await
            .expect("backup defaults use settings permission");
        assert_eq!(backups.settings.paths, moved.settings.paths);
        assert!(!backups.settings.projects.auto_discover);
        assert_eq!(
            backups.settings.backups,
            ConfigBackupSettings {
                compression_mode: crate::BackupCompression::Maximum,
                include_vpm_packages: true,
                include_library: true,
            }
        );
        let mut empty = locale_update(ConfigLocale::JaJp);
        empty.backups = Some(ConfigBackupUpdate::default());
        assert_eq!(
            app.update_settings(&settings_only, backups.revision, empty)
                .await,
            Err(OfficialGuiError::InvalidInput)
        );
        assert_eq!(
            *config.snapshot.lock().expect("unchanged on mixed invalid"),
            backups
        );
        let mut enable_and_move = path_update(
            ConfigNullableUpdate::Set("/new/projects".into()),
            ConfigNullableUpdate::Unchanged,
        );
        enable_and_move.projects = Some(ConfigProjectUpdate {
            auto_discover: true,
        });
        assert_eq!(
            app.update_settings(&settings_only, backups.revision, enable_and_move.clone())
                .await,
            Err(OfficialGuiError::PermissionDenied)
        );
        let enabled = app
            .update_settings(
                &AccessContext::local_owner(),
                backups.revision,
                enable_and_move,
            )
            .await
            .expect("owner enables and moves atomically");
        assert!(enabled.settings.projects.auto_discover);
        assert_eq!(
            enabled.settings.paths.project_directory.as_deref(),
            Some("/new/projects")
        );
        assert_eq!(enabled.settings.backups, backups.settings.backups);
        let backup_path = app
            .update_settings(
                &settings_only,
                enabled.revision,
                path_update(
                    ConfigNullableUpdate::Unchanged,
                    ConfigNullableUpdate::Set("/changed/backups".into()),
                ),
            )
            .await
            .expect("backup path does not require projects.manage");
        assert_eq!(
            backup_path.settings.paths.project_directory,
            enabled.settings.paths.project_directory
        );
    }

    #[tokio::test]
    async fn project_discovery_fence_serializes_acceptance_with_disabling_and_rejects_old_revision()
    {
        let app = M7OfficialApplication::new(
            Arc::new(MemoryConfig::default()),
            Arc::new(FakeHub::default()),
            Arc::new(RecordingHubLauncher::default()),
            Arc::new(TestDirectories),
        );
        app.initialize_settings()
            .await
            .expect("initialized settings");
        assert!(
            app.project_discovery_fence(0)
                .await
                .expect("check stale")
                .is_none()
        );
        let fence = app
            .project_discovery_fence(1)
            .await
            .expect("current enabled")
            .expect("fence");
        let notify = app.project_discovery_notify();
        let mut update = locale_update(ConfigLocale::System);
        update.locale = None;
        update.projects = Some(ConfigProjectUpdate {
            auto_discover: false,
        });
        let application = app.clone();
        let disabled = tokio::spawn(async move {
            application
                .update_settings(&AccessContext::local_owner(), 1, update)
                .await
        });
        tokio::task::yield_now().await;
        assert!(
            !disabled.is_finished(),
            "settings publication waits for the accepted registry write"
        );
        drop(fence);
        assert!(
            !disabled
                .await
                .expect("settings task")
                .expect("disable")
                .settings
                .projects
                .auto_discover
        );
        notify.notified().await;
        assert!(
            app.project_discovery_fence(1)
                .await
                .expect("old revision")
                .is_none()
        );
        assert!(
            app.project_discovery_fence(2)
                .await
                .expect("disabled")
                .is_none()
        );
    }

    #[derive(Default)]
    struct RefusingDefaultDirectories {
        reads: AtomicUsize,
    }

    impl StorageDirectoryPlatform for RefusingDefaultDirectories {
        fn default_directories(&self) -> Result<StorageDirectories, OfficialGuiError> {
            self.reads.fetch_add(1, Ordering::SeqCst);
            Err(OfficialGuiError::Unavailable)
        }

        fn normalize_directory(&self, path: &str) -> Result<String, OfficialGuiError> {
            TestDirectories.normalize_directory(path)
        }
    }

    #[tokio::test]
    async fn persisted_explicit_directories_bypass_unavailable_defaults_and_clear_fails_before_commit()
     {
        let config = Arc::new(MemoryConfig::default());
        {
            let mut persisted = config.snapshot.lock().expect("persisted settings");
            persisted.settings.paths = ConfigPathSettings {
                project_directory: Some("/selected/projects".into()),
                backup_directory: Some("/selected/backups".into()),
            };
        }
        let directories = Arc::new(RefusingDefaultDirectories::default());
        let app = M7OfficialApplication::new(
            config.clone(),
            Arc::new(FakeHub::default()),
            Arc::new(RecordingHubLauncher::default()),
            directories.clone(),
        );
        app.initialize_settings()
            .await
            .expect("explicit paths initialize without default discovery");
        let initial = app
            .get_settings(&AccessContext::local_owner())
            .await
            .expect("read explicit paths");
        assert_eq!(
            app.observe_storage_directories(&initial)
                .await
                .expect("direct projection"),
            StorageDirectories {
                project_directory: "/selected/projects".into(),
                backup_directory: "/selected/backups".into(),
            }
        );
        let saved = app
            .update_settings(
                &AccessContext::local_owner(),
                1,
                locale_update(ConfigLocale::JaJp),
            )
            .await
            .expect("unrelated update without default discovery");
        assert_eq!(saved.settings.paths, initial.settings.paths);
        assert_eq!(
            app.effective_directories()
                .await
                .expect("effective explicit paths")
                .backup_directory,
            "/selected/backups"
        );
        assert_eq!(directories.reads.load(Ordering::SeqCst), 0);
        let mut clear = path_update(ConfigNullableUpdate::Clear, ConfigNullableUpdate::Unchanged);
        clear.locale = Some(ConfigLocale::ZhCn);
        assert_eq!(
            app.update_settings(&AccessContext::local_owner(), 2, clear)
                .await,
            Err(OfficialGuiError::Unavailable)
        );
        assert_eq!(directories.reads.load(Ordering::SeqCst), 1);
        assert_eq!(config.publishes.load(Ordering::SeqCst), 1);
        assert_eq!(
            *config.snapshot.lock().expect("accepted file unchanged"),
            saved
        );
        assert_eq!(
            app.get_settings(&AccessContext::local_owner()).await,
            Ok(saved.clone())
        );
        assert_eq!(app.candidate_settings().await, Ok(saved));
        assert_eq!(directories.reads.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn setting_both_explicit_directories_repairs_unavailable_defaults_without_resolving_them()
    {
        let config = Arc::new(MemoryConfig::default());
        let directories = Arc::new(RefusingDefaultDirectories::default());
        let app = M7OfficialApplication::new(
            config.clone(),
            Arc::new(FakeHub::default()),
            Arc::new(RecordingHubLauncher::default()),
            directories.clone(),
        );
        assert_eq!(
            app.initialize_settings().await,
            Err(OfficialGuiError::Unavailable)
        );
        assert_eq!(directories.reads.load(Ordering::SeqCst), 1);
        let original = config.snapshot.lock().expect("stored baseline").clone();
        assert_eq!(
            app.update_settings(
                &AccessContext::local_owner(),
                1,
                path_update(
                    ConfigNullableUpdate::Set("/selected/projects".into()),
                    ConfigNullableUpdate::Unchanged
                )
            )
            .await,
            Err(OfficialGuiError::Unavailable)
        );
        assert_eq!(
            *config.snapshot.lock().expect("no partial commit"),
            original
        );
        assert_eq!(config.publishes.load(Ordering::SeqCst), 0);
        assert_eq!(directories.reads.load(Ordering::SeqCst), 2);
        let saved = app
            .update_settings(
                &AccessContext::local_owner(),
                1,
                path_update(
                    ConfigNullableUpdate::Set("/selected/projects".into()),
                    ConfigNullableUpdate::Set("/selected/backups".into()),
                ),
            )
            .await
            .expect("two explicit paths repair missing defaults");
        assert_eq!(saved.revision, 2);
        assert_eq!(config.publishes.load(Ordering::SeqCst), 1);
        app.initialize_settings()
            .await
            .expect("reopen repaired settings");
        assert_eq!(
            app.get_settings(&AccessContext::local_owner()).await,
            Ok(saved)
        );
        assert_eq!(directories.reads.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn storage_directories_preserve_partial_updates_and_clear_to_resolved_defaults() {
        let config = Arc::new(MemoryConfig::default());
        let app = M7OfficialApplication::new(
            config.clone(),
            Arc::new(FakeHub::default()),
            Arc::new(RecordingHubLauncher::default()),
            Arc::new(TestDirectories),
        );
        app.initialize_settings().await.expect("initialize");
        assert_eq!(
            app.effective_directories()
                .await
                .expect("default locations"),
            StorageDirectories {
                project_directory: "/fixtures/projects".into(),
                backup_directory: "/fixtures/backups".into()
            }
        );
        let saved = app
            .update_settings(
                &AccessContext::local_owner(),
                1,
                path_update(
                    ConfigNullableUpdate::Set("/selected/projects".into()),
                    ConfigNullableUpdate::Set("/selected/backups".into()),
                ),
            )
            .await
            .expect("save directories");
        assert_eq!(saved.revision, 2);
        let changed = app
            .update_settings(
                &AccessContext::local_owner(),
                2,
                path_update(
                    ConfigNullableUpdate::Set("/other/projects".into()),
                    ConfigNullableUpdate::Unchanged,
                ),
            )
            .await
            .expect("change one location");
        assert_eq!(
            changed.settings.paths.backup_directory.as_deref(),
            Some("/selected/backups")
        );
        assert_eq!(
            app.observe_storage_directories(&saved)
                .await
                .expect("accepted snapshot remains exact")
                .project_directory,
            "/selected/projects"
        );
        let cleared = app
            .update_settings(
                &AccessContext::local_owner(),
                3,
                path_update(ConfigNullableUpdate::Clear, ConfigNullableUpdate::Clear),
            )
            .await
            .expect("restore system defaults");
        assert_eq!(cleared.settings.paths, ConfigPathSettings::default());
        assert_eq!(
            app.effective_directories()
                .await
                .expect("effective defaults")
                .backup_directory,
            "/fixtures/backups"
        );
    }

    #[tokio::test]
    async fn invalid_directory_or_empty_paths_rejects_the_entire_update() {
        let config = Arc::new(MemoryConfig::default());
        let app = M7OfficialApplication::new(
            config.clone(),
            Arc::new(FakeHub::default()),
            Arc::new(RecordingHubLauncher::default()),
            Arc::new(TestDirectories),
        );
        app.initialize_settings().await.expect("initialize");
        let original = config.snapshot.lock().expect("config").clone();
        for invalid in [
            String::new(),
            "relative/path".into(),
            "/bad\0path".into(),
            format!("/{}", "界".repeat(1366)),
        ] {
            let mut update = path_update(
                ConfigNullableUpdate::Set("/valid/projects".into()),
                ConfigNullableUpdate::Set(invalid),
            );
            update.locale = Some(ConfigLocale::JaJp);
            assert_eq!(
                app.update_settings(&AccessContext::local_owner(), 1, update)
                    .await,
                Err(OfficialGuiError::InvalidInput)
            );
            assert_eq!(*config.snapshot.lock().expect("unchanged"), original);
        }
        let mut empty = path_update(
            ConfigNullableUpdate::Unchanged,
            ConfigNullableUpdate::Unchanged,
        );
        empty.locale = Some(ConfigLocale::EnUs);
        assert_eq!(
            app.update_settings(&AccessContext::local_owner(), 1, empty)
                .await,
            Err(OfficialGuiError::InvalidInput)
        );
        assert_eq!(config.publishes.load(Ordering::SeqCst), 0);
        let valid = path_update(
            ConfigNullableUpdate::Set("/selected/projects".into()),
            ConfigNullableUpdate::Unchanged,
        );
        assert_eq!(
            app.update_settings(
                &AccessContext::new(PrincipalId::local_owner(), []),
                1,
                valid.clone()
            )
            .await,
            Err(OfficialGuiError::PermissionDenied)
        );
        assert_eq!(
            app.update_settings(&AccessContext::local_owner(), 2, valid)
                .await,
            Err(OfficialGuiError::RevisionConflict)
        );
    }

    fn hub_update(hub_path: ConfigNullableUpdate<String>) -> ConfigUpdate {
        ConfigUpdate {
            projects: None,
            backups: None,
            integrations: None,
            network_proxy: None,
            update_source: None,
            window: None,
            paths: None,
            appearance: None,
            locale: None,
            packages: None,
            unity: Some(ConfigUnityUpdate {
                hub_path,
                default_launch_arguments: ConfigNullableUpdate::Unchanged,
            }),
        }
    }

    fn arguments_update(arguments: ConfigNullableUpdate<Vec<String>>) -> ConfigUpdate {
        let mut update = hub_update(ConfigNullableUpdate::Unchanged);
        update
            .unity
            .as_mut()
            .expect("unity")
            .default_launch_arguments = arguments;
        update
    }

    #[tokio::test]
    async fn default_arguments_require_unity_manage_without_changing_hub_authority() {
        let config = Arc::new(MemoryConfig::default());
        let app = M7OfficialApplication::new(
            config.clone(),
            Arc::new(FakeHub::default()),
            Arc::new(RecordingHubLauncher::default()),
            Arc::new(TestDirectories),
        );
        let settings_only =
            AccessContext::new(PrincipalId::local_owner(), [Permission::SettingsManage]);
        for arguments in [
            ConfigNullableUpdate::Set(Vec::new()),
            ConfigNullableUpdate::Clear,
        ] {
            let mut update = arguments_update(arguments);
            update.locale = Some(ConfigLocale::JaJp);
            assert_eq!(
                app.update_settings(&settings_only, 1, update).await,
                Err(OfficialGuiError::PermissionDenied)
            );
        }
        assert_eq!(config.loads.load(Ordering::SeqCst), 0);
        assert_eq!(config.publishes.load(Ordering::SeqCst), 0);
        let hub = app
            .update_settings(
                &settings_only,
                1,
                hub_update(ConfigNullableUpdate::Set("/fixture/hub".into())),
            )
            .await
            .expect("Hub selection keeps settings.manage authority");
        assert_eq!(hub.settings.unity.default_launch_arguments, None);
        let unity_only = AccessContext::new(PrincipalId::local_owner(), [Permission::UnityManage]);
        assert_eq!(
            app.update_settings(
                &unity_only,
                hub.revision,
                arguments_update(ConfigNullableUpdate::Set(Vec::new())),
            )
            .await,
            Err(OfficialGuiError::PermissionDenied)
        );
    }

    #[tokio::test]
    async fn default_arguments_preserve_literal_values_empty_clear_and_unrelated_updates() {
        let config = Arc::new(MemoryConfig::default());
        let app = M7OfficialApplication::new(
            config.clone(),
            Arc::new(FakeHub::default()),
            Arc::new(RecordingHubLauncher::default()),
            Arc::new(TestDirectories),
        );
        let arguments = vec![
            "-logFile".into(),
            r#"C:\用户 Data\Unity\a "quoted".log"#.into(),
        ];
        let saved = app
            .update_settings(
                &AccessContext::local_owner(),
                1,
                arguments_update(ConfigNullableUpdate::Set(arguments.clone())),
            )
            .await
            .expect("literal argv");
        assert_eq!(
            saved.settings.unity.default_launch_arguments,
            Some(arguments)
        );
        let unrelated = app
            .update_settings(
                &AccessContext::local_owner(),
                saved.revision,
                locale_update(ConfigLocale::JaJp),
            )
            .await
            .expect("missing field stays unchanged");
        assert_eq!(unrelated.settings.unity, saved.settings.unity);
        let empty = app
            .update_settings(
                &AccessContext::local_owner(),
                unrelated.revision,
                arguments_update(ConfigNullableUpdate::Set(Vec::new())),
            )
            .await
            .expect("explicit empty override");
        assert_eq!(
            empty.settings.unity.default_launch_arguments,
            Some(Vec::new())
        );
        let cleared = app
            .update_settings(
                &AccessContext::local_owner(),
                empty.revision,
                arguments_update(ConfigNullableUpdate::Clear),
            )
            .await
            .expect("clear to built-in defaults");
        assert_eq!(cleared.settings.unity.default_launch_arguments, None);
        assert_eq!(app.candidate_settings().await, Ok(cleared));
    }

    #[tokio::test]
    async fn invalid_default_arguments_reject_mixed_updates_atomically() {
        let config = Arc::new(MemoryConfig::default());
        let original = config.snapshot.lock().expect("config").clone();
        let app = M7OfficialApplication::new(
            config.clone(),
            Arc::new(FakeHub::default()),
            Arc::new(RecordingHubLauncher::default()),
            Arc::new(TestDirectories),
        );
        for arguments in [
            vec!["a\0b".into()],
            vec!["a".repeat(4097)],
            vec!["arg".into(); 65],
            vec!["-projectPath".into(), "/other/project".into()],
            vec!["-createProject=/other/project".into()],
            vec!["-OPENFILE".into(), "/other/project/file.unity".into()],
        ] {
            let mut update = arguments_update(ConfigNullableUpdate::Set(arguments));
            update.locale = Some(ConfigLocale::JaJp);
            assert_eq!(
                app.update_settings(&AccessContext::local_owner(), 1, update)
                    .await,
                Err(OfficialGuiError::InvalidInput)
            );
            assert_eq!(*config.snapshot.lock().expect("config"), original);
        }
        assert_eq!(config.publishes.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn hub_permissions_cas_and_empty_container_reject_before_inspection() {
        let config = Arc::new(MemoryConfig::default());
        let hub = Arc::new(FakeHub::default());
        let app = M7OfficialApplication::new(
            config.clone(),
            hub.clone(),
            Arc::new(RecordingHubLauncher::default()),
            Arc::new(TestDirectories),
        );
        let update = hub_update(ConfigNullableUpdate::Set("/fixture/hub".into()));
        assert_eq!(
            app.update_settings(
                &AccessContext::new(PrincipalId::local_owner(), []),
                1,
                update.clone()
            )
            .await,
            Err(OfficialGuiError::PermissionDenied)
        );
        assert_eq!(config.loads.load(Ordering::SeqCst), 0);
        let mut empty = hub_update(ConfigNullableUpdate::Unchanged);
        empty.locale = Some(ConfigLocale::JaJp);
        assert_eq!(
            app.update_settings(&AccessContext::local_owner(), 1, empty)
                .await,
            Err(OfficialGuiError::InvalidInput)
        );
        assert_eq!(config.loads.load(Ordering::SeqCst), 0);
        assert_eq!(
            app.update_settings(&AccessContext::local_owner(), 2, update)
                .await,
            Err(OfficialGuiError::RevisionConflict)
        );
        assert_eq!(hub.normalizations.load(Ordering::SeqCst), 0);
        assert!(hub.inspected.lock().expect("inspections").is_empty());
        assert_eq!(config.publishes.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn invalid_hub_selection_rejects_mixed_update_atomically() {
        let config = Arc::new(MemoryConfig::default());
        let original = config.snapshot.lock().expect("config").clone();
        let hub = Arc::new(FakeHub::default());
        hub.reject.store(true, Ordering::SeqCst);
        let app = M7OfficialApplication::new(
            config.clone(),
            hub.clone(),
            Arc::new(RecordingHubLauncher::default()),
            Arc::new(TestDirectories),
        );
        let mut update = hub_update(ConfigNullableUpdate::Set("/fixture/missing".into()));
        update.locale = Some(ConfigLocale::JaJp);
        assert_eq!(
            app.update_settings(&AccessContext::local_owner(), 1, update)
                .await,
            Err(OfficialGuiError::InvalidInput)
        );
        assert_eq!(*config.snapshot.lock().expect("config"), original);
        assert_eq!(config.publishes.load(Ordering::SeqCst), 0);
        assert_eq!(hub.normalizations.load(Ordering::SeqCst), 1);
        for path in [String::new(), "a\0b".into(), "界".repeat(1366)] {
            assert_eq!(
                app.update_settings(
                    &AccessContext::local_owner(),
                    1,
                    hub_update(ConfigNullableUpdate::Set(path))
                )
                .await,
                Err(OfficialGuiError::InvalidInput)
            );
        }
        assert_eq!(
            hub.normalizations.load(Ordering::SeqCst),
            1,
            "invalid text never reaches filesystem port"
        );
    }

    #[tokio::test]
    async fn hub_save_normalizes_and_unrelated_updates_never_revalidate_removed_executable() {
        let config = Arc::new(MemoryConfig::default());
        let hub = Arc::new(FakeHub::default());
        let app = M7OfficialApplication::new(
            config.clone(),
            hub.clone(),
            Arc::new(RecordingHubLauncher::default()),
            Arc::new(TestDirectories),
        );
        let first = app
            .update_settings(
                &AccessContext::local_owner(),
                1,
                hub_update(ConfigNullableUpdate::Set("/fixture/hub".into())),
            )
            .await
            .expect("save");
        assert_eq!(
            first.settings.unity.hub_path.as_deref(),
            Some("/fixture/hub.normalized")
        );
        hub.reject.store(true, Ordering::SeqCst);
        let second = app
            .update_settings(
                &AccessContext::local_owner(),
                2,
                locale_update(ConfigLocale::JaJp),
            )
            .await
            .expect("unrelated save");
        assert_eq!(second.settings.unity, first.settings.unity);
        let cleared = app
            .update_settings(
                &AccessContext::local_owner(),
                3,
                hub_update(ConfigNullableUpdate::Clear),
            )
            .await
            .expect("clear");
        assert_eq!(cleared.revision, 4);
        assert_eq!(cleared.settings.unity.hub_path, None);
        assert_eq!(cleared.settings.locale, ConfigLocale::JaJp);
        assert_eq!(hub.normalizations.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn hub_evidence_uses_exact_response_snapshot_without_storage_or_authority_changes() {
        let config = Arc::new(MemoryConfig::default());
        let hub = Arc::new(FakeHub::default());
        let app = M7OfficialApplication::new(
            config.clone(),
            hub.clone(),
            Arc::new(RecordingHubLauncher::default()),
            Arc::new(TestDirectories),
        );
        let accepted = app
            .update_settings(
                &AccessContext::local_owner(),
                1,
                hub_update(ConfigNullableUpdate::Set("/fixture/old".into())),
            )
            .await
            .expect("first save");
        let current = app
            .update_settings(
                &AccessContext::local_owner(),
                2,
                hub_update(ConfigNullableUpdate::Clear),
            )
            .await
            .expect("second save");
        let loads = config.loads.load(Ordering::SeqCst);
        let publishes = config.publishes.load(Ordering::SeqCst);
        let evidence = app.observe_unity_hub(&accepted).await;
        assert_eq!(evidence.path, accepted.settings.unity.hub_path);
        assert_eq!(
            hub.inspected.lock().expect("inspections").as_slice(),
            std::slice::from_ref(&accepted.settings.unity.hub_path)
        );
        assert_eq!(config.loads.load(Ordering::SeqCst), loads);
        assert_eq!(config.publishes.load(Ordering::SeqCst), publishes);
        assert_eq!(app.candidate_settings().await, Ok(current));
    }

    #[tokio::test]
    async fn hub_inspector_failure_after_commit_returns_unavailable_evidence_only() {
        let config = Arc::new(MemoryConfig::default());
        let hub = Arc::new(FakeHub::default());
        let app = M7OfficialApplication::new(
            config.clone(),
            hub.clone(),
            Arc::new(RecordingHubLauncher::default()),
            Arc::new(TestDirectories),
        );
        let accepted = app
            .update_settings(
                &AccessContext::local_owner(),
                1,
                hub_update(ConfigNullableUpdate::Set("/fixture/hub".into())),
            )
            .await
            .expect("committed");
        hub.panic_inspection.store(true, Ordering::SeqCst);
        assert_eq!(
            app.observe_unity_hub(&accepted).await,
            UnityHubLocation::unavailable(true)
        );
        assert_eq!(config.publishes.load(Ordering::SeqCst), 1);
        assert_eq!(app.candidate_settings().await, Ok(accepted));
    }

    #[tokio::test]
    async fn settings_permissions_and_empty_updates_are_checked_before_storage() {
        let config = Arc::new(MemoryConfig::default());
        let app = M7OfficialApplication::new(
            config.clone(),
            Arc::new(FakeHub::default()),
            Arc::new(RecordingHubLauncher::default()),
            Arc::new(TestDirectories),
        );
        let denied = AccessContext::new(PrincipalId::local_owner(), []);
        assert_eq!(
            app.get_settings(&denied).await,
            Err(OfficialGuiError::PermissionDenied)
        );
        assert_eq!(
            app.update_settings(&denied, 1, locale_update(ConfigLocale::JaJp))
                .await,
            Err(OfficialGuiError::PermissionDenied)
        );
        assert_eq!(
            app.update_settings(
                &AccessContext::local_owner(),
                0,
                locale_update(ConfigLocale::JaJp)
            )
            .await,
            Err(OfficialGuiError::InvalidInput)
        );
        assert_eq!(
            app.update_settings(
                &AccessContext::local_owner(),
                1,
                ConfigUpdate {
                    projects: None,
                    backups: None,
                    integrations: None,
                    network_proxy: None,
                    update_source: None,
                    window: None,
                    paths: None,
                    appearance: None,
                    locale: None,
                    packages: None,
                    unity: None,
                }
            )
            .await,
            Err(OfficialGuiError::InvalidInput)
        );
        assert_eq!(config.loads.load(Ordering::SeqCst), 0);
        assert_eq!(config.publishes.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn competing_cas_updates_publish_once_and_preserve_unrelated_settings() {
        let config = Arc::new(MemoryConfig::default());
        let original = config.snapshot.lock().expect("memory config").clone();
        let app = M7OfficialApplication::new(
            config.clone(),
            Arc::new(FakeHub::default()),
            Arc::new(RecordingHubLauncher::default()),
            Arc::new(TestDirectories),
        );
        let access = AccessContext::local_owner();
        let (first, second) = tokio::join!(
            app.update_settings(&access, 1, locale_update(ConfigLocale::JaJp)),
            app.update_settings(&access, 1, locale_update(ConfigLocale::ZhCn))
        );
        let accepted = match (first, second) {
            (Ok(value), Err(error)) | (Err(error), Ok(value))
                if error.kind() == OfficialGuiErrorKind::RevisionConflict =>
            {
                value
            }
            outcomes => panic!("expected one accepted CAS: {outcomes:?}"),
        };
        assert_eq!(accepted.revision, 2);
        assert_eq!(accepted.settings.appearance, original.settings.appearance);
        assert_eq!(accepted.settings.packages, original.settings.packages);
        assert_eq!(config.publishes.load(Ordering::SeqCst), 1);
        // A rejected CAS invalidates old candidate authority until a confirmed read.
        assert_eq!(
            app.candidate_settings().await,
            Err(OfficialGuiError::Unavailable)
        );
        assert_eq!(app.get_settings(&access).await, Ok(accepted.clone()));
        assert_eq!(app.candidate_settings().await, Ok(accepted));
    }

    #[tokio::test]
    async fn invalid_values_and_revision_overflow_never_publish() {
        let config = Arc::new(MemoryConfig::default());
        let original = config.snapshot.lock().expect("memory config").clone();
        let app = M7OfficialApplication::new(
            config.clone(),
            Arc::new(FakeHub::default()),
            Arc::new(RecordingHubLauncher::default()),
            Arc::new(TestDirectories),
        );
        let bad = ConfigUpdate {
            projects: None,
            backups: None,
            integrations: None,
            network_proxy: None,
            update_source: None,
            window: None,
            paths: None,
            appearance: Some(ConfigAppearanceUpdate {
                mode: Some(ConfigAppearanceMode::Dark),
                source_color: ConfigNullableUpdate::Set("#bad".into()),
                scheme: None,
                motion: None,
            }),
            locale: None,
            packages: None,
            unity: None,
        };
        assert_eq!(
            app.update_settings(&AccessContext::local_owner(), 1, bad)
                .await,
            Err(OfficialGuiError::InvalidInput)
        );
        assert_eq!(*config.snapshot.lock().expect("memory config"), original);
        config.snapshot.lock().expect("memory config").revision = u64::MAX;
        assert_eq!(
            app.update_settings(
                &AccessContext::local_owner(),
                u64::MAX,
                locale_update(ConfigLocale::JaJp)
            )
            .await,
            Err(OfficialGuiError::Corrupt)
        );
        assert_eq!(config.publishes.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn uncertain_publication_invalidates_cache_until_read_confirms_actual_authority() {
        let config = Arc::new(MemoryConfig::default());
        let app = M7OfficialApplication::new(
            config.clone(),
            Arc::new(FakeHub::default()),
            Arc::new(RecordingHubLauncher::default()),
            Arc::new(TestDirectories),
        );
        app.initialize_settings()
            .await
            .expect("initialize authority");
        config.fail_after_publication.store(true, Ordering::SeqCst);
        assert_eq!(
            app.update_settings(
                &AccessContext::local_owner(),
                1,
                locale_update(ConfigLocale::JaJp)
            )
            .await,
            Err(OfficialGuiError::Unavailable)
        );
        assert_eq!(
            app.candidate_settings().await,
            Err(OfficialGuiError::Unavailable)
        );
        let confirmed = app
            .get_settings(&AccessContext::local_owner())
            .await
            .expect("confirm outcome");
        assert_eq!(confirmed.revision, 2);
        assert_eq!(confirmed.settings.locale, ConfigLocale::JaJp);
        let loads = config.loads.load(Ordering::SeqCst);
        assert_eq!(app.candidate_settings().await, Ok(confirmed));
        assert_eq!(
            config.loads.load(Ordering::SeqCst),
            loads,
            "candidate reads never invoke storage"
        );
    }

    #[tokio::test]
    async fn cancelling_caller_keeps_owned_lock_until_publication_and_cache_finish() {
        let config = Arc::new(MemoryConfig::default());
        *config.blocked.lock().expect("publication gate") = true;
        let app = M7OfficialApplication::new(
            config.clone(),
            Arc::new(FakeHub::default()),
            Arc::new(RecordingHubLauncher::default()),
            Arc::new(TestDirectories),
        );
        app.initialize_settings()
            .await
            .expect("initialize authority");
        let writer = app.clone();
        let task = tokio::spawn(async move {
            writer
                .update_settings(
                    &AccessContext::local_owner(),
                    1,
                    locale_update(ConfigLocale::JaJp),
                )
                .await
        });
        config.entered.notified().await;
        task.abort();
        assert!(task.await.expect_err("caller cancelled").is_cancelled());
        let reader = app.clone();
        let read = tokio::spawn(async move { reader.candidate_settings().await });
        tokio::task::yield_now().await;
        assert!(
            !read.is_finished(),
            "owned publication lock must outlive caller"
        );
        *config.blocked.lock().expect("publication gate") = false;
        config.release.notify_all();
        let confirmed = tokio::time::timeout(std::time::Duration::from_secs(2), read)
            .await
            .expect("publication finishes")
            .expect("reader task")
            .expect("confirmed cached authority");
        assert_eq!(confirmed.revision, 2);
        assert_eq!(confirmed.settings.locale, ConfigLocale::JaJp);
        assert_eq!(
            config.loads.load(Ordering::SeqCst),
            2,
            "candidate read does not reload storage"
        );
        assert_eq!(*config.snapshot.lock().expect("memory config"), confirmed);
    }

    #[tokio::test]
    async fn fullscreen_preference_uses_the_same_cas_and_preserves_omitted_window_fields() {
        let config = Arc::new(MemoryConfig::default());
        let app = M7OfficialApplication::new(
            config.clone(),
            Arc::new(FakeHub::default()),
            Arc::new(RecordingHubLauncher::default()),
            Arc::new(TestDirectories),
        );
        let access = AccessContext::new(PrincipalId::local_owner(), [Permission::SettingsManage]);
        let update = |window| ConfigUpdate {
            projects: None,
            backups: None,
            integrations: None,
            network_proxy: None,
            update_source: None,
            window: Some(window),
            paths: None,
            unity: None,
            appearance: None,
            locale: None,
            packages: None,
        };
        let saved = app
            .update_settings(
                &access,
                1,
                update(ConfigWindowUpdate {
                    run_in_background: None,
                    fullscreen: Some(true),
                    remember_state: None,
                }),
            )
            .await
            .expect("fullscreen setting");
        assert!(saved.settings.window.fullscreen);
        assert!(!saved.settings.window.remember_state);
        assert_eq!(saved.revision, 2);
        let remembered = app
            .update_settings(
                &access,
                saved.revision,
                update(ConfigWindowUpdate {
                    run_in_background: None,
                    fullscreen: None,
                    remember_state: Some(true),
                }),
            )
            .await
            .expect("remember only");
        assert!(remembered.settings.window.fullscreen);
        assert!(remembered.settings.window.remember_state);
        assert_eq!(
            app.update_settings(
                &access,
                1,
                update(ConfigWindowUpdate {
                    run_in_background: None,
                    fullscreen: Some(false),
                    remember_state: None
                })
            )
            .await,
            Err(OfficialGuiError::RevisionConflict)
        );
        let mut empty = update(ConfigWindowUpdate::default());
        empty.locale = Some(ConfigLocale::JaJp);
        assert_eq!(
            app.update_settings(&access, remembered.revision, empty)
                .await,
            Err(OfficialGuiError::InvalidInput)
        );
        assert_eq!(
            config.snapshot.lock().expect("accepted config").clone(),
            remembered
        );
        let disabled = app
            .update_settings(
                &access,
                remembered.revision,
                update(ConfigWindowUpdate {
                    run_in_background: None,
                    fullscreen: Some(false),
                    remember_state: None,
                }),
            )
            .await
            .expect("fullscreen off");
        assert!(!disabled.settings.window.fullscreen);
        assert!(disabled.settings.window.remember_state);
    }
}
