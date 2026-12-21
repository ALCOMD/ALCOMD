//! Semantic page sessions. The Core owns identity and revisions. Only the GUI
//! chooses widgets, layout, focus and local drafts.
use super::{
    Applications, ConnectionState, DispatchAction,
    m6_runtime::PlatformExtensionRuntime,
    m8_tools_rpc::{self, Invocation},
};
use alcomd_application::{self as app, M6RuntimeAdapter};
use alcomd_protocol::{self as rpc, PageNode};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    sync::Arc,
};
use tokio::sync::Mutex;

type Failure = rpc::RpcError;
fn invalid() -> Failure {
    Failure::invalid_request()
}
fn stale() -> Failure {
    Failure::extension(rpc::error_code::EXTENSION_PAGE_SESSION_STALE)
}
fn busy() -> Failure {
    Failure::extension(rpc::error_code::EXTENSION_BUSY)
}
fn malformed() -> Failure {
    Failure::extension(rpc::error_code::EXTENSION_PAGE_INVALID)
}
fn unavailable() -> Failure {
    Failure::extension(rpc::error_code::EXTENSION_PAGE_UNAVAILABLE)
}
fn key(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}
fn runtime_error(e: app::M6Error) -> Failure {
    match e.code() {
        app::M6ErrorCode::Busy => busy(),
        app::M6ErrorCode::RevisionConflict => Failure::revision_conflict(),
        app::M6ErrorCode::InstanceStale => stale(),
        app::M6ErrorCode::InvalidInput => invalid(),
        code => Failure::extension(super::m6_rpc::error_name(code)),
    }
}
#[derive(Default)]
struct Controls {
    nodes: HashSet<String>,
    actions: HashSet<String>,
    inputs: HashMap<String, bool>,
}
impl Controls {
    fn validate(
        &mut self,
        nodes: &[PageNode],
        components: &[String],
        depth: usize,
    ) -> Result<(), Failure> {
        if depth > 12 || nodes.is_empty() {
            return Err(malformed());
        }
        for node in nodes {
            let (kind, id) = match node {
                PageNode::Section { id, children, .. } => {
                    self.validate(children, components, depth + 1)?;
                    ("section", id)
                }
                PageNode::Form { id, children } => {
                    self.validate(children, components, depth + 1)?;
                    ("form", id)
                }
                PageNode::Text { id, .. } => ("text", id),
                PageNode::Button {
                    id,
                    action,
                    disabled,
                    ..
                } => {
                    if !key(action) {
                        return Err(malformed());
                    }
                    if !disabled {
                        self.actions.insert(action.clone());
                    }
                    ("button", id)
                }
                PageNode::Input { id, .. } => {
                    self.inputs.insert(id.clone(), false);
                    ("input", id)
                }
                PageNode::File { id, extensions, .. } => {
                    if extensions.len() > 32
                        || extensions.iter().any(|s| {
                            s.is_empty()
                                || s.len() > 32
                                || !s.bytes().all(|b| b.is_ascii_alphanumeric())
                        })
                    {
                        return Err(malformed());
                    }
                    self.inputs.insert(id.clone(), false);
                    ("file", id)
                }
                PageNode::Checkbox { id, .. } => {
                    self.inputs.insert(id.clone(), true);
                    ("checkbox", id)
                }
                PageNode::Table {
                    id,
                    columns,
                    rows,
                    previous_action,
                    next_action,
                } => {
                    if columns.is_empty()
                        || columns.len() > 32
                        || rows.len() > 500
                        || rows.iter().any(|row| row.len() != columns.len())
                    {
                        return Err(malformed());
                    }
                    for action in [previous_action, next_action].into_iter().flatten() {
                        if !key(action) {
                            return Err(malformed());
                        }
                        self.actions.insert(action.clone());
                    }
                    ("table", id)
                }
                PageNode::Detail { id, .. } => ("detail", id),
                PageNode::Progress { id, value, .. } => {
                    if value.is_some_and(|v| !(0.0..=1.0).contains(&v)) {
                        return Err(malformed());
                    }
                    ("progress", id)
                }
                PageNode::Error { id, .. } => ("error", id),
            };
            if !components.iter().any(|name| name == kind)
                || !key(id)
                || !self.nodes.insert(id.clone())
                || self.nodes.len() > 512
            {
                return Err(malformed());
            }
        }
        Ok(())
    }
    fn accepts(&self, action: &str, values: &BTreeMap<String, Value>) -> bool {
        self.actions.contains(action)
            && values.iter().all(|(id, v)| {
                self.inputs.get(id).is_some_and(|boolean| {
                    if *boolean {
                        v.is_boolean()
                    } else {
                        v.as_str()
                            .is_some_and(|s| s.len() <= 64 * 1024 && !s.contains('\0'))
                    }
                })
            })
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct View {
    nodes: Vec<PageNode>,
}
pub(super) fn validate_snapshot(
    value: &Value,
    components: &[String],
) -> Result<(), app::ToolError> {
    let view = View::deserialize(value).map_err(|_| app::ToolError::OutputInvalid)?;
    Controls::default()
        .validate(&view.nodes, components, 0)
        .map_err(|_| app::ToolError::OutputInvalid)
}

fn action_error(error: app::ToolError) -> Failure {
    match error {
        app::ToolError::RevisionConflict => Failure::revision_conflict(),
        app::ToolError::IdempotencyConflict => Failure::idempotency_conflict(),
        app::ToolError::InProgress => busy(),
        app::ToolError::InvalidInput => invalid(),
        app::ToolError::OutputInvalid => malformed(),
        _ => unavailable(),
    }
}

fn receipt_snapshot(
    p: rpc::ExtensionPagesDispatchParams,
    receipt: app::ToolCallResult,
) -> Result<rpc::ExtensionPageResult, Failure> {
    // Return the original snapshot without restoring the session or invoking the backend.
    let operation_id = receipt.operation_ids.into_iter().next();
    let nodes = match receipt.error {
        None => {
            serde_json::from_value::<View>(receipt.data)
                .map_err(|_| malformed())?
                .nodes
        }
        Some(error) if operation_id.is_some() => {
            // Never expose malformed backend nodes or hide already accepted work.
            let text = match error {
                app::ToolError::WriteOutcomeUnknown => "write_outcome_unknown".into(),
                other => action_error(other).code,
            };
            vec![PageNode::Error {
                id: "outcome".into(),
                text,
            }]
        }
        Some(error) => return Err(action_error(error)),
    };
    Ok(rpc::ExtensionPageResult {
        extension_id: p.extension_id,
        page_id: p.page_id,
        session_id: p.session_id,
        revision: p.expected_revision.checked_add(1).ok_or_else(stale)?,
        nodes,
        operation_id,
    })
}

struct State {
    controls: Controls,
    revision: u64,
}
struct Session {
    instance: app::ExtensionInstance,
    connection: String,
    id: String,
    page: app::ExtensionPageDeclaration,
    locale: String,
    state: Mutex<State>,
}
impl Session {
    fn params(&self) -> Value {
        json!({"extensionId":self.instance.extension_id,"pageId":self.page.id,"sessionId":self.id,"locale":self.locale})
    }
    fn render(
        &self,
        state: &mut State,
        value: Value,
        operation_id: Option<String>,
    ) -> Result<rpc::ExtensionPageResult, Failure> {
        if serde_json::to_vec(&value).map_err(|_| malformed())?.len() > 512 * 1024 {
            return Err(malformed());
        }
        let view: View = serde_json::from_value(value).map_err(|_| malformed())?;
        let mut controls = Controls::default();
        controls.validate(&view.nodes, &self.page.components, 0)?;
        state.controls = controls;
        state.revision = state.revision.checked_add(1).ok_or_else(stale)?;
        Ok(rpc::ExtensionPageResult {
            extension_id: self.instance.extension_id.clone(),
            page_id: self.page.id.clone(),
            session_id: self.id.clone(),
            revision: state.revision,
            nodes: view.nodes,
            operation_id,
        })
    }
}
pub(super) struct Pages {
    runtime: PlatformExtensionRuntime,
    sessions: Mutex<HashMap<String, Arc<Session>>>,
}
impl Pages {
    pub(super) fn new(runtime: PlatformExtensionRuntime) -> Self {
        Self {
            runtime,
            sessions: Mutex::default(),
        }
    }
    async fn open(
        &self,
        apps: &Applications,
        access: &app::AccessContext,
        connection: &str,
        p: rpc::ExtensionPagesOpenParams,
    ) -> Result<rpc::ExtensionPageResult, Failure> {
        if p.locale.is_empty()
            || p.locale.len() > 48
            || !p
                .locale
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return Err(invalid());
        }
        let record = apps
            .m6
            .get(access, p.extension_id.clone())
            .await
            .map_err(runtime_error)?;
        let page = record
            .evidence
            .pages
            .into_iter()
            .find(|v| v.id == p.page_id)
            .ok_or_else(unavailable)?;
        let instance = apps
            .m6
            .ensure_started(access.principal().clone(), p.extension_id)
            .await
            .map_err(runtime_error)?;
        if instance.package_digest != record.package_digest
            || instance.lifecycle_generation != record.lifecycle_generation
        {
            return Err(stale());
        }
        let session = Arc::new(Session {
            instance,
            connection: connection.to_owned(),
            id: app::OperationId::new().to_string(),
            page,
            locale: p.locale,
            state: Mutex::new(State {
                controls: Controls::default(),
                revision: 0,
            }),
        });
        {
            let mut sessions = self.sessions.lock().await;
            if sessions.len() >= 256
                || sessions
                    .values()
                    .filter(|s| s.connection == connection)
                    .count()
                    >= 32
            {
                return Err(busy());
            }
            self.runtime
                .session(&session.instance, session.id.clone(), true)
                .map_err(runtime_error)?;
            sessions.insert(session.id.clone(), session.clone());
        }
        let result = async {
            let mut state = session.state.lock().await;
            let view = self
                .runtime
                .request(&session.instance, "pages.open", session.params(), None)
                .await
                .map_err(runtime_error)?;
            session.render(&mut state, view, None)
        }
        .await;
        if result.is_err() {
            self.close(session).await
        }
        result
    }
    async fn get(
        &self,
        connection: &str,
        extension: &str,
        page: &str,
        id: &str,
    ) -> Result<Arc<Session>, Failure> {
        self.sessions
            .lock()
            .await
            .get(id)
            .filter(|s| {
                s.connection == connection
                    && s.instance.extension_id == extension
                    && s.page.id == page
            })
            .cloned()
            .ok_or_else(stale)
    }
    async fn close(&self, s: Arc<Session>) {
        if self.sessions.lock().await.remove(&s.id).is_some() {
            let _ = self.runtime.session(&s.instance, s.id.clone(), false);
            let runtime = self.runtime.clone();
            tokio::spawn(async move {
                let _ = runtime
                    .request(&s.instance, "pages.close", s.params(), None)
                    .await;
            });
        }
    }
    pub(super) async fn close_connection(&self, connection: &str, _now: u64) {
        let sessions: Vec<_> = self
            .sessions
            .lock()
            .await
            .values()
            .filter(|s| s.connection == connection)
            .cloned()
            .collect();
        for s in sessions {
            self.close(s).await;
        }
    }
    pub(super) async fn maintain(&self, _now: u64) {
        let sessions: Vec<_> = self.sessions.lock().await.values().cloned().collect();
        for s in sessions {
            if self
                .runtime
                .running(&s.instance.extension_id)
                .await
                .as_ref()
                != Some(&s.instance)
            {
                self.sessions.lock().await.remove(&s.id);
            }
        }
    }
    async fn action(
        &self,
        apps: &Applications,
        access: &app::AccessContext,
        connection: &str,
        p: rpc::ExtensionPagesDispatchParams,
    ) -> Result<rpc::ExtensionPageResult, Failure> {
        let key = app::IdempotencyKey::parse(p.idempotency_key.clone()).map_err(|_| invalid())?;
        // Fingerprint only the original dispatch input. Locale is session metadata
        // and cannot be reconstructed by a reconnecting client.
        let mut params = json!({
            "extensionId":p.extension_id, "pageId":p.page_id, "sessionId":p.session_id,
            "action":p.action, "values":p.values, "expectedRevision":p.expected_revision
        });
        let fingerprint =
            app::tool_request_fingerprint(&p.page_id, &params).map_err(action_error)?;
        if let Some(receipt) = apps
            .store
            .entry_receipt(
                access.principal().clone(),
                app::ExtensionEntryKind::Page,
                Some(p.extension_id.clone()),
                p.page_id.clone(),
                key.clone(),
                fingerprint.clone(),
            )
            .await
            .map_err(action_error)?
        {
            return receipt_snapshot(p, receipt);
        }
        let session = self
            .get(connection, &p.extension_id, &p.page_id, &p.session_id)
            .await?;
        let mut state = session.state.try_lock().map_err(|_| busy())?;
        params["locale"] = json!(session.locale);
        if state.revision != p.expected_revision {
            return Err(Failure::revision_conflict());
        }
        if !state.controls.accepts(&p.action, &p.values) {
            return Err(Failure::extension(
                rpc::error_code::EXTENSION_ACTION_INVALID,
            ));
        }
        let record = apps
            .m6
            .get(access, p.extension_id.clone())
            .await
            .map_err(runtime_error)?;
        let result = m8_tools_rpc::invoke(
            apps,
            access,
            Invocation {
                provider: &record,
                kind: app::ExtensionEntryKind::Page,
                name: &p.page_id,
                key,
                fingerprint,
                params,
                schema: None,
                session: Some(&session.instance),
            },
        )
        .await;
        let result = result.map_err(action_error)?;
        if result.error.is_some() || result.replayed {
            let snapshot = receipt_snapshot(p, result)?;
            // The previous controls no longer describe the backend after a failed
            // action. A successful refresh will publish new controls.
            state.controls = Controls::default();
            state.revision = snapshot.revision;
            return Ok(snapshot);
        }
        session.render(
            &mut state,
            result.data,
            result.operation_ids.into_iter().next(),
        )
    }
}

pub(super) async fn dispatch(
    request: rpc::RequestEnvelope,
    state: &ConnectionState,
    apps: &Applications,
    access: &app::AccessContext,
) -> DispatchAction {
    if let Some(action) =
        super::require_capability(&request.id, state, rpc::CAPABILITY_EXTENSIONS_PAGES_V1)
    {
        return action;
    }
    let pages = &apps.m7;
    let conn = &state.connection_id;
    let result: Result<Value, Failure> = async {
        if !request.params.is_object() {
            return Err(invalid());
        }
        let value = match request.method.as_str() {
            rpc::METHOD_EXTENSIONS_PAGES_OPEN => {
                pages
                    .open(
                        apps,
                        access,
                        conn,
                        serde_json::from_value(request.params).map_err(|_| invalid())?,
                    )
                    .await?
            }
            rpc::METHOD_EXTENSIONS_PAGES_DISPATCH => {
                pages
                    .action(
                        apps,
                        access,
                        conn,
                        serde_json::from_value(request.params).map_err(|_| invalid())?,
                    )
                    .await?
            }
            rpc::METHOD_EXTENSIONS_PAGES_REFRESH => {
                let p: rpc::ExtensionPagesRefreshParams =
                    serde_json::from_value(request.params).map_err(|_| invalid())?;
                let session = pages
                    .get(conn, &p.extension_id, &p.page_id, &p.session_id)
                    .await?;
                let mut state = session.state.try_lock().map_err(|_| busy())?;
                let view = pages
                    .runtime
                    .request(&session.instance, "pages.refresh", session.params(), None)
                    .await
                    .map_err(runtime_error)?;
                session.render(&mut state, view, None)?
            }
            rpc::METHOD_EXTENSIONS_PAGES_CLOSE => {
                let p: rpc::ExtensionPagesCloseParams =
                    serde_json::from_value(request.params).map_err(|_| invalid())?;
                let s = pages
                    .get(conn, &p.extension_id, &p.page_id, &p.session_id)
                    .await?;
                pages.close(s).await;
                return Ok(json!({"closed":true}));
            }
            _ => return Err(invalid()),
        };
        serde_json::to_value(value).map_err(|_| malformed())
    }
    .await;
    match result {
        Ok(value) => super::success_action(request.id, value, None),
        Err(err) => super::error_action(Some(request.id), err, false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn page_controls_are_declared_unique_and_typed() {
        let nodes:Vec<PageNode>=serde_json::from_value(json!([{"type":"checkbox","id":"toggle","label":"Example","checked":false},{"type":"button","id":"submit","label":"Apply","action":"save"}])).expect("valid fixture");
        let mut controls = Controls::default();
        assert!(controls.validate(&nodes, &["button".into()], 0).is_err());
        let mut controls = Controls::default();
        let kinds = vec!["checkbox".into(), "button".into()];
        controls.validate(&nodes, &kinds, 0).expect("valid fixture");
        assert!(controls.accepts("save", &BTreeMap::from([("toggle".into(), json!(true))])));
        assert!(!controls.accepts("save", &BTreeMap::from([("toggle".into(), json!("true"))])));
        assert!(!controls.accepts("other", &BTreeMap::new()));
        assert!(controls.validate(&nodes, &kinds, 0).is_err());
    }
}
