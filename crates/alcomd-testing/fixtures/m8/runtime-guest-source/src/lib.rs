//! Test-only component. Generated canonical ABI follows the frozen generator.
mod bindings {
    wit_bindgen::generate!({path: "../../../../../specs/extensions/wit/mcp-runtime-v1", world: "runtime-v1",generate_all,});
    #[cfg(target_arch = "wasm32")]
    use super::Guest;
    #[cfg(target_arch = "wasm32")]
    export!(Guest with_types_in self);
}
use bindings::alcomd::extension::types;
use bindings::alcomd::mcp_runtime::observations as host;
use bindings::exports::alcomd::extension::{guest_lifecycle, guest_ui as ui};
struct Guest;
impl guest_lifecycle::Guest for Guest {
    fn activate(_: types::ActivationContext) -> Result<(), types::ExtensionError> {
        Ok(())
    }
    fn deactivate(_: types::StopReason) -> Result<(), types::ExtensionError> {
        Ok(())
    }
}
fn document() -> ui::UiDocument {
    let text = match host::snapshot(Some(25)) {
        Ok(s) => format!(
            "runtime connections={} requests={} connectionsTracked={} requestsTracked={}",
            s.can_read_connections,
            s.can_read_requests,
            s.connections.map_or(0, |page| page.total_tracked),
            s.requests.map_or(0, |page| page.total_tracked)
        ),
        Err(e) => {
            if matches!(
                e.code,
                host::ErrorCode::PermissionDenied
            ) {
                "runtime_error=permission_denied".into()
            } else {
                format!("runtime_error={:?}", e.code)
            }
        }
    };
    ui::UiDocument {
        title: "Runtime test".into(),
        nodes: vec![
            ui::UiNode {
                node_id: "root".into(),
                parent_id: None,
                order: 0,
                payload: ui::NodePayload::Page(ui::PageNode {
                    title: "Runtime test".into(),
                }),
            },
            ui::UiNode {
                node_id: "facts".into(),
                parent_id: Some("root".into()),
                order: 0,
                payload: ui::NodePayload::Text(ui::TextNode {
                    text,
                    tone: ui::Tone::Neutral,
                }),
            },
        ],
    }
}
impl ui::Guest for Guest {
    fn open(_: String, _: String) -> ui::UiDocument {
        document()
    }
    fn refresh(_: String) -> ui::UiDocument {
        document()
    }
    fn dispatch(_: String, _: ui::UiAction) -> ui::UiDocument {
        document()
    }
    fn close(_: String) {}
}
