use alcomd_application::{AccessContext, Permission, PrincipalId};

const DAEMON_RUNTIME: &str = include_str!("../../../apps/alcomd-core/src/m6_runtime.rs");
const RPC_M7: &str = include_str!("../../../apps/alcomd-core/src/m7_rpc.rs");

#[test]
fn entry_association_does_not_replace_business_owner_checks() {
    let access = AccessContext::new(
        PrincipalId::parse("client:m7-security").expect("valid fixture"),
        [Permission::ProjectsRead],
    );
    assert!(access.require(Permission::ProjectsRead).is_ok());
    assert!(access.require(Permission::PackagesManage).is_err());
    assert!(access.require(Permission::UnityRead).is_err());
    assert_ne!(
        AccessContext::local_mcp().principal(),
        AccessContext::local_owner().principal()
    );
    let callback: serde_json::Value = serde_json::from_str(include_str!(
        "../../../specs/extensions/native-protocol-v1.schema.json"
    ))
    .expect("valid fixture");
    let fields = callback["$defs"]["coreRequest"]["properties"]
        .as_object()
        .expect("object");
    assert_eq!(fields.len(), 4);
    for name in ["callId", "stepId", "method", "params"] {
        assert!(fields.contains_key(name))
    }
}
#[test]
fn unrecognized_payload_cannot_replace_route_or_principal() {
    use alcomd_protocol::{ExtensionPagesDispatchParams, ExtensionPagesOpenParams};
    use serde_json::json;
    let mut value = json!({"extensionId":"dev.test.example","pageId":"first","locale":"zh-CN"});
    assert!(serde_json::from_value::<ExtensionPagesOpenParams>(value.clone()).is_ok());
    value["principalId"] = json!("another");
    assert!(serde_json::from_value::<ExtensionPagesOpenParams>(value).is_err());
    let mut dispatch = json!({"extensionId":"dev.test.example","pageId":"first","sessionId":"one","action":"load","values":{},"expectedRevision":1,"idempotencyKey":"stable"});
    assert!(serde_json::from_value::<ExtensionPagesDispatchParams>(dispatch.clone()).is_ok());
    dispatch["executionId"] = json!("forged");
    assert!(serde_json::from_value::<ExtensionPagesDispatchParams>(dispatch).is_err());
}

#[test]
fn sensitive_ui_payload_has_no_production_logging_sink() {
    for source in [RPC_M7, DAEMON_RUNTIME] {
        for forbidden_sink in [
            "println!(",
            "eprintln!(",
            "tracing::trace!(",
            "tracing::debug!(",
            "tracing::info!(",
            "tracing::warn!(",
            "tracing::error!(",
            "log::",
        ] {
            assert!(
                !source.contains(forbidden_sink),
                "Page production path contains raw-capable logging sink {forbidden_sink}"
            );
        }
    }
    assert!(RPC_M7.contains("sessions.lock().await.remove(&s.id)"));
    assert!(DAEMON_RUNTIME.contains("std::io::sink()"));
}
