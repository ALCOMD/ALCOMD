use super::{
    AccessContext, ConnectionState, DispatchAction, IdempotencyKey, M3ReadApplication,
    RepositoryListApplication, error_action, invalid, require_capability, success_action,
};
use alcomd_application as app;
use alcomd_protocol as rpc;

pub(super) async fn dispatch(
    request: rpc::RequestEnvelope,
    state: &ConnectionState,
    application: &RepositoryListApplication,
    registry: &M3ReadApplication,
    access: &AccessContext,
) -> DispatchAction {
    let capability = match request.method.as_str() {
        rpc::METHOD_REPOSITORIES_LIST_IMPORT_PREVIEW
        | rpc::METHOD_REPOSITORIES_LIST_IMPORT_LIST_PACKAGES
        | rpc::METHOD_REPOSITORIES_LIST_IMPORT_APPLY
        | rpc::METHOD_REPOSITORIES_LIST_IMPORT_CANCEL => {
            rpc::CAPABILITY_REPOSITORIES_LIST_IMPORT_V1
        }
        _ => rpc::CAPABILITY_REPOSITORIES_LIST_FILES_V1,
    };
    if let Some(action) = require_capability(&request.id, state, capability) {
        return action;
    }
    match request.method.as_str() {
        rpc::METHOD_REPOSITORIES_LIST_IMPORT_INSPECT => {
            let Ok(params) =
                serde_json::from_value::<rpc::RepositoryListInspectParams>(request.params)
            else {
                return invalid(request.id);
            };
            match application.inspect(access, params.path).await {
                Ok(result) => success_action(
                    request.id,
                    rpc::RepositoryListInspection {
                        format: convert_format(result.format),
                        fingerprint: result.fingerprint,
                        ignored_lines: result.ignored_lines,
                        entries: result
                            .entries
                            .into_iter()
                            .map(|entry| rpc::RepositoryListEntry {
                                configuration: entry.configuration.map(|config| {
                                    rpc::RepositoryConfiguration {
                                        display_name: config.display_name,
                                        enabled: config.enabled,
                                        disabled_package_ids: config.disabled_package_ids,
                                    }
                                }),
                                line: entry.line,
                                credentials_configured: entry.credentials_configured,
                                status: match entry.status {
                                    app::RepositoryListEntryStatus::Candidate => {
                                        rpc::RepositoryListEntryStatus::Candidate
                                    }
                                    app::RepositoryListEntryStatus::Duplicate => {
                                        rpc::RepositoryListEntryStatus::Duplicate
                                    }
                                    app::RepositoryListEntryStatus::Invalid => {
                                        rpc::RepositoryListEntryStatus::Invalid
                                    }
                                    app::RepositoryListEntryStatus::Unsupported => {
                                        rpc::RepositoryListEntryStatus::Unsupported
                                    }
                                },
                                source: match entry.source {
                                    Some(app::RepositorySource::Remote { url }) => {
                                        Some(rpc::RepositoryListSource::Remote { url })
                                    }
                                    Some(app::RepositorySource::Local { path }) => {
                                        Some(rpc::RepositoryListSource::Local { path })
                                    }
                                    _ => None,
                                },
                                reason: entry.reason.map(str::to_owned),
                            })
                            .collect(),
                    },
                    None,
                ),
                Err(error) => failure(request.id, error),
            }
        }
        rpc::METHOD_REPOSITORIES_LIST_IMPORT_PREVIEW => {
            let Ok(params) =
                serde_json::from_value::<rpc::RepositoryListImportPreviewParams>(request.params)
            else {
                return invalid(request.id);
            };
            let Some(key) = list_key(params.idempotency_key) else {
                return invalid(request.id);
            };
            let previous = match params
                .previous_preview_id
                .as_deref()
                .map(app::OperationId::parse)
                .transpose()
            {
                Ok(previous) => previous,
                Err(_) => return invalid(request.id),
            };
            if !valid_fingerprint(&params.expected_fingerprint) {
                return invalid(request.id);
            }
            let review = app::ImportReviewRequest {
                path: params.path,
                fingerprint: params.expected_fingerprint,
                key,
                overwrite_existing: params.overwrite_existing.unwrap_or(true),
                previous,
            };
            match application.preview_import(access, registry, review).await {
                Ok(result) => success_action(
                    request.id,
                    rpc::RepositoryListImportPreview {
                        preview_id: result.id.to_string(),
                        items: result
                            .items
                            .into_iter()
                            .map(|item| rpc::RepositoryListImportPreviewItem {
                                line: item.line,
                                status: match item.status {
                                    app::ImportReviewStatus::Ready => {
                                        rpc::RepositoryListImportPreviewStatus::Ready
                                    }
                                    app::ImportReviewStatus::Update => {
                                        rpc::RepositoryListImportPreviewStatus::Update
                                    }
                                    app::ImportReviewStatus::Existing => {
                                        rpc::RepositoryListImportPreviewStatus::Existing
                                    }
                                    app::ImportReviewStatus::Failed => {
                                        rpc::RepositoryListImportPreviewStatus::Failed
                                    }
                                    app::ImportReviewStatus::Unprocessed => {
                                        rpc::RepositoryListImportPreviewStatus::Unprocessed
                                    }
                                },
                                name: item.name,
                                package_count: item.package_count,
                                packages: item.packages,
                                code: item
                                    .code
                                    .map(|code| super::m3_rpc::m3_code(code).to_owned()),
                            })
                            .collect(),
                    },
                    None,
                ),
                Err(error) => failure(request.id, error),
            }
        }
        rpc::METHOD_REPOSITORIES_LIST_IMPORT_LIST_PACKAGES => {
            let Ok(params) =
                serde_json::from_value::<rpc::RepositoryListImportPackagesParams>(request.params)
            else {
                return invalid(request.id);
            };
            let Ok(preview) = app::OperationId::parse(&params.preview_id) else {
                return invalid(request.id);
            };
            if !(1..=1_048_576).contains(&params.line) {
                return invalid(request.id);
            }
            match application
                .list_import_packages(access, registry, preview, params.line, params.offset)
                .await
            {
                Ok(packages) => success_action(
                    request.id,
                    rpc::RepositoryListImportPackagesResult { packages },
                    None,
                ),
                Err(error) => failure(request.id, error),
            }
        }
        rpc::METHOD_REPOSITORIES_LIST_IMPORT_APPLY => {
            let Ok(params) =
                serde_json::from_value::<rpc::RepositoryListImportParams>(request.params)
            else {
                return invalid(request.id);
            };
            let Ok(preview) = app::OperationId::parse(&params.preview_id) else {
                return invalid(request.id);
            };
            let Some(key) = list_key(params.idempotency_key) else {
                return invalid(request.id);
            };
            match application
                .apply_import(access, registry, preview, key)
                .await
            {
                Ok(outcomes) => {
                    let items = outcomes
                        .into_iter()
                        .map(|(line, item)| match item {
                            app::RepositoryBatchItem::Added => {
                                rpc::RepositoryListImportItem::Added { line }
                            }
                            app::RepositoryBatchItem::Existing => {
                                rpc::RepositoryListImportItem::Existing { line }
                            }
                            app::RepositoryBatchItem::Updated => {
                                rpc::RepositoryListImportItem::Updated { line }
                            }
                            app::RepositoryBatchItem::Failed(code) => {
                                rpc::RepositoryListImportItem::Failed {
                                    line,
                                    code: super::m3_rpc::m3_code(code).into(),
                                }
                            }
                            app::RepositoryBatchItem::Unknown(code) => {
                                rpc::RepositoryListImportItem::Unknown {
                                    line,
                                    code: super::m3_rpc::m3_code(code).into(),
                                }
                            }
                            app::RepositoryBatchItem::Unprocessed => {
                                rpc::RepositoryListImportItem::Unprocessed { line }
                            }
                        })
                        .collect();
                    success_action(request.id, rpc::RepositoryListImportResult { items }, None)
                }
                Err(error) => failure(request.id, error),
            }
        }
        rpc::METHOD_REPOSITORIES_LIST_IMPORT_CANCEL => {
            let Ok(params) =
                serde_json::from_value::<rpc::RepositoryListCancelParams>(request.params)
            else {
                return invalid(request.id);
            };
            let Some(key) = list_key(params.idempotency_key) else {
                return invalid(request.id);
            };
            match application.cancel_registration(access, &key) {
                Ok(stopped) => success_action(
                    request.id,
                    rpc::RepositoryListCancelResult { stopped },
                    None,
                ),
                Err(error) => failure(request.id, error),
            }
        }
        rpc::METHOD_REPOSITORIES_PREVIEW_LIST_EXPORT => {
            let Ok(params) =
                serde_json::from_value::<rpc::RepositoryListPreviewParams>(request.params)
            else {
                return invalid(request.id);
            };
            match application
                .preview_export(
                    access,
                    alcomd_application::RepositoryExportScope {
                        include_intrinsic: params.include_intrinsic,
                        repository_ids: params.repository_ids,
                    },
                )
                .await
            {
                Ok(result) => success_action(
                    request.id,
                    rpc::RepositoryListPreview {
                        exportable_count: result.exportable_count,
                        byte_count: result.byte_count,
                        fingerprint: result.fingerprint,
                    },
                    None,
                ),
                Err(error) => failure(request.id, error),
            }
        }
        rpc::METHOD_REPOSITORIES_EXPORT_LIST_FILE => {
            let Ok(params) =
                serde_json::from_value::<rpc::RepositoryListExportParams>(request.params)
            else {
                return invalid(request.id);
            };
            if !valid_fingerprint(&params.expected_fingerprint) {
                return invalid(request.id);
            }
            match application
                .export_file(
                    access,
                    params.destination_file,
                    params.expected_fingerprint,
                    alcomd_application::RepositoryExportScope {
                        include_intrinsic: params.include_intrinsic,
                        repository_ids: params.repository_ids,
                    },
                    params.confirm,
                )
                .await
            {
                Ok(result) => success_action(
                    request.id,
                    rpc::RepositoryListExportResult {
                        exported_count: result.exported_count,
                        byte_count: result.byte_count,
                        sha256: result.sha256,
                    },
                    None,
                ),
                Err(error) => failure(request.id, error),
            }
        }
        _ => error_action(Some(request.id), rpc::RpcError::method_not_found(), false),
    }
}

fn list_key(value: String) -> Option<IdempotencyKey> {
    (value.len() <= 100)
        .then_some(value)
        .and_then(|value| IdempotencyKey::parse(value).ok())
}

fn valid_fingerprint(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn failure(id: String, error: app::RepositoryListError) -> DispatchAction {
    error_action(
        Some(id),
        rpc::RpcError {
            code: error.0.into(),
            message: "Repository list request could not be completed".into(),
            diagnostic_id: None,
            data: None,
        },
        false,
    )
}

fn convert_format(format: app::RepositoryListFormat) -> rpc::RepositoryListFormat {
    match format {
        app::RepositoryListFormat::Native => rpc::RepositoryListFormat::Native,
        app::RepositoryListFormat::Legacy => rpc::RepositoryListFormat::Legacy,
    }
}
