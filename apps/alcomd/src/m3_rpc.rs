use alcomd_application as app;
use alcomd_protocol as rpc;

use super::{
    AccessContext, ConnectionState, DispatchAction, IdempotencyKey, M3ReadApplication, OperationId,
    ProjectDiscoveryApplication, Revision, error_action, invalid, require_capability,
    success_action,
};

macro_rules! require {
    ($request:ident, $state:ident, $capability:expr) => {
        if let Some(action) = require_capability(&$request.id, $state, $capability) {
            return action;
        }
    };
}

macro_rules! parse {
    ($request:ident) => {
        match serde_json::from_value($request.params) {
            Ok(value) => value,
            Err(_) => return invalid($request.id),
        }
    };
}

macro_rules! key {
    ($request:ident, $value:expr) => {
        match IdempotencyKey::parse($value) {
            Ok(value) => value,
            Err(_) => return invalid($request.id),
        }
    };
}

pub(super) async fn refresh_all_projects(
    request: rpc::RequestEnvelope,
    state: &ConnectionState,
    application: &M3ReadApplication,
    discovery: &ProjectDiscoveryApplication,
    access: &AccessContext,
) -> DispatchAction {
    require!(request, state, rpc::CAPABILITY_PROJECTS_REGISTRY_V1);
    let params: rpc::ProjectRefreshAllParams = parse!(request);
    let key = key!(request, params.idempotency_key);
    match application
        .refresh_all_projects(access, key, discovery)
        .await
    {
        Ok((summary, replayed)) => success_action(
            request.id,
            rpc::ProjectRefreshAllResult {
                updated: summary.updated,
                unchanged: summary.unchanged,
                failed: summary.failed,
                failures: summary
                    .failures
                    .into_iter()
                    .map(|(id, code)| rpc::ProjectRefreshFailure {
                        project_id: id.to_string(),
                        code: m3_code(code).to_owned(),
                    })
                    .collect(),
                registered: summary.registered,
                discovery_incomplete: summary.discovery_incomplete,
                replayed,
            },
            None,
        ),
        Err(error) => m3_error(request.id, error),
    }
}

pub(super) async fn dispatch(
    request: rpc::RequestEnvelope,
    state: &ConnectionState,
    application: &M3ReadApplication,
    access: &AccessContext,
) -> DispatchAction {
    match request.method.as_str() {
        rpc::METHOD_PROJECTS_LIST => {
            require!(request, state, rpc::CAPABILITY_PROJECTS_READ_V1);
            let params: rpc::ProjectsListParams = parse!(request);
            let cursor = match params.cursor.map(project_cursor).transpose() {
                Ok(value) => value,
                Err(()) => return invalid(request.id),
            };
            let limit = params.limit.unwrap_or(100);
            let result = if let Some(view) = params.view {
                application
                    .list_project_view(
                        access,
                        cursor,
                        limit,
                        project_list_view(view),
                        params.expected_view_sequence,
                    )
                    .await
                    .map(|value| (value.page, Some(value.sequence)))
            } else {
                if params.expected_view_sequence.is_some() {
                    return invalid(request.id);
                }
                application
                    .list_projects(access, cursor, limit)
                    .await
                    .map(|page| (page, None))
            };
            match result {
                Ok((page, view_sequence)) => success_action(
                    request.id,
                    rpc::ProjectsListResult {
                        projects: page
                            .projects
                            .into_iter()
                            .map(|project| {
                                let directory_state =
                                    page.directory_states.get(&project.project_id).copied();
                                let mut snapshot = project_record(project);
                                snapshot.directory_state =
                                    directory_state.map(project_directory_state);
                                snapshot
                            })
                            .collect(),
                        next_cursor: page.next_cursor.map(project_registry_cursor),
                        view_sequence,
                    },
                    None,
                ),
                Err(error) => m3_error(request.id, error),
            }
        }
        rpc::METHOD_PROJECTS_GET => {
            require!(request, state, rpc::CAPABILITY_PROJECTS_READ_V1);
            let params: rpc::ProjectIdParams = parse!(request);
            let id = match app::ProjectId::parse(&params.project_id) {
                Ok(value) => value,
                Err(_) => return invalid(request.id),
            };
            match application.get_project(access, id).await {
                Ok(value) => success_action(
                    request.id,
                    rpc::ProjectResult {
                        project: {
                            let mut snapshot = project_record(value.project);
                            snapshot.directory_state =
                                Some(project_directory_state(value.directory_state));
                            snapshot
                        },
                    },
                    None,
                ),
                Err(error) => m3_error(request.id, error),
            }
        }
        rpc::METHOD_PROJECTS_SET_FAVORITE => {
            require!(request, state, rpc::CAPABILITY_PROJECTS_REGISTRY_V1);
            let params: rpc::ProjectSetFavoriteParams = parse!(request);
            let parsed = app::ProjectId::parse(&params.project_id)
                .ok()
                .zip(Revision::new(params.expected_revision))
                .zip(IdempotencyKey::parse(params.idempotency_key).ok());
            let Some(((id, expected), key)) = parsed else {
                return invalid(request.id);
            };
            match application
                .set_project_favorite(access, id, params.favorite, expected, key)
                .await
            {
                Ok(value) => {
                    let project = application.project_directory_view(value.value).await;
                    success_action(
                        request.id,
                        rpc::ProjectWriteResult {
                            project: project_directory_record(project),
                            replayed: value.replayed,
                        },
                        None,
                    )
                }
                Err(error) => m3_error(request.id, error),
            }
        }
        rpc::METHOD_PROJECTS_UNREGISTER => {
            require!(request, state, rpc::CAPABILITY_PROJECTS_REGISTRY_V1);
            let params: rpc::ProjectMutationParams = parse!(request);
            let (id, expected, key) = match project_mutation(&params) {
                Ok(value) => value,
                Err(()) => return invalid(request.id),
            };
            match application
                .unregister_project(access, id, expected, key)
                .await
            {
                Ok(value) => success_action(
                    request.id,
                    rpc::ProjectUnregisterResult {
                        project_id: value.id.to_string(),
                        revision: value.revision.get(),
                        unregistered: true,
                        replayed: value.replayed,
                    },
                    None,
                ),
                Err(error) => m3_error(request.id, error),
            }
        }
        rpc::METHOD_REPOSITORIES_INSPECT => {
            require!(request, state, rpc::CAPABILITY_REPOSITORIES_READ_V1);
            let params: rpc::RepositoryInspectParams = parse!(request);
            let source = repository_source(params.source);
            match application
                .inspect_repository(
                    access,
                    source,
                    params.credentials.map(repository_credentials),
                )
                .await
            {
                Ok((value, id)) => success_action(
                    request.id,
                    rpc::RepositoryInspectResult {
                        preview_id: id.map(|id| id.to_string()),
                        repository: repository_observation(value),
                    },
                    None,
                ),
                Err(error) => m3_error(request.id, error),
            }
        }
        rpc::METHOD_REPOSITORIES_LIST => {
            require!(request, state, rpc::CAPABILITY_REPOSITORIES_READ_V1);
            let params: rpc::RegistryListParams = parse!(request);
            let cursor = match params.cursor.map(repository_cursor).transpose() {
                Ok(value) => value,
                Err(()) => return invalid(request.id),
            };
            match application
                .list_repositories(access, cursor, params.limit.unwrap_or(100))
                .await
            {
                Ok(page) => match repository_list_page(access, page) {
                    Ok(page) => success_action(request.id, page, None),
                    Err(error) => m3_error(request.id, error),
                },
                Err(error) => m3_error(request.id, error),
            }
        }
        rpc::METHOD_REPOSITORIES_GET => {
            require!(request, state, rpc::CAPABILITY_REPOSITORIES_READ_V1);
            let params: rpc::RepositoryIdParams = parse!(request);
            let id = match app::RepositoryId::parse(&params.repository_id) {
                Ok(value) => value,
                Err(_) => return invalid(request.id),
            };
            match application.get_repository(access, id).await {
                Ok(value) => success_action(
                    request.id,
                    rpc::RepositoryResult {
                        repository: repository_record(access, value),
                    },
                    None,
                ),
                Err(error) => m3_error(request.id, error),
            }
        }
        rpc::METHOD_REPOSITORIES_LIST_PACKAGES => {
            require!(request, state, rpc::CAPABILITY_REPOSITORIES_READ_V1);
            let params: rpc::RepositoryPackagesParams = parse!(request);
            let id = match app::RepositoryId::parse(&params.repository_id) {
                Ok(value) => value,
                Err(_) => return invalid(request.id),
            };
            let cursor = params.cursor.map(|value| app::PackageCursor {
                package_id: value.package_id,
                version: value.version,
            });
            match application
                .list_repository_packages(access, id, cursor, params.limit.unwrap_or(100))
                .await
            {
                Ok(page) => match repository_packages_page(page) {
                    Ok(page) => success_action(request.id, page, None),
                    Err(error) => m3_error(request.id, error),
                },
                Err(error) => m3_error(request.id, error),
            }
        }
        rpc::METHOD_REPOSITORIES_REGISTER => {
            require!(request, state, rpc::CAPABILITY_REPOSITORIES_REGISTRY_V1);
            let params: rpc::RepositoryRegisterParams = parse!(request);
            let key = key!(request, params.idempotency_key);
            let Ok(preview_id) = OperationId::parse(&params.preview_id) else {
                return invalid(request.id);
            };
            match application
                .register_repository_preview(access, preview_id, key)
                .await
            {
                Ok(value) => success_action(
                    request.id,
                    rpc::RepositoryWriteResult {
                        repository: repository_record(access, value.value),
                        replayed: value.replayed,
                    },
                    None,
                ),
                Err(error) => m3_error(request.id, error),
            }
        }
        rpc::METHOD_REPOSITORIES_REFRESH_ALL => {
            require!(request, state, rpc::CAPABILITY_REPOSITORIES_REGISTRY_V1);
            let params: rpc::RepositoryRefreshAllParams = parse!(request);
            if params.idempotency_key.len() > 64 {
                return invalid(request.id);
            }
            let key = key!(request, params.idempotency_key);
            match application.refresh_all_repositories(access, key).await {
                Ok(outcomes) => {
                    let items = outcomes
                        .into_iter()
                        .map(|(repository_id, outcome)| {
                            let repository_id = repository_id.to_string();
                            match outcome {
                                Ok(()) => {
                                    rpc::RepositoryRefreshAllItem::Refreshed { repository_id }
                                }
                                Err(code) => rpc::RepositoryRefreshAllItem::Failed {
                                    repository_id,
                                    code: m3_code(code).into(),
                                },
                            }
                        })
                        .collect();
                    success_action(request.id, rpc::RepositoryRefreshAllResult { items }, None)
                }
                Err(error) => m3_error(request.id, error),
            }
        }
        rpc::METHOD_REPOSITORIES_REFRESH => {
            require!(request, state, rpc::CAPABILITY_REPOSITORIES_REGISTRY_V1);
            let params: rpc::RepositoryMutationParams = parse!(request);
            let (id, expected, key) = match repository_mutation(&params) {
                Ok(value) => value,
                Err(()) => return invalid(request.id),
            };
            match application
                .refresh_repository(access, id, expected, key)
                .await
            {
                Ok(value) => success_action(
                    request.id,
                    rpc::RepositoryWriteResult {
                        repository: repository_record(access, value.value),
                        replayed: value.replayed,
                    },
                    None,
                ),
                Err(error) => m3_error(request.id, error),
            }
        }
        rpc::METHOD_REPOSITORIES_UNREGISTER => {
            require!(request, state, rpc::CAPABILITY_REPOSITORIES_REGISTRY_V1);
            let params: rpc::RepositoryMutationParams = parse!(request);
            let (id, expected, key) = match repository_mutation(&params) {
                Ok(value) => value,
                Err(()) => return invalid(request.id),
            };
            match application
                .unregister_repository(access, id, expected, key)
                .await
            {
                Ok(value) => success_action(
                    request.id,
                    rpc::RepositoryUnregisterResult {
                        repository_id: value.id.to_string(),
                        revision: value.revision.get(),
                        unregistered: true,
                        replayed: value.replayed,
                    },
                    None,
                ),
                Err(error) => m3_error(request.id, error),
            }
        }
        rpc::METHOD_REPOSITORIES_SET_CREDENTIALS => {
            require!(request, state, rpc::CAPABILITY_REPOSITORIES_REGISTRY_V1);
            let params: rpc::RepositorySetCredentialsParams = parse!(request);
            let key = key!(request, params.idempotency_key);
            let Ok(id) = app::RepositoryId::parse(&params.repository_id) else {
                return invalid(request.id);
            };
            let Some(expected) = app::Revision::new(params.expected_revision) else {
                return invalid(request.id);
            };
            match application
                .set_repository_credentials(
                    access,
                    id,
                    expected,
                    params.credentials.map(repository_credentials),
                    key,
                )
                .await
            {
                Ok(value) => success_action(
                    request.id,
                    rpc::RepositoryWriteResult {
                        repository: repository_record(access, value.value),
                        replayed: value.replayed,
                    },
                    None,
                ),
                Err(error) => m3_error(request.id, error),
            }
        }
        rpc::METHOD_REPOSITORIES_MOVE => {
            require!(request, state, rpc::CAPABILITY_REPOSITORIES_REGISTRY_V1);
            let params: rpc::RepositoryMoveParams = parse!(request);
            let key = key!(request, params.idempotency_key);
            let (Ok(id), Ok(before)) = (
                app::RepositoryId::parse(&params.repository_id),
                params
                    .before_repository_id
                    .as_deref()
                    .map(app::RepositoryId::parse)
                    .transpose(),
            ) else {
                return invalid(request.id);
            };
            let movement = app::RepositoryMove {
                id,
                before,
                expected_order_fingerprint: params.expected_order_fingerprint,
            };
            match application.move_repository(access, movement, key).await {
                Ok(result) => success_action(
                    request.id,
                    rpc::RepositoryMoveResult {
                        changed: result.changed,
                        replayed: result.replayed,
                    },
                    None,
                ),
                Err(error) => m3_error(request.id, error),
            }
        }
        rpc::METHOD_REPOSITORIES_SET_DISPLAY_NAME => {
            require!(request, state, rpc::CAPABILITY_REPOSITORIES_REGISTRY_V1);
            let params: rpc::RepositorySetDisplayNameParams = parse!(request);
            let key = key!(request, params.idempotency_key);
            let Ok(id) = app::RepositoryId::parse(&params.repository_id) else {
                return invalid(request.id);
            };
            let Some(expected) = app::Revision::new(params.expected_revision) else {
                return invalid(request.id);
            };
            match application
                .set_repository_display_name(access, id, expected, params.display_name, key)
                .await
            {
                Ok(value) => success_action(
                    request.id,
                    rpc::RepositoryWriteResult {
                        repository: repository_record(access, value.value),
                        replayed: value.replayed,
                    },
                    None,
                ),
                Err(error) => m3_error(request.id, error),
            }
        }
        _ => error_action(Some(request.id), rpc::RpcError::method_not_found(), false),
    }
}

pub(super) async fn initialize_vpm(
    request: rpc::RequestEnvelope,
    state: &ConnectionState,
    application: &M3ReadApplication,
    unity: &super::M5UnityApplication,
    access: &AccessContext,
) -> DispatchAction {
    require!(request, state, rpc::CAPABILITY_PROJECTS_INITIALIZE_VPM_V1);
    let params: rpc::ProjectMutationParams = parse!(request);
    let (id, expected, key) = match project_mutation(&params) {
        Ok(value) => value,
        Err(()) => return invalid(request.id),
    };
    match application
        .initialize_vpm(access, id, expected, key, unity)
        .await
    {
        Ok(value) => {
            let project = application.project_directory_view(value.value).await;
            success_action(
                request.id,
                rpc::ProjectWriteResult {
                    project: project_directory_record(project),
                    replayed: value.replayed,
                },
                None,
            )
        }
        Err(error) => m3_error(request.id, error),
    }
}

fn repository_source(value: rpc::RepositorySource) -> app::RepositorySource {
    match value {
        rpc::RepositorySource::Local { path } => app::RepositorySource::Local { path },
        rpc::RepositorySource::Remote { url } => app::RepositorySource::Remote { url },
    }
}

fn repository_credentials(value: rpc::RepositoryCredentials) -> app::RepositoryCredentials {
    app::RepositoryCredentials {
        headers: value.headers,
    }
}

fn project_mutation(
    value: &rpc::ProjectMutationParams,
) -> Result<(app::ProjectId, Revision, IdempotencyKey), ()> {
    Ok((
        app::ProjectId::parse(&value.project_id).map_err(|_| ())?,
        Revision::new(value.expected_revision).ok_or(())?,
        IdempotencyKey::parse(value.idempotency_key.clone()).map_err(|_| ())?,
    ))
}

fn repository_mutation(
    value: &rpc::RepositoryMutationParams,
) -> Result<(app::RepositoryId, Revision, IdempotencyKey), ()> {
    Ok((
        app::RepositoryId::parse(&value.repository_id).map_err(|_| ())?,
        Revision::new(value.expected_revision).ok_or(())?,
        IdempotencyKey::parse(value.idempotency_key.clone()).map_err(|_| ())?,
    ))
}

fn project_cursor(
    value: rpc::ProjectRegistryCursor,
) -> Result<app::RegistryCursor<app::ProjectId>, ()> {
    Ok(app::RegistryCursor {
        registered_at_ms: value.registered_at_ms,
        id: app::ProjectId::parse(&value.id).map_err(|_| ())?,
    })
}

pub(super) fn repository_cursor(value: rpc::RegistryCursor) -> Result<app::RepositoryCursor, ()> {
    Ok(app::RepositoryCursor {
        registered_at_ms: value.registered_at_ms,
        id: app::RepositoryId::parse(&value.id).map_err(|_| ())?,
        order_fingerprint: value.order_fingerprint,
    })
}

pub(super) fn repository_cursor_to_rpc(value: app::RepositoryCursor) -> rpc::RegistryCursor {
    rpc::RegistryCursor {
        registered_at_ms: value.registered_at_ms,
        id: value.id.to_string(),
        order_fingerprint: value.order_fingerprint,
    }
}

fn project_registry_cursor(
    value: app::RegistryCursor<app::ProjectId>,
) -> rpc::ProjectRegistryCursor {
    rpc::ProjectRegistryCursor {
        registered_at_ms: value.registered_at_ms,
        id: value.id.to_string(),
    }
}

fn project_directory_state(value: app::ProjectDirectoryState) -> rpc::ProjectDirectoryState {
    match value {
        app::ProjectDirectoryState::Available => rpc::ProjectDirectoryState::Available,
        app::ProjectDirectoryState::Missing => rpc::ProjectDirectoryState::Missing,
        app::ProjectDirectoryState::Unavailable => rpc::ProjectDirectoryState::Unavailable,
    }
}

fn project_directory_record(value: app::ProjectDirectoryView) -> rpc::ProjectSnapshot {
    let mut snapshot = project_record(value.project);
    snapshot.directory_state = Some(project_directory_state(value.directory_state));
    snapshot
}

pub(super) fn project_record(value: app::ProjectRecord) -> rpc::ProjectSnapshot {
    project_snapshot(
        Some(value.project_id.to_string()),
        Some(value.registered_at_ms),
        value.last_modified_at_ms,
        value.observation,
        Some(value.revision.get()),
        Some(value.content_revision.get()),
        Some(value.favorite),
    )
}

fn project_snapshot(
    project_id: Option<String>,
    registered_at_ms: Option<u64>,
    last_modified_at_ms: Option<u64>,
    value: app::ProjectObservation,
    revision: Option<u64>,
    content_revision: Option<u64>,
    favorite: Option<bool>,
) -> rpc::ProjectSnapshot {
    rpc::ProjectSnapshot {
        project_id,
        registered_at_ms,
        last_modified_at_ms,
        display_name: app::project_display_name(&value.root_path).map(str::to_owned),
        root_path: value.root_path,
        directory_state: None,
        project_type: project_type(value.project_type),
        unity_version: value.unity_version,
        unity_revision: value.unity_revision,
        vpm_manifest: manifest(value.vpm_manifest),
        upm_manifest: manifest(value.upm_manifest),
        direct_dependencies: value
            .direct_dependencies
            .into_iter()
            .map(dependency)
            .collect(),
        locked_dependencies: value
            .locked_dependencies
            .into_iter()
            .map(dependency)
            .collect(),
        issues: value.issues.into_iter().map(issue).collect(),
        revision,
        content_revision,
        favorite,
    }
}

fn project_list_view(value: rpc::ProjectListView) -> app::ProjectListView {
    use app::ProjectListSort as A;
    use rpc::ProjectListSort as R;
    let sort = match value.sort {
        R::Name => A::Name,
        R::Type => A::Type,
        R::Unity => A::Unity,
        R::Added => A::Added,
        R::Modified => A::Modified,
    };
    app::ProjectListView {
        search: value.search,
        sort,
        descending: value.descending,
    }
}

fn project_type(value: app::ProjectType) -> rpc::ProjectType {
    use app::ProjectType as A;
    use rpc::ProjectType as R;
    match value {
        A::Avatars => R::Avatars,
        A::Worlds => R::Worlds,
        A::VpmStarter => R::VpmStarter,
        A::UpmAvatars => R::UpmAvatars,
        A::UpmWorlds => R::UpmWorlds,
        A::UpmStarter => R::UpmStarter,
        A::LegacySdk2 => R::LegacySdk2,
        A::LegacyWorlds => R::LegacyWorlds,
        A::LegacyAvatars => R::LegacyAvatars,
        A::Unknown => R::Unknown,
    }
}

fn manifest(value: app::ManifestState) -> rpc::ManifestState {
    match value {
        app::ManifestState::Missing => rpc::ManifestState::Missing,
        app::ManifestState::Valid => rpc::ManifestState::Valid,
    }
}

fn dependency(value: app::DependencyIdentity) -> rpc::DependencyIdentity {
    rpc::DependencyIdentity {
        package_id: value.package_id,
        value: value.value,
    }
}

fn issue(value: app::ReadIssue) -> rpc::ReadIssue {
    rpc::ReadIssue {
        code: value.code,
        component: value.component,
        item: value.item,
        line: value.line,
        column: value.column,
    }
}

fn repository_observation(value: app::RepositoryObservation) -> rpc::RepositorySnapshot {
    repository_snapshot(None, value.into(), None, false, None)
}

// Reserve up to 130 added MCP underscores for each of 1,000 package rows, plus
// the envelope and escaped cursor. Repository rows incur less field-name growth.
const PAGE_ROW_BYTES: usize = rpc::MAX_MCP_TOOL_DATA_BYTES - 160 * 1024;

fn append_page_row<T: serde::Serialize>(
    items: &mut Vec<T>,
    row: T,
    remaining: &mut usize,
) -> Result<bool, app::M3Error> {
    let internal = || app::M3Error::new(app::M3ErrorCode::Internal);
    let bytes = serde_json::to_vec(&row).map_err(|_| internal())?.len() + 1;
    if bytes > *remaining {
        return if items.is_empty() {
            Err(internal())
        } else {
            Ok(false)
        };
    }
    *remaining -= bytes;
    items.push(row);
    Ok(true)
}

fn repository_list_page(
    access: &app::AccessContext,
    page: app::RepositoryPage,
) -> Result<rpc::RepositoriesListResult, app::M3Error> {
    let mut remaining = PAGE_ROW_BYTES;
    let mut repositories = Vec::new();
    let mut previous = None;
    let mut next_cursor = page.next_cursor;
    for record in page.repositories {
        let registered_at_ms = record.registered_at_ms;
        let id = record.repository_id;
        if !append_page_row(
            &mut repositories,
            repository_record(access, record),
            &mut remaining,
        )? {
            next_cursor = previous.map(|(id, registered_at_ms)| app::RepositoryCursor {
                registered_at_ms,
                id,
                order_fingerprint: page.order_fingerprint.clone(),
            });
            break;
        }
        previous = Some((id, registered_at_ms));
    }
    Ok(rpc::RepositoriesListResult {
        order_fingerprint: page.order_fingerprint,
        repositories,
        next_cursor: next_cursor.map(repository_cursor_to_rpc),
    })
}

fn repository_packages_page(
    page: app::PackagePage,
) -> Result<rpc::RepositoryPackagesResult, app::M3Error> {
    let mut remaining = PAGE_ROW_BYTES;
    let mut packages = Vec::new();
    let mut next_cursor = page.next_cursor.map(|value| rpc::PackageCursor {
        package_id: value.package_id,
        version: value.version,
    });
    for value in page.packages {
        if !append_page_row(&mut packages, package(value), &mut remaining)? {
            next_cursor = packages.last().map(|item| rpc::PackageCursor {
                package_id: item.package_id.clone(),
                version: item.version.clone(),
            });
            break;
        }
    }
    Ok(rpc::RepositoryPackagesResult {
        packages,
        next_cursor,
    })
}

fn repository_record(
    access: &app::AccessContext,
    value: impl Into<app::RepositoryRefreshReceipt>,
) -> rpc::RepositorySnapshot {
    let value = value.into();
    let actions = rpc::RepositoryActions {
        can_remove: app::can_remove_repository(access, &value.origin),
        can_edit_authentication: app::can_edit_repository_authentication(
            access,
            &value.origin,
            &value.observation.source,
        ),
    };
    let mut snapshot = repository_snapshot(
        Some(value.repository_id.to_string()),
        value.observation,
        Some(value.revision.get()),
        value.credentials_configured,
        value.display_name,
    );
    snapshot.origin = resource_origin(value.origin);
    snapshot.actions = Some(actions);
    snapshot
}

pub(super) fn resource_origin(origin: app::ResourceOrigin) -> rpc::ResourceOrigin {
    match origin {
        app::ResourceOrigin::UserAdded => rpc::ResourceOrigin::UserAdded,
        app::ResourceOrigin::Intrinsic { provider } => rpc::ResourceOrigin::Intrinsic {
            provider: match provider {
                app::ResourceProvider::Core => rpc::ResourceProvider::Core,
                app::ResourceProvider::Extension { extension_id } => {
                    rpc::ResourceProvider::Extension { extension_id }
                }
            },
        },
    }
}

pub(super) fn repository_snapshot(
    repository_id: Option<String>,
    value: app::RepositoryMetadata,
    revision: Option<u64>,
    credentials_configured: bool,
    display_name: Option<String>,
) -> rpc::RepositorySnapshot {
    rpc::RepositorySnapshot {
        repository_id,
        source: match value.source {
            app::RepositorySource::Local { path } => rpc::RepositorySource::Local { path },
            app::RepositorySource::Remote { url } => rpc::RepositorySource::Remote { url },
        },
        declared_id: value.declared_id,
        name: value.name,
        display_name,
        description: value.description,
        localizations: value
            .localizations
            .into_iter()
            .map(|(locale, text)| {
                (
                    locale,
                    rpc::RepositoryLocalization {
                        name: text.name,
                        description: text.description,
                    },
                )
            })
            .collect(),
        declared_url: value.declared_url,
        issues: value.issues.into_iter().map(issue).collect(),
        revision,
        refreshed_at_ms: value.refreshed_at_ms,
        credentials_configured,
        origin: rpc::ResourceOrigin::UserAdded,
        actions: None,
    }
}

fn package(value: app::RepositoryPackageVersion) -> rpc::RepositoryPackageVersion {
    let prerelease = alcomd_vpm::classify_prerelease(&value.version);
    rpc::RepositoryPackageVersion {
        package_id: value.package_id,
        version: value.version,
        display_name: value.display_name,
        description: value.description,
        localizations: value
            .presentation
            .into_iter()
            .flat_map(|presentation| presentation.localizations)
            .map(|(locale, text)| {
                (
                    locale,
                    rpc::PackageLocalization {
                        display_name: text.display_name,
                        description: text.description,
                    },
                )
            })
            .collect(),
        yanked: value.yanked,
        unity: value.unity,
        prerelease,
        links: value.links.map(|links| rpc::RepositoryPackageLinks {
            documentation: links
                .documentation
                .map(|url| rpc::RepositoryPackageLink { url }),
            changelog: links
                .changelog
                .map(|url| rpc::RepositoryPackageLink { url }),
        }),
    }
}

pub(super) fn m3_error(id: String, error: app::M3Error) -> DispatchAction {
    use app::M3ErrorCode as C;
    let rpc_error = match error.code() {
        C::OperationCancelled => rpc::RpcError::operation_cancelled(),
        C::PermissionDenied => rpc::RpcError::permission_denied(),
        C::RevisionConflict => rpc::RpcError::revision_conflict(),
        C::IdempotencyConflict => rpc::RpcError::idempotency_conflict(),
        C::InvalidInput => rpc::RpcError::invalid_request(),
        C::StoreUnavailable => rpc::RpcError::store_unavailable(),
        C::Internal => rpc::RpcError::internal(OperationId::new().to_string()),
        C::UnityProjectRunning | C::UnityLaunchStateUncertain => {
            rpc::RpcError::unity(m3_code(error.code()))
        }
        code => rpc::RpcError::m3_resource(m3_code(code)),
    };
    error_action(Some(id), rpc_error, false)
}

pub(super) fn m3_code(code: app::M3ErrorCode) -> &'static str {
    use app::M3ErrorCode as C;
    match code {
        C::OperationCancelled => rpc::error_code::OPERATION_CANCELLED,
        C::PathEncodingUnsupported => rpc::error_code::PATH_ENCODING_UNSUPPORTED,
        C::ProjectNotFound => rpc::error_code::PROJECT_NOT_FOUND,
        C::ProjectNotRegistered => rpc::error_code::PROJECT_NOT_REGISTERED,
        C::ProjectAlreadyRegistered => rpc::error_code::PROJECT_ALREADY_REGISTERED,
        C::ProjectInaccessible => rpc::error_code::PROJECT_INACCESSIBLE,
        C::ProjectVersionMissing => rpc::error_code::PROJECT_VERSION_MISSING,
        C::ProjectVersionInvalid => rpc::error_code::PROJECT_VERSION_INVALID,
        C::ProjectManifestInvalid => rpc::error_code::PROJECT_MANIFEST_INVALID,
        C::UnityProjectRunning => rpc::error_code::UNITY_PROJECT_RUNNING,
        C::UnityLaunchStateUncertain => rpc::error_code::UNITY_LAUNCH_STATE_UNCERTAIN,
        C::RepositoryNotFound => rpc::error_code::REPOSITORY_NOT_FOUND,
        C::RepositoryNotRegistered => rpc::error_code::REPOSITORY_NOT_REGISTERED,
        C::RepositoryAlreadyRegistered => rpc::error_code::REPOSITORY_ALREADY_REGISTERED,
        C::RepositorySourceInvalid => rpc::error_code::REPOSITORY_SOURCE_INVALID,
        C::RepositoryInaccessible => rpc::error_code::REPOSITORY_INACCESSIBLE,
        C::RepositoryUnavailable => rpc::error_code::REPOSITORY_UNAVAILABLE,
        C::RepositoryDocumentInvalid => rpc::error_code::REPOSITORY_DOCUMENT_INVALID,
        C::RepositoryDocumentTooLarge => rpc::error_code::REPOSITORY_DOCUMENT_TOO_LARGE,
        C::RepositoryCredentialsUnsupported => rpc::error_code::REPOSITORY_CREDENTIALS_UNSUPPORTED,
        C::InvalidInput => rpc::error_code::INVALID_REQUEST,
        C::RevisionConflict => rpc::error_code::REVISION_CONFLICT,
        C::IdempotencyConflict => rpc::error_code::IDEMPOTENCY_CONFLICT,
        C::PermissionDenied => rpc::error_code::PERMISSION_DENIED,
        C::StoreUnavailable => rpc::error_code::STORE_UNAVAILABLE,
        C::Internal => rpc::error_code::INTERNAL_ERROR,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use app::M3ReadAdapter;

    #[test]
    fn repository_list_page_preserves_the_order_binding_when_split() {
        let url = format!("https://example.test/{}", "x".repeat(7_000));
        let records = (0..100)
            .map(|registered_at_ms| {
                let repository_id = app::RepositoryId::new();
                app::RepositoryRecord {
                    repository_id,
                    origin: app::ResourceOrigin::UserAdded,
                    observation: app::RepositoryObservation {
                        source: app::RepositorySource::Remote { url: url.clone() },
                        source_identity_key: Vec::new(),
                        declared_id: None,
                        name: None,
                        description: Some("a".repeat(15_000)),
                        localizations: [(
                            "ja-JP".to_owned(),
                            app::RepositoryLocalization {
                                name: None,
                                description: Some("b".repeat(15_000)),
                            },
                        )]
                        .into(),
                        declared_url: Some(url.clone()),
                        issues: Vec::new(),
                        packages: Vec::new(),
                        validators: Default::default(),
                        refreshed_at_ms: 1,
                    },
                    display_name: None,
                    revision: app::Revision::INITIAL,
                    registered_at_ms,
                    credentials_configured: false,
                    resolver_indexed: false,
                }
            })
            .collect::<Vec<_>>();
        let fingerprint = app::repository_order_fingerprint(
            records
                .iter()
                .map(|record| record.repository_id.to_string()),
        );
        let owner = app::AccessContext::local_owner();
        let first = repository_list_page(
            &owner,
            app::RepositoryPage {
                order_fingerprint: fingerprint.clone(),
                repositories: records.clone(),
                next_cursor: None,
            },
        )
        .expect("bounded localized repository page");
        let received = first.repositories.len();
        assert!((1..records.len()).contains(&received));
        let cursor = first.next_cursor.as_ref().expect("continuation cursor");
        assert_eq!(cursor.id, records[received - 1].repository_id.to_string());
        assert_eq!(
            cursor.registered_at_ms,
            records[received - 1].registered_at_ms
        );
        assert_eq!(cursor.order_fingerprint, fingerprint);

        let second = repository_list_page(
            &owner,
            app::RepositoryPage {
                order_fingerprint: fingerprint,
                repositories: records[received..].to_vec(),
                next_cursor: None,
            },
        )
        .expect("remaining localized repositories");
        assert_eq!(
            second.repositories[0].repository_id.as_deref(),
            Some(records[received].repository_id.to_string().as_str())
        );
        assert_eq!(received + second.repositories.len(), records.len());
        assert!(second.next_cursor.is_none());
    }

    #[test]
    fn repository_package_page_keeps_localizations_and_resumes_after_the_last_item() {
        let records = (0..100)
            .map(|index| app::RepositoryPackageVersion {
                presentation: Some(app::PackageDisplayMetadata {
                    localizations: [(
                        "fr-FR".to_owned(),
                        app::PackageLocalization {
                            display_name: None,
                            description: Some("a".repeat(6_000)),
                        },
                    )]
                    .into(),
                    ..Default::default()
                }),
                package_id: format!("com.example.package-{index:03}"),
                version: "1.0.0".to_owned(),
                display_name: None,
                description: Some("b".repeat(37_000)),
                yanked: false,
                unity: None,
                links: None,
                resolver: None,
            })
            .collect::<Vec<_>>();
        let first = repository_packages_page(app::PackagePage {
            packages: records.clone(),
            next_cursor: None,
        })
        .expect("bounded localized package page");
        let received = first.packages.len();
        assert!((1..records.len()).contains(&received));
        let cursor = first.next_cursor.as_ref().expect("continuation cursor");
        assert_eq!(cursor.package_id, records[received - 1].package_id);
        assert_eq!(cursor.version, records[received - 1].version);
        assert_eq!(
            first.packages[0].localizations["fr-FR"]
                .description
                .as_ref()
                .map(String::len),
            Some(6_000)
        );
        assert!(
            serde_json::to_vec(&first)
                .expect("encode package page")
                .len()
                < rpc::MAX_MCP_TOOL_DATA_BYTES
        );

        let second = repository_packages_page(app::PackagePage {
            packages: records[received..].to_vec(),
            next_cursor: None,
        })
        .expect("remaining localized packages");
        assert_eq!(second.packages[0].package_id, records[received].package_id);
        assert_eq!(received + second.packages.len(), records.len());
        assert!(second.next_cursor.is_none());
    }

    #[test]
    fn repository_projection_uses_core_identity_source_and_permissions() {
        let owner = app::AccessContext::local_owner();
        let reader = app::AccessContext::new(
            owner.principal().clone(),
            [app::Permission::RepositoriesRead],
        );
        let remote = app::RepositorySource::Remote {
            url: "https://example.test/index.json".into(),
        };
        let record = |repository_id, source, origin| app::RepositoryRecord {
            repository_id,
            origin,
            observation: app::RepositoryObservation {
                source,
                source_identity_key: Vec::new(),
                declared_id: None,
                name: Some("Repository".to_owned()),
                description: Some("Original repository description".to_owned()),
                localizations: [(
                    "ja-JP".to_owned(),
                    app::RepositoryLocalization {
                        name: Some("レポジトリ".to_owned()),
                        description: None,
                    },
                )]
                .into(),
                declared_url: None,
                issues: Vec::new(),
                packages: Vec::new(),
                validators: Default::default(),
                refreshed_at_ms: 1,
            },
            display_name: None,
            revision: app::Revision::INITIAL,
            registered_at_ms: 1,
            credentials_configured: false,
            resolver_indexed: false,
        };
        let intrinsic = repository_record(
            &owner,
            record(
                app::RepositoryId::new(),
                remote.clone(),
                app::ResourceOrigin::Intrinsic {
                    provider: app::ResourceProvider::Extension {
                        extension_id: "com.example.sources".to_owned(),
                    },
                },
            ),
        );
        assert_eq!(
            intrinsic.origin,
            rpc::ResourceOrigin::Intrinsic {
                provider: rpc::ResourceProvider::Extension {
                    extension_id: "com.example.sources".to_owned()
                },
            }
        );
        assert_eq!(
            intrinsic.actions,
            Some(rpc::RepositoryActions {
                can_remove: false,
                can_edit_authentication: false
            })
        );
        let wire = serde_json::to_value(&intrinsic).expect("repository wire snapshot");
        assert_eq!(wire["description"], "Original repository description");
        assert_eq!(
            wire["localizations"],
            serde_json::json!({"ja-JP": {"name": "レポジトリ"}})
        );

        let custom = app::RepositoryId::new();
        let registered = record(custom, remote, app::ResourceOrigin::UserAdded);
        assert_eq!(
            repository_record(&owner, registered.clone()).actions,
            Some(rpc::RepositoryActions {
                can_remove: true,
                can_edit_authentication: true
            })
        );
        assert_eq!(
            repository_record(&reader, registered).actions,
            Some(rpc::RepositoryActions {
                can_remove: false,
                can_edit_authentication: false
            })
        );

        let local = app::RepositorySource::Local {
            path: "/fixture/index.json".into(),
        };
        assert_eq!(
            repository_record(
                &owner,
                record(custom, local, app::ResourceOrigin::UserAdded)
            )
            .actions,
            Some(rpc::RepositoryActions {
                can_remove: true,
                can_edit_authentication: false
            })
        );
    }

    #[tokio::test]
    async fn actual_manifest_failure_preserves_private_cause_without_exposing_it_over_rpc() {
        let parent = std::env::temp_dir()
            .canonicalize()
            .expect("temporary parent");
        let dir = parent.join(format!("alcomd-source-error-{}", app::OperationId::new()));
        let project = dir.join("项目 A");
        std::fs::create_dir_all(project.join("Packages")).expect("isolated packages");
        std::fs::create_dir_all(project.join("ProjectSettings")).expect("isolated project");
        std::fs::write(
            project.join("ProjectSettings/ProjectVersion.txt"),
            "m_EditorVersion: 2022.3.22f1\n",
        )
        .expect("version");
        let manifest = project.join("Packages/vpm-manifest.json");
        std::fs::write(&manifest, "{broken JSON").expect("bad fixture");
        let reader = alcomd_vpm::VpmReader::new().expect("reader");
        let error = reader
            .inspect_project(project.to_string_lossy().into_owned())
            .await
            .expect_err("invalid fixture");
        assert_eq!(
            error.technical_path(),
            Some(manifest.to_string_lossy().as_ref())
        );
        assert!(std::error::Error::source(&error).is_some());
        let action = m3_error("attempt-1".into(), error);
        assert!(action.response["error"]["code"].is_string());
        assert!(!action.response.to_string().contains("broken JSON"));
        assert!(!action.response.to_string().contains("项目 A"));
        assert!(
            dir.canonicalize()
                .expect("canonical fixture")
                .starts_with(&parent)
        );
        std::fs::remove_dir_all(dir).expect("fixture cleanup");
    }
}
