use alcomd_application as app;
use alcomd_protocol as rpc;
use serde_json::{Value, json};

#[test]
fn one_handler_has_distinct_command_and_tool_names_and_no_privilege_metadata() {
    let declaration = json!({"name":"list_assets","title":"Assets","description":"Inspect paths",
        "handler":"inspect","inputSchema":{"type":"object","properties":{"path":{"type":"string"}},"required":["path"],"additionalProperties":false},"outputSchema":{"type":"object"}});
    let commands = app::CliCommandDeclarations::parse(
        &serde_json::to_vec(&json!({"version":1,"commands":[declaration]})).expect("valid fixture"),
    )
    .expect("valid fixture");
    let tools = app::ToolDeclarations::parse(
        &serde_json::to_vec(&json!({"version":1,"tools":[declaration]})).expect("valid fixture"),
    )
    .expect("valid fixture");
    assert_eq!(commands, tools);
    let ext = app::ToolOrigin {
        extension_id: "dev.example.sample".into(),
        package_digest: "a".repeat(64),
        version: "1.0.0".into(),
    };
    let descriptor = app::ToolDescriptor::extension(ext.clone(), &tools[0]).expect("valid fixture");
    assert_eq!(
        descriptor.name,
        format!(
            "alcomd_ext_{}_list_assets",
            &app::digest(ext.extension_id.as_bytes())[..20]
        )
    );
    assert_ne!(
        descriptor.name,
        app::tool_public_name("dev.example.other", "list_assets")
    );
    let wire = serde_json::to_value(descriptor).expect("valid fixture");
    assert!(wire.get("requiredPermissions").is_none());
    let schema = &wire["inputSchema"];
    for accepted in [
        json!({"path":"a"}),
        json!({"path":"a","idempotency_key":"request"}),
    ] {
        assert!(app::entry_value_matches(schema, &accepted))
    }
    for denied in [
        json!({}),
        json!({"path":42}),
        json!({"path":"a","idempotency_key":""}),
        json!({"path":"a","principalId":"other"}),
    ] {
        assert!(!app::entry_value_matches(schema, &denied))
    }
}
#[test]
fn each_client_entry_exposes_durable_multi_task_outcomes() {
    let result = json!({"data":null,"executionId":"8afb9fd9-686e-46be-8b2e-1133aaf0325b","operationIds":["32596899-ee11-406a-8753-9970f4138454","e9c7ea7c-ecc2-445f-b609-d77f07d181e2"],"replayed":true,"error":"write_outcome_unknown"});
    let typed: rpc::ExtensionMcpToolsCallResult =
        serde_json::from_value(result.clone()).expect("valid fixture");
    assert_eq!(typed.operation_ids.len(), 2);
    assert_eq!(serde_json::to_value(typed).expect("valid fixture"), result);
    let schemas: [Value; 2] = [
        include_str!("../../../specs/rpc/m8-extension-tools-v1.schema.json"),
        include_str!("../../../specs/rpc/extension-cli-commands-v1.schema.json"),
    ]
    .map(|s| serde_json::from_str(s).expect("valid fixture"));
    assert_eq!(
        schemas[0]["$defs"]["callResult"],
        schemas[1]["$defs"]["invokeResult"]
    );
}
