//! Associate a long-running typed batch RPC with the task created for it.
//! The command connection owns the write. An observer failure never submits it again.
use super::{
    CliError, Command, ExecutionOptions, OutputMode, ProjectCommand, RepositoryCommand,
    UnityCommand,
};
use alcomd_client::{AlcomdClient, ClientConfig, EventSubscription};
use alcomd_protocol::{self as rpc, EventNotification, Operation};
use sha2::{Digest, Sha256};
use std::io::{self, IsTerminal, Write};

pub(super) fn interactive(options: ExecutionOptions) -> bool {
    !options.quiet && options.output_mode == OutputMode::Human && io::stderr().is_terminal()
}

fn batch_request(command: &Command) -> Option<(&'static str, &str)> {
    Some(match command {
        Command::Project {
            command: ProjectCommand::RefreshAll { idempotency_key },
        } => (rpc::METHOD_PROJECTS_REFRESH_ALL, idempotency_key),
        Command::Repository {
            command: RepositoryCommand::RefreshAll { idempotency_key },
        } => (rpc::METHOD_REPOSITORIES_REFRESH_ALL, idempotency_key),
        Command::Repository {
            command:
                RepositoryCommand::PreviewListImport {
                    idempotency_key, ..
                },
        } => (
            rpc::METHOD_REPOSITORIES_LIST_IMPORT_PREVIEW,
            idempotency_key,
        ),
        Command::Repository {
            command:
                RepositoryCommand::ApplyListImport {
                    idempotency_key, ..
                },
        } => (rpc::METHOD_REPOSITORIES_LIST_IMPORT_APPLY, idempotency_key),
        Command::Unity {
            command: UnityCommand::Refresh { idempotency_key },
        } => (rpc::METHOD_UNITY_INSTALLATIONS_REFRESH, idempotency_key),
        _ => return None,
    })
}

pub(super) struct BatchObserver {
    config: ClientConfig,
    stream: EventSubscription,
    method: &'static str,
    tag: String,
    options: ExecutionOptions,
    partial_line: bool,
}

impl BatchObserver {
    pub(super) async fn subscribe(
        config: &ClientConfig,
        command: &Command,
        options: ExecutionOptions,
    ) -> Option<Self> {
        if !interactive(options) && options.output_mode != OutputMode::Ndjson {
            return None;
        }
        let (method, key) = batch_request(command)?;
        use std::fmt::Write as _;
        let mut tag = String::with_capacity(64);
        for byte in Sha256::digest(format!("{method}\n{key}")) {
            write!(&mut tag, "{byte:02x}").expect("string formatting");
        }
        let config = config.clone().without_daemon_start();
        let stream = EventSubscription::connect(config.clone(), Default::default())
            .await
            .ok()?;
        Some(Self {
            config,
            stream,
            method,
            tag,
            options,
            partial_line: false,
        })
    }

    pub(super) async fn follow(&mut self) -> Result<(), CliError> {
        let id = loop {
            let EventNotification::Batch(batch) = self.stream.next_notification().await? else {
                return Ok(());
            };
            if let Some(event) = batch.events.into_iter().find(|event| {
                event.kind == "operation.created"
                    && event.aggregate_kind == "operation"
                    && event.payload["kind"] == self.method
                    && event.payload["batchTag"] == self.tag
            }) {
                break event.aggregate_id;
            }
        };
        let mut reader = AlcomdClient::connect(self.config.clone()).await?;
        let mut emitted = None;
        loop {
            let operation = reader.operation_get(id.clone()).await?;
            render(&operation, self.options, &mut emitted)?;
            if terminal(operation.state) {
                self.partial_line = false;
                return Ok(());
            }
            self.partial_line = interactive(self.options);
            loop {
                let EventNotification::Batch(batch) = self.stream.next_notification().await? else {
                    return Ok(());
                };
                if !batch.invalidated_scopes.is_empty()
                    || batch.events.iter().any(|event| {
                        event.aggregate_kind == "operation" && event.aggregate_id == id
                    })
                {
                    break;
                }
            }
        }
    }
}

impl Drop for BatchObserver {
    fn drop(&mut self) {
        if self.partial_line {
            let _ = writeln!(io::stderr().lock());
        }
    }
}

fn terminal(state: rpc::OperationState) -> bool {
    matches!(
        state,
        rpc::OperationState::Succeeded
            | rpc::OperationState::Failed
            | rpc::OperationState::Cancelled
    )
}

pub(super) fn render(
    operation: &Operation,
    options: ExecutionOptions,
    emitted_revision: &mut Option<(u64, Option<u64>)>,
) -> Result<(), CliError> {
    let interactive = interactive(options);
    let output_mode = options.output_mode;
    let revision = (
        operation.revision,
        operation.progress.as_ref().map(|value| value.revision),
    );
    let changed = *emitted_revision != Some(revision);
    if changed && interactive {
        let label = operation
            .progress
            .as_ref()
            .map(|progress| {
                let mut label = match progress.waiting_for {
                    Some(rpc::ProgressWait::Unity) => "Waiting for Unity".to_owned(),
                    Some(rpc::ProgressWait::ResourceLock) => {
                        "Waiting for a resource lock".to_owned()
                    }
                    Some(rpc::ProgressWait::FileInventory) => {
                        "Counting files and folders".to_owned()
                    }
                    Some(rpc::ProgressWait::ExtensionBackend) => {
                        "Waiting for extension tasks".to_owned()
                    }
                    None => format!("{:?}", progress.phase),
                };
                if matches!(
                    progress.waiting_for,
                    None | Some(rpc::ProgressWait::FileInventory)
                ) && let (Some(completed), Some(unit)) = (progress.completed, progress.unit)
                    && unit != rpc::ProgressUnit::Percent
                {
                    if let Some(total) = progress.total {
                        label.push_str(&format!(" {completed}/{total} {unit:?}"));
                    } else {
                        label.push_str(&format!(" {completed} {unit:?}"));
                    }
                }
                if let Some(percent) = progress.overall_percent {
                    let filled = usize::from(percent) / 5;
                    label = format!(
                        "[{}{}] {percent:3}% {label}",
                        "#".repeat(filled),
                        "-".repeat(20 - filled)
                    );
                }
                label
            })
            .unwrap_or_default();
        let mut stderr = io::stderr().lock();
        write!(stderr, "\r{:<72}", format!("{:?} {label}", operation.state))
            .map_err(CliError::LocalIo)?;
        if terminal(operation.state) {
            writeln!(stderr).map_err(CliError::LocalIo)?;
        }
        stderr.flush().map_err(CliError::LocalIo)?;
    }
    if output_mode == OutputMode::Ndjson && changed {
        let stdout = io::stdout();
        let mut output = stdout.lock();
        writeln!(
            output,
            "{}",
            serde_json::json!({
                "type": "operation",
                "operationId": operation.operation_id,
                "operation": operation,
            })
        )
        .map_err(CliError::LocalIo)?;
        if let Some(progress) = &operation.progress {
            writeln!(
                output,
                "{}",
                serde_json::json!({
                    "type": "progress",
                    "operationId": operation.operation_id,
                    "progress": progress,
                })
            )
            .map_err(CliError::LocalIo)?;
        }
        output.flush().map_err(CliError::LocalIo)?;
    }
    *emitted_revision = Some(revision);
    Ok(())
}
