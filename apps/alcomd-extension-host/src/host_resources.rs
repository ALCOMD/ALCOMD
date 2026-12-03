use super::{HostState, types};
use serde_json::{Value, json};

mod bindings {
    wasmtime::component::bindgen!({
        path: "../../specs/extensions/wit/extension-v1",
        world: "resources-v1",
        imports: { default: async },
        exports: { default: async },
    });
}

use bindings::alcomd::extension::host_resources as wit;

pub(super) fn add_to_linker(
    linker: &mut wasmtime::component::Linker<HostState>,
) -> anyhow::Result<()> {
    wit::add_to_linker::<_, wasmtime::component::HasSelf<_>>(linker, |state| state)
        .map_err(|_| anyhow::anyhow!("resource interface link failed"))
}

fn result(value: &Value, field: &str) -> Result<(String, bool), wit::Error> {
    if let Some(error) = value.get("error") {
        return Err(match error.get("code").and_then(Value::as_str) {
            Some("invalid_argument") => wit::Error::InvalidArgument,
            Some("extension_permission_denied") => wit::Error::PermissionDenied,
            Some("extension_scope_denied") => wit::Error::ScopeDenied,
            Some("extension_instance_stale") => wit::Error::LeaseRevoked,
            Some("conflict") => wit::Error::Conflict,
            Some("extension_resource_limit") => wit::Error::ResourceLimit,
            Some("cancelled") => wit::Error::Cancelled,
            Some("unavailable") => wit::Error::Unavailable,
            _ => wit::Error::WriteOutcomeUnknown,
        });
    }
    let id = value
        .get(field)
        .and_then(Value::as_str)
        .filter(|id| id.len() == 36)
        .ok_or(wit::Error::WriteOutcomeUnknown)?;
    let replayed = value
        .get("replayed")
        .and_then(Value::as_bool)
        .ok_or(wit::Error::WriteOutcomeUnknown)?;
    Ok((id.to_owned(), replayed))
}

fn call_error(error: types::ExtensionError) -> wit::Error {
    match error.code {
        types::ErrorCode::ResourceLimit => wit::Error::ResourceLimit,
        _ => wit::Error::WriteOutcomeUnknown,
    }
}

impl wit::Host for HostState {
    async fn register_repository(
        &mut self,
        url: String,
    ) -> Result<wit::RepositoryResult, wit::Error> {
        let value = self
            .protocol
            .capability("host-resources.register-repository", json!({ "url": url }))
            .map_err(call_error)?;
        let (repository_id, replayed) = result(&value, "repositoryId")?;
        Ok(wit::RepositoryResult {
            repository_id,
            replayed,
        })
    }

    async fn save_template(&mut self, archive: String) -> Result<wit::TemplateResult, wit::Error> {
        let value = self
            .protocol
            .capability(
                "host-resources.save-template",
                json!({ "archive": archive }),
            )
            .map_err(call_error)?;
        let (operation_id, replayed) = result(&value, "operationId")?;
        Ok(wit::TemplateResult {
            operation_id,
            replayed,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordinary_resource_write_results_are_bounded_and_keep_authorization_failures() {
        let id = "00000000-0000-4000-8000-000000000001";
        assert_eq!(
            result(
                &json!({"operationId": id, "replayed": false}),
                "operationId"
            )
            .expect("valid result"),
            (id.to_owned(), false)
        );
        assert!(matches!(
            result(
                &json!({"error": {"code": "extension_permission_denied"}}),
                "repositoryId"
            ),
            Err(wit::Error::PermissionDenied)
        ));
        assert!(matches!(
            result(&json!({"repositoryId": "incomplete"}), "repositoryId"),
            Err(wit::Error::WriteOutcomeUnknown)
        ));
    }
}
