//! Derive runtime metadata from the checked-in v1 contracts.
use serde_json::Value;
use std::{collections::BTreeMap, env, fmt::Write, fs, path::PathBuf};

const SCHEMAS: &[&str] = &[
    "package-removal",
    "ai-clients",
    "desktop-actions",
    "environment",
    "operations",
    "project-workflows",
    "project-inventory",
    "template-edit",
    "extensions",
    "project-catalog",
    "package-catalog-plan",
];

fn contract(name: &str) -> Value {
    let path = format!("../../specs/{name}");
    println!("cargo:rerun-if-changed={path}");
    let data = fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    serde_json::from_slice(&data).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn native(output: &mut String) {
    let catalog = contract("rpc/native-sdk-v1.methods.json");
    let methods = catalog["methods"].as_object().expect("native methods");
    output.push_str("pub(super) static METHODS: &[(&str, crate::NativeMethod)] = &[\n");
    for (name, method) in methods.iter().collect::<BTreeMap<_, _>>() {
        let kind = match method["kind"].as_str() {
            Some("read") => "Read",
            Some("write") => "Write",
            Some("stream") => "Stream",
            _ => panic!("unknown method kind for {name}"),
        };
        let deadline = method
            .get("readDeadlineSeconds")
            .map(|v| v.as_u64().expect("read deadline"));
        writeln!(output, "({name:?},crate::NativeMethod{{kind:crate::NativeMethodKind::{kind},read_deadline_seconds:{deadline:?}}}),").expect("method row");
    }
    output.push_str("];\n");
    let profiles = catalog["errorProfiles"]
        .as_object()
        .expect("native error profiles");
    output.push_str("pub(super) static ERRORS: &[(&str, &[&str])] = &[\n");
    for (name, profile) in profiles.iter().collect::<BTreeMap<_, _>>() {
        let codes: Vec<&str> = profile
            .as_array()
            .expect("error codes")
            .iter()
            .map(|v| v.as_str().expect("error code"))
            .collect();
        writeln!(output, "({name:?},&{codes:?}),").expect("error profile");
    }
    output.push_str("];\n");
}

fn hints(tool: &Value) -> [bool; 4] {
    let read = match tool["effect"].as_str() {
        Some("read") => true,
        Some("apply" | "plan") => false,
        None if tool.get("annotations").is_some() => false,
        _ => panic!("invalid tool effect for {}", tool["name"]),
    };
    let Some(annotations) = tool.get("annotations") else {
        return [read, false, read, false];
    };
    let fields = [
        "readOnlyHint",
        "destructiveHint",
        "idempotentHint",
        "openWorldHint",
    ];
    assert_eq!(
        annotations.as_object().expect("tool annotations").len(),
        fields.len(),
        "review the generated hints for {}",
        tool["name"]
    );
    fields.map(|key| annotations[key].as_bool().expect("boolean tool hint"))
}

fn main() {
    let mut output = String::new();
    native(&mut output);
    let mut tools = BTreeMap::new();
    for &name in SCHEMAS {
        let schema = contract(&format!("mcp/{name}-v1.schema.json"));
        let symbol = name.replace('-', "_").to_ascii_uppercase();
        let compact = serde_json::to_string(&schema).expect("embedded MCP schema");
        writeln!(output, "pub const {symbol}: &str = {compact:?};").expect("schema constant");
        for tool in schema["x-alcomd-tools"].as_array().expect("MCP tools") {
            let id = tool["name"].as_str().expect("tool name").to_owned();
            assert!(
                tools.insert(id.clone(), hints(tool)).is_none(),
                "duplicate tool {id}"
            );
        }
    }
    output.push_str("pub(super) static HINTS: &[(&str, [bool; 4])] = &[\n");
    for (id, values) in tools {
        writeln!(output, "({id:?},{values:?}),").expect("tool hints");
    }
    output.push_str("];\n");
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo output directory"));
    fs::write(out.join("contracts.rs"), output).expect("write contract metadata");
}
