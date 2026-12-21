use alcomd_application as app;
use alcomd_protocol as rpc;
use std::collections::BTreeMap;

use super::{
    AccessContext, ConnectionState, DispatchAction, IdempotencyKey, M6ExtensionApplication,
    OperationId, Revision, error_action, require_capability, success_action,
};

use app::{
    ExtensionInstallOptions as Options, ExtensionPackageSource as Source, M6Error, M6ErrorCode,
};
use serde_json::Value;

fn bad() -> M6Error {
    M6Error::new(M6ErrorCode::InvalidInput)
}
fn params<T: serde::de::DeserializeOwned>(value: Value) -> Result<T, M6Error> {
    if !value.is_object() {
        return Err(bad());
    }
    serde_json::from_value(value).map_err(|_| bad())
}
fn output(value: impl serde::Serialize) -> Result<Value, M6Error> {
    serde_json::to_value(value).map_err(|_| M6Error::new(M6ErrorCode::Internal))
}
fn choice(value: rpc::ExtensionDataChoice) -> app::ExtensionDataChoice {
    match value {
        rpc::ExtensionDataChoice::Fresh => app::ExtensionDataChoice::Fresh,
        rpc::ExtensionDataChoice::Reuse => app::ExtensionDataChoice::Reuse,
    }
}
pub(super) async fn dispatch(
    request: rpc::RequestEnvelope,
    state: &ConnectionState,
    application: &M6ExtensionApplication,
    access: &AccessContext,
) -> DispatchAction {
    let capability = match request.method.as_str() {
        rpc::METHOD_EXTENSIONS_INSPECT_SOURCE
        | rpc::METHOD_EXTENSIONS_PLAN_INSTALL_FROM_SOURCE
        | rpc::METHOD_EXTENSIONS_CHECK_UPDATE => rpc::CAPABILITY_EXTENSIONS_REMOTE_INSTALL_V1,
        _ => rpc::CAPABILITY_EXTENSIONS_LIFECYCLE_V1,
    };
    if let Some(action) = require_capability(&request.id, state, capability) {
        return action;
    }
    let id = request.id;
    match execute(&request.method, request.params, application, access).await {
        Ok(value) => success_action(id, value, None),
        Err(error) => extension_error(id, error),
    }
}
async fn execute(
    method: &str,
    input: Value,
    application: &M6ExtensionApplication,
    access: &AccessContext,
) -> Result<Value, M6Error> {
    use rpc::*;
    let now = now_ms();
    let package = match method {
        METHOD_EXTENSIONS_INSPECT_SOURCE | METHOD_EXTENSIONS_CHECK_UPDATE => {
            let value = if method == METHOD_EXTENSIONS_CHECK_UPDATE {
                application
                    .check_update(access, params::<ExtensionIdParams>(input)?.extension_id)
                    .await?
            } else {
                application
                    .inspect_source(access, params::<ExtensionInspectSourceParams>(input)?.url)
                    .await?
            };
            return output(rpc::ExtensionSourcePreview {
                url: value.url,
                extension_id: value.extension_id,
                versions: value
                    .versions
                    .into_iter()
                    .map(|v| rpc::ExtensionSourceVersion {
                        version: v.version,
                        api_major: v.api_major,
                        display_name: v.display_name,
                        description: v.description,
                        localizations: localizations(v.localizations),
                    })
                    .collect(),
                source_fingerprint: value.source_fingerprint,
            });
        }
        METHOD_EXTENSIONS_LIST => {
            let p: ExtensionsListParams = params(input)?;
            let page = application
                .list(
                    access,
                    p.cursor.map(parse_cursor).transpose().map_err(|_| bad())?,
                    p.limit.unwrap_or(100),
                )
                .await?;
            return output(list_page(page)?);
        }
        METHOD_EXTENSIONS_GET => {
            let p: ExtensionIdParams = params(input)?;
            return output(details(application.get(access, p.extension_id).await?));
        }
        METHOD_EXTENSIONS_INSTALL | METHOD_EXTENSIONS_UPDATE => {
            use app::{DirectExtensionAction as Action, DirectExtensionSource as Package};
            let (path, url, version, fingerprint, data, key, action) =
                if method == METHOD_EXTENSIONS_INSTALL {
                    let p: ExtensionInstallParams = params(input)?;
                    (
                        p.package_path,
                        p.url,
                        p.version,
                        p.expected_source_fingerprint,
                        p.data_choice,
                        p.idempotency_key,
                        Action::Install { enable: p.enable },
                    )
                } else {
                    let p: ExtensionUpdateParams = params(input)?;
                    let revision = p
                        .expected_revision
                        .map(|v| Revision::new(v).ok_or_else(bad))
                        .transpose()?;
                    (
                        p.package_path,
                        p.url,
                        p.version,
                        p.expected_source_fingerprint,
                        p.data_choice,
                        p.idempotency_key,
                        Action::Update {
                            extension_id: p.extension_id,
                            revision,
                        },
                    )
                };
            let source = match (path, url, version, fingerprint) {
                (Some(path), None, None, None) => Package::Local(path),
                (None, Some(url), Some(version), fingerprint) => Package::Remote {
                    url,
                    version,
                    fingerprint,
                },
                _ => return Err(bad()),
            };
            let value = application
                .install_or_update(
                    access,
                    source,
                    action,
                    data.map(choice),
                    IdempotencyKey::parse(key).map_err(|_| bad())?,
                )
                .await?;
            return output(ExtensionOperationResult {
                operation_id: value.operation_id.to_string(),
                replayed: value.replayed,
            });
        }
        METHOD_EXTENSIONS_PLAN_INSTALL => {
            let p: ExtensionPlanInstallParams = params(input)?;
            if p.source_kind != ExtensionSourceKind::LocalOwnerSelected || p.expected_revision != 0
            {
                return Err(bad());
            }
            (
                Source::Local(p.package_path),
                Options {
                    enable: p.enable,
                    data_choice: p.data_choice.map(choice),
                    ..Options::default()
                },
            )
        }
        METHOD_EXTENSIONS_PLAN_INSTALL_FROM_SOURCE => {
            let p: ExtensionPlanInstallFromSourceParams = params(input)?;
            (
                Source::Remote {
                    url: p.url,
                    version: p.version,
                    fingerprint: p.expected_source_fingerprint,
                },
                Options {
                    enable: p.enable,
                    onboarding: p.onboarding,
                    data_choice: p.data_choice.map(choice),
                    update: None,
                },
            )
        }
        METHOD_EXTENSIONS_PLAN_UPDATE => {
            let p: ExtensionPlanUpdateParams = params(input)?;
            let source = match (
                p.package_path,
                p.url,
                p.version,
                p.expected_source_fingerprint,
            ) {
                (Some(path), None, None, None) => Source::Local(path),
                (None, Some(url), Some(version), Some(fingerprint)) => Source::Remote {
                    url,
                    version,
                    fingerprint,
                },
                _ => return Err(bad()),
            };
            (
                source,
                Options {
                    data_choice: p.data_choice.map(choice),
                    update: Some((
                        p.extension_id,
                        Revision::new(p.expected_revision).ok_or_else(bad)?,
                    )),
                    ..Options::default()
                },
            )
        }
        METHOD_EXTENSIONS_PLAN_UNINSTALL => {
            let p: ExtensionPlanUninstallParams = params(input)?;
            let disposition = match p.data_disposition {
                ExtensionDataDisposition::RetainData => app::ExtensionDataDisposition::RetainData,
                ExtensionDataDisposition::DeleteData => app::ExtensionDataDisposition::DeleteData,
            };
            let record = application
                .plan_uninstall(
                    access,
                    p.extension_id,
                    Revision::new(p.expected_revision).ok_or_else(bad)?,
                    disposition,
                    now,
                )
                .await?;
            return output(ExtensionPlanResult { plan: plan(record) });
        }
        METHOD_EXTENSIONS_APPLY_INSTALL
        | METHOD_EXTENSIONS_APPLY_UPDATE
        | METHOD_EXTENSIONS_APPLY_UNINSTALL => {
            let (action, id, key) = if method == METHOD_EXTENSIONS_APPLY_UNINSTALL {
                let p: ExtensionApplyParams = params(input)?;
                ("uninstall", p.plan_id, p.idempotency_key)
            } else {
                let p: ExtensionInstallApplyParams = params(input)?;
                (
                    if method == METHOD_EXTENSIONS_APPLY_INSTALL {
                        "install"
                    } else {
                        "update"
                    },
                    p.plan_id,
                    p.idempotency_key,
                )
            };
            let value = application
                .apply(
                    access,
                    app::PlanId::parse(&id).map_err(|_| bad())?,
                    IdempotencyKey::parse(key).map_err(|_| bad())?,
                    action,
                    now,
                )
                .await?;
            return output(ExtensionOperationResult {
                operation_id: value.operation_id.to_string(),
                replayed: value.replayed,
            });
        }
        METHOD_EXTENSIONS_ENABLE | METHOD_EXTENSIONS_DISABLE => {
            let enabled = method == METHOD_EXTENSIONS_ENABLE;
            let (id, revision, key, onboarding, recover) = if enabled {
                let p: ExtensionEnableParams = params(input)?;
                (
                    p.extension_id,
                    p.expected_revision,
                    p.idempotency_key,
                    p.onboarding,
                    p.recover,
                )
            } else {
                let p: ExtensionLifecycleParams = params(input)?;
                (
                    p.extension_id,
                    p.expected_revision,
                    p.idempotency_key,
                    false,
                    false,
                )
            };
            let value = application
                .set_enabled(
                    access,
                    id,
                    app::ExtensionEnableChange {
                        expected: Revision::new(revision).ok_or_else(bad)?,
                        key: IdempotencyKey::parse(key).map_err(|_| bad())?,
                        enabled,
                        onboarding,
                        recover,
                    },
                    now,
                )
                .await?;
            return output(details(value));
        }
        _ => return Err(bad()),
    };
    output(ExtensionPlanResult {
        plan: plan(
            application
                .plan_package(access, package.0, package.1, now)
                .await?,
        ),
    })
}
fn details(value: app::ExtensionRecord) -> rpc::ExtensionResult {
    let installation_source =
        value
            .evidence
            .remote_source
            .as_ref()
            .map(|v| rpc::ExtensionInstallationSource {
                url: v.url.clone(),
                version: v.version.clone(),
            });
    let extension = record(value);
    rpc::ExtensionResult {
        installation_source,
        extension,
    }
}
fn run_mode(value: &app::ExtensionPackageEvidence) -> rpc::ExtensionRunMode {
    wire_mode(value.backend.as_ref().map(|v| v.mode))
}
fn wire_mode(mode: Option<app::ExtensionRunMode>) -> rpc::ExtensionRunMode {
    match mode {
        None => rpc::ExtensionRunMode::Resource,
        Some(app::ExtensionRunMode::FollowCore) => rpc::ExtensionRunMode::FollowCore,
        Some(app::ExtensionRunMode::FollowGui) => rpc::ExtensionRunMode::FollowGui,
        Some(app::ExtensionRunMode::FollowCli) => rpc::ExtensionRunMode::FollowCli,
        Some(app::ExtensionRunMode::FollowMcp) => rpc::ExtensionRunMode::FollowMcp,
        Some(app::ExtensionRunMode::OnDemand) => rpc::ExtensionRunMode::OnDemand,
    }
}
fn page(v: app::ExtensionPageDeclaration) -> rpc::ExtensionPageDeclaration {
    rpc::ExtensionPageDeclaration {
        id: v.id,
        title: v.title,
        components: v.components,
    }
}
fn entry_preview(v: app::ToolDeclaration) -> rpc::McpToolPreview {
    rpc::McpToolPreview {
        name: v.name,
        title: v.title,
        description: v.description,
        input_schema: v.input_schema,
        output_schema: v.output_schema,
    }
}

fn parse_cursor(value: String) -> Result<app::ExtensionCursor, ()> {
    let encoded = value.strip_prefix("m6e1:").ok_or(())?;
    if encoded.is_empty() || encoded.len() > 510 || encoded.len() % 2 != 0 {
        return Err(());
    }
    let mut bytes = Vec::with_capacity(encoded.len() / 2);
    for pair in encoded.as_bytes().chunks_exact(2) {
        let pair = std::str::from_utf8(pair).map_err(|_| ())?;
        bytes.push(u8::from_str_radix(pair, 16).map_err(|_| ())?);
    }
    let extension_id = String::from_utf8(bytes).map_err(|_| ())?;
    app::ExtensionCursor::new(extension_id).map_err(|_| ())
}

fn format_cursor(value: app::ExtensionCursor) -> String {
    format!("m6e1:{}", hex(value.last_extension_id().as_bytes()))
}

const EXTENSION_LIST_ROW_BYTES: usize = rpc::MAX_MCP_TOOL_DATA_BYTES - 160 * 1024;

fn list_page(page: app::ExtensionPage) -> Result<rpc::ExtensionsListResult, app::M6Error> {
    let internal = || app::M6Error::new(app::M6ErrorCode::Internal);
    let mut bytes = 0;
    let mut extensions: Vec<rpc::ExtensionRecord> = Vec::new();
    let mut next_cursor = page.next_cursor;
    for extension in page.extensions.into_iter().map(record) {
        bytes += serde_json::to_vec(&extension)
            .map_err(|_| internal())?
            .len()
            + 1;
        if bytes > EXTENSION_LIST_ROW_BYTES {
            let last = extensions.last().ok_or_else(internal)?;
            next_cursor = Some(app::ExtensionCursor::new(last.extension_id.clone())?);
            break;
        }
        extensions.push(extension);
    }
    Ok(rpc::ExtensionsListResult {
        extensions,
        next_cursor: next_cursor.map(format_cursor),
    })
}

fn localizations(
    values: BTreeMap<String, app::ExtensionLocalization>,
) -> BTreeMap<String, rpc::ExtensionLocalization> {
    values
        .into_iter()
        .map(|(locale, fields)| {
            (
                locale,
                rpc::ExtensionLocalization {
                    display_name: fields.display_name,
                    description: fields.description,
                },
            )
        })
        .collect()
}

fn record(value: app::ExtensionRecord) -> rpc::ExtensionRecord {
    let mode = wire_mode(value.effective_mode());
    rpc::ExtensionRecord {
        extension_id: value.extension_id,
        version: value.version,
        api_major: value.api_major,
        display_name: value.presentation.display_name,
        description: value.presentation.description,
        localizations: localizations(value.presentation.localizations),
        package_digest: hex(&value.package_digest),
        desired_state: match value.desired_state {
            app::ExtensionDesiredState::InstalledDisabled => {
                rpc::ExtensionDesiredState::InstalledDisabled
            }
            app::ExtensionDesiredState::Enabled => rpc::ExtensionDesiredState::Enabled,
            app::ExtensionDesiredState::Uninstalling => rpc::ExtensionDesiredState::Uninstalling,
        },
        quarantine_state: match value.quarantine_state {
            app::ExtensionQuarantineState::Clear => rpc::ExtensionQuarantineState::Clear,
            app::ExtensionQuarantineState::Quarantined => {
                rpc::ExtensionQuarantineState::Quarantined
            }
        },
        runtime_state: match value.runtime_state {
            app::ExtensionRuntimeState::Stopped => rpc::ExtensionRuntimeState::Stopped,
            app::ExtensionRuntimeState::Starting => rpc::ExtensionRuntimeState::Starting,
            app::ExtensionRuntimeState::Running => rpc::ExtensionRuntimeState::Running,
            app::ExtensionRuntimeState::Stopping => rpc::ExtensionRuntimeState::Stopping,
            app::ExtensionRuntimeState::Crashed => rpc::ExtensionRuntimeState::Crashed,
        },

        lifecycle_generation: value.lifecycle_generation.get(),
        revision: value.revision.get(),
        run_mode: mode,
        archive_digest: hex(&value.evidence.archive_digest),
        pages: value.evidence.pages.into_iter().map(page).collect(),
        mcp_tools: value
            .evidence
            .mcp_tools
            .into_iter()
            .map(entry_preview)
            .collect(),
        cli_commands: value
            .evidence
            .cli_commands
            .into_iter()
            .map(entry_preview)
            .collect(),
        resources: rpc::ExtensionResourcePreview {
            repositories: value.evidence.resources.repositories,
            templates: value.evidence.resources.templates,
        },
    }
}
fn changed_entries<T: Eq>(old: &[T], new: &[T], key: impl Fn(&T) -> &str) -> Vec<String> {
    let old = old
        .iter()
        .map(|v| (key(v), v))
        .collect::<std::collections::BTreeMap<_, _>>();
    let new = new
        .iter()
        .map(|v| (key(v), v))
        .collect::<std::collections::BTreeMap<_, _>>();
    changed_keys(&old, &new)
}

fn changed_keys<K: Ord + AsRef<str>, T: Eq>(
    old: &std::collections::BTreeMap<K, T>,
    new: &std::collections::BTreeMap<K, T>,
) -> Vec<String> {
    old.keys()
        .chain(new.keys())
        .filter(|k| old.get(k) != new.get(k))
        .map(|k| k.as_ref().to_owned())
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect()
}

fn update_review(
    previous: &app::ExtensionPackageEvidence,
    current: &app::ExtensionPackageEvidence,
) -> rpc::ExtensionUpdateReview {
    rpc::ExtensionUpdateReview {
        previous_version: previous.version.clone(),
        previous_source: previous.remote_source.as_ref().map(|s| s.url.clone()),
        previous_run_mode: run_mode(previous),
        previous_author: previous.author.clone(),
        author: current.author.clone(),
        changed_pages: changed_entries(&previous.pages, &current.pages, |p| &p.id),
        changed_cli_commands: changed_entries(&previous.cli_commands, &current.cli_commands, |p| {
            &p.name
        }),
        changed_mcp_tools: changed_entries(&previous.mcp_tools, &current.mcp_tools, |p| &p.name),
        changed_repositories: changed_keys(&previous.repository_keys, &current.repository_keys),
        changed_templates: changed_keys(&previous.template_digests, &current.template_digests),
    }
}

pub(super) fn plan(value: app::ExtensionPlanRecord) -> rpc::ExtensionPlan {
    rpc::ExtensionPlan {
        update_review: value
            .previous_evidence
            .as_deref()
            .map(|old| update_review(old, &value.evidence)),
        run_mode: run_mode(&value.evidence),
        display_name: value.evidence.presentation.display_name,
        description: value.evidence.presentation.description,
        target: value
            .evidence
            .backend
            .as_ref()
            .map(|_| alcomd_extensions::CURRENT_TARGET.to_owned()),
        data_choice: value.data_choice.map(|v| match v {
            app::ExtensionDataChoice::Fresh => rpc::ExtensionDataChoice::Fresh,
            app::ExtensionDataChoice::Reuse => rpc::ExtensionDataChoice::Reuse,
        }),
        archive_digest: hex(&value.evidence.archive_digest),
        previous_package_digest: value.previous_package_digest.as_ref().map(|d| hex(d)),
        pages: value.evidence.pages.into_iter().map(page).collect(),
        enable: value.enable,

        resources: rpc::ExtensionResourcePreview {
            repositories: value.evidence.resources.repositories,
            templates: value.evidence.resources.templates,
        },
        installation_source: value.evidence.remote_source.as_ref().map(|source| {
            rpc::ExtensionInstallationSource {
                url: source.url.clone(),
                version: source.version.clone(),
            }
        }),
        installation_terms: value.evidence.installation_terms.map(|terms| {
            rpc::ExtensionInstallationTerms {
                title: terms.title,
                text: terms.text,
            }
        }),
        mcp_tools: value
            .evidence
            .mcp_tools
            .into_iter()
            .map(entry_preview)
            .collect(),
        cli_commands: value
            .evidence
            .cli_commands
            .into_iter()
            .map(entry_preview)
            .collect(),
        plan_id: value.plan_id.to_string(),
        action: value.action,
        state: value.state,
        source_kind: match value.evidence.source_kind {
            app::ExtensionSourceKind::NotApplicable => "not_applicable",
            app::ExtensionSourceKind::LocalOwnerSelected => "local_owner_selected",
            app::ExtensionSourceKind::RemoteExtensionSource => "remote_extension_source",
        }
        .to_owned(),
        extension_id: value.evidence.extension_id,
        version: value.evidence.version,
        api_major: value.evidence.api_major,
        profile_version: value.evidence.profile_version,
        package_digest: hex(&value.evidence.package_digest),
        data_disposition: match value.data_disposition {
            None => "not_applicable",
            Some(app::ExtensionDataDisposition::RetainData) => "retain_data",
            Some(app::ExtensionDataDisposition::DeleteData) => "delete_data",
        }
        .to_owned(),
        plan_fingerprint: hex(&value.plan_fingerprint),
    }
}
pub(super) fn extension_error(id: String, source: app::M6Error) -> DispatchAction {
    let diagnostic_id = source.diagnostic_id().map(str::to_owned);
    let mut error = match source.code() {
        app::M6ErrorCode::InvalidInput => rpc::RpcError::invalid_request(),
        app::M6ErrorCode::PermissionDenied => rpc::RpcError::permission_denied(),
        app::M6ErrorCode::RevisionConflict => rpc::RpcError::revision_conflict(),
        app::M6ErrorCode::IdempotencyConflict => rpc::RpcError::idempotency_conflict(),
        app::M6ErrorCode::StoreUnavailable => rpc::RpcError::store_unavailable(),
        app::M6ErrorCode::Internal => rpc::RpcError::internal(OperationId::new().to_string()),
        code => rpc::RpcError::extension(error_name(code)),
    };
    if diagnostic_id.is_some() {
        error.diagnostic_id = diagnostic_id;
    }
    error_action(Some(id), error, false)
}

pub(super) fn error_name(code: app::M6ErrorCode) -> &'static str {
    match code {
        app::M6ErrorCode::ManifestInvalid => rpc::error_code::EXTENSION_MANIFEST_INVALID,
        app::M6ErrorCode::PackageInvalid => rpc::error_code::EXTENSION_PACKAGE_INVALID,
        app::M6ErrorCode::PackageUntrusted => rpc::error_code::EXTENSION_PACKAGE_UNTRUSTED,
        app::M6ErrorCode::AlreadyInstalled => rpc::error_code::EXTENSION_ALREADY_INSTALLED,
        app::M6ErrorCode::NotInstalled => rpc::error_code::EXTENSION_NOT_INSTALLED,
        app::M6ErrorCode::ProjectNotFound => rpc::error_code::PROJECT_NOT_FOUND,
        M6ErrorCode::Busy => rpc::error_code::EXTENSION_BUSY,
        M6ErrorCode::DataChoiceRequired => rpc::error_code::EXTENSION_DATA_CHOICE_REQUIRED,
        M6ErrorCode::TimedOut => rpc::error_code::EXTENSION_TIMED_OUT,
        M6ErrorCode::Cancelled => rpc::error_code::EXTENSION_CANCELLED,
        app::M6ErrorCode::ApiUnsupported => rpc::error_code::EXTENSION_API_UNSUPPORTED,
        app::M6ErrorCode::SourceInvalid => rpc::error_code::EXTENSION_SOURCE_INVALID,
        app::M6ErrorCode::SourceUnavailable => rpc::error_code::EXTENSION_SOURCE_UNAVAILABLE,
        app::M6ErrorCode::IntegrityMismatch => rpc::error_code::PACKAGE_INTEGRITY_MISMATCH,
        app::M6ErrorCode::DownloadTooLarge => rpc::error_code::PACKAGE_DOWNLOAD_TOO_LARGE,
        app::M6ErrorCode::InstanceStale => rpc::error_code::EXTENSION_INSTANCE_STALE,
        app::M6ErrorCode::ResourceLimit => rpc::error_code::EXTENSION_RESOURCE_LIMIT,
        app::M6ErrorCode::Crashed => rpc::error_code::EXTENSION_CRASHED,
        app::M6ErrorCode::Quarantined => rpc::error_code::EXTENSION_QUARANTINED,
        app::M6ErrorCode::PlanStale => rpc::error_code::EXTENSION_PLAN_STALE,
        app::M6ErrorCode::RecoveryRequired => rpc::error_code::EXTENSION_RECOVERY_REQUIRED,
        app::M6ErrorCode::InvalidInput
        | app::M6ErrorCode::PermissionDenied
        | app::M6ErrorCode::RevisionConflict
        | app::M6ErrorCode::IdempotencyConflict
        | app::M6ErrorCode::StoreUnavailable
        | app::M6ErrorCode::Internal => rpc::error_code::INTERNAL_ERROR,
    }
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| duration.as_millis() as u64)
}

fn hex(value: &[u8]) -> String {
    value.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn update_review_detects_changed_identity_content_and_removed_entries() {
        let old = BTreeMap::from([
            ("stable", [1; 32]),
            ("changed", [2; 32]),
            ("removed", [3; 32]),
        ]);
        let new = BTreeMap::from([
            ("added", [4; 32]),
            ("stable", [1; 32]),
            ("changed", [3; 32]),
        ]);
        assert_eq!(changed_keys(&old, &new), ["added", "changed", "removed"]);
        let page = |id: &str, title: &str| app::ExtensionPageDeclaration {
            id: id.into(),
            title: title.into(),
            components: vec!["text".into()],
        };
        assert_eq!(
            changed_entries(
                &[page("a", "A"), page("b", "B")],
                &[page("b", "new"), page("a", "A")],
                |v| &v.id
            ),
            ["b"]
        );
    }

    #[test]
    fn extension_list_splits_large_localized_pages_without_skipping_records() {
        let records: Vec<_> = (0..210)
            .map(|index| app::ExtensionRecord {
                mode_override: None,
                extension_id: format!("dev.example.extension-{index:03}"),
                presentation: app::ExtensionPresentation {
                    display_name: "Fixture".to_owned(),
                    description: Some("Fixture description".to_owned()),
                    localizations: (1..=8)
                        .map(|region| {
                            (
                                format!("en-{region:03}"),
                                app::ExtensionLocalization {
                                    display_name: None,
                                    description: Some("a".repeat(1_900)),
                                },
                            )
                        })
                        .collect(),
                },
                version: "1.0.0".to_owned(),
                api_major: 1,
                package_digest: [0; 32],
                desired_state: app::ExtensionDesiredState::InstalledDisabled,
                quarantine_state: app::ExtensionQuarantineState::Clear,
                runtime_state: app::ExtensionRuntimeState::Stopped,
                lifecycle_generation: Revision::INITIAL,
                revision: Revision::INITIAL,
                data_directory_id: "test".into(),
                evidence: app::ExtensionPackageEvidence {
                    author: "Test author".into(),
                    repository_keys: Default::default(),
                    template_digests: Default::default(),
                    source_kind: app::ExtensionSourceKind::LocalOwnerSelected,
                    source_locator: String::new(),
                    source_identity: vec![],
                    extension_id: format!("dev.example.extension-{index:03}"),
                    version: "1.0.0".to_owned(),
                    presentation: app::ExtensionPresentation {
                        display_name: "Fixture".to_owned(),
                        description: None,
                        localizations: BTreeMap::new(),
                    },
                    api_major: 1,
                    profile_version: 1,
                    package_digest: [0; 32],
                    manifest_digest: [0; 32],
                    archive_digest: [0; 32],
                    backend: None,
                    pages: vec![],
                    installation_terms: None,
                    remote_source: None,
                    mcp_tools: vec![],
                    cli_commands: vec![],
                    resources: app::ExtensionResourcePreview::default(),
                },
            })
            .collect();
        let first = list_page(app::ExtensionPage {
            extensions: records.clone(),
            next_cursor: None,
        })
        .expect("first extension page");
        let count = first.extensions.len();
        assert!((1..records.len()).contains(&count));
        assert_eq!(first.extensions[0].display_name, "Fixture");
        assert_eq!(first.extensions[0].localizations.len(), 8);
        let cursor = parse_cursor(first.next_cursor.clone().expect("continuation"))
            .expect("stable continuation");
        assert_eq!(cursor.last_extension_id(), records[count - 1].extension_id);
        assert!(
            serde_json::to_vec(&first).expect("wire page").len() < rpc::MAX_MCP_TOOL_DATA_BYTES
        );

        let last = list_page(app::ExtensionPage {
            extensions: records[count..].to_vec(),
            next_cursor: None,
        })
        .expect("remaining extensions");
        assert_eq!(last.extensions[0].extension_id, records[count].extension_id);
        assert_eq!(count + last.extensions.len(), records.len());
        assert!(last.next_cursor.is_none());
    }

    #[test]
    fn extension_cursor_is_versioned_opaque_and_fail_closed() {
        let cursor =
            app::ExtensionCursor::new("dev.example.fixture".to_owned()).expect("extension cursor");
        let encoded = format_cursor(cursor);
        assert!(encoded.starts_with("m6e1:"));
        assert!(!encoded.contains("dev.example.fixture"));
        assert_eq!(
            parse_cursor(encoded)
                .expect("parse cursor")
                .last_extension_id(),
            "dev.example.fixture"
        );
        for invalid in [
            "",
            "m6e2:6465762e6578616d706c652e66697874757265",
            "m6e1:",
            "m6e1:0",
            "m6e1:zz",
            "m6e1:4445562e4558414d504c452e46495854555245",
        ] {
            assert!(parse_cursor(invalid.to_owned()).is_err(), "{invalid}");
        }
    }
}
