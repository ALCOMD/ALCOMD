use super::{Failure, failure, failure_with_profile, invalid, read, success, write};
use alcomd_client::AlcomdClient;
use alcomd_protocol as rpc;
use rmcp::{
    ErrorData,
    model::{CallToolRequestParams, CallToolResult},
};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::Value;
use std::sync::LazyLock;

pub(super) const CONTRACT: &str = include_str!("../../../../specs/mcp/operations-v1.schema.json");
static TOOLS: LazyLock<Value> =
    LazyLock::new(|| serde_json::from_str(CONTRACT).expect("checked business tool contract"));

pub(super) fn recognized(name: &str) -> bool {
    name == "alcomd_update_settings" || rpc::mcp_operation_tool_capability(name).is_some()
}

fn parse<T: DeserializeOwned>(fields: Value) -> Result<T, ErrorData> {
    serde_json::from_value(fields).map_err(|_| invalid())
}

fn data<T: Serialize>(
    value: Result<T, alcomd_client::ClientError>,
    writing: bool,
) -> Result<Value, Failure> {
    serde_json::to_value(value.map_err(if writing { write } else { read })?)
        .map_err(|_| Failure::InvalidCore)
}

fn arguments_to_core(
    entry: &Value,
    mut arguments: serde_json::Map<String, Value>,
) -> Result<Value, ErrorData> {
    let schema = &entry["inputSchema"];
    if entry["effect"] == "apply"
        && schema["properties"]["confirm"].get("const") == Some(&Value::Bool(true))
        && arguments.remove("confirm") != Some(Value::Bool(true))
    {
        return Err(invalid());
    }
    super::tool_fields::to_core(Value::Object(arguments), schema)
}

fn operation_failure(name: &str, error: Failure) -> CallToolResult {
    let profile = match name {
        "alcomd_inspect_repository_import"
        | "alcomd_preview_repository_import"
        | "alcomd_list_repository_import_packages"
        | "alcomd_apply_repository_import"
        | "alcomd_cancel_repository_import"
        | "alcomd_preview_repository_export"
        | "alcomd_export_repository_file" => Some("repositoryList"),
        _ => None,
    };
    failure_with_profile(error, profile)
}

pub(super) async fn execute(
    client: &mut AlcomdClient,
    request: CallToolRequestParams,
    events_config: Option<&alcomd_client::ClientConfig>,
) -> Result<CallToolResult, ErrorData> {
    if request.input_responses.is_some() || request.request_state.is_some() {
        return Err(invalid());
    }
    let entry = TOOLS["x-alcomd-tools"]
        .as_array()
        .and_then(|tools| tools.iter().find(|t| t["name"] == request.name.as_ref()))
        .ok_or_else(invalid)?;
    let writing = entry["effect"] == "apply";
    let fields = arguments_to_core(entry, request.arguments.unwrap_or_default())?;
    let result = match request.name.as_ref() {
        "alcomd_subscribe_events" => {
            let params = parse(fields)?;
            let config = events_config
                .ok_or_else(super::super::unsupported_method)?
                .clone();
            match alcomd_client::EventSubscription::connect(config, params).await {
                Err(error) => Err(read(error)),
                Ok(mut stream) => {
                    let mut observation = serde_json::json!({"ready":stream.ready()});
                    if !stream.ready().resync_required {
                        match tokio::time::timeout(
                            std::time::Duration::from_secs(10),
                            stream.next_notification(),
                        )
                        .await
                        {
                            Ok(Ok(notification)) => {
                                observation["notification"] =
                                    serde_json::to_value(notification).map_err(|_| invalid())?
                            }
                            Ok(Err(error)) => return Ok(failure(read(error))),
                            Err(_) => {}
                        }
                    }
                    Ok(observation)
                }
            }
        }
        "alcomd_list_events" => {
            let p: rpc::EventsListParams = parse(fields)?;
            data(client.events_list(p.after_sequence, p.limit).await, writing)
        }
        "alcomd_read_logs" => data(client.logs_read(parse(fields)?).await, writing),
        "alcomd_check_state" => {
            let p: rpc::StateCheckParams = parse(fields)?;
            data(client.state_check(p.idempotency_key).await, writing)
        }
        "alcomd_update_settings" => data(client.settings_update(parse(fields)?).await, writing),
        "alcomd_list_repositories" => {
            let p: rpc::RegistryListParams = parse(fields)?;
            data(client.repositories_list(p.cursor, p.limit).await, writing)
        }
        "alcomd_inspect_repository" => {
            let p: rpc::RepositoryInspectParams = parse(fields)?;
            data(
                client
                    .repository_inspect_with_credentials(p.source, p.credentials)
                    .await,
                writing,
            )
        }
        "alcomd_register_repository" => {
            let p: rpc::RepositoryRegisterParams = parse(fields)?;
            data(
                client
                    .repository_register(p.preview_id, p.idempotency_key)
                    .await,
                writing,
            )
        }
        "alcomd_refresh_repository" => {
            let p: rpc::RepositoryMutationParams = parse(fields)?;
            data(
                client
                    .repository_refresh(p.repository_id, p.expected_revision, p.idempotency_key)
                    .await,
                writing,
            )
        }
        "alcomd_unregister_repository" => {
            let p: rpc::RepositoryMutationParams = parse(fields)?;
            data(
                client
                    .repository_unregister(p.repository_id, p.expected_revision, p.idempotency_key)
                    .await,
                writing,
            )
        }
        "alcomd_get_repository" => {
            let p: rpc::RepositoryIdParams = parse(fields)?;
            data(client.repository_get(p.repository_id).await, writing)
        }
        "alcomd_list_repository_packages" => {
            let p: rpc::RepositoryPackagesParams = parse(fields)?;
            data(
                client
                    .repository_list_packages(p.repository_id, p.cursor, p.limit)
                    .await,
                writing,
            )
        }
        "alcomd_move_repository" => data(client.repository_move(parse(fields)?).await, writing),
        "alcomd_set_repository_display_name" => data(
            client.repository_set_display_name(parse(fields)?).await,
            writing,
        ),
        "alcomd_refresh_all_repositories" => data(
            client.repositories_refresh_all(parse(fields)?).await,
            writing,
        ),
        "alcomd_set_repository_credentials" => data(
            client.repository_set_credentials(parse(fields)?).await,
            writing,
        ),
        "alcomd_inspect_repository_import" => {
            let p: rpc::RepositoryListInspectParams = parse(fields)?;
            data(client.repository_list_import_inspect(p.path).await, writing)
        }
        "alcomd_preview_repository_import" => data(
            client.repository_list_import_preview(parse(fields)?).await,
            true,
        ),
        "alcomd_list_repository_import_packages" => data(
            client
                .repository_list_import_list_packages(parse(fields)?)
                .await,
            false,
        ),
        "alcomd_apply_repository_import" => data(
            client.repository_list_import_apply(parse(fields)?).await,
            writing,
        ),
        "alcomd_cancel_repository_import" => data(
            client.repository_list_import_cancel(parse(fields)?).await,
            writing,
        ),
        "alcomd_preview_repository_export" => {
            let p: rpc::RepositoryListPreviewParams = parse(fields)?;
            data(
                client
                    .repository_configuration_preview_export(p.include_intrinsic)
                    .await,
                writing,
            )
        }
        "alcomd_export_repository_file" => data(
            client
                .repository_configuration_export_file(parse(fields)?)
                .await,
            writing,
        ),
        "alcomd_get_unity_installation" => {
            let p: rpc::UnityInstallationIdParams = parse(fields)?;
            data(
                client.unity_installation_get(p.installation_id).await,
                writing,
            )
        }
        "alcomd_refresh_unity_installations" => {
            let p: rpc::UnityInstallationRefreshParams = parse(fields)?;
            data(
                client.unity_installations_refresh(p.idempotency_key).await,
                writing,
            )
        }
        "alcomd_register_unity_installation" => data(
            client.unity_installation_register(parse(fields)?).await,
            writing,
        ),
        "alcomd_remove_unity_installation" => data(
            client.unity_installation_remove(parse(fields)?).await,
            writing,
        ),
        "alcomd_get_unity_launch_options" => data(
            client.unity_get_launch_options(parse(fields)?).await,
            writing,
        ),
        "alcomd_get_unity_writer_state" => {
            let p: rpc::UnityProjectIdParams = parse(fields)?;
            data(client.unity_get_writer_state(p.project_id).await, writing)
        }
        "alcomd_launch_unity" => data(client.unity_launch(parse(fields)?).await, writing),
        "alcomd_open_unity_hub" => data(client.unity_hub_open(parse(fields)?).await, writing),
        "alcomd_set_project_launch_config" => data(
            client.unity_project_launch_config_set(parse(fields)?).await,
            writing,
        ),
        "alcomd_clear_project_launch_config" => data(
            client
                .unity_project_launch_config_clear(parse(fields)?)
                .await,
            writing,
        ),
        _ => return Err(invalid()),
    };
    Ok(match result {
        Ok(value) => {
            let output = super::tool_fields::from_core(value, &entry["outputSchema"])?;
            success(
                output,
                entry["title"].as_str().unwrap_or_default().into(),
                false,
            )
        }
        Err(error) => operation_failure(request.name.as_ref(), error),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use alcomd_client::ClientError;
    use serde_json::json;

    #[test]
    fn repository_export_confirmation_is_forwarded_and_other_applies_are_gated() {
        let tools = TOOLS["x-alcomd-tools"]
            .as_array()
            .expect("operations catalogue");
        let export = tools
            .iter()
            .find(|tool| tool["name"] == "alcomd_export_repository_file")
            .expect("export tool");
        assert_eq!(
            export["inputSchema"]["properties"]["confirm"]["type"],
            "boolean"
        );
        let fields = arguments_to_core(
            export,
            serde_json::from_value(json!({
                "confirm":false,
                "destination_file":"export.alcomdrepositories",
                "expected_fingerprint":"fingerprint",
                "idempotency_key":"export-key"
            }))
            .expect("export args"),
        )
        .expect("forward an explicit negative confirmation");
        let parsed: rpc::RepositoryListExportParams = parse(fields).expect("Core export params");
        assert!(!parsed.confirm);

        let apply = tools
            .iter()
            .find(|tool| tool["name"] == "alcomd_apply_repository_import")
            .expect("import apply tool");
        for unconfirmed in [json!({}), json!({"confirm":false})] {
            assert!(
                arguments_to_core(apply, serde_json::from_value(unconfirmed).expect("args"))
                    .is_err()
            );
        }
        let fields = arguments_to_core(
            apply,
            serde_json::from_value(
                json!({"confirm":true,"preview_id":"preview","idempotency_key":"apply-key"}),
            )
            .expect("apply args"),
        )
        .expect("validated confirmation");
        assert_eq!(
            fields,
            json!({"previewId":"preview","idempotencyKey":"apply-key"})
        );
    }

    #[test]
    fn repository_tools_preserve_the_core_errors() {
        for (tool, code, writing) in [
            (
                "alcomd_list_repository_import_packages",
                "repository_list_preview_expired",
                false,
            ),
            (
                "alcomd_preview_repository_import",
                "repository_list_changed",
                true,
            ),
            (
                "alcomd_export_repository_file",
                "confirmation_required",
                true,
            ),
            (
                "alcomd_export_repository_file",
                "repository_list_target_exists",
                true,
            ),
            (
                "alcomd_export_repository_file",
                "repository_list_target_invalid",
                true,
            ),
        ] {
            let result = operation_failure(
                tool,
                Failure::Remote(
                    ClientError::Remote(rpc::RpcError {
                        code: code.into(),
                        message: "Repository list request could not be completed".into(),
                        diagnostic_id: None,
                        data: None,
                    }),
                    writing,
                ),
            );
            assert_eq!(result.is_error, Some(true));
            assert_eq!(
                result.structured_content.expect("tool error")["error"]["code"],
                code
            );
        }
    }
}
