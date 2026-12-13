//! Apply the resource delta in the same transaction as the current version pointer.
use alcomd_application::{
    ExtensionPackageEvidence, ExtensionResources, M6Error, M6ErrorCode, PrincipalId,
};
use rusqlite::Transaction;

use super::{m3, m6::unavailable, project_templates};

pub(super) fn publish(
    tx: &Transaction<'_>,
    evidence: &ExtensionPackageEvidence,
    resources: &ExtensionResources,
    now_ms: u64,
) -> Result<(), M6Error> {
    let extension_id = &evidence.extension_id;
    let owner = PrincipalId::local_owner();
    if resources
        .repositories
        .iter()
        .map(|(_, url)| url)
        .ne(&evidence.resources.repositories)
        || resources
            .templates
            .iter()
            .map(|(key, _)| key)
            .ne(&evidence.resources.templates)
    {
        return Err(M6Error::new(M6ErrorCode::IntegrityMismatch));
    }
    m3::retire_extension_repositories(tx, &owner, extension_id, &resources.repositories, now_ms)
        .map_err(|cause| unavailable().with_source(cause))?;
    project_templates::retire_extension_templates(
        tx,
        &owner,
        extension_id,
        &resources.templates,
        now_ms,
    )
    .map_err(|cause| unavailable().with_source(cause))?;
    m3::stage_extension_repositories(tx, &owner, extension_id, &resources.repositories, now_ms)
        .map_err(|cause| unavailable().with_source(cause))?;
    project_templates::publish_extension_templates(
        tx,
        &owner,
        extension_id,
        &resources.templates,
        now_ms,
    )
    .map_err(|cause| unavailable().with_source(cause))
}

pub(super) fn withdraw(
    tx: &Transaction<'_>,
    extension_id: &str,
    now_ms: u64,
) -> Result<(), M6Error> {
    let owner = PrincipalId::local_owner();
    m3::notify_extension_repositories(tx, &owner, extension_id, now_ms)
        .map_err(|cause| unavailable().with_source(cause))?;
    project_templates::notify_extension_templates(tx, &owner, extension_id, now_ms)
        .map_err(|cause| unavailable().with_source(cause))?;
    m3::remove_extension_repositories(tx, &owner, extension_id)
        .map_err(|cause| unavailable().with_source(cause))?;
    project_templates::purge_extension_templates(tx, &owner, extension_id)
        .map_err(|cause| unavailable().with_source(cause))
}
