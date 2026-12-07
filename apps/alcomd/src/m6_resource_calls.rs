use alcomd_application::{
    ExtensionInstanceLease, ExtensionInvocationKind, ExtensionUiInvocationAuthority,
    IdempotencyKey, M3ErrorCode, ManagementErrorCode, Permission, ProjectCreateErrorCode,
    RepositorySource, canonical_extension_repository_url,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::RuntimeInner;

pub(super) async fn execute(
    inner: &RuntimeInner,
    lease: ExtensionInstanceLease,
    authority: &ExtensionUiInvocationAuthority,
    capability: &str,
    input: Value,
    action_digest: [u8; 32],
) -> Value {
    if authority.kind != ExtensionInvocationKind::InteractiveUiAction {
        return failure("extension_permission_denied");
    }
    let (field, permission) = match capability {
        "host-resources.register-repository" => ("url", Permission::RepositoriesManage),
        "host-resources.save-template" => ("archive", Permission::ProjectsManage),
        _ => return failure("extension_permission_denied"),
    };
    let Some(argument) = input
        .as_object()
        .filter(|values| values.len() == 1)
        .and_then(|values| values.get(field))
        .and_then(Value::as_str)
    else {
        return failure("invalid_argument");
    };
    let argument = if field == "url" {
        let Some(url) = canonical_extension_repository_url(argument) else {
            return failure("invalid_argument");
        };
        url
    } else if alcomd_extensions::valid_resource_archive_path(argument) {
        argument.to_owned()
    } else {
        return failure("invalid_argument");
    };
    let Some(apps) = inner
        .applications
        .lock()
        .ok()
        .and_then(|apps| apps.upgrade())
    else {
        return failure("unavailable");
    };
    let key = match key_for(&lease, authority, capability, &argument, action_digest) {
        Ok(key) => key,
        Err(error) => return error,
    };
    let action = match inner
        .store
        .authorize_ordinary_resource_action(lease, authority.clone(), permission)
        .await
    {
        Ok(action) => action,
        Err(error) => {
            return failure(match error.code {
                ManagementErrorCode::ScopeDenied => "extension_scope_denied",
                ManagementErrorCode::PermissionDenied => "extension_permission_denied",
                ManagementErrorCode::LeaseExpired | ManagementErrorCode::LeaseRevoked => {
                    "extension_instance_stale"
                }
                ManagementErrorCode::Cancelled => "cancelled",
                _ => "unavailable",
            });
        }
    };
    if field == "url" {
        let source = RepositorySource::Remote { url: argument };
        return match action
            .run(
                apps.m3
                    .register_repository(&authority.client_access, source, key),
            )
            .await
        {
            Ok(result) => json!({
                "repositoryId": result.value.repository_id.to_string(),
                "replayed": result.replayed,
            }),
            Err(error) => failure(match error.code() {
                M3ErrorCode::PermissionDenied => "extension_permission_denied",
                M3ErrorCode::IdempotencyConflict | M3ErrorCode::RepositoryAlreadyRegistered => {
                    "conflict"
                }
                M3ErrorCode::RepositoryDocumentTooLarge => "extension_resource_limit",
                M3ErrorCode::InvalidInput
                | M3ErrorCode::RepositorySourceInvalid
                | M3ErrorCode::RepositoryDocumentInvalid => "invalid_argument",
                M3ErrorCode::StoreUnavailable | M3ErrorCode::Internal => "write_outcome_unknown",
                _ => "unavailable",
            }),
        };
    }

    let package_path = action.package_path.clone();
    let package_digest = action.package_digest;
    let archive = match tokio::task::spawn_blocking(move || {
        alcomd_extensions::open_verified_ordinary_archive(&package_path, &package_digest, &argument)
    })
    .await
    {
        Ok(Ok(archive)) => archive,
        Ok(Err(_)) => return failure("invalid_argument"),
        Err(_) => return failure("unavailable"),
    };
    match action
        .run(apps.project_create.save_verified_extension_template(
            &authority.client_access,
            archive,
            key,
        ))
        .await
    {
        Ok(result) => json!({
            "operationId": result.operation_id.to_string(),
            "replayed": result.replayed,
        }),
        Err(error) => failure(match error.code() {
            ProjectCreateErrorCode::PermissionDenied => "extension_permission_denied",
            ProjectCreateErrorCode::InvalidInput => "invalid_argument",
            ProjectCreateErrorCode::IdempotencyConflict
            | ProjectCreateErrorCode::TemplateConflict => "conflict",
            ProjectCreateErrorCode::StoreUnavailable | ProjectCreateErrorCode::Internal => {
                "write_outcome_unknown"
            }
            _ => "unavailable",
        }),
    }
}

fn key_for(
    lease: &ExtensionInstanceLease,
    authority: &ExtensionUiInvocationAuthority,
    capability: &str,
    argument: &str,
    action_digest: [u8; 32],
) -> Result<IdempotencyKey, Value> {
    let mut digest = Sha256::new();
    digest.update(b"ALCOMD-EXT-ORDINARY-RESOURCE-V1\0");
    for value in [
        lease.extension_id.as_str(),
        authority.session_id.as_str(),
        capability,
        argument,
    ] {
        let count = u32::try_from(value.len()).map_err(|_| failure("invalid_argument"))?;
        digest.update(count.to_le_bytes());
        digest.update(value.as_bytes());
    }
    digest.update(authority.snapshot_revision.to_le_bytes());
    digest.update(action_digest);
    let digest: [u8; 32] = digest.finalize().into();
    IdempotencyKey::parse(alcomd_application::encode_hex(&digest))
        .map_err(|_| failure("unavailable"))
}

fn failure(code: &str) -> Value {
    json!({ "error": { "code": code } })
}
