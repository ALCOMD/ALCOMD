//! Client-independent declarations and page sessions.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExtensionRunMode {
    Resource,
    OnDemand,
    FollowCore,
    FollowGui,
    FollowCli,
    FollowMcp,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExtensionDataChoice {
    Reuse,
    Fresh,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExtensionPlanUpdateParams {
    pub extension_id: String,
    pub expected_revision: u64,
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
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UnitySessionsCurrentParams {}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UnitySession {
    pub project_id: String,
    pub started_at_ms: u64,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UnitySessionsCurrentResult {
    pub editor_count: u32,
    pub current_session: Option<UnitySession>,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExtensionPageDeclaration {
    pub id: String,
    pub title: String,
    pub components: Vec<String>,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExtensionPagesOpenParams {
    pub extension_id: String,
    pub page_id: String,
    pub locale: String,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExtensionPagesRefreshParams {
    pub extension_id: String,
    pub page_id: String,
    pub session_id: String,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExtensionPagesCloseParams {
    pub extension_id: String,
    pub page_id: String,
    pub session_id: String,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExtensionPagesCloseResult {
    pub closed: bool,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExtensionPagesDispatchParams {
    pub extension_id: String,
    pub page_id: String,
    pub session_id: String,
    pub expected_revision: u64,
    pub action: String,
    pub values: BTreeMap<String, Value>,
    pub idempotency_key: String,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExtensionPageResult {
    pub extension_id: String,
    pub page_id: String,
    pub session_id: String,
    pub revision: u64,
    pub nodes: Vec<PageNode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub operation_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum PageNode {
    Section {
        id: String,
        title: String,
        children: Vec<PageNode>,
    },
    Form {
        id: String,
        children: Vec<PageNode>,
    },
    Text {
        id: String,
        text: String,
    },
    Button {
        id: String,
        label: String,
        action: String,
        #[serde(default)]
        disabled: bool,
    },
    Input {
        id: String,
        label: String,
        value: String,
        #[serde(default)]
        required: bool,
    },
    Checkbox {
        id: String,
        label: String,
        checked: bool,
    },
    File {
        id: String,
        label: String,
        value: String,
        #[serde(default)]
        extensions: Vec<String>,
    },
    Table {
        id: String,
        columns: Vec<String>,
        rows: Vec<Vec<String>>,
        #[serde(skip_serializing_if = "Option::is_none")]
        previous_action: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        next_action: Option<String>,
    },
    Detail {
        id: String,
        label: String,
        value: String,
    },
    Progress {
        id: String,
        label: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        value: Option<f64>,
    },
    Error {
        id: String,
        text: String,
    },
}
