//! Read-only projection of live native IPC connections.

use crate::{
    Applications, ConnectionState, DispatchAction, error_action, require_capability, success_action,
};
use alcomd_application as app;
use alcomd_protocol as rpc;
use serde_json::json;

pub(super) fn dispatch(
    request: rpc::RequestEnvelope,
    state: &ConnectionState,
    apps: &Applications,
    access: &app::AccessContext,
) -> DispatchAction {
    if request.method != rpc::METHOD_CLIENT_CONNECTIONS_LIST {
        return error_action(Some(request.id), rpc::RpcError::method_not_found(), false);
    }
    if let Some(error) =
        require_capability(&request.id, state, rpc::CAPABILITY_CLIENTS_CONNECTIONS_V1)
    {
        return error;
    }
    let Ok(params) = serde_json::from_value::<rpc::ClientConnectionsListParams>(request.params)
    else {
        return error_action(Some(request.id), rpc::RpcError::invalid_request(), false);
    };

    let registry = &apps.client_registry;
    match registry.list(access, params.cursor.as_deref(), params.limit) {
        Ok((items, next)) => {
            let mut value = json!({
                "coreInstanceId": registry.core_instance_id,
                "items": items,
                "coverageIncomplete": false
            });
            if let Some(cursor) = next {
                value["nextCursor"] = json!(cursor);
            }
            success_action(request.id, value, None)
        }
        Err(error) => {
            let rpc = match error {
                app::RegistryError::Denied => rpc::RpcError::permission_denied(),
                app::RegistryError::Invalid => rpc::RpcError::invalid_request(),
                app::RegistryError::Stale => rpc::RpcError::client_connections_stale(),
                app::RegistryError::Unavailable => rpc::RpcError::store_unavailable(),
            };
            error_action(Some(request.id), rpc, false)
        }
    }
}
