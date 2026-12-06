use super::environment::{confirmed, params, result, write_result};
use super::{
    Failure, builtin_definition, failure_with_profile, invalid, ipc_fields, read, success,
};
use alcomd_client::{AlcomdClient, ClientError};
use alcomd_protocol as rpc;
use rmcp::{
    ErrorData,
    model::{CallToolRequestParams, CallToolResult},
};
use serde_json::Value;

fn source_result(
    response: Result<rpc::ExtensionSourcePreview, ClientError>,
) -> Result<Value, Failure> {
    let value = serde_json::to_value(response.map_err(read)?).map_err(|_| Failure::InvalidCore)?;
    let schema = builtin_definition("alcomd_inspect_extension_source")
        .map_err(|_| Failure::InvalidCore)?
        .and_then(|tool| tool.output_schema)
        .ok_or(Failure::InvalidCore)?;
    super::tool_fields::from_core(value, &Value::Object((*schema).clone()))
        .map_err(|_| Failure::InvalidCore)
}

pub(super) async fn execute(
    client: &mut AlcomdClient,
    request: CallToolRequestParams,
) -> Result<CallToolResult, ErrorData> {
    if request.input_responses.is_some() || request.request_state.is_some() {
        return Err(invalid());
    }
    let fields = ipc_fields(Value::Object(request.arguments.unwrap_or_default()))?;
    let (response, summary, plan) = match request.name.as_ref() {
        "alcomd_list_extensions" => (
            result(client.extensions_list(params(fields)?).await),
            "List installed extensions.",
            false,
        ),
        "alcomd_get_extension" => (
            result(
                client
                    .extension_get(params::<rpc::ExtensionIdParams>(fields)?.extension_id)
                    .await,
            ),
            "Get extension details.",
            false,
        ),
        "alcomd_list_extension_permissions" => (
            result(client.extension_permissions_list(params(fields)?).await),
            "List extension permissions.",
            false,
        ),
        "alcomd_inspect_extension_source" => (
            source_result(client.extension_inspect_source(params(fields)?).await),
            "Inspect an extension source.",
            false,
        ),
        "alcomd_plan_extension_install" => (
            result(client.extension_plan_install(params(fields)?).await),
            "Plan extension installation.",
            true,
        ),
        "alcomd_plan_extension_install_from_source" => (
            result(
                client
                    .extension_plan_install_from_source(params(fields)?)
                    .await,
            ),
            "Plan extension installation from a source.",
            true,
        ),
        "alcomd_apply_extension_install" => (
            write_result(client.extension_apply_install(confirmed(fields)?).await),
            "Apply extension installation.",
            false,
        ),
        "alcomd_enable_extension" => (
            write_result(
                client
                    .extension_enable_with_consent(confirmed(fields)?)
                    .await,
            ),
            "Enable an extension.",
            false,
        ),
        "alcomd_disable_extension" => (
            write_result(client.extension_disable(confirmed(fields)?).await),
            "Disable an extension.",
            false,
        ),
        "alcomd_plan_extension_uninstall" => (
            result(client.extension_plan_uninstall(params(fields)?).await),
            "Plan extension removal.",
            true,
        ),
        "alcomd_apply_extension_uninstall" => (
            write_result(client.extension_apply_uninstall(confirmed(fields)?).await),
            "Apply extension removal.",
            false,
        ),
        "alcomd_grant_extension_permission" => (
            write_result(client.extension_set_grant(confirmed(fields)?).await),
            "Grant an extension permission.",
            false,
        ),
        "alcomd_revoke_extension_permission" => (
            write_result(client.extension_revoke_grant(confirmed(fields)?).await),
            "Revoke an extension permission.",
            false,
        ),
        _ => return Err(invalid()),
    };
    Ok(match response {
        Ok(value) => success(value, summary.into(), plan),
        Err(error) => failure_with_profile(error, Some("extension")),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn source_result_preserves_locale_keys_and_projects_declared_fields() {
        let preview = serde_json::from_value(json!({
            "url": "https://example.invalid/index.json",
            "extensionId": "dev.example.extension",
            "sourceFingerprint": "a".repeat(64),
            "versions": [{
                "version": "1.0.0", "apiMajor": 1, "displayName": "Example",
                "localizations": {"zh-Hant-TW": {"displayName": "Example Plus", "description": "範例擴充功能。"}}
            }]
        })).expect("source preview");
        let output = match source_result(Ok(preview)) {
            Ok(value) => value,
            Err(_) => panic!("source projection failed"),
        };
        assert_eq!(
            output["versions"][0],
            json!({
                "version": "1.0.0", "api_major": 1, "display_name": "Example",
                "localizations": {"zh-Hant-TW": {"display_name": "Example Plus", "description": "範例擴充功能。"}}
            })
        );
        assert!(output.get("display_name").is_none());
    }
}
