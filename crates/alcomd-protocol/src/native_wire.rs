use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::Deserialize;
use serde_json::Value;

/// The largest integer that all public RPC and MCP consumers represent exactly.
pub const MAX_WIRE_INTEGER: u64 = 9_007_199_254_740_991;

/// Whether every JSON number is in the range of losslessly interoperable integers.
/// Fractions within that range remain subject to their own schema.
#[must_use]
pub fn has_safe_wire_numbers(value: &Value) -> bool {
    match value {
        Value::Number(number) => number
            .as_f64()
            .is_some_and(|number| number.abs() <= MAX_WIRE_INTEGER as f64),
        Value::Array(items) => items.iter().all(has_safe_wire_numbers),
        Value::Object(fields) => fields.values().all(has_safe_wire_numbers),
        _ => true,
    }
}

/// Behavior shared by the public native RPC and language SDKs.
#[derive(Clone, Copy, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum NativeMethodKind {
    /// Read-only request.
    Read,
    /// Request which can change state.
    Write,
    /// Starts a dedicated event stream.
    Stream,
}

/// Runtime metadata from the public native method catalog.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeMethod {
    /// Whether the request is a read, write or subscription.
    pub kind: NativeMethodKind,
    /// Override for the default read deadline.
    pub read_deadline_seconds: Option<u64>,
}

/// Returns metadata only for methods advertised in the public native SDK.
#[must_use]
pub fn native_method(method: &str) -> Option<&'static NativeMethod> {
    #[derive(Deserialize)]
    struct Catalog {
        methods: BTreeMap<String, NativeMethod>,
    }

    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    CATALOG
        .get_or_init(|| {
            serde_json::from_str(include_str!(
                "../../../specs/rpc/native-sdk-v1.methods.json"
            ))
            .expect("checked-in native SDK method catalog")
        })
        .methods
        .get(method)
}

/// Identifies the public native handshake and catalog methods.
#[must_use]
pub fn is_public_native_method(method: &str) -> bool {
    method == crate::METHOD_SYSTEM_HELLO || native_method(method).is_some()
}
