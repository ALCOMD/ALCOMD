use serde::{Deserialize, Serialize};

pub const CAPABILITY_CLIENTS_CONNECTIONS_V1: &str = "clients.connections.v1";
pub const METHOD_CLIENT_CONNECTIONS_LIST: &str = "clients.connections.list";
pub const CAPABILITY_CLIENTS_CATALOG_V1: &str = "clients.catalog.v1";
pub const METHOD_CLIENT_CATALOG_DECLARE: &str = "clients.catalog.declare";
pub const METHOD_CLIENT_CATALOG_LIST: &str = "clients.catalog.list";
pub const CLIENT_CATALOG_MAX_ENTRIES: usize = 4096;
pub const CLIENT_CATALOG_MAX_NAME_BYTES: usize = 128;

impl crate::RpcError {
    pub fn client_connections_stale() -> Self {
        Self::simple(
            "client_connections_stale",
            "The Core instance or connection snapshot cursor has expired.",
        )
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ClientConnectionsListParams {
    #[serde(
        default,
        deserialize_with = "crate::deserialize_optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub cursor: Option<String>,
    #[serde(
        default,
        deserialize_with = "crate::deserialize_optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub limit: Option<u32>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ClientConnectionSummary {
    pub connection_id: String,
    pub connected_at_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_name: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ClientConnectionsListResult {
    pub core_instance_id: String,
    pub items: Vec<ClientConnectionSummary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
    pub coverage_incomplete: bool,
}

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ClientCatalogKind {
    Native,
    Ai,
}

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ClientCatalogTransport {
    Ipc,
    Stdio,
    Http,
    Https,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ClientCatalogStatus {
    Offline,
    Connecting,
    Idle,
    Connected,
    Active,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ClientCatalogListParams {
    #[serde(
        default,
        deserialize_with = "crate::deserialize_optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub kind: Option<ClientCatalogKind>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ClientCatalogEntry {
    pub kind: ClientCatalogKind,
    #[serde(
        default,
        deserialize_with = "crate::deserialize_optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub client_name: Option<String>,
    pub transports: Vec<ClientCatalogTransport>,
    pub status: ClientCatalogStatus,
    pub connection_count: u32,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ClientCatalogListResult {
    pub items: Vec<ClientCatalogEntry>,
    pub coverage_incomplete: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClientCatalogDeclareParams {
    pub installed: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClientCatalogDeclareResult {
    pub registered: bool,
}
