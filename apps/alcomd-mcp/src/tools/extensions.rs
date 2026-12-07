use super::environment::{confirmed, params, result, write_result};
use super::{
    Failure, builtin_definition, failure_with_profile, invalid, ipc_fields, read, success, write,
};
use alcomd_client::{AlcomdClient, ClientError};
use alcomd_protocol as rpc;
use rmcp::{
    ErrorData,
    model::{CallToolRequestParams, CallToolResult},
};
use serde::Serialize;
use serde_json::Value;

fn declared_result<T: Serialize>(
    name: &str,
    response: Result<T, ClientError>,
    failure: fn(ClientError) -> Failure,
) -> Result<Value, Failure> {
    let value =
        serde_json::to_value(response.map_err(failure)?).map_err(|_| Failure::InvalidCore)?;
    let schema = builtin_definition(name)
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
    let name = request.name.as_ref();
    let (response, summary, plan) = match name {
        "alcomd_list_extensions" => (
            declared_result(name, client.extensions_list(params(fields)?).await, read),
            "List installed extensions.",
            false,
        ),
        "alcomd_get_extension" => (
            declared_result(
                name,
                client
                    .extension_get(params::<rpc::ExtensionIdParams>(fields)?.extension_id)
                    .await,
                read,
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
            declared_result(
                name,
                client.extension_inspect_source(params(fields)?).await,
                read,
            ),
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
            declared_result(
                name,
                client
                    .extension_enable_with_consent(confirmed(fields)?)
                    .await,
                write,
            ),
            "Enable an extension.",
            false,
        ),
        "alcomd_disable_extension" => (
            declared_result(
                name,
                client.extension_disable(confirmed(fields)?).await,
                write,
            ),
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
        let preview: rpc::ExtensionSourcePreview = serde_json::from_value(json!({
            "url": "https://example.invalid/index.json",
            "extensionId": "dev.example.extension",
            "sourceFingerprint": "a".repeat(64),
            "versions": [{
                "version": "1.0.0", "apiMajor": 1, "displayName": "Example",
                "localizations": {"zh-Hant-TW": {"displayName": "Example Plus", "description": "範例擴充功能。"}}
            }]
        })).expect("source preview");
        let output = match declared_result("alcomd_inspect_extension_source", Ok(preview), read) {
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

    #[test]
    fn installed_extension_results_preserve_the_same_localization_fields() {
        let record = json!({
            "extensionId": "dev.example.extension",
            "version": "1.0.0", "apiMajor": 1, "displayName": "Example",
            "description": "Extension details.", "packageDigest": "a".repeat(64),
            "desiredState": "installed_disabled", "quarantineState": "clear",
            "runtimeState": "stopped", "grantRevision": 1, "lifecycleGeneration": 1,
            "revision": 1,
            "localizations": {
                "zh-Hant-TW": {"displayName": "範例", "description": "範例擴充功能。"},
                "en-US": {"description": "American English."}
            }
        });
        let expected = json!({
            "zh-Hant-TW": {"display_name": "範例", "description": "範例擴充功能。"},
            "en-US": {"description": "American English."}
        });
        let page: rpc::ExtensionsListResult = serde_json::from_value(json!({
            "extensions": [record.clone()], "nextCursor": "m6e1:1234"
        }))
        .expect("native extension list");
        let Ok(list) = declared_result("alcomd_list_extensions", Ok(page), read) else {
            panic!("extension list MCP projection");
        };
        assert_eq!(list["next_cursor"], "m6e1:1234");
        assert_eq!(list["extensions"][0]["display_name"], "Example");
        assert_eq!(list["extensions"][0]["localizations"], expected);

        let result: rpc::ExtensionResult =
            serde_json::from_value(json!({"extension": record})).expect("native extension result");
        for (name, map_error) in [
            ("alcomd_get_extension", read as fn(ClientError) -> Failure),
            ("alcomd_enable_extension", write),
            ("alcomd_disable_extension", write),
        ] {
            let Ok(output) = declared_result(name, Ok(result.clone()), map_error) else {
                panic!("{name} MCP projection");
            };
            assert_eq!(output["extension"]["display_name"], "Example");
            assert_eq!(output["extension"]["description"], "Extension details.");
            assert_eq!(output["extension"]["localizations"], expected);
        }
    }
}
