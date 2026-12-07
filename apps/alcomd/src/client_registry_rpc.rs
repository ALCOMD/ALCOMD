//! Client display catalog and live native IPC diagnostics.

use crate::{
    Applications, ConnectionState, DispatchAction, error_action, require_capability, success_action,
};
use alcomd_application as app;
use alcomd_protocol as rpc;
use serde_json::json;

pub(super) async fn dispatch(
    request: rpc::RequestEnvelope,
    state: &ConnectionState,
    apps: &Applications,
    access: &app::AccessContext,
) -> DispatchAction {
    if matches!(
        request.method.as_str(),
        rpc::METHOD_CLIENT_CATALOG_LIST | rpc::METHOD_CLIENT_CATALOG_DECLARE
    ) {
        if let Some(error) =
            require_capability(&request.id, state, rpc::CAPABILITY_CLIENTS_CATALOG_V1)
        {
            return error;
        }
        if !access.is_local_owner() {
            return error_action(Some(request.id), rpc::RpcError::permission_denied(), false);
        }
        if request.method == rpc::METHOD_CLIENT_CATALOG_LIST {
            let Ok(params) = serde_json::from_value::<rpc::ClientCatalogListParams>(request.params)
            else {
                return error_action(Some(request.id), rpc::RpcError::invalid_request(), false);
            };
            return success_action(
                request.id,
                crate::client_catalog::list(apps, access, params.kind),
                None,
            );
        }
        let Ok(params) = serde_json::from_value::<rpc::ClientCatalogDeclareParams>(request.params)
        else {
            return error_action(Some(request.id), rpc::RpcError::invalid_request(), false);
        };
        let Some(name) = apps
            .client_registry
            .declared_name(&state.connection_id)
            .as_deref()
            .and_then(crate::client_catalog::catalog_name)
        else {
            return error_action(Some(request.id), rpc::RpcError::invalid_request(), false);
        };
        return match apps
            .client_catalog
            .declare_native(name, params.installed)
            .await
        {
            Ok(registered) => success_action(
                request.id,
                rpc::ClientCatalogDeclareResult { registered },
                None,
            ),
            Err(_) => error_action(Some(request.id), rpc::RpcError::store_unavailable(), false),
        };
    }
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
