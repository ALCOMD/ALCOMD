use super::{GuiClientState, connect_if_needed, daemon_unavailable, finish_call};
use alcomd_protocol as rpc;

#[tauri::command]
pub(super) async fn gui_mcp_transport_snapshot(
    state: tauri::State<'_, GuiClientState>,
    params: rpc::McpTransportQuery,
) -> Result<rpc::McpTransportSnapshot, rpc::RpcError> {
    let mut connection = state.reads.lock().await;
    connect_if_needed(&mut connection).await?;
    let client = connection.as_mut().ok_or_else(daemon_unavailable)?;
    let result = client.mcp_transport_snapshot(params).await;
    finish_call(&mut connection, result)
}
