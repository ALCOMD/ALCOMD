//! Approved repository-list exchange DTOs; no persisted workflow or State Schema.
use serde::{Deserialize, Serialize};

pub const METHOD_REPOSITORIES_LIST_IMPORT_INSPECT: &str = "repositories.listImport.inspect";
pub const METHOD_REPOSITORIES_LIST_IMPORT_PREVIEW: &str = "repositories.listImport.preview";
pub const METHOD_REPOSITORIES_LIST_IMPORT_LIST_PACKAGES: &str =
    "repositories.listImport.listPackages";
pub const METHOD_REPOSITORIES_PREVIEW_LIST_EXPORT: &str = "repositories.previewListExport";
pub const METHOD_REPOSITORIES_EXPORT_LIST_FILE: &str = "repositories.exportListFile";
pub const CAPABILITY_REPOSITORIES_LIST_FILES_V1: &str = "repositories.list-files.v1";
pub const METHOD_REPOSITORIES_LIST_IMPORT_APPLY: &str = "repositories.listImport.apply";
pub const METHOD_REPOSITORIES_LIST_IMPORT_CANCEL: &str = "repositories.listImport.cancel";
pub const CAPABILITY_REPOSITORIES_LIST_IMPORT_V1: &str = "repositories.list-import.v1";

pub const REPOSITORY_CONFIGURATION_EXTENSION: &str = "alcomdrepositories";

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RepositoryListFormat {
    #[default]
    Native,
    Legacy,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RepositoryConfiguration {
    pub display_name: Option<String>,
    pub enabled: bool,
    pub disabled_package_ids: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RepositoryListImportPreviewParams {
    pub path: String,
    pub expected_fingerprint: String,
    pub idempotency_key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overwrite_existing: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_preview_id: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RepositoryListImportPackagesParams {
    pub preview_id: String,
    pub line: u32,
    pub offset: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepositoryListImportPackagesResult {
    pub packages: Vec<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RepositoryListImportPreviewStatus {
    Ready,
    Update,
    Existing,
    Failed,
    Unprocessed,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RepositoryListImportPreviewItem {
    pub line: u32,
    pub status: RepositoryListImportPreviewStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub package_count: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub packages: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RepositoryListImportPreview {
    pub preview_id: String,
    pub items: Vec<RepositoryListImportPreviewItem>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RepositoryListImportParams {
    pub preview_id: String,
    pub idempotency_key: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
pub enum RepositoryListImportItem {
    Added { line: u32 },
    Existing { line: u32 },
    Updated { line: u32 },
    Failed { line: u32, code: String },
    Unknown { line: u32, code: String },
    Unprocessed { line: u32 },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RepositoryListImportResult {
    pub items: Vec<RepositoryListImportItem>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RepositoryListCancelParams {
    pub idempotency_key: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RepositoryListCancelResult {
    pub stopped: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RepositoryListInspectParams {
    pub path: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RepositoryListPreviewParams {
    #[serde(default)]
    pub include_intrinsic: bool,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "selected_ids"
    )]
    pub repository_ids: Option<Vec<String>>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RepositoryListExportParams {
    pub idempotency_key: String,
    #[serde(default)]
    pub include_intrinsic: bool,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "selected_ids"
    )]
    pub repository_ids: Option<Vec<String>>,
    pub destination_file: String,
    pub confirm: bool,
    pub expected_fingerprint: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RepositoryListEntryStatus {
    Candidate,
    Duplicate,
    Invalid,
    Unsupported,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum RepositoryListSource {
    Remote { url: String },
    Local { path: String },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RepositoryListEntry {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub configuration: Option<RepositoryConfiguration>,
    pub line: u32,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub credentials_configured: bool,
    pub status: RepositoryListEntryStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<RepositoryListSource>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RepositoryListInspection {
    pub format: RepositoryListFormat,
    pub entries: Vec<RepositoryListEntry>,
    pub ignored_lines: u32,
    pub fingerprint: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RepositoryListPreview {
    pub exportable_count: u32,
    pub byte_count: u32,
    pub fingerprint: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RepositoryListExportResult {
    pub exported_count: u32,
    pub byte_count: u32,
    pub sha256: String,
}

fn selected_ids<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Vec<String>>, D::Error> {
    Vec::<String>::deserialize(d).map(Some)
}
