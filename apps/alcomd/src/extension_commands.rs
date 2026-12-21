#[path = "extension_management.rs"]
mod management;

use crate::{CliError, ExecutionOptions};
use alcomd_client::AlcomdClient;
use alcomd_protocol::{ExtensionCliCommandsInvokeParams, ExtensionCliCommandsListParams};
use clap::Subcommand;
use serde_json::{Value, json};

#[derive(Debug, Subcommand)]
pub(super) enum Command {
    #[command(flatten)]
    Management(management::Command),
    /// Read a page of enabled extensions' CLI commands.
    Commands {
        #[arg(long)]
        extension_id: Option<String>,
        #[arg(long)]
        cursor: Option<String>,
        #[arg(long)]
        limit: Option<u32>,
    },
    /// Run one named command using its installed native backend.
    Run {
        extension_id: String,
        command: String,
        #[arg(long)]
        arguments: Option<String>,
        #[arg(long)]
        idempotency_key: Option<String>,
        /// Snapshot returned by extension commands --extension-id ID.
        #[arg(long)]
        catalog_fingerprint: Option<String>,
    },
}
impl Command {
    pub(super) fn supports_preview(&self) -> bool {
        match self {
            Self::Management(command) => command.supports_preview(),
            Self::Run { .. } | Self::Commands { .. } => false,
        }
    }

    pub(super) fn name(&self) -> &'static str {
        match self {
            Self::Management(command) => command.name(),
            Self::Commands { .. } => "extension commands",
            Self::Run { .. } => "extension run",
        }
    }
}

pub(super) async fn execute(
    client: &mut AlcomdClient,
    command: Command,
    options: ExecutionOptions,
) -> Result<Value, CliError> {
    let result = match command {
        Command::Management(command) => return management::execute(client, command, options).await,
        Command::Commands {
            extension_id,
            cursor,
            limit,
        } => serde_json::to_value(
            client
                .extension_cli_commands_list(ExtensionCliCommandsListParams {
                    extension_id,
                    cursor,
                    limit,
                })
                .await?,
        ),
        Command::Run {
            extension_id,
            command,
            arguments,
            idempotency_key,
            catalog_fingerprint,
        } => {
            let mut fields = match arguments {
                None => serde_json::Map::new(),
                Some(input) => serde_json::from_str(&input)
                    .map_err(|_| CliError::Usage("--arguments must be a JSON object"))?,
            };
            if fields.contains_key("idempotency_key") || fields.contains_key("catalog_fingerprint")
            {
                return Err(CliError::Usage(
                    "pass --idempotency-key and --catalog-fingerprint separately from command arguments",
                ));
            }
            if let Some(key) = idempotency_key {
                fields.insert("idempotency_key".into(), json!(key));
            }
            let fingerprint = match catalog_fingerprint {
                Some(value) => value,
                None => {
                    client
                        .extension_cli_commands_list(ExtensionCliCommandsListParams {
                            extension_id: Some(extension_id.clone()),
                            cursor: None,
                            limit: Some(1),
                        })
                        .await?
                        .catalog_fingerprint
                }
            };
            let response = client
                .extension_cli_commands_invoke(ExtensionCliCommandsInvokeParams {
                    extension_id,
                    name: command,
                    arguments: Value::Object(fields),
                    catalog_fingerprint: Some(fingerprint),
                })
                .await?;
            if let Some(code) = response.error {
                return Err(CliError::ExtensionCommandFailed {
                    code,
                    execution_id: response.execution_id,
                    operation_ids: response.operation_ids,
                    replayed: response.replayed,
                });
            }
            serde_json::to_value(response)
        }
    };
    result.map_err(|_| CliError::Client(alcomd_client::ClientError::InvalidResponse))
}
