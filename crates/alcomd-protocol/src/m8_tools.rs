//! Extension tool catalogue and calls; no caller-supplied authority.
use serde::{Deserialize, Serialize};
use serde_json::Value;
pub const CAPABILITY_MCP_EXTENSION_TOOLS_V1: &str = "mcp.extension-tools.v1";
pub const CAPABILITY_MCP_TOOLS_NOTIFICATIONS_V1: &str = "mcp.tools.notifications.v1";
pub const METHOD_MCP_TOOLS_CATALOG: &str = "mcp.tools.catalog";
pub const METHOD_EXTENSION_MCP_TOOLS_CALL: &str = "extensions.mcpTools.call";
pub const CAPABILITY_EXTENSION_CLI_COMMANDS_V1: &str = "extensions.cli-commands.v1";
pub const METHOD_EXTENSIONS_CLI_COMMANDS_LIST: &str = "extensions.cliCommands.list";
pub const METHOD_EXTENSIONS_CLI_COMMANDS_INVOKE: &str = "extensions.cliCommands.invoke";
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExtensionCliCommandsListParams {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extension_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionCliCommandsListResult {
    pub commands: Vec<McpToolDescriptor>,
    pub next_cursor: Option<String>,
    pub catalog_fingerprint: String,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExtensionCliCommandsInvokeParams {
    pub extension_id: String,
    pub name: String,
    pub arguments: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub catalog_fingerprint: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct McpToolsCatalogParams {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct McpToolsCatalogResult {
    pub tools: Vec<McpToolDescriptor>,
    pub next_cursor: Option<String>,
    pub catalog_fingerprint: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct McpToolDescriptor {
    pub name: String,
    pub title: String,
    pub description: String,
    pub input_schema: Value,
    pub output_schema: Value,
    pub effect: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub required_permissions: Vec<String>,
    pub origin: Option<McpToolOrigin>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct McpToolOrigin {
    pub extension_id: String,
    pub package_digest: String,
    pub version: String,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExtensionMcpToolsCallParams {
    pub name: String,
    pub arguments: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub catalog_fingerprint: Option<String>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExtensionMcpToolsCallResult {
    pub data: Value,
    pub execution_id: String,
    pub operation_ids: Vec<String>,
    pub replayed: bool,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct McpToolPreview {
    pub name: String,
    pub title: String,
    pub description: String,
    pub input_schema: Value,
    pub output_schema: Value,
}

/// Native capabilities required by the named extension-management tools.
pub fn mcp_extension_management_capability(name: &str) -> Option<&'static str> {
    Some(match name {
        "alcomd_install_extension"
        | "alcomd_update_extension"
        | "alcomd_plan_extension_update"
        | "alcomd_apply_extension_update"
        | "alcomd_list_extensions"
        | "alcomd_get_extension"
        | "alcomd_plan_extension_install"
        | "alcomd_apply_extension_install"
        | "alcomd_enable_extension"
        | "alcomd_disable_extension"
        | "alcomd_plan_extension_uninstall"
        | "alcomd_apply_extension_uninstall" => crate::CAPABILITY_EXTENSIONS_LIFECYCLE_V1,
        "alcomd_check_extension_update"
        | "alcomd_inspect_extension_source"
        | "alcomd_plan_extension_install_from_source" => {
            crate::CAPABILITY_EXTENSIONS_REMOTE_INSTALL_V1
        }
        _ => return None,
    })
}

/// Copy the definitions reachable from one advertised tool schema so a catalogue
/// page stays bounded as independently published tools are added.
pub fn mcp_tool_schema(
    schema: &serde_json::Value,
    contract: &serde_json::Value,
) -> serde_json::Value {
    use serde_json::Value;
    fn references(value: &Value, pending: &mut Vec<String>) {
        match value {
            Value::Object(object) => {
                if let Some(path) = object
                    .get("$ref")
                    .and_then(Value::as_str)
                    .and_then(|reference| reference.strip_prefix("#/$defs/"))
                {
                    let key = path.split('/').next().unwrap_or_default();
                    pending.push(key.replace("~1", "/").replace("~0", "~"));
                }
                for child in object.values() {
                    references(child, pending);
                }
            }
            Value::Array(values) => {
                for value in values {
                    references(value, pending);
                }
            }
            _ => {}
        }
    }
    let mut bound = schema.clone();
    let embedded = bound
        .as_object_mut()
        .and_then(|object| object.remove("$defs"));
    let definitions = embedded.as_ref().unwrap_or(&contract["$defs"]);
    let mut selected = serde_json::Map::new();
    let mut pending = Vec::new();
    references(&bound, &mut pending);
    while let Some(key) = pending.pop() {
        if selected.contains_key(&key) {
            continue;
        }
        if let Some(child) = definitions.get(&key) {
            references(child, &mut pending);
            selected.insert(key, child.clone());
        }
    }
    if !selected.is_empty() {
        bound["$defs"] = Value::Object(selected);
    }
    bound
}

/// Static display hints only. Core still determines which tools the caller may see.
#[must_use]
pub fn builtin_tool_annotations(name: &str) -> Option<serde_json::Value> {
    let hints = crate::embedded::HINTS;
    let index = hints.binary_search_by_key(&name, |(key, _)| *key).ok()?;
    let [read_only, destructive, idempotent, open_world] = hints[index].1;
    Some(serde_json::json!({
        "readOnlyHint": read_only,
        "destructiveHint": destructive,
        "idempotentHint": idempotent,
        "openWorldHint": open_world,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn absent_catalogue_filters_are_omitted_and_authority_fields_are_rejected() {
        assert_eq!(
            serde_json::to_value(McpToolsCatalogParams::default()).expect("catalogue params"),
            serde_json::json!({})
        );
        assert!(
            serde_json::from_value::<ExtensionMcpToolsCallParams>(serde_json::json!({
                "name":"example", "arguments":{}, "principalId":"builtin:local-owner"
            }))
            .is_err()
        );
    }
}
