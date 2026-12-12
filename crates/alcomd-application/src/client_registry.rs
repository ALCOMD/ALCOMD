//! Live native IPC connections. Client labels are display information only.

use std::collections::{BTreeMap, VecDeque};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::{AccessContext, OperationId};

pub const CLIENT_CONNECTION_LIMIT: usize = 1024;
const PAGE_LIFETIME: Duration = Duration::from_secs(60);
const SNAPSHOT_LIMIT: usize = 32;
const MAX_CLIENT_NAME_BYTES: usize = 128;

/// Discard unsupported names rather than making connection success depend on display data.
pub fn observed_client_name(value: &str) -> Option<String> {
    let value = value.trim();
    (!value.is_empty()
        && value.len() <= MAX_CLIENT_NAME_BYTES
        && !value.chars().any(char::is_control))
    .then(|| value.to_owned())
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RegistryConnection {
    pub connection_id: String,
    pub connected_at_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_name: Option<String>,
}

#[derive(Debug, Eq, PartialEq)]
pub enum RegistryError {
    Denied,
    Invalid,
    Stale,
    Unavailable,
}

struct Snapshot {
    id: String,
    created: Instant,
    connection_ids: Vec<String>,
}

#[derive(Default)]
struct State {
    connections: BTreeMap<String, RegistryConnection>,
    snapshots: VecDeque<Snapshot>,
}

pub struct ClientRegistry {
    pub core_instance_id: String,
    state: Mutex<State>,
}

impl Default for ClientRegistry {
    fn default() -> Self {
        Self {
            core_instance_id: OperationId::new().to_string(),
            state: Mutex::default(),
        }
    }
}

impl ClientRegistry {
    pub fn connect(&self, connection_id: String, connected_at_ms: u64, name: Option<&str>) {
        if let Ok(mut state) = self.state.lock() {
            state.connections.insert(
                connection_id.clone(),
                RegistryConnection {
                    connection_id,
                    connected_at_ms,
                    client_name: name.and_then(observed_client_name),
                },
            );
        }
    }

    /// Liveness hints only. A client label is never an authorization credential.
    pub fn connected_clients(&self, names: [&str; 3]) -> [bool; 3] {
        let state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        names.map(|name| {
            state
                .connections
                .values()
                .any(|client| client.client_name.as_deref() == Some(name))
        })
    }

    pub fn closed(&self, connection_id: &str) {
        if let Ok(mut state) = self.state.lock() {
            state.connections.remove(connection_id);
        }
    }

    /// The display name supplied at this connection's successful hello.
    pub fn declared_name(&self, connection_id: &str) -> Option<String> {
        self.state
            .lock()
            .ok()?
            .connections
            .get(connection_id)?
            .client_name
            .clone()
    }

    /// Reads the complete live projection without allocating pagination state.
    pub fn live_snapshot(
        &self,
        access: &AccessContext,
    ) -> Result<Vec<RegistryConnection>, RegistryError> {
        if !access.is_local_owner() {
            return Err(RegistryError::Denied);
        }
        let state = self.state.lock().map_err(|_| RegistryError::Unavailable)?;
        Ok(state.connections.values().cloned().collect())
    }

    pub fn list(
        &self,
        access: &AccessContext,
        cursor: Option<&str>,
        limit: Option<u32>,
    ) -> Result<(Vec<RegistryConnection>, Option<String>), RegistryError> {
        if !access.is_local_owner() {
            return Err(RegistryError::Denied);
        }
        let limit = limit.unwrap_or(32);
        if !(1..=128).contains(&limit) {
            return Err(RegistryError::Invalid);
        }

        let mut state = self.state.lock().map_err(|_| RegistryError::Unavailable)?;
        state
            .snapshots
            .retain(|snapshot| snapshot.created.elapsed() < PAGE_LIFETIME);
        if let Some(cursor) = cursor {
            let (id, offset) = cursor.split_once(':').ok_or(RegistryError::Invalid)?;
            let start = offset
                .parse::<usize>()
                .map_err(|_| RegistryError::Invalid)?;
            let snapshot = state
                .snapshots
                .iter()
                .find(|snapshot| snapshot.id == id)
                .ok_or(RegistryError::Stale)?;
            if start >= snapshot.connection_ids.len() {
                return Err(RegistryError::Invalid);
            }
            let mut live = snapshot
                .connection_ids
                .iter()
                .enumerate()
                .skip(start)
                .filter_map(|(position, connection_id)| {
                    state
                        .connections
                        .get(connection_id)
                        .map(|row| (position, row))
                });
            let rows = live
                .by_ref()
                .take(limit as usize)
                .map(|(_, row)| row.clone())
                .collect();
            let next = live.next().map(|(position, _)| format!("{id}:{position}"));
            return Ok((rows, next));
        }

        let rows = state.connections.values().cloned().collect::<Vec<_>>();
        if rows.len() <= limit as usize {
            return Ok((rows, None));
        }
        let id = OperationId::new().to_string();
        let first_page = rows[..limit as usize].to_vec();
        let next = format!("{id}:{limit}");
        if state.snapshots.len() >= SNAPSHOT_LIMIT {
            state.snapshots.pop_front();
        }
        state.snapshots.push_back(Snapshot {
            id,
            created: Instant::now(),
            connection_ids: rows.into_iter().map(|row| row.connection_id).collect(),
        });
        Ok((first_page, Some(next)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_name_connections_have_distinct_ids_and_unnamed_connections_remain_visible() {
        let registry = ClientRegistry::default();
        registry.connect("one".into(), 10, Some("Client"));
        registry.connect("two".into(), 20, Some("Client"));
        registry.connect("three".into(), 30, Some("bad\nlabel"));
        let access = AccessContext::local_owner();
        let (rows, _) = registry
            .list(&access, None, None)
            .expect("live connections");
        assert_eq!(rows.len(), 3);
        assert_eq!(
            rows.iter()
                .filter(|row| row.client_name.as_deref() == Some("Client"))
                .count(),
            2
        );
        assert!(
            rows.iter()
                .any(|row| row.connection_id == "three" && row.client_name.is_none())
        );

        registry.closed("two");
        let (rows, _) = registry
            .list(&access, None, None)
            .expect("live connections");
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|row| row.connection_id != "two"));
    }

    #[test]
    fn pagination_skips_closed_connections_in_snapshot_order() {
        let registry = ClientRegistry::default();
        for id in ["a", "b", "c", "d"] {
            registry.connect(id.into(), 10, None);
        }
        let owner = AccessContext::local_owner();
        let (first, cursor) = registry.list(&owner, None, Some(1)).expect("first page");
        assert_eq!(first[0].connection_id, "a");
        let cursor = cursor.expect("continuation");
        registry.closed("b");
        registry.connect("new".into(), 30, None);
        let (next, next_cursor) = registry
            .list(&owner, Some(&cursor), Some(1))
            .expect("stable page");
        assert_eq!(next[0].connection_id, "c");
        let next_cursor = next_cursor.expect("continues after closed and returned entries");
        registry.closed("d");
        let (next, end) = registry
            .list(&owner, Some(&next_cursor), None)
            .expect("final page");
        assert!(next.is_empty());
        assert!(end.is_none());
        assert!(matches!(
            ClientRegistry::default().list(&owner, Some(&cursor), None),
            Err(RegistryError::Stale)
        ));
    }
}
