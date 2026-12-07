use super::{GuiClientState, connect_if_needed, daemon_unavailable, finish_call};
use alcomd_protocol as rpc;

#[tauri::command]
pub(super) async fn gui_client_connections_list(
    state: tauri::State<'_, GuiClientState>,
    params: rpc::ClientConnectionsListParams,
) -> Result<rpc::ClientConnectionsListResult, rpc::RpcError> {
    let mut connection = state.reads.lock().await;
    connect_if_needed(&mut connection).await?;
    let result = connection
        .as_mut()
        .ok_or_else(daemon_unavailable)?
        .client_connections_list(params)
        .await;
    finish_call(&mut connection, result)
}
