use serde::{Deserialize, Serialize};

pub const CAPABILITY_CLIENTS_CONNECTIONS_V1: &str = "clients.connections.v1";
pub const METHOD_CLIENT_CONNECTIONS_LIST: &str = "clients.connections.list";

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
