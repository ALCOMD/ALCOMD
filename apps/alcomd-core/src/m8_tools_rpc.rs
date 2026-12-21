//! Commands and tools are projections of the same committed extension declarations.
use super::{Applications, ConnectionState, DispatchAction, error_action, success_action};
use alcomd_application::{self as app, ExtensionEntryKind, ToolError as E};
use alcomd_protocol as rpc;
use alcomd_store::{EntryRequest, EntryStart};
use serde_json::{Value, json};
use std::borrow::Cow;
use std::collections::HashSet;
use std::sync::LazyLock;

fn now() -> Result<u64, E> {
    super::current_time_ms().map_err(|_| E::Unavailable)
}
pub(super) fn auth(access: &app::AccessContext) -> Result<app::ToolAuthentication, E> {
    if access.is_mcp_client() {
        Ok(app::ToolAuthentication::LocalMcp)
    } else {
        Err(E::PermissionDenied)
    }
}
fn failure(id: String, error: E) -> DispatchAction {
    let error=match error {
        E::PermissionDenied=>rpc::RpcError::permission_denied(),E::RevisionConflict=>rpc::RpcError::revision_conflict(),E::IdempotencyConflict=>rpc::RpcError::idempotency_conflict(),E::InvalidInput|E::ResourceLimit=>rpc::RpcError::invalid_request(),
        _=>rpc::RpcError{code:format!("mcp_tool_{}",serde_json::to_value(error).ok().and_then(|v|v.as_str().map(str::to_owned)).unwrap_or_else(||"unavailable".into())),message:"The extension tool could not complete. Inspect any accepted Core effect before retrying.".into(),diagnostic_id:None,data:None},
    };
    error_action(Some(id), error, false)
}
#[derive(Clone)]
struct Entry {
    descriptor: Cow<'static, app::ToolDescriptor>,
    provider: Option<app::ExtensionRecord>,
    declaration: Option<app::ToolDeclaration>,
}
fn builtin() -> Result<Vec<app::ToolDescriptor>, E> {
    use app::ToolEffect as Effect;
    let root: Value =
        serde_json::from_str(rpc::embedded::PACKAGE_REMOVAL).map_err(|_| E::Unavailable)?;
    root["x-alcomd-tools"]
        .as_array()
        .ok_or(E::Unavailable)?
        .iter()
        .map(|item| {
            let name = item["name"].as_str().ok_or(E::Unavailable)?;
            let (effect, required_permissions): (_, &[&str]) = match name {
                "alcomd_list_projects" | "alcomd_get_project" => (Effect::Read, &["projects.read"]),
                "alcomd_plan_package_remove" => (
                    Effect::Plan,
                    &["projects.read", "repositories.read", "packages.read"],
                ),
                "alcomd_apply_package_changes" => (
                    Effect::Apply,
                    &[
                        "projects.read",
                        "repositories.read",
                        "packages.read",
                        "packages.manage",
                    ],
                ),
                "alcomd_get_operation" | "alcomd_list_operations" => {
                    (Effect::Read, &["operations.read"])
                }
                "alcomd_cancel_operation" => (Effect::Cancel, &["operations.cancel"]),
                _ => return Err(E::Unavailable),
            };
            let input = rpc::mcp_tool_schema(&item["inputSchema"], &root);
            let output = rpc::mcp_tool_schema(&item["outputSchema"], &root);
            Ok(app::ToolDescriptor {
                name: name.into(),
                title: item["title"].as_str().ok_or(E::Unavailable)?.into(),
                description: item["description"].as_str().ok_or(E::Unavailable)?.into(),
                input_schema: input,
                output_schema: output,
                effect,
                required_permissions: required_permissions
                    .iter()
                    .map(|p| (*p).to_owned())
                    .collect(),
                origin: None,
            })
        })
        .collect()
}
fn append_builtin_tools(entries: &mut Vec<app::ToolDescriptor>, contract: &str) -> Result<(), E> {
    let schema: Value = serde_json::from_str(contract).map_err(|_| E::Unavailable)?;
    for entry in schema["x-alcomd-tools"].as_array().ok_or(E::Unavailable)? {
        let field = |key: &str| entry[key].as_str().map(str::to_owned).ok_or(E::Unavailable);
        let effect = match field("effect")?.as_str() {
            "read" => app::ToolEffect::Read,
            "plan" => app::ToolEffect::Plan,
            "apply" => app::ToolEffect::Apply,
            _ => return Err(E::Unavailable),
        };
        let schema_field = |key: &str| rpc::mcp_tool_schema(&entry[key], &schema);
        entries.push(app::ToolDescriptor {
            name: field("name")?,
            title: field("title")?,
            description: field("description")?,
            input_schema: schema_field("inputSchema"),
            output_schema: schema_field("outputSchema"),
            effect,
            required_permissions: serde_json::from_value(
                entry
                    .get("requiredPermissions")
                    .cloned()
                    .unwrap_or_else(|| json!([])),
            )
            .map_err(|_| E::Unavailable)?,
            origin: None,
        });
    }
    Ok(())
}

// Only embedded contracts are process-wide. Connection capabilities, extension
// declarations, access checks and the catalog fingerprint stay request-scoped.
static BUILTINS: LazyLock<Result<Vec<app::ToolDescriptor>, E>> = LazyLock::new(|| {
    let mut entries = builtin()?;
    for contract in [
        rpc::embedded::AI_CLIENTS,
        rpc::embedded::DESKTOP_ACTIONS,
        rpc::embedded::ENVIRONMENT,
        rpc::embedded::OPERATIONS,
        rpc::embedded::PROJECT_WORKFLOWS,
        rpc::embedded::PROJECT_INVENTORY,
        rpc::embedded::TEMPLATE_EDIT,
        rpc::embedded::EXTENSIONS,
        rpc::embedded::PROJECT_CATALOG,
    ] {
        append_builtin_tools(&mut entries, contract)?;
    }
    Ok(entries)
});

static PACKAGE_TOOLS: LazyLock<Result<Vec<app::ToolDescriptor>, E>> = LazyLock::new(|| {
    let mut entries = Vec::new();
    append_builtin_tools(&mut entries, rpc::embedded::PACKAGE_CATALOG_PLAN)?;
    Ok(entries)
});

fn builtin_entries(capabilities: &HashSet<String>) -> Result<Vec<Entry>, E> {
    let package_plan = capabilities.contains(rpc::CAPABILITY_MCP_PACKAGES_CATALOG_PLAN_V1);
    let builtin = BUILTINS.as_ref().map_err(|e| *e)?;
    let packages = if package_plan {
        PACKAGE_TOOLS.as_ref().map_err(|e| *e)?.as_slice()
    } else {
        &[]
    };
    let mut entries = Vec::with_capacity(builtin.len() + packages.len());
    for tool in builtin.iter().chain(packages) {
        let name = &tool.name;
        let available = if let Some(required) = rpc::mcp_project_catalog_capabilities(name) {
            required
                .iter()
                .any(|capability| capabilities.contains(*capability))
        } else {
            rpc::mcp_workflows_tool_capability(name)
                .or_else(|| rpc::mcp_environment_tool_capability(name))
                .or_else(|| rpc::mcp_extension_management_capability(name))
                .or_else(|| rpc::mcp_operation_tool_capability(name))
                .is_none_or(|capability| capabilities.contains(capability))
        };
        if !available {
            continue;
        }
        let mut descriptor = Cow::Borrowed(tool);
        if package_plan && name == "alcomd_apply_package_changes" {
            let plan = descriptor.to_mut();
            plan.title = "Apply a reviewed package plan".into();
            plan.description = "Only call after the operator has reviewed and confirmed the entire original plan. Applies that plan without replanning and returns an operation to check.".into();
        }
        entries.push(Entry {
            descriptor,
            provider: None,
            declaration: None,
        });
    }
    Ok(entries)
}

async fn entries(
    apps: &Applications,
    authentication: app::ToolAuthentication,
    capabilities: &HashSet<String>,
    kind: ExtensionEntryKind,
    extension: Option<&str>,
) -> Result<(Vec<Entry>, String), E> {
    let mut providers = Vec::new();
    let access = authentication.access();
    let mut cursor = None;
    loop {
        let page = apps
            .m6
            .list(&access, cursor, 100)
            .await
            .map_err(|_| E::Unavailable)?;
        providers.extend(page.extensions.into_iter().filter(|r| {
            r.desired_state == app::ExtensionDesiredState::Enabled
                && r.quarantine_state == app::ExtensionQuarantineState::Clear
        }));
        cursor = page.next_cursor;
        if cursor.is_none() {
            break;
        }
    }
    let mut evidence = json!({"auth":authentication.binding(),"kind":kind,"extension":extension});
    let mut entries = if kind == ExtensionEntryKind::Mcp {
        builtin_entries(capabilities)?
    } else {
        Vec::new()
    };
    for provider in providers {
        if extension.is_some_and(|id| id != provider.extension_id) {
            continue;
        }
        let origin = app::ToolOrigin {
            extension_id: provider.extension_id.clone(),
            package_digest: app::encode_hex(&provider.package_digest),
            version: provider.version.clone(),
        };
        let declarations = match kind {
            ExtensionEntryKind::Mcp => &provider.evidence.mcp_tools,
            ExtensionEntryKind::Cli => &provider.evidence.cli_commands,
            ExtensionEntryKind::Page => return Err(E::InvalidInput),
        };
        for declaration in declarations {
            let mut descriptor = app::ToolDescriptor::extension(origin.clone(), declaration)?;
            if kind == ExtensionEntryKind::Cli {
                descriptor.name.clone_from(&declaration.name);
                descriptor.title.clone_from(&declaration.title);
                descriptor
                    .output_schema
                    .clone_from(&declaration.output_schema);
            }
            entries.push(Entry {
                descriptor: Cow::Owned(descriptor),
                provider: Some(provider.clone()),
                declaration: Some(declaration.clone()),
            });
        }
    }
    entries.sort_by(|a, b| a.descriptor.name.cmp(&b.descriptor.name));
    if kind == ExtensionEntryKind::Mcp
        && entries
            .windows(2)
            .any(|pair| pair[0].descriptor.name == pair[1].descriptor.name)
    {
        return Err(E::ProviderUnavailable);
    }
    evidence["tools"] =
        serde_json::to_value(entries.iter().map(|e| &e.descriptor).collect::<Vec<_>>())
            .map_err(|_| E::Unavailable)?;
    let fingerprint = app::tool_cursor_mac(
        &apps.tools_cursor_key,
        &serde_json::to_vec(&evidence).map_err(|_| E::Unavailable)?,
    );
    Ok((entries, fingerprint))
}

fn catalog(
    entries: Vec<Entry>,
    fingerprint: String,
    request: app::ToolCatalogRequest,
    key: &[u8; 32],
) -> Result<app::ToolCatalogPage, E> {
    if let Some(name) = request.name {
        if request.cursor.is_some() || request.limit.is_some() || name.len() > 64 {
            return Err(E::InvalidInput);
        }
        return Ok(app::ToolCatalogPage {
            tools: entries
                .into_iter()
                .filter(|e| e.descriptor.name == name)
                .map(|e| e.descriptor.into_owned())
                .collect(),
            next_cursor: None,
            catalog_fingerprint: fingerprint,
        });
    }
    let limit = request.limit.unwrap_or(16);
    if !(1..=32).contains(&limit) {
        return Err(E::InvalidInput);
    }
    let mut offset = 0usize;
    if let Some(cursor) = request.cursor {
        if cursor.len() > 256 {
            return Err(E::InvalidInput);
        }
        let parts = cursor.split('.').collect::<Vec<_>>();
        if parts.len() != 3 || parts[1] != fingerprint {
            return Err(E::RevisionConflict);
        }
        offset = parts[0].parse().map_err(|_| E::RevisionConflict)?;
        let expected = app::tool_cursor_mac(key, format!("{}.{}", offset, fingerprint).as_bytes());
        if expected != parts[2] || offset > entries.len() {
            return Err(E::RevisionConflict);
        }
    }
    let mut tools = Vec::new();
    let mut bytes = 0;
    for entry in entries.iter().skip(offset).take(limit as usize) {
        let size = serde_json::to_vec(&entry.descriptor)
            .map_err(|_| E::Unavailable)?
            .len();
        if size > 262144 {
            return Err(E::ResourceLimit);
        }
        if bytes + size > 524288 && !tools.is_empty() {
            break;
        }
        bytes += size;
        tools.push(entry.descriptor.as_ref().clone());
    }
    let after = offset + tools.len();
    let next_cursor = (after < entries.len()).then(|| {
        let text = format!("{after}.{fingerprint}");
        format!("{text}.{}", app::tool_cursor_mac(key, text.as_bytes()))
    });
    Ok(app::ToolCatalogPage {
        tools,
        next_cursor,
        catalog_fingerprint: fingerprint,
    })
}

/// Admission and completion share one durable receipt for all three front ends.
/// Dropping the requester cannot make an externally dispatched action safe to retry.
struct Interrupted {
    store: alcomd_store::StateStoreHandle,
    call_id: Option<String>,
    execution_id: String,
    context: Option<app::ExtensionLogContext>,
}
impl Drop for Interrupted {
    fn drop(&mut self) {
        let Some(id) = self.call_id.take() else {
            return;
        };
        let store = self.store.clone();
        let execution_id = self.execution_id.clone();
        let context = self.context.take();
        tokio::spawn(async move {
            if let Some(ctx) = context {
                let _ = store
                    .record_extension_observation(
                        ctx,
                        "interrupted".into(),
                        app::LogOutcome::Unknown,
                    )
                    .await;
            }
            let result = app::ToolCallResult {
                data: Value::Null,
                execution_id,
                operation_ids: Vec::new(),
                replayed: false,
                error: Some(E::WriteOutcomeUnknown),
            };
            let _ = store
                .entry_finish(id, result, now().unwrap_or_default())
                .await;
        });
    }
}

pub(super) struct Invocation<'a> {
    pub provider: &'a app::ExtensionRecord,
    pub kind: ExtensionEntryKind,
    pub name: &'a str,
    pub key: app::IdempotencyKey,
    pub fingerprint: String,
    pub params: Value,
    pub schema: Option<&'a Value>,
    pub session: Option<&'a app::ExtensionInstance>,
}
pub(super) async fn invoke(
    apps: &Applications,
    access: &app::AccessContext,
    mut request: Invocation<'_>,
) -> Result<app::ToolCallResult, E> {
    let record = request.provider;
    let principal = access.principal().clone();
    let (call_id, execution_id) = match apps
        .store
        .entry_begin(
            EntryRequest {
                principal: principal.clone(),
                extension_id: record.extension_id.clone(),
                kind: request.kind,
                name: request.name.into(),
                key: request.key,
                fingerprint: request.fingerprint,
                package_digest: record.package_digest,
                generation: record.lifecycle_generation.get(),
            },
            now()?,
        )
        .await?
    {
        EntryStart::Receipt(result) => return Ok(result),
        EntryStart::Dispatch {
            call_id,
            execution_id,
        } => (call_id, execution_id),
    };
    let mut interruption = Interrupted {
        store: apps.store.clone(),
        call_id: Some(call_id.clone()),
        execution_id: execution_id.clone(),
        context: None,
    };
    let result = async {
        let instance = if let Some(session) = request.session {
            session.clone()
        } else {
            apps.m6
                .ensure_started(principal.clone(), record.extension_id.clone())
                .await
                .map_err(|_| E::ProviderUnavailable)?
        };
        if instance.package_digest != record.package_digest
            || instance.lifecycle_generation != record.lifecycle_generation
        {
            return Err(E::RevisionConflict);
        }
        apps.store
            .entry_bind(call_id.clone(), instance.clone())
            .await?;
        let ctx = app::ExtensionLogContext {
            instance: instance.clone(),
            owner: principal,
            actor: access.actor().to_owned(),
            execution_id: execution_id.clone(),
            parent_execution_id: None,
        };
        apps.store
            .record_extension_observation(
                ctx.clone(),
                "dispatched".into(),
                app::LogOutcome::Started,
            )
            .await?;
        interruption.context = Some(ctx.clone());
        request.params["callId"] = json!(call_id);
        request.params["executionId"] = json!(execution_id);
        let method = if request.kind == ExtensionEntryKind::Page {
            "pages.dispatch"
        } else {
            "entry.invoke"
        };
        let result = apps
            .extension_runtime
            .request(&instance, method, request.params, Some(ctx.clone()))
            .await;
        let (step, outcome) = match &result {
            Ok(_) => ("returned", app::LogOutcome::Succeeded),
            Err(e) if e.code() == app::M6ErrorCode::TimedOut => {
                ("timed_out", app::LogOutcome::Unknown)
            }
            Err(e)
                if matches!(
                    e.code(),
                    app::M6ErrorCode::InvalidInput
                        | app::M6ErrorCode::Busy
                        | app::M6ErrorCode::RevisionConflict
                ) =>
            {
                ("returned", app::LogOutcome::Failed)
            }
            Err(_) => ("interrupted", app::LogOutcome::Unknown),
        };
        apps.store
            .record_extension_observation(ctx, step.into(), outcome)
            .await?;
        let value = result.map_err(|e| match e.code() {
            app::M6ErrorCode::InvalidInput => E::InvalidInput,
            app::M6ErrorCode::Busy => E::InProgress,
            app::M6ErrorCode::RevisionConflict => E::RevisionConflict,
            _ => E::WriteOutcomeUnknown,
        })?;
        let size = if request.kind == ExtensionEntryKind::Page {
            512 * 1024
        } else {
            app::MCP_TOOLS_BYTES - 1024
        };
        if !rpc::has_safe_wire_numbers(&value)
            || serde_json::to_vec(&value)
                .map_err(|_| E::OutputInvalid)?
                .len()
                > size
            || request
                .schema
                .is_some_and(|schema| !app::entry_value_matches(schema, &value))
        {
            return Err(E::OutputInvalid);
        }
        if request.kind == ExtensionEntryKind::Page {
            // Replays must be safe even after the original provider has been removed.
            let page = record
                .evidence
                .pages
                .iter()
                .find(|page| page.id == request.name)
                .ok_or(E::OutputInvalid)?;
            super::m7_rpc::validate_snapshot(&value, &page.components)?;
        }
        Ok(value)
    }
    .await;
    let result = app::ToolCallResult {
        data: result.as_ref().ok().cloned().unwrap_or(Value::Null),
        execution_id,
        operation_ids: Vec::new(),
        replayed: false,
        error: result.err(),
    };
    let final_result = apps.store.entry_finish(call_id, result, now()?).await?;
    interruption.call_id = None;
    Ok(final_result)
}
async fn call(
    apps: &Applications,
    access: &app::AccessContext,
    authentication: app::ToolAuthentication,
    request: app::ToolCallRequest,
    kind: ExtensionEntryKind,
    extension: Option<&str>,
    capabilities: &HashSet<String>,
) -> Result<app::ToolCallResult, E> {
    if request.name.len() > 64
        || serde_json::to_vec(&request.arguments)
            .map_err(|_| E::InvalidInput)?
            .len()
            > app::MCP_TOOLS_BYTES
        || !request.arguments.is_object()
    {
        return Err(E::InvalidInput);
    }
    let mut arguments = request.arguments;
    let (key, explicit) = match arguments
        .as_object_mut()
        .and_then(|obj| obj.remove("idempotency_key"))
    {
        None => (app::OperationId::new().to_string(), false),
        Some(Value::String(s)) => (s, true),
        _ => return Err(E::InvalidInput),
    };
    let key = app::IdempotencyKey::parse(key).map_err(|_| E::InvalidInput)?;
    let request_fingerprint = app::tool_request_fingerprint(&request.name, &arguments)?;
    if explicit
        && let Some(result) = apps
            .store
            .entry_receipt(
                access.principal().clone(),
                kind,
                extension.map(str::to_owned),
                request.name.clone(),
                key.clone(),
                request_fingerprint.clone(),
            )
            .await?
    {
        return Ok(result);
    }
    let (items, fingerprint) = entries(apps, authentication, capabilities, kind, extension).await?;
    if request
        .catalog_fingerprint
        .as_ref()
        .is_some_and(|v| *v != fingerprint)
    {
        return Err(E::RevisionConflict);
    }
    let entry = items
        .into_iter()
        .find(|e| e.descriptor.name == request.name)
        .ok_or(E::ProviderUnavailable)?;
    let provider = entry.provider.ok_or(E::InvalidInput)?;
    let declaration = entry.declaration.ok_or(E::InvalidInput)?;
    if !app::entry_value_matches(&declaration.input_schema, &arguments) {
        return Err(E::InvalidInput);
    }
    invoke(apps,access,Invocation{
        provider:&provider,kind,name:&request.name,key,fingerprint:request_fingerprint,
        params:json!({"name":declaration.name,"kind":kind,"handler":declaration.handler.as_ref().unwrap_or(&declaration.name),"arguments":arguments}),
        schema:Some(&declaration.output_schema),session:None,
    }).await
}

pub(super) async fn dispatch(
    request: rpc::RequestEnvelope,
    state: &ConnectionState,
    apps: &Applications,
    access: &app::AccessContext,
) -> DispatchAction {
    let kind = match request.method.as_str() {
        rpc::METHOD_EXTENSIONS_CLI_COMMANDS_LIST | rpc::METHOD_EXTENSIONS_CLI_COMMANDS_INVOKE => {
            ExtensionEntryKind::Cli
        }
        _ => ExtensionEntryKind::Mcp,
    };
    let capability = match kind {
        ExtensionEntryKind::Cli => rpc::CAPABILITY_EXTENSION_CLI_COMMANDS_V1,
        ExtensionEntryKind::Mcp => rpc::CAPABILITY_MCP_EXTENSION_TOOLS_V1,
        ExtensionEntryKind::Page => rpc::CAPABILITY_EXTENSIONS_PAGES_V1,
    };
    if let Some(action) = super::require_capability(&request.id, state, capability) {
        return action;
    }
    let id = request.id;
    let result = async {
        let authentication = if kind == ExtensionEntryKind::Cli && access.principal() == &app::PrincipalId::local_owner(){
            app::ToolAuthentication::Native(access.clone())
        } else { auth(access)? };
        match request.method.as_str() {
            rpc::METHOD_MCP_TOOLS_CATALOG => {
                let params = serde_json::from_value(request.params).map_err(|_| E::InvalidInput)?;
                let (items, fingerprint) =
                    entries(apps, authentication, &state.capabilities, kind, None).await?;
                serde_json::to_value(catalog(items, fingerprint, params, &apps.tools_cursor_key)?)
                    .map_err(|_| E::Unavailable)
            }
            rpc::METHOD_EXTENSIONS_CLI_COMMANDS_LIST => {
                let q: rpc::ExtensionCliCommandsListParams = serde_json::from_value(request.params).map_err(|_| E::InvalidInput)?;
                if q.extension_id.as_ref().is_some_and(|v| !alcomd_extensions::valid_extension_id(v)) {return Err(E::InvalidInput);}
                let (items,fingerprint) = entries(apps, authentication, &state.capabilities, kind, q.extension_id.as_deref()).await?;
                let page=catalog(items,fingerprint,app::ToolCatalogRequest { name:None, cursor:q.cursor, limit:q.limit },&apps.tools_cursor_key)?;
                Ok(json!({"commands":page.tools,"nextCursor":page.next_cursor,"catalogFingerprint":page.catalog_fingerprint}))
            }
            rpc::METHOD_EXTENSION_MCP_TOOLS_CALL | rpc::METHOD_EXTENSIONS_CLI_COMMANDS_INVOKE => {
                let (extension, params) = if kind == ExtensionEntryKind::Cli {
                    let q: rpc::ExtensionCliCommandsInvokeParams = serde_json::from_value(request.params).map_err(|_| E::InvalidInput)?;
                    if !alcomd_extensions::valid_extension_id(&q.extension_id) {return Err(E::InvalidInput);}
                    (Some(q.extension_id),app::ToolCallRequest {name:q.name, arguments:q.arguments,catalog_fingerprint:q.catalog_fingerprint})
                } else { (None, serde_json::from_value(request.params).map_err(|_| E::InvalidInput)?) };
                let result=call(apps,access,authentication,params,kind,extension.as_deref(),&state.capabilities).await?;
                serde_json::to_value(result).map_err(|_| E::Unavailable)
            }
            _ => Err(E::InvalidInput),
        }
    }
    .await;
    match result {
        Ok(v) => success_action(id, v, None),
        Err(e) => failure(id, e),
    }
}
#[cfg(test)]
mod connection_access_tests {
    use super::*;

    #[test]
    fn package_plan_capability_does_not_change_another_connections_catalog() {
        let catalog = |capabilities: HashSet<String>| {
            builtin_entries(&capabilities)
                .expect("embedded tool definitions")
                .into_iter()
                .map(|entry| entry.descriptor.into_owned())
                .collect::<Vec<_>>()
        };
        let before = catalog(HashSet::new());
        let expanded = catalog(HashSet::from([
            rpc::CAPABILITY_MCP_PACKAGES_CATALOG_PLAN_V1.to_owned(),
        ]));
        let search = |tool: &app::ToolDescriptor| tool.name == "alcomd_search_packages";
        assert!(!before.iter().any(search));
        assert!(expanded.iter().any(search));
        let apply_description = |tools: &[app::ToolDescriptor]| {
            tools
                .iter()
                .find(|tool| tool.name == "alcomd_apply_package_changes")
                .expect("apply tool")
                .description
                .clone()
        };
        assert_ne!(apply_description(&before), apply_description(&expanded));
        assert_eq!(before, catalog(HashSet::new()));
    }

    #[test]
    fn catalog_uses_the_same_negotiated_capability_as_each_native_method() {
        for (capability, published, absent) in [
            (
                rpc::CAPABILITY_PROJECT_TEMPLATES_V1,
                "alcomd_save_project_template",
                "alcomd_edit_project_template",
            ),
            (
                rpc::CAPABILITY_TEMPLATE_EDIT_V1,
                "alcomd_edit_project_template",
                "alcomd_remove_project_template",
            ),
            (
                rpc::CAPABILITY_PROJECTS_COPY_V1,
                "alcomd_apply_project_copy",
                "alcomd_create_project",
            ),
            (
                rpc::CAPABILITY_REPOSITORIES_REGISTRY_V1,
                "alcomd_refresh_repository",
                "alcomd_inspect_repository",
            ),
        ] {
            let entries =
                builtin_entries(&HashSet::from([capability.to_owned()])).expect("tool catalog");
            assert!(
                entries
                    .iter()
                    .any(|entry| entry.descriptor.name == published)
            );
            assert!(!entries.iter().any(|entry| entry.descriptor.name == absent));
        }
    }

    #[test]
    fn connection_authorizes_every_published_builtin_tool() {
        let access = app::AccessContext::local_mcp();
        for tool in builtin_entries(
            &[
                rpc::CAPABILITY_BACKUPS_CREATE_V1,
                rpc::CAPABILITY_BACKUPS_RESTORE_V1,
                rpc::CAPABILITY_MCP_PACKAGES_CATALOG_PLAN_V1,
                rpc::CAPABILITY_PROJECTS_CREATE_V1,
                rpc::CAPABILITY_PROJECTS_REGISTRY_V1,
                rpc::CAPABILITY_REPOSITORIES_READ_V1,
                rpc::CAPABILITY_REPOSITORIES_REGISTRY_V1,
                rpc::CAPABILITY_PROJECTS_COPY_V1,
                rpc::CAPABILITY_PROJECT_INVENTORY_V1,
                rpc::CAPABILITY_PROJECT_TEMPLATES_V1,
                rpc::CAPABILITY_REPOSITORIES_REGISTRY_V1,
                rpc::CAPABILITY_TEMPLATE_EDIT_V1,
                rpc::CAPABILITY_UNITY_READ_V1,
            ]
            .into_iter()
            .map(str::to_owned)
            .collect(),
        )
        .expect("published tools")
        {
            assert!(
                app::require_tool_permissions(&access, &tool.descriptor.required_permissions)
                    .is_ok(),
                "{}",
                tool.descriptor.name
            );
        }
    }
}
