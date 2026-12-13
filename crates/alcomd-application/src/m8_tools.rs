//! Shared static extension declarations and native tool catalog.
use crate::{AccessContext, Permission};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
pub const MCP_TOOLS_BYTES: usize = 65_536;
pub const CLI_COMMANDS_PATH: &str = "cli/commands.json";
pub const MCP_TOOLS_PATH: &str = "mcp/tools.json";
pub const PAGES_PATH: &str = "ui/pages.json";

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolEffect {
    Pure,
    Read,
    Plan,
    Apply,
    Cancel,
}
impl ToolEffect {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pure => "pure",
            Self::Read => "read",
            Self::Plan => "plan",
            Self::Apply => "apply",
            Self::Cancel => "cancel",
        }
    }

    pub fn writes(self) -> bool {
        matches!(self, Self::Plan | Self::Apply | Self::Cancel)
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ToolDeclaration {
    pub name: String,
    pub title: String,
    pub description: String,
    pub input_schema: Value,
    pub output_schema: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handler: Option<String>,
}

pub fn valid_entry_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 32
        && name
            .bytes()
            .enumerate()
            .all(|(i, b)| b.is_ascii_lowercase() || (i > 0 && (b.is_ascii_digit() || b == b'_')))
}

impl ToolDeclaration {
    pub fn validate(&self) -> Result<(), ToolError> {
        if !valid_entry_name(&self.name)
            || self
                .handler
                .as_deref()
                .is_some_and(|v| !valid_entry_name(v))
            || self.title.trim().is_empty()
            || self.title.len() > 256
            || self.description.len() > 2048
            || self
                .title
                .chars()
                .chain(self.description.chars())
                .any(char::is_control)
            || self.input_schema["type"] != "object"
            || self.output_schema["type"] != "object"
            || self.input_schema["properties"]
                .get("catalog_fingerprint")
                .is_some()
            || self.input_schema["properties"]
                .get("idempotency_key")
                .is_some()
            || !valid_entry_schema(&self.input_schema, 0)
            || !valid_entry_schema(&self.output_schema, 0)
        {
            return Err(ToolError::InvalidInput);
        }
        Ok(())
    }

    pub fn public_input_schema(&self) -> Value {
        let mut schema = self.input_schema.clone();
        schema["properties"]["idempotency_key"] =
            json!({"type":"string","minLength":1,"maxLength":128});
        schema
    }
}

/// A closed, non-recursive-reference subset. Unsupported constraints must not silently disappear.
fn valid_entry_schema(schema: &Value, depth: usize) -> bool {
    let Some(obj) = schema.as_object() else {
        return false;
    };
    let Some(kind) = schema["type"].as_str() else {
        return false;
    };
    if depth > 12
        || obj.keys().any(|k| match k.as_str() {
            "type" | "enum" => false,
            "title" | "description" => !schema[k].is_string(),
            "properties" | "additionalProperties" | "required" => kind != "object",
            "items" | "minItems" | "maxItems" => kind != "array",
            "minLength" | "maxLength" => kind != "string",
            "minimum" | "maximum" => !matches!(kind, "integer" | "number"),
            _ => true,
        })
        || [
            ("minimum", "maximum"),
            ("minItems", "maxItems"),
            ("minLength", "maxLength"),
        ]
        .iter()
        .any(|&(min, max)| {
            schema[min]
                .as_f64()
                .zip(schema[max].as_f64())
                .is_some_and(|(a, b)| a > b)
        })
    {
        return false;
    }
    if ["minItems", "maxItems", "minLength", "maxLength"]
        .iter()
        .any(|&k| obj.get(k).is_some_and(|v| v.as_u64().is_none()))
        || ["minimum", "maximum"]
            .iter()
            .any(|&k| obj.get(k).is_some_and(|v| !v.is_number()))
        || obj
            .get("enum")
            .is_some_and(|v| v.as_array().is_none_or(Vec::is_empty))
    {
        return false;
    }
    match schema["type"].as_str() {
        Some("object") => {
            let props = schema["properties"].as_object();
            obj.get("additionalProperties")
                .is_none_or(Value::is_boolean)
                && obj.get("properties").is_none_or(|_| {
                    props.is_some_and(|p| {
                        p.len() <= 128 && p.values().all(|v| valid_entry_schema(v, depth + 1))
                    })
                })
                && obj.get("required").is_none_or(|v| {
                    v.as_array().is_some_and(|items| {
                        let mut names = std::collections::HashSet::new();
                        items.iter().all(|k| {
                            if !names.insert(k) {
                                return false;
                            }
                            k.as_str()
                                .is_some_and(|name| props.is_some_and(|p| p.contains_key(name)))
                        })
                    })
                })
        }
        Some("array") => valid_entry_schema(&schema["items"], depth + 1),
        Some("string" | "integer" | "number" | "boolean" | "null") => true,
        _ => false,
    }
}

pub fn entry_value_matches(schema: &Value, value: &Value) -> bool {
    if schema["enum"]
        .as_array()
        .is_some_and(|set| !set.contains(value))
    {
        return false;
    }
    let length_ok = |n: usize, min: &str, max: &str| {
        schema[min].as_u64().is_none_or(|v| n as u64 >= v)
            && schema[max].as_u64().is_none_or(|v| n as u64 <= v)
    };
    match schema["type"].as_str() {
        Some("object") => value.as_object().is_some_and(|map| {
            schema["required"].as_array().is_none_or(|keys| {
                keys.iter()
                    .all(|k| k.as_str().is_some_and(|n| map.contains_key(n)))
            }) && map.iter().all(|(k, v)| {
                schema["properties"].get(k).map_or_else(
                    || schema["additionalProperties"] != false,
                    |child| entry_value_matches(child, v),
                )
            })
        }),
        Some("array") => value.as_array().is_some_and(|items| {
            length_ok(items.len(), "minItems", "maxItems")
                && items
                    .iter()
                    .all(|v| entry_value_matches(&schema["items"], v))
        }),
        Some("string") => value
            .as_str()
            .is_some_and(|s| length_ok(s.chars().count(), "minLength", "maxLength")),
        Some("integer" | "number") => value.as_f64().is_some_and(|n| {
            (schema["type"] == "number" || value.is_i64() || value.is_u64())
                && schema["minimum"].as_f64().is_none_or(|m| n >= m)
                && schema["maximum"].as_f64().is_none_or(|m| n <= m)
        }),
        Some("boolean") => value.is_boolean(),
        Some("null") => value.is_null(),
        _ => false,
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolDeclarations {
    pub version: u32,
    pub tools: Vec<ToolDeclaration>,
}
impl ToolDeclarations {
    pub fn parse(bytes: &[u8]) -> Result<Vec<ToolDeclaration>, ToolError> {
        if bytes.len() > MCP_TOOLS_BYTES {
            return Err(ToolError::ResourceLimit);
        }
        let value: Self = serde_json::from_slice(bytes).map_err(|_| ToolError::InvalidInput)?;
        validate_declarations(value.version, value.tools)
    }
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CliCommandDeclarations {
    pub version: u32,
    pub commands: Vec<ToolDeclaration>,
}
impl CliCommandDeclarations {
    pub fn parse(bytes: &[u8]) -> Result<Vec<ToolDeclaration>, ToolError> {
        if bytes.len() > MCP_TOOLS_BYTES {
            return Err(ToolError::ResourceLimit);
        }
        let value: Self = serde_json::from_slice(bytes).map_err(|_| ToolError::InvalidInput)?;
        validate_declarations(value.version, value.commands)
    }
}
fn validate_declarations(
    version: u32,
    declarations: Vec<ToolDeclaration>,
) -> Result<Vec<ToolDeclaration>, ToolError> {
    if version != 1 || declarations.is_empty() || declarations.len() > 32 {
        return Err(ToolError::InvalidInput);
    }
    let mut names = std::collections::HashSet::new();
    for declaration in &declarations {
        declaration.validate()?;
        if !names.insert(&declaration.name) {
            return Err(ToolError::InvalidInput);
        }
    }
    Ok(declarations)
}
pub fn tool_public_name(extension: &str, local: &str) -> String {
    format!(
        "alcomd_ext_{}_{}",
        &digest(extension.as_bytes())[..20],
        local
    )
}
pub fn digest(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ToolOrigin {
    pub extension_id: String,
    pub package_digest: String,
    pub version: String,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ToolDescriptor {
    pub name: String,
    pub title: String,
    pub description: String,
    pub input_schema: Value,
    pub output_schema: Value,
    pub effect: ToolEffect,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub required_permissions: Vec<String>,
    pub origin: Option<ToolOrigin>,
}

impl ToolDescriptor {
    pub fn extension(origin: ToolOrigin, tool: &ToolDeclaration) -> Result<Self, ToolError> {
        tool.validate()?;
        Ok(Self {
            name: tool_public_name(&origin.extension_id, &tool.name),
            title: format!("{} · {}", origin.extension_id, tool.title),
            description: tool.description.clone(),
            input_schema: tool.public_input_schema(),
            output_schema: json!({"type":"object","properties":{"data":{"anyOf":[tool.output_schema,{"type":"null"}]},"executionId":{"type":"string"},"operationIds":{"type":"array","items":{"type":"string"}},"replayed":{"type":"boolean"},"error":{"type":["string","null"]}},"additionalProperties":false}),
            effect: ToolEffect::Apply,
            required_permissions: Vec::new(),
            origin: Some(origin),
        })
    }
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ToolCatalogRequest {
    pub name: Option<String>,
    pub cursor: Option<String>,
    pub limit: Option<u32>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCatalogPage {
    pub tools: Vec<ToolDescriptor>,
    pub next_cursor: Option<String>,
    pub catalog_fingerprint: String,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ToolCallRequest {
    pub name: String,
    pub arguments: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub catalog_fingerprint: Option<String>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCallResult {
    pub data: Value,
    pub execution_id: String,
    pub operation_ids: Vec<String>,
    pub replayed: bool,
    pub error: Option<ToolError>,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolError {
    InvalidInput,
    PermissionDenied,
    RevisionConflict,
    IdempotencyConflict,
    ResourceLimit,
    Unavailable,
    ProviderUnavailable,
    OutputInvalid,
    InProgress,
    Interrupted,
    WriteOutcomeUnknown,
}
impl std::fmt::Display for ToolError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Extension tool request failed: {self:?}")
    }
}
impl std::error::Error for ToolError {}

#[derive(Clone)]
pub enum ToolAuthentication {
    Native(AccessContext),
    LocalMcp,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExtensionEntryKind {
    Mcp,
    Cli,
    Page,
}
impl ExtensionEntryKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Mcp => "mcp",
            Self::Cli => "cli",
            Self::Page => "page",
        }
    }
}
pub fn require_tool_permissions(
    access: &AccessContext,
    permissions: &[String],
) -> Result<(), ToolError> {
    for name in permissions {
        let permission: Permission =
            serde_json::from_value(json!(name)).map_err(|_| ToolError::PermissionDenied)?;
        access
            .require(permission)
            .map_err(|_| ToolError::PermissionDenied)?;
    }
    Ok(())
}

impl ToolAuthentication {
    pub fn access(&self) -> AccessContext {
        match self {
            Self::Native(access) => access.clone(),
            Self::LocalMcp => AccessContext::local_mcp(),
        }
    }

    pub fn binding(&self) -> String {
        digest(self.access().principal().as_str().as_bytes())
    }
}

pub fn encode_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub fn tool_cursor_mac(key: &[u8; 32], message: &[u8]) -> String {
    use hmac::{Hmac, KeyInit, Mac};

    let mut mac = Hmac::<Sha256>::new_from_slice(key).expect("valid HMAC key");
    mac.update(message);
    encode_hex(&mac.finalize().into_bytes())
}
pub fn tool_request_fingerprint(name: &str, arguments: &Value) -> Result<String, ToolError> {
    fn canonical(value: &Value) -> Value {
        match value {
            Value::Object(object) => {
                let mut entries = object.iter().collect::<Vec<_>>();
                entries.sort_by(|a, b| a.0.cmp(b.0));
                Value::Object(
                    entries
                        .into_iter()
                        .map(|(k, v)| (k.clone(), canonical(v)))
                        .collect(),
                )
            }
            Value::Array(items) => Value::Array(items.iter().map(canonical).collect()),
            other => other.clone(),
        }
    }
    serde_json::to_vec(&(name, canonical(arguments)))
        .map(|bytes| digest(&bytes))
        .map_err(|_| ToolError::InvalidInput)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tables_validate_both_directions_and_reject_unknown_keywords() {
        let schema = json!({"type":"object","required":["rows"],"properties":{"rows":{"type":"array","maxItems":2,"items":{"type":"integer","minimum":0}}},"additionalProperties":false});
        for invalid in [
            json!({"type":"integer","maxLength":1}),
            json!({"type":"string","minLength":10,"maxLength":2}),
            json!({"type":"object","properties":{"a":{"type":"string"}},"required":["a","a"]}),
            json!({"type":"null","title":1}),
        ] {
            assert!(!valid_entry_schema(&invalid, 0));
        }
        assert!(valid_entry_schema(&schema, 0));
        assert!(entry_value_matches(&schema, &json!({"rows":[1,2]})));
        for invalid in [
            json!({}),
            json!({"rows":[-1]}),
            json!({"rows":[0,0,0]}),
            json!({"rows":[],"bad":true}),
        ] {
            assert!(!entry_value_matches(&schema, &invalid));
        }
        assert!(!valid_entry_schema(
            &json!({"type":"string","unknown":1}),
            0
        ));
        assert_ne!(
            tool_public_name("dev.example.a", "read"),
            tool_public_name("dev.example.b", "read")
        );
        assert!(tool_public_name("dev.example.a", &"x".repeat(32)).len() <= 64);
        assert_eq!(
            tool_request_fingerprint("x", &json!({"a":1,"b":2})),
            tool_request_fingerprint("x", &json!({"b":2,"a":1}))
        );
    }
}
