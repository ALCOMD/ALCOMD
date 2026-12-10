use alcomd_application as app;
use alcomd_protocol as rpc;

use super::{
    AccessContext, BackupApplication, ConnectionState, DispatchAction, IdempotencyKey, OperationId,
    Revision, error_action, invalid, require_capability, success_action,
};

pub(super) async fn dispatch(
    request: rpc::RequestEnvelope,
    state: &ConnectionState,
    application: &BackupApplication,
    access: &AccessContext,
) -> DispatchAction {
    let capability = match request.method.as_str() {
        rpc::METHOD_BACKUPS_CREATE | rpc::METHOD_BACKUPS_CREATE_DEFAULTS => {
            rpc::CAPABILITY_BACKUPS_CREATE_V1
        }
        rpc::METHOD_BACKUPS_RESTORE | rpc::METHOD_BACKUPS_RESTORE_DEFAULTS => {
            rpc::CAPABILITY_BACKUPS_RESTORE_V1
        }
        _ => return error_action(Some(request.id), rpc::RpcError::method_not_found(), false),
    };
    if let Some(action) = require_capability(&request.id, state, capability) {
        return action;
    }
    let outcome = match request.method.as_str() {
        rpc::METHOD_BACKUPS_CREATE_DEFAULTS => {
            let Ok(params) =
                serde_json::from_value::<rpc::BackupCreateDefaultsParams>(request.params)
            else {
                return invalid(request.id);
            };
            let Ok(project_id) = app::ProjectId::parse(&params.project_id) else {
                return invalid(request.id);
            };
            return match application.create_defaults(access, project_id).await {
                Ok(value) => success_action(
                    request.id,
                    rpc::BackupCreateDefaultsResult {
                        backup_directory: value.backup_directory,
                        file_name: value.file_name,
                        options: rpc::BackupSettings {
                            compression_mode: backup_compression_to_rpc(value.compression_mode),
                            include_vpm_packages: value.include_vpm_packages,
                            include_library: value.include_library,
                        },
                    },
                    None,
                ),
                Err(source) => backup_error(request.id, source),
            };
        }
        rpc::METHOD_BACKUPS_CREATE => {
            let Ok(params) = serde_json::from_value::<rpc::BackupCreateParams>(request.params)
            else {
                return invalid(request.id);
            };
            let parsed = app::ProjectId::parse(&params.project_id)
                .ok()
                .zip(Revision::new(params.expected_revision))
                .zip(IdempotencyKey::parse(params.idempotency_key).ok());
            let Some(((project_id, revision), key)) = parsed else {
                return invalid(request.id);
            };
            application
                .create(
                    access,
                    project_id,
                    revision,
                    app::BackupCreateOptions {
                        compression_mode: params.compression_mode.map(backup_compression_from_rpc),
                        exclude_vpm_packages: params.exclude_vpm_packages,
                        include_library: params.include_library,
                        destination_path: params.destination_file,
                    },
                    key,
                )
                .await
        }
        rpc::METHOD_BACKUPS_RESTORE_DEFAULTS => {
            let Ok(params) =
                serde_json::from_value::<rpc::BackupRestoreDefaultsParams>(request.params)
            else {
                return invalid(request.id);
            };
            return match application
                .restore_defaults(access, &params.archive_path)
                .await
            {
                Ok(value) => success_action(
                    request.id,
                    rpc::BackupRestoreDefaultsResult {
                        parent_directory: value.parent_directory,
                        project_name: value.project_name,
                    },
                    None,
                ),
                Err(source) => backup_error(request.id, source),
            };
        }
        rpc::METHOD_BACKUPS_RESTORE => {
            let Ok(params) = serde_json::from_value::<rpc::BackupRestoreParams>(request.params)
            else {
                return invalid(request.id);
            };
            let Ok(key) = IdempotencyKey::parse(params.idempotency_key) else {
                return invalid(request.id);
            };
            application
                .restore(
                    access,
                    params.archive_path,
                    params.project_name,
                    params.destination_directory,
                    key,
                )
                .await
        }
        _ => return error_action(Some(request.id), rpc::RpcError::method_not_found(), false),
    };
    match outcome {
        Ok(value) => success_action(
            request.id,
            rpc::OperationAccepted {
                operation_id: value.operation_id.to_string(),
                replayed: value.replayed,
            },
            None,
        ),
        Err(source) => backup_error(request.id, source),
    }
}

pub(super) fn backup_compression_from_rpc(value: rpc::BackupCompression) -> app::BackupCompression {
    match value {
        rpc::BackupCompression::Store => app::BackupCompression::Store,
        rpc::BackupCompression::Fast => app::BackupCompression::Fast,
        rpc::BackupCompression::Level3 => app::BackupCompression::Level3,
        rpc::BackupCompression::Level5 => app::BackupCompression::Level5,
        rpc::BackupCompression::Level7 => app::BackupCompression::Level7,
        rpc::BackupCompression::Maximum => app::BackupCompression::Maximum,
    }
}

pub(super) fn backup_compression_to_rpc(value: app::BackupCompression) -> rpc::BackupCompression {
    match value {
        app::BackupCompression::Store => rpc::BackupCompression::Store,
        app::BackupCompression::Fast => rpc::BackupCompression::Fast,
        app::BackupCompression::Level3 => rpc::BackupCompression::Level3,
        app::BackupCompression::Level5 => rpc::BackupCompression::Level5,
        app::BackupCompression::Level7 => rpc::BackupCompression::Level7,
        app::BackupCompression::Maximum => rpc::BackupCompression::Maximum,
    }
}

pub(super) fn backup_error(id: String, source: app::M5BackupError) -> DispatchAction {
    let diagnostic_id = source.diagnostic_id().map(str::to_owned);
    let mut error = match source.code() {
        app::M5BackupErrorCode::InvalidInput => rpc::RpcError::invalid_request(),
        app::M5BackupErrorCode::PermissionDenied => rpc::RpcError::permission_denied(),
        app::M5BackupErrorCode::RevisionConflict => rpc::RpcError::revision_conflict(),
        app::M5BackupErrorCode::StoreUnavailable => rpc::RpcError::store_unavailable(),
        app::M5BackupErrorCode::Internal => rpc::RpcError::internal(OperationId::new().to_string()),
        _ => rpc::RpcError::backup(app::error_name(source.code())),
    };
    if diagnostic_id.is_some() {
        error.diagnostic_id = diagnostic_id;
    }
    error_action(Some(id), error, false)
}
