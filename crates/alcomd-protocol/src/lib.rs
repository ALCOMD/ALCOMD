//! Public ALCOMD RPC v1 data-transfer objects and framing contract.
//!
//! The protocol is JSON-RPC-inspired, but it is not JSON-RPC 2.0 compatible.
//! Internal domain and application types must not leak into this crate.

use std::collections::HashSet;
use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// Internal runtime metadata generated from the repository's public contracts.
#[doc(hidden)]
pub mod embedded {
    include!(concat!(env!("OUT_DIR"), "/contracts.rs"));
}

mod client_registry;
mod events;
mod extension_pages;
mod m7_candidates;
pub use client_registry::*;
mod desktop;
pub use desktop::*;
mod m8_packages;
mod m8_project_assets;
mod m8_runtime;
mod m8_tools;
mod m8_transport;
mod native_wire;
mod operation_logs;
mod project_create;
mod repository_list;

pub use events::*;
pub use extension_pages::*;
pub use m7_candidates::*;
mod m8_workflows;
pub use m8_packages::*;
pub use m8_project_assets::*;
pub use m8_runtime::*;
pub use m8_tools::*;
pub use m8_transport::*;
pub use m8_workflows::*;
pub use native_wire::*;
pub use operation_logs::*;
pub use project_create::*;
pub use repository_list::*;

pub const METHOD_PACKAGES_QUERY_PROJECT_CANDIDATES: &str = "packages.queryProjectCandidates";
pub const CAPABILITY_PACKAGES_CANDIDATES_V1: &str = "packages.candidates.v1";

/// Current ALCOMD RPC major version.
pub const RPC_VERSION: u32 = 1;

/// Stable product family.
pub const PRODUCT_FAMILY: &str = "ALCOMD";

/// Stable technical root name.
pub const TECHNICAL_NAME: &str = "alcomd";

/// Maximum UTF-8 JSON payload size for one frame.
pub const MAX_FRAME_PAYLOAD_BYTES: usize = 4 * 1024 * 1024;

/// Maximum encoded data size in a successful MCP tool response.
pub const MAX_MCP_TOOL_DATA_BYTES: usize = 3 * 1024 * 1024;

/// Maximum request ID length in UTF-8 bytes.
pub const MAX_REQUEST_ID_BYTES: usize = 64;

/// Maximum method length in ASCII bytes.
pub const MAX_METHOD_BYTES: usize = 128;

/// Maximum capability count in one hello message.
pub const MAX_CAPABILITIES: usize = 64;

/// Maximum capability length in ASCII bytes.
pub const MAX_CAPABILITY_BYTES: usize = 128;

/// Maximum idempotency-key length in UTF-8 bytes.
pub const MAX_IDEMPOTENCY_KEY_BYTES: usize = 128;

/// Default page size for M2 list methods.
pub const DEFAULT_PAGE_LIMIT: u32 = 100;

/// Maximum page size for M2 list methods.
pub const MAX_PAGE_LIMIT: u32 = 1_000;

/// Maximum public integer representable by SQLite's signed integer storage.
pub const MAX_SQLITE_PUBLIC_INTEGER: u64 = i64::MAX as u64;

/// `system.hello` method name.
pub const METHOD_SYSTEM_HELLO: &str = "system.hello";

/// `system.status` method name.
pub const METHOD_SYSTEM_STATUS: &str = "system.status";

/// `state.check` method name.
pub const METHOD_STATE_CHECK: &str = "state.check";

/// `operations.get` method name.
pub const METHOD_OPERATIONS_GET: &str = "operations.get";

/// `operations.list` method name.
pub const METHOD_OPERATIONS_LIST: &str = "operations.list";

/// `operations.cancel` method name.
pub const METHOD_OPERATIONS_CANCEL: &str = "operations.cancel";

/// `events.list` method name.
pub const METHOD_EVENTS_LIST: &str = "events.list";
pub const METHOD_PROJECTS_LIST: &str = "projects.list";
pub const METHOD_PROJECTS_GET: &str = "projects.get";
pub const METHOD_PROJECTS_REGISTER: &str = "projects.register";
pub const METHOD_PROJECTS_REFRESH_ALL: &str = "projects.refreshAll";
pub const METHOD_PROJECTS_INITIALIZE_VPM: &str = "projects.initializeVpm";
pub const METHOD_PROJECTS_SET_FAVORITE: &str = "projects.setFavorite";
pub const METHOD_PROJECTS_UNREGISTER: &str = "projects.unregister";
pub const METHOD_REPOSITORIES_INSPECT: &str = "repositories.inspect";
pub const METHOD_REPOSITORIES_LIST: &str = "repositories.list";
pub const METHOD_REPOSITORIES_GET: &str = "repositories.get";
pub const METHOD_REPOSITORIES_LIST_PACKAGES: &str = "repositories.listPackages";
pub const METHOD_REPOSITORIES_REGISTER: &str = "repositories.register";
pub const METHOD_REPOSITORIES_REFRESH: &str = "repositories.refresh";
pub const METHOD_REPOSITORIES_REFRESH_ALL: &str = "repositories.refreshAll";
pub const METHOD_REPOSITORIES_UNREGISTER: &str = "repositories.unregister";
pub const METHOD_REPOSITORIES_SET_CREDENTIALS: &str = "repositories.setCredentials";
pub const METHOD_REPOSITORIES_MOVE: &str = "repositories.move";
pub const METHOD_REPOSITORIES_SET_DISPLAY_NAME: &str = "repositories.setDisplayName";
pub const METHOD_PACKAGES_PLAN_INSTALL: &str = "packages.planInstall";
pub const METHOD_PACKAGES_PLAN_REMOVE: &str = "packages.planRemove";
pub const METHOD_PACKAGES_PLAN_UPGRADE: &str = "packages.planUpgrade";
pub const METHOD_PACKAGES_PLAN_DOWNGRADE: &str = "packages.planDowngrade";
pub const METHOD_PACKAGES_PLAN_RESOLVE: &str = "packages.planResolve";
pub const METHOD_PACKAGES_PLAN_REINSTALL: &str = "packages.planReinstall";
pub const METHOD_PACKAGES_PLAN_BULK: &str = "packages.planBulk";
pub const METHOD_PACKAGES_APPLY_PLAN: &str = "packages.applyPlan";
pub const METHOD_PACKAGES_USER_PACKAGES_LIST: &str = "packages.userPackages.list";
pub const METHOD_PACKAGES_USER_PACKAGES_GET: &str = "packages.userPackages.get";
pub const METHOD_PACKAGES_USER_PACKAGES_REGISTER: &str = "packages.userPackages.register";
pub const METHOD_PACKAGES_USER_PACKAGES_REFRESH: &str = "packages.userPackages.refresh";
pub const METHOD_PACKAGES_USER_PACKAGES_UNREGISTER: &str = "packages.userPackages.unregister";
pub const METHOD_UNITY_INSTALLATIONS_LIST: &str = "unity.installations.list";
pub const METHOD_UNITY_INSTALLATIONS_GET: &str = "unity.installations.get";
pub const METHOD_UNITY_INSTALLATIONS_REGISTER: &str = "unity.installations.register";
pub const METHOD_UNITY_INSTALLATIONS_REMOVE: &str = "unity.installations.remove";
pub const METHOD_UNITY_INSTALLATIONS_REFRESH: &str = "unity.installations.refresh";
pub const METHOD_UNITY_PROJECT_LAUNCH_CONFIG_GET: &str = "unity.projectLaunchConfig.get";
pub const METHOD_UNITY_PROJECT_LAUNCH_CONFIG_SET: &str = "unity.projectLaunchConfig.set";
pub const METHOD_UNITY_PROJECT_LAUNCH_CONFIG_CLEAR: &str = "unity.projectLaunchConfig.clear";
pub const METHOD_UNITY_GET_WRITER_STATE: &str = "unity.getWriterState";
pub const METHOD_UNITY_GET_LAUNCH_OPTIONS: &str = "unity.getLaunchOptions";
pub const METHOD_UNITY_LAUNCH: &str = "unity.launch";
pub const METHOD_PROJECTS_CREATE: &str = "projects.create";
pub const METHOD_PROJECT_TEMPLATES_LIST: &str = "projectTemplates.list";
pub const METHOD_PROJECT_TEMPLATES_SAVE: &str = "projectTemplates.save";
pub const METHOD_PROJECT_TEMPLATES_EXPORT: &str = "projectTemplates.export";
pub const METHOD_PRODUCT_UPDATE_CANCEL: &str = "productUpdate.cancel";
pub const METHOD_PRODUCT_UPDATE_CHECK: &str = "productUpdate.check";
pub const METHOD_PRODUCT_UPDATE_DOWNLOAD: &str = "productUpdate.download";
pub const METHOD_PRODUCT_UPDATE_INSTALL: &str = "productUpdate.install";
pub const METHOD_PRODUCT_UPDATE_STATUS: &str = "productUpdate.status";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProductUpdateDownloadParams {
    pub version: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProductUpdateInstallParams {
    pub version: String,
    pub confirm: bool,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "camelCase", deny_unknown_fields)]
pub enum ProductUpdateStatus {
    #[serde(deserialize_with = "empty_update_status")]
    Unsupported,
    #[serde(deserialize_with = "empty_update_status")]
    MicrosoftStore,
    #[serde(deserialize_with = "empty_update_status")]
    WindowsInstaller,
    #[serde(deserialize_with = "empty_update_status")]
    DebianPackage,
    #[serde(deserialize_with = "empty_update_status")]
    MacosBundle,
    #[serde(deserialize_with = "empty_update_status")]
    Idle,
    #[serde(deserialize_with = "empty_update_status")]
    Checking,
    #[serde(deserialize_with = "empty_update_status")]
    Current,
    #[serde(deserialize_with = "empty_update_status")]
    Failed,
    #[serde(deserialize_with = "empty_update_status")]
    InstallFailed,
    Available {
        version: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        bytes: Option<u64>,
    },
    #[serde(deserialize_with = "empty_update_status")]
    Downloading,
    Ready {
        version: String,
        installer: bool,
    },
    #[serde(deserialize_with = "empty_update_status")]
    Installing,
    #[serde(deserialize_with = "empty_update_status")]
    InstallerOpen,
    #[serde(deserialize_with = "empty_update_status")]
    Restarting,
}

// Internally tagged unit variants otherwise ignore fields left after the tag.
fn empty_update_status<'de, D: serde::Deserializer<'de>>(input: D) -> Result<(), D::Error> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Empty {}
    Empty::deserialize(input).map(|_| ())
}

pub const METHOD_IMPORT_PREVIEW: &str = "import.preview";
pub const METHOD_IMPORT_APPLY: &str = "import.apply";

#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ImportSource {
    Vcc,
    Alcom,
    VrcGet,
    Alcomd3Beta,
    Alcomd3,
}

#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ImportCategory {
    Projects,
    Resources,
    Settings,
    Theme,
    Templates,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ImportPreviewParams {
    pub source_root: String,
    pub source: ImportSource,
    pub category: ImportCategory,
}
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ImportApplyParams {
    pub source_root: String,
    pub source: ImportSource,
    pub category: ImportCategory,
    pub plan_digest: String,
}
#[derive(Debug, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ImportApplyResult {
    pub plan_digest: String,
    pub merged: ImportMerge,
}
#[derive(Debug, serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
pub enum ImportMerge {
    Records(ImportRecords),
    Templates(ImportTemplates),
}
#[derive(Debug, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ImportTemplates {
    pub templates_confirmed: u64,
}
#[derive(Debug, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ImportRecords {
    pub projects_confirmed: u64,
    pub existing_projects_unchanged: u64,
    pub unity_installations_confirmed: u64,
    pub repositories_confirmed: u64,
    pub local_packages_confirmed: u64,
    pub settings_changed: bool,
    pub theme_changed: bool,
}
#[derive(Debug, serde::Serialize, serde::Deserialize)]
#[serde(
    tag = "category",
    rename_all = "lowercase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum ImportPreviewResult {
    Projects {
        source: ImportSource,
        plan_digest: String,
        projects: u64,
        unity_installations: u64,
        favorite_projects: u64,
        projects_with_launch_arguments: u64,
    },
    Resources {
        source: ImportSource,
        plan_digest: String,
        repositories: u64,
        local_packages: u64,
    },
    Settings {
        source: ImportSource,
        plan_digest: String,
        groups: Vec<String>,
    },
    Theme {
        source: ImportSource,
        plan_digest: String,
        appearance_mode: AppearanceMode,
    },
    Templates {
        source: ImportSource,
        plan_digest: String,
        templates: u64,
        archives: u64,
        skipped_derived: u64,
    },
}

pub const METHOD_PROJECT_TEMPLATES_REMOVE: &str = "projectTemplates.remove";
pub const METHOD_BACKUPS_CREATE: &str = "backups.create";
pub const METHOD_BACKUPS_CREATE_DEFAULTS: &str = "backups.createDefaults";
pub const METHOD_BACKUPS_RESTORE: &str = "backups.restore";
pub const METHOD_BACKUPS_RESTORE_DEFAULTS: &str = "backups.restoreDefaults";
pub const METHOD_PROJECTS_PLAN_COPY: &str = "projects.planCopy";
pub const METHOD_PROJECTS_APPLY_COPY: &str = "projects.applyCopy";
pub const METHOD_PROJECTS_PLAN_DELETE_DIRECTORY: &str = "projects.planDeleteDirectory";
pub const METHOD_PROJECTS_APPLY_DELETE_DIRECTORY: &str = "projects.applyDeleteDirectory";
pub const METHOD_PROJECTS_PLAN_UNITY_MIGRATION: &str = "projects.planUnityMigration";
pub const METHOD_PROJECTS_APPLY_UNITY_MIGRATION: &str = "projects.applyUnityMigration";
pub const METHOD_EXTENSIONS_CHECK_UPDATE: &str = "extensions.checkUpdate";
pub const METHOD_EXTENSIONS_PLAN_UPDATE: &str = "extensions.planUpdate";
pub const METHOD_EXTENSIONS_APPLY_UPDATE: &str = "extensions.applyUpdate";
pub const METHOD_UNITY_SESSIONS_CURRENT: &str = "unity.sessions.current";
pub const METHOD_EXTENSIONS_LIST: &str = "extensions.list";
pub const METHOD_EXTENSIONS_GET: &str = "extensions.get";
pub const METHOD_EXTENSIONS_INSPECT_SOURCE: &str = "extensions.inspectSource";
pub const METHOD_EXTENSIONS_PLAN_INSTALL_FROM_SOURCE: &str = "extensions.planInstallFromSource";
pub const METHOD_EXTENSIONS_PLAN_INSTALL: &str = "extensions.planInstall";
pub const METHOD_EXTENSIONS_INSTALL: &str = "extensions.install";
pub const METHOD_EXTENSIONS_UPDATE: &str = "extensions.update";
pub const METHOD_EXTENSIONS_APPLY_INSTALL: &str = "extensions.applyInstall";
pub const METHOD_EXTENSIONS_ENABLE: &str = "extensions.enable";
pub const METHOD_EXTENSIONS_DISABLE: &str = "extensions.disable";
pub const METHOD_EXTENSIONS_PLAN_UNINSTALL: &str = "extensions.planUninstall";
pub const METHOD_EXTENSIONS_APPLY_UNINSTALL: &str = "extensions.applyUninstall";
pub const METHOD_EXTENSIONS_PAGES_OPEN: &str = "extensions.pages.open";
pub const METHOD_EXTENSIONS_PAGES_REFRESH: &str = "extensions.pages.refresh";
pub const METHOD_EXTENSIONS_PAGES_DISPATCH: &str = "extensions.pages.dispatch";
pub const METHOD_EXTENSIONS_PAGES_CLOSE: &str = "extensions.pages.close";
pub const METHOD_SETTINGS_GET: &str = "settings.get";
pub const METHOD_SETTINGS_UPDATE: &str = "settings.update";

/// Capability required by `state.check`.
pub const CAPABILITY_STATE_CHECK_V1: &str = "state.check.v1";

/// Capability required by operation methods.
pub const CAPABILITY_OPERATIONS_V1: &str = "operations.v1";

/// Capability required by `events.list`.
pub const CAPABILITY_EVENTS_REPLAY_V1: &str = "events.replay.v1";
pub const CAPABILITY_PROJECTS_CREATE_V1: &str = "projects.create.v1";
pub const CAPABILITY_PROJECT_TEMPLATES_V1: &str = "projectTemplates.v1";
pub const CAPABILITY_PROJECTS_READ_V1: &str = "projects.read.v1";
pub const CAPABILITY_PROJECTS_REGISTRY_V1: &str = "projects.registry.v1";
pub const CAPABILITY_PROJECTS_INITIALIZE_VPM_V1: &str = "projects.initialize-vpm.v1";
pub const CAPABILITY_PROJECTS_COPY_V1: &str = "projects.copy.v1";
pub const CAPABILITY_PROJECTS_DELETE_V1: &str = "projects.delete.v1";
pub const CAPABILITY_PROJECTS_UNITY_MIGRATION_V1: &str = "projects.unity-migration.v1";
pub const CAPABILITY_REPOSITORIES_READ_V1: &str = "repositories.read.v1";
pub const CAPABILITY_REPOSITORIES_REGISTRY_V1: &str = "repositories.registry.v1";
pub const CAPABILITY_PACKAGES_PLAN_V1: &str = "packages.plan.v1";
pub const CAPABILITY_PACKAGES_APPLY_V1: &str = "packages.apply.v1";
pub const CAPABILITY_PACKAGES_USER_PACKAGES_V1: &str = "packages.user-packages.v1";
pub const CAPABILITY_UNITY_READ_V1: &str = "unity.read.v1";
pub const CAPABILITY_UNITY_MANAGE_V1: &str = "unity.manage.v1";
pub const CAPABILITY_UNITY_LAUNCH_V1: &str = "unity.launch.v1";
pub const METHOD_UNITY_HUB_OPEN: &str = "unity.hub.open";
pub const CAPABILITY_UNITY_HUB_OPEN_V1: &str = "unity.hub.open.v1";
pub const CAPABILITY_BACKUPS_CREATE_V1: &str = "backups.create.v1";
pub const CAPABILITY_BACKUPS_RESTORE_V1: &str = "backups.restore.v1";
pub const CAPABILITY_EXTENSIONS_REMOTE_INSTALL_V1: &str = "extensions.remote-install.v1";
pub const CAPABILITY_EXTENSIONS_LIFECYCLE_V1: &str = "extensions.lifecycle.v1";
pub const CAPABILITY_EXTENSIONS_PAGES_V1: &str = "extensions.pages.v1";

/// Stable RPC v1 error codes implemented through M2.
pub mod error_code {
    pub const HUB_PATH_CHANGED: &str = "hub_path_changed";
    pub const HUB_PATH_INVALID: &str = "hub_path_invalid";
    pub const HUB_UNAVAILABLE: &str = "hub_unavailable";
    pub const HUB_OPEN_BUSY: &str = "hub_open_busy";
    pub const HUB_OPEN_FAILED: &str = "hub_open_failed";
    pub const PACKAGE_CANDIDATE_EVIDENCE_STALE: &str = "package_candidate_evidence_stale";
    pub const PACKAGE_CANDIDATE_LIMIT_EXCEEDED: &str = "package_candidate_limit_exceeded";
    /// A complete payload could not be parsed or validated as an RPC request.
    pub const INVALID_REQUEST: &str = "invalid_request";
    /// The requested method is unavailable.
    pub const METHOD_NOT_FOUND: &str = "method_not_found";
    /// A method was called before `system.hello`.
    pub const HANDSHAKE_REQUIRED: &str = "handshake_required";
    /// `system.hello` was repeated on an initialized connection.
    pub const HANDSHAKE_ALREADY_COMPLETED: &str = "handshake_already_completed";
    /// The requested RPC major is unsupported.
    pub const RPC_VERSION_UNSUPPORTED: &str = "rpc_version_unsupported";
    /// A peer component must be upgraded before the request can run.
    pub const COMPONENT_UPGRADE_REQUIRED: &str = "component_upgrade_required";
    /// An unknown internal failure occurred.
    pub const INTERNAL_ERROR: &str = "internal_error";
    /// The connection did not negotiate the capability required by the method.
    pub const CAPABILITY_REQUIRED: &str = "capability_required";
    /// The current Principal lacks the required permission or visibility.
    pub const PERMISSION_DENIED: &str = "permission_denied";
    /// The supplied expected revision is stale.
    pub const EXTENSION_SOURCE_INVALID: &str = "extension_source_invalid";
    pub const EXTENSION_SOURCE_UNAVAILABLE: &str = "extension_source_unavailable";
    pub const REVISION_CONFLICT: &str = "revision_conflict";
    /// An idempotency key was reused with a different canonical fingerprint.
    pub const IDEMPOTENCY_CONFLICT: &str = "idempotency_conflict";
    /// The requested operation does not exist or is not visible.
    pub const OPERATION_NOT_FOUND: &str = "operation_not_found";
    /// The requested operation can no longer accept cancellation.
    pub const OPERATION_NOT_CANCELLABLE: &str = "operation_not_cancellable";
    /// A cooperative cancellation stopped admission of new batch work.
    pub const OPERATION_CANCELLED: &str = "operation_cancelled";
    /// A future retained-event implementation no longer has the requested cursor.
    pub const EVENT_CURSOR_EXPIRED: &str = "event_cursor_expired";
    /// The data schema is newer than this daemon supports.
    pub const DATA_SCHEMA_UNSUPPORTED: &str = "data_schema_unsupported";
    /// The ready daemon could not complete a state-store operation.
    pub const STORE_UNAVAILABLE: &str = "store_unavailable";
    pub const PATH_ENCODING_UNSUPPORTED: &str = "path_encoding_unsupported";
    pub const PROJECT_NOT_FOUND: &str = "project_not_found";
    pub const PROJECT_NOT_REGISTERED: &str = "project_not_registered";
    pub const PROJECT_ALREADY_REGISTERED: &str = "project_already_registered";
    pub const PROJECT_INACCESSIBLE: &str = "project_inaccessible";
    pub const PROJECT_VERSION_MISSING: &str = "project_version_missing";
    pub const PROJECT_VERSION_INVALID: &str = "project_version_invalid";
    pub const PROJECT_MANIFEST_INVALID: &str = "project_manifest_invalid";
    pub const REPOSITORY_NOT_FOUND: &str = "repository_not_found";
    pub const REPOSITORY_NOT_REGISTERED: &str = "repository_not_registered";
    pub const REPOSITORY_ALREADY_REGISTERED: &str = "repository_already_registered";
    pub const REPOSITORY_SOURCE_INVALID: &str = "repository_source_invalid";
    pub const REPOSITORY_INACCESSIBLE: &str = "repository_inaccessible";
    pub const REPOSITORY_UNAVAILABLE: &str = "repository_unavailable";
    pub const REPOSITORY_DOCUMENT_INVALID: &str = "repository_document_invalid";
    pub const REPOSITORY_DOCUMENT_TOO_LARGE: &str = "repository_document_too_large";
    pub const REPOSITORY_CREDENTIALS_UNSUPPORTED: &str = "repository_credentials_unsupported";
    pub const REPOSITORY_REFRESH_REQUIRED: &str = "repository_refresh_required";
    pub const PACKAGE_NOT_FOUND: &str = "package_not_found";
    pub const PACKAGE_VERSION_INVALID: &str = "package_version_invalid";
    pub const PACKAGE_RANGE_INVALID: &str = "package_range_invalid";
    pub const PACKAGE_DEPENDENCY_MISSING: &str = "package_dependency_missing";
    pub const PACKAGE_DUPLICATE_ID: &str = "package_duplicate_id";
    pub const PACKAGE_LOCAL_CONFLICT: &str = "package_local_conflict";
    pub const PACKAGE_DEPENDENCY_CONFLICT: &str = "package_dependency_conflict";
    pub const PACKAGE_UNITY_INCOMPATIBLE: &str = "package_unity_incompatible";
    pub const PACKAGE_SOURCE_AMBIGUOUS: &str = "package_source_ambiguous";
    pub const PACKAGE_MANIFEST_INVALID: &str = "package_manifest_invalid";
    pub const PACKAGE_HASH_REQUIRED: &str = "package_hash_required";
    pub const PACKAGE_LEGACY_CLEANUP_REQUIRED: &str = "package_legacy_cleanup_required";
    pub const PACKAGE_VERSION_YANKED: &str = "package_version_yanked";
    pub const PLAN_NOT_FOUND: &str = "plan_not_found";
    pub const PLAN_STALE: &str = "plan_stale";
    pub const PLAN_TOO_LARGE: &str = "plan_too_large";
    pub const PROJECT_CHANGED_DURING_APPLY: &str = "project_changed_during_apply";
    pub const PACKAGE_CACHE_CORRUPT: &str = "package_cache_corrupt";
    pub const PACKAGE_CACHE_QUOTA_EXCEEDED: &str = "package_cache_quota_exceeded";
    pub const PACKAGE_INTEGRITY_MISMATCH: &str = "package_integrity_mismatch";
    pub const PACKAGE_DOWNLOAD_TOO_LARGE: &str = "package_download_too_large";
    pub const OFFLINE_CACHE_MISS: &str = "offline_cache_miss";
    pub const PACKAGE_ARCHIVE_INVALID: &str = "package_archive_invalid";
    pub const PACKAGE_ARCHIVE_UNSUPPORTED_COMPRESSION: &str =
        "package_archive_unsupported_compression";
    pub const PACKAGE_ARCHIVE_LIMIT_EXCEEDED: &str = "package_archive_limit_exceeded";
    pub const PACKAGE_PATH_INVALID: &str = "package_path_invalid";
    pub const PACKAGE_PATH_COLLISION: &str = "package_path_collision";
    pub const PROJECT_TRANSACTION_RECOVERY_REQUIRED: &str = "project_transaction_recovery_required";
    pub const RECOVERY_REQUIRED: &str = "recovery_required";
    pub const UNITY_INSTALLATION_NOT_FOUND: &str = "unity_installation_not_found";
    pub const UNITY_INSTALLATION_INVALID: &str = "unity_installation_invalid";
    pub const UNITY_INSTALLATION_IN_USE: &str = "unity_installation_in_use";
    pub const UNITY_EDITOR_SELECTION_REQUIRED: &str = "unity_editor_selection_required";
    pub const UNITY_VERSION_UNVERIFIED: &str = "unity_version_unverified";
    pub const UNITY_VERSION_MISMATCH: &str = "unity_version_mismatch";
    pub const UNITY_ARCHITECTURE_UNSUPPORTED: &str = "unity_architecture_unsupported";
    pub const UNITY_PROJECT_RUNNING: &str = "unity_project_running";
    pub const UNITY_LAUNCH_STATE_UNCERTAIN: &str = "unity_launch_state_uncertain";
    pub const UNITY_PROJECT_SELECTOR_FORBIDDEN: &str = "unity_project_selector_forbidden";
    pub const PROJECT_UNITY_MIGRATION_PLAN_NOT_FOUND: &str =
        "project_unity_migration_plan_not_found";
    pub const PROJECT_UNITY_MIGRATION_PLAN_STALE: &str = "project_unity_migration_plan_stale";
    pub const PRERELEASE_PACKAGES_HIDDEN: &str = "prerelease_packages_hidden";
    pub const PROJECT_UNITY_MIGRATION_UNSUPPORTED: &str = "project_unity_migration_unsupported";
    pub const PROJECT_UNITY_MIGRATION_SOURCE_CHANGED: &str =
        "project_unity_migration_source_changed";
    pub const PROJECT_UNITY_MIGRATION_RECOVERY_REQUIRED: &str =
        "project_unity_migration_recovery_required";
    pub const BACKUP_NOT_FOUND: &str = "backup_not_found";
    pub const BACKUP_UNAVAILABLE: &str = "backup_unavailable";
    pub const BACKUP_SOURCE_UNSAFE: &str = "backup_source_unsafe";
    pub const BACKUP_ARCHIVE_LIMIT_EXCEEDED: &str = "backup_archive_limit_exceeded";
    pub const PROJECT_CHANGED_DURING_BACKUP: &str = "project_changed_during_backup";
    pub const BACKUP_INTEGRITY_MISMATCH: &str = "backup_integrity_mismatch";
    pub const BACKUP_INVALID_ARCHIVE: &str = "backup_invalid_archive";
    pub const BACKUP_SOURCE_CHANGED: &str = "backup_source_changed";
    pub const BACKUP_TARGET_EXISTS: &str = "backup_target_exists";
    pub const BACKUP_TARGET_INVALID: &str = "backup_target_invalid";
    pub const BACKUP_RESTORE_RECOVERY_REQUIRED: &str = "backup_restore_recovery_required";
    pub const PROJECT_COPY_PLAN_NOT_FOUND: &str = "project_copy_plan_not_found";
    pub const PROJECT_COPY_PLAN_STALE: &str = "project_copy_plan_stale";
    pub const PROJECT_COPY_TARGET_EXISTS: &str = "project_copy_target_exists";
    pub const PROJECT_COPY_TARGET_UNSAFE: &str = "project_copy_target_unsafe";
    pub const PROJECT_COPY_SOURCE_UNSAFE: &str = "project_copy_source_unsafe";
    pub const PROJECT_COPY_SOURCE_MISSING: &str = "project_copy_source_missing";
    pub const PROJECT_COPY_SOURCE_CHANGED: &str = "project_copy_source_changed";
    pub const PROJECT_COPY_LIMIT_EXCEEDED: &str = "project_copy_limit_exceeded";
    pub const PROJECT_COPY_RECOVERY_REQUIRED: &str = "project_copy_recovery_required";
    pub const PROJECT_DELETE_PLAN_NOT_FOUND: &str = "project_delete_plan_not_found";
    pub const PROJECT_DELETE_PLAN_STALE: &str = "project_delete_plan_stale";
    pub const PROJECT_DELETE_SOURCE_MISSING: &str = "project_delete_source_missing";
    pub const PROJECT_DELETE_SOURCE_UNSAFE: &str = "project_delete_source_unsafe";
    pub const PROJECT_DELETE_SOURCE_CHANGED: &str = "project_delete_source_changed";
    pub const PROJECT_DELETE_RECOVERY_REQUIRED: &str = "project_delete_recovery_required";
    pub const UNITY_LAUNCH_FAILED: &str = "unity_launch_failed";
    pub const UNITY_LAUNCH_NOT_FOUND: &str = "unity_launch_not_found";
    pub const EXTENSION_BUSY: &str = "extension_busy";
    pub const EXTENSION_DATA_CHOICE_REQUIRED: &str = "extension_data_choice_required";
    pub const EXTENSION_TIMED_OUT: &str = "extension_timed_out";
    pub const EXTENSION_CANCELLED: &str = "extension_cancelled";
    pub const EXTENSION_PAGE_UNAVAILABLE: &str = "extension_page_unavailable";
    pub const EXTENSION_PAGE_SESSION_STALE: &str = "extension_page_session_stale";
    pub const EXTENSION_PAGE_INVALID: &str = "extension_page_invalid";
    pub const EXTENSION_ACTION_INVALID: &str = "extension_action_invalid";
    pub const EXTENSION_MANIFEST_INVALID: &str = "extension_manifest_invalid";
    pub const EXTENSION_PACKAGE_INVALID: &str = "extension_package_invalid";
    pub const EXTENSION_PACKAGE_UNTRUSTED: &str = "extension_package_untrusted";
    pub const EXTENSION_ALREADY_INSTALLED: &str = "extension_already_installed";
    pub const EXTENSION_NOT_INSTALLED: &str = "extension_not_installed";
    pub const EXTENSION_NOT_ENABLED: &str = "extension_not_enabled";
    pub const EXTENSION_API_UNSUPPORTED: &str = "extension_api_unsupported";
    pub const EXTENSION_INSTANCE_STALE: &str = "extension_instance_stale";
    pub const EXTENSION_RESOURCE_LIMIT: &str = "extension_resource_limit";
    pub const EXTENSION_CRASHED: &str = "extension_crashed";
    pub const EXTENSION_QUARANTINED: &str = "extension_quarantined";
    pub const EXTENSION_PLAN_STALE: &str = "extension_plan_stale";
    pub const EXTENSION_RECOVERY_REQUIRED: &str = "extension_recovery_required";
}

/// JSON-RPC-inspired request envelope.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RequestEnvelope {
    /// Non-empty request correlation identifier.
    pub id: String,
    /// Stable method name.
    pub method: String,
    /// Method-specific parameters.
    pub params: Value,
}

impl RequestEnvelope {
    /// Validates the envelope structure, UTF-8 limits and public numeric range.
    pub fn validate(&self) -> Result<(), ContractViolation> {
        validate_non_empty_utf8("id", &self.id, MAX_REQUEST_ID_BYTES)?;
        validate_method(&self.method)?;
        if !self.params.is_object() {
            return Err(ContractViolation::ParamsMustBeObject);
        }
        if is_public_native_method(&self.method) && !has_safe_wire_numbers(&self.params) {
            return Err(ContractViolation::UnsafeWireNumber);
        }
        Ok(())
    }
}

/// Successful response envelope.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SuccessResponse<T> {
    /// Request identifier copied from the request.
    pub id: String,
    /// Method-specific result.
    pub result: T,
}

/// Error response envelope.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ErrorResponse {
    /// Request identifier, or `null` when no valid identifier could be recovered.
    pub id: Option<String>,
    /// Stable public error.
    pub error: RpcError,
}

/// A typed RPC response.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(untagged)]
pub enum Response<T> {
    /// Successful response.
    Success(SuccessResponse<T>),
    /// Structured public error.
    Error(ErrorResponse),
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Response<T> {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        use serde::de::Error;

        #[derive(Deserialize)]
        #[serde(bound(deserialize = "T: Deserialize<'de>"))]
        struct Envelope<T> {
            #[serde(deserialize_with = "Deserialize::deserialize")]
            id: Option<String>,
            #[serde(default, deserialize_with = "deserialize_response_branch")]
            result: Option<T>,
            #[serde(default, deserialize_with = "deserialize_response_branch")]
            error: Option<RpcError>,
        }

        let Envelope { id, result, error } = deserialize_rpc_object(deserializer)?;
        if let Some(id) = &id {
            validate_non_empty_utf8("id", id, MAX_REQUEST_ID_BYTES).map_err(D::Error::custom)?;
        }
        match (result, error) {
            (Some(result), None) => Ok(Self::Success(SuccessResponse {
                id: id
                    .ok_or_else(|| D::Error::custom("a success response requires a request ID"))?,
                result,
            })),
            (None, Some(error)) => Ok(Self::Error(ErrorResponse { id, error })),
            _ => Err(D::Error::custom("expected exactly one of result or error")),
        }
    }
}

fn deserialize_response_branch<'de, T: Deserialize<'de>, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<T>, D::Error> {
    deserialize_rpc_object(deserializer).map(Some)
}

fn deserialize_rpc_object<'de, T: Deserialize<'de>, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<T, D::Error> {
    use serde::de::{MapAccess, Visitor, value::MapAccessDeserializer};

    struct Object<T>(std::marker::PhantomData<T>);

    impl<'de, T: Deserialize<'de>> Visitor<'de> for Object<T> {
        type Value = T;

        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("an RPC object")
        }

        fn visit_map<M: MapAccess<'de>>(self, map: M) -> Result<T, M::Error> {
            T::deserialize(MapAccessDeserializer::new(map))
        }
    }

    deserializer.deserialize_map(Object(std::marker::PhantomData))
}

/// Stable, non-sensitive public RPC error.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RpcError {
    /// Stable machine-readable code.
    pub code: String,
    /// Safe human-readable summary. Clients must not parse this field.
    pub message: String,
    /// Non-sensitive diagnostic correlation ID, required for `internal_error`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diagnostic_id: Option<String>,
    /// Error-specific non-sensitive structured data.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

impl RpcError {
    pub fn external_write_outcome_unknown() -> Self {
        Self::simple(
            "external_write_outcome_unknown",
            "Core cannot confirm the external effect. Inspect the affected target before explicitly retrying.",
        )
    }
    /// Creates an `invalid_request` error.
    #[must_use]
    pub fn invalid_request() -> Self {
        Self::simple(
            error_code::INVALID_REQUEST,
            "The request payload is invalid.",
        )
    }

    /// Creates a `method_not_found` error.
    #[must_use]
    pub fn method_not_found() -> Self {
        Self::simple(
            error_code::METHOD_NOT_FOUND,
            "The requested method is not available.",
        )
    }

    /// Creates a `handshake_required` error.
    #[must_use]
    pub fn handshake_required() -> Self {
        Self::simple(
            error_code::HANDSHAKE_REQUIRED,
            "system.hello must complete before calling this method.",
        )
    }

    /// Creates a `handshake_already_completed` error.
    #[must_use]
    pub fn handshake_already_completed() -> Self {
        Self::simple(
            error_code::HANDSHAKE_ALREADY_COMPLETED,
            "system.hello has already completed on this connection.",
        )
    }

    /// Creates an `rpc_version_unsupported` error.
    #[must_use]
    pub fn rpc_version_unsupported(requested_version: u32) -> Self {
        Self {
            code: error_code::RPC_VERSION_UNSUPPORTED.to_owned(),
            message: "The requested RPC major version is not supported.".to_owned(),
            diagnostic_id: None,
            data: Some(json!({
                "requestedVersion": requested_version,
                "supportedVersions": [RPC_VERSION]
            })),
        }
    }

    /// Creates a `component_upgrade_required` error.
    #[must_use]
    pub fn component_upgrade_required() -> Self {
        Self::simple(
            error_code::COMPONENT_UPGRADE_REQUIRED,
            "A component upgrade is required to complete this request.",
        )
    }

    /// Creates a `capability_required` error naming the missing capability.
    #[must_use]
    pub fn capability_required(capability: &str) -> Self {
        Self {
            code: error_code::CAPABILITY_REQUIRED.to_owned(),
            message: "The method requires a capability not negotiated by this connection."
                .to_owned(),
            diagnostic_id: None,
            data: Some(json!({"requiredCapability": capability})),
        }
    }

    /// Creates a non-enumerating `permission_denied` error.
    #[must_use]
    pub fn permission_denied() -> Self {
        Self::simple(
            error_code::PERMISSION_DENIED,
            "The current Principal cannot access this resource.",
        )
    }

    /// Creates a `revision_conflict` error.
    #[must_use]
    pub fn revision_conflict() -> Self {
        Self::simple(
            error_code::REVISION_CONFLICT,
            "The Operation revision no longer matches the request.",
        )
    }

    /// Creates an `idempotency_conflict` error.
    #[must_use]
    pub fn idempotency_conflict() -> Self {
        Self::simple(
            error_code::IDEMPOTENCY_CONFLICT,
            "The idempotency key was already used for a different request.",
        )
    }

    /// Creates a non-enumerating `operation_not_found` error.
    #[must_use]
    pub fn operation_not_found() -> Self {
        Self::simple(
            error_code::OPERATION_NOT_FOUND,
            "The Operation was not found.",
        )
    }

    /// Creates an `operation_not_cancellable` error.
    #[must_use]
    pub fn operation_not_cancellable() -> Self {
        Self::simple(
            error_code::OPERATION_NOT_CANCELLABLE,
            "The Operation cannot accept cancellation in its current state.",
        )
    }

    /// The batch stopped admitting work after a cancellation request.
    pub fn operation_cancelled() -> Self {
        Self::simple(error_code::OPERATION_CANCELLED, "The task was cancelled.")
    }

    /// Creates a ready-daemon `store_unavailable` error.
    #[must_use]
    pub fn store_unavailable() -> Self {
        Self::simple(
            error_code::STORE_UNAVAILABLE,
            "The state store could not complete the request.",
        )
    }

    /// Creates one of the frozen non-sensitive M3 resource errors.
    #[must_use]
    pub fn m3_resource(code: &str) -> Self {
        let message = match code {
            error_code::PATH_ENCODING_UNSUPPORTED => "The path encoding is unsupported.",
            error_code::PROJECT_NOT_FOUND => "The Unity project was not found.",
            error_code::PROJECT_NOT_REGISTERED => "The project is not registered.",
            error_code::PROJECT_ALREADY_REGISTERED => "The project is already registered.",
            error_code::PROJECT_INACCESSIBLE => "The project cannot be read.",
            error_code::PROJECT_VERSION_MISSING => "The Unity project version file is missing.",
            error_code::PROJECT_VERSION_INVALID => "The Unity project version is invalid.",
            error_code::PROJECT_MANIFEST_INVALID => "A project manifest is invalid.",
            error_code::REPOSITORY_NOT_FOUND => "The repository source was not found.",
            error_code::REPOSITORY_NOT_REGISTERED => "The repository is not registered.",
            error_code::REPOSITORY_ALREADY_REGISTERED => "The repository is already registered.",
            error_code::REPOSITORY_SOURCE_INVALID => "The repository source is invalid.",
            error_code::REPOSITORY_INACCESSIBLE => "The repository source cannot be read.",
            error_code::REPOSITORY_UNAVAILABLE => "The remote repository is unavailable.",
            error_code::REPOSITORY_DOCUMENT_INVALID => "The repository document is invalid.",
            error_code::REPOSITORY_DOCUMENT_TOO_LARGE => "The repository document is too large.",
            error_code::REPOSITORY_CREDENTIALS_UNSUPPORTED => {
                "Repository credentials are not supported in M3."
            }
            _ => "The resource request failed.",
        };
        Self::simple(code, message)
    }

    /// Creates a stable, non-sensitive M4 package transaction error.
    #[must_use]
    pub fn m4_resource(code: &str, subreason: Option<&str>) -> Self {
        Self {
            code: code.to_owned(),
            message: "The package transaction could not be completed.".to_owned(),
            diagnostic_id: None,
            data: subreason.map(|value| json!({"subreason": value})),
        }
    }

    /// Creates an `internal_error` with a non-sensitive diagnostic ID.
    #[must_use]
    pub fn internal(diagnostic_id: impl Into<String>) -> Self {
        Self {
            code: error_code::INTERNAL_ERROR.to_owned(),
            message: "An internal error occurred.".to_owned(),
            diagnostic_id: Some(diagnostic_id.into()),
            data: None,
        }
    }

    /// Creates a stable, non-sensitive M5 Unity error.
    #[must_use]
    pub fn unity(code: &str) -> Self {
        Self::simple(code, "The Unity request could not be completed.")
    }

    /// Creates a fixed-message Unity Hub error without paths or process details.
    #[must_use]
    pub fn unity_hub(code: &str) -> Self {
        let message = match code {
            error_code::HUB_PATH_CHANGED => {
                "The Unity Hub location changed. Read the current settings before trying again."
            }
            error_code::HUB_PATH_INVALID => "The configured Unity Hub executable is not usable.",
            error_code::HUB_UNAVAILABLE => "The Unity Hub location could not be verified.",
            error_code::HUB_OPEN_BUSY => "Unity Hub launch capacity is temporarily unavailable.",
            error_code::HUB_OPEN_FAILED => "Unity Hub could not be started.",
            _ => "The Unity Hub request could not be completed.",
        };
        Self::simple(code, message)
    }

    /// Creates a stable, non-sensitive M5 Backup error.
    #[must_use]
    pub fn backup(code: &str) -> Self {
        Self::simple(code, "The Backup request could not be completed.")
    }

    /// Creates a stable, non-sensitive M7 Project Copy error.
    #[must_use]
    pub fn project_copy(code: &str) -> Self {
        Self::simple(code, "The Project Copy request could not be completed.")
    }

    /// Creates a bounded error for project creation and template management.
    #[must_use]
    pub fn project_create(code: &str) -> Self {
        if code == error_code::PRERELEASE_PACKAGES_HIDDEN {
            return Self::simple(
                code,
                "Enable Show prerelease packages in settings and retry.",
            );
        }
        Self::simple(
            code,
            "The project creation or template request could not be completed.",
        )
    }

    /// Creates a stable, non-sensitive M7 Project Directory Delete error.
    #[must_use]
    pub fn project_delete(code: &str) -> Self {
        Self::simple(
            code,
            "The Project Directory Delete request could not be completed.",
        )
    }

    /// Creates a stable, non-sensitive M7 Project Unity migration error.
    #[must_use]
    pub fn unity_migration(code: &str) -> Self {
        if code == error_code::PRERELEASE_PACKAGES_HIDDEN {
            return Self::simple(
                code,
                "Enable Show prerelease packages in settings and retry.",
            );
        }
        Self::simple(code, "The Project Unity migration could not be completed.")
    }

    /// Creates a stable, non-sensitive M6 Extension Runtime error.
    #[must_use]
    pub fn extension(code: &str) -> Self {
        Self::simple(code, "The Extension request could not be completed.")
    }

    fn simple(code: &str, message: &str) -> Self {
        Self {
            code: code.to_owned(),
            message: message.to_owned(),
            diagnostic_id: None,
            data: None,
        }
    }
}

/// Restricted roles of the local MCP adapter over protected IPC.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ConnectionRole {
    Mcp,
    McpTransportObserver,
}

/// Parameters sent as the first valid request on every connection.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HelloParams {
    #[serde(
        default,
        deserialize_with = "deserialize_optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub connection_role: Option<ConnectionRole>,
    /// RPC major version requested by the client.
    pub rpc_version: u32,
    /// Diagnostic client metadata. This is not a security identity.
    pub client: ClientInfo,
    /// Optional capabilities requested by the client.
    pub capabilities: Vec<String>,
}

impl HelloParams {
    /// Validates metadata and capability limits.
    pub fn validate(&self) -> Result<(), ContractViolation> {
        self.client.validate()?;
        validate_capabilities(&self.capabilities)
    }
}

/// Client-declared metadata included in `system.hello`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ClientInfo {
    /// Declared program name used for connection display.
    #[serde(default)]
    pub name: String,
    /// Client semantic version.
    pub version: String,
    /// Per-process client instance identifier.
    pub instance_id: String,
}

impl ClientInfo {
    /// Validates diagnostic metadata limits.
    pub fn validate(&self) -> Result<(), ContractViolation> {
        validate_non_empty_utf8("client.version", &self.version, 64)?;
        validate_non_empty_utf8("client.instanceId", &self.instance_id, 128)
    }
}

/// Successful `system.hello` result.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HelloResult {
    /// Negotiated RPC major version.
    pub rpc_version: u32,
    /// Running daemon version.
    pub daemon_version: String,
    /// Capabilities accepted by both peers.
    pub capabilities: Vec<String>,
    /// Schema of the initialized state store.
    #[serde(deserialize_with = "deserialize_schema_version")]
    pub data_schema: u32,
    /// Schema of the public configuration.
    #[serde(deserialize_with = "deserialize_schema_version")]
    pub config_schema: u32,
    /// Extension API and process protocol versions supported by the running Core.
    #[serde(deserialize_with = "current_extension_api")]
    pub extension_api: ExtensionApiInfo,
}

fn deserialize_schema_version<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<u32, D::Error> {
    match u32::deserialize(deserializer)? {
        1 => Ok(1),
        _ => Err(serde::de::Error::custom("invalid schema version")),
    }
}

fn package_change_set_version<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<u32, D::Error> {
    match u32::deserialize(deserializer)? {
        1 => Ok(1),
        _ => Err(serde::de::Error::custom(
            "expected package change set format 1",
        )),
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionApiInfo {
    pub major: u32,
    pub protocol: u32,
}

fn current_extension_api<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<ExtensionApiInfo, D::Error> {
    let info = ExtensionApiInfo::deserialize(deserializer)?;
    if info.major != 1 || info.protocol != 1 {
        return Err(serde::de::Error::custom(
            "invalid extension protocol metadata",
        ));
    }
    Ok(info)
}

impl HelloResult {
    /// Validates the daemon metadata and capability bounds.
    pub fn validate(&self) -> Result<(), ContractViolation> {
        validate_non_empty_utf8("daemonVersion", &self.daemon_version, 64)?;
        validate_capabilities(&self.capabilities)
    }

    /// Creates the handshake after the store and configuration are ready.
    #[must_use]
    pub fn ready(capabilities: Vec<String>, data_schema: u32) -> Self {
        Self {
            rpc_version: RPC_VERSION,
            daemon_version: env!("CARGO_PKG_VERSION").to_owned(),
            capabilities,
            data_schema,
            config_schema: CONFIG_SCHEMA_VERSION,
            extension_api: ExtensionApiInfo {
                major: 1,
                protocol: 1,
            },
        }
    }
}

/// Public Operation lifecycle state.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OperationState {
    /// Waiting for dispatch.
    Queued,
    /// Producing a plan; reserved for a future milestone.
    Planning,
    /// Waiting for input; reserved for a future milestone.
    WaitingForInput,
    /// Running the operation.
    Running,
    /// Cancellation was requested.
    Cancelling,
    /// Completed successfully.
    Succeeded,
    /// Completed with an error.
    Failed,
    /// Cancelled before completion.
    Cancelled,
    /// Interrupted by process termination.
    Interrupted,
    /// Recovering from an interruption.
    Recovering,
}

/// Parameters for `state.check`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StateCheckParams {
    /// Caller-supplied idempotency key scoped to Principal and method.
    pub idempotency_key: String,
}

/// Result returned when a new or replayed Operation is accepted.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OperationAccepted {
    /// Stable Operation UUID.
    pub operation_id: String,
    /// Whether this result came from an idempotency replay.
    pub replayed: bool,
}

/// Parameters for `operations.get`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OperationsGetParams {
    /// Operation UUID visible to the current Principal.
    pub operation_id: String,
    #[serde(default)]
    pub include_progress_items: bool,
}

/// Public Operation representation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Operation {
    /// Stable Operation UUID.
    pub operation_id: String,
    /// Stable operation kind. M2 only creates `state.check`.
    pub kind: String,
    /// Current lifecycle state.
    pub state: OperationState,
    /// Positive public revision bounded by signed SQLite integer range.
    pub revision: u64,
    /// Creation time as Unix epoch milliseconds.
    pub created_at_ms: u64,
    /// Last public update time as Unix epoch milliseconds.
    pub updated_at_ms: u64,
    /// Start time, when execution began.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub started_at_ms: Option<u64>,
    /// Completion time for a terminal Operation.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub completed_at_ms: Option<u64>,
    /// Safe method-specific result.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    /// Stable public failure code.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
    /// Non-sensitive diagnostic correlation ID.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diagnostic_id: Option<String>,
    /// Authoritative overall progress and bounded work counters.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub progress: Option<OperationProgress>,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PackageActivity {
    pub downloading: u32,
    pub verifying: u32,
    pub extracting: u32,
}

/// Core-computed overall progress. A missing percentage means unknown work.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OperationProgress {
    pub phase: OperationPhase,
    pub revision: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub overall_percent: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub completed: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unit: Option<ProgressUnit>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_items: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub package_activity: Option<PackageActivity>,
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub items: Vec<PackageProgress>,
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub children: Vec<ChildProgress>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub waiting_for: Option<ProgressWait>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProgressWait {
    Unity,
    ResourceLock,
    FileInventory,
    ExtensionBackend,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ChildProgress {
    pub id: u32,
    pub title: String,
    pub weight: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub percent: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub completed: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unit: Option<ProgressUnit>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProgressUnit {
    Bytes,
    Files,
    Packages,
    Percent,
    Steps,
    Tasks,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PackageStage {
    Pending,
    Downloading,
    Verifying,
    Extracting,
    Ready,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PackageProgress {
    pub package_id: String,
    pub stage: PackageStage,
    pub percent: u8,
    pub completed: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total: Option<u64>,
}

/// Public package transaction phases. These names are stable RPC values.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OperationPhase {
    Processing,
    PreparingPackages,
    ExtensionReport,
    PreparationIntent,
    PreparationComplete,
    LaunchIntent,
    UnityStarted,
    UnityExited,
    ProjectReobserved,
    SourceVerified,
    PackagePublished,
    Draining,
    EntriesWithdrawn,
    BackendStopped,
    PackageBackupIntent,
    PackageMovedToBackup,
    DataDeleteIntent,
    DataDeleted,
    StateCommitIntent,
    Accepted,
    PreflightComplete,
    QuarantineIntent,
    RootQuarantined,
    RegistryCommitIntent,
    InventoryReady,
    Archiving,
    ArchiveReady,
    PublishIntent,
    ArchivePublished,
    ArchiveVerified,
    Extracting,
    Staging,
    StagingComplete,
    TargetPublished,
    ProjectRegistryCommitIntent,
    Extracted,
    Prepared,
    PackagesReplaced,
    VpmManifestCommitted,
    FilesystemCommitted,
    StateCommitted,
    Deleting,
    CleanupComplete,
    RollingBack,
    RolledBack,
    RecoveryRequired,
}

/// Opaque stable cursor for `operations.list`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OperationsListCursor {
    /// Creation time of the final item in the previous page.
    pub created_at_ms: u64,
    /// Operation UUID of the final item in the previous page.
    pub operation_id: String,
}

/// Parameters for `operations.list`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OperationsListParams {
    /// Exclusive tuple cursor for the next page.
    #[serde(
        default,
        deserialize_with = "deserialize_optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub cursor: Option<OperationsListCursor>,
    /// Page size; defaults to 100 and cannot exceed 1000.
    #[serde(
        default,
        deserialize_with = "deserialize_optional_page_limit",
        skip_serializing_if = "Option::is_none"
    )]
    pub limit: Option<u32>,
    /// Restricts returned rows to nonterminal tasks; total active count is unchanged.
    #[serde(default)]
    pub active_only: bool,
}

/// Result for `operations.list`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OperationsListResult {
    /// Operations ordered by `(createdAtMs DESC, operationId DESC)`.
    pub operations: Vec<Operation>,
    /// All visible nonterminal tasks, independently of pagination and filtering.
    pub active_count: u64,
    /// Cursor for the next page, omitted when there are no more items.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<OperationsListCursor>,
}

/// Parameters for `operations.cancel`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OperationsCancelParams {
    /// Operation UUID visible to the current Principal.
    pub operation_id: String,
    /// Required optimistic-concurrency revision.
    pub expected_revision: u64,
    /// Caller-supplied idempotency key scoped to Principal and method.
    pub idempotency_key: String,
}

/// Result for an idempotent Operation write.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OperationWriteResult {
    /// Current public Operation state.
    pub operation: Operation,
    /// Whether this result came from an idempotency replay.
    pub replayed: bool,
}

/// Parameters for `events.list`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EventsListParams {
    /// Exclusive global Event sequence cursor.
    pub after_sequence: u64,
    /// Page size; defaults to 100 and cannot exceed 1000.
    #[serde(
        default,
        deserialize_with = "deserialize_optional_page_limit",
        skip_serializing_if = "Option::is_none"
    )]
    pub limit: Option<u32>,
}

/// Public durable Event representation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    /// Positive global sequence allocated by SQLite AUTOINCREMENT.
    pub sequence: u64,
    /// Stable Event UUID.
    pub event_id: String,
    /// Stable Event kind.
    pub kind: String,
    /// Stable aggregate type.
    pub aggregate_kind: String,
    /// Aggregate identifier.
    pub aggregate_id: String,
    /// Aggregate revision after the state change committed with this Event.
    pub aggregate_revision: u64,
    /// Event time as Unix epoch milliseconds.
    pub occurred_at_ms: u64,
    /// Safe event-specific payload.
    pub payload: Value,
}

/// Result for `events.list`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EventsListResult {
    /// Events ordered by strictly increasing sequence.
    pub events: Vec<Event>,
    /// Last returned sequence, or the input `afterSequence` for an empty page.
    pub next_sequence: u64,
}

/// Frozen M3 project classification.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ProjectType {
    Avatars,
    Worlds,
    VpmStarter,
    UpmAvatars,
    UpmWorlds,
    UpmStarter,
    LegacySdk2,
    LegacyWorlds,
    LegacyAvatars,
    Unknown,
}

/// Read state of an optional project manifest.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ManifestState {
    Missing,
    Valid,
}

/// Raw package identity/value pair; no SemVer meaning is implied.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DependencyIdentity {
    pub package_id: String,
    pub value: String,
}

/// Bounded non-sensitive parse issue.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadIssue {
    pub code: String,
    pub component: String,
    pub item: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub column: Option<u64>,
}

/// Current availability of a registered project's root directory.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProjectDirectoryState {
    Available,
    Missing,
    Unavailable,
}

/// Public normalized project snapshot.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectSnapshot {
    pub project_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub registered_at_ms: Option<u64>,
    /// Registry-maintained project activity time; absent when no authoritative value is known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_modified_at_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    pub root_path: String,
    /// Fresh on list/get; absent in snapshots without a directory observation.
    #[serde(
        default,
        deserialize_with = "deserialize_optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub directory_state: Option<ProjectDirectoryState>,
    pub project_type: ProjectType,
    pub unity_version: String,
    pub unity_revision: Option<String>,
    pub vpm_manifest: ManifestState,
    pub upm_manifest: ManifestState,
    pub direct_dependencies: Vec<DependencyIdentity>,
    pub locked_dependencies: Vec<DependencyIdentity>,
    pub issues: Vec<ReadIssue>,
    pub revision: Option<u64>,
    /// Registered project revision used for package candidates, plans and apply.
    #[serde(
        default,
        deserialize_with = "deserialize_optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub content_revision: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub favorite: Option<bool>,
}

/// Local or anonymous remote repository source.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum RepositorySource {
    Local { path: String },
    Remote { url: String },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RepositoryLocalization {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PackageLocalization {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// Public normalized repository metadata.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepositorySnapshot {
    pub repository_id: Option<String>,
    pub source: RepositorySource,
    pub declared_id: Option<String>,
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub localizations: std::collections::BTreeMap<String, RepositoryLocalization>,
    pub declared_url: Option<String>,
    pub issues: Vec<ReadIssue>,
    pub revision: Option<u64>,
    pub refreshed_at_ms: u64,
    #[serde(default)]
    pub credentials_configured: bool,
    pub origin: ResourceOrigin,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actions: Option<RepositoryActions>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum ResourceOrigin {
    #[default]
    UserAdded,
    Intrinsic {
        provider: ResourceProvider,
    },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum ResourceProvider {
    Core,
    Extension { extension_id: String },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RepositoryActions {
    pub can_remove: bool,
    pub can_edit_authentication: bool,
}

/// M3 raw package/version display model.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepositoryPackageVersion {
    pub package_id: String,
    pub version: String,
    pub display_name: Option<String>,
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub localizations: std::collections::BTreeMap<String, PackageLocalization>,
    pub yanked: bool,
    pub unity: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prerelease: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub links: Option<RepositoryPackageLinks>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RepositoryPackageLinks {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub documentation: Option<RepositoryPackageLink>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changelog: Option<RepositoryPackageLink>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RepositoryPackageLink {
    pub url: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RegistryCursor {
    pub registered_at_ms: u64,
    pub id: String,
    pub order_fingerprint: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProjectRegistryCursor {
    pub registered_at_ms: u64,
    pub id: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PackageCursor {
    pub package_id: String,
    pub version: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RegistryListParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<RegistryCursor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProjectsListParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<ProjectRegistryCursor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub view: Option<ProjectListView>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected_view_sequence: Option<u64>,
}

impl<'de> Deserialize<'de> for ProjectsListParams {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        struct Fields {
            #[serde(default, deserialize_with = "deserialize_optional_non_null")]
            cursor: Option<ProjectRegistryCursor>,
            #[serde(default, deserialize_with = "deserialize_optional_page_limit")]
            limit: Option<u32>,
            #[serde(default, deserialize_with = "deserialize_optional_non_null")]
            view: Option<ProjectListView>,
            #[serde(default, deserialize_with = "deserialize_optional_non_null")]
            expected_view_sequence: Option<u64>,
        }

        let fields = Fields::deserialize(deserializer)?;
        if fields.expected_view_sequence.is_some()
            != (fields.view.is_some() && fields.cursor.is_some())
        {
            return Err(serde::de::Error::custom(
                "expectedViewSequence is required only when continuing a project view",
            ));
        }
        Ok(Self {
            cursor: fields.cursor,
            limit: fields.limit,
            view: fields.view,
            expected_view_sequence: fields.expected_view_sequence,
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProjectListView {
    #[serde(
        default,
        deserialize_with = "deserialize_optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub search: Option<String>,
    pub sort: ProjectListSort,
    pub descending: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProjectListSort {
    Name,
    Type,
    Unity,
    Added,
    Modified,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProjectIdParams {
    pub project_id: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProjectRegisterParams {
    pub source: ProjectSource,
    pub idempotency_key: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProjectMutationParams {
    pub project_id: String,
    pub expected_revision: u64,
    pub idempotency_key: String,
}

pub const MAX_PROJECT_REFRESH_FAILURES: usize = 512;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProjectRefreshAllParams {
    pub idempotency_key: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectRefreshFailure {
    pub project_id: String,
    pub code: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectRefreshAllResult {
    pub updated: u32,
    pub unchanged: u32,
    pub failed: u32,
    pub failures: Vec<ProjectRefreshFailure>,
    pub registered: u32,
    pub discovery_incomplete: bool,
    pub replayed: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProjectSetFavoriteParams {
    pub project_id: String,
    pub favorite: bool,
    pub expected_revision: u64,
    pub idempotency_key: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RepositoryInspectParams {
    pub source: RepositorySource,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credentials: Option<RepositoryCredentials>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RepositoryIdParams {
    pub repository_id: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RepositoryPackagesParams {
    pub repository_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<PackageCursor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RepositoryRegisterParams {
    pub preview_id: String,
    pub idempotency_key: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RepositoryInspectResult {
    pub repository: RepositorySnapshot,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preview_id: Option<String>,
}

#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RepositoryCredentials {
    pub headers: std::collections::BTreeMap<String, String>,
}

impl std::fmt::Debug for RepositoryCredentials {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("RepositoryCredentials([redacted])")
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RepositorySetCredentialsParams {
    pub repository_id: String,
    pub expected_revision: u64,
    pub idempotency_key: String,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    pub credentials: Option<RepositoryCredentials>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RepositorySetDisplayNameParams {
    pub repository_id: String,
    pub expected_revision: u64,
    pub idempotency_key: String,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    pub display_name: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RepositoryMoveParams {
    pub repository_id: String,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    pub before_repository_id: Option<String>,
    pub expected_order_fingerprint: String,
    pub idempotency_key: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RepositoryMoveResult {
    pub changed: bool,
    pub replayed: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RepositoryMutationParams {
    pub repository_id: String,
    pub expected_revision: u64,
    pub idempotency_key: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RepositoryRefreshAllParams {
    pub idempotency_key: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "status",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum RepositoryRefreshAllItem {
    Refreshed { repository_id: String },
    Failed { repository_id: String, code: String },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RepositoryRefreshAllResult {
    pub items: Vec<RepositoryRefreshAllItem>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectResult {
    pub project: ProjectSnapshot,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectsListResult {
    pub projects: Vec<ProjectSnapshot>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<ProjectRegistryCursor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub view_sequence: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectWriteResult {
    pub project: ProjectSnapshot,
    pub replayed: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectUnregisterResult {
    pub project_id: String,
    pub revision: u64,
    pub unregistered: bool,
    pub replayed: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepositoryResult {
    pub repository: RepositorySnapshot,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepositoriesListResult {
    pub order_fingerprint: String,
    pub repositories: Vec<RepositorySnapshot>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<RegistryCursor>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepositoryWriteResult {
    pub repository: RepositorySnapshot,
    pub replayed: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepositoryUnregisterResult {
    pub repository_id: String,
    pub revision: u64,
    pub unregistered: bool,
    pub replayed: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PackagePlanAction {
    Install,
    Remove,
    Upgrade,
    Downgrade,
    Resolve,
    Reinstall,
    Bulk,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PackagePlanState {
    Unapplied,
    Applied,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PackageMutationKind {
    Install,
    Remove,
    Replace,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RepositoryPackageSourcePin {
    pub repository_id: String,
    pub repository_revision: u64,
    pub source_identity: String,
    pub manifest_fingerprint: String,
    pub package_id: String,
    pub version: String,
    pub artifact_url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archive_sha256: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UserPackageSourcePin {
    pub user_package_id: String,
    pub source_revision: u64,
    pub source_identity: String,
    pub manifest_fingerprint: String,
    pub package_id: String,
    pub version: String,
    pub archive_sha256: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PackageSourcePin {
    Repository(RepositoryPackageSourcePin),
    UserPackage(UserPackageSourcePin),
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PackageMutation {
    pub kind: PackageMutationKind,
    pub package_id: String,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    pub from_version: Option<String>,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    pub to_version: Option<String>,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    pub source: Option<PackageSourcePin>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PackageDependencyEdge {
    pub from_package_id: String,
    pub to_package_id: String,
    pub range: String,
    pub direct: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PackageRemovalConflict {
    pub package_id: String,
    pub required_by: Vec<PackageRemovalRequirement>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PackageRemovalRequirement {
    pub package_id: String,
    pub range: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PackageLegacyRemovalKind {
    File,
    Directory,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PackageLegacyRemoval {
    pub path: String,
    pub kind: PackageLegacyRemovalKind,
    pub package_id: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PackageDuplicate {
    pub package_id: String,
    pub paths: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PackageLocalReplacement {
    pub package_id: String,
    pub path: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PackageChangeSet {
    #[serde(deserialize_with = "package_change_set_version")]
    pub format_version: u32,
    pub mutations: Vec<PackageMutation>,
    pub dependency_edges: Vec<PackageDependencyEdge>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub removal_conflicts: Vec<PackageRemovalConflict>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub duplicate_packages: Vec<PackageDuplicate>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub local_replacements: Vec<PackageLocalReplacement>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub legacy_removals: Vec<PackageLegacyRemoval>,
    pub vpm_manifest_sha256: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unity_compatibility_overrides: Vec<PackageUnityCompatibilityOverride>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PackageUnityCompatibilityOverride {
    pub package_id: String,
    pub version: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackagePlan {
    pub plan_id: String,
    pub action: PackagePlanAction,
    pub state: PackagePlanState,
    pub project_id: String,
    /// Project content revision frozen by this plan.
    pub content_revision: u64,
    pub change_set_fingerprint: String,
    pub change_set: PackageChangeSet,
}

fn optional_package_field<'de, T: Deserialize<'de>, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(deserializer).map(Some)
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PackagePlanInstallParams {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub allow_unity_incompatible: bool,
    pub project_id: String,
    pub expected_content_revision: u64,
    pub package_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version_range: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repository_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<PackageSourceSelector>,
    #[serde(
        default,
        deserialize_with = "optional_package_field",
        skip_serializing_if = "Option::is_none"
    )]
    pub include_prerelease: Option<bool>,
}

pub type PackagePlanUpgradeParams = PackagePlanInstallParams;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PackagePlanRemoveParams {
    pub project_id: String,
    pub expected_content_revision: u64,
    pub package_id: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PackagePlanDowngradeParams {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub allow_unity_incompatible: bool,
    pub project_id: String,
    pub expected_content_revision: u64,
    pub package_id: String,
    pub version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repository_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<PackageSourceSelector>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PackagePlanResolveParams {
    pub project_id: String,
    pub expected_content_revision: u64,
    #[serde(
        default,
        deserialize_with = "optional_package_field",
        skip_serializing_if = "Option::is_none"
    )]
    pub include_prerelease: Option<bool>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum PackageSourceSelector {
    Repository { repository_id: String },
    UserPackage { user_package_id: String },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum PackageReinstallSelection {
    Packages { package_ids: Vec<String> },
    All,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PackageReinstallSource {
    pub package_id: String,
    pub source: PackageSourceSelector,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PackagePlanReinstallParams {
    pub project_id: String,
    pub expected_content_revision: u64,
    pub selection: PackageReinstallSelection,
    #[serde(default)]
    pub sources: Vec<PackageReinstallSource>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum PackageBulkIntent {
    Install {
        package_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        version_range: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source: Option<PackageSourceSelector>,
        #[serde(
            default,
            deserialize_with = "optional_package_field",
            skip_serializing_if = "Option::is_none"
        )]
        include_prerelease: Option<bool>,
    },
    Upgrade {
        package_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        version_range: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source: Option<PackageSourceSelector>,
        #[serde(
            default,
            deserialize_with = "optional_package_field",
            skip_serializing_if = "Option::is_none"
        )]
        include_prerelease: Option<bool>,
    },
    Remove {
        package_id: String,
    },
    Reinstall {
        package_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source: Option<PackageSourceSelector>,
    },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PackagePlanBulkParams {
    pub project_id: String,
    pub expected_content_revision: u64,
    pub intents: Vec<PackageBulkIntent>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PackageApplyPlanParams {
    pub plan_id: String,
    pub idempotency_key: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UserPackageCursor {
    pub updated_at_ms: u64,
    pub user_package_id: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UserPackagesListParams {
    #[serde(default)]
    pub cursor: Option<UserPackageCursor>,
    #[serde(default)]
    pub limit: Option<u32>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UserPackageGetParams {
    pub user_package_id: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UserPackageRegisterParams {
    pub source_path: String,
    pub idempotency_key: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UserPackageMutationParams {
    pub user_package_id: String,
    pub expected_revision: u64,
    pub idempotency_key: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UserPackageRecord {
    pub user_package_id: String,
    pub source_root_path: String,
    pub package_id: String,
    pub version: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    pub revision: u64,
    pub archive_sha256: String,
    pub created_at_ms: u64,
    pub updated_at_ms: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UserPackagesListResult {
    pub user_packages: Vec<UserPackageRecord>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<UserPackageCursor>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UserPackageResult {
    pub user_package: UserPackageRecord,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UserPackageWriteResult {
    pub user_package: UserPackageRecord,
    pub replayed: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UserPackageUnregisterResult {
    pub user_package_id: String,
    pub revision: u64,
    pub unregistered: bool,
    pub replayed: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackageApplyPlanResult {
    pub operation_id: String,
    pub replayed: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepositoryPackagesResult {
    pub packages: Vec<RepositoryPackageVersion>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<PackageCursor>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnityArchitecture {
    X86_64,
    Arm64,
    Universal,
    Unknown,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnitySourceKind {
    Manual,
    HubConfig,
    KnownInstallRoot,
    UnityCliHint,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnityInstallation {
    pub installation_id: String,
    pub executable_path: String,
    pub filesystem_identity: String,
    pub unity_version: String,
    pub architecture: UnityArchitecture,
    pub source_kind: UnitySourceKind,
    pub revision: u64,
    pub observed_at_ms: u64,
    pub updated_at_ms: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UnityInstallationsListParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub include_version_options: Option<bool>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnityInstallationsListResult {
    pub installations: Vec<UnityInstallation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
    pub replayed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version_options: Option<UnityVersionOptions>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnityVersionOptions {
    pub versions: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_version: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UnityInstallationIdParams {
    pub installation_id: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UnityInstallationRegisterParams {
    pub executable_path: String,
    pub idempotency_key: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UnityInstallationRemoveParams {
    pub installation_id: String,
    pub expected_revision: u64,
    pub idempotency_key: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UnityInstallationRefreshParams {
    pub idempotency_key: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnityInstallationResult {
    pub installation: UnityInstallation,
    pub replayed: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnityInstallationRemoveResult {
    pub installation_id: String,
    pub removed: bool,
    pub replayed: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectUnityLaunchConfig {
    pub project_id: String,
    pub arguments: Vec<String>,
    pub revision: u64,
    pub updated_at_ms: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UnityProjectIdParams {
    pub project_id: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProjectUnityLaunchConfigSetParams {
    pub project_id: String,
    pub arguments: Vec<String>,
    pub expected_revision: u64,
    pub idempotency_key: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectUnityLaunchConfigResult {
    pub config: ProjectUnityLaunchConfig,
    pub default_arguments: Vec<String>,
    pub effective_arguments: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProjectUnityLaunchConfigClearParams {
    pub project_id: String,
    pub expected_revision: u64,
    pub idempotency_key: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectUnityLaunchConfigMutationResult {
    pub config: ProjectUnityLaunchConfig,
    pub changed: bool,
    pub replayed: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnityWriterStateKind {
    RunningConfirmed,
    RunningSuspected,
    NotObserved,
    Unknown,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnityWriterEvidenceKind {
    ProcessProjectArgument,
    ProcessUnreadable,
    InspectionError,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnityWriterEvidence {
    pub kind: UnityWriterEvidenceKind,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnityWriterState {
    pub project_id: String,
    pub state: UnityWriterStateKind,
    pub evidence: Vec<UnityWriterEvidence>,
    pub checked_at_ms: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnityLaunchState {
    Opening,
    Open,
    Failed,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnityLaunchRecord {
    pub launch_id: String,
    pub project_id: String,
    pub installation_id: String,
    pub state: UnityLaunchState,
    pub spawn_accepted: bool,
    pub created_at_ms: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UnityLaunchParams {
    pub project_id: String,
    pub installation_id: String,
    pub expected_project_revision: u64,
    pub idempotency_key: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UnityLaunchOptionsParams {
    pub project_id: String,
    pub expected_project_revision: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub include_migration_version_options: Option<bool>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnityLaunchOptionsResult {
    pub project_id: String,
    pub project_revision: u64,
    pub project_unity_version: String,
    pub exact_matching_installations: Vec<UnityInstallation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub migration_version_options: Option<Vec<UnityMigrationVersionOption>>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnityMigrationVersionOption {
    pub unity_version: String,
    pub installations: Vec<UnityMigrationInstallationOption>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_installation_id: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnityMigrationInstallationOption {
    pub installation_id: String,
    pub architecture: UnityArchitecture,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnityLaunchResult {
    pub launch: UnityLaunchRecord,
    pub replayed: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BackupCompression {
    Store,
    Fast,
    #[serde(rename = "level3")]
    Level3,
    #[serde(rename = "level5")]
    Level5,
    #[serde(rename = "level7")]
    Level7,
    Maximum,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BackupCreateParams {
    pub project_id: String,
    pub expected_revision: u64,
    #[serde(
        default,
        deserialize_with = "deserialize_optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub compression_mode: Option<BackupCompression>,
    #[serde(
        default,
        deserialize_with = "deserialize_optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub exclude_vpm_packages: Option<bool>,
    #[serde(
        default,
        deserialize_with = "deserialize_optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub include_library: Option<bool>,
    #[serde(
        default,
        deserialize_with = "deserialize_optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub destination_file: Option<String>,
    pub idempotency_key: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BackupCreateDefaultsParams {
    pub project_id: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupCreateDefaultsResult {
    pub backup_directory: String,
    pub file_name: String,
    pub options: BackupSettings,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BackupRestoreParams {
    pub archive_path: String,
    #[serde(
        default,
        deserialize_with = "deserialize_optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub project_name: Option<String>,
    #[serde(
        default,
        deserialize_with = "deserialize_optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub destination_directory: Option<String>,
    pub idempotency_key: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BackupRestoreDefaultsParams {
    pub archive_path: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupRestoreDefaultsResult {
    pub parent_directory: String,
    pub project_name: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProjectsPlanCopyParams {
    pub source_project_id: String,
    pub expected_revision: u64,
    pub target: ProjectTarget,
    pub idempotency_key: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectCopyWriterEvidence {
    pub state: String,
    pub observed_at_ms: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectCopyQuota {
    pub max_entries: u64,
    pub max_single_file_bytes: u64,
    pub max_total_regular_file_bytes: u64,
    pub max_depth: u32,
    pub max_normalized_path_utf8_bytes: u32,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectCopyProfile {
    pub id: String,
    pub version: u32,
    pub includes: Vec<String>,
    pub excludes: Vec<String>,
    pub rejects: Vec<String>,
    pub quota: ProjectCopyQuota,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectCopyPlan {
    pub plan_id: String,
    pub owner_principal_id: String,
    pub source_project_id: String,
    pub source_project_revision: u64,
    pub source_canonical_root_path: String,
    pub source_filesystem_identity: String,
    pub source_project_kind: String,
    pub expected_unity_version: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected_unity_revision: Option<String>,
    pub writer_evidence: ProjectCopyWriterEvidence,
    pub target_parent_canonical_path: String,
    pub target_parent_filesystem_identity: String,
    pub normalized_target_leaf: String,
    pub target_must_not_exist: bool,
    pub target_project_id: String,
    pub profile: ProjectCopyProfile,
    pub safe_exclusion_summary: Vec<String>,
    pub plan_fingerprint: String,
    pub idempotency_key: String,
    pub created_at_ms: u64,
    pub expires_at_ms: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectsPlanCopyResult {
    pub plan: ProjectCopyPlan,
    pub replayed: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProjectsApplyCopyParams {
    pub plan_id: String,
    #[serde(
        default,
        deserialize_with = "deserialize_optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub expected_revision: Option<u64>,
    pub idempotency_key: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectsApplyCopyResult {
    pub operation_id: String,
    pub target_project_id: String,
    pub replayed: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProjectsPlanDeleteDirectoryParams {
    pub project_id: String,
    pub expected_revision: u64,
    pub idempotency_key: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectDeleteWriterEvidence {
    pub state: String,
    pub observed_at_ms: u64,
    pub safe_evidence: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectDeleteProfile {
    pub id: String,
    pub version: u32,
    pub mode: String,
    pub protected_root_profile_version: u32,
    pub progress: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectDeletePlan {
    pub plan_id: String,
    pub owner_principal_id: String,
    pub project_id: String,
    pub project_revision: u64,
    pub canonical_root_path: String,
    pub root_filesystem_identity: String,
    pub canonical_parent_path: String,
    pub parent_filesystem_identity: String,
    pub parent_identity_sha256: String,
    pub normalized_leaf: String,
    pub project_marker_sha256: String,
    pub expected_unity_version: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected_unity_revision: Option<String>,
    pub writer_evidence: ProjectDeleteWriterEvidence,
    pub profile: ProjectDeleteProfile,
    pub plan_fingerprint: String,
    pub idempotency_key: String,
    pub created_at_ms: u64,
    pub expires_at_ms: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectsPlanDeleteDirectoryResult {
    pub plan: ProjectDeletePlan,
    pub replayed: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProjectsApplyDeleteDirectoryParams {
    pub plan_id: String,
    #[serde(
        default,
        deserialize_with = "deserialize_optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub expected_revision: Option<u64>,
    pub idempotency_key: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectsApplyDeleteDirectoryResult {
    pub operation_id: String,
    pub project_id: String,
    pub replayed: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProjectsPlanUnityMigrationParams {
    pub project_id: String,
    pub target_installation_id: String,
    pub expected_project_revision: u64,
    pub idempotency_key: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProjectUnityMigrationClassificationKind {
    PatchOrMinorUpgrade,
    MajorUpgrade,
    PatchOrMinorDowngrade,
    MajorDowngrade,
    ChinaVariantChange,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectUnityMigrationClassification {
    pub kind: ProjectUnityMigrationClassificationKind,
    pub supported_for_apply: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectUnityMigrationPlan {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_sdk_version: Option<String>,
    pub plan_id: String,
    pub project_id: String,
    pub source_unity_version: String,
    pub target_unity_version: String,
    pub target_installation_id: String,
    pub classification: ProjectUnityMigrationClassification,
    pub expires_at_ms: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum ProjectsPlanUnityMigrationResult {
    NoChange {
        current_version: String,
    },
    Planned {
        plan: ProjectUnityMigrationPlan,
        replayed: bool,
    },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProjectsApplyUnityMigrationParams {
    pub plan_id: String,
    pub idempotency_key: String,
    #[serde(
        default,
        deserialize_with = "deserialize_optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub target: Option<UnityMigrationTarget>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum UnityMigrationTarget {
    InPlace {},
    Copy { operation_id: String },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectsApplyUnityMigrationResult {
    pub operation_id: String,
    pub replayed: bool,
}

pub const CONFIG_SCHEMA_VERSION: u32 = 1;
pub const MAX_OFFICIAL_GUI_PAGE_LIMIT: u32 = 200;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppearanceMode {
    System,
    Light,
    Dark,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AppearanceScheme {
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

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppearanceMotion {
    System,
    Full,
    Reduced,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum SettingsLocale {
    #[serde(rename = "system")]
    System,
    #[serde(rename = "en-US")]
    EnUs,
    #[serde(rename = "zh-CN")]
    ZhCn,
    #[serde(rename = "ja-JP")]
    JaJp,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AppearanceSettings {
    pub mode: AppearanceMode,
    pub scheme: AppearanceScheme,
    pub source_color: Option<String>,
    pub motion: AppearanceMotion,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Settings {
    pub appearance: AppearanceSettings,
    pub locale: SettingsLocale,
    pub packages: PackageSettings,
    pub unity: UnitySettings,
    pub paths: PathSettings,
    pub window: WindowSettings,
    pub integrations: IntegrationSettings,
    #[serde(default, skip_serializing_if = "UpdateSource::is_official_only")]
    pub update_source: UpdateSource,
    pub network: NetworkSettings,
    pub projects: ProjectSettings,
    pub backups: BackupSettings,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum UpdateSource {
    #[default]
    OfficialOnly,
    PreferOfficial,
    PreferMirror,
}

impl UpdateSource {
    fn is_official_only(&self) -> bool {
        *self == Self::OfficialOnly
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProjectSettings {
    pub auto_discover: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProjectSettingsUpdate {
    pub auto_discover: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BackupSettings {
    pub compression_mode: BackupCompression,
    pub include_vpm_packages: bool,
    pub include_library: bool,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BackupSettingsUpdate {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compression_mode: Option<BackupCompression>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub include_vpm_packages: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub include_library: Option<bool>,
}

impl<'de> Deserialize<'de> for BackupSettingsUpdate {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        struct Fields {
            #[serde(default, deserialize_with = "deserialize_optional_non_null")]
            compression_mode: Option<BackupCompression>,
            #[serde(default, deserialize_with = "deserialize_optional_non_null")]
            include_vpm_packages: Option<bool>,
            #[serde(default, deserialize_with = "deserialize_optional_non_null")]
            include_library: Option<bool>,
        }
        let value = Fields::deserialize(deserializer)?;
        if value.compression_mode.is_none()
            && value.include_vpm_packages.is_none()
            && value.include_library.is_none()
        {
            return Err(serde::de::Error::custom(
                "backups update must contain an option",
            ));
        }
        Ok(Self {
            compression_mode: value.compression_mode,
            include_vpm_packages: value.include_vpm_packages,
            include_library: value.include_library,
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct IntegrationSettings {
    pub handle_vcc_links: bool,
    #[serde(
        default = "default_association_enabled",
        skip_serializing_if = "is_association_enabled"
    )]
    pub handle_alcomd_links: bool,
    #[serde(
        default = "default_association_enabled",
        skip_serializing_if = "is_association_enabled"
    )]
    pub handle_alcom_links: bool,
    #[serde(
        default = "default_association_enabled",
        skip_serializing_if = "is_association_enabled"
    )]
    pub handle_repository_lists: bool,
    #[serde(
        default = "default_association_enabled",
        skip_serializing_if = "is_association_enabled"
    )]
    pub handle_templates: bool,
    #[serde(
        default = "default_association_enabled",
        skip_serializing_if = "is_association_enabled"
    )]
    pub handle_extension_packages: bool,
    #[serde(
        default = "default_association_enabled",
        skip_serializing_if = "is_association_enabled"
    )]
    pub handle_alcom_repository_lists: bool,
    #[serde(
        default = "default_association_enabled",
        skip_serializing_if = "is_association_enabled"
    )]
    pub handle_alcom_templates: bool,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct IntegrationSettingsUpdate {
    #[serde(
        default,
        deserialize_with = "deserialize_optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub handle_vcc_links: Option<bool>,
    #[serde(
        default,
        deserialize_with = "deserialize_optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub handle_alcomd_links: Option<bool>,
    #[serde(
        default,
        deserialize_with = "deserialize_optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub handle_alcom_links: Option<bool>,
    #[serde(
        default,
        deserialize_with = "deserialize_optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub handle_repository_lists: Option<bool>,
    #[serde(
        default,
        deserialize_with = "deserialize_optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub handle_templates: Option<bool>,
    #[serde(
        default,
        deserialize_with = "deserialize_optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub handle_extension_packages: Option<bool>,
    #[serde(
        default,
        deserialize_with = "deserialize_optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub handle_alcom_repository_lists: Option<bool>,
    #[serde(
        default,
        deserialize_with = "deserialize_optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub handle_alcom_templates: Option<bool>,
}

fn default_association_enabled() -> bool {
    true
}

fn deserialize_association_update<'de, D>(
    deserializer: D,
) -> Result<Option<IntegrationSettingsUpdate>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let update = IntegrationSettingsUpdate::deserialize(deserializer)?;
    if update == IntegrationSettingsUpdate::default() {
        return Err(serde::de::Error::custom(
            "integrations update must contain an option",
        ));
    }
    Ok(Some(update))
}

fn is_association_enabled(value: &bool) -> bool {
    *value
}

impl Default for IntegrationSettings {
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

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NetworkSettings {
    pub proxy: NetworkProxy,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case", deny_unknown_fields)]
pub enum NetworkProxy {
    System {},
    Direct {},
    Custom { url: String },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WindowSettings {
    pub remember_state: bool,
    pub run_in_background: bool,
    pub fullscreen: bool,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WindowSettingsUpdate {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remember_state: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_in_background: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fullscreen: Option<bool>,
}

impl<'de> Deserialize<'de> for WindowSettingsUpdate {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        struct Fields {
            #[serde(default, deserialize_with = "deserialize_optional_non_null")]
            remember_state: Option<bool>,
            #[serde(default, deserialize_with = "deserialize_optional_non_null")]
            run_in_background: Option<bool>,
            #[serde(default, deserialize_with = "deserialize_optional_non_null")]
            fullscreen: Option<bool>,
        }
        let value = Fields::deserialize(deserializer)?;
        if value.run_in_background.is_none()
            && value.remember_state.is_none()
            && value.fullscreen.is_none()
        {
            return Err(serde::de::Error::custom(
                "window update must contain an option",
            ));
        }
        Ok(Self {
            remember_state: value.remember_state,
            run_in_background: value.run_in_background,
            fullscreen: value.fullscreen,
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PathSettings {
    #[serde(deserialize_with = "Option::deserialize")]
    pub project_directory: Option<String>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub backup_directory: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StorageDirectories {
    pub project_directory: String,
    pub backup_directory: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UnitySettings {
    #[serde(deserialize_with = "Option::deserialize")]
    pub hub_path: Option<String>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub default_launch_arguments: Option<Vec<String>>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnityHubStatus {
    Available,
    NotFound,
    Unavailable,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnityHubSource {
    Configured,
    Discovered,
    None,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnityHubConfiguredPathStatus {
    Unset,
    Available,
    Invalid,
    Unavailable,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UnityHubLocation {
    pub status: UnityHubStatus,
    pub source: UnityHubSource,
    #[serde(deserialize_with = "Option::deserialize")]
    pub path: Option<String>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub target_token: Option<String>,
    pub configured_path_status: UnityHubConfiguredPathStatus,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UnityHubOpenParams {
    pub idempotency_key: String,
    pub expected_revision: u64,
    #[serde(deserialize_with = "Option::deserialize")]
    pub expected_target_token: Option<String>,
}

impl<'de> Deserialize<'de> for UnityHubOpenParams {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        struct Fields {
            expected_revision: u64,
            idempotency_key: String,
            #[serde(deserialize_with = "Option::deserialize")]
            expected_target_token: Option<String>,
        }
        let value = Fields::deserialize(deserializer)?;
        if value.expected_revision == 0
            || value.expected_target_token.as_deref().is_some_and(|token| {
                token.len() != 64
                    || !token
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            })
        {
            return Err(serde::de::Error::custom("invalid Unity Hub evidence guard"));
        }
        Ok(Self {
            idempotency_key: value.idempotency_key,
            expected_revision: value.expected_revision,
            expected_target_token: value.expected_target_token,
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnityHubOpenOutcome {
    LaunchRequested,
    DownloadRequired,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UnityHubOpenResult {
    pub outcome: UnityHubOpenOutcome,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PackageSettings {
    pub show_prerelease: bool,
    pub prefer_prerelease: bool,
    pub hidden_repository_ids: Vec<String>,
    pub hidden_repository_packages: Vec<RepositoryPackageSettings>,
    pub hide_local_user_packages: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RepositoryPackageSettings {
    pub repository_id: String,
    pub package_ids: Vec<String>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub enum NullableUpdate<T> {
    #[default]
    Unchanged,
    Clear,
    Set(T),
}

impl<T> NullableUpdate<T> {
    #[must_use]
    pub const fn is_unchanged(&self) -> bool {
        matches!(self, Self::Unchanged)
    }
}

impl<T: Serialize> Serialize for NullableUpdate<T> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        match self {
            Self::Unchanged | Self::Clear => serializer.serialize_none(),
            Self::Set(value) => value.serialize(serializer),
        }
    }
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for NullableUpdate<T> {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        Option::<T>::deserialize(deserializer).map(|value| match value {
            Some(value) => Self::Set(value),
            None => Self::Clear,
        })
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AppearanceSettingsUpdate {
    #[serde(
        default,
        deserialize_with = "deserialize_optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub scheme: Option<AppearanceScheme>,
    #[serde(
        default,
        deserialize_with = "deserialize_optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub mode: Option<AppearanceMode>,
    #[serde(default, skip_serializing_if = "NullableUpdate::is_unchanged")]
    pub source_color: NullableUpdate<String>,
    #[serde(
        default,
        deserialize_with = "deserialize_optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub motion: Option<AppearanceMotion>,
}

fn deserialize_optional_non_null<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(deserializer).map(Some)
}

fn deserialize_optional_page_limit<'de, D>(deserializer: D) -> Result<Option<u32>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let limit = u32::deserialize(deserializer)?;
    if !(1..=MAX_PAGE_LIMIT).contains(&limit) {
        return Err(serde::de::Error::custom("page limit out of range"));
    }
    Ok(Some(limit))
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SettingsUpdate {
    #[serde(
        default,
        deserialize_with = "deserialize_optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub projects: Option<ProjectSettingsUpdate>,
    #[serde(
        default,
        deserialize_with = "deserialize_optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub backups: Option<BackupSettingsUpdate>,
    #[serde(
        default,
        deserialize_with = "deserialize_optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub window: Option<WindowSettingsUpdate>,
    #[serde(
        default,
        deserialize_with = "deserialize_association_update",
        skip_serializing_if = "Option::is_none"
    )]
    pub integrations: Option<IntegrationSettingsUpdate>,
    #[serde(
        default,
        deserialize_with = "deserialize_optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub network: Option<NetworkSettings>,
    #[serde(
        default,
        deserialize_with = "deserialize_optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub update_source: Option<UpdateSource>,
    #[serde(
        default,
        deserialize_with = "deserialize_optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub appearance: Option<AppearanceSettingsUpdate>,
    #[serde(
        default,
        deserialize_with = "deserialize_optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub locale: Option<SettingsLocale>,
    #[serde(
        default,
        deserialize_with = "deserialize_optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub packages: Option<PackageSettingsUpdate>,
    #[serde(
        default,
        deserialize_with = "deserialize_optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub unity: Option<UnitySettingsUpdate>,
    #[serde(
        default,
        deserialize_with = "deserialize_optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub paths: Option<PathSettingsUpdate>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PathSettingsUpdate {
    #[serde(default, skip_serializing_if = "NullableUpdate::is_unchanged")]
    pub project_directory: NullableUpdate<String>,
    #[serde(default, skip_serializing_if = "NullableUpdate::is_unchanged")]
    pub backup_directory: NullableUpdate<String>,
}

impl<'de> Deserialize<'de> for PathSettingsUpdate {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        struct Fields {
            #[serde(default)]
            project_directory: NullableUpdate<String>,
            #[serde(default)]
            backup_directory: NullableUpdate<String>,
        }
        let value = Fields::deserialize(deserializer)?;
        if value.project_directory.is_unchanged() && value.backup_directory.is_unchanged() {
            return Err(serde::de::Error::custom(
                "paths update must contain a directory",
            ));
        }
        Ok(Self {
            project_directory: value.project_directory,
            backup_directory: value.backup_directory,
        })
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UnitySettingsUpdate {
    #[serde(default, skip_serializing_if = "NullableUpdate::is_unchanged")]
    pub hub_path: NullableUpdate<String>,
    #[serde(default, skip_serializing_if = "NullableUpdate::is_unchanged")]
    pub default_launch_arguments: NullableUpdate<Vec<String>>,
}

impl<'de> Deserialize<'de> for UnitySettingsUpdate {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        struct Fields {
            #[serde(default)]
            hub_path: NullableUpdate<String>,
            #[serde(default)]
            default_launch_arguments: NullableUpdate<Vec<String>>,
        }
        let value = Fields::deserialize(deserializer)?;
        if value.hub_path.is_unchanged() && value.default_launch_arguments.is_unchanged() {
            return Err(serde::de::Error::custom(
                "unity update must contain hubPath or defaultLaunchArguments",
            ));
        }
        Ok(Self {
            hub_path: value.hub_path,
            default_launch_arguments: value.default_launch_arguments,
        })
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PackageSettingsUpdate {
    #[serde(
        default,
        deserialize_with = "deserialize_optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub hidden_repository_packages: Option<Vec<RepositoryPackageSettings>>,
    #[serde(
        default,
        deserialize_with = "deserialize_optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub show_prerelease: Option<bool>,
    #[serde(
        default,
        deserialize_with = "deserialize_optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub prefer_prerelease: Option<bool>,
    #[serde(
        default,
        deserialize_with = "deserialize_optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub hidden_repository_ids: Option<Vec<String>>,
    #[serde(
        default,
        deserialize_with = "deserialize_optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub hide_local_user_packages: Option<bool>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsGetResult {
    pub config_schema: u32,
    pub revision: u64,
    pub settings: Settings,
    pub unity_hub: UnityHubLocation,
    pub directories: StorageDirectories,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SettingsUpdateParams {
    pub idempotency_key: String,
    pub expected_revision: u64,
    pub update: SettingsUpdate,
}

/// Successful `system.status` result.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemStatusResult {
    /// Stable product family.
    pub product: String,
    /// Running daemon version.
    pub daemon_version: String,
    /// Negotiated RPC major version.
    pub rpc_version: u32,
    /// Current minimal daemon readiness state.
    pub state: String,
    /// Non-sensitive capabilities available on this connection.
    pub capabilities: Vec<String>,
}

impl SystemStatusResult {
    /// Creates the minimal truthful M1 status result.
    #[must_use]
    pub fn ready() -> Self {
        Self {
            product: PRODUCT_FAMILY.to_owned(),
            daemon_version: env!("CARGO_PKG_VERSION").to_owned(),
            rpc_version: RPC_VERSION,
            state: "ready".to_owned(),
            capabilities: Vec::new(),
        }
    }
}

/// Framing failures close the connection without an RPC response.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FrameError {
    /// A zero-length frame is invalid.
    ZeroLength,
    /// The declared payload exceeds the 4 MiB contract limit.
    TooLarge,
}

impl fmt::Display for FrameError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ZeroLength => formatter.write_str("RPC frame payload length is zero"),
            Self::TooLarge => formatter.write_str("RPC frame payload exceeds 4 MiB"),
        }
    }
}

impl std::error::Error for FrameError {}

/// Validates and decodes a little-endian frame prefix.
pub fn decode_frame_length(prefix: [u8; 4]) -> Result<usize, FrameError> {
    let length = u32::from_le_bytes(prefix) as usize;
    validate_frame_length(length)?;
    Ok(length)
}

/// Prepends the approved little-endian frame length to a complete payload.
pub fn encode_frame(payload: &[u8]) -> Result<Vec<u8>, FrameError> {
    validate_frame_length(payload.len())?;
    let length = u32::try_from(payload.len()).map_err(|_| FrameError::TooLarge)?;
    let mut frame = Vec::with_capacity(4 + payload.len());
    frame.extend_from_slice(&length.to_le_bytes());
    frame.extend_from_slice(payload);
    Ok(frame)
}

fn validate_frame_length(length: usize) -> Result<(), FrameError> {
    if length == 0 {
        return Err(FrameError::ZeroLength);
    }
    if length > MAX_FRAME_PAYLOAD_BYTES {
        return Err(FrameError::TooLarge);
    }
    Ok(())
}

/// Contract validation failure for a complete RPC payload.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ContractViolation {
    /// A required string is empty.
    Empty(&'static str),
    /// A string exceeds its UTF-8 byte limit.
    TooLong(&'static str),
    /// A method name does not follow the stable ASCII format.
    InvalidMethod,
    /// Params must be a JSON object.
    ParamsMustBeObject,
    /// A public JSON number is outside the safe integer range.
    UnsafeWireNumber,
    /// Too many capabilities were declared.
    TooManyCapabilities,
    /// A capability is empty, too long, malformed, or duplicated.
    InvalidCapability,
}

impl fmt::Display for ContractViolation {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty(field) => write!(formatter, "{field} must not be empty"),
            Self::TooLong(field) => write!(formatter, "{field} exceeds its byte limit"),
            Self::InvalidMethod => formatter.write_str("method has an invalid format"),
            Self::ParamsMustBeObject => formatter.write_str("params must be an object"),
            Self::UnsafeWireNumber => formatter.write_str("number outside the public JSON range"),
            Self::TooManyCapabilities => formatter.write_str("too many capabilities"),
            Self::InvalidCapability => formatter.write_str("invalid capability set"),
        }
    }
}

impl std::error::Error for ContractViolation {}

fn validate_non_empty_utf8(
    field: &'static str,
    value: &str,
    max_bytes: usize,
) -> Result<(), ContractViolation> {
    if value.is_empty() {
        return Err(ContractViolation::Empty(field));
    }
    if value.len() > max_bytes {
        return Err(ContractViolation::TooLong(field));
    }
    Ok(())
}

fn validate_method(method: &str) -> Result<(), ContractViolation> {
    if method.is_empty() || method.len() > MAX_METHOD_BYTES || !method.is_ascii() {
        return Err(ContractViolation::InvalidMethod);
    }
    let mut segments = method.split('.');
    let Some(first) = segments.next() else {
        return Err(ContractViolation::InvalidMethod);
    };
    let Some(second) = segments.next() else {
        return Err(ContractViolation::InvalidMethod);
    };
    if !valid_method_segment(first)
        || !valid_method_segment(second)
        || !segments.all(valid_method_segment)
    {
        return Err(ContractViolation::InvalidMethod);
    }
    Ok(())
}

fn valid_method_segment(segment: &str) -> bool {
    let mut bytes = segment.bytes();
    matches!(bytes.next(), Some(b'a'..=b'z')) && bytes.all(|byte| byte.is_ascii_alphanumeric())
}

fn validate_capabilities(capabilities: &[String]) -> Result<(), ContractViolation> {
    if capabilities.len() > MAX_CAPABILITIES {
        return Err(ContractViolation::TooManyCapabilities);
    }
    let mut unique = HashSet::with_capacity(capabilities.len());
    for capability in capabilities {
        if capability.is_empty()
            || capability.len() > MAX_CAPABILITY_BYTES
            || !capability.is_ascii()
            || (capability != CAPABILITY_PROJECT_TEMPLATES_V1
                && !capability.bytes().all(|byte| {
                    byte.is_ascii_lowercase()
                        || byte.is_ascii_digit()
                        || matches!(byte, b'.' | b'_' | b'-')
                }))
            || !unique.insert(capability)
        {
            return Err(ContractViolation::InvalidCapability);
        }
    }
    Ok(())
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExtensionsListParams {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExtensionIdParams {
    pub extension_id: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExtensionSourceKind {
    LocalOwnerSelected,
    RemoteExtensionSource,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExtensionInspectSourceParams {
    pub url: String,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExtensionPlanInstallFromSourceParams {
    pub url: String,
    pub version: String,
    pub expected_source_fingerprint: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub enable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data_choice: Option<ExtensionDataChoice>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub onboarding: bool,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExtensionInstallationSource {
    pub url: String,
    pub version: String,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExtensionLocalization {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExtensionSourceVersion {
    pub version: String,
    pub api_major: u32,
    pub display_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub localizations: std::collections::BTreeMap<String, ExtensionLocalization>,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExtensionSourcePreview {
    pub url: String,
    pub extension_id: String,
    pub versions: Vec<ExtensionSourceVersion>,
    pub source_fingerprint: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExtensionInstallParams {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub package_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected_source_fingerprint: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data_choice: Option<ExtensionDataChoice>,
    pub idempotency_key: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub enable: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExtensionUpdateParams {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub package_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected_source_fingerprint: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data_choice: Option<ExtensionDataChoice>,
    pub idempotency_key: String,
    pub extension_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected_revision: Option<u64>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExtensionPlanInstallParams {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub enable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data_choice: Option<ExtensionDataChoice>,
    pub source_kind: ExtensionSourceKind,
    pub package_path: String,
    pub expected_revision: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExtensionDataDisposition {
    RetainData,
    DeleteData,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExtensionPlanUninstallParams {
    pub extension_id: String,
    pub expected_revision: u64,
    pub data_disposition: ExtensionDataDisposition,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExtensionInstallApplyParams {
    pub plan_id: String,
    pub idempotency_key: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExtensionInstallationTerms {
    pub title: String,
    pub text: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExtensionApplyParams {
    pub plan_id: String,
    pub idempotency_key: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExtensionLifecycleParams {
    pub extension_id: String,
    pub expected_revision: u64,
    pub idempotency_key: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExtensionEnableParams {
    pub extension_id: String,
    pub expected_revision: u64,
    pub idempotency_key: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub recover: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub onboarding: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExtensionDesiredState {
    InstalledDisabled,
    Enabled,
    Uninstalling,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExtensionQuarantineState {
    Clear,
    Quarantined,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExtensionRuntimeState {
    Stopped,
    Starting,
    Running,
    Stopping,
    Crashed,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionRecord {
    pub extension_id: String,
    pub version: String,
    pub api_major: u32,
    pub display_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub localizations: std::collections::BTreeMap<String, ExtensionLocalization>,
    pub package_digest: String,
    pub desired_state: ExtensionDesiredState,
    pub quarantine_state: ExtensionQuarantineState,
    pub runtime_state: ExtensionRuntimeState,
    pub lifecycle_generation: u64,
    pub revision: u64,
    pub run_mode: ExtensionRunMode,
    pub archive_digest: String,
    pub pages: Vec<ExtensionPageDeclaration>,
    pub mcp_tools: Vec<McpToolPreview>,
    pub cli_commands: Vec<McpToolPreview>,
    pub resources: ExtensionResourcePreview,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExtensionResourcePreview {
    pub repositories: Vec<String>,
    pub templates: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionUpdateReview {
    pub previous_version: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previous_source: Option<String>,
    pub previous_run_mode: ExtensionRunMode,
    pub previous_author: String,
    pub author: String,
    pub changed_pages: Vec<String>,
    pub changed_cli_commands: Vec<String>,
    pub changed_mcp_tools: Vec<String>,
    pub changed_repositories: Vec<String>,
    pub changed_templates: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionPlan {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub update_review: Option<ExtensionUpdateReview>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data_choice: Option<ExtensionDataChoice>,
    pub display_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    pub resources: ExtensionResourcePreview,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub installation_source: Option<ExtensionInstallationSource>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub installation_terms: Option<ExtensionInstallationTerms>,
    pub mcp_tools: Vec<McpToolPreview>,
    pub cli_commands: Vec<McpToolPreview>,
    pub plan_id: String,
    pub action: String,
    pub state: String,
    pub source_kind: String,
    pub extension_id: String,
    pub version: String,
    pub api_major: u32,
    pub profile_version: u32,
    pub package_digest: String,
    pub data_disposition: String,
    pub plan_fingerprint: String,
    pub run_mode: ExtensionRunMode,
    pub archive_digest: String,
    pub pages: Vec<ExtensionPageDeclaration>,
    pub enable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previous_package_digest: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionsListResult {
    pub extensions: Vec<ExtensionRecord>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionResult {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub installation_source: Option<ExtensionInstallationSource>,
    pub extension: ExtensionRecord,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionPlanResult {
    pub plan: ExtensionPlan,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionOperationResult {
    pub operation_id: String,
    pub replayed: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn owner_selected_install_has_no_publisher_approval_and_rejects_the_removed_parameter() {
        let params = serde_json::json!({"sourceKind":"local_owner_selected","packagePath":"C:/fixture/sample.alcomdextension","expectedRevision":0});
        let typed: ExtensionPlanInstallParams =
            serde_json::from_value(params.clone()).expect("selection is enough");
        assert_eq!(
            serde_json::to_value(typed).expect("current install contract"),
            params
        );
        let mut obsolete = params;
        obsolete["publisherApproval"] = serde_json::json!("approve_for_extension");
        assert!(serde_json::from_value::<ExtensionPlanInstallParams>(obsolete).is_err());
        let schema: serde_json::Value = serde_json::from_str(include_str!(
            "../../../specs/rpc/m6-extension-runtime.schema.json"
        ))
        .expect("current schema");
        for (definition, field) in [
            ("planInstallParams", "publisherApproval"),
            ("planRecord", "trustDecision"),
            ("extensionRecord", "trustDecision"),
        ] {
            assert!(
                schema["$defs"][definition]["properties"]
                    .get(field)
                    .is_none()
            );
            assert!(
                !schema["$defs"][definition]["required"]
                    .as_array()
                    .expect("required fields")
                    .contains(&serde_json::json!(field))
            );
        }
    }

    #[test]
    fn frame_prefix_is_little_endian() {
        let frame = encode_frame(b"{}").expect("encode frame");
        assert_eq!(&frame[..4], &[2, 0, 0, 0]);
        assert_eq!(decode_frame_length([2, 0, 0, 0]), Ok(2));
    }

    #[test]
    fn frame_length_rejects_zero_and_over_limit() {
        assert_eq!(decode_frame_length([0; 4]), Err(FrameError::ZeroLength));
        let over_limit = (MAX_FRAME_PAYLOAD_BYTES as u32 + 1).to_le_bytes();
        assert_eq!(decode_frame_length(over_limit), Err(FrameError::TooLarge));
    }

    #[test]
    fn request_limits_use_utf8_bytes() {
        let request = RequestEnvelope {
            id: "界".repeat(22),
            method: METHOD_SYSTEM_STATUS.to_owned(),
            params: json!({}),
        };
        assert_eq!(request.validate(), Err(ContractViolation::TooLong("id")));
    }

    #[test]
    fn method_requires_two_ascii_segments() {
        for method in ["status", "System.status", "system.", "system.sta-tus"] {
            let request = RequestEnvelope {
                id: "1".to_owned(),
                method: method.to_owned(),
                params: json!({}),
            };
            assert_eq!(request.validate(), Err(ContractViolation::InvalidMethod));
        }
        let request = RequestEnvelope {
            id: "1".to_owned(),
            method: METHOD_PACKAGES_APPLY_PLAN.to_owned(),
            params: json!({}),
        };
        assert!(request.validate().is_ok());
    }

    #[test]
    fn hello_rejects_duplicate_and_unknown_format_capabilities() {
        let mut hello = HelloParams {
            connection_role: None,
            rpc_version: RPC_VERSION,
            client: ClientInfo {
                name: "alcomd".to_owned(),
                version: "4.0.0-alpha.0".to_owned(),
                instance_id: "test-instance".to_owned(),
            },
            capabilities: vec!["events".to_owned(), "events".to_owned()],
        };
        assert_eq!(hello.validate(), Err(ContractViolation::InvalidCapability));
        hello.capabilities = vec!["Unsafe Capability".to_owned()];
        assert_eq!(hello.validate(), Err(ContractViolation::InvalidCapability));
    }

    #[test]
    fn ready_hello_reports_current_contracts() {
        let hello = HelloResult::ready(Vec::new(), 1);
        assert_eq!(hello.data_schema, 1);
        assert_eq!(hello.config_schema, CONFIG_SCHEMA_VERSION);
    }

    #[test]
    fn internal_error_has_only_safe_diagnostic_id() {
        let error = RpcError::internal("00000000-0000-4000-8000-000000000000");
        let value = serde_json::to_value(error).expect("serialize error");
        assert_eq!(value["code"], error_code::INTERNAL_ERROR);
        assert_eq!(
            value["diagnosticId"],
            "00000000-0000-4000-8000-000000000000"
        );
        assert!(value.get("data").is_none());
    }

    #[test]
    fn response_ignores_unknown_optional_fields() {
        let value = json!({
            "id": "hello-1",
            "result": {
                "rpcVersion": 1,
                "daemonVersion": "4.0.0-alpha.0",
                "capabilities": ["future.capability"],
                "dataSchema": 1,
                "configSchema": 1,
                "extensionApi": {"major":1,"protocol":1},
                "futureOptional": true
            },
            "futureEnvelopeField": true
        });
        let response: Response<HelloResult> =
            serde_json::from_value(value).expect("ignore compatible response additions");
        let Response::Success(success) = response else {
            panic!("expected success response");
        };
        assert_eq!(success.result.capabilities, ["future.capability"]);
    }

    #[test]
    fn response_requires_one_branch_and_a_request_id_field() {
        for payload in [
            r#"{"id":"1"}"#,
            r#"{"id":"1","result":{},"error":{"code":"denied","message":"denied"}}"#,
            r#"{"id":"1","result":null,"error":{"code":"denied","message":"denied"}}"#,
            r#"{"id":"1","result":{},"error":null}"#,
            r#"{"id":"1","result":{},"result":{}}"#,
            r#"{"id":"1","id":"2","result":{}}"#,
            r#"{"error":{"code":"denied","message":"denied"}}"#,
            r#"{"id":null,"result":{}}"#,
            r#"{"id":"","result":{}}"#,
            r#"["1",{}]"#,
            r#"{"id":"1","result":[]}"#,
            r#"{"id":"1","result":null}"#,
        ] {
            assert!(
                serde_json::from_str::<Response<Value>>(payload).is_err(),
                "{payload}"
            );
        }
        let uncorrelated = serde_json::from_str::<Response<Value>>(
            r#"{"id":null,"error":{"code":"invalid_request","message":"Invalid request"}}"#,
        )
        .expect("an invalid request may have no ID");
        assert!(matches!(
            uncorrelated,
            Response::Error(ErrorResponse { id: None, .. })
        ));
    }

    #[test]
    fn hello_requires_current_schema_versions() {
        let hello =
            serde_json::to_value(HelloResult::ready(Vec::new(), 1)).expect("serialize handshake");
        let mut missing_abi = hello.clone();
        missing_abi
            .as_object_mut()
            .expect("handshake fields")
            .remove("extensionApi");
        assert!(serde_json::from_value::<HelloResult>(missing_abi).is_err());
        for (field, value) in [("major", json!(2)), ("protocol", json!(2))] {
            let mut wire = hello.clone();
            wire["extensionApi"][field] = value;
            assert!(serde_json::from_value::<HelloResult>(wire).is_err());
        }
        for field in ["dataSchema", "configSchema"] {
            let mut missing = hello.clone();
            missing
                .as_object_mut()
                .expect("handshake fields")
                .remove(field);
            assert!(serde_json::from_value::<HelloResult>(missing).is_err());
            for invalid in [json!(0), json!(2), json!(-1), Value::Null, json!(1.5)] {
                let mut wire = hello.clone();
                wire[field] = invalid;
                assert!(serde_json::from_value::<HelloResult>(wire).is_err());
            }
        }
    }

    #[test]
    fn package_source_pin_requires_distinct_repository_and_user_tags() {
        let repository = PackageSourcePin::Repository(RepositoryPackageSourcePin {
            repository_id: "00000000-0000-4000-8000-000000000001".to_owned(),
            repository_revision: 2,
            source_identity: "repository-source".to_owned(),
            manifest_fingerprint: "11".repeat(32),
            package_id: "com.example.package".to_owned(),
            version: "1.2.3".to_owned(),
            artifact_url: "https://example.invalid/package.zip".to_owned(),
            archive_sha256: Some("22".repeat(32)),
        });
        assert_eq!(
            serde_json::to_value(repository).expect("repository pin"),
            json!({
                "kind": "repository",
                "repositoryId": "00000000-0000-4000-8000-000000000001",
                "repositoryRevision": 2,
                "sourceIdentity": "repository-source",
                "manifestFingerprint": "11".repeat(32),
                "packageId": "com.example.package",
                "version": "1.2.3",
                "artifactUrl": "https://example.invalid/package.zip",
                "archiveSha256": "22".repeat(32)
            })
        );

        let user = PackageSourcePin::UserPackage(UserPackageSourcePin {
            user_package_id: "00000000-0000-4000-8000-000000000002".to_owned(),
            source_revision: 3,
            source_identity: "opaque-user-source".to_owned(),
            manifest_fingerprint: "33".repeat(32),
            package_id: "com.example.package".to_owned(),
            version: "1.2.3".to_owned(),
            archive_sha256: "44".repeat(32),
        });
        let value = serde_json::to_value(user).expect("user pin");
        assert_eq!(value["sourceRevision"], 3);
        assert!(value.get("userPackageId").is_some());
        assert!(value.get("repositoryId").is_none());
        assert!(value.get("artifactUrl").is_none());
        assert_eq!(value["kind"], "user_package");
    }

    #[test]
    fn repository_plan_can_defer_its_archive_digest_but_user_packages_cannot() {
        let repository = json!({
            "kind": "repository",
            "repositoryId": "00000000-0000-4000-8000-000000000001",
            "repositoryRevision": 2,
            "sourceIdentity": "repository-source",
            "manifestFingerprint": "11".repeat(32),
            "packageId": "com.example.package",
            "version": "1.2.3",
            "artifactUrl": "https://example.invalid/package.zip"
        });
        let pin: PackageSourcePin =
            serde_json::from_value(repository.clone()).expect("deferred repository digest");
        assert_eq!(serde_json::to_value(pin).expect("public plan"), repository);
        let user = json!({
            "kind": "user_package",
            "userPackageId": "00000000-0000-4000-8000-000000000002",
            "sourceRevision": 3,
            "sourceIdentity": "opaque-user-source",
            "manifestFingerprint": "33".repeat(32),
            "packageId": "com.example.package",
            "version": "1.2.3"
        });
        assert!(serde_json::from_value::<PackageSourcePin>(user).is_err());
    }
}
