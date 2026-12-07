//! Bounded transient connection, request and subscription observations.
use crate::m8_transport_types::*;
use crate::{
    AccessContext, ManagementError, ManagementErrorCode as E, OperationId, Permission,
    observed_client_name,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    future::Future,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

pub const MCP_TRANSPORT_INTERFACE: &str = "alcomd:mcp-transport/observations@1.0.0";
pub const MCP_TRANSPORT_BYTES: usize = 65_536;
pub const MCP_TRANSPORT_ROWS: usize = 4096;

#[derive(Clone, Copy, Debug, Default)]
pub struct TransportReadAccess {
    pub connections: bool,
    pub requests: bool,
    pub streams: bool,
}
impl TransportReadAccess {
    pub fn from_client(access: &AccessContext) -> Self {
        Self {
            connections: access.require(Permission::McpConnectionsRead).is_ok(),
            requests: access.require(Permission::McpRequestsRead).is_ok(),
            streams: access
                .require(Permission::McpSubscriptionStreamsRead)
                .is_ok(),
        }
    }
}
pub trait McpTransportAuthorityStore: Clone + Send + Sync + 'static {
    fn mcp_transport_access(
        &self,
        lease: crate::ExtensionInstanceLease,
        authority: crate::ExtensionUiInvocationAuthority,
        now_ms: u64,
    ) -> impl Future<Output = Result<TransportReadAccess, ManagementError>> + Send;
}

#[derive(Clone)]
pub struct McpTransportObservations {
    instance: String,
    state: Arc<Mutex<BTreeMap<String, Observer>>>,
}
struct Observer {
    id: String,
    kind: McpTransportKind,
    sequence: u64,
    last: Instant,
    last_ms: u64,
    incomplete: bool,
    connections: BTreeMap<String, McpTransportConnectionRow>,
    requests: BTreeMap<String, Request>,
    streams: BTreeMap<String, McpTransportStreamRow>,
}
struct Request {
    input: McpTransportRequestInput,
    row: McpTransportRequestRow,
}
fn id(value: &str) -> bool {
    OperationId::parse(value).is_ok_and(|id| id.to_string() == value)
}
fn ids_unique<'a>(values: impl Iterator<Item = &'a str>) -> bool {
    let mut seen = BTreeSet::new();
    values.into_iter().all(|v| id(v) && seen.insert(v))
}
fn valid(report: &McpTransportReport) -> bool {
    (1..=9_007_199_254_740_991).contains(&report.sequence)
        && report.connections.len() <= 128
        && report.requests.len() <= 128
        && report.subscription_streams.len() <= 32
        && serde_json::to_vec(report).is_ok_and(|v| v.len() <= MCP_TRANSPORT_BYTES)
        && ids_unique(report.connections.iter().map(|r| r.local_ref.as_str()))
        && ids_unique(report.requests.iter().map(|r| r.local_ref.as_str()))
        && ids_unique(
            report
                .subscription_streams
                .iter()
                .map(|r| r.local_ref.as_str()),
        )
        && report.requests.iter().all(|r| {
            report
                .connections
                .iter()
                .any(|c| c.local_ref == r.connection_ref)
        })
        && report.subscription_streams.iter().all(|s| {
            s.tools_list_changed
                && report.requests.iter().any(|r| {
                    r.local_ref == s.request_ref
                        && r.method == McpTransportMethod::Listen
                        && r.stage == McpTransportRequestStage::Streaming
                })
        })
}
fn expire_rows(state: &mut BTreeMap<String, Observer>, now: Instant) {
    for observer in state
        .values_mut()
        .filter(|o| now.saturating_duration_since(o.last) >= Duration::from_secs(5))
    {
        observer.connections.clear();
        observer.requests.clear();
        observer.streams.clear();
    }
}
impl Default for McpTransportObservations {
    fn default() -> Self {
        Self::new()
    }
}
impl McpTransportObservations {
    pub fn new() -> Self {
        Self {
            instance: OperationId::new().to_string(),
            state: Arc::default(),
        }
    }
    pub fn forget(&self, channel: &str) {
        if let Ok(mut state) = self.state.lock() {
            state.remove(channel);
        }
    }
    pub fn report(
        &self,
        channel: &str,
        report: McpTransportReport,
        now_ms: u64,
        now: Instant,
    ) -> Result<McpTransportReportResult, ManagementError> {
        if !valid(&report) {
            return Err(E::InvalidArgument.into());
        }
        let mut state = self
            .state
            .lock()
            .map_err(|_| ManagementError::from(E::Unavailable))?;
        expire_rows(&mut state, now);
        let old = state.get(channel);
        if let Some(old) = old {
            if report.sequence <= old.sequence {
                return Err(E::RevisionConflict.into());
            }
            if old.kind != report.transport
                || now.saturating_duration_since(old.last) < Duration::from_secs(1)
            {
                return Err(E::InvalidArgument.into());
            }
            for input in &report.requests {
                if let Some(previous) = old.requests.get(&input.local_ref)
                    && (previous.input.method != input.method
                        || previous.input.connection_ref != input.connection_ref
                        || input.stage < previous.input.stage)
                {
                    return Err(E::InvalidArgument.into());
                }
            }
        } else if state.len() >= 64 {
            return Err(E::ResourceLimit.into());
        }
        let observer_id = old
            .map(|v| v.id.clone())
            .unwrap_or_else(|| OperationId::new().to_string());
        let other_count: usize = state
            .iter()
            .filter(|(key, _)| key.as_str() != channel)
            .filter(|(_, v)| now.saturating_duration_since(v.last) < Duration::from_secs(5))
            .map(|(_, v)| v.connections.len() + v.requests.len() + v.streams.len())
            .sum();
        let over_capacity = other_count
            + report.connections.len()
            + report.requests.len()
            + report.subscription_streams.len()
            > MCP_TRANSPORT_ROWS;
        let mut next = Observer {
            id: observer_id.clone(),
            kind: report.transport,
            sequence: report.sequence,
            last: now,
            last_ms: now_ms,
            incomplete: report.coverage_incomplete || over_capacity,
            connections: BTreeMap::new(),
            requests: BTreeMap::new(),
            streams: BTreeMap::new(),
        };
        if !over_capacity {
            for input in report.connections {
                let mut row = old
                    .and_then(|o| o.connections.get(&input.local_ref))
                    .cloned()
                    .unwrap_or_else(|| McpTransportConnectionRow {
                        connection_id: OperationId::new().to_string(),
                        observer_id: observer_id.clone(),
                        source: McpTransportSource::AdapterReported,
                        first_observed_at_ms: now_ms,
                        stage: input.stage,
                        client_name: None,
                    });
                row.stage = input.stage;
                row.client_name = input.client_name.as_deref().and_then(observed_client_name);
                next.connections.insert(input.local_ref, row);
            }
            for input in report.requests {
                let connection_id = next.connections[&input.connection_ref]
                    .connection_id
                    .clone();
                let mut row = old
                    .and_then(|o| o.requests.get(&input.local_ref))
                    .filter(|previous| previous.row.connection_id == connection_id)
                    .map(|previous| previous.row.clone())
                    .unwrap_or_else(|| McpTransportRequestRow {
                        request_id: OperationId::new().to_string(),
                        connection_id,
                        observer_id: observer_id.clone(),
                        source: McpTransportSource::AdapterReported,
                        first_observed_at_ms: now_ms,
                        method: input.method,
                        stage: input.stage,
                    });
                row.stage = input.stage;
                next.requests
                    .insert(input.local_ref.clone(), Request { input, row });
            }
            for input in report.subscription_streams {
                let request = &next.requests[&input.request_ref];
                let row = McpTransportStreamRow {
                    stream_id: old
                        .and_then(|o| o.streams.get(&input.local_ref))
                        .filter(|r| r.request_id == request.row.request_id)
                        .map(|r| r.stream_id.clone())
                        .unwrap_or_else(|| OperationId::new().to_string()),
                    request_id: request.row.request_id.clone(),
                    observer_id: observer_id.clone(),
                    source: McpTransportSource::AdapterReported,
                    first_observed_at_ms: old
                        .and_then(|o| o.streams.get(&input.local_ref))
                        .filter(|s| s.request_id == request.row.request_id)
                        .map_or(now_ms, |s| s.first_observed_at_ms),
                    tools_list_changed: true,
                };
                next.streams.insert(input.local_ref, row);
            }
        }
        let incomplete = next.incomplete;
        state.insert(channel.to_owned(), next);
        Ok(McpTransportReportResult {
            observer_id,
            coverage_incomplete: incomplete,
        })
    }
    /// Reads complete live connection rows for Core's owner-only client catalog.
    pub fn live_client_connections(
        &self,
        now: Instant,
    ) -> Result<(Vec<(McpTransportKind, McpTransportConnectionRow)>, bool), ManagementError> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| ManagementError::from(E::Unavailable))?;
        expire_rows(&mut state, now);
        let mut connections = Vec::new();
        let mut incomplete = false;
        for observer in state.values() {
            let fresh = now.saturating_duration_since(observer.last) <= Duration::from_secs(2);
            incomplete |= !fresh || observer.incomplete;
            if fresh {
                connections.extend(
                    observer
                        .connections
                        .values()
                        .cloned()
                        .map(|row| (observer.kind, row)),
                );
            }
        }
        Ok((connections, incomplete))
    }

    pub fn snapshot(
        &self,
        query: McpTransportQuery,
        access: TransportReadAccess,
        now_ms: u64,
        now: Instant,
    ) -> Result<McpTransportSnapshot, ManagementError> {
        if !access.connections && !access.requests && !access.streams {
            return Err(E::PermissionDenied.into());
        }
        let limit = query.limit.unwrap_or(25) as usize;
        if !(1..=100).contains(&limit) {
            return Err(E::InvalidArgument.into());
        }
        let mut state = self
            .state
            .lock()
            .map_err(|_| ManagementError::from(E::Unavailable))?;
        expire_rows(&mut state, now);
        let mut observers = Vec::new();
        let mut connections = Vec::new();
        let mut requests = Vec::new();
        let mut streams = Vec::new();
        let mut fresh = false;
        let mut stale = false;
        let mut incomplete = false;
        for observer in state.values() {
            let age = now.saturating_duration_since(observer.last);
            let status = if age >= Duration::from_secs(5) {
                McpTransportAvailability::Unavailable
            } else if age > Duration::from_secs(2) {
                McpTransportAvailability::Stale
            } else {
                McpTransportAvailability::Available
            };
            fresh |= status == McpTransportAvailability::Available;
            stale |= status == McpTransportAvailability::Stale;
            incomplete |= observer.incomplete || status != McpTransportAvailability::Available;
            observers.push(McpTransportObserverStatus {
                observer_id: observer.id.clone(),
                transport: observer.kind,
                last_report_at_ms: observer.last_ms,
                status,
            });
            if status != McpTransportAvailability::Available {
                continue;
            }
            connections.extend(observer.connections.values().cloned());
            requests.extend(
                observer
                    .requests
                    .values()
                    .map(|request| request.row.clone()),
            );
            streams.extend(observer.streams.values().cloned());
        }
        connections.sort_by(|a, b| {
            (a.first_observed_at_ms, &a.connection_id)
                .cmp(&(b.first_observed_at_ms, &b.connection_id))
        });
        requests.sort_by(|a, b| {
            (a.first_observed_at_ms, &a.request_id).cmp(&(b.first_observed_at_ms, &b.request_id))
        });
        streams.sort_by(|a, b| {
            (a.first_observed_at_ms, &a.stream_id).cmp(&(b.first_observed_at_ms, &b.stream_id))
        });
        let page = |count: usize| McpTransportRows::<()> {
            items: Vec::new(),
            total_tracked: count as u32,
            truncated: count > limit,
        };
        let c = page(connections.len());
        let r = page(requests.len());
        let s = page(streams.len());
        connections.truncate(limit);
        requests.truncate(limit);
        streams.truncate(limit);
        let mut snapshot = McpTransportSnapshot {
            instance_id: self.instance.clone(),
            observed_at_ms: now_ms,
            status: if fresh {
                McpTransportAvailability::Available
            } else if stale {
                McpTransportAvailability::Stale
            } else {
                McpTransportAvailability::Unavailable
            },
            can_read_connections: access.connections,
            can_read_requests: access.requests,
            can_read_subscription_streams: access.streams,
            coverage_incomplete: incomplete || state.is_empty(),
            observers,
            connections: access.connections.then_some(McpTransportRows {
                items: connections,
                total_tracked: c.total_tracked,
                truncated: c.truncated,
            }),
            requests: access.requests.then_some(McpTransportRows {
                items: requests,
                total_tracked: r.total_tracked,
                truncated: r.truncated,
            }),
            subscription_streams: access.streams.then_some(McpTransportRows {
                items: streams,
                total_tracked: s.total_tracked,
                truncated: s.truncated,
            }),
        };
        while serde_json::to_vec(&snapshot)
            .map_err(|_| ManagementError::from(E::Unavailable))?
            .len()
            > MCP_TRANSPORT_BYTES
        {
            // Never truncate a row or expose data from an unreadable group.
            if let Some(page) = snapshot.requests.as_mut().filter(|p| !p.items.is_empty()) {
                page.items.pop();
                page.truncated = true;
            } else if let Some(page) = snapshot
                .subscription_streams
                .as_mut()
                .filter(|p| !p.items.is_empty())
            {
                page.items.pop();
                page.truncated = true;
            } else if let Some(page) = snapshot
                .connections
                .as_mut()
                .filter(|p| !p.items.is_empty())
            {
                page.items.pop();
                page.truncated = true;
            } else {
                return Err(E::ResourceLimit.into());
            }
        }
        Ok(snapshot)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> McpTransportReport {
        let c = OperationId::new().to_string();
        let r = OperationId::new().to_string();
        McpTransportReport {
            sequence: 1,
            transport: McpTransportKind::Http,
            connections: vec![McpTransportConnectionInput {
                local_ref: c.clone(),
                stage: McpTransportConnectionStage::Active,
                client_name: Some("Example MCP".into()),
            }],
            requests: vec![McpTransportRequestInput {
                local_ref: r,
                connection_ref: c,
                method: McpTransportMethod::CallTool,
                stage: McpTransportRequestStage::Executing,
            }],
            subscription_streams: vec![],
            coverage_incomplete: false,
        }
    }
    fn all() -> TransportReadAccess {
        TransportReadAccess {
            connections: true,
            requests: true,
            streams: true,
        }
    }
    fn report(
        registry: &McpTransportObservations,
        channel: &str,
        value: McpTransportReport,
        now: Instant,
    ) -> McpTransportReportResult {
        registry.report(channel, value, 100, now).expect("report")
    }

    #[test]
    fn stable_ids_survive_updates_and_names_are_diagnostic() {
        let registry = McpTransportObservations::new();
        let now = Instant::now();
        let mut value = fixture();
        let first = report(&registry, "one", value.clone(), now);
        let initial = registry
            .snapshot(Default::default(), all(), 100, now)
            .expect("transport observation fixture");
        let initial_connections = initial.connections.expect("transport observation fixture");
        let row = &initial_connections.items[0];
        assert_eq!(row.client_name.as_deref(), Some("Example MCP"));

        value.sequence += 1;
        value.connections[0].client_name = Some("Invalid\nlabel".into());
        let later = now + Duration::from_secs(1);
        assert_eq!(
            report(&registry, "one", value.clone(), later).observer_id,
            first.observer_id
        );
        let snapshot = registry
            .snapshot(Default::default(), all(), 200, later)
            .expect("transport observation fixture");
        let connections = snapshot.connections.expect("transport observation fixture");
        assert_eq!(connections.items[0].connection_id, row.connection_id);
        assert!(connections.items[0].client_name.is_none());

        value.sequence += 1;
        value.requests[0].connection_ref = OperationId::new().to_string();
        assert!(
            registry
                .report("one", value, 300, later + Duration::from_secs(1))
                .is_err()
        );
        assert_eq!(
            registry
                .snapshot(Default::default(), all(), 200, later)
                .expect("transport observation fixture")
                .requests
                .expect("transport observation fixture")
                .total_tracked,
            1
        );
    }

    #[test]
    fn stale_unavailable_disconnect_and_restart_never_mean_zero_activity_success() {
        let registry = McpTransportObservations::new();
        let now = Instant::now();
        report(&registry, "one", fixture(), now);
        let initial = registry
            .snapshot(Default::default(), all(), 100, now)
            .expect("snapshot");
        let stale = registry
            .snapshot(
                Default::default(),
                all(),
                3100,
                now + Duration::from_secs(3),
            )
            .expect("stale");
        assert_eq!(stale.status, McpTransportAvailability::Stale);
        assert!(stale.coverage_incomplete);
        assert!(stale.requests.expect("requests").items.is_empty());
        assert_eq!(
            registry
                .snapshot(
                    Default::default(),
                    all(),
                    6100,
                    now + Duration::from_secs(6)
                )
                .expect("expired")
                .status,
            McpTransportAvailability::Unavailable
        );
        registry.forget("one");
        assert_eq!(
            registry
                .snapshot(Default::default(), all(), 100, now)
                .expect("disconnected")
                .status,
            McpTransportAvailability::Unavailable
        );
        assert_ne!(
            McpTransportObservations::new()
                .snapshot(Default::default(), all(), 100, now)
                .expect("restart")
                .instance_id,
            initial.instance_id
        );
    }
    #[test]
    fn only_authorized_observation_groups_are_returned() {
        let registry = McpTransportObservations::new();
        let now = Instant::now();
        report(&registry, "one", fixture(), now);
        assert!(
            registry
                .snapshot(Default::default(), TransportReadAccess::default(), 100, now)
                .is_err()
        );
        let only = registry
            .snapshot(
                Default::default(),
                TransportReadAccess {
                    requests: true,
                    ..Default::default()
                },
                100,
                now,
            )
            .expect("one group");
        assert!(only.connections.is_none());
        assert!(only.subscription_streams.is_none());
        assert!(only.requests.is_some());
        assert!(
            registry
                .snapshot(McpTransportQuery { limit: Some(101) }, all(), 100, now)
                .is_err()
        );
    }
}
