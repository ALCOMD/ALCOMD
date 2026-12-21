//! Manual imports keep the caller's identity for every existing business operation.
use super::{
    AccessContext, Applications, ConnectionState, DispatchAction, application_error, error_action,
    invalid, success_action,
};
use alcomd_application::ImportScope;
use alcomd_protocol as rpc;
use alcomd_sources::StepError;
use serde_json::Value;
use std::path::{Path, PathBuf};

pub(super) struct Imports {
    staging: PathBuf,
    writer: tokio::sync::Mutex<()>,
}
impl Imports {
    pub(super) fn new(staging: PathBuf) -> Self {
        Self {
            staging,
            writer: tokio::sync::Mutex::new(()),
        }
    }
}

struct Target<'a> {
    state: &'a ConnectionState,
    apps: &'a Applications,
    access: &'a AccessContext,
    extension: Option<&'a alcomd_application::ExtensionLogContext>,
}
impl alcomd_sources::Target for Target<'_> {
    fn supports_capability(&self, name: &str) -> bool {
        self.state.capabilities.contains(name)
    }
    fn staging_root(&self) -> &Path {
        &self.apps.imports.staging
    }
    fn execute(
        &self,
        method: &'static str,
        params: Value,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<Value, StepError>> + Send + '_>>
    {
        Box::pin(async move {
            let request = rpc::RequestEnvelope {
                id: "import".into(),
                method: method.into(),
                params,
            };
            request.validate().map_err(|_| StepError::InvalidResponse)?;
            let payload = serde_json::to_vec(&request).map_err(|_| StepError::InvalidResponse)?;
            let mut reply = Box::pin(super::dispatch_business(
                request,
                self.state,
                self.apps,
                self.access,
                &payload,
                self.extension,
            ))
            .await
            .response;
            if let Some(value) = reply.get_mut("result") {
                return Ok(value.take());
            }
            Err(StepError::Remote(
                serde_json::from_value(reply["error"].take())
                    .map_err(|_| StepError::InvalidResponse)?,
            ))
        })
    }
}

fn scope(category: rpc::ImportCategory) -> ImportScope {
    use rpc::ImportCategory::*;
    match category {
        Projects => ImportScope::Projects,
        Resources => ImportScope::Resources,
        Settings | Theme => ImportScope::Preferences,
        Templates => ImportScope::Templates,
    }
}

pub(super) async fn dispatch(
    request: rpc::RequestEnvelope,
    state: &ConnectionState,
    apps: &Applications,
    access: &AccessContext,
    extension: Option<&alcomd_application::ExtensionLogContext>,
) -> DispatchAction {
    let id = request.id;
    if request.method == rpc::METHOD_IMPORT_PREVIEW {
        let Ok(params) = serde_json::from_value::<rpc::ImportPreviewParams>(request.params) else {
            return invalid(id);
        };
        if let Err(e) = scope(params.category).authorize(access, false) {
            return application_error(id, e);
        }
        return match tokio::task::spawn_blocking(move || alcomd_sources::preview(params)).await {
            Ok(Ok(result)) => success_action(id, result, None),
            Ok(Err(_)) => invalid(id),
            Err(_) => error_action(
                Some(id),
                rpc::RpcError::internal(alcomd_application::OperationId::new().to_string()),
                false,
            ),
        };
    }
    let Ok(params) = serde_json::from_value::<rpc::ImportApplyParams>(request.params) else {
        return invalid(id);
    };
    if params.plan_digest.len() != 64
        || !params
            .plan_digest
            .bytes()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
    {
        return invalid(id);
    }
    if let Err(e) = scope(params.category).authorize(access, true) {
        return application_error(id, e);
    }
    let _writer = apps.imports.writer.lock().await;
    let target = Target {
        state,
        apps,
        access,
        extension,
    };
    let task: std::pin::Pin<Box<dyn std::future::Future<Output = _> + Send + '_>> =
        Box::pin(alcomd_sources::apply(&target, params));
    match task.await {
        Ok(result) => success_action(id, result, None),
        Err(e) => match e.downcast::<StepError>() {
            Ok(StepError::Remote(error)) => error_action(Some(id), error, false),
            Ok(StepError::InvalidResponse) => error_action(
                Some(id),
                rpc::RpcError::internal(alcomd_application::OperationId::new().to_string()),
                false,
            ),
            Err(_) => invalid(id),
        },
    }
}
