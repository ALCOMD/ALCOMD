//! Native IPC projection. OS observations never become authority.
use crate::{
    Applications, ConnectionState, DispatchAction, error_action, require_capability, success_action,
};
use alcomd_application as app;
use alcomd_platform::client_installation::{self, ClientKind, InstallScope};
use alcomd_protocol as rpc;
use serde_json::json;
use std::path::Path;
use tokio::sync::watch;

// A page has at most 128 programs and the scan supplies at most three installations
// per program. With at most two JSON bytes per path byte, 4096 leaves frame headroom.
const MAX_EXECUTABLE_PATH_BYTES: usize = 4096;

fn display_executable_path(path: &Path) -> Option<String> {
    let value = path.to_str()?;
    (path.is_absolute()
        && value.len() <= MAX_EXECUTABLE_PATH_BYTES
        && !value.chars().any(char::is_control))
    .then(|| value.to_owned())
}

fn process(value: alcomd_platform::client_peer::ProcessIdentity) -> app::RegistryProcess {
    app::RegistryProcess {
        pid: value.pid,
        creation: value.creation,
        image: value.image,
        name: value.name,
        shared_runtime: value.shared_runtime,
    }
}

pub(super) struct PeerObservation {
    pub actor: &'static str,
    process: app::RegistryProcess,
    bridge_parent: Option<app::RegistryProcess>,
    discovery_candidate: bool,
}

pub(super) fn observe(
    data: &alcomd_platform::DataConfig,
    peer_pid: Option<u32>,
) -> Option<PeerObservation> {
    let peer = alcomd_platform::client_peer::observe(peer_pid);
    let direct = peer.process?;
    let catalogue = client_installation::scan(data);
    let actor = peer
        .bridge_parent
        .iter()
        .chain(std::iter::once(&direct))
        .filter(|process| !process.shared_runtime)
        .find_map(|process| {
            catalogue.items.iter().find_map(|item| {
                (item.executable_identity == process.image)
                    .then(|| item.record.official_actor())
                    .flatten()
            })
        })
        .unwrap_or("Local IPC");
    let discovery_candidate = !direct.shared_runtime
        && !direct.image.is_empty()
        && !catalogue
            .items
            .iter()
            .any(|item| item.executable_identity == direct.image);
    Some(PeerObservation {
        actor,
        process: process(direct),
        bridge_parent: peer.bridge_parent.map(process),
        discovery_candidate,
    })
}

pub(super) async fn record_connection(
    apps: &Applications,
    observation: Option<PeerObservation>,
    native: bool,
    connection: app::RegistryConnection,
    close: watch::Sender<bool>,
) {
    let (process, parent, discovery_candidate) = observation.map_or((None, None, false), |peer| {
        (
            Some(peer.process),
            peer.bridge_parent,
            peer.discovery_candidate,
        )
    });
    let discovered = if let Some(process) =
        process.as_ref().filter(|_| native && discovery_candidate)
        && !apps.client_registry.has_discovered_client(&process.image)
    {
        match apps
            .store
            .register_discovered_native_client(&process.image, &connection.reported.name)
            .await
        {
            Ok(client) => Some(client),
            Err(error) => {
                eprintln!("Native client discovery unavailable: {:?}", error.kind());
                None
            }
        }
    } else {
        None
    };
    apps.client_registry
        .connect(process, parent, native, discovered, connection, close);
}

enum Action {
    Programs(rpc::ClientsListParams),
    Instances(rpc::ClientInstancesListParams),
    Disconnect(rpc::ClientsDisconnectParams),
}
pub(super) async fn dispatch(
    request: rpc::RequestEnvelope,
    state: &ConnectionState,
    apps: &Applications,
    access: &app::AccessContext,
) -> DispatchAction {
    if let Some(error) = require_capability(&request.id, state, rpc::CAPABILITY_CLIENTS_REGISTRY_V1)
    {
        return error;
    }
    let action = match request.method.as_str() {
        rpc::METHOD_CLIENTS_LIST => serde_json::from_value(request.params).map(Action::Programs),
        rpc::METHOD_CLIENT_INSTANCES_LIST => {
            serde_json::from_value(request.params).map(Action::Instances)
        }
        rpc::METHOD_CLIENTS_DISCONNECT => {
            serde_json::from_value(request.params).map(Action::Disconnect)
        }
        _ => return error_action(Some(request.id), rpc::RpcError::method_not_found(), false),
    };
    let Ok(action) = action else {
        return error_action(Some(request.id), rpc::RpcError::invalid_request(), false);
    };
    let data = apps.client_installation_data.clone();
    let catalogue = tokio::task::spawn_blocking(move || client_installation::scan(&data)).await;
    let Ok(catalogue) = catalogue else {
        return error_action(Some(request.id), rpc::RpcError::store_unavailable(), false);
    };
    let installed = catalogue
        .items
        .into_iter()
        .map(|item| app::RegistryInstallation {
            executable_path: display_executable_path(
                &item.record.install_root.join(&item.record.executable),
            ),
            program_id: item.record.program_id,
            name: item.record.display_name,
            version: item.record.product_version,
            image: item.executable_identity,
            scope: match item.scope {
                InstallScope::User => "user",
                InstallScope::Machine => "machine",
            }
            .into(),
            kind: match item.record.kind {
                ClientKind::Gui => "gui",
                ClientKind::Cli => "cli",
                ClientKind::Mcp => "mcp",
            }
            .into(),
        })
        .collect::<Vec<_>>();
    let registry = &apps.client_registry;
    let core = &registry.core_instance_id;
    let result = match action {
        Action::Programs(p) => registry
            .list(
                access,
                &installed,
                catalogue.incomplete,
                p.cursor.as_deref(),
                p.limit,
            )
            .map(|(items, next, coverage)| {
                let mut value =
                    json!({"coreInstanceId":core,"items":items,"coverageIncomplete":coverage});
                if let Some(cursor) = next {
                    value["nextCursor"] = json!(cursor);
                }
                value
            }),
        Action::Instances(p) => registry
            .instances(
                access,
                &installed,
                &p.program_key,
                p.cursor.as_deref(),
                p.limit,
            )
            .map(|(items, next)| {
                let mut value = json!({"coreInstanceId":core,"items":items});
                if let Some(cursor) = next {
                    value["nextCursor"] = json!(cursor);
                }
                value
            }),
        Action::Disconnect(p) => {
            let target = match &p.target {
                rpc::ClientDisconnectTarget::Connection { id } => {
                    app::RegistryTarget::Connection(id)
                }
                rpc::ClientDisconnectTarget::Instance { id } => app::RegistryTarget::Instance(id),
            };
            registry
                .disconnect(
                    access,
                    &p.expected_core_instance_id,
                    target,
                    &p.idempotency_key,
                    &installed,
                    &apps.store,
                )
                .await
                .map(|ids| json!({"disconnectedConnectionIds":ids}))
        }
    };
    match result {
        Ok(value) => success_action(request.id, value, None),
        Err(err) => {
            let rpc = match err {
                app::RegistryError::Denied => rpc::RpcError::permission_denied(),
                app::RegistryError::Invalid => rpc::RpcError::invalid_request(),
                app::RegistryError::Stale => rpc::RpcError::client_registry_stale(),
                app::RegistryError::NotFound => rpc::RpcError::client_registry_not_found(),
                app::RegistryError::Conflict => rpc::RpcError::idempotency_conflict(),
                app::RegistryError::Unavailable => rpc::RpcError::store_unavailable(),
            };
            error_action(Some(request.id), rpc, false)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn executable_paths_require_an_absolute_lossless_bounded_display_value() {
        #[cfg(windows)]
        let root = Path::new(r"C:\Applications");
        #[cfg(unix)]
        let root = Path::new("/opt/alcomd-tests");
        let valid = root.join("连接客户端");
        let display = display_executable_path(&valid).expect("valid Unicode path");
        assert_eq!(Some(display.as_str()), valid.to_str());
        assert!(display_executable_path(Path::new("relative-client")).is_none());
        assert!(display_executable_path(&root.join("control\nclient")).is_none());
        assert!(display_executable_path(&root.join("界".repeat(2048))).is_none());

        #[cfg(unix)]
        let non_unicode = {
            use std::os::unix::ffi::OsStringExt;
            std::ffi::OsString::from_vec(vec![0xff])
        };
        #[cfg(windows)]
        let non_unicode = {
            use std::os::windows::ffi::OsStringExt;
            std::ffi::OsString::from_wide(&[0xd800])
        };
        assert!(display_executable_path(&root.join(non_unicode)).is_none());
    }
}
