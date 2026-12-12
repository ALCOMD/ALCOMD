use crate::{CliError, ExecutionOptions, OutputMode, confirm_high_impact, confirm_reviewed_plan};
use alcomd_client::AlcomdClient;
use alcomd_protocol as rpc;
use clap::{Args, Subcommand, ValueEnum};
use serde::Serialize;
use serde_json::Value;
use std::io::{self, Write};

#[derive(Debug, Args)]
pub(crate) struct Page {
    #[arg(long)]
    cursor: Option<String>,
    #[arg(long)]
    limit: Option<u32>,
}

#[derive(Debug, Args)]
pub(crate) struct Lifecycle {
    extension_id: String,
    #[arg(long)]
    expected_revision: u64,
    #[arg(long)]
    idempotency_key: String,
}

#[derive(Debug, Args)]
pub(crate) struct Apply {
    plan_id: String,
    #[arg(long)]
    idempotency_key: String,
}

impl From<Apply> for rpc::ExtensionInstallApplyParams {
    fn from(value: Apply) -> Self {
        Self {
            plan_id: value.plan_id,
            idempotency_key: value.idempotency_key,
        }
    }
}

#[derive(Clone, Copy, Debug, ValueEnum)]
pub(crate) enum DataDisposition {
    RetainData,
    DeleteData,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
pub(crate) enum DataChoice {
    Reuse,
    Fresh,
}

impl From<DataChoice> for rpc::ExtensionDataChoice {
    fn from(choice: DataChoice) -> Self {
        match choice {
            DataChoice::Reuse => Self::Reuse,
            DataChoice::Fresh => Self::Fresh,
        }
    }
}

#[derive(Debug, Args)]
pub(crate) struct PackageInput {
    /// Local .alcomdextension file. For a remote package use --url and --version.
    #[arg(conflicts_with = "url", required_unless_present = "url")]
    package_path: Option<String>,
    #[arg(long, requires = "version")]
    url: Option<String>,
    #[arg(long, requires = "url")]
    version: Option<String>,
    #[arg(long, requires = "url")]
    expected_source_fingerprint: Option<String>,
    #[arg(long, value_enum)]
    data_choice: Option<DataChoice>,
    /// Supply a stable key to recover a receipt after an interrupted invocation.
    #[arg(long)]
    idempotency_key: Option<String>,
}

fn submission_key(key: Option<String>) -> String {
    key.unwrap_or_else(|| {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default();
        format!("cli-{}-{}", std::process::id(), now.as_nanos())
    })
}

#[derive(Debug, Subcommand)]
pub(crate) enum Command {
    /// Install a package directly, optionally enabling it immediately.
    Install {
        #[command(flatten)]
        input: PackageInput,
        #[arg(long)]
        enable: bool,
    },
    /// Replace an installed extension directly, preserving its enabled state.
    Update {
        extension_id: String,
        #[command(flatten)]
        input: PackageInput,
        #[arg(long)]
        expected_revision: Option<u64>,
    },
    /// List installed extensions. Continue with the cursor from the previous page.
    List(Page),
    /// Read the installed identity, lifecycle status and declared entries.
    Get { extension_id: String },
    /// Inspect an extension source and obtain its version list and fingerprint.
    InspectSource { url: String },
    /// Plan a local installation from a package. Defaults to disabled.
    PlanInstall {
        package_path: String,
        #[arg(long, default_value_t = 0)]
        expected_revision: u64,
        #[arg(long)]
        enable: bool,
        #[arg(long, value_enum)]
        data_choice: Option<DataChoice>,
    },
    /// Request review of a selected source version against its inspected fingerprint.
    PlanInstallFromSource {
        url: String,
        version: String,
        #[arg(long)]
        expected_source_fingerprint: String,
        #[arg(long)]
        enable: bool,
        #[arg(long, value_enum)]
        data_choice: Option<DataChoice>,
    },
    /// Submit an installation with its plan ID and key.
    ApplyInstall(Apply),
    /// Inspect updates from the current installation source.
    CheckUpdate { extension_id: String },
    /// Review the replacement package or a specific version at a remote source.
    PlanUpdate {
        extension_id: String,
        #[arg(long)]
        expected_revision: u64,
        #[arg(long, conflicts_with = "url", required_unless_present = "url")]
        package_path: Option<String>,
        #[arg(long, requires_all = ["version", "expected_source_fingerprint"])]
        url: Option<String>,
        #[arg(long, requires = "url")]
        version: Option<String>,
        #[arg(long, requires = "url")]
        expected_source_fingerprint: Option<String>,
        #[arg(long, value_enum)]
        data_choice: Option<DataChoice>,
    },
    /// Submit a planned update. Retry with the original request and key.
    ApplyUpdate(Apply),
    /// Enable the installed package. Use --recover to retry a quarantined backend.
    Enable {
        #[command(flatten)]
        target: Lifecycle,
        #[arg(long)]
        recover: bool,
    },
    /// Disable the installed package at the reviewed revision.
    Disable(Lifecycle),
    /// Review removal. Extension-owned data is retained by default.
    PlanUninstall {
        extension_id: String,
        #[arg(long)]
        expected_revision: u64,
        #[arg(long, value_enum, default_value = "retain-data")]
        data_disposition: DataDisposition,
    },
    /// Apply the original reviewed removal plan.
    ApplyUninstall {
        plan_id: String,
        #[arg(long)]
        idempotency_key: String,
    },
}

impl Command {
    pub(super) fn name(&self) -> &'static str {
        match self {
            Self::Install { .. } => "extension install",
            Self::Update { .. } => "extension update",
            Self::List(_) => "extension list",
            Self::Get { .. } => "extension get",
            Self::InspectSource { .. } => "extension inspect-source",
            Self::PlanInstall { .. } => "extension plan-install",
            Self::PlanInstallFromSource { .. } => "extension plan-install-from-source",
            Self::ApplyInstall(_) => "extension apply-install",
            Self::CheckUpdate { .. } => "extension check-update",
            Self::PlanUpdate { .. } => "extension plan-update",
            Self::ApplyUpdate(_) => "extension apply-update",
            Self::Enable { .. } => "extension enable",
            Self::Disable(_) => "extension disable",
            Self::PlanUninstall { .. } => "extension plan-uninstall",
            Self::ApplyUninstall { .. } => "extension apply-uninstall",
        }
    }
    pub(super) fn supports_preview(&self) -> bool {
        matches!(
            self,
            Self::PlanInstall { .. }
                | Self::PlanInstallFromSource { .. }
                | Self::PlanUpdate { .. }
                | Self::PlanUninstall { .. }
        )
    }
}

fn output<T: Serialize>(value: T) -> Result<Value, CliError> {
    serde_json::to_value(value)
        .map_err(|_| CliError::Client(alcomd_client::ClientError::InvalidResponse))
}

fn write_update_review(mut out: impl Write, plan: &rpc::ExtensionPlan) -> io::Result<()> {
    let Some(change) = &plan.update_review else {
        return Ok(());
    };
    let mode = |value| match value {
        rpc::ExtensionRunMode::Resource => "resource only",
        rpc::ExtensionRunMode::OnDemand => "on demand",
        rpc::ExtensionRunMode::FollowCore => "follow_core",
        rpc::ExtensionRunMode::FollowGui => "follow_gui",
        rpc::ExtensionRunMode::FollowCli => "follow_cli",
        rpc::ExtensionRunMode::FollowMcp => "follow_mcp",
    };
    let source = plan.installation_source.as_ref().map(|s| s.url.as_str());
    // Quote every author-controlled string, including control characters.
    writeln!(
        out,
        "Update review for {:?} (installed -> proposed)",
        plan.extension_id
    )?;
    for (label, before, after) in [
        (
            "Version",
            change.previous_version.as_str(),
            plan.version.as_str(),
        ),
        (
            "Author",
            change.previous_author.as_str(),
            change.author.as_str(),
        ),
        (
            "Source",
            change.previous_source.as_deref().unwrap_or("local file"),
            source.unwrap_or("local file"),
        ),
        (
            "Run mode",
            mode(change.previous_run_mode),
            mode(plan.run_mode),
        ),
        (
            "Package digest",
            plan.previous_package_digest
                .as_deref()
                .unwrap_or("unavailable"),
            plan.package_digest.as_str(),
        ),
    ] {
        writeln!(out, "  {label:<15} {before:?} -> {after:?}")?;
    }
    for (label, changes) in [
        ("Pages", &change.changed_pages),
        ("CLI commands", &change.changed_cli_commands),
        ("MCP tools", &change.changed_mcp_tools),
        ("Repositories", &change.changed_repositories),
        ("Templates", &change.changed_templates),
    ] {
        if !changes.is_empty() {
            writeln!(out, "  {label:<15} changed {changes:?}")?;
        }
    }
    Ok(())
}

fn plan_output(
    result: rpc::ExtensionPlanResult,
    options: ExecutionOptions,
) -> Result<Value, CliError> {
    if options.output_mode == OutputMode::Human && !options.quiet {
        write_update_review(io::stderr().lock(), &result.plan).map_err(CliError::LocalIo)?;
    }
    output(result)
}

pub(super) async fn execute(
    client: &mut AlcomdClient,
    command: Command,
    options: ExecutionOptions,
) -> Result<Value, CliError> {
    use Command::*;
    match command {
        Install { input, enable } => output(
            client
                .extension_install(rpc::ExtensionInstallParams {
                    package_path: input
                        .package_path
                        .map(|path| crate::absolute_path(path.into()))
                        .transpose()
                        .map_err(CliError::LocalIo)?,
                    url: input.url,
                    version: input.version,
                    expected_source_fingerprint: input.expected_source_fingerprint,
                    data_choice: input.data_choice.map(Into::into),
                    enable,
                    idempotency_key: submission_key(input.idempotency_key),
                })
                .await?,
        ),
        Update {
            extension_id,
            input,
            expected_revision,
        } => output(
            client
                .extension_update(rpc::ExtensionUpdateParams {
                    package_path: input
                        .package_path
                        .map(|path| crate::absolute_path(path.into()))
                        .transpose()
                        .map_err(CliError::LocalIo)?,
                    url: input.url,
                    version: input.version,
                    expected_source_fingerprint: input.expected_source_fingerprint,
                    data_choice: input.data_choice.map(Into::into),
                    extension_id,
                    expected_revision,
                    idempotency_key: submission_key(input.idempotency_key),
                })
                .await?,
        ),
        List(page) => output(
            client
                .extensions_list(rpc::ExtensionsListParams {
                    cursor: page.cursor,
                    limit: page.limit,
                })
                .await?,
        ),
        Get { extension_id } => output(client.extension_get(extension_id).await?),
        InspectSource { url } => output(
            client
                .extension_inspect_source(rpc::ExtensionInspectSourceParams { url })
                .await?,
        ),
        PlanInstall {
            package_path,
            expected_revision,
            enable,
            data_choice,
        } => plan_output(
            client
                .extension_plan_install(rpc::ExtensionPlanInstallParams {
                    package_path,
                    expected_revision,
                    enable,
                    data_choice: data_choice.map(Into::into),
                    source_kind: rpc::ExtensionSourceKind::LocalOwnerSelected,
                })
                .await?,
            options,
        ),
        PlanInstallFromSource {
            url,
            version,
            expected_source_fingerprint,
            enable,
            data_choice,
        } => plan_output(
            client
                .extension_plan_install_from_source(rpc::ExtensionPlanInstallFromSourceParams {
                    url,
                    version,
                    expected_source_fingerprint,
                    enable,
                    data_choice: data_choice.map(Into::into),
                    onboarding: false,
                })
                .await?,
            options,
        ),
        ApplyInstall(apply) => output(client.extension_apply_install(apply.into()).await?),
        CheckUpdate { extension_id } => output(
            client
                .extension_check_update(rpc::ExtensionIdParams { extension_id })
                .await?,
        ),
        PlanUpdate {
            extension_id,
            expected_revision,
            package_path,
            url,
            version,
            expected_source_fingerprint,
            data_choice,
        } => plan_output(
            client
                .extension_plan_update(rpc::ExtensionPlanUpdateParams {
                    extension_id,
                    expected_revision,
                    package_path,
                    url,
                    version,
                    expected_source_fingerprint,
                    data_choice: data_choice.map(Into::into),
                })
                .await?,
            options,
        ),
        ApplyUpdate(apply) => output(client.extension_apply_update(apply.into()).await?),
        Enable { target, recover } => {
            confirm_high_impact(options)?;
            output(
                client
                    .extension_enable(rpc::ExtensionEnableParams {
                        extension_id: target.extension_id,
                        expected_revision: target.expected_revision,
                        idempotency_key: target.idempotency_key,
                        recover,
                        onboarding: false,
                    })
                    .await?,
            )
        }
        Disable(target) => {
            confirm_high_impact(options)?;
            output(
                client
                    .extension_disable(rpc::ExtensionLifecycleParams {
                        extension_id: target.extension_id,
                        expected_revision: target.expected_revision,
                        idempotency_key: target.idempotency_key,
                    })
                    .await?,
            )
        }
        PlanUninstall {
            extension_id,
            expected_revision,
            data_disposition,
        } => output(
            client
                .extension_plan_uninstall(rpc::ExtensionPlanUninstallParams {
                    extension_id,
                    expected_revision,
                    data_disposition: match data_disposition {
                        DataDisposition::RetainData => rpc::ExtensionDataDisposition::RetainData,
                        DataDisposition::DeleteData => rpc::ExtensionDataDisposition::DeleteData,
                    },
                })
                .await?,
        ),
        ApplyUninstall {
            plan_id,
            idempotency_key,
        } => {
            confirm_reviewed_plan(options)?;
            output(
                client
                    .extension_apply_uninstall(rpc::ExtensionApplyParams {
                        plan_id,
                        idempotency_key,
                    })
                    .await?,
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn frozen_update_review_displays_identity_and_changed_entries_safely() {
        let mut plan: rpc::ExtensionPlan = serde_json::from_value(serde_json::json!({
            "displayName":"Importer", "extensionId":"example.importer", "version":"2.0.0",
            "planId":"b1f14b3b-4926-43a5-b91d-82b8c14d1be0", "action":"update", "state":"planned",
            "sourceKind":"local_owner_selected", "apiMajor":1, "profileVersion":1, "enable":true,
            "archiveDigest":"d".repeat(64), "planFingerprint":"e".repeat(64),
            "previousPackageDigest":"a".repeat(64), "packageDigest":"b".repeat(64),
            "runMode":"follow_core", "dataDisposition":"retain_data",
            "pages":[], "cliCommands":[], "mcpTools":[], "resources":{"repositories":[], "templates":[]},
            "updateReview":{
                "previousVersion":"1.0.0", "previousRunMode":"on_demand",
                "previousSource":"https://example.invalid/old", "previousAuthor":"Team A",
                "author":"Team B\u{1b}[31m", "changedPages":["browse"], "changedCliCommands":["parse"],
                "changedMcpTools":["inspect"], "changedRepositories":["local-library"], "changedTemplates":["avatar"]
            }
        })).expect("frozen update");
        let mut bytes = Vec::new();
        write_update_review(&mut bytes, &plan).expect("summary");
        let summary = String::from_utf8(bytes).expect("terminal UTF-8");
        for value in [
            "1.0.0",
            "2.0.0",
            "https://example.invalid/old",
            "local file",
            "Team A",
            "Team B",
            "on demand",
            "follow_core",
            "browse",
            "parse",
            "inspect",
            "local-library",
            "avatar",
        ] {
            assert!(summary.contains(value), "{value}");
        }
        assert!(!summary.contains('\u{1b}'));
        plan.update_review = None;
        let mut bytes = Vec::new();
        write_update_review(&mut bytes, &plan).expect("no comparison");
        assert!(bytes.is_empty());
    }
}
