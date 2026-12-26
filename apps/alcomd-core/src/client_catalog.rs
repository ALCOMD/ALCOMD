//! Durable display metadata, independent of the business database and connection authority.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use alcomd_application::{McpTransportConnectionStage, McpTransportKind, observed_client_name};
use alcomd_protocol::{
    CLIENT_CATALOG_MAX_ENTRIES, ClientCatalogEntry, ClientCatalogKind as Kind,
    ClientCatalogListResult, ClientCatalogStatus as Status, ClientCatalogTransport as Transport,
};
use serde::{Deserialize, Serialize};

pub(super) const FILE_NAME: &str = "client-catalog-v1.json";
const MAX_BYTES: usize = 2 * 1024 * 1024;

type Clients = BTreeMap<(Kind, String), BTreeSet<Transport>>;

#[derive(Clone, Default)]
struct CatalogData {
    clients: Clients,
    official_declarations_recorded: bool,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CatalogDocument {
    format: u32,
    official_declarations_recorded: bool,
    clients: Vec<CatalogRecord>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CatalogRecord {
    kind: Kind,
    name: String,
    transports: BTreeSet<Transport>,
}

struct CatalogFile {
    directory: PathBuf,
    directory_identity: Vec<u8>,
}

impl CatalogFile {
    fn open(directory: &Path) -> io::Result<(Self, CatalogData)> {
        let (directory, directory_identity) =
            alcomd_platform::resolve_plain_storage_directory(directory)?;
        let storage = Self {
            directory,
            directory_identity,
        };
        let file = match alcomd_platform::open_plain_file(&storage.directory.join(FILE_NAME)) {
            Ok((file, _)) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Ok((storage, CatalogData::default()));
            }
            Err(error) => return Err(error),
        };
        let mut bytes = Vec::new();
        file.take((MAX_BYTES + 1) as u64).read_to_end(&mut bytes)?;
        if bytes.len() > MAX_BYTES {
            return Err(invalid_catalog());
        }
        let document: CatalogDocument = serde_json::from_slice(&bytes).map_err(io::Error::other)?;
        if document.format != 1 || document.clients.len() > CLIENT_CATALOG_MAX_ENTRIES {
            return Err(invalid_catalog());
        }
        let mut clients = BTreeMap::new();
        for client in document.clients {
            if catalog_name(&client.name).as_deref() != Some(client.name.as_str())
                || !client.transports.iter().all(|transport| match client.kind {
                    Kind::Native => *transport == Transport::Ipc,
                    Kind::Ai => *transport != Transport::Ipc,
                })
                || clients
                    .insert((client.kind, client.name), client.transports)
                    .is_some()
            {
                return Err(invalid_catalog());
            }
        }
        Ok((
            storage,
            CatalogData {
                clients,
                official_declarations_recorded: document.official_declarations_recorded,
            },
        ))
    }

    fn verify_directory(&self) -> io::Result<()> {
        let (_, identity) = alcomd_platform::resolve_plain_storage_directory(&self.directory)?;
        if identity != self.directory_identity {
            return Err(io::Error::other("client catalog directory changed"));
        }
        Ok(())
    }

    fn write(&self, data: CatalogData) -> io::Result<()> {
        let document = CatalogDocument {
            format: 1,
            official_declarations_recorded: data.official_declarations_recorded,
            clients: data
                .clients
                .into_iter()
                .map(|((kind, name), transports)| CatalogRecord {
                    kind,
                    name,
                    transports,
                })
                .collect(),
        };
        let bytes = serde_json::to_vec(&document).map_err(io::Error::other)?;
        self.verify_directory()?;
        let destination = self.directory.join(FILE_NAME);
        match alcomd_platform::open_plain_file(&destination) {
            Ok(_) => (),
            Err(error) if error.kind() == io::ErrorKind::NotFound => (),
            Err(error) => return Err(error),
        }
        let temporary = self
            .directory
            .join(format!(".{FILE_NAME}.{}.tmp", crate::OperationId::new()));
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&temporary)?;
        let result = (|| {
            file.write_all(&bytes)?;
            file.sync_all()?;
            drop(file);
            self.verify_directory()?;
            fs::rename(&temporary, destination)?;
            alcomd_platform::sync_directory(&self.directory)
        })();
        if result.is_err() && self.verify_directory().is_ok() {
            let _ = fs::remove_file(temporary);
        }
        result
    }
}

fn invalid_catalog() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid client catalog")
}

pub(super) fn catalog_name(name: &str) -> Option<String> {
    observed_client_name(name).filter(|name| !name.contains(['/', '\\', ':', '=', '@']))
}

#[derive(Default)]
struct CatalogState {
    data: CatalogData,
    revision: u64,
    persisted: u64,
    worker_running: bool,
    write_failed: bool,
    capacity_reached: bool,
}

struct Inner {
    storage: Option<CatalogFile>,
    state: Mutex<CatalogState>,
    writer: Mutex<()>,
}

impl Inner {
    fn flush(&self) -> io::Result<()> {
        let _writer = self
            .writer
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        loop {
            let (data, revision) = {
                let mut state = self
                    .state
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                if state.revision == state.persisted {
                    state.worker_running = false;
                    return Ok(());
                }
                (state.data.clone(), state.revision)
            };
            let result = self
                .storage
                .as_ref()
                .ok_or_else(|| io::Error::other("client catalog storage is unavailable"))
                .and_then(|storage| storage.write(data));
            let mut state = self
                .state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            state.write_failed = result.is_err();
            if result.is_err() {
                state.worker_running = false;
                return result;
            }
            state.persisted = revision;
        }
    }
}

#[derive(Clone)]
pub(super) struct ClientCatalog(Arc<Inner>);

impl ClientCatalog {
    pub(super) fn open(directory: &Path) -> Self {
        let (storage, state) = match CatalogFile::open(directory) {
            Ok((storage, data)) => (
                Some(storage),
                CatalogState {
                    data,
                    ..Default::default()
                },
            ),
            Err(_) => (
                None,
                CatalogState {
                    write_failed: true,
                    ..Default::default()
                },
            ),
        };
        Self(Arc::new(Inner {
            storage,
            state: Mutex::new(state),
            writer: Mutex::new(()),
        }))
    }

    pub(super) fn observe<'a>(
        &self,
        kind: Kind,
        names: impl IntoIterator<Item = &'a str>,
        transport: Option<Transport>,
    ) {
        let mut state = self
            .0
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        for name in names.into_iter().filter_map(catalog_name) {
            insert_client(&mut state, kind, name, transport);
        }
        if self.0.storage.is_some() && state.revision != state.persisted && !state.worker_running {
            state.worker_running = true;
            drop(state);
            let inner = Arc::clone(&self.0);
            drop(tokio::task::spawn_blocking(move || {
                let _ = inner.flush();
            }));
        }
    }

    pub(super) async fn declare_native(&self, name: String, installed: bool) -> io::Result<bool> {
        self.require_storage()?;
        {
            let mut state = self
                .0
                .state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if installed {
                if !insert_client(&mut state, Kind::Native, name, Some(Transport::Ipc)) {
                    return Err(io::Error::other("client catalog capacity reached"));
                }
            } else if state.data.clients.remove(&(Kind::Native, name)).is_some() {
                state.revision += 1;
            }
        }
        self.flush().await?;
        Ok(installed)
    }

    pub(super) async fn declare_official(&self, installed: bool) -> io::Result<()> {
        self.require_storage()?;
        {
            let mut state = self
                .0
                .state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if installed && !state.data.official_declarations_recorded {
                let mut complete = true;
                for name in alcomd_platform::PRODUCT_CLIENT_NAMES {
                    complete &= insert_client(
                        &mut state,
                        Kind::Native,
                        name.to_owned(),
                        Some(Transport::Ipc),
                    );
                }
                if complete {
                    state.data.official_declarations_recorded = true;
                    state.revision += 1;
                }
            } else if !installed {
                for name in alcomd_platform::PRODUCT_CLIENT_NAMES {
                    if state
                        .data
                        .clients
                        .remove(&(Kind::Native, name.to_owned()))
                        .is_some()
                    {
                        state.revision += 1;
                    }
                }
                if state.data.official_declarations_recorded {
                    state.data.official_declarations_recorded = false;
                    state.revision += 1;
                }
            }
        }
        self.flush().await
    }

    fn require_storage(&self) -> io::Result<()> {
        if self.0.storage.is_none() {
            return Err(io::Error::other("client catalog storage is unavailable"));
        }
        Ok(())
    }

    pub(super) async fn flush(&self) -> io::Result<()> {
        let inner = Arc::clone(&self.0);
        tokio::task::spawn_blocking(move || inner.flush())
            .await
            .map_err(io::Error::other)?
    }

    fn view(&self) -> (Clients, bool) {
        let state = self
            .0
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        (
            state.data.clients.clone(),
            state.write_failed || state.capacity_reached,
        )
    }
}

fn insert_client(
    state: &mut CatalogState,
    kind: Kind,
    name: String,
    transport: Option<Transport>,
) -> bool {
    let at_capacity = state.data.clients.len() == CLIENT_CATALOG_MAX_ENTRIES;
    use std::collections::btree_map::Entry;
    match state.data.clients.entry((kind, name)) {
        Entry::Occupied(mut client) => {
            if transport.is_some_and(|transport| client.get_mut().insert(transport)) {
                state.revision += 1;
            }
        }
        Entry::Vacant(_) if at_capacity => {
            state.capacity_reached = true;
            return false;
        }
        Entry::Vacant(client) => {
            client.insert(transport.into_iter().collect());
            state.revision += 1;
        }
    }
    true
}

pub(super) fn mcp_transport(transport: McpTransportKind) -> Transport {
    match transport {
        McpTransportKind::Stdio => Transport::Stdio,
        McpTransportKind::Http => Transport::Http,
        McpTransportKind::Https => Transport::Https,
    }
}

fn mcp_status(stage: McpTransportConnectionStage) -> Status {
    match stage {
        McpTransportConnectionStage::Accepted | McpTransportConnectionStage::Tls => {
            Status::Connecting
        }
        McpTransportConnectionStage::Idle => Status::Idle,
        McpTransportConnectionStage::Active => Status::Active,
    }
}

struct ClientGroup {
    transports: BTreeSet<Transport>,
    status: Status,
    count: u32,
}

impl ClientGroup {
    fn live(&mut self, transport: Transport, status: Status) {
        self.transports.insert(transport);
        self.status = match (self.status, status) {
            (Status::Active, _) | (_, Status::Active) => Status::Active,
            (Status::Idle, _) | (_, Status::Idle) => Status::Idle,
            (_, status) => status,
        };
        self.count += 1;
    }
}

pub(super) fn list(
    apps: &crate::Applications,
    access: &alcomd_application::AccessContext,
    kind: Option<Kind>,
) -> ClientCatalogListResult {
    let (clients, mut coverage_incomplete) = apps.client_catalog.view();
    let mut groups: BTreeMap<_, _> = clients
        .into_iter()
        .filter(|((client_kind, _), _)| kind.is_none_or(|kind| kind == *client_kind))
        .map(|((kind, name), transports)| {
            (
                (kind, Some(name)),
                ClientGroup {
                    transports,
                    status: Status::Offline,
                    count: 0,
                },
            )
        })
        .collect();
    let mut add_live = |kind, name: Option<&str>, transport, status| {
        let name = name.and_then(catalog_name);
        if kind == Kind::Native && name.is_some() {
            // An installed application can withdraw its declaration while existing
            // connections remain usable. Wait for a new handshake before showing it again.
            if let Some(group) = groups.get_mut(&(kind, name)) {
                group.live(transport, status);
            }
        } else {
            groups
                .entry((kind, name))
                .or_insert_with(|| ClientGroup {
                    transports: BTreeSet::new(),
                    status: Status::Offline,
                    count: 0,
                })
                .live(transport, status);
        }
    };
    if kind.is_none_or(|kind| kind == Kind::Native) {
        match apps.client_registry.live_snapshot(access) {
            Ok(connections) => {
                for connection in connections {
                    add_live(
                        Kind::Native,
                        connection.client_name.as_deref(),
                        Transport::Ipc,
                        Status::Connected,
                    );
                }
            }
            Err(_) => coverage_incomplete = true,
        }
    }
    if kind.is_none_or(|kind| kind == Kind::Ai) {
        match apps
            .mcp_transport
            .live_client_connections(std::time::Instant::now())
        {
            Ok((connections, incomplete)) => {
                coverage_incomplete |= incomplete;
                for (transport, connection) in connections {
                    add_live(
                        Kind::Ai,
                        connection.client_name.as_deref(),
                        mcp_transport(transport),
                        mcp_status(connection.stage),
                    );
                }
            }
            Err(_) => coverage_incomplete = true,
        }
    }
    coverage_incomplete |= groups.len() > CLIENT_CATALOG_MAX_ENTRIES;
    let items = groups
        .into_iter()
        .take(CLIENT_CATALOG_MAX_ENTRIES)
        .map(|((kind, client_name), group)| ClientCatalogEntry {
            kind,
            client_name,
            transports: group.transports.into_iter().collect(),
            status: group.status,
            connection_count: group.count,
        })
        .collect();
    ClientCatalogListResult {
        items,
        coverage_incomplete,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixture(PathBuf);

    impl Fixture {
        fn new() -> Self {
            let path = fs::canonicalize(std::env::temp_dir())
                .expect("temporary directory")
                .join(format!(
                    "alcomd-client-catalog-{}",
                    crate::OperationId::new()
                ));
            fs::create_dir(&path).expect("isolated directory");
            Self(path)
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[tokio::test]
    async fn catalog_persists_named_clients_by_kind_without_runtime_observations() {
        let fixture = Fixture::new();
        let catalog = ClientCatalog::open(&fixture.0);
        catalog.observe(
            Kind::Native,
            ["  客户端  ", "客户端", "C:/hidden"],
            Some(Transport::Ipc),
        );
        catalog.observe(Kind::Ai, ["客户端", ""], None);
        catalog.observe(Kind::Ai, ["客户端"], Some(Transport::Stdio));
        catalog.observe(Kind::Ai, ["客户端"], Some(Transport::Https));
        catalog.flush().await.expect("persist catalog");

        let database = fixture.0.join("state.db");
        crate::preflight_data_layout(&database).expect("retained catalog permits initialization");
        assert!(!database.exists());
        let (rows, incomplete) = ClientCatalog::open(&fixture.0).view();
        assert!(!incomplete);
        assert_eq!(rows.len(), 2);
        assert_eq!(
            rows[&(Kind::Native, "客户端".into())],
            BTreeSet::from([Transport::Ipc])
        );
        assert_eq!(
            rows[&(Kind::Ai, "客户端".into())],
            BTreeSet::from([Transport::Stdio, Transport::Https])
        );
        let text = fs::read_to_string(fixture.0.join(FILE_NAME)).expect("saved catalog");
        for field in ["connectionId", "connectionCount", "status", "C:/hidden"] {
            assert!(!text.contains(field));
        }
    }

    #[tokio::test]
    async fn lifecycle_declarations_remove_only_their_native_record_and_official_seed_is_once() {
        let fixture = Fixture::new();
        let catalog = ClientCatalog::open(&fixture.0);
        let official = alcomd_platform::PRODUCT_CLIENT_NAMES[0].to_owned();
        catalog
            .declare_official(true)
            .await
            .expect("seed official programs");
        let (seeded, _) = catalog.view();
        assert_eq!(seeded.len(), 2);
        for name in [official.as_str(), alcomd_platform::PRODUCT_CLI_NAME] {
            assert!(seeded.contains_key(&(Kind::Native, name.to_owned())));
        }
        catalog.observe(Kind::Ai, [official.as_str()], Some(Transport::Http));
        assert!(
            !catalog
                .declare_native(official.clone(), false)
                .await
                .expect("retire one role")
        );
        catalog
            .declare_official(true)
            .await
            .expect("repeat verified Core launch");
        let (rows, _) = ClientCatalog::open(&fixture.0).view();
        assert!(!rows.contains_key(&(Kind::Native, official.clone())));
        assert!(rows.contains_key(&(Kind::Ai, official.clone())));

        catalog
            .declare_official(false)
            .await
            .expect("retire official installation");
        assert_eq!(ClientCatalog::open(&fixture.0).view().0.len(), 1);
        catalog
            .declare_official(true)
            .await
            .expect("seed after reinstall");
        assert_eq!(ClientCatalog::open(&fixture.0).view().0.len(), 3);
        assert!(
            catalog
                .declare_native(official, true)
                .await
                .expect("repeat install intent")
        );
    }

    #[tokio::test]
    async fn unreadable_catalog_is_preserved_while_live_names_remain_available() {
        let fixture = Fixture::new();
        let path = fixture.0.join(FILE_NAME);
        fs::write(&path, "invalid").expect("bad fixture file");
        crate::preflight_data_layout(&fixture.0.join("state.db"))
            .expect("catalog content is checked independently");
        let catalog = ClientCatalog::open(&fixture.0);
        catalog.observe(Kind::Native, ["tool"], Some(Transport::Ipc));
        let (rows, incomplete) = catalog.view();
        assert!(incomplete);
        assert!(rows.contains_key(&(Kind::Native, "tool".into())));
        assert!(catalog.declare_native("tool".into(), false).await.is_err());
        assert_eq!(
            fs::read_to_string(path).expect("preserved catalog"),
            "invalid"
        );
    }
}
