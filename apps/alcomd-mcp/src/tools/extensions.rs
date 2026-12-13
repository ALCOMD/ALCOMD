use super::environment::{confirmed, params, write_result};
use super::{Failure, builtin_definition, failure_with_profile, invalid, read, success, write};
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
    let name = request.name.as_ref();
    let schema = builtin_definition(name)?.ok_or_else(invalid)?.input_schema;
    let fields = super::tool_fields::to_core(
        Value::Object(request.arguments.unwrap_or_default()),
        &Value::Object((*schema).clone()),
    )?;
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
            declared_result(
                name,
                client.extension_plan_install(params(fields)?).await,
                write,
            ),
            "Plan extension installation.",
            true,
        ),
        "alcomd_plan_extension_install_from_source" => (
            declared_result(
                name,
                client
                    .extension_plan_install_from_source(params(fields)?)
                    .await,
                write,
            ),
            "Plan extension installation from a source.",
            true,
        ),
        "alcomd_install_extension" => (
            write_result(client.extension_install(params(fields)?).await),
            "Install extension.",
            false,
        ),
        "alcomd_update_extension" => (
            write_result(client.extension_update(params(fields)?).await),
            "Update extension.",
            false,
        ),
        "alcomd_apply_extension_install" => (
            write_result(client.extension_apply_install(params(fields)?).await),
            "Apply extension installation.",
            false,
        ),
        "alcomd_enable_extension" => (
            declared_result(
                name,
                client.extension_enable(confirmed(fields)?).await,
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
            declared_result(
                name,
                client.extension_plan_uninstall(params(fields)?).await,
                write,
            ),
            "Plan extension removal.",
            true,
        ),
        "alcomd_apply_extension_uninstall" => (
            write_result(client.extension_apply_uninstall(confirmed(fields)?).await),
            "Apply extension removal.",
            false,
        ),
        "alcomd_check_extension_update" => (
            declared_result(
                name,
                client.extension_check_update(params(fields)?).await,
                read,
            ),
            "Inspect available extension updates.",
            false,
        ),
        "alcomd_plan_extension_update" => (
            declared_result(
                name,
                client.extension_plan_update(params(fields)?).await,
                write,
            ),
            "Plan this update.",
            true,
        ),
        "alcomd_apply_extension_update" => (
            write_result(client.extension_apply_update(params(fields)?).await),
            "Apply this update.",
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
    fn update_results_project_the_frozen_review_as_snake_case() {
        let review = rpc::ExtensionUpdateReview {
            previous_version: "1.0.0".into(),
            previous_source: Some("https://example.invalid/index.json".into()),
            previous_author: "Original".into(),
            author: "Current".into(),
            previous_run_mode: rpc::ExtensionRunMode::OnDemand,
            changed_pages: vec!["inspectPackage".into()],
            changed_cli_commands: vec!["parse".into()],
            changed_mcp_tools: vec!["inspect".into()],
            changed_repositories: vec!["ProjectLibrary".into()],
            changed_templates: vec!["AvatarTemplate".into()],
        };
        let expected = json!({
            "previous_version":"1.0.0", "previous_source":"https://example.invalid/index.json",
            "previous_author":"Original", "author":"Current", "previous_run_mode":"on_demand",
            "changed_pages":["inspectPackage"], "changed_cli_commands":["parse"],
            "changed_mcp_tools":["inspect"], "changed_repositories":["ProjectLibrary"],
            "changed_templates":["AvatarTemplate"]
        });
        let request = json!({"plan":{"updateReview":review}});
        let Ok(value) = declared_result("alcomd_plan_extension_update", Ok(request), read) else {
            panic!("failed update projection")
        };
        assert_eq!(value["plan"]["update_review"], expected);
    }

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
            "runtimeState": "stopped", "runMode": "resource", "lifecycleGeneration": 1,
            "archiveDigest": "b".repeat(64), "pages": [], "mcpTools": [], "cliCommands": [],
            "resources": {"repositories": [], "templates": []},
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
