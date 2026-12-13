use alcomd_application as app;
use serde_json::Value;

#[test]
fn native_observations_are_bounded_and_separate_from_private_transport_reporting() {
    let runtime: Value = serde_json::from_str(include_str!(
        "../../../specs/rpc/m8-mcp-runtime-v1.schema.json"
    ))
    .expect("valid fixture");
    let transport: Value = serde_json::from_str(include_str!(
        "../../../specs/rpc/m8-mcp-transport-v1.schema.json"
    ))
    .expect("valid fixture");
    let sdk: Value = serde_json::from_str(include_str!(
        "../../../specs/rpc/native-sdk-v1.methods.json"
    ))
    .expect("valid fixture");
    let methods = &sdk["methods"];
    assert_eq!(runtime["x-max-serialized-bytes"], app::MCP_RUNTIME_BYTES);
    assert_eq!(app::MCP_TRANSPORT_BYTES, 65536);
    assert_eq!(app::MCP_TRANSPORT_ROWS, 4096);
    assert_eq!(app::MCP_RUNTIME_CONNECTION_LIMIT, 4096);
    assert!(transport["x-methods"]["mcp.transport.report"].is_object());
    assert!(methods.get("mcp.transport.report").is_none());
    for method in ["mcp.runtime.snapshot", "mcp.transport.snapshot"] {
        assert_eq!(methods[method]["kind"], "read");
        for forbidden in [
            "authorization",
            "token",
            "password",
            "credentials",
            "arguments",
            "headers",
        ] {
            for schema in [&runtime, &transport] {
                for definition in schema["$defs"].as_object().expect("object").values() {
                    assert!(definition["properties"].get(forbidden).is_none());
                }
            }
        }
    }
}
