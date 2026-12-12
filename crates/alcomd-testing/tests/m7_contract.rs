use alcomd_protocol::PageNode;
use serde_json::{Value, json};

#[test]
fn neutral_page_contract_exercises_every_component_and_closed_fields() {
    let schema: Value = serde_json::from_str(include_str!(
        "../../../specs/rpc/extension-pages.schema.json"
    ))
    .expect("valid fixture");
    let fixtures: Value = serde_json::from_str(include_str!("../fixtures/m7/extension-page.json"))
        .expect("valid fixture");
    let all = schema["$defs"]["node"]["oneOf"].as_array().expect("array");
    assert_eq!(fixtures.as_array().expect("array").len(), all.len());
    for kind in all {
        let name = &kind["properties"]["type"]["const"];
        let source = fixtures
            .as_array()
            .expect("array")
            .iter()
            .find(|node| node["type"] == *name)
            .expect("valid fixture");
        assert_eq!(kind["additionalProperties"], false);
        let parsed: PageNode = serde_json::from_value(source.clone()).expect("valid fixture");
        assert_eq!(
            serde_json::to_value(parsed).expect("valid fixture"),
            *source
        );
        let mut forged = source.clone();
        forged["script"] = json!("unapproved");
        assert!(serde_json::from_value::<PageNode>(forged).is_err());
        for key in kind["required"].as_array().expect("array") {
            let mut broken = source.clone();
            broken
                .as_object_mut()
                .expect("object")
                .remove(key.as_str().expect("text"));
            assert!(
                serde_json::from_value::<PageNode>(broken).is_err(),
                "{name} {key}"
            );
        }
    }
}
#[test]
fn all_page_rpcs_bind_the_route_and_only_dispatch_commits_a_revision() {
    let schema: Value = serde_json::from_str(include_str!(
        "../../../specs/rpc/extension-pages.schema.json"
    ))
    .expect("valid fixture");
    let defs = &schema["$defs"];
    for m in [
        "openParams",
        "dispatchParams",
        "refreshParams",
        "closeParams",
    ] {
        let args = defs[m]["required"].as_array().expect("array");
        assert!(args.contains(&json!("extensionId")) && args.contains(&json!("pageId")));
        assert_eq!(args.contains(&json!("sessionId")), m != "openParams");
        assert_eq!(
            args.contains(&json!("expectedRevision")),
            m == "dispatchParams"
        );
        assert_eq!(
            args.contains(&json!("idempotencyKey")),
            m == "dispatchParams"
        );
    }
}
